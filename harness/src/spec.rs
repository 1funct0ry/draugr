//! The `stages.toml` format.

use std::collections::BTreeMap;

use serde::Deserialize;

/// Contents of one tutorial's `stages.toml`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StageFile {
    pub name: String,
    #[serde(rename = "stage", default)]
    pub stages: Vec<Stage>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stage {
    pub id: String,
    pub title: String,
    #[serde(rename = "test")]
    pub tests: Vec<Test>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Test {
    /// Include the SPEC.md requirement this test checks.
    pub name: String,
    pub steps: Vec<Step>,
}

/// The text that follows the first `after`, up to the first `until` or else the
/// end of the line. It may not be empty.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Capture {
    pub name: String,
    pub after: String,
    pub until: Option<String>,
}

/// What one connection does in a `race` step. Exactly one of `expect` and
/// `lines` says what comes back.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Part {
    pub conn: String,
    pub send: String,
    /// `send` is written, and `expect` read, this many times in a row.
    #[serde(default = "once")]
    pub repeat: usize,
    pub expect: Option<String>,
    /// Read this many CRLF lines, each starting with `prefix`.
    pub lines: Option<usize>,
    #[serde(default)]
    pub prefix: String,
}

/// Expectations for a finished process.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Check {
    /// Expected exit code.
    #[serde(default)]
    pub exit: i32,
    /// Exact standard output.
    pub stdout: Option<String>,
    #[serde(default)]
    pub stdout_contains: Vec<String>,
    #[serde(default)]
    pub stderr_contains: Vec<String>,
    /// Text that must not appear in standard error.
    #[serde(default)]
    pub stderr_lacks: Vec<String>,
    /// `stdout` is expected this many times in a row.
    #[serde(default = "once")]
    pub stdout_repeat: usize,
    /// Text that must not appear in standard output.
    #[serde(default)]
    pub stdout_lacks: Vec<String>,
    /// Text that must appear in standard output in this order, without overlap.
    #[serde(default)]
    pub stdout_ordered: Vec<String>,
    /// Standard output ends with this.
    pub stdout_suffix: Option<String>,
    /// No line of standard output is longer than this, not counting CR and LF.
    pub stdout_max_line: Option<usize>,
    /// Numbers in standard output that must fall within a range.
    #[serde(default)]
    pub stdout_between: Vec<Between>,
}

/// The number that directly follows the first occurrence of `prefix`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Between {
    pub prefix: String,
    pub min: f64,
    pub max: f64,
}

/// Bytes at a position in a datagram, given as hex pairs.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct At {
    pub offset: usize,
    pub hex: String,
}

/// A range that must equal the same range of an earlier, saved datagram.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Same {
    pub saved: String,
    pub offset: usize,
    pub len: usize,
}

/// Bytes taken from a saved datagram into one about to be sent.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Splice {
    pub saved: String,
    /// Offset in the saved datagram.
    pub from: usize,
    pub len: usize,
    /// Offset in the datagram being sent.
    pub to: usize,
}

/// A number added to four bytes of a datagram about to be sent, read as a
/// big-endian integer that wraps around.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Add {
    pub offset: usize,
    pub value: i64,
}

/// An HMAC-MD5 of the whole datagram, written into it at `offset`. The bytes
/// there count as they stand, normally as zeros.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hmac {
    pub offset: usize,
    pub key: String,
}

/// A digest over the start of a datagram, stored at a position in it: for
/// protocols that sign or checksum bytes a test cannot know in advance.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Seal {
    pub hash: Hash,
    /// The HMAC key, as text. Required for the SHA hashes.
    pub key: Option<String>,
    /// How many bytes, from the start of the datagram, are digested.
    pub over: usize,
    /// Where the digest goes.
    pub at: usize,
    /// Bytes overwritten in a copy of the datagram before it is digested.
    #[serde(default)]
    pub patch: Vec<At>,
    /// Hex bytes XORed over the digest, repeating.
    pub xor: Option<String>,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Hash {
    Sha1,
    Sha256,
    /// CRC-32 as in zlib, big-endian.
    Crc32,
}

/// One message of an `expect_unordered` step: the bytes of `hex`, then the
/// bytes of `body` `repeat` times.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Message {
    pub hex: String,
    pub body: Option<String>,
    #[serde(default = "once")]
    pub repeat: usize,
}

fn once() -> usize {
    1
}

fn yes() -> bool {
    true
}

/// How the harness serves TLS on an accepted connection.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TlsServer {
    /// Files written by `make_cert`.
    pub cert: String,
    pub key: String,
    /// Protocols offered through ALPN, best first.
    #[serde(default)]
    pub alpn: Vec<String>,
    /// The handshake must fail, with an error containing this text.
    pub fails: Option<String>,
}

/// How the harness connects with TLS.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TlsClient {
    /// PEM file of the authority to trust.
    pub ca: String,
    /// The name to verify, sent as SNI.
    pub name: String,
    #[serde(default)]
    pub alpn: Vec<String>,
    /// Send the name in the handshake.
    #[serde(default = "yes")]
    pub sni: bool,
    /// The served certificate must be the one in this PEM file.
    pub peer_cert: Option<String>,
    /// The negotiated ALPN protocol; `""` for none.
    pub expect_alpn: Option<String>,
    /// TLS versions to offer, `"1.2"` and `"1.3"`; both by default.
    #[serde(default)]
    pub versions: Vec<String>,
    /// The handshake must fail, with an error containing this text.
    pub fails: Option<String>,
}

impl Default for Check {
    fn default() -> Self {
        Self {
            exit: 0,
            stdout: None,
            stdout_contains: Vec::new(),
            stderr_contains: Vec::new(),
            stderr_lacks: Vec::new(),
            stdout_repeat: once(),
            stdout_lacks: Vec::new(),
            stdout_ordered: Vec::new(),
            stdout_suffix: None,
            stdout_max_line: None,
            stdout_between: Vec::new(),
        }
    }
}

/// One action. `{port}`, `{port2}`, `{port3}`, `{port4}` and `{dir}` are replaced
/// in strings before use. `{port_hex}` and the like give a port as two hex
/// pairs, for `hex` payloads.
///
/// `port` keys default to `{port}`; give `"{port2}"` to reach a second service.
#[derive(Debug, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub enum Step {
    /// Create a file, and its parent folders, in the test's temporary directory.
    /// The bytes are given as `content` or `hex`, written `repeat` times.
    WriteFile {
        path: String,
        content: Option<String>,
        hex: Option<String>,
        #[serde(default = "once")]
        repeat: usize,
    },
    /// Create a folder in the temporary directory.
    MakeDir {
        path: String,
    },
    /// Create a symbolic link at `path` that points to `target` (Unix only).
    Symlink {
        path: String,
        target: String,
    },
    /// Set a file's or folder's permission bits, given in octal (Unix only).
    SetMode {
        path: String,
        mode: String,
    },
    /// Set the modification time of a file, in seconds since the Unix epoch.
    SetMtime {
        path: String,
        unix: u64,
    },
    /// A file holds exactly these bytes.
    ExpectFile {
        path: String,
        content: Option<String>,
        hex: Option<String>,
        #[serde(default = "once")]
        repeat: usize,
        /// The file is a zlib stream; compare what it inflates to.
        #[serde(default)]
        zlib: bool,
    },
    /// Parts of a binary file, for files that hold something a test cannot
    /// know, such as timestamps.
    ExpectFileAt {
        path: String,
        /// Required length in bytes.
        len: Option<usize>,
        #[serde(default)]
        at: Vec<At>,
        /// The last 20 bytes are the SHA-1 of all the bytes before them.
        #[serde(default)]
        sha1_trailer: bool,
    },
    /// Whether a file's owner may execute it (Unix only).
    ExpectExecutable {
        path: String,
        executable: bool,
    },
    /// A path is a symbolic link pointing to exactly `target` (Unix only).
    ExpectSymlink {
        path: String,
        target: String,
    },
    /// A folder holds exactly these entries, hidden ones included.
    ExpectDir {
        path: String,
        entries: Vec<String>,
    },
    /// Run the binary to completion.
    Run {
        args: Vec<String>,
        #[serde(default)]
        env: BTreeMap<String, String>,
        #[serde(default)]
        stdin: String,
        /// Feed `stdin` this many times in a row.
        #[serde(default = "once")]
        stdin_repeat: usize,
        #[serde(default)]
        check: Check,
    },
    /// Start the binary in the background.
    Spawn {
        id: String,
        args: Vec<String>,
        #[serde(default)]
        env: BTreeMap<String, String>,
        #[serde(default)]
        stdin: String,
        /// Feed `stdin` this many times in a row.
        #[serde(default = "once")]
        stdin_repeat: usize,
        /// Leave standard input open after `stdin`, for `stdin_send`.
        #[serde(default)]
        stdin_open: bool,
    },
    /// Write bytes to the standard input of a process spawned with `stdin_open`.
    StdinSend {
        id: String,
        data: Option<String>,
        hex: Option<String>,
    },
    /// End the standard input of a process spawned with `stdin_open`.
    StdinClose {
        id: String,
    },
    /// The next bytes a spawned process writes to standard output, while it runs.
    ExpectStdout {
        id: String,
        data: Option<String>,
        hex: Option<String>,
    },
    /// Wait until a spawned process has written `text` to standard error.
    AwaitStderr {
        id: String,
        text: String,
    },
    /// Wait for a spawned process to exit.
    Wait {
        id: String,
        #[serde(default)]
        check: Check,
    },
    /// Send SIGINT (Ctrl-C) to a spawned process.
    Interrupt {
        id: String,
    },
    /// Kill a spawned process outright (SIGKILL), as a crash would, and wait
    /// for it to be gone. A later `spawn` may use the `id` again.
    Kill {
        id: String,
    },
    /// Listen on `127.0.0.1`, to play the server for a client.
    Listen {
        id: String,
        port: Option<String>,
    },
    /// Occupy a port so that new connections to it get no answer at all,
    /// as if a firewall dropped them.
    Stall {
        id: String,
        port: Option<String>,
    },
    /// Accept a connection from a listener, with a TLS handshake if `tls`
    /// is given.
    Accept {
        conn: String,
        on: String,
        tls: Option<TlsServer>,
    },
    /// Connect to `127.0.0.1`, retrying until the server is up.
    Connect {
        conn: String,
        port: Option<String>,
        tls: Option<TlsClient>,
    },
    /// Begin a TLS handshake, as the client, on a connection that has so far
    /// been plain, for protocols that switch to TLS part way through.
    StartTls {
        conn: String,
        tls: TlsClient,
    },
    /// Create a certificate authority and write its certificate to `path`.
    MakeCa {
        id: String,
        path: String,
    },
    /// Write a certificate for `names`, signed by the authority `ca`, and its
    /// key.
    MakeCert {
        ca: String,
        names: Vec<String>,
        cert: String,
        key: String,
    },
    /// Write bytes, given as text (`data`) or as hex pairs (`hex`).
    Send {
        conn: String,
        data: Option<String>,
        hex: Option<String>,
        /// Send the bytes this many times in a row.
        #[serde(default = "once")]
        repeat: usize,
        /// Ranges of saved data written over the bytes before they are sent.
        #[serde(default)]
        copy: Vec<Splice>,
    },
    /// Read exactly `len` bytes, check parts of them and keep them, for
    /// binary replies that hold something a test cannot know.
    Recv {
        conn: String,
        save: String,
        len: usize,
        #[serde(default)]
        at: Vec<At>,
    },
    /// Close the sending half of a connection.
    ShutdownWrite {
        conn: String,
    },
    /// Read exactly these bytes, given as `data` or `hex`.
    Expect {
        conn: String,
        data: Option<String>,
        hex: Option<String>,
        /// Expect the bytes this many times in a row.
        #[serde(default = "once")]
        repeat: usize,
    },
    /// Read several messages that may arrive in any order, each of them whole,
    /// for a protocol that lets a server answer as it finishes.
    ExpectUnordered {
        conn: String,
        messages: Vec<Message>,
    },
    /// Read one line ending in CRLF and check parts of it, for lines that
    /// hold something a test cannot know, such as an identifier.
    ExpectLine {
        conn: String,
        /// The line starts with this.
        prefix: Option<String>,
        /// The line, without its CRLF, ends with this.
        suffix: Option<String>,
        #[serde(default)]
        contains: Vec<String>,
        /// Keep the line's first `<...>` token, brackets included, under this name.
        save: Option<String>,
        /// The line's `<...>` token must differ from the one saved under this name.
        differs_from: Option<String>,
        /// Save and compare the rest of the line after this text instead of
        /// the `<...>` token.
        after: Option<String>,
    },
    /// Read until `until` bytes appear at the end of the buffer, then check
    /// substrings that must appear or must not appear.
    ExpectUntil {
        conn: String,
        until: String,
        #[serde(default)]
        contains: Vec<String>,
        #[serde(default)]
        lacks: Vec<String>,
        /// Maximum bytes to read before failing (defaults to 1 MiB).
        max_bytes: Option<usize>,
    },
    /// Send `before`, then the lower-case hex MD5 of a saved value followed by
    /// `append`, then `after`: for answering a challenge the program chose.
    SendMd5 {
        conn: String,
        saved: String,
        #[serde(default)]
        append: String,
        #[serde(default)]
        before: String,
        #[serde(default)]
        after: String,
    },
    /// Send `before`, then the base64 of the SHA-1 of a saved value followed
    /// by `append`, then `after`.
    SendSha1 {
        conn: String,
        saved: String,
        #[serde(default)]
        append: String,
        #[serde(default)]
        before: String,
        #[serde(default)]
        after: String,
    },
    /// Read the bytes of `head`, then a four byte key chosen by the program,
    /// then `data` or `hex` with each byte XORed with the repeating key.
    ExpectMasked {
        conn: String,
        head: String,
        data: Option<String>,
        hex: Option<String>,
        /// The bytes under the key are `data` this many times in a row.
        #[serde(default = "once")]
        repeat: usize,
        /// Keep the four key bytes under this name.
        save: Option<String>,
        /// The key must differ from the one saved under this name.
        differs_from: Option<String>,
    },
    /// Send and expect at the same time, for transfers larger than socket buffers.
    Exchange {
        conn: String,
        send: String,
        expect: String,
        #[serde(default = "once")]
        repeat: usize,
    },
    /// Like `exchange`, but on several connections at the same moment.
    Race {
        parts: Vec<Part>,
    },
    /// Write to one connection while reading the same bytes from another, for
    /// transfers through a program that are larger than socket buffers.
    Transfer {
        from: String,
        to: String,
        data: String,
        /// The data is written, and expected, this many times in a row.
        #[serde(default = "once")]
        repeat: usize,
        /// Start reading only after this long, so that the writer has to wait.
        #[serde(default)]
        delay_ms: u64,
    },
    /// Wait, so that two sends arrive as two reads.
    Pause {
        ms: u64,
    },
    /// The peer closed or reset. A TLS connection must have been ended with
    /// `close_notify`.
    ExpectEof {
        conn: String,
        /// How long to wait, if less than the step time limit.
        within_ms: Option<u64>,
        /// On TLS, require the opposite: the end came without `close_notify`.
        #[serde(default)]
        truncated: bool,
    },
    /// Neither data nor EOF may arrive on a connection for this long.
    ExpectSilence {
        conn: String,
        ms: u64,
    },
    Close {
        conn: String,
    },
    /// Open a UDP socket that sends to `127.0.0.1`, to play a client.
    UdpOpen {
        sock: String,
        port: Option<String>,
        /// Aim at this IPv4 address instead. A multicast address is sent to
        /// over the loopback interface.
        to: Option<String>,
        /// Aim at the last sender of this other socket instead, for a second
        /// sender, or for a peer that answers from a new port.
        peer_of: Option<String>,
        /// Send from this local port instead of one the system chooses, for a
        /// program that treats a well-known source port differently.
        from: Option<String>,
    },
    /// Join an IPv4 multicast group on the loopback interface. The port is
    /// shared, so the program under test can join the same one.
    UdpJoin {
        sock: String,
        group: String,
        port: Option<String>,
    },
    /// Bind a UDP socket on `127.0.0.1`, to play the server for a client.
    UdpBind {
        sock: String,
        port: Option<String>,
    },
    /// Send one datagram, to the server or to whoever sent the last one.
    UdpSend {
        sock: String,
        /// Send to the group a `udp_join` socket joined, from the shared port.
        /// The socket's own copy is discarded when it arrives.
        #[serde(default)]
        group: bool,
        data: Option<String>,
        hex: Option<String>,
        /// The datagram holds the payload this many times in a row.
        #[serde(default = "once")]
        repeat: usize,
        /// Hex bytes put once before the repeated payload, such as a header.
        head: Option<String>,
        /// Ranges of saved datagrams written over the payload, for replies
        /// that must hand back something the program chose.
        #[serde(default)]
        copy: Vec<Splice>,
        /// Applied after `copy`.
        #[serde(default)]
        add: Vec<Add>,
        /// Applied last.
        hmac_md5: Option<Hmac>,
        /// Digests written after everything else, in order.
        #[serde(default)]
        sign: Vec<Seal>,
    },
    /// Receive one datagram holding exactly these bytes.
    UdpExpect {
        sock: String,
        data: Option<String>,
        hex: Option<String>,
        /// The datagram holds the payload this many times in a row.
        #[serde(default = "once")]
        repeat: usize,
        /// Hex bytes expected once before the repeated payload.
        head: Option<String>,
    },
    /// Receive one datagram, check parts of it and keep it for `udp_replay`.
    UdpRecv {
        sock: String,
        save: String,
        /// Required length in bytes.
        len: Option<usize>,
        #[serde(default)]
        at: Vec<At>,
        same: Option<Same>,
        /// A range that must not equal the same range of an earlier datagram.
        differs: Option<Same>,
        /// How long to wait, if less than the step time limit.
        within_ms: Option<u64>,
        /// The sender's port must not be this one.
        from_port_not: Option<String>,
        /// The sender must be the peer the socket already had.
        #[serde(default)]
        same_sender: bool,
        /// Digests the datagram must hold.
        #[serde(default)]
        verify: Vec<Seal>,
        /// The datagram, read as text, starts with this.
        prefix: Option<String>,
        /// Text the datagram must hold.
        #[serde(default)]
        contains: Vec<String>,
        /// Text the datagram must not hold.
        #[serde(default)]
        lacks: Vec<String>,
        /// Byte strings, in hex, that the datagram must hold somewhere, for
        /// binary messages whose parts come in no fixed order.
        #[serde(default)]
        contains_hex: Vec<String>,
        /// Byte strings, in hex, that the datagram must not hold.
        #[serde(default)]
        lacks_hex: Vec<String>,
        /// Parts of a text datagram to keep, for `{$name}` in later strings.
        #[serde(default)]
        capture: Vec<Capture>,
    },
    /// Send a saved datagram, optionally with some bytes overwritten.
    UdpReplay {
        sock: String,
        saved: String,
        #[serde(default)]
        patch: Vec<At>,
    },
    /// Write `data` over and over, reading nothing, until the peer stops taking
    /// it: a write has made no progress for `ms`. Fails if `limit` bytes are
    /// accepted, so that a peer must hold back rather than buffer without end.
    Fill {
        conn: String,
        data: String,
        limit: usize,
        ms: u64,
    },
    /// Read back exactly what the last `fill` on this connection got accepted.
    Drain {
        conn: String,
    },
    /// Connect over QUIC to `127.0.0.1`; `tls` gives the authority, the name,
    /// the protocols offered and, with `fails`, the expected failure.
    QuicConnect {
        conn: String,
        port: Option<String>,
        tls: TlsClient,
    },
    /// Serve QUIC on a port, with files made by `make_cert`.
    QuicListen {
        id: String,
        port: Option<String>,
        cert: String,
        key: String,
        #[serde(default)]
        alpn: Vec<String>,
    },
    QuicAccept {
        conn: String,
        on: String,
    },
    /// Open a stream. With `blocked`, the peer must not permit it yet.
    QuicOpen {
        conn: String,
        stream: String,
        #[serde(default)]
        uni: bool,
        #[serde(default)]
        blocked: bool,
    },
    /// Wait for the peer to open a bidirectional stream.
    QuicAcceptStream {
        conn: String,
        stream: String,
    },
    /// Write to a stream, and end it with FIN if `finish`.
    QuicSend {
        stream: String,
        data: Option<String>,
        hex: Option<String>,
        #[serde(default = "once")]
        repeat: usize,
        #[serde(default)]
        finish: bool,
    },
    QuicExpect {
        stream: String,
        data: Option<String>,
        hex: Option<String>,
        #[serde(default = "once")]
        repeat: usize,
    },
    QuicExpectFin {
        stream: String,
    },
    QuicExpectReset {
        stream: String,
        code: u64,
    },
    QuicExpectStopped {
        stream: String,
        code: u64,
    },
    QuicReset {
        stream: String,
        code: u64,
    },
    QuicStop {
        stream: String,
        code: u64,
    },
    /// Move a client connection to a new local port.
    QuicRebind {
        conn: String,
    },
    /// The peer of an accepted connection has changed its address.
    QuicExpectRebound {
        conn: String,
    },
    QuicClose {
        conn: String,
        #[serde(default)]
        code: u64,
    },
    /// The connection ends, by an application close with `code` or with an
    /// error containing `reason`.
    QuicExpectClose {
        conn: String,
        code: Option<u64>,
        reason: Option<String>,
    },
    /// No datagram may arrive for this long.
    UdpExpectSilence {
        sock: String,
        ms: u64,
    },
}
