//! TLS for the harness's own connections, and certificates made per test.
//!
//! This is transport only: what travels inside is still scripted bytes.

use std::fs;
use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::path::Path;
use std::sync::Arc;

use rcgen::{
    BasicConstraints, CertificateParams, CertifiedIssuer, DnType, ExtendedKeyUsagePurpose, IsCa,
    KeyPair, KeyUsagePurpose,
};
use rustls::crypto::{CryptoProvider, aws_lc_rs};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName};
use rustls::{
    ClientConfig, ClientConnection, RootCertStore, ServerConfig, ServerConnection, StreamOwned,
    SupportedProtocolVersion,
};

use crate::spec::{TlsClient, TlsServer};

/// A certificate authority made by `make_ca`.
pub type Authority = CertifiedIssuer<'static, KeyPair>;

fn other(error: impl std::fmt::Display) -> io::Error {
    io::Error::other(error.to_string())
}

/// Creates a certificate authority.
pub fn authority(name: &str) -> io::Result<Authority> {
    let mut params = CertificateParams::new(Vec::new()).map_err(other)?;
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    params.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
    params
        .distinguished_name
        .push(DnType::CommonName, format!("draugr test CA {name}"));
    let key = KeyPair::generate().map_err(other)?;
    CertifiedIssuer::self_signed(params, key).map_err(other)
}

/// A server certificate and its key, as PEM, for DNS names or IP addresses.
pub fn leaf(authority: &Authority, names: &[String]) -> io::Result<(String, String)> {
    let mut params = CertificateParams::new(names.to_vec()).map_err(other)?;
    params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    params.use_authority_key_identifier_extension = true;
    let key = KeyPair::generate().map_err(other)?;
    let cert = params.signed_by(&key, authority).map_err(other)?;
    Ok((cert.pem(), key.serialize_pem()))
}

fn provider() -> Arc<CryptoProvider> {
    Arc::new(aws_lc_rs::default_provider())
}

fn read_certs(path: &Path) -> io::Result<Vec<CertificateDer<'static>>> {
    let text = fs::read(path)?;
    let certs = CertificateDer::pem_slice_iter(&text)
        .collect::<Result<Vec<_>, _>>()
        .map_err(other)?;
    if certs.is_empty() {
        return Err(other(format!("no certificate in {}", path.display())));
    }
    Ok(certs)
}

fn protocols(alpn: &[String]) -> Vec<Vec<u8>> {
    alpn.iter().map(|p| p.as_bytes().to_vec()).collect()
}

/// A connection the harness holds: plain TCP, or TLS over it.
pub enum Stream {
    Plain(TcpStream),
    Client(Box<StreamOwned<ClientConnection, TcpStream>>),
    Server(Box<StreamOwned<ServerConnection, TcpStream>>),
}

impl Stream {
    /// The socket underneath, for time limits and socket options.
    pub fn tcp(&self) -> &TcpStream {
        match self {
            Self::Plain(s) => s,
            Self::Client(s) => &s.sock,
            Self::Server(s) => &s.sock,
        }
    }

    pub fn is_tls(&self) -> bool {
        !matches!(self, Self::Plain(_))
    }

    /// Ends the sending side. A TLS connection says `close_notify` first.
    pub fn shutdown_write(&mut self) -> io::Result<()> {
        match self {
            Self::Plain(_) => {}
            Self::Client(s) => s.conn.send_close_notify(),
            Self::Server(s) => s.conn.send_close_notify(),
        }
        self.flush()?;
        self.tcp().shutdown(Shutdown::Write)
    }
}

impl Read for Stream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Plain(s) => s.read(buf),
            Self::Client(s) => s.read(buf),
            Self::Server(s) => s.read(buf),
        }
    }
}

impl Write for Stream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Self::Plain(s) => s.write(buf),
            Self::Client(s) => s.write(buf),
            Self::Server(s) => s.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::Plain(s) => s.flush(),
            Self::Client(s) => s.flush(),
            Self::Server(s) => s.flush(),
        }
    }
}

/// Performs the server's half of the handshake on an accepted socket.
pub fn accept(
    mut tcp: TcpStream,
    options: &TlsServer,
    cert: &Path,
    key: &Path,
) -> io::Result<Stream> {
    let key = PrivateKeyDer::from_pem_slice(&fs::read(key)?).map_err(other)?;
    let mut config = ServerConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()
        .map_err(other)?
        .with_no_client_auth()
        .with_single_cert(read_certs(cert)?, key)
        .map_err(other)?;
    config.alpn_protocols = protocols(&options.alpn);
    let mut conn = ServerConnection::new(Arc::new(config)).map_err(other)?;
    while conn.is_handshaking() {
        conn.complete_io(&mut tcp)?;
    }
    Ok(Stream::Server(Box::new(StreamOwned::new(conn, tcp))))
}

/// Performs the client's half of the handshake, then checks what `options`
/// asks of the result.
pub fn connect(
    mut tcp: TcpStream,
    options: &TlsClient,
    ca: &Path,
    peer_cert: Option<&Path>,
) -> io::Result<Stream> {
    let mut roots = RootCertStore::empty();
    for cert in read_certs(ca)? {
        roots.add(cert).map_err(other)?;
    }
    let versions = options
        .versions
        .iter()
        .map(|v| match v.as_str() {
            "1.2" => Ok(&rustls::version::TLS12),
            "1.3" => Ok(&rustls::version::TLS13),
            _ => Err(other(format!("unknown TLS version {v:?}"))),
        })
        .collect::<io::Result<Vec<&'static SupportedProtocolVersion>>>()?;
    let builder = ClientConfig::builder_with_provider(provider());
    let builder = if versions.is_empty() {
        builder.with_safe_default_protocol_versions()
    } else {
        builder.with_protocol_versions(&versions)
    };
    let mut config = builder
        .map_err(other)?
        .with_root_certificates(roots)
        .with_no_client_auth();
    config.alpn_protocols = protocols(&options.alpn);
    config.enable_sni = options.sni;
    let name = ServerName::try_from(options.name.clone()).map_err(other)?;
    let mut conn = ClientConnection::new(Arc::new(config), name).map_err(other)?;
    while conn.is_handshaking() {
        // The error carries rustls's own description, which `fails` matches.
        conn.complete_io(&mut tcp)
            .map_err(|e| other(format!("{e:?}")))?;
    }
    if let Some(path) = peer_cert {
        let expected = read_certs(path)?;
        let got = conn.peer_certificates().and_then(<[_]>::first);
        if got != expected.first() {
            return Err(other(format!(
                "the server's certificate is not the one in {}",
                path.display()
            )));
        }
    }
    if let Some(expected) = &options.expect_alpn {
        let got = String::from_utf8_lossy(conn.alpn_protocol().unwrap_or_default()).into_owned();
        if got != *expected {
            return Err(other(format!("ALPN: expected {expected:?}, got {got:?}")));
        }
    }
    Ok(Stream::Client(Box::new(StreamOwned::new(conn, tcp))))
}
