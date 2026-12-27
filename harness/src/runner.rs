//! Executes the steps of a single test.

use std::collections::{BTreeMap, HashMap};
use std::hash::{BuildHasher, RandomState};
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::{Component, Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::{Arc, Barrier, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use hmac::{Hmac, KeyInit, Mac};
use md5::{Digest, Md5};
use sha1::Sha1;
use sha2::Sha256;
use socket2::{Domain, SockRef, Socket, Type};
use tempfile::TempDir;
use thiserror::Error;

use crate::quic::Quic;
use crate::spec::{
    Add, At, Capture, Check, Hash, Part, Same, Seal, Splice, Step, Test, TlsClient, TlsServer,
};
use crate::tls::{self, Authority, Stream};

/// Most bytes kept from each output stream of a process.
const OUTPUT_LIMIT: u64 = 32 * 1024 * 1024;
/// Most bytes of a mismatching value shown in a failure report.
const SHOWN: usize = 200;
const POLL: Duration = Duration::from_millis(10);

#[derive(Debug, Error)]
pub enum Failure {
    #[error("{context}: {source}")]
    Io { context: String, source: io::Error },
    #[error("timed out {0}")]
    Timeout(String),
    #[error("{what}\n  expected: {expected:?}\n  got:      {got:?}")]
    Mismatch {
        what: String,
        expected: String,
        got: String,
    },
    #[error("invalid test: {0}")]
    Invalid(String),
}

/// Renders bytes for a failure report, shortening long values.
fn show(bytes: &[u8]) -> String {
    if bytes.len() <= SHOWN {
        return String::from_utf8_lossy(bytes).into_owned();
    }
    let head = String::from_utf8_lossy(&bytes[..SHOWN]);
    format!("{head}... ({} bytes in total)", bytes.len())
}

/// Parses space-separated hex bytes. `00*8` stands for eight zero bytes.
fn parse_hex(text: &str) -> Result<Vec<u8>, Failure> {
    let mut bytes = Vec::new();
    for word in text.split_whitespace() {
        let (pair, count) = match word.split_once('*') {
            Some((pair, count)) => (pair, count.parse::<u16>().ok()),
            None => (word, Some(1)),
        };
        let bad = || Failure::Invalid(format!("bad hex byte {word:?}"));
        let byte = u8::from_str_radix(pair, 16).map_err(|_| bad())?;
        let count = usize::from(count.ok_or_else(bad)?);
        bytes.extend(std::iter::repeat_n(byte, count));
    }
    Ok(bytes)
}

/// Describes a wrong datagram. Binary ones are shown in hex, from just
/// before the first byte that differs.
fn datagram_mismatch(sock: &str, expected: &[u8], got: &[u8]) -> Failure {
    let what = format!("unexpected datagram on {sock}");
    if !expected.contains(&0) && !got.contains(&0) {
        return Failure::Mismatch {
            what,
            expected: show(expected),
            got: show(got),
        };
    }
    let at = expected
        .iter()
        .zip(got)
        .position(|(a, b)| a != b)
        .unwrap_or_else(|| expected.len().min(got.len()));
    let from = at.saturating_sub(4);
    let part = |bytes: &[u8]| {
        let shown = bytes.get(from..).unwrap_or_default();
        let shown = &shown[..shown.len().min(32)];
        format!("{} ({} bytes in total)", show_hex(shown), bytes.len())
    };
    Failure::Mismatch {
        what: format!("{what}: first difference at offset {at}, shown from offset {from}"),
        expected: part(expected),
        got: part(got),
    }
}

/// Reads exactly `len` bytes, failing if the peer stops or time runs out.
fn receive_bytes(
    stream: &mut impl Read,
    name: &str,
    len: usize,
    timeout: Duration,
) -> Result<Vec<u8>, Failure> {
    let deadline = Instant::now() + timeout;
    let mut got = vec![0; len];
    let mut filled = 0;
    while filled < len && Instant::now() < deadline {
        match stream.read(&mut got[filled..]) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    if filled == len {
        return Ok(got);
    }
    got.truncate(filled);
    Err(Failure::Mismatch {
        what: format!("too few bytes on {name}"),
        expected: format!("{len} bytes"),
        got: show_hex(&got),
    })
}

fn closed_stdin(id: &str) -> Failure {
    Failure::Invalid(format!("standard input of {id:?} is not open"))
}

/// Reads until `expected.len()` bytes arrive, the peer stops, or time runs out.
fn expect_bytes(
    stream: &mut impl Read,
    name: &str,
    expected: &[u8],
    timeout: Duration,
) -> Result<(), Failure> {
    let deadline = Instant::now() + timeout;
    let mut got = vec![0; expected.len()];
    let mut filled = 0;
    while filled < got.len() && Instant::now() < deadline {
        match stream.read(&mut got[filled..]) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    got.truncate(filled);
    if got == expected {
        return Ok(());
    }
    let (expected, got) = if expected.len() <= SHOWN {
        (show_exact(expected), show_exact(&got))
    } else {
        (show(expected), show(&got))
    };
    Err(Failure::Mismatch {
        what: format!("unexpected data on {name}"),
        expected,
        got,
    })
}

/// Longest line `expect_line` reads before giving up.
const LINE_LIMIT: usize = 8192;

/// Reads up to and including the next LF, one byte at a time so that nothing
/// after it is consumed. Returns what arrived if the peer stops early.
fn read_line(stream: &mut impl Read, name: &str, timeout: Duration) -> Result<Vec<u8>, Failure> {
    let deadline = Instant::now() + timeout;
    let mut line = Vec::new();
    let mut byte = [0];
    while line.last() != Some(&b'\n') && line.len() < LINE_LIMIT {
        if Instant::now() >= deadline {
            return Err(Failure::Timeout(format!("waiting for a line on {name}")));
        }
        match stream.read(&mut byte) {
            Ok(0) => break,
            Ok(_) => line.push(byte[0]),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(io_err(format!("reading a line on {name}"))(e)),
        }
    }
    Ok(line)
}

/// Default cap for `expect_until` reads.
const UNTIL_LIMIT: usize = 1024 * 1024;

/// Reads until `until` is at the end of the buffer, one byte at a time so
/// nothing after it is consumed.
fn read_until(
    stream: &mut impl Read,
    name: &str,
    until: &[u8],
    max_bytes: usize,
    timeout: Duration,
) -> Result<Vec<u8>, Failure> {
    if until.is_empty() {
        return Err(Failure::Invalid("expect_until delimiter is empty".into()));
    }
    let deadline = Instant::now() + timeout;
    let mut buf = Vec::new();
    let mut byte = [0];
    while !buf.ends_with(until) {
        if buf.len() >= max_bytes {
            return Err(Failure::Mismatch {
                what: format!("expect_until exceeded {max_bytes} bytes on {name}"),
                expected: format!("delimiter {}", show_exact(until)),
                got: show(&buf),
            });
        }
        if Instant::now() >= deadline {
            return Err(Failure::Timeout(format!("waiting for delimiter on {name}")));
        }
        match stream.read(&mut byte) {
            Ok(0) => {
                return Err(Failure::Mismatch {
                    what: format!("unexpected EOF before delimiter on {name}"),
                    expected: format!("delimiter {}", show_exact(until)),
                    got: show(&buf),
                });
            }
            Ok(_) => buf.push(byte[0]),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(io_err(format!("reading on {name}"))(e)),
        }
    }
    Ok(buf)
}

fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    needle.is_empty() || haystack.windows(needle.len()).any(|w| w == needle)
}

/// The first `<...>` in a line, brackets included.
fn angle_token(line: &[u8]) -> Option<&[u8]> {
    let start = line.iter().position(|&b| b == b'<')?;
    let end = start + line[start..].iter().position(|&b| b == b'>')?;
    Some(&line[start..=end])
}

/// What follows `after` in a line, without the CRLF.
fn text_after<'a>(line: &'a [u8], after: &[u8]) -> Option<&'a [u8]> {
    if after.is_empty() {
        return None;
    }
    let start = line.windows(after.len()).position(|w| w == after)? + after.len();
    let rest = &line[start..];
    Some(rest.strip_suffix(b"\r\n").unwrap_or(rest))
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
}

#[cfg(not(unix))]
fn set_mode(_path: &Path, _mode: u32) -> io::Result<()> {
    Err(io::Error::from(io::ErrorKind::Unsupported))
}

#[cfg(unix)]
fn is_executable(path: &Path) -> io::Result<bool> {
    use std::os::unix::fs::PermissionsExt;
    Ok(std::fs::metadata(path)?.permissions().mode() & 0o100 != 0)
}

#[cfg(not(unix))]
fn is_executable(_path: &Path) -> io::Result<bool> {
    Err(io::Error::from(io::ErrorKind::Unsupported))
}

/// Most bytes a `zlib` file may inflate to.
const MAX_INFLATED: u64 = 1 << 24;

/// Inflates a whole zlib stream, with nothing after it.
fn inflate(data: &[u8]) -> io::Result<Vec<u8>> {
    let mut decoder = flate2::bufread::ZlibDecoder::new(data);
    let mut out = Vec::new();
    decoder.by_ref().take(MAX_INFLATED).read_to_end(&mut out)?;
    if !decoder.into_inner().is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "bytes after the end of the zlib stream",
        ));
    }
    Ok(out)
}

/// Checks the conditions of an `expect_file_at` step.
fn check_file_at(
    path: &str,
    got: &[u8],
    length: Option<usize>,
    at: &[At],
    sha1_trailer: bool,
) -> Result<(), Failure> {
    if let Some(length) = length
        && got.len() != length
    {
        return Err(Failure::Mismatch {
            what: format!("wrong length of {path}"),
            expected: length.to_string(),
            got: got.len().to_string(),
        });
    }
    for part in at {
        let expected = parse_hex(&part.hex)?;
        let found = slice(got, part.offset, expected.len());
        if found != Some(expected.as_slice()) {
            return Err(Failure::Mismatch {
                what: format!("wrong bytes in {path} at offset {}", part.offset),
                expected: show_hex(&expected),
                got: show_hex(found.unwrap_or_default()),
            });
        }
    }
    if sha1_trailer {
        let Some((body, trailer)) = got.split_last_chunk::<20>() else {
            return Err(Failure::Mismatch {
                what: format!("{path} is too short for a checksum"),
                expected: "at least 20 bytes".into(),
                got: got.len().to_string(),
            });
        };
        let digest = Sha1::digest(body);
        if trailer.as_slice() != digest.as_slice() {
            return Err(Failure::Mismatch {
                what: format!("wrong SHA-1 at the end of {path}"),
                expected: show_hex(&digest),
                got: show_hex(trailer),
            });
        }
    }
    Ok(())
}

/// Reads each of `messages` once, in whatever order they come. A message has
/// to arrive whole: the bytes of two may not be mixed.
fn expect_unordered(
    stream: &mut impl Read,
    name: &str,
    mut messages: Vec<Vec<u8>>,
    timeout: Duration,
) -> Result<(), Failure> {
    let deadline = Instant::now() + timeout;
    let mut got = Vec::new();
    let mut chunk = vec![0; 64 * 1024];
    // Which messages begin with `got`. Only new bytes are compared, so that
    // large messages stay cheap.
    let mut possible: Vec<usize> = (0..messages.len()).collect();
    while !messages.is_empty() {
        if let Some(&found) = possible.iter().find(|&&i| messages[i].len() == got.len()) {
            messages.swap_remove(found);
            got.clear();
            possible = (0..messages.len()).collect();
            continue;
        }
        // Never read past the end of the shortest message still possible.
        let shortest = possible
            .iter()
            .map(|&i| messages[i].len() - got.len())
            .min();
        let room = shortest.unwrap_or(1).min(chunk.len());
        let read = match stream.read(&mut chunk[..room]) {
            Ok(0) => None,
            Ok(n) => Some(n),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => Some(0),
            Err(_) => None,
        };
        let Some(n) = read.filter(|_| Instant::now() < deadline) else {
            return Err(Failure::Mismatch {
                what: format!("too few bytes on {name}"),
                expected: format!("{} more messages", messages.len()),
                got: format!("{} bytes of an unfinished one", got.len()),
            });
        };
        possible.retain(|&i| messages[i][got.len()..].starts_with(&chunk[..n]));
        got.extend_from_slice(&chunk[..n]);
        if possible.is_empty() {
            let from = got.len().saturating_sub(n).saturating_sub(16);
            let shown = &got[from..got.len().min(from + 48)];
            return Err(Failure::Mismatch {
                what: format!(
                    "unexpected data on {name}, {} messages left",
                    messages.len()
                ),
                expected: "one of the listed messages".into(),
                got: show_hex(shown),
            });
        }
    }
    Ok(())
}

/// Reads `count` CRLF lines that each start with `prefix`.
fn expect_lines(
    stream: &mut impl Read,
    name: &str,
    prefix: &str,
    count: usize,
    timeout: Duration,
) -> Result<(), Failure> {
    for number in 1..=count {
        let line = read_line(stream, name, timeout)?;
        if !line.starts_with(prefix.as_bytes()) || !line.ends_with(b"\r\n") {
            return Err(Failure::Mismatch {
                what: format!("unexpected line {number} of {count} on {name}"),
                expected: format!("a CRLF line starting {prefix:?}"),
                got: show(&line),
            });
        }
    }
    Ok(())
}

/// Text as is; anything that is not UTF-8 as hex, so bytes stay comparable.
fn show_exact(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => bytes.iter().map(|b| format!("{b:02x} ")).collect(),
    }
}

fn io_err(context: impl Into<String>) -> impl FnOnce(io::Error) -> Failure {
    let context = context.into();
    move |source| Failure::Io { context, source }
}

#[cfg(unix)]
fn symlink(target: &str, link: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

#[cfg(not(unix))]
fn symlink(_target: &str, _link: &Path) -> io::Result<()> {
    Err(io::Error::from(io::ErrorKind::Unsupported))
}

/// Smallest block `fill` writes at a time.
const FILL_BLOCK: usize = 64 * 1024;

/// What a `fill` step got the peer to take: `len` bytes of `block` repeated.
struct Filled {
    block: Vec<u8>,
    len: usize,
}

/// The harness's own socket buffers during `fill`. Left to grow by themselves
/// they can swallow tens of megabytes on loopback, which would look like a peer
/// that never holds back.
const FILL_BUFFER: usize = 64 * 1024;

/// Writes `pattern` repeatedly until the peer stops reading.
fn fill(
    stream: &mut TcpStream,
    name: &str,
    pattern: &[u8],
    limit: usize,
    stall: Duration,
) -> Result<Filled, Failure> {
    if pattern.is_empty() {
        return Err(Failure::Invalid("fill data is empty".into()));
    }
    let block = pattern.repeat(FILL_BLOCK.div_ceil(pattern.len()));
    let socket = SockRef::from(&*stream);
    socket
        .set_send_buffer_size(FILL_BUFFER)
        .and_then(|()| socket.set_recv_buffer_size(FILL_BUFFER))
        .map_err(io_err("configuring connection"))?;
    stream
        .set_write_timeout(Some(stall))
        .map_err(io_err("configuring connection"))?;
    let mut len = 0;
    while len < limit {
        match stream.write(&block[len % block.len()..]) {
            Ok(n) => len += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                return Ok(Filled { block, len });
            }
            Err(e) => return Err(io_err(format!("filling {name}"))(e)),
        }
    }
    Err(Failure::Mismatch {
        what: format!("{name} kept accepting data that nobody was reading back"),
        expected: format!("a stall before {limit} bytes"),
        got: format!("{len} bytes accepted"),
    })
}

/// Reads back the bytes counted by `fill` and compares them.
fn drain_filled(stream: &mut TcpStream, name: &str, filled: &Filled) -> Result<(), Failure> {
    let mut chunk = vec![0; FILL_BLOCK];
    let mut done = 0;
    while done < filled.len {
        let room = chunk.len().min(filled.len - done);
        let read = match stream.read(&mut chunk[..room]) {
            Ok(0) => None,
            Ok(n) => Some(n),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => None,
        };
        let Some(n) = read else {
            return Err(Failure::Mismatch {
                what: format!("too few bytes on {name}"),
                expected: format!("{} bytes", filled.len),
                got: format!("{done} bytes"),
            });
        };
        let expected = filled.block.iter().cycle().skip(done % filled.block.len());
        if let Some(at) = chunk[..n].iter().zip(expected).position(|(a, b)| a != b) {
            return Err(Failure::Mismatch {
                what: format!("wrong byte on {name} at offset {}", done + at),
                expected: "the bytes that were sent".into(),
                got: show(&chunk[at..n.min(at + 32)]),
            });
        }
        done += n;
    }
    Ok(())
}

/// A UDP socket played by the harness.
struct Datagrams {
    socket: UdpSocket,
    /// Set for a client socket; for a server socket, the last sender.
    peer: Option<SocketAddr>,
    /// The group a `udp_join` socket is a member of.
    group: Option<SocketAddr>,
    /// Sent to the group and not yet heard back.
    echoes: Vec<Vec<u8>>,
}

impl Datagrams {
    fn new(socket: UdpSocket, peer: Option<SocketAddr>) -> Self {
        Self {
            socket,
            peer,
            group: None,
            echoes: Vec::new(),
        }
    }
}

/// Larger than any datagram, so that nothing is silently cut short.
const DATAGRAM: usize = 65536;

impl Datagrams {
    fn receive(&mut self, timeout: Duration) -> io::Result<Vec<u8>> {
        let deadline = Instant::now() + timeout;
        let mut buffer = vec![0; DATAGRAM];
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            self.socket
                .set_read_timeout(Some(left.max(Duration::from_millis(1))))?;
            let (length, sender) = self.socket.recv_from(&mut buffer)?;
            let got = &buffer[..length];
            if let Some(echo) = self.echoes.iter().position(|sent| sent == got) {
                self.echoes.remove(echo);
                continue;
            }
            self.peer = Some(sender);
            return Ok(got.to_vec());
        }
    }
}

fn parse_ipv4(text: &str) -> Result<Ipv4Addr, Failure> {
    text.parse()
        .map_err(|_| Failure::Invalid(format!("bad IPv4 address {text:?}")))
}

/// A socket on the loopback interface that will send to `to`.
fn open_to(to: Ipv4Addr, from: u16) -> io::Result<UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, None)?;
    socket.bind(&SocketAddr::from((Ipv4Addr::LOCALHOST, from)).into())?;
    if to.is_multicast() {
        socket.set_multicast_if_v4(&Ipv4Addr::LOCALHOST)?;
    }
    Ok(socket.into())
}

/// A member of `group` on the loopback interface, sharing its port. It binds
/// the wildcard address, so that it can also answer from the same socket.
fn join(group: Ipv4Addr, port: u16) -> io::Result<UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, None)?;
    socket.set_reuse_address(true)?;
    #[cfg(unix)]
    socket.set_reuse_port(true)?;
    socket.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, port)).into())?;
    socket.join_multicast_v4(&group, &Ipv4Addr::LOCALHOST)?;
    socket.set_multicast_if_v4(&Ipv4Addr::LOCALHOST)?;
    Ok(socket.into())
}

/// Held while a port is reserved and while a process is started. A starting
/// child has a copy of every open descriptor until it runs its program, so it
/// would keep a port busy for a moment after the reservation is dropped.
static SPAWNING: Mutex<()> = Mutex::new(());

/// Every process the harness starts goes through here.
fn spawn(command: &mut Command) -> io::Result<Child> {
    let _guard = SPAWNING.lock().unwrap_or_else(PoisonError::into_inner);
    command.spawn()
}

/// Binds a port for both TCP and UDP, to show that it is free.
fn reserve(port: u16) -> io::Result<(TcpListener, UdpSocket)> {
    let tcp = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
    let udp = UdpSocket::bind((Ipv4Addr::LOCALHOST, port))?;
    Ok((tcp, udp))
}

/// Test ports are taken from here: above the well known services and below
/// the ranges systems pick source ports from, so that an outgoing connection
/// never lands on a port a test is about to use.
const PORTS: std::ops::Range<u16> = 10_000..30_000;

/// Ports each test gets, numbered from `{port}`.
const PORT_COUNT: u16 = 4;

/// The first of `PORT_COUNT` neighbouring free ports, so that tests can name a
/// range and know the order of its members.
fn free_ports() -> io::Result<u16> {
    let span = u64::from(PORTS.end - PORTS.start - PORT_COUNT + 1);
    let mut last = io::Error::from(io::ErrorKind::AddrInUse);
    // The reserving sockets are all closed again before this is released.
    let _guard = SPAWNING.lock().unwrap_or_else(PoisonError::into_inner);
    for _ in 0..50 {
        // A freshly seeded hasher is a source of randomness in `std`.
        let random = RandomState::new().hash_one(0_u8) % span;
        // The remainder is below `span`, which came from a `u16`.
        let port = PORTS.start + u16::try_from(random).unwrap_or(0);
        let held = (port..port + PORT_COUNT)
            .map(reserve)
            .collect::<io::Result<Vec<_>>>();
        match held {
            Ok(_) => return Ok(port),
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// Sockets that keep a port's queue of unaccepted connections full.
struct Stalled {
    _listener: Socket,
    _queued: Vec<TcpStream>,
}

/// Connections tried before giving up on filling a queue.
const QUEUE_ATTEMPTS: usize = 16;
/// A connection that takes this long was not queued.
const QUEUE_WAIT: Duration = Duration::from_millis(250);

/// Listens with the smallest queue and connects until the system stops
/// answering. Nothing is ever accepted, so the port stays that way.
fn stall(port: u16) -> io::Result<Stalled> {
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let listener = Socket::new(Domain::IPV4, Type::STREAM, None)?;
    listener.bind(&address.into())?;
    listener.listen(1)?;
    let mut queued = Vec::new();
    for _ in 0..QUEUE_ATTEMPTS {
        match TcpStream::connect_timeout(&address, QUEUE_WAIT) {
            Ok(stream) => queued.push(stream),
            Err(e) if e.kind() == io::ErrorKind::TimedOut => {
                return Ok(Stalled {
                    _listener: listener,
                    _queued: queued,
                });
            }
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other("this system keeps accepting connections"))
}

/// One output stream of a process, collected while it runs.
#[derive(Default)]
struct Output {
    kept: Arc<Mutex<Vec<u8>>>,
    reader: Option<JoinHandle<()>>,
}

impl Output {
    /// The bytes that have arrived so far, from `start`, at most `length` of them.
    fn bytes_from(&self, start: usize, length: usize) -> Vec<u8> {
        let kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        let rest = kept.get(start..).unwrap_or_default();
        rest[..rest.len().min(length)].to_vec()
    }

    /// What has arrived so far.
    fn so_far(&self) -> String {
        let kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        String::from_utf8_lossy(&kept).into_owned()
    }

    /// Everything, once the process has exited.
    fn finish(&mut self) -> String {
        if let Some(reader) = self.reader.take() {
            // A reader that failed only truncates the diagnostics.
            let _ = reader.join();
        }
        self.so_far()
    }
}

/// A running copy of the learner's binary, killed on drop.
struct Process {
    child: Child,
    /// Set while standard input is open for `stdin_send`.
    stdin: Option<ChildStdin>,
    stdout: Output,
    stderr: Output,
    /// Bytes of standard output already matched by `expect_stdout`.
    matched: usize,
}

impl Drop for Process {
    fn drop(&mut self) {
        // Both fail only if the process has already been reaped.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn drain(mut source: impl Read + Send + 'static) -> Output {
    let kept = Arc::new(Mutex::new(Vec::new()));
    let shared = Arc::clone(&kept);
    let reader = thread::spawn(move || {
        let mut chunk = [0; 4096];
        loop {
            // A read error only truncates the diagnostics.
            let length = match source.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(n) => n,
            };
            let mut kept = shared.lock().unwrap_or_else(PoisonError::into_inner);
            let room = (OUTPUT_LIMIT as usize).saturating_sub(kept.len());
            kept.extend_from_slice(&chunk[..length.min(room)]);
        }
    });
    Output {
        kept,
        reader: Some(reader),
    }
}

/// The number at the start of `text`, after optional spaces.
fn leading_number(text: &str) -> Option<f64> {
    let text = text.trim_start();
    let end = text
        .find(|c: char| !c.is_ascii_digit() && c != '.' && c != '-')
        .unwrap_or(text.len());
    text[..end].parse().ok()
}

/// Checks where a datagram came from.
fn check_sender(
    before: Option<SocketAddr>,
    sender: Option<SocketAddr>,
    banned: Option<u16>,
    same: bool,
) -> Result<(), Failure> {
    let show = |a: Option<SocketAddr>| a.map(|a| a.to_string()).unwrap_or_default();
    if banned.is_some() && banned == sender.map(|a| a.port()) {
        return Err(Failure::Mismatch {
            what: "datagram came from a port it must not".into(),
            expected: "another port".into(),
            got: show(sender),
        });
    }
    if same && before != sender {
        return Err(Failure::Mismatch {
            what: "datagram came from a different sender".into(),
            expected: show(before),
            got: show(sender),
        });
    }
    Ok(())
}

/// Checks the `at` and `same` conditions of a `udp_recv` step.
fn check_datagram(
    got: &[u8],
    length: Option<usize>,
    at: &[At],
    same: Option<(&Same, &[u8])>,
) -> Result<(), Failure> {
    let mismatch = |what: String, expected: &[u8], got: &[u8]| Failure::Mismatch {
        what,
        expected: show_hex(expected),
        got: show_hex(got),
    };
    if let Some(length) = length
        && got.len() != length
    {
        return Err(Failure::Mismatch {
            what: "wrong datagram length".into(),
            expected: length.to_string(),
            got: got.len().to_string(),
        });
    }
    for part in at {
        let expected = parse_hex(&part.hex)?;
        let found = slice(got, part.offset, expected.len());
        if found != Some(expected.as_slice()) {
            let what = format!("wrong bytes at offset {}", part.offset);
            return Err(mismatch(what, &expected, found.unwrap_or(got)));
        }
    }
    if let Some((same, earlier)) = same {
        let expected = slice(earlier, same.offset, same.len)
            .ok_or_else(|| Failure::Invalid("`same` range outside the saved datagram".into()))?;
        let found = slice(got, same.offset, same.len);
        if found != Some(expected) {
            let what = format!("bytes at offset {} changed", same.offset);
            return Err(mismatch(what, expected, found.unwrap_or(got)));
        }
    }
    Ok(())
}

fn check_differs(got: &[u8], range: &Same, earlier: &[u8]) -> Result<(), Failure> {
    let outside = || Failure::Invalid("`differs` range outside a datagram".into());
    let before = slice(earlier, range.offset, range.len).ok_or_else(outside)?;
    let now = slice(got, range.offset, range.len).ok_or_else(outside)?;
    if before == now {
        return Err(Failure::Mismatch {
            what: format!("bytes at offset {} did not change", range.offset),
            expected: "something else".into(),
            got: show_hex(now),
        });
    }
    Ok(())
}

fn slice(data: &[u8], offset: usize, len: usize) -> Option<&[u8]> {
    data.get(offset..offset.checked_add(len)?)
}

fn show_hex(bytes: &[u8]) -> String {
    let head: String = bytes.iter().take(64).map(|b| format!("{b:02x} ")).collect();
    if bytes.len() > 64 {
        format!("{head}... ({} bytes in total)", bytes.len())
    } else {
        head
    }
}

/// The part of `data` to overwrite, or an error naming the step's mistake.
fn range_mut(data: &mut [u8], offset: usize, len: usize) -> Result<&mut [u8], Failure> {
    offset
        .checked_add(len)
        .and_then(|end| data.get_mut(offset..end))
        .ok_or_else(|| Failure::Invalid("range outside the datagram being sent".into()))
}

fn add_to(data: &mut [u8], add: &Add) -> Result<(), Failure> {
    let target = range_mut(data, add.offset, 4)?;
    let mut word = [0; 4];
    word.copy_from_slice(target);
    // Truncating gives the addition modulo 2^32 that the step promises.
    let sum = u32::from_be_bytes(word).wrapping_add(add.value as u32);
    target.copy_from_slice(&sum.to_be_bytes());
    Ok(())
}

fn write_hmac(data: &mut [u8], offset: usize, key: &[u8]) -> Result<(), Failure> {
    let mut mac = Hmac::<Md5>::new_from_slice(key)
        .map_err(|_| Failure::Invalid("unusable HMAC key".into()))?;
    mac.update(data);
    let digest = mac.finalize().into_bytes();
    range_mut(data, offset, digest.len())?.copy_from_slice(&digest);
    Ok(())
}

/// An HMAC of `data`, for any of the hashes.
fn keyed<M: Mac + KeyInit>(key: &[u8], data: &[u8]) -> Result<Vec<u8>, Failure> {
    let mut mac = <M as KeyInit>::new_from_slice(key)
        .map_err(|_| Failure::Invalid("unusable HMAC key".into()))?;
    mac.update(data);
    Ok(mac.finalize().into_bytes().to_vec())
}

/// Settles a TLS handshake against what the test wants of it: the connection,
/// or nothing when it failed as it should have.
fn handshake(
    conn: &str,
    fails: Option<&str>,
    result: io::Result<Stream>,
) -> Result<Option<Stream>, Failure> {
    match (fails, result) {
        (None, Ok(stream)) => Ok(Some(stream)),
        (None, Err(e)) => Err(io_err(format!("TLS handshake on {conn}"))(e)),
        (Some(text), Err(e)) if e.to_string().contains(text) => Ok(None),
        (Some(text), Err(e)) => Err(Failure::Mismatch {
            what: format!("the TLS handshake on {conn} failed differently"),
            expected: text.to_owned(),
            got: e.to_string(),
        }),
        (Some(text), Ok(_)) => Err(Failure::Mismatch {
            what: format!("the TLS handshake on {conn} succeeded"),
            expected: format!("a failure containing {text:?}"),
            got: "a connection".into(),
        }),
    }
}

struct Context<'a> {
    bin: &'a Path,
    timeout: Duration,
    dir: TempDir,
    port: u16,
    processes: HashMap<String, Process>,
    listeners: HashMap<String, TcpListener>,
    stalled: HashMap<String, Stalled>,
    conns: HashMap<String, Stream>,
    authorities: HashMap<String, Authority>,
    datagrams: HashMap<String, Datagrams>,
    saved: HashMap<String, Vec<u8>>,
    /// Text kept by `udp_recv`, substituted for `{$name}`.
    captured: HashMap<String, String>,
    filled: HashMap<String, Filled>,
    /// Started by the first QUIC step.
    quic: Option<Quic>,
}

impl Context<'_> {
    fn expand(&self, text: &str) -> String {
        let mut text = text.replace("{dir}", &self.dir.path().to_string_lossy());
        for (name, offset) in [("port", 0), ("port2", 1), ("port3", 2), ("port4", 3)] {
            let port = self.port + offset;
            let [high, low] = port.to_be_bytes();
            // The decimal digits as hex pairs, for a port written as text
            // inside a `hex` payload.
            let ascii: Vec<String> = port
                .to_string()
                .bytes()
                .map(|b| format!("{b:02x}"))
                .collect();
            text = text
                .replace(&format!("{{{name}}}"), &port.to_string())
                .replace(&format!("{{{name}_hi}}"), &high.to_string())
                .replace(&format!("{{{name}_lo}}"), &low.to_string())
                .replace(&format!("{{{name}_hex}}"), &format!("{high:02x} {low:02x}"))
                .replace(&format!("{{{name}_ascii}}"), &ascii.join(" "));
        }
        // Last, so that captured text is never expanded again.
        for (name, value) in &self.captured {
            text = text.replace(&format!("{{${name}}}"), value);
        }
        text
    }

    fn start(
        &self,
        args: &[String],
        env: &BTreeMap<String, String>,
        stdin: &str,
        stdin_repeat: usize,
        stdin_open: bool,
    ) -> Result<Process, Failure> {
        let mut command = Command::new(self.bin);
        command
            .args(args.iter().map(|a| self.expand(a)))
            .envs(env.iter().map(|(k, v)| (k, self.expand(v))))
            .current_dir(self.dir.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = spawn(&mut command)
            .map_err(io_err(format!("could not start {}", self.bin.display())))?;
        let mut held = None;
        if let Some(mut pipe) = child.stdin.take() {
            let input = self.expand(stdin).repeat(stdin_repeat);
            if stdin_open {
                pipe.write_all(input.as_bytes())
                    .map_err(io_err("writing standard input"))?;
                held = Some(pipe);
            } else {
                // The program may exit without reading its input; that is not a failure.
                thread::spawn(move || pipe.write_all(input.as_bytes()));
            }
        }
        let stdout = child.stdout.take().map(drain).unwrap_or_default();
        let stderr = child.stderr.take().map(drain).unwrap_or_default();
        Ok(Process {
            child,
            stdin: held,
            stdout,
            stderr,
            matched: 0,
        })
    }

    fn finish(&self, mut process: Process, check: &Check) -> Result<(), Failure> {
        let status = self.wait_exit(&mut process.child)?;
        let stdout = process.stdout.finish();
        let stderr = process.stderr.finish();
        let mismatch = |what: &str, expected: String, got: &str| Failure::Mismatch {
            what: format!("{what}\n  stderr:   {:?}", stderr.trim_end()),
            expected,
            got: got.to_owned(),
        };
        if status.code() != Some(check.exit) {
            return Err(mismatch(
                "wrong exit status",
                check.exit.to_string(),
                &status.to_string(),
            ));
        }
        if let Some(expected) = &check.stdout {
            let expected = self.expand(expected).repeat(check.stdout_repeat);
            if stdout != expected {
                return Err(mismatch(
                    "wrong stdout",
                    show(expected.as_bytes()),
                    &show(stdout.as_bytes()),
                ));
            }
        }
        for (name, output, wanted) in [
            ("stdout", &stdout, &check.stdout_contains),
            ("stderr", &stderr, &check.stderr_contains),
        ] {
            for needle in wanted {
                let needle = self.expand(needle);
                if !output.contains(&needle) {
                    return Err(mismatch(&format!("{name} lacks text"), needle, output));
                }
            }
        }
        let mut rest = stdout.as_str();
        for needle in &check.stdout_ordered {
            let needle = self.expand(needle);
            let Some(at) = rest.find(&needle) else {
                return Err(mismatch("stdout lacks text in order", needle, &stdout));
            };
            rest = &rest[at + needle.len()..];
        }
        if let Some(suffix) = &check.stdout_suffix {
            let suffix = self.expand(suffix);
            if !stdout.ends_with(&suffix) {
                return Err(mismatch("stdout ends differently", suffix, &stdout));
            }
        }
        if let Some(max) = check.stdout_max_line
            && let Some(long) = stdout
                .lines()
                .find(|line| line.trim_end_matches('\r').len() > max)
        {
            return Err(mismatch(
                "stdout has a long line",
                format!("at most {max} bytes a line"),
                long,
            ));
        }
        for needle in &check.stdout_lacks {
            let needle = self.expand(needle);
            if stdout.contains(&needle) {
                return Err(mismatch(
                    "stdout has unwanted text",
                    format!("no {needle:?}"),
                    &stdout,
                ));
            }
        }
        for needle in &check.stderr_lacks {
            let needle = self.expand(needle);
            if stderr.contains(&needle) {
                return Err(mismatch(
                    "stderr has unwanted text",
                    format!("no {needle:?}"),
                    &stderr,
                ));
            }
        }
        for range in &check.stdout_between {
            let prefix = self.expand(&range.prefix);
            let number = stdout
                .split_once(&prefix)
                .and_then(|(_, rest)| leading_number(rest));
            if !number.is_some_and(|n| n >= range.min && n <= range.max) {
                return Err(mismatch(
                    "number out of range in stdout",
                    format!("{prefix:?} followed by {} to {}", range.min, range.max),
                    &stdout,
                ));
            }
        }
        Ok(())
    }

    /// Matches the next standard output of a running process.
    fn expect_stdout(
        &self,
        process: &mut Process,
        id: &str,
        expected: &[u8],
    ) -> Result<(), Failure> {
        let deadline = Instant::now() + self.timeout;
        loop {
            // Read the status first, so that output written just before an exit is seen.
            let exited = process
                .child
                .try_wait()
                .map_err(io_err("waiting for process"))?;
            if exited.is_some() {
                process.stdout.finish();
            }
            let got = process.stdout.bytes_from(process.matched, expected.len());
            if got == expected {
                process.matched += got.len();
                return Ok(());
            }
            if got.len() >= expected.len() || exited.is_some() || Instant::now() >= deadline {
                return Err(Failure::Mismatch {
                    what: format!("unexpected standard output from {id}"),
                    expected: show_exact(expected),
                    got: show_exact(&got),
                });
            }
            thread::sleep(POLL);
        }
    }

    fn open_stdin(&mut self, id: &str) -> Result<&mut Option<ChildStdin>, Failure> {
        self.processes
            .get_mut(id)
            .map(|process| &mut process.stdin)
            .ok_or_else(|| Failure::Invalid(format!("no process named {id:?}")))
    }

    /// Waits until a running process has written `text` to standard error.
    fn await_stderr(&self, process: &mut Process, text: &str) -> Result<(), Failure> {
        let deadline = Instant::now() + self.timeout;
        loop {
            // Read the status first, so that output written just before an exit is seen.
            let exited = process
                .child
                .try_wait()
                .map_err(io_err("waiting for process"))?;
            let seen = if exited.is_some() {
                process.stderr.finish()
            } else {
                process.stderr.so_far()
            };
            if seen.contains(text) {
                return Ok(());
            }
            if exited.is_some() || Instant::now() >= deadline {
                return Err(Failure::Mismatch {
                    what: "stderr lacks text".into(),
                    expected: text.to_owned(),
                    got: seen,
                });
            }
            thread::sleep(POLL);
        }
    }

    fn wait_exit(&self, child: &mut Child) -> Result<ExitStatus, Failure> {
        let deadline = Instant::now() + self.timeout;
        loop {
            if let Some(status) = child.try_wait().map_err(io_err("waiting for process"))? {
                return Ok(status);
            }
            if Instant::now() >= deadline {
                return Err(Failure::Timeout("waiting for the program to exit".into()));
            }
            thread::sleep(POLL);
        }
    }

    /// A path inside the temporary directory, refusing any way out of it.
    fn file_path(&self, path: &str) -> Result<PathBuf, Failure> {
        let relative = Path::new(path);
        if !relative
            .components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
        {
            return Err(Failure::Invalid(format!("unsafe file path {path:?}")));
        }
        Ok(self.dir.path().join(relative))
    }

    fn create_parent(path: &Path) -> Result<(), Failure> {
        match path.parent() {
            Some(parent) => std::fs::create_dir_all(parent).map_err(io_err("creating folder")),
            None => Ok(()),
        }
    }

    /// The port a step names, `{port}` if it names none.
    fn port_of(&self, port: Option<&str>) -> Result<u16, Failure> {
        let Some(text) = port else {
            return Ok(self.port);
        };
        self.expand(text)
            .parse()
            .map_err(|_| Failure::Invalid(format!("bad port {text:?}")))
    }

    fn datagrams(&mut self, name: &str) -> Result<&mut Datagrams, Failure> {
        self.datagrams
            .get_mut(name)
            .ok_or_else(|| Failure::Invalid(format!("no UDP socket named {name:?}")))
    }

    fn connect(&self, port: u16) -> Result<TcpStream, Failure> {
        let deadline = Instant::now() + self.timeout;
        loop {
            match TcpStream::connect((Ipv4Addr::LOCALHOST, port)) {
                Ok(stream) => return self.configure(stream),
                Err(_) if Instant::now() < deadline => thread::sleep(POLL),
                Err(e) => return Err(io_err(format!("connecting to port {port}"))(e)),
            }
        }
    }

    fn accept(&self, listener: &TcpListener) -> Result<TcpStream, Failure> {
        let deadline = Instant::now() + self.timeout;
        loop {
            match listener.accept() {
                Ok((stream, _)) => {
                    // Some platforms pass the listener's non-blocking flag on.
                    stream
                        .set_nonblocking(false)
                        .map_err(io_err("configuring connection"))?;
                    return self.configure(stream);
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    if Instant::now() >= deadline {
                        return Err(Failure::Timeout("waiting for a connection".into()));
                    }
                    thread::sleep(POLL);
                }
                Err(e) => return Err(io_err("accepting connection")(e)),
            }
        }
    }

    fn configure(&self, stream: TcpStream) -> Result<TcpStream, Failure> {
        stream
            .set_read_timeout(Some(self.timeout))
            .and_then(|()| stream.set_write_timeout(Some(self.timeout)))
            .map_err(io_err("configuring connection"))?;
        Ok(stream)
    }

    fn conn(&mut self, name: &str) -> Result<&mut Stream, Failure> {
        self.conns
            .get_mut(name)
            .ok_or_else(|| Failure::Invalid(format!("no connection named {name:?}")))
    }

    /// A connection without TLS, for the steps that need the socket itself.
    fn plain(&mut self, name: &str) -> Result<&mut TcpStream, Failure> {
        match self.conn(name)? {
            Stream::Plain(stream) => Ok(stream),
            _ => Err(Failure::Invalid(format!(
                "this step does not work on the TLS connection {name:?}"
            ))),
        }
    }

    fn secure_accept(&self, tcp: TcpStream, options: &TlsServer) -> io::Result<Stream> {
        let cert = self.file_path(&options.cert).map_err(io::Error::other)?;
        let key = self.file_path(&options.key).map_err(io::Error::other)?;
        tls::accept(tcp, options, &cert, &key)
    }

    fn secure_connect(&self, tcp: TcpStream, options: &TlsClient) -> io::Result<Stream> {
        let ca = self.file_path(&options.ca).map_err(io::Error::other)?;
        let peer = options
            .peer_cert
            .as_deref()
            .map(|path| self.file_path(path))
            .transpose()
            .map_err(io::Error::other)?;
        tls::connect(tcp, options, &ca, peer.as_deref())
    }

    fn saved(&self, name: &str) -> Result<&[u8], Failure> {
        self.saved
            .get(name)
            .map(Vec::as_slice)
            .ok_or_else(|| Failure::Invalid(format!("nothing saved as {name:?}")))
    }

    /// The text checks of `udp_recv`, then its captures.
    fn check_text(
        &mut self,
        got: &[u8],
        prefix: Option<&str>,
        contains: &[String],
        lacks: &[String],
        capture: &[Capture],
    ) -> Result<(), Failure> {
        let text = String::from_utf8_lossy(got);
        let fail = |what: &str, expected: String| Failure::Mismatch {
            what: what.into(),
            expected,
            got: format!("{text:?}"),
        };
        if let Some(prefix) = prefix.map(|p| self.expand(p))
            && !text.starts_with(&prefix)
        {
            return Err(fail(
                "the datagram starts differently",
                format!("{prefix:?}"),
            ));
        }
        for part in contains.iter().map(|part| self.expand(part)) {
            if !text.contains(&part) {
                return Err(fail("text missing from the datagram", format!("{part:?}")));
            }
        }
        for part in lacks.iter().map(|part| self.expand(part)) {
            if text.contains(&part) {
                return Err(fail(
                    "unwanted text in the datagram",
                    format!("no {part:?}"),
                ));
            }
        }
        for wanted in capture {
            let after = self.expand(&wanted.after);
            let value = text.split_once(&after).map(|(_, rest)| {
                let end = match &wanted.until {
                    Some(until) => rest.find(until.as_str()),
                    None => rest.find(['\r', '\n']),
                };
                &rest[..end.unwrap_or(rest.len())]
            });
            match value {
                Some(value) if !value.is_empty() => {
                    self.captured.insert(wanted.name.clone(), value.to_string());
                }
                _ => return Err(fail("nothing to capture", format!("text after {after:?}"))),
            }
        }
        Ok(())
    }

    /// Looks for byte strings anywhere in a datagram.
    fn check_parts(
        &self,
        got: &[u8],
        contains: &[String],
        lacks: &[String],
    ) -> Result<(), Failure> {
        for (parts, wanted) in [(contains, true), (lacks, false)] {
            for part in parts {
                let bytes = parse_hex(&self.expand(part))?;
                if bytes.is_empty() {
                    return Err(Failure::Invalid("an empty hex part".into()));
                }
                if got.windows(bytes.len()).any(|window| window == bytes) != wanted {
                    let (what, expected) = if wanted {
                        ("bytes missing from the datagram", show_hex(&bytes))
                    } else {
                        (
                            "unwanted bytes in the datagram",
                            format!("no {}", show_hex(&bytes)),
                        )
                    };
                    return Err(Failure::Mismatch {
                        what: what.into(),
                        expected,
                        got: show_hex(got),
                    });
                }
            }
        }
        Ok(())
    }

    /// Writes ranges of saved datagrams over `data`.
    fn splice(&self, data: &mut [u8], copy: &[Splice]) -> Result<(), Failure> {
        for part in copy {
            let source = slice(self.saved(&part.saved)?, part.from, part.len).ok_or_else(|| {
                Failure::Invalid("`copy` range outside the saved datagram".into())
            })?;
            range_mut(data, part.to, part.len)?.copy_from_slice(source);
        }
        Ok(())
    }

    /// The digest a `sign` or `verify` entry describes.
    fn digest(&self, data: &[u8], seal: &Seal) -> Result<Vec<u8>, Failure> {
        let mut covered = data
            .get(..seal.over)
            .ok_or_else(|| Failure::Invalid("`over` is longer than the datagram".into()))?
            .to_vec();
        for part in &seal.patch {
            let bytes = parse_hex(&part.hex)?;
            range_mut(&mut covered, part.offset, bytes.len())?.copy_from_slice(&bytes);
        }
        let key = || {
            seal.key
                .as_deref()
                .map(|key| self.expand(key).into_bytes())
                .ok_or_else(|| Failure::Invalid("this hash needs a `key`".into()))
        };
        let mut digest = match seal.hash {
            Hash::Sha1 => keyed::<Hmac<Sha1>>(&key()?, &covered)?,
            Hash::Sha256 => keyed::<Hmac<Sha256>>(&key()?, &covered)?,
            Hash::Crc32 => crc32fast::hash(&covered).to_be_bytes().to_vec(),
        };
        if let Some(mask) = &seal.xor {
            let mask = parse_hex(mask)?;
            for (byte, mask) in digest.iter_mut().zip(mask.iter().cycle()) {
                *byte ^= mask;
            }
        }
        Ok(digest)
    }

    /// Sends one datagram to the socket's peer.
    fn send_datagram(&mut self, sock: &str, data: &[u8]) -> Result<(), Failure> {
        let target = self.datagrams(sock)?;
        let peer = target.peer.ok_or_else(|| {
            Failure::Invalid(format!("{sock} has not received anything to reply to"))
        })?;
        target
            .socket
            .send_to(data, peer)
            .map_err(io_err(format!("sending on {sock}")))?;
        Ok(())
    }

    fn send_to_group(&mut self, sock: &str, data: Vec<u8>) -> Result<(), Failure> {
        let target = self.datagrams(sock)?;
        let group = target
            .group
            .ok_or_else(|| Failure::Invalid(format!("{sock} has not joined a group")))?;
        target
            .socket
            .send_to(&data, group)
            .map_err(io_err(format!("sending on {sock}")))?;
        target.echoes.push(data);
        Ok(())
    }

    /// The bytes a `send` or `expect` step names.
    fn payload(&self, data: Option<&str>, hex: Option<&str>) -> Result<Vec<u8>, Failure> {
        match (data, hex) {
            (Some(text), None) => Ok(self.expand(text).into_bytes()),
            (None, Some(hex)) => parse_hex(&self.expand(hex)),
            _ => Err(Failure::Invalid("give exactly one of data or hex".into())),
        }
    }

    /// The bytes of a datagram: an optional header, then the repeated payload.
    fn datagram(
        &self,
        head: Option<&str>,
        data: Option<&str>,
        hex: Option<&str>,
        repeat: usize,
    ) -> Result<Vec<u8>, Failure> {
        let mut bytes = head.map(parse_hex).transpose()?.unwrap_or_default();
        bytes.extend(self.payload(data, hex)?.repeat(repeat));
        Ok(bytes)
    }

    /// Sends and receives on every part's connection at once, so that a server
    /// has requests from all of them in hand at the same time.
    fn race(&mut self, parts: &[Part]) -> Result<(), Failure> {
        let timeout = self.timeout;
        let mut ready = Vec::new();
        for part in parts {
            if part.expect.is_some() == part.lines.is_some() {
                return Err(Failure::Invalid(
                    "give exactly one of expect or lines".into(),
                ));
            }
            let data = self.expand(&part.send).repeat(part.repeat);
            let expected = part
                .expect
                .as_ref()
                .map(|text| self.expand(text).repeat(part.repeat));
            let prefix = self.expand(&part.prefix);
            let stream = self.plain(&part.conn)?;
            let clone = |stream: &TcpStream| {
                stream
                    .try_clone()
                    .map_err(io_err(format!("cloning {}", part.conn)))
            };
            let (reader, writer) = (clone(stream)?, clone(stream)?);
            ready.push((part, data, expected, prefix, reader, writer));
        }
        let start = Barrier::new(ready.len());
        thread::scope(|scope| {
            let running: Vec<_> = ready
                .into_iter()
                .map(|(part, data, expected, prefix, mut reader, mut writer)| {
                    let start = &start;
                    scope.spawn(move || {
                        let name = part.conn.as_str();
                        thread::scope(|inner| {
                            let sending = inner.spawn(move || {
                                start.wait();
                                writer.write_all(data.as_bytes())
                            });
                            match expected {
                                Some(expected) => {
                                    expect_bytes(&mut reader, name, expected.as_bytes(), timeout)?;
                                }
                                None => {
                                    let count = part.lines.unwrap_or_default();
                                    expect_lines(&mut reader, name, &prefix, count, timeout)?;
                                }
                            }
                            match sending.join() {
                                Ok(sent) => sent.map_err(io_err(format!("sending on {name}"))),
                                Err(_) => Err(Failure::Invalid("sender thread failed".into())),
                            }
                        })
                    })
                })
                .collect();
            running.into_iter().try_for_each(|handle| {
                handle
                    .join()
                    .unwrap_or_else(|_| Err(Failure::Invalid("race thread failed".into())))
            })
        })
    }

    fn process(&mut self, id: &str) -> Result<Process, Failure> {
        self.processes
            .remove(id)
            .ok_or_else(|| Failure::Invalid(format!("no process named {id:?}")))
    }

    fn quic(&mut self) -> Result<&mut Quic, Failure> {
        if self.quic.is_none() {
            self.quic = Some(Quic::new(self.timeout)?);
        }
        self.quic
            .as_mut()
            .ok_or_else(|| Failure::Invalid("QUIC did not start".into()))
    }

    fn step(&mut self, step: &Step) -> Result<(), Failure> {
        match step {
            Step::WriteFile {
                path,
                content,
                hex,
                repeat,
            } => {
                let data = self
                    .payload(content.as_deref(), hex.as_deref())?
                    .repeat(*repeat);
                let target = self.file_path(path)?;
                Self::create_parent(&target)?;
                std::fs::write(target, data).map_err(io_err(format!("writing {path}")))?;
            }
            Step::MakeDir { path } => {
                std::fs::create_dir_all(self.file_path(path)?)
                    .map_err(io_err(format!("creating {path}")))?;
            }
            Step::Symlink { path, target } => {
                let link = self.file_path(path)?;
                Self::create_parent(&link)?;
                symlink(&self.expand(target), &link).map_err(io_err(format!("linking {path}")))?;
            }
            Step::SetMode { path, mode } => {
                let bits = u32::from_str_radix(mode, 8)
                    .map_err(|_| Failure::Invalid(format!("mode {mode:?} is not octal")))?;
                set_mode(&self.file_path(path)?, bits)
                    .map_err(io_err(format!("setting the mode of {path}")))?;
            }
            Step::SetMtime { path, unix } => {
                let time = std::time::UNIX_EPOCH
                    .checked_add(Duration::from_secs(*unix))
                    .ok_or_else(|| Failure::Invalid(format!("time {unix} is out of range")))?;
                let path_on_disk = self.file_path(path)?;
                // A folder cannot be opened for writing, only for reading.
                let is_dir = path_on_disk.is_dir();
                std::fs::File::options()
                    .read(is_dir)
                    .write(!is_dir)
                    .open(path_on_disk)
                    .and_then(|file| file.set_modified(time))
                    .map_err(io_err(format!("setting the time of {path}")))?;
            }
            Step::ExpectFile {
                path,
                content,
                hex,
                repeat,
                zlib,
            } => {
                let expected = self
                    .payload(content.as_deref(), hex.as_deref())?
                    .repeat(*repeat);
                let mut got = std::fs::read(self.file_path(path)?)
                    .map_err(io_err(format!("reading {path}")))?;
                if *zlib {
                    got = inflate(&got).map_err(io_err(format!("inflating {path}")))?;
                }
                if got != expected {
                    return Err(Failure::Mismatch {
                        what: format!("wrong contents in {path}"),
                        expected: show(&expected),
                        got: show(&got),
                    });
                }
            }
            Step::ExpectFileAt {
                path,
                len,
                at,
                sha1_trailer,
            } => {
                let got = std::fs::read(self.file_path(path)?)
                    .map_err(io_err(format!("reading {path}")))?;
                check_file_at(path, &got, *len, at, *sha1_trailer)?;
            }
            Step::ExpectExecutable { path, executable } => {
                let found = is_executable(&self.file_path(path)?)
                    .map_err(io_err(format!("reading the mode of {path}")))?;
                if found != *executable {
                    return Err(Failure::Mismatch {
                        what: format!("wrong executable bit on {path}"),
                        expected: executable.to_string(),
                        got: found.to_string(),
                    });
                }
            }
            Step::ExpectSymlink { path, target } => {
                let found = std::fs::read_link(self.file_path(path)?)
                    .map_err(io_err(format!("reading the link {path}")))?;
                let target = self.expand(target);
                if found != Path::new(&target) {
                    return Err(Failure::Mismatch {
                        what: format!("wrong link target in {path}"),
                        expected: target,
                        got: found.display().to_string(),
                    });
                }
            }
            Step::ExpectDir { path, entries } => {
                let listing = std::fs::read_dir(self.file_path(path)?)
                    .and_then(|found| {
                        found
                            .map(|e| e.map(|e| e.file_name().to_string_lossy().into_owned()))
                            .collect::<io::Result<Vec<_>>>()
                    })
                    .map_err(io_err(format!("listing {path}")))?;
                let mut got = listing;
                got.sort();
                let mut expected = entries.clone();
                expected.sort();
                if got != expected {
                    return Err(Failure::Mismatch {
                        what: format!("wrong entries in {path}"),
                        expected: format!("{expected:?}"),
                        got: format!("{got:?}"),
                    });
                }
            }
            Step::Run {
                args,
                env,
                stdin,
                stdin_repeat,
                check,
            } => {
                let process = self.start(args, env, stdin, *stdin_repeat, false)?;
                self.finish(process, check)?;
            }
            Step::Spawn {
                id,
                args,
                env,
                stdin,
                stdin_repeat,
                stdin_open,
            } => {
                let process = self.start(args, env, stdin, *stdin_repeat, *stdin_open)?;
                self.processes.insert(id.clone(), process);
            }
            Step::StdinSend { id, data, hex } => {
                let data = self.payload(data.as_deref(), hex.as_deref())?;
                self.open_stdin(id)?
                    .as_mut()
                    .ok_or_else(|| closed_stdin(id))?
                    .write_all(&data)
                    .map_err(io_err(format!("writing standard input of {id}")))?;
            }
            Step::StdinClose { id } => {
                self.open_stdin(id)?
                    .take()
                    .ok_or_else(|| closed_stdin(id))?;
            }
            Step::ExpectStdout { id, data, hex } => {
                let expected = self.payload(data.as_deref(), hex.as_deref())?;
                let mut process = self.process(id)?;
                let result = self.expect_stdout(&mut process, id, &expected);
                self.processes.insert(id.clone(), process);
                result?;
            }
            Step::AwaitStderr { id, text } => {
                let mut process = self.process(id)?;
                let result = self.await_stderr(&mut process, &self.expand(text));
                self.processes.insert(id.clone(), process);
                result?;
            }
            Step::Wait { id, check } => {
                let process = self.process(id)?;
                self.finish(process, check)?;
            }
            Step::Interrupt { id } => {
                let process = self.process(id)?;
                let mut kill = Command::new("kill");
                kill.args(["-INT", &process.child.id().to_string()]);
                let status = spawn(&mut kill)
                    .and_then(|mut child| child.wait())
                    .map_err(io_err("running kill"))?;
                self.processes.insert(id.clone(), process);
                if !status.success() {
                    return Err(Failure::Invalid(format!("could not interrupt {id:?}")));
                }
            }
            // Dropping a process kills it with SIGKILL and reaps it.
            Step::Kill { id } => drop(self.process(id)?),
            Step::Listen { id, port } => {
                let port = self.port_of(port.as_deref())?;
                let listener =
                    TcpListener::bind((Ipv4Addr::LOCALHOST, port)).map_err(io_err("listening"))?;
                listener
                    .set_nonblocking(true)
                    .map_err(io_err("configuring listener"))?;
                self.listeners.insert(id.clone(), listener);
            }
            Step::Stall { id, port } => {
                let port = self.port_of(port.as_deref())?;
                let stalled = stall(port).map_err(io_err(format!("stalling port {port}")))?;
                self.stalled.insert(id.clone(), stalled);
            }
            Step::Accept { conn, on, tls } => {
                let listener = self
                    .listeners
                    .get(on)
                    .ok_or_else(|| Failure::Invalid(format!("no listener named {on:?}")))?;
                let tcp = self.accept(listener)?;
                let stream = match tls {
                    None => Some(Stream::Plain(tcp)),
                    Some(options) => handshake(
                        conn,
                        options.fails.as_deref(),
                        self.secure_accept(tcp, options),
                    )?,
                };
                if let Some(stream) = stream {
                    self.conns.insert(conn.clone(), stream);
                }
            }
            Step::Connect { conn, port, tls } => {
                let tcp = self.connect(self.port_of(port.as_deref())?)?;
                let stream = match tls {
                    None => Some(Stream::Plain(tcp)),
                    Some(options) => handshake(
                        conn,
                        options.fails.as_deref(),
                        self.secure_connect(tcp, options),
                    )?,
                };
                if let Some(stream) = stream {
                    self.conns.insert(conn.clone(), stream);
                }
            }
            Step::StartTls { conn, tls } => {
                let tcp = self
                    .plain(conn)?
                    .try_clone()
                    .map_err(io_err(format!("upgrading {conn}")))?;
                self.conns.remove(conn);
                let stream = handshake(conn, tls.fails.as_deref(), self.secure_connect(tcp, tls))?;
                if let Some(stream) = stream {
                    self.conns.insert(conn.clone(), stream);
                }
            }
            Step::MakeCa { id, path } => {
                let authority = tls::authority(id).map_err(io_err("making a certificate"))?;
                let path = self.file_path(path)?;
                Self::create_parent(&path)?;
                std::fs::write(&path, authority.pem()).map_err(io_err("writing a certificate"))?;
                self.authorities.insert(id.clone(), authority);
            }
            Step::MakeCert {
                ca,
                names,
                cert,
                key,
            } => {
                let authority = self
                    .authorities
                    .get(ca)
                    .ok_or_else(|| Failure::Invalid(format!("no authority named {ca:?}")))?;
                let names: Vec<String> = names.iter().map(|n| self.expand(n)).collect();
                let (cert_pem, key_pem) =
                    tls::leaf(authority, &names).map_err(io_err("making a certificate"))?;
                for (path, pem) in [(cert, cert_pem), (key, key_pem)] {
                    let path = self.file_path(path)?;
                    Self::create_parent(&path)?;
                    std::fs::write(&path, pem).map_err(io_err("writing a certificate"))?;
                }
            }
            Step::Send {
                conn,
                data,
                hex,
                repeat,
                copy,
            } => {
                let mut data = self
                    .payload(data.as_deref(), hex.as_deref())?
                    .repeat(*repeat);
                self.splice(&mut data, copy)?;
                let stream = self.conn(conn)?;
                stream
                    .write_all(&data)
                    .and_then(|()| stream.flush())
                    .map_err(io_err(format!("sending on {conn}")))?;
            }
            Step::Recv {
                conn,
                save,
                len,
                at,
            } => {
                let timeout = self.timeout;
                let got = receive_bytes(self.conn(conn)?, conn, *len, timeout)?;
                check_datagram(&got, None, at, None)?;
                self.saved.insert(save.clone(), got);
            }
            Step::ShutdownWrite { conn } => {
                self.conn(conn)?
                    .shutdown_write()
                    .map_err(io_err(format!("shutting down {conn}")))?;
            }
            Step::Expect {
                conn,
                data,
                hex,
                repeat,
            } => {
                let expected = self
                    .payload(data.as_deref(), hex.as_deref())?
                    .repeat(*repeat);
                let timeout = self.timeout;
                expect_bytes(self.conn(conn)?, conn, &expected, timeout)?;
            }
            Step::ExpectLine {
                conn,
                prefix,
                suffix,
                contains,
                save,
                differs_from,
                after,
            } => {
                let timeout = self.timeout;
                let prefix = self.expand(prefix.as_deref().unwrap_or_default());
                let suffix = self.expand(suffix.as_deref().unwrap_or_default());
                let contains: Vec<String> = contains.iter().map(|c| self.expand(c)).collect();
                let line = read_line(self.conn(conn)?, conn, timeout)?;
                let text = String::from_utf8_lossy(&line);
                let body = text.strip_suffix("\r\n");
                let good = body.is_some_and(|body| {
                    body.starts_with(&prefix)
                        && body.ends_with(&suffix)
                        && contains.iter().all(|part| body.contains(part))
                });
                if !good {
                    return Err(Failure::Mismatch {
                        what: format!("unexpected line on {conn}"),
                        expected: format!(
                            "a CRLF line starting {prefix:?}, holding {contains:?}, ending {suffix:?}"
                        ),
                        got: show(&line),
                    });
                }
                if save.is_some() || differs_from.is_some() {
                    let token = match after {
                        Some(after) => text_after(&line, self.expand(after).as_bytes()),
                        None => angle_token(&line),
                    };
                    let token = token.ok_or_else(|| Failure::Mismatch {
                        what: format!("nothing to save on {conn}"),
                        expected: match after {
                            Some(after) => format!("a line holding {after:?}"),
                            None => "a line holding <...>".into(),
                        },
                        got: show(&line),
                    })?;
                    if let Some(name) = differs_from
                        && self.saved(name)? == token
                    {
                        return Err(Failure::Mismatch {
                            what: format!("repeated value on {conn}"),
                            expected: format!("a value unlike the one saved as {name:?}"),
                            got: show(token),
                        });
                    }
                    if let Some(name) = save {
                        self.saved.insert(name.clone(), token.to_vec());
                    }
                }
            }
            Step::ExpectUntil {
                conn,
                until,
                contains,
                lacks,
                max_bytes,
            } => {
                let timeout = self.timeout;
                let until = self.expand(until);
                let contains: Vec<String> = contains.iter().map(|c| self.expand(c)).collect();
                let lacks: Vec<String> = lacks.iter().map(|c| self.expand(c)).collect();
                let limit = max_bytes.unwrap_or(UNTIL_LIMIT);
                let buf = read_until(self.conn(conn)?, conn, until.as_bytes(), limit, timeout)?;
                for needle in &contains {
                    if !contains_bytes(&buf, needle.as_bytes()) {
                        return Err(Failure::Mismatch {
                            what: format!("missing expected text on {conn}"),
                            expected: format!("bytes holding {needle:?}"),
                            got: show(&buf),
                        });
                    }
                }
                for forbidden in &lacks {
                    if contains_bytes(&buf, forbidden.as_bytes()) {
                        return Err(Failure::Mismatch {
                            what: format!("found forbidden text on {conn}"),
                            expected: format!("bytes without {forbidden:?}"),
                            got: show(&buf),
                        });
                    }
                }
            }
            Step::SendMd5 {
                conn,
                saved,
                append,
                before,
                after,
            } => {
                let mut hash = Md5::new();
                hash.update(self.saved(saved)?);
                hash.update(self.expand(append));
                let digest: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
                let line = format!("{}{digest}{}", self.expand(before), self.expand(after));
                self.conn(conn)?
                    .write_all(line.as_bytes())
                    .map_err(io_err(format!("sending on {conn}")))?;
            }
            Step::SendSha1 {
                conn,
                saved,
                append,
                before,
                after,
            } => {
                let mut hash = Sha1::new();
                hash.update(self.saved(saved)?);
                hash.update(self.expand(append));
                let digest = BASE64.encode(hash.finalize());
                let line = format!("{}{digest}{}", self.expand(before), self.expand(after));
                self.conn(conn)?
                    .write_all(line.as_bytes())
                    .map_err(io_err(format!("sending on {conn}")))?;
            }
            Step::ExpectMasked {
                conn,
                head,
                data,
                hex,
                repeat,
                save,
                differs_from,
            } => {
                let head = parse_hex(&self.expand(head))?;
                let expected = self
                    .payload(data.as_deref(), hex.as_deref())?
                    .repeat(*repeat);
                let timeout = self.timeout;
                let stream = self.conn(conn)?;
                expect_bytes(stream, conn, &head, timeout)?;
                let key = receive_bytes(stream, conn, 4, timeout)?;
                let mut got = receive_bytes(stream, conn, expected.len(), timeout)?;
                for (byte, key) in got.iter_mut().zip(key.iter().cycle()) {
                    *byte ^= key;
                }
                if got != expected {
                    return Err(Failure::Mismatch {
                        what: format!("unexpected data under the key on {conn}"),
                        expected: show_exact(&expected[..expected.len().min(SHOWN)]),
                        got: show_exact(&got[..got.len().min(SHOWN)]),
                    });
                }
                if let Some(name) = differs_from
                    && self.saved(name)? == key
                {
                    return Err(Failure::Mismatch {
                        what: format!("repeated key on {conn}"),
                        expected: format!("a key unlike the one saved as {name:?}"),
                        got: show_hex(&key),
                    });
                }
                if let Some(name) = save {
                    self.saved.insert(name.clone(), key);
                }
            }
            Step::Exchange {
                conn,
                send,
                expect,
                repeat,
            } => {
                let data = self.expand(send).repeat(*repeat);
                let expected = self.expand(expect).repeat(*repeat);
                let timeout = self.timeout;
                let stream = self.plain(conn)?;
                let mut writer = stream
                    .try_clone()
                    .map_err(io_err(format!("cloning {conn}")))?;
                thread::scope(|scope| {
                    let sending = scope.spawn(move || writer.write_all(data.as_bytes()));
                    expect_bytes(stream, conn, expected.as_bytes(), timeout)?;
                    match sending.join() {
                        Ok(sent) => sent.map_err(io_err(format!("sending on {conn}"))),
                        Err(_) => Err(Failure::Invalid("sender thread failed".into())),
                    }
                })?;
            }
            Step::Race { parts } => self.race(parts)?,
            Step::Transfer {
                from,
                to,
                data,
                repeat,
                delay_ms,
            } => {
                let data = self.expand(data).repeat(*repeat);
                let timeout = self.timeout;
                let mut writer = self
                    .plain(from)?
                    .try_clone()
                    .map_err(io_err(format!("cloning {from}")))?;
                let reader = self.plain(to)?;
                thread::scope(|scope| {
                    let bytes = data.as_bytes();
                    let sending = scope.spawn(move || writer.write_all(bytes));
                    thread::sleep(Duration::from_millis(*delay_ms));
                    expect_bytes(reader, to, bytes, timeout)?;
                    match sending.join() {
                        Ok(sent) => sent.map_err(io_err(format!("sending on {from}"))),
                        Err(_) => Err(Failure::Invalid("sender thread failed".into())),
                    }
                })?;
            }
            Step::ExpectUnordered { conn, messages } => {
                let messages = messages
                    .iter()
                    .map(|message| {
                        let mut bytes = parse_hex(&self.expand(&message.hex))?;
                        if let Some(body) = &message.body {
                            bytes.extend(parse_hex(&self.expand(body))?.repeat(message.repeat));
                        }
                        Ok(bytes)
                    })
                    .collect::<Result<Vec<_>, Failure>>()?;
                let timeout = self.timeout;
                expect_unordered(self.conn(conn)?, conn, messages, timeout)?;
            }
            Step::Fill {
                conn,
                data,
                limit,
                ms,
            } => {
                let pattern = self.expand(data);
                let timeout = self.timeout;
                let stall = Duration::from_millis((*ms).max(1)).min(timeout);
                let stream = self.plain(conn)?;
                let filled = fill(stream, conn, pattern.as_bytes(), *limit, stall)?;
                stream
                    .set_write_timeout(Some(timeout))
                    .map_err(io_err("configuring connection"))?;
                self.filled.insert(conn.clone(), filled);
            }
            Step::Drain { conn } => {
                let filled = self
                    .filled
                    .remove(conn)
                    .ok_or_else(|| Failure::Invalid(format!("nothing filled on {conn:?}")))?;
                drain_filled(self.plain(conn)?, conn, &filled)?;
            }
            Step::Pause { ms } => thread::sleep(Duration::from_millis(*ms)),
            Step::ExpectEof {
                conn,
                within_ms,
                truncated,
            } => {
                let mut byte = [0];
                let timeout = self.timeout;
                let stream = self.conn(conn)?;
                // macOS refuses a new timeout on a socket that is finished in
                // both directions. Such a socket cannot block, so ignore that.
                if let Some(ms) = within_ms {
                    let wait = Duration::from_millis((*ms).max(1)).min(timeout);
                    let _ = stream.tcp().set_read_timeout(Some(wait));
                }
                let secure = stream.is_tls();
                if *truncated && !secure {
                    return Err(Failure::Invalid("truncated needs a TLS connection".into()));
                }
                let read = stream.read(&mut byte);
                if within_ms.is_some() {
                    let _ = stream.tcp().set_read_timeout(Some(timeout));
                }
                match read {
                    Ok(0) if !*truncated => {}
                    Ok(0) => {
                        return Err(Failure::Mismatch {
                            what: format!("{conn} was closed"),
                            expected: "an end without close_notify".into(),
                            got: "close_notify".into(),
                        });
                    }
                    // A peer that closes with bytes still unread resets the
                    // connection. That is closed too.
                    Err(e)
                        if (!secure || *truncated)
                            && matches!(
                                e.kind(),
                                io::ErrorKind::ConnectionReset | io::ErrorKind::UnexpectedEof
                            ) => {}
                    Ok(_) => {
                        return Err(Failure::Mismatch {
                            what: format!("expected {conn} to be closed"),
                            expected: String::new(),
                            got: String::from_utf8_lossy(&byte).into_owned(),
                        });
                    }
                    Err(e) => return Err(io_err(format!("waiting for EOF on {conn}"))(e)),
                }
            }
            Step::ExpectSilence { conn, ms } => {
                let wait = Duration::from_millis((*ms).max(1));
                let timeout = self.timeout;
                let stream = self.conn(conn)?;
                stream
                    .tcp()
                    .set_read_timeout(Some(wait))
                    .map_err(io_err("configuring connection"))?;
                let mut byte = [0];
                let outcome = stream.read(&mut byte);
                stream
                    .tcp()
                    .set_read_timeout(Some(timeout))
                    .map_err(io_err("configuring connection"))?;
                let got = match outcome {
                    Ok(0) => "end of stream".to_owned(),
                    Ok(_) => show_exact(&byte),
                    Err(e)
                        if matches!(
                            e.kind(),
                            io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                        ) =>
                    {
                        return Ok(());
                    }
                    Err(e) => return Err(io_err(format!("listening on {conn}"))(e)),
                };
                return Err(Failure::Mismatch {
                    what: format!("expected {conn} to stay open and quiet"),
                    expected: String::new(),
                    got,
                });
            }
            Step::Close { conn } => {
                self.conns
                    .remove(conn)
                    .ok_or_else(|| Failure::Invalid(format!("no connection named {conn:?}")))?;
            }
            Step::UdpOpen {
                sock,
                port,
                to,
                peer_of,
                from,
            } => {
                let peer = match peer_of {
                    Some(_) if port.is_some() || to.is_some() => {
                        return Err(Failure::Invalid("`peer_of` excludes port and to".into()));
                    }
                    Some(other) => self.datagrams(other)?.peer.ok_or_else(|| {
                        Failure::Invalid(format!("{other} has not received anything"))
                    })?,
                    None => {
                        let to = match to {
                            Some(text) => parse_ipv4(text)?,
                            None => Ipv4Addr::LOCALHOST,
                        };
                        SocketAddr::from((to, self.port_of(port.as_deref())?))
                    }
                };
                let target = match peer {
                    SocketAddr::V4(address) => *address.ip(),
                    SocketAddr::V6(_) => Ipv4Addr::LOCALHOST,
                };
                let local = match from {
                    Some(text) => self.port_of(Some(text))?,
                    None => 0,
                };
                let socket = open_to(target, local).map_err(io_err(format!("opening {sock}")))?;
                let peer = Some(peer);
                self.datagrams
                    .insert(sock.clone(), Datagrams::new(socket, peer));
            }
            Step::UdpJoin { sock, group, port } => {
                let port = self.port_of(port.as_deref())?;
                let group = parse_ipv4(group)?;
                let socket = join(group, port).map_err(io_err(format!("joining {group}")))?;
                let mut joined = Datagrams::new(socket, None);
                joined.group = Some(SocketAddr::from((group, port)));
                self.datagrams.insert(sock.clone(), joined);
            }
            Step::UdpBind { sock, port } => {
                let port = self.port_of(port.as_deref())?;
                let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, port))
                    .map_err(io_err(format!("binding {sock}")))?;
                self.datagrams
                    .insert(sock.clone(), Datagrams::new(socket, None));
            }
            Step::UdpSend {
                sock,
                group,
                data,
                hex,
                repeat,
                head,
                copy,
                add,
                hmac_md5,
                sign,
            } => {
                let mut data =
                    self.datagram(head.as_deref(), data.as_deref(), hex.as_deref(), *repeat)?;
                self.splice(&mut data, copy)?;
                for change in add {
                    add_to(&mut data, change)?;
                }
                if let Some(hmac) = hmac_md5 {
                    write_hmac(&mut data, hmac.offset, self.expand(&hmac.key).as_bytes())?;
                }
                for seal in sign {
                    let digest = self.digest(&data, seal)?;
                    range_mut(&mut data, seal.at, digest.len())?.copy_from_slice(&digest);
                }
                if *group {
                    self.send_to_group(sock, data)?;
                } else {
                    self.send_datagram(sock, &data)?;
                }
            }
            Step::UdpExpect {
                sock,
                data,
                hex,
                repeat,
                head,
            } => {
                let expected =
                    self.datagram(head.as_deref(), data.as_deref(), hex.as_deref(), *repeat)?;
                let timeout = self.timeout;
                let got = self
                    .datagrams(sock)?
                    .receive(timeout)
                    .map_err(io_err(format!("waiting for a datagram on {sock}")))?;
                if got != expected {
                    return Err(datagram_mismatch(sock, &expected, &got));
                }
            }
            Step::UdpRecv {
                sock,
                save,
                len,
                at,
                same,
                differs,
                within_ms,
                from_port_not,
                same_sender,
                verify,
                prefix,
                contains,
                lacks,
                contains_hex,
                lacks_hex,
                capture,
            } => {
                let timeout = within_ms.map_or(self.timeout, |ms| {
                    Duration::from_millis(ms.max(1)).min(self.timeout)
                });
                let banned = match from_port_not {
                    Some(text) => Some(self.port_of(Some(text))?),
                    None => None,
                };
                let target = self.datagrams(sock)?;
                let before = target.peer;
                let got = target
                    .receive(timeout)
                    .map_err(io_err(format!("waiting for a datagram on {sock}")))?;
                check_sender(before, target.peer, banned, *same_sender)?;
                let earlier = match same {
                    Some(same) => Some((same, self.saved(&same.saved)?)),
                    None => None,
                };
                check_datagram(&got, *len, at, earlier)?;
                if let Some(differs) = differs {
                    check_differs(&got, differs, self.saved(&differs.saved)?)?;
                }
                for seal in verify {
                    let expected = self.digest(&got, seal)?;
                    let found = slice(&got, seal.at, expected.len());
                    if found != Some(expected.as_slice()) {
                        return Err(Failure::Mismatch {
                            what: format!("wrong {:?} digest at offset {}", seal.hash, seal.at),
                            expected: show_hex(&expected),
                            got: show_hex(found.unwrap_or(&got)),
                        });
                    }
                }
                self.check_text(&got, prefix.as_deref(), contains, lacks, capture)?;
                self.check_parts(&got, contains_hex, lacks_hex)?;
                self.saved.insert(save.clone(), got);
            }
            Step::UdpReplay { sock, saved, patch } => {
                let mut data = self.saved(saved)?.to_vec();
                for part in patch {
                    let bytes = parse_hex(&part.hex)?;
                    part.offset
                        .checked_add(bytes.len())
                        .and_then(|end| data.get_mut(part.offset..end))
                        .ok_or_else(|| Failure::Invalid("patch outside the datagram".into()))?
                        .copy_from_slice(&bytes);
                }
                self.send_datagram(sock, &data)?;
            }
            Step::QuicConnect { conn, port, tls } => {
                let port = self.port_of(port.as_deref())?;
                let ca = self.file_path(&tls.ca)?;
                self.quic()?.connect(
                    conn,
                    port,
                    &ca,
                    &tls.name,
                    &tls.alpn,
                    tls.fails.as_deref(),
                )?;
            }
            Step::QuicListen {
                id,
                port,
                cert,
                key,
                alpn,
            } => {
                let port = self.port_of(port.as_deref())?;
                let cert = self.file_path(cert)?;
                let key = self.file_path(key)?;
                self.quic()?.listen(id, port, &cert, &key, alpn)?;
            }
            Step::QuicAccept { conn, on } => self.quic()?.accept(conn, on)?,
            Step::QuicOpen {
                conn,
                stream,
                uni,
                blocked,
            } => self.quic()?.open(conn, stream, *uni, *blocked)?,
            Step::QuicAcceptStream { conn, stream } => self.quic()?.accept_stream(conn, stream)?,
            Step::QuicSend {
                stream,
                data,
                hex,
                repeat,
                finish,
            } => {
                let data = self
                    .payload(data.as_deref(), hex.as_deref())?
                    .repeat(*repeat);
                self.quic()?.send(stream, &data, *finish)?;
            }
            Step::QuicExpect {
                stream,
                data,
                hex,
                repeat,
            } => {
                let data = self
                    .payload(data.as_deref(), hex.as_deref())?
                    .repeat(*repeat);
                self.quic()?.expect(stream, &data)?;
            }
            Step::QuicExpectFin { stream } => self.quic()?.expect_fin(stream)?,
            Step::QuicExpectReset { stream, code } => self.quic()?.expect_reset(stream, *code)?,
            Step::QuicExpectStopped { stream, code } => {
                self.quic()?.expect_stopped(stream, *code)?;
            }
            Step::QuicReset { stream, code } => self.quic()?.reset(stream, *code)?,
            Step::QuicStop { stream, code } => self.quic()?.stop(stream, *code)?,
            Step::QuicRebind { conn } => self.quic()?.rebind(conn)?,
            Step::QuicExpectRebound { conn } => self.quic()?.expect_rebound(conn)?,
            Step::QuicClose { conn, code } => self.quic()?.close(conn, *code)?,
            Step::QuicExpectClose { conn, code, reason } => {
                self.quic()?.expect_close(conn, *code, reason.as_deref())?;
            }
            Step::UdpExpectSilence { sock, ms } => {
                let wait = Duration::from_millis((*ms).max(1));
                match self.datagrams(sock)?.receive(wait) {
                    Ok(got) => {
                        return Err(Failure::Mismatch {
                            what: format!("expected no datagram on {sock}"),
                            expected: String::new(),
                            got: show_exact(&got),
                        });
                    }
                    Err(e)
                        if matches!(
                            e.kind(),
                            io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                        ) => {}
                    Err(e) => return Err(io_err(format!("listening on {sock}"))(e)),
                }
            }
        }
        Ok(())
    }
}

/// Runs tests against one binary.
pub struct Runner {
    bin: PathBuf,
    timeout: Duration,
}

impl Runner {
    pub fn new(bin: impl Into<PathBuf>, timeout: Duration) -> Self {
        Self {
            bin: bin.into(),
            timeout,
        }
    }

    /// Runs one test in a fresh directory with a fresh port.
    ///
    /// # Errors
    ///
    /// Returns the first step that fails, numbered from 1.
    pub fn run(&self, test: &Test) -> Result<(), (usize, Failure)> {
        let setup = || -> Result<Context<'_>, Failure> {
            let port = free_ports().map_err(io_err("finding free ports"))?;
            Ok(Context {
                bin: &self.bin,
                timeout: self.timeout,
                dir: tempfile::tempdir().map_err(io_err("creating temp dir"))?,
                port,
                processes: HashMap::new(),
                listeners: HashMap::new(),
                stalled: HashMap::new(),
                conns: HashMap::new(),
                authorities: HashMap::new(),
                datagrams: HashMap::new(),
                saved: HashMap::new(),
                captured: HashMap::new(),
                filled: HashMap::new(),
                quic: None,
            })
        };
        let mut context = setup().map_err(|e| (0, e))?;
        for (index, step) in test.steps.iter().enumerate() {
            context.step(step).map_err(|e| (index + 1, e))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_test_ports_are_neighbours_and_free() {
        let port = free_ports().expect("free ports");
        for offset in 0..PORT_COUNT {
            reserve(port + offset).expect("free");
        }
    }

    #[test]
    fn a_stalled_port_neither_answers_nor_refuses() {
        let port = free_ports().expect("free ports");
        let _stalled = stall(port).expect("stalled port");
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let error = TcpStream::connect_timeout(&address, Duration::from_millis(500))
            .expect_err("no answer");
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    }

    #[test]
    fn read_until_stops_at_delimiter_and_handles_limits_and_eof() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind");
        let addr = listener.local_addr().expect("addr");

        let sender = thread::spawn(move || {
            let mut s = TcpStream::connect(addr).expect("connect");
            s.write_all(b"head\r\n\r\nbody\r\n.\r\nTAIL")
                .expect("write");
        });
        let (mut server, _) = listener.accept().expect("accept");
        let got = read_until(&mut server, "c", b"\r\n.\r\n", 1024, Duration::from_secs(2))
            .expect("read_until");
        assert_eq!(got, b"head\r\n\r\nbody\r\n.\r\n");
        let mut tail = [0u8; 4];
        server.read_exact(&mut tail).expect("tail");
        assert_eq!(&tail, b"TAIL");
        sender.join().expect("join");

        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind");
        let addr = listener.local_addr().expect("addr");
        let sender = thread::spawn(move || {
            let mut s = TcpStream::connect(addr).expect("connect");
            s.write_all(b"short").expect("write");
        });
        let (mut server, _) = listener.accept().expect("accept");
        let err = read_until(&mut server, "c", b"\r\n.\r\n", 1024, Duration::from_secs(2))
            .expect_err("eof");
        assert!(err.to_string().contains("EOF"));
        sender.join().expect("join");

        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind");
        let addr = listener.local_addr().expect("addr");
        let sender = thread::spawn(move || {
            let mut s = TcpStream::connect(addr).expect("connect");
            s.write_all(b"abcdefgh").expect("write");
        });
        let (mut server, _) = listener.accept().expect("accept");
        let err = read_until(&mut server, "c", b"\r\n.\r\n", 4, Duration::from_secs(2))
            .expect_err("limit");
        assert!(err.to_string().contains("exceeded"));
        sender.join().expect("join");
    }

    #[test]
    fn expect_unordered_takes_whole_messages_in_any_order() {
        let exchange = |sent: &'static [u8]| {
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind");
            let addr = listener.local_addr().expect("addr");
            let sender = thread::spawn(move || {
                let mut s = TcpStream::connect(addr).expect("connect");
                s.write_all(sent).expect("write");
            });
            let (mut server, _) = listener.accept().expect("accept");
            let messages = vec![b"ab1".to_vec(), b"ab22".to_vec()];
            let result = expect_unordered(&mut server, "c", messages, Duration::from_secs(2));
            sender.join().expect("join");
            result
        };
        exchange(b"ab1ab22").expect("in order");
        exchange(b"ab22ab1").expect("swapped");
        exchange(b"abab2212").expect_err("mixed");
        exchange(b"ab1ab1").expect_err("repeated");
        exchange(b"ab1").expect_err("missing");
    }
}
