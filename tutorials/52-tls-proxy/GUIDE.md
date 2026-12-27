# 52. TLS terminating proxy: guide

Twelve stages. Stage 1 reads the wire by hand, stage 2 makes certificates, stages 3 to 11 build the proxy, and stage 12 the client. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R7** refer to it.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new portcullis
```

```bash
cd portcullis
```

Add these dependencies to `Cargo.toml`:

```toml
[dependencies]
anyhow = "1.0.105"
clap = { version = "4.6.10", features = ["derive", "env"] }
rcgen = { version = "0.14.12", features = ["x509-parser"] }
serde = { version = "1.0.230", features = ["derive"] }
thiserror = "2.0.24"
tokio = { version = "1.55.0", features = ["rt-multi-thread", "macros", "net", "io-util", "io-std", "time", "sync", "signal"] }
tokio-rustls = "0.26.6"
tokio-util = { version = "0.7.20", features = ["rt"] }
toml = "1.2.3"
tracing = "0.1.45"
tracing-subscriber = { version = "0.3.24", features = ["env-filter"] }
```

| Crate | Why |
|---|---|
| [`tokio-rustls`](https://docs.rs/tokio-rustls) | TLS over tokio streams. It re-exports [`rustls`](https://docs.rs/rustls) as `tokio_rustls::rustls`, so the two versions cannot drift apart |
| [`rcgen`](https://docs.rs/rcgen) | Making certificates and keys. Its `x509-parser` feature lets you load an existing authority again |
| [`tokio`](https://docs.rs/tokio), [`tokio-util`](https://docs.rs/tokio-util) | Runtime, `CancellationToken`, `TaskTracker` |
| [`clap`](https://docs.rs/clap), [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | Command line and configuration |
| [`thiserror`](https://docs.rs/thiserror), [`anyhow`](https://docs.rs/anyhow) | Errors |
| [`tracing`](https://docs.rs/tracing), [`tracing-subscriber`](https://docs.rs/tracing-subscriber) | Logs on stderr |

The default cryptography provider of `rustls` is `aws-lc-rs`, which compiles some C code, so the first build takes a while.

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs     parse arguments, set up logging, choose the exit code
  lib.rs      declares the modules
  hello.rs    decoding a ClientHello; pure, no I/O
  certs.rs    making and loading certificates
  config.rs   file, environment, flags, validation
  route.rs    choosing a route by name; pure
  server.rs   accepting, handshake, limits, shutdown
  pipe.rs     copying between two streams
  proxyline.rs  the PROXY protocol header
  client.rs   the connect command
```

Run the harness from the Draugr repository, pointing it at your binary:

```bash
cargo run -p draugr-harness -- 52 --bin /path/to/portcullis/target/debug/portcullis --stage inspect
```

`--stage` runs every stage up to and including the one named. Run `cargo build` in your project first, and `cargo clippy --all-targets -- -D warnings` often.

## Stage 1: Decode a ClientHello (`inspect`)

### Goal

`portcullis inspect hello.bin` prints what a client is asking for (R1, R2).

### Concepts

A TLS connection starts in plaintext: the client's first message says which name it wants, which protocols and which versions. Read [Records](SPEC.md#records), [Handshake messages](SPEC.md#handshake-messages) and [ClientHello](SPEC.md#clienthello).

There are two layers. Records are envelopes; handshake messages are the letter, and one letter may be cut across several envelopes. So first collect fragments, then parse the joined bytes.

### Steps

1. Set up `clap` with the `inspect` subcommand, a library error type with `thiserror`, and exit codes in `main`.
2. Read the file (or stdin for `-`) with a size bound. [`Read::take`](https://doc.rust-lang.org/std/io/trait.Read.html#method.take) helps.
3. Write a small cursor over `&[u8]`: take one byte, two, three, take `n` bytes, and take a length-prefixed block as a new cursor. Every method returns an error instead of panicking. [`split_first`](https://doc.rust-lang.org/std/primitive.slice.html#method.split_first) and [`split_at_checked`](https://doc.rust-lang.org/std/primitive.slice.html#method.split_at_checked) are what you need.
4. Unwrap records until you have the 4-byte handshake header, then until you have the whole message.
5. Parse the fields in order. A nested block must be used up exactly: leftover bytes mean `malformed`.
6. Keep the parser a function from bytes to a struct, and the printing separate.

A sketch of the interface:

```rust
pub struct Hello {
    pub record_version: u16,
    pub legacy_version: u16,
    // ... the rest of what you print
}

pub fn parse(input: &[u8]) -> Result<Hello, HelloError> {
    todo!()
}
```

### Check

The sample from the specification, as a file:

```bash
echo '160301007901000075 0303 1111111111111111111111111111111111111111111111111111111111111111 00 00021301 0100 004a 00000015001300001061 70702e6578616d706c652e74657374 0010000e000c 02683208687474702f312e31 002b00050403040303 000a00040002001d 000d000400020403 003300020000' | xxd -r -p > hello.bin
```

```bash
cargo run -q -- inspect hello.bin
```

```text
record_version: 0x0301
legacy_version: 0x0303
versions: 0x0304,0x0303
cipher_suites: 1
server_name: app.example.test
alpn: h2,http/1.1
```

Then look at a real one. In one terminal save what arrives:

```bash
nc -l 127.0.0.1 8443 > real.bin
```

In another, start a handshake that will never be answered, and stop it after a second with Ctrl-C:

```bash
openssl s_client -connect 127.0.0.1:8443 -servername app.example.test -alpn h2,http/1.1
```

```bash
cargo run -q -- inspect real.bin
```

### Hints

<details>
<summary>Hint 1</summary>

A "length-prefixed block" method that takes the width of the length (1, 2 or 3 bytes) covers every vector in the message.

</details>

<details>
<summary>Hint 2</summary>

Decide `truncated` versus `malformed` by where you are: running out of bytes in the *file* is truncation; running out inside a block whose length you were told is malformation.

</details>

### Pitfalls

- Indexing a slice (`input[5]`) panics on short input. Forbid yourself from doing it here.
- A record may claim a length far larger than the file. Check before you slice or allocate.
- The extensions block may be absent entirely.

### Go further

Print the cipher suites by name. Write a test that parses every prefix of a valid ClientHello and expects `truncated` each time.

## Stage 2: Certificates (`cert`)

### Goal

`portcullis cert --dir certs --name app.example.test` writes a test authority and a server certificate (R3 to R5).

### Concepts

A client trusts a small set of **certificate authorities**. A server proves who it is with a **certificate**: its public key and names, signed by an authority, plus the matching **private key** it never sends. The names that count are in the *subject alternative name* extension; the common name is ignored ([RFC 9525](https://www.rfc-editor.org/rfc/rfc9525)). **PEM** is the text form, base64 between `-----BEGIN ...-----` lines.

You make your own authority so that you can test without touching anything real. Keep `ca.key` private: anyone holding it can impersonate any name to whoever trusts `ca.pem`.

### Steps

1. Look up [`CertificateParams`](https://docs.rs/rcgen/latest/rcgen/struct.CertificateParams.html), [`KeyPair`](https://docs.rs/rcgen/latest/rcgen/struct.KeyPair.html) and [`Issuer`](https://docs.rs/rcgen/latest/rcgen/struct.Issuer.html). The `is_ca` field and `key_usages` matter for the authority; `extended_key_usages`, `not_before` and `not_after` for the server.
2. Decide what exists. Both authority files: load them. Neither: make them. One: stop.
3. Check every file you are about to create *before* writing any.
4. Create files with [`OpenOptions::create_new`](https://doc.rust-lang.org/std/fs/struct.OpenOptions.html#method.create_new), and key files with mode `0o600` from the start ([`OpenOptionsExt::mode`](https://doc.rust-lang.org/std/os/unix/fs/trait.OpenOptionsExt.html)), not by changing it afterwards.
5. Validate `--stem` so that it cannot climb out of `--dir`.

Print what you wrote, two lines on stdout.

### Check

```bash
cargo run -q -- cert --dir certs --stem app --name app.example.test --name '*.pages.example.test'
```

```bash
openssl x509 -in certs/app.pem -noout -ext subjectAltName
```

```text
X509v3 Subject Alternative Name: 
    DNS:app.example.test, DNS:*.pages.example.test
```

```bash
openssl verify -CAfile certs/ca.pem certs/app.pem
```

```text
certs/app.pem: OK
```

Run `cert` again with the same stem: it must refuse. Then run the harness with `--stage cert`.

### Hints

<details>
<summary>Hint 1</summary>

`CertificateParams::new` takes the names and works out which are IP addresses.

</details>

<details>
<summary>Hint 2</summary>

To reuse an authority, `Issuer` can be built from the authority's PEM certificate and its key pair. That is what the `x509-parser` feature is for.

</details>

### Pitfalls

- A wildcard in a shell must be quoted.
- Without `not_after`, `rcgen` picks a lifetime of centuries. Real clients reject server certificates that live too long.

### Go further

Add `--client` to make certificates for mutual TLS.

## Stage 3: Terminate one connection (`terminate`)

### Goal

With `--cert`, `--key` and `--backend`, clients speak TLS to the proxy and the backend receives plain bytes (R6, R7).

### Concepts

After the handshake, a TLS stream is an ordinary [`AsyncRead`](https://docs.rs/tokio/latest/tokio/io/trait.AsyncRead.html) + [`AsyncWrite`](https://docs.rs/tokio/latest/tokio/io/trait.AsyncWrite.html). The proxy is then the byte relay you already know, with one side encrypted.

`rustls` is **sans-I/O**: it turns bytes into bytes and never touches a socket. `tokio-rustls` does the I/O for it.

A `ServerConfig` holds certificates and settings. Build it once, wrap it in an `Arc`, and share it.

### Steps

1. Load the chain and key with [`CertificateDer`](https://docs.rs/rustls-pki-types/latest/rustls_pki_types/struct.CertificateDer.html) and [`PrivateKeyDer`](https://docs.rs/rustls-pki-types/latest/rustls_pki_types/enum.PrivateKeyDer.html) and the [`PemObject`](https://docs.rs/rustls-pki-types/latest/rustls_pki_types/pem/trait.PemObject.html) trait, found under `tokio_rustls::rustls::pki_types`.
2. Build a [`ServerConfig`](https://docs.rs/rustls/latest/rustls/server/struct.ServerConfig.html) with [`builder_with_provider`](https://docs.rs/rustls/latest/rustls/server/struct.ServerConfig.html#method.builder_with_provider), passing `rustls::crypto::aws_lc_rs::default_provider()`: protocol versions, no client authentication, one certificate chain. (Older examples call `ServerConfig::builder()`, which recent releases mark deprecated.)
3. Add `serve`: bind, log `listening on ...`, accept in a loop, spawn a task per connection.
4. In the task, run the handshake with [`TlsAcceptor`](https://docs.rs/tokio-rustls/latest/tokio_rustls/struct.TlsAcceptor.html), *then* connect to the backend, then copy both ways with [`copy_bidirectional`](https://docs.rs/tokio/latest/tokio/io/fn.copy_bidirectional.html).
5. A failed connection logs and ends its own task. It never ends the server.

### Check

Run a backend that answers with a fixed line:

```bash
while true; do printf 'HTTP/1.1 200 OK\r\nContent-Length: 23\r\nConnection: close\r\n\r\nhello from the backend\n' | nc -l 127.0.0.1 9000; done
```

```bash
cargo run -q -- serve --cert certs/app.pem --key certs/app.key --backend 127.0.0.1:9000
```

```bash
curl --cacert certs/ca.pem --resolve app.example.test:8443:127.0.0.1 https://app.example.test:8443/
```

```text
hello from the backend
```

Then the harness with `--stage terminate`.

### Hints

<details>
<summary>Hint 1</summary>

Accept errors (such as running out of file descriptors) should not end the loop either. Log, sleep briefly, continue.

</details>

### Pitfalls

- Doing the handshake in the accept loop: one slow client then blocks everyone.
- Examples online that call a builder without naming a provider rely on a process-wide default, and panic about a "process-level CryptoProvider" when there is not exactly one.

### Go further

Connect with `openssl s_client -connect 127.0.0.1:8443 -servername app.example.test -CAfile certs/ca.pem` and find the version and cipher in its report.

## Stage 4: Close properly (`close`)

### Goal

Each direction ends on its own, and a cut connection is told apart from a finished one (R8, R9).

### Concepts

Read [Closing](SPEC.md#closing). TCP's FIN is not authenticated: anyone on the path can forge it. `close_notify` is inside the encryption, so it proves the sender really meant to stop.

In `tokio` terms, `shutdown()` on a TLS stream queues `close_notify`, flushes, and then shuts down TCP writing. On the reading side, `tokio-rustls` returns a clean end of stream after `close_notify`, and an [`UnexpectedEof`](https://doc.rust-lang.org/std/io/enum.ErrorKind.html#variant.UnexpectedEof) error if TCP ends without it.

### Steps

1. Work out what `copy_bidirectional` already does when one side reaches end of stream, and what it does on an error. Read its documentation rather than guessing.
2. Recognize the truncation error and log it with the word `truncated`.
3. Make sure that in the error cases you drop the streams *without* calling `shutdown` on the client side.

You will write your own copy loop in stage 10. If you prefer to do it now, do.

### Check

Start an `nc -l 127.0.0.1 9000` backend (without the loop), and the proxy. Then:

```bash
openssl s_client -quiet -no_ign_eof -connect 127.0.0.1:8443 -servername app.example.test -CAfile certs/ca.pem
```

Type a line and see it arrive at `nc`; type a line at `nc` and see it in `openssl`. End each side and watch the other finish. Then the harness with `--stage close`.

### Hints

<details>
<summary>Hint 1</summary>

The error from a copy does not say which side failed. `UnexpectedEof` comes only from the TLS side here, because a plain socket reports end of stream as a read of zero bytes.

</details>

### Pitfalls

- Closing both directions as soon as one ends loses the reply that was still coming.
- Many real clients, `curl` among them, can close without sending `close_notify`, so your warning will appear for them. HTTP survives this because it states the length of what it sends; a protocol that does not would not.

### Go further

Kill `openssl` with `kill -9` while it is connected. What does your log say, and why?

## Stage 5: Configuration (`config`)

### Goal

A TOML file describes routes, flags and environment override it, and `check` validates it all (R10 to R12).

### Concepts

A certificate problem found at startup is an annoyance; found at the first request it is an outage. So load and verify everything before listening, with the same code `check` runs.

Three checks: the files parse; the key belongs to the certificate; the certificate is valid for the route's name.

### Steps

1. Model the file with `serde` and `deny_unknown_fields`. Keep this type separate from the validated settings the server uses.
2. Merge: every setting optional in each source, then pick the first present. `clap`'s `env` attribute covers flags and environment together.
3. Validate names as in [Routes](SPEC.md#routes).
4. Key and certificate: see what [`with_single_cert`](https://docs.rs/rustls/latest/rustls/struct.ConfigBuilder.html#method.with_single_cert) rejects.
5. Name and certificate: [`verify_server_name`](https://docs.rs/rustls/latest/rustls/client/fn.verify_server_name.html) with a [`ParsedCertificate`](https://docs.rs/rustls/latest/rustls/server/struct.ParsedCertificate.html). Think about what name to verify for a wildcard route.
6. Resolve relative paths against the file's folder.

For now `serve` may use the default route only; stage 6 uses the others.

### Check

With the sample file from the specification saved next to your `certs` folder, adjusted to the certificates you have:

```bash
cargo run -q -- check --config portcullis.toml
```

```text
route app.example.test: ok (backend 127.0.0.1:9001)
default: ok (backend 127.0.0.1:9000)
```

Point one route's `key` at `certs/ca.key` and run it again. Then the harness with `--stage config`.

### Hints

<details>
<summary>Hint 1</summary>

`toml` gives you a `Vec` for `[[route]]` in file order.

</details>

<details>
<summary>Hint 2</summary>

A wildcard covers any one label, so verify with a label of your own choosing in place of `*`.

</details>

### Pitfalls

- `Path::join` with an absolute path returns that path, which is what you want here.
- `--proxy-protocol` not given on the command line must not override `true` in the file.

### Go further

Warn when a certificate expires within 14 days. You will need an X.509 parser.

## Stage 6: Choose by name (`sni`)

### Goal

One port, many names, each with its own certificate and backend (R13, R14).

### Concepts

The server must pick a certificate *before* it can answer, which is why the name travels in the clear in `server_name`. `tokio-rustls` lets you stop after the ClientHello: [`LazyConfigAcceptor`](https://docs.rs/tokio-rustls/latest/tokio_rustls/struct.LazyConfigAcceptor.html) gives you a [`ClientHello`](https://docs.rs/rustls/latest/rustls/server/struct.ClientHello.html) to look at, and you then supply the `ServerConfig`.

### Steps

1. Build one `ServerConfig` per route at startup.
2. Write route selection as a pure function from `Option<&str>` to a route, and unit test it.
3. Replace `TlsAcceptor` with `LazyConfigAcceptor`.
4. When there is no route, write the seven alert bytes to the socket. Look at the fields of [`StartHandshake`](https://docs.rs/tokio-rustls/latest/tokio_rustls/struct.StartHandshake.html) to find it.

### Check

```bash
openssl s_client -connect 127.0.0.1:8443 -servername nope.example.test -CAfile certs/ca.pem </dev/null
```

With no `[default]` in the file, the report contains `tlsv1 unrecognized name` (the exact wording depends on your OpenSSL version). Then the harness with `--stage sni`.

### Hints

<details>
<summary>Hint 1</summary>

A `HashMap` for exact names and another for wildcard parents (the part after `*.`) makes selection two lookups. For the second, split the requested name at its first dot.

</details>

### Pitfalls

- `rustls` gives the name as a string that may be in any case.
- `a.b.example.test` must not match `*.example.test`.

### Go further

Let a route list several names.

## Stage 7: Negotiate a protocol (`alpn`)

### Goal

Each route can require an application protocol (R15).

### Concepts

ALPN settles which protocol runs inside the tunnel, such as `h2` or `http/1.1`, with no extra round trip. The proxy does not read the protocol, so only list what the backend really speaks: advertising `h2` for an HTTP/1.1 backend breaks every browser.

### Steps

1. Find the ALPN field of `ServerConfig` and fill it from the route.
2. Test the three cases in [ALPN](SPEC.md#alpn) and see which `rustls` already handles.
3. Log the chosen name and protocol for each connection.

### Check

```bash
openssl s_client -connect 127.0.0.1:8443 -servername app.example.test -alpn h2,http/1.1 -CAfile certs/ca.pem </dev/null | grep ALPN
```

```text
ALPN protocol: http/1.1
```

Then the harness with `--stage alpn`.

### Hints

<details>
<summary>Hint 1</summary>

The protocol names are byte strings, not `String`s.

</details>

### Pitfalls

- The server's order decides, not the client's.

### Go further

Choose the backend by protocol as well as by name.

## Stage 8: Refuse the bad (`refuse`)

### Goal

Old versions, garbage, silence and a dead backend are all handled (R16 to R19).

### Concepts

A TLS port is exposed to anything that can reach it: scanners, plain HTTP, clients that connect and say nothing. Each must cost little and end soon.

A **timeout per read** does not bound a handshake: a client sending one byte every few seconds would reset it forever. Put one deadline around the whole handshake.

### Steps

1. Apply `min_version`. Look at what you pass to [`with_protocol_versions`](https://docs.rs/rustls/latest/rustls/struct.ConfigBuilder.html#method.with_protocol_versions).
2. The version is part of the per-route config, so every route gets the same setting.
3. Wrap the whole handshake, both halves of the lazy accept, in one [`timeout`](https://docs.rs/tokio/latest/tokio/time/fn.timeout.html).
4. Wrap the backend connect in another. On failure, close the client properly.
5. Read the documentation of `LazyConfigAcceptor` on what happens to the alert when the ClientHello is invalid.

### Check

```bash
curl -v http://127.0.0.1:8443/
```

`curl` gets no HTTP response, and your proxy logs why. Then:

```bash
openssl s_client -connect 127.0.0.1:8443 -servername app.example.test -tls1_2 </dev/null
```

with `--min-version 1.3` reports an alert about the protocol version. Then the harness with `--stage refuse`.

### Hints

<details>
<summary>Hint 1</summary>

An `async` block around "accept the hello, pick the route, finish the handshake" gives the timeout a single future to wrap.

</details>

### Pitfalls

- A handshake failure is normal traffic, not an `error`. Log it at `debug` or `warn`, without dumping bytes.

### Go further

Count failed handshakes by kind, and log a summary every minute instead of one line each.

## Stage 9: Say who is calling (`proxy-protocol`)

### Goal

Backends on routes with `proxy_protocol` learn the client's address (R20).

### Concepts

Ending TLS hides the client behind the proxy's address. For HTTP you could add a header, but that means understanding HTTP. The PROXY protocol adds one line in front of the stream instead, for any protocol. The backend must expect it, and must accept it only from your proxy, or anyone could forge an address.

### Steps

1. Write a function from two [`SocketAddr`](https://doc.rust-lang.org/std/net/enum.SocketAddr.html)s to the header line, and unit test it for IPv4 and IPv6.
2. Take the addresses from the accepted TCP stream: [`peer_addr`](https://docs.rs/tokio/latest/tokio/net/struct.TcpStream.html#method.peer_addr) and [`local_addr`](https://docs.rs/tokio/latest/tokio/net/struct.TcpStream.html#method.local_addr).
3. Write it to the backend before copying anything.

### Check

```bash
nc -l 127.0.0.1 9000
```

Run the proxy with `--proxy-protocol` and connect. `nc` shows the line first:

```text
PROXY TCP4 127.0.0.1 127.0.0.1 51234 8443
```

with your own client port. Then the harness with `--stage proxy-protocol`.

### Hints

<details>
<summary>Hint 1</summary>

Ask for both addresses before the TCP stream disappears inside the TLS stream.

</details>

### Pitfalls

- `SocketAddr`'s `Display` writes `ip:port`. The header wants them apart.
- On a dual-stack listener an IPv4 client appears as `::ffff:127.0.0.1`. [`to_canonical`](https://doc.rust-lang.org/std/net/enum.IpAddr.html#method.to_canonical) turns it back.

### Go further

Read about version 2, the binary form, and its extension that carries the server name.

## Stage 10: Limits (`limits`)

### Goal

A cap on connections, and idle ones are closed (R21, R22).

### Concepts

Every connection holds two sockets, buffers and TLS state. Without a cap, a flood ends in "too many open files" for everyone.

"Idle" means nothing moved in **either** direction. A long download with a silent client is not idle. That rules out two separate read timeouts, and `copy_bidirectional` gives you no view of progress, so now you write the copy yourself.

### Steps

1. Use a [`Semaphore`](https://docs.rs/tokio/latest/tokio/sync/struct.Semaphore.html) with `try_acquire_owned`, and move the permit into the connection's task.
2. [`split`](https://docs.rs/tokio/latest/tokio/io/fn.split.html) the TLS stream into halves, and the backend socket too.
3. Each direction: read into a fixed buffer, write it all, **flush**, repeat; at end of stream, `shutdown` the other side's writer and finish.
4. Both directions report activity to one place. A deadline that moves forward on activity ends the whole copy; see [`Sleep::reset`](https://docs.rs/tokio/latest/tokio/time/struct.Sleep.html#method.reset) or a [`watch`](https://docs.rs/tokio/latest/tokio/sync/watch/index.html) channel.
5. An error in one direction stops the other. An orderly end of one does not. [`try_join!`](https://docs.rs/tokio/latest/tokio/macro.try_join.html) has exactly this behavior.
6. On idle, send `close_notify` before dropping.

Make the function generic over its two streams and you can unit test it with [`tokio::io::duplex`](https://docs.rs/tokio/latest/tokio/io/fn.duplex.html) and a paused clock.

### Check

```bash
cargo run -q -- serve --cert certs/app.pem --key certs/app.key --backend 127.0.0.1:9000 --max-connections 1 --idle-timeout 5
```

Connect with `openssl s_client` and wait five seconds. Then the harness with `--stage limits`, which also reruns the closing tests against your new loop.

### Hints

<details>
<summary>Hint 1</summary>

Progress is made by writes as well as reads. A slow receiver that takes one buffer a minute is active.

</details>

<details>
<summary>Hint 2</summary>

For step 6 you need the writer halves to still exist after the copy futures are dropped. Lend them as `&mut`, do not move them in.

</details>

### Pitfalls

- Forgetting `flush` after a write leaves data in the TLS buffer while you wait for the next read, and the connection seems to hang.
- Do not put the semaphore `acquire` in the accept loop if you want extra clients refused rather than queued.

### Go further

Add a per-client-address limit.

## Stage 11: Shut down gracefully (`shutdown`)

### Goal

Ctrl-C stops new connections and lets current ones finish, up to a limit (R23).

### Concepts

A deploy should not cut every user off, and should not wait forever for one.

### Steps

1. Wait for [`ctrl_c`](https://docs.rs/tokio/latest/tokio/signal/fn.ctrl_c.html) in the accept loop with `select!`.
2. Drop the listener, so new connections are refused.
3. Spawn connections on a [`TaskTracker`](https://docs.rs/tokio-util/latest/tokio_util/task/task_tracker/struct.TaskTracker.html), close it, and wait for it with a timeout of `grace`.
4. When the time is up, returning from `main` drops the rest. A [`CancellationToken`](https://docs.rs/tokio-util/latest/tokio_util/sync/struct.CancellationToken.html) lets them close more politely.

### Check

Connect with `openssl s_client`, press Ctrl-C on the proxy, and keep typing. Then the harness with `--stage shutdown`.

### Hints

<details>
<summary>Hint 1</summary>

`TaskTracker::wait` returns only after `close` has been called.

</details>

### Pitfalls

- Create the signal future once, outside the loop.

### Go further

Exit at once on a second Ctrl-C.

## Stage 12: The client (`connect`)

### Goal

`portcullis connect` opens a verified TLS connection and pipes your terminal through it (R24 to R27).

### Concepts

The client side is where TLS earns its keep: it must check that the chain leads to a trusted authority **and** that the certificate names the server it meant to reach. `rustls` does both, given a root store and a name. Never turn verification off to make an error go away.

### Steps

1. Fill a [`RootCertStore`](https://docs.rs/rustls/latest/rustls/struct.RootCertStore.html) from `--ca` and build a [`ClientConfig`](https://docs.rs/rustls/latest/rustls/client/struct.ClientConfig.html), with ALPN from the flags.
2. Make a [`ServerName`](https://docs.rs/rustls-pki-types/latest/rustls_pki_types/enum.ServerName.html) from `--sni` or the host, and connect with [`TlsConnector`](https://docs.rs/tokio-rustls/latest/tokio_rustls/struct.TlsConnector.html).
3. Report the version and protocol: see [`get_ref`](https://docs.rs/tokio-rustls/latest/tokio_rustls/client/struct.TlsStream.html#method.get_ref).
4. Copy stdin to the server and the server to stdout **at the same time**. End of stdin means `shutdown`, not exit.
5. Map the outcomes to the four exit codes.

### Check

With the proxy in front of `nc -l 127.0.0.1 9000`:

```bash
printf 'ping\n' | cargo run -q -- connect 127.0.0.1:8443 --ca certs/ca.pem --sni app.example.test
```

`nc` shows `ping`. Type a reply there, press Enter, then stop `nc` with Ctrl-C: `connect` prints the reply and exits 0.

It also works against the outside world, if you give it your system's roots file (for example `/etc/ssl/cert.pem` on macOS):

```bash
(printf 'HEAD / HTTP/1.1\r\nHost: example.com\r\nConnection: close\r\n\r\n'; sleep 2) | cargo run -q -- connect example.com:443 --ca /etc/ssl/cert.pem --alpn http/1.1
```

The `sleep` keeps standard input open. Without it `connect` sends `close_notify` at once, and many web servers take that as the end of the whole connection rather than of one direction, so you get no reply.

Then the whole harness:

```bash
cargo run -p draugr-harness -- 52 --bin /path/to/portcullis/target/debug/portcullis
```

### Hints

<details>
<summary>Hint 1</summary>

`tokio::join!` of the two directions, on split halves, is enough. Think about what should happen if the server closes while stdin is still open.

</details>

<details>
<summary>Hint 2</summary>

`tokio::io::stdin` reads on a blocking thread that cannot be cancelled. If the program will not exit after the server has closed, look at [`std::process::exit`](https://doc.rust-lang.org/std/process/fn.exit.html) in `main`, after flushing.

</details>

### Pitfalls

- Flush stdout after each chunk, or an interactive session looks frozen.
- A server's alert can arrive on your first *read*, after the handshake call has returned success: a TLS 1.3 client finishes first.

### Go further

Trust the system's roots by default, with [`rustls-native-certs`](https://docs.rs/rustls-native-certs).

## Where to go next

- Reload certificates without restarting, on `SIGHUP`
- Require client certificates on some routes ([`WebPkiClientVerifier`](https://docs.rs/rustls/latest/rustls/server/struct.WebPkiClientVerifier.html))
- Route by name **without** ending TLS, by peeking at the ClientHello with your own parser from stage 1
