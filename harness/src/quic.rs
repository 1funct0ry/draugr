//! QUIC for the harness's own connections, over `quinn`.
//!
//! This is transport only: what travels on a stream is still scripted bytes.

use std::collections::HashMap;
use std::fs;
use std::future::Future;
use std::io;
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use quinn::crypto::rustls::{QuicClientConfig, QuicServerConfig};
use quinn::{
    Connection, ConnectionError, Endpoint, ReadError, RecvStream, SendStream, TransportConfig,
    VarInt,
};
use rustls::crypto::aws_lc_rs;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::{ClientConfig, RootCertStore, ServerConfig, version::TLS13};
use tokio::runtime::Runtime;

use crate::runner::Failure;

/// How long a stream or connection that must not yet open is watched.
const BLOCKED: Duration = Duration::from_millis(500);

fn failed(what: impl Into<String>) -> impl FnOnce(String) -> Failure {
    let context = what.into();
    move |error| Failure::Io {
        context,
        source: io::Error::other(error),
    }
}

fn text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn missing(kind: &str, name: &str) -> Failure {
    Failure::Invalid(format!("no QUIC {kind} named {name:?}"))
}

fn code(value: u64) -> Result<VarInt, Failure> {
    VarInt::from_u64(value).map_err(|_| Failure::Invalid(format!("code {value} is too large")))
}

fn read_certs(path: &Path) -> Result<Vec<CertificateDer<'static>>, String> {
    let pem = fs::read(path).map_err(text)?;
    CertificateDer::pem_slice_iter(&pem)
        .collect::<Result<Vec<_>, _>>()
        .map_err(text)
}

fn protocols(alpn: &[String]) -> Vec<Vec<u8>> {
    alpn.iter().map(|p| p.as_bytes().to_vec()).collect()
}

struct Listener {
    endpoint: Endpoint,
    /// Handshakes complete on their own, so a client step need not wait for
    /// the step that accepts it.
    accepted: Receiver<Result<Connection, String>>,
}

struct Link {
    endpoint: Endpoint,
    connection: Connection,
    /// Where the peer was when the connection was made.
    first_peer: SocketAddr,
}

#[derive(Default)]
struct Half {
    send: Option<SendStream>,
    recv: Option<RecvStream>,
}

/// Every QUIC object a test holds.
pub struct Quic {
    timeout: Duration,
    listeners: HashMap<String, Listener>,
    links: HashMap<String, Link>,
    streams: HashMap<String, Half>,
    // Dropped last: the endpoints above need it to run.
    runtime: Runtime,
}

impl Quic {
    pub fn new(timeout: Duration) -> Result<Self, Failure> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(|e| failed("starting the QUIC runtime")(e.to_string()))?;
        Ok(Self {
            timeout,
            listeners: HashMap::new(),
            links: HashMap::new(),
            streams: HashMap::new(),
            runtime,
        })
    }

    /// Runs `work` under the step time limit.
    fn wait<T>(&self, what: &str, work: impl Future<Output = T>) -> Result<T, Failure> {
        let limit = self.timeout;
        self.runtime
            .block_on(async { tokio::time::timeout(limit, work).await })
            .map_err(|_| Failure::Timeout(what.to_owned()))
    }

    fn link(&self, name: &str) -> Result<&Link, Failure> {
        self.links
            .get(name)
            .ok_or_else(|| missing("connection", name))
    }

    fn sending<'a>(
        streams: &'a mut HashMap<String, Half>,
        name: &str,
    ) -> Result<&'a mut SendStream, Failure> {
        streams
            .get_mut(name)
            .and_then(|half| half.send.as_mut())
            .ok_or_else(|| missing("sending stream", name))
    }

    fn receiving<'a>(
        streams: &'a mut HashMap<String, Half>,
        name: &str,
    ) -> Result<&'a mut RecvStream, Failure> {
        streams
            .get_mut(name)
            .and_then(|half| half.recv.as_mut())
            .ok_or_else(|| missing("receiving stream", name))
    }

    /// Connects to `127.0.0.1:port`, trusting `ca`. With `fails`, the
    /// handshake must fail with an error containing that text.
    pub fn connect(
        &mut self,
        conn: &str,
        port: u16,
        ca: &Path,
        name: &str,
        alpn: &[String],
        fails: Option<&str>,
    ) -> Result<(), Failure> {
        let what = format!("QUIC handshake on {conn}");
        let mut roots = RootCertStore::empty();
        for cert in read_certs(ca).map_err(failed("reading the authority"))? {
            roots
                .add(cert)
                .map_err(|e| failed("reading the authority")(text(e)))?;
        }
        let mut tls = ClientConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
            .with_protocol_versions(&[&TLS13])
            .map_err(|e| failed("configuring TLS")(text(e)))?
            .with_root_certificates(roots)
            .with_no_client_auth();
        tls.alpn_protocols = protocols(alpn);
        let tls =
            QuicClientConfig::try_from(tls).map_err(|e| failed("configuring QUIC")(text(e)))?;
        let config = quinn::ClientConfig::new(Arc::new(tls));

        let endpoint = {
            let _inside = self.runtime.enter();
            Endpoint::client((Ipv4Addr::LOCALHOST, 0).into())
                .map_err(|e| failed("opening a socket")(text(e)))?
        };
        let peer = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let attempt = async {
            endpoint
                .connect_with(config, peer, name)
                .map_err(text)?
                .await
                .map_err(text)
        };
        let result = self.wait(&what, attempt)?;
        match (fails, result) {
            (None, Ok(connection)) => {
                self.links.insert(
                    conn.to_owned(),
                    Link {
                        endpoint,
                        connection,
                        first_peer: peer,
                    },
                );
                Ok(())
            }
            (None, Err(e)) => Err(failed(what)(e)),
            (Some(expected), Err(e)) if e.contains(expected) => Ok(()),
            (Some(expected), Err(e)) => Err(Failure::Mismatch {
                what: format!("{what} failed differently"),
                expected: expected.to_owned(),
                got: e,
            }),
            (Some(expected), Ok(_)) => Err(Failure::Mismatch {
                what: format!("{what} succeeded"),
                expected: format!("a failure containing {expected:?}"),
                got: "a connection".into(),
            }),
        }
    }

    /// Listens as a server on `127.0.0.1:port`.
    pub fn listen(
        &mut self,
        id: &str,
        port: u16,
        cert: &Path,
        key: &Path,
        alpn: &[String],
    ) -> Result<(), Failure> {
        let chain = read_certs(cert).map_err(failed("reading the certificate"))?;
        let key = fs::read(key)
            .map_err(text)
            .and_then(|pem| PrivateKeyDer::from_pem_slice(&pem).map_err(text))
            .map_err(failed("reading the key"))?;
        let mut tls = ServerConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
            .with_protocol_versions(&[&TLS13])
            .map_err(|e| failed("configuring TLS")(text(e)))?
            .with_no_client_auth()
            .with_single_cert(chain, key)
            .map_err(|e| failed("configuring TLS")(text(e)))?;
        tls.alpn_protocols = protocols(alpn);
        let tls =
            QuicServerConfig::try_from(tls).map_err(|e| failed("configuring QUIC")(text(e)))?;
        let mut config = quinn::ServerConfig::with_crypto(Arc::new(tls));
        config.transport_config(Arc::new(TransportConfig::default()));
        let _inside = self.runtime.enter();
        let endpoint = Endpoint::server(config, (Ipv4Addr::LOCALHOST, port).into())
            .map_err(|e| failed("listening for QUIC")(text(e)))?;
        let (ready, accepted) = mpsc::channel();
        let server = endpoint.clone();
        self.runtime.spawn(async move {
            while let Some(incoming) = server.accept().await {
                let ready = ready.clone();
                tokio::spawn(async move {
                    // Nobody is listening only when the test has ended.
                    let _ = ready.send(incoming.await.map_err(|e| e.to_string()));
                });
            }
        });
        self.listeners
            .insert(id.to_owned(), Listener { endpoint, accepted });
        Ok(())
    }

    pub fn accept(&mut self, conn: &str, on: &str) -> Result<(), Failure> {
        let listener = self
            .listeners
            .get(on)
            .ok_or_else(|| missing("listener", on))?;
        let connection = listener
            .accepted
            .recv_timeout(self.timeout)
            .map_err(|_| Failure::Timeout("waiting for a QUIC connection".into()))?
            .map_err(failed(format!("accepting {conn}")))?;
        let endpoint = listener.endpoint.clone();
        let first_peer = connection.remote_address();
        self.links.insert(
            conn.to_owned(),
            Link {
                endpoint,
                connection,
                first_peer,
            },
        );
        Ok(())
    }

    /// Opens a stream. With `blocked`, the peer must not allow it yet.
    pub fn open(
        &mut self,
        conn: &str,
        stream: &str,
        uni: bool,
        blocked: bool,
    ) -> Result<(), Failure> {
        let connection = self.link(conn)?.connection.clone();
        let open = async {
            if uni {
                let send = connection.open_uni().await?;
                Ok(Half {
                    send: Some(send),
                    recv: None,
                })
            } else {
                let (send, recv) = connection.open_bi().await?;
                Ok(Half {
                    send: Some(send),
                    recv: Some(recv),
                })
            }
        };
        let limit = if blocked { BLOCKED } else { self.timeout };
        let result: Result<Result<Half, ConnectionError>, _> = self
            .runtime
            .block_on(async { tokio::time::timeout(limit, open).await });
        match (blocked, result) {
            (true, Err(_)) => Ok(()),
            (true, Ok(_)) => Err(Failure::Mismatch {
                what: format!("stream {stream} opened"),
                expected: "no stream credit from the peer".into(),
                got: "a stream".into(),
            }),
            (false, Err(_)) => Err(Failure::Timeout(format!("opening stream {stream}"))),
            (false, Ok(Err(e))) => Err(failed(format!("opening stream {stream}"))(text(e))),
            (false, Ok(Ok(half))) => {
                self.streams.insert(stream.to_owned(), half);
                Ok(())
            }
        }
    }

    /// Waits for the peer to open a bidirectional stream.
    pub fn accept_stream(&mut self, conn: &str, stream: &str) -> Result<(), Failure> {
        let connection = self.link(conn)?.connection.clone();
        let (send, recv) = self
            .wait("waiting for a stream", connection.accept_bi())?
            .map_err(|e| failed(format!("accepting stream {stream}"))(text(e)))?;
        self.streams.insert(
            stream.to_owned(),
            Half {
                send: Some(send),
                recv: Some(recv),
            },
        );
        Ok(())
    }

    pub fn send(&mut self, stream: &str, data: &[u8], finish: bool) -> Result<(), Failure> {
        let what = format!("writing to stream {stream}");
        let limit = self.timeout;
        let send = Self::sending(&mut self.streams, stream)?;
        self.runtime
            .block_on(async { tokio::time::timeout(limit, send.write_all(data)).await })
            .map_err(|_| Failure::Timeout(what.clone()))?
            .map_err(|e| failed(what.clone())(text(e)))?;
        if finish {
            send.finish().map_err(|e| failed(what)(text(e)))?;
        }
        Ok(())
    }

    /// Reads exactly `expected`.
    pub fn expect(&mut self, stream: &str, expected: &[u8]) -> Result<(), Failure> {
        let limit = self.timeout;
        let recv = Self::receiving(&mut self.streams, stream)?;
        let mut got = vec![0; expected.len()];
        let mut filled = 0;
        let outcome = self.runtime.block_on(async {
            tokio::time::timeout(limit, async {
                while filled < got.len() {
                    match recv.read(&mut got[filled..]).await {
                        Ok(Some(n)) => filled += n,
                        Ok(None) => return Some("the stream finished".to_owned()),
                        Err(e) => return Some(e.to_string()),
                    }
                }
                None
            })
            .await
        });
        let problem = match outcome {
            Ok(None) if got == expected => return Ok(()),
            Ok(None) => "different bytes".to_owned(),
            Ok(Some(problem)) => problem,
            Err(_) => "no more data in time".to_owned(),
        };
        got.truncate(filled);
        Err(Failure::Mismatch {
            what: format!("wrong data on stream {stream}: {problem}"),
            expected: show(expected),
            got: show(&got),
        })
    }

    /// The next thing on the stream is FIN.
    pub fn expect_fin(&mut self, stream: &str) -> Result<(), Failure> {
        let limit = self.timeout;
        let recv = Self::receiving(&mut self.streams, stream)?;
        let mut byte = [0; 1];
        let outcome = self
            .runtime
            .block_on(async { tokio::time::timeout(limit, recv.read(&mut byte)).await });
        let got = match outcome {
            Ok(Ok(None)) => return Ok(()),
            Ok(Ok(Some(_))) => format!("another byte, {:02x}", byte[0]),
            Ok(Err(e)) => e.to_string(),
            Err(_) => "nothing in time".to_owned(),
        };
        Err(Failure::Mismatch {
            what: format!("stream {stream} did not finish"),
            expected: "FIN".into(),
            got,
        })
    }

    /// The peer resets the stream with this code; data before that is skipped.
    pub fn expect_reset(&mut self, stream: &str, wanted: u64) -> Result<(), Failure> {
        let limit = self.timeout;
        let recv = Self::receiving(&mut self.streams, stream)?;
        let outcome = self.runtime.block_on(async {
            tokio::time::timeout(limit, async {
                let mut chunk = [0; 4096];
                loop {
                    match recv.read(&mut chunk).await {
                        Ok(Some(_)) => {}
                        Ok(None) => return Err("FIN".to_owned()),
                        Err(ReadError::Reset(got)) => return Ok(got.into_inner()),
                        Err(e) => return Err(e.to_string()),
                    }
                }
            })
            .await
        });
        let got = match outcome {
            Ok(Ok(got)) if got == wanted => return Ok(()),
            Ok(Ok(got)) => format!("a reset with code {got}"),
            Ok(Err(other)) => other,
            Err(_) => "nothing in time".to_owned(),
        };
        Err(Failure::Mismatch {
            what: format!("stream {stream} was not reset as expected"),
            expected: format!("a reset with code {wanted}"),
            got,
        })
    }

    /// The peer sends `STOP_SENDING` with this code.
    pub fn expect_stopped(&mut self, stream: &str, wanted: u64) -> Result<(), Failure> {
        let stopped = Self::sending(&mut self.streams, stream)?.stopped();
        let got = match self.wait("waiting for STOP_SENDING", stopped)? {
            Ok(Some(got)) if got.into_inner() == wanted => return Ok(()),
            Ok(Some(got)) => format!("STOP_SENDING with code {got}"),
            Ok(None) => "all data was accepted".to_owned(),
            Err(e) => e.to_string(),
        };
        Err(Failure::Mismatch {
            what: format!("stream {stream} was not stopped as expected"),
            expected: format!("STOP_SENDING with code {wanted}"),
            got,
        })
    }

    pub fn reset(&mut self, stream: &str, value: u64) -> Result<(), Failure> {
        let value = code(value)?;
        Self::sending(&mut self.streams, stream)?
            .reset(value)
            .map_err(|e| failed(format!("resetting stream {stream}"))(text(e)))
    }

    pub fn stop(&mut self, stream: &str, value: u64) -> Result<(), Failure> {
        let value = code(value)?;
        Self::receiving(&mut self.streams, stream)?
            .stop(value)
            .map_err(|e| failed(format!("stopping stream {stream}"))(text(e)))
    }

    /// Moves a client connection to a new local port, as a phone changing
    /// networks would.
    pub fn rebind(&mut self, conn: &str) -> Result<(), Failure> {
        let endpoint = self.link(conn)?.endpoint.clone();
        let _inside = self.runtime.enter();
        UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))
            .and_then(|socket| endpoint.rebind(socket))
            .map_err(|e| failed(format!("rebinding {conn}"))(text(e)))
    }

    /// The peer now sends from an address it did not start with.
    pub fn expect_rebound(&mut self, conn: &str) -> Result<(), Failure> {
        let link = self.link(conn)?;
        let deadline = Instant::now() + self.timeout;
        while link.connection.remote_address() == link.first_peer {
            if Instant::now() >= deadline {
                return Err(Failure::Timeout(format!(
                    "waiting for the peer of {conn} to move from {}",
                    link.first_peer
                )));
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        Ok(())
    }

    pub fn close(&mut self, conn: &str, value: u64) -> Result<(), Failure> {
        let value = code(value)?;
        let link = self.link(conn)?;
        link.connection.close(value, b"");
        // Give the CONNECTION_CLOSE time to leave; a listener stays busy.
        let endpoint = link.endpoint.clone();
        let _ = self.runtime.block_on(async {
            tokio::time::timeout(Duration::from_millis(200), endpoint.wait_idle()).await
        });
        self.links.remove(conn);
        Ok(())
    }

    /// The connection ends: with an application close of `app_code`, or with
    /// an error whose description contains `reason`.
    pub fn expect_close(
        &mut self,
        conn: &str,
        app_code: Option<u64>,
        reason: Option<&str>,
    ) -> Result<(), Failure> {
        let connection = self.link(conn)?.connection.clone();
        let error = self.wait("waiting for the connection to end", connection.closed())?;
        let code_matches = app_code.is_none_or(|wanted| {
            matches!(&error, ConnectionError::ApplicationClosed(close)
                if close.error_code.into_inner() == wanted)
        });
        if code_matches && reason.is_none_or(|r| error.to_string().contains(r)) {
            return Ok(());
        }
        Err(Failure::Mismatch {
            what: format!("connection {conn} ended differently"),
            expected: match (app_code, reason) {
                (Some(code), _) => format!("an application close with code {code}"),
                (None, reason) => reason.unwrap_or("any end").to_owned(),
            },
            got: error.to_string(),
        })
    }
}

fn show(bytes: &[u8]) -> String {
    let head: String = bytes.iter().take(64).map(|b| format!("{b:02x} ")).collect();
    if bytes.len() > 64 {
        format!("{head}... ({} bytes in total)", bytes.len())
    } else {
        head
    }
}
