# 53. Encrypted DNS forwarder: guide

You write all the code. Each stage adds one behavior, and leaves a program that builds and runs. The [specification](SPEC.md) is the reference for every byte and every rule.

## Setup

Create the project outside the Draugr repository:

```bash
cargo new hush
cd hush
```

```toml
[dependencies]
anyhow = "1.0.105"
base64 = "0.23.1"
clap = { version = "4.6.10", features = ["derive", "env"] }
reqwest = { version = "0.13.5", default-features = false, features = ["rustls-no-provider", "http2"] }
rustls = "0.23.49"
rustls-platform-verifier = "0.7.1"
serde = { version = "1.0.230", features = ["derive"] }
thiserror = "2.0.24"
tokio = { version = "1.55.0", features = ["rt-multi-thread", "macros", "net", "io-util", "time", "sync", "signal"] }
tokio-rustls = "0.26.6"
tokio-util = { version = "0.7.20", features = ["rt"] }
toml = "1.2.3"
tracing = "0.1.45"
tracing-subscriber = "0.3.24"
url = "2.5.9"
```

| Crate | Why |
|-------|-----|
| [`tokio`](https://docs.rs/tokio), [`tokio-util`](https://docs.rs/tokio-util) | The runtime; `CancellationToken` and `TaskTracker` for shutdown |
| [`rustls`](https://docs.rs/rustls), [`tokio-rustls`](https://docs.rs/tokio-rustls) | TLS. You learn to configure it, not to implement it |
| [`rustls-platform-verifier`](https://docs.rs/rustls-platform-verifier) | Verifies certificates the way your operating system does |
| [`reqwest`](https://docs.rs/reqwest) | The HTTP client for DoH. You wrote one in tutorial 14; here HTTP/2 and connection pooling come ready made |
| [`url`](https://docs.rs/url), [`base64`](https://docs.rs/base64) | Upstream URLs and the GET form of DoH |
| [`clap`](https://docs.rs/clap), [`serde`](https://docs.rs/serde), [`toml`](https://docs.rs/toml) | Command line, environment and configuration file |
| [`thiserror`](https://docs.rs/thiserror), [`anyhow`](https://docs.rs/anyhow) | Errors in the library and in the binary |
| [`tracing`](https://docs.rs/tracing), [`tracing-subscriber`](https://docs.rs/tracing-subscriber) | Logs, to standard error |

There is no DNS crate. The little DNS you need, you write.

A layout that works well: `main.rs` (thin), `lib.rs`, `config.rs`, `msg.rs` (pure functions on `&[u8]`, easy to unit test), `upstream.rs` and `server.rs`.

Run the harness from the Draugr repository:

```bash
cargo run -p draugr-harness -- 53 --bin /path/to/hush/target/debug/hush
```

It plays the resolver. It makes its own certificate authority for each test and hands it to your program with `--ca`, so it needs no network.

## Stage 1: Ask one question over TLS (`probe-dot`)

### Goal

`hush probe example.com --upstream tls://... [--ca FILE]` builds a query, sends it over TLS with a length prefix, reads the answer and prints one line (R1, R3, R4, R5, R6).

### Concepts

- TLS gives **secrecy** and **integrity** for a conversation with *someone*. **Authentication** says who. Without it, anyone on the path can be that someone.
- A certificate is trusted if it chains to a **trust anchor** you already have, and names who you meant to reach, in `subjectAltName`.
- **SNI** is the name your client sends in its first TLS message so the server can pick a certificate.
- DoT is DNS-over-TCP inside TLS: nothing new about the bytes.

### Steps

1. Define the command line with `clap` derive: two subcommands sharing some options. `#[command(flatten)]` shares them.
2. Parse the upstream syntax into your own type: scheme, host, port, the IP to connect to, and the original text for printing. Make a wrong combination an error here, so the rest of the program never sees one. A starting point:

   ```rust
   pub fn parse_upstream(text: &str, address: Option<std::net::IpAddr>) -> Result<Upstream, ConfigError> {
       todo!()
   }
   ```

3. Exit with code 2 for every problem you can find before touching the network, including a `--ca` file you cannot read.
4. Build a `rustls::ClientConfig`. With `--ca`, the only roots are the certificates in that file (`RootCertStore`; `rustls_pki_types::pem::PemObject` reads PEM, and is re-exported as `rustls::pki_types`). Without it, use the platform verifier ([`BuilderVerifierExt`](https://docs.rs/rustls-platform-verifier)). Start from `ClientConfig::builder_with_provider`, giving it `rustls::crypto::aws_lc_rs::default_provider()`.
5. Connect a `TcpStream` to the IP, then [`TlsConnector::connect`](https://docs.rs/tokio-rustls/latest/tokio_rustls/struct.TlsConnector.html) with a [`ServerName`](https://docs.rs/rustls-pki-types/latest/rustls_pki_types/enum.ServerName.html) built from the *host*, which may be a name or an IP address.
6. Encode the query: header with `RD`, one question. A name becomes labels; reject an empty label or one over 63 bytes. Unit test this against the bytes in the specification.
7. Write the length and the message in one `write_all`, read the two length bytes, then exactly that many. Put the whole attempt under `tokio::time::timeout`.
8. Read RCODE and ANCOUNT from the header. Check that what came back is a response to *your* question before believing it.

### Check

See the server you are talking to, without your program:

```console
$ openssl s_client -connect 1.1.1.1:853 -servername one.one.one.one -verify_return_error -brief </dev/null
CONNECTION ESTABLISHED
Protocol version: TLSv1.3
...
Verification: OK
...
```

Then yours:

```console
$ cargo run -q -- probe example.com --upstream tls://one.one.one.one,1.1.1.1
tls://one.one.one.one NOERROR answers=2 time=148ms
```

```bash
cargo run -p draugr-harness -- 53 --bin /path/to/hush --stage probe-dot
```

### Hints

<details>
<summary>The url crate and unusual schemes</summary>

`tls` is not a scheme the URL standard knows, so `url` treats the host as an opaque string: `tls://127.0.0.1` gives a "domain" of `127.0.0.1`, and there is no default port. Try parsing the host as an `IpAddr` yourself, after removing the brackets an IPv6 host has.
</details>

<details>
<summary>Reading exactly n bytes</summary>

`AsyncReadExt` has `read_u16` (big-endian) and `read_exact`. Never assume one `read` returns a whole message.
</details>

<details>
<summary>"CryptoProvider" errors or a deprecation warning</summary>

Several crates can supply the cryptography. Passing the provider to the builder avoids both a warning about `ClientConfig::builder` and a panic about no process default.
</details>

### Pitfalls

- `ServerName::try_from("127.0.0.1")` gives an IP address name, and the certificate must then list that IP. Do not special-case it.
- Do not add an "insecure" switch for testing. That is what `--ca` is for.
- A certificate error comes back from `connect` as an `io::Error` whose message holds the reason. Print it.
- The platform verifier may log an error of its own when verification fails; that is expected.

### Go further

Print the negotiated TLS version and cipher suite with `probe --verbose`.

## Stage 2: Ask the same question over HTTPS (`probe-doh`)

### Goal

`https://` upstreams work, with POST by default and GET with `--doh-method get` (R7, R8).

### Concepts

- DoH puts one DNS message in one HTTP exchange. HTTP already provides framing, so there is no length prefix.
- A DNS failure and an HTTP failure are different things: SERVFAIL arrives with status 200.
- An HTTP client does helpful things by default, such as following redirects and using a proxy from the environment. A resolver must not.

### Steps

1. Make the upstream an `enum` with one variant per transport, and give both the same method: take a query, return a response. The rest of the program then never cares which it is.
2. Build one [`reqwest::Client`](https://docs.rs/reqwest/latest/reqwest/struct.ClientBuilder.html) per DoH upstream and keep it: it pools connections. Look up `tls_backend_preconfigured` (hand it your `ClientConfig`), `resolve` (your bootstrap address), `no_proxy`, `redirect` and `https_only`.
3. Set ALPN on the copy of the config you give to `reqwest`: `h2`, then `http/1.1`.
4. Set the DNS ID to 0 in what you send; restore the caller's ID in what you return.
5. For GET, use `base64::engine::general_purpose::URL_SAFE_NO_PAD`.
6. Check status, then content type, then the body: its length (read it in chunks and stop at the limit), `QR`, and the question.

### Check

`curl` can make the same request. Put the 29-byte query in a file first:

```console
$ printf '\x00\x00\x01\x00\x00\x01\x00\x00\x00\x00\x00\x00\x07example\x03com\x00\x00\x01\x00\x01' > q.bin
$ curl -s -D - -o a.bin -H 'accept: application/dns-message' \
    -H 'content-type: application/dns-message' --data-binary @q.bin https://cloudflare-dns.com/dns-query
HTTP/2 200
...
content-type: application/dns-message
...
content-length: 61
$ xxd a.bin
00000000: 0000 8180 0001 0002 0000 0000 0765 7861  .............exa
00000010: 6d70 6c65 0363 6f6d 0000 0100 01c0 0c00  mple.com........
...
$ cargo run -q -- probe example.com --upstream https://cloudflare-dns.com/dns-query,1.1.1.1
https://cloudflare-dns.com/dns-query NOERROR answers=2 time=124ms
```

```bash
cargo run -p draugr-harness -- 53 --bin /path/to/hush --stage probe-doh
```

### Hints

<details>
<summary>"Unknown TLS backend"</summary>

`tls_backend_preconfigured` accepts any type and checks it at run time. The `rustls` your crate uses must be the same version as the one `reqwest` uses: `cargo tree -i rustls` should show one.
</details>

<details>
<summary>Where do the port and address come from?</summary>

The address given to `resolve` may have port 0: the port in the URL is used. With an IP address as the URL host there is nothing to resolve.
</details>

### Pitfalls

- reqwest's error message alone says little. Walk `std::error::Error::source` to print the cause.
- `content-type` may carry parameters. Compare the part before `;`, ignoring case.

### Go further

Log the HTTP version that was negotiated.

## Stage 3: Forward plain DNS (`serve-udp`)

### Goal

`hush serve` answers UDP queries by asking the first upstream (R2, R9, R10, R11, R20's startup line).

### Concepts

- A forwarder does not resolve: it moves messages, and reads only as much of them as it must.
- Everything from a socket is hostile until checked.
- Upstream HTTP caches age answers; the `age` header tells you by how much.

### Steps

1. Add the `serve` options, then the file and environment layers. `clap`'s `env` attribute handles flags versus variables; make every option an `Option` so you can tell "not given" from the default, and fill in from the file afterwards. Use `#[serde(deny_unknown_fields)]`, and check ranges *after* merging.
2. Bind the UDP socket, log `listening on <address>`, and receive with a 65535-byte buffer.
3. Classify each message in one pure function, following the table in the specification:

   ```rust
   pub enum Verdict { Forward, Drop, Reject(u8) }

   pub fn check_query(message: &[u8]) -> Verdict {
       todo!()
   }
   ```

   "The records parse" means: walking ANCOUNT + NSCOUNT + ARCOUNT records from the end of the question lands exactly on the end of the message. To walk a record you need to *skip* a name, which may end in a pointer.
4. Spawn a task for each query to forward, so that a slow upstream does not delay the next datagram.
5. Build FORMERR, NOTIMP and SERVFAIL as the specification gives them.
6. For DoH, apply `age`: visit the TTL of each record except OPT.

### Check

```console
$ cargo run -q -- serve --upstream tls://one.one.one.one,1.1.1.1
```

In another terminal:

```console
$ dig @127.0.0.1 -p 5300 example.com
;; ->>HEADER<<- opcode: QUERY, status: NOERROR, id: 36788
;; flags: qr rd ra ad; QUERY: 1, ANSWER: 2, AUTHORITY: 0, ADDITIONAL: 1
...
;; ANSWER SECTION:
example.com.		290	IN	A	104.20.23.154
example.com.		290	IN	A	172.66.147.243
...
```

```bash
cargo run -p draugr-harness -- 53 --bin /path/to/hush --stage serve-udp
```

`serve` may still dial a new connection for every query at this point; the next stage fixes that.

### Hints

<details>
<summary>Index out of bounds on bad input</summary>

Use `slice::get` everywhere in `msg.rs` and return `Option`. Write a test that feeds every prefix of a valid query to your parser: none may panic.
</details>

<details>
<summary>Comparing questions</summary>

Resolvers may change the case of the letters in a name. `<[u8]>::eq_ignore_ascii_case` compares names; type and class must match exactly.
</details>

### Pitfalls

- Do not log query names at `info` level: the point of the program is privacy.
- On Windows and some Linux setups, `recv_from` can report an error for an earlier send. Log it and carry on; do not exit.

### Go further

Count queries and failures per upstream, and print the totals on shutdown.

## Stage 4: Keep one connection and share it (`pipeline`)

### Goal

Each DoT upstream has one connection that carries many queries at once, survives being closed, and closes itself when idle (R12, R13, R14).

### Concepts

- A TLS handshake costs round trips. Doing one per query would make DNS slow.
- Once requests overlap, the reply to the *second* may come first. You need a table from ID to "who is waiting".
- A connection can die silently: nothing arrives, and no error either.
- The **owner task** pattern from tutorial 50: one task owns the socket, others talk to it through channels.

### Steps

1. Give the upstream a slot holding the current connection, if any, behind a `tokio::sync::Mutex`, so that two queries do not dial twice.
2. Make the connection a task. Its inputs are an `mpsc` channel of frames to send, the socket, a cancellation token and an idle timer. Split the stream with `tokio::io::split`.
3. Keep a shared map from upstream ID to the waiting query and a [`oneshot::Sender`](https://docs.rs/tokio/latest/tokio/sync/oneshot/index.html). Choose IDs that are not in the map. On a response: look up the ID, check the question, send the bytes to the waiter.
4. Whatever ends an attempt, its entry must leave the map. A future that is dropped by a timeout runs no more of its code, so think about `Drop`.
5. When the task ends, drop all senders: each waiter sees an error, and tries once more on a new connection, within the same deadline.
6. When an attempt times out, decide whether the connection is dead using the time of the last thing received.
7. Close with `shutdown()` on the write half, which sends `close_notify`.

### Check

```bash
cargo run -p draugr-harness -- 53 --bin /path/to/hush --stage pipeline
```

By hand, run `serve` with `--idle-ms 2000` and a few `dig`s in a row, with a temporary `info` log line on connect and on close. You should see one connection for all of them, then a close two seconds later.

### Hints

<details>
<summary><code>read_exact</code> inside <code>select!</code></summary>

It is not cancel safe: if another branch wins, the bytes already read are gone. Let a second task read whole messages and send them over a channel; receiving from a channel is cancel safe.
</details>

<details>
<summary>The idle timer keeps firing while queries wait</summary>

"Idle" means no query in flight *and* quiet for `idle_ms`. A `select!` branch can have an `if` condition.
</details>

<details>
<summary>Which lock?</summary>

The map is only touched for a moment and never across an `.await`, so `std::sync::Mutex` is fine. The connection slot is held across a connect, so it needs `tokio`'s.
</details>

### Pitfalls

- Holding a `std` mutex guard across `.await` will not compile in a spawned task, and for good reason.
- A timed-out attempt is not a reason to close a healthy connection that other queries are using.

### Go further

Add the `edns-tcp-keepalive` option ([RFC 7828](https://www.rfc-editor.org/rfc/rfc7828)) and honor the server's idle timeout.

## Stage 5: Serve TCP, and truncate for UDP (`serve-tcp`)

### Goal

Clients can use TCP, with many queries per connection. UDP answers that are too big are truncated (R15, R16).

### Concepts

- UDP answers have a size limit; the `TC` bit tells the client to ask again over TCP.
- A server that answers in completion order must keep reading while it waits.
- Half-close: a client can finish sending and still expect answers.

### Steps

1. Bind a `TcpListener` on the same address, before logging `listening on`.
2. For each connection, run a loop that waits on several things: the next query from a reader task, a finished forward from a [`JoinSet`](https://docs.rs/tokio/latest/tokio/task/struct.JoinSet.html), and the idle time.
3. Stop reading new queries while too many are unanswered. That is backpressure, and the client's TCP window does the rest.
4. When the reader ends, finish what is in the set, then close.
5. Write the truncation function. The client's limit comes from the OPT record in *its* query.

### Check

`google.com`'s TXT records are longer than 512 bytes. With `+noedns`, `dig` advertises no more:

```console
$ dig @127.0.0.1 -p 5300 google.com txt +noedns
;; Truncated, retrying in TCP mode.
;; ->>HEADER<<- opcode: QUERY, status: NOERROR, id: 38695
;; flags: qr rd ra; QUERY: 1, ANSWER: 14, AUTHORITY: 0, ADDITIONAL: 0
```

```bash
cargo run -p draugr-harness -- 53 --bin /path/to/hush --stage serve-tcp
```

### Hints

<details>
<summary><code>join_next</code> on an empty set</summary>

It returns `None` at once, which makes a `select!` loop spin. Disable the branch with a pattern (`Some(x) = ...`) or a condition.
</details>

### Pitfalls

- A client that never reads would block your writes forever: put a time limit on them.
- The truncated reply must still be a well-formed message: fix all the counts.

### Go further

Restart `hush` while a TCP client is connected. Explain what you see, and read about `TIME_WAIT` and `SO_REUSEADDR`.

## Stage 6: Try the next upstream (`failover`)

### Goal

Several upstreams are tried in order; when all fail the client gets SERVFAIL (R17).

### Concepts

- **Deadlines** versus timeouts: one attempt has a single time budget, however many steps it has.
- A SERVFAIL from a resolver is its answer, not a failure of the transport.
- Failover must never weaken security: the next upstream is verified just as strictly.

### Steps

1. Make your forward function loop over the upstreams. Log each failure at `warn`, naming the upstream and the reason, not the query.
2. Make sure `timeout_ms` covers connecting, the handshake and the wait together. `tokio::time::timeout_at` helps.
3. On total failure, answer SERVFAIL, with an OPT record if the query had one.

### Check

The first upstream has nothing listening:

```bash
cargo run -q -- serve --upstream tls://127.0.0.1:1 --upstream tls://one.one.one.one,1.1.1.1
```

`dig` still gets an answer, and you see one warning per query.

```bash
cargo run -p draugr-harness -- 53 --bin /path/to/hush --stage failover
```

### Hints

<details>
<summary>The client gives up first</summary>

`dig` waits 5 seconds. With three dead upstreams at the default limit you would answer after 15. Lower `--timeout-ms` when you experiment.
</details>

### Pitfalls

- An error that says "timed out" from the operating system and your own deadline are different paths; both must move on.

### Go further

Remember a failing upstream for a while and try it last ([RFC 7858 §3.1](https://www.rfc-editor.org/rfc/rfc7858#section-3.1) suggests something like this). Say in your `--help` that you do.

## Stage 7: Hide the size of a query (`padding`)

### Goal

Queries with an OPT record go out padded to a multiple of 128 bytes, and padding never reaches the plaintext side (R18).

### Concepts

- Encryption hides content, not length or timing. "A 47-byte query then a 2 kB answer" can identify a name.
- EDNS(0) options are how DNS grows without changing its header.

### Steps

1. Find the OPT record with your record walker. Only rewrite it if it is the last record.
2. Walk its options (code, length, data), keeping all but Padding (12).
3. If asked to pad, work out how many zero bytes make the whole message a multiple of 128, counting the 4 bytes of the option header. Then fix RDLENGTH.
4. Use one function for both directions:

   ```rust
   /// Removes padding from a trailing OPT record and, with `block`, adds new
   /// padding to the next multiple of it.
   pub fn repad(message: &[u8], block: Option<usize>) -> Vec<u8> {
       todo!()
   }
   ```

5. Unit test the round trip: padding a message and then removing the padding gives back the original.

### Check

```bash
cargo run -p draugr-harness -- 53 --bin /path/to/hush --stage padding
```

`dig` sends an OPT record with a cookie option by default. Log the length of what you send upstream: it should be 128.

### Hints

<details>
<summary>Off by four</summary>

Padding of length zero is still an option of 4 bytes. If the message is 125 bytes before the option header is added, the next multiple of 128 is 256.
</details>

### Pitfalls

- The TTL field of an OPT record is flags. Your `age` code must skip it.
- Options from a server can lie about their lengths. Leave a record you cannot parse alone.

### Go further

Pad responses to 468 bytes if you add a DoT listener of your own ([RFC 8467 §4.1](https://www.rfc-editor.org/rfc/rfc8467#section-4.1)).

## Stage 8: Bounds and a clean exit (`limits`)

### Goal

Work and connections are limited, idle clients are dropped, and Ctrl-C shuts down cleanly (R19, R20, R21).

### Concepts

- Every `spawn` needs a bound, or a flood of queries becomes unbounded memory.
- Shutting down is three steps: stop accepting, let work finish (with a limit), release connections.

### Steps

1. Use a [`Semaphore`](https://docs.rs/tokio/latest/tokio/sync/struct.Semaphore.html) with `try_acquire_owned` for queries in flight, and another for TCP clients. Move the permit into the task.
2. Refuse rather than queue: SERVFAIL for a query, close for a connection.
3. Watch `tokio::signal::ctrl_c()` in your main loop.
4. Tell connection tasks with a `CancellationToken`; wait for them with a [`TaskTracker`](https://docs.rs/tokio-util/latest/tokio_util/task/struct.TaskTracker.html), under a timeout.
5. Close the upstream connections last, after the queries that need them.
6. A port in use must exit with code 1 and a message naming the address (`anyhow::Context`).

### Check

```bash
cargo run -p draugr-harness -- 53 --bin /path/to/hush --stage limits
```

Then run all the stages, and:

```bash
cargo fmt --check
```

```bash
cargo clippy --all-targets -- -D warnings
```

### Hints

<details>
<summary>Ctrl-C is missed or kills the process</summary>

`ctrl_c()` only takes over the signal once it has been polled or awaited. Create the future once, pin it, and select on it *by reference* so that it stays registered.
</details>

<details>
<summary>The process exits before the connection says goodbye</summary>

Cancelling a task does not wait for it. Keep its `JoinHandle` and await it, with a limit.
</details>

### Pitfalls

- A permit dropped too early (before the response is sent) makes the limit meaningless.
- `listener.accept()` can fail repeatedly when file descriptors run out. Pause briefly instead of spinning.

### Go further

Point your operating system's resolver at `hush` for an hour (port 53 needs privileges, and remember how to undo it). Or add a cache, using what you learned in tutorial 31.
