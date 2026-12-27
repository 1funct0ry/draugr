# 61. QUIC file transfer: guide

Keep the [specification](SPEC.md) open. Each stage ends with a harness run; earlier stages must keep passing.

## Setup

Create the project **outside** the Draugr repository.

```bash
cargo new quiver
cd quiver
```

```toml
[dependencies]
anyhow = "1"
clap = { version = "4.6", features = ["derive", "env"] }
quinn = { version = "0.11", default-features = false, features = ["runtime-tokio", "rustls-aws-lc-rs"] }
rcgen = { version = "0.14", default-features = false, features = ["aws_lc_rs", "pem"] }
rustls = { version = "0.23", default-features = false, features = ["aws_lc_rs", "std"] }
serde = { version = "1", features = ["derive"] }
sha2 = "0.11"
thiserror = "2"
tokio = { version = "1", features = ["fs", "io-util", "macros", "net", "rt-multi-thread", "signal", "sync", "time"] }
tokio-util = { version = "0.7", features = ["rt"] }
toml = "1"
tracing = "0.1"
tracing-subscriber = { version = "0.3", features = ["env-filter"] }
```

| Crate | Why |
|---|---|
| [`quinn`](https://docs.rs/quinn/0.11) | QUIC: endpoints, connections, streams |
| [`rustls`](https://docs.rs/rustls/0.23) | the TLS 1.3 settings QUIC needs, and reading PEM files |
| [`rcgen`](https://docs.rs/rcgen/0.14) | making a test authority and certificate |
| [`sha2`](https://docs.rs/sha2/0.11) | SHA-256 of files |
| the others | as in earlier tutorials |

All three cryptography users ask for the `aws-lc-rs` provider on purpose (`rustls` has deprecated `ring`, which lacks post-quantum key exchange). If two providers are compiled in, `rustls` cannot choose one by itself and panics.

Start with the layout you know: `main.rs` thin, `lib.rs` declaring modules. A suggestion, not a rule: `cli`, `config`, `wire` (varints and messages, no I/O), `packet` (inspect), `certs`, `server`, `client`, `error`.

## Stage 1: variable-length integers (`varint`)

### Goal

`quiver varint encode` and `decode` work.

### Concepts

Read [Variable-length integers](SPEC.md#variable-length-integers). The idea is that the value says how long it is: two bits of the first byte, then the number. Both programs will use these functions later for every number they send, so put them somewhere with no I/O and test them there.

### Steps

1. Set up `clap` with a subcommand enum, and a `varint` subcommand with its own two actions.
2. Write an encoding function that returns bytes, and a decoding function that takes a slice and returns the value **and** how many bytes it used. The second part matters later, when more fields follow.
3. Give decoding an error for "not enough bytes" that is different from other errors.
4. Parse the hex argument: pairs, with optional spaces. The same helper will read the files of stage 2.
5. Add unit tests for every boundary in the table.

Useful: [`u64::to_be_bytes`](https://doc.rust-lang.org/std/primitive.u64.html#method.to_be_bytes), [`u64::from_be_bytes`](https://doc.rust-lang.org/std/primitive.u64.html#method.from_be_bytes).

### Check

```console
$ quiver varint encode 15293
7b bd
$ quiver varint decode c2197c5eff14e88c
151288809941952652
```

```bash
cargo run -p draugr-harness -- 61 --bin /path/to/quiver --stage varint
```

### Hints

<details>
<summary>Hint 1</summary>

Encoding picks the length first, from the value, then writes the value big-endian into that many bytes and puts the length marker into the top two bits of the first byte.
</details>

<details>
<summary>Hint 2</summary>

Decoding is the reverse: look at one byte to learn the length, check that the slice is that long, then clear the two marker bits before combining.
</details>

### Pitfalls

- 63 fits in one byte; 64 does not. Test both sides of each boundary.
- A value above 2^62-1 has no encoding. Refuse it instead of silently truncating.
- `decode` of the command line must reject left-over bytes, but the function used on a stream must not.

### Go further

- Compare your functions with [`quinn::VarInt`](https://docs.rs/quinn/0.11/quinn/struct.VarInt.html), which you will use for error codes.

## Stage 2: inspecting a packet (`inspect`)

### Goal

`quiver inspect FILE` prints the readable part of a packet header.

### Concepts

Read [Inspecting a packet](SPEC.md#inspecting-a-packet). Some bits and the packet number are encrypted, so no tool without keys can show them. What is left is what a router or a firewall sees. Notice that a short header cannot even be split: the connection ID length is a private agreement.

### Steps

1. Read the file, strip white space, turn hex into bytes.
2. Write a small **cursor** over a byte slice: "give me one byte", "give me `n` bytes", "give me a varint", each returning your truncation error instead of panicking. No indexing with `[]` on data you have not checked.
3. Branch on the first byte, then on the version, then on the packet type, exactly in the order of the tables.
4. Print the lines.
5. Make unit tests from the two dumps in the specification.

### Check

Make `initial.hex` holding `c0 00 00 00 01 08 83 94 c8 f0 3e 51 57 08 00 00 44 9e`:

```console
$ quiver inspect initial.hex
form: long
type: initial
version: 0x00000001
dcid: 8394c8f03e515708
scid: -
token_length: 0
length: 1182
```

```bash
cargo run -p draugr-harness -- 61 --bin /path/to/quiver --stage inspect
```

### Hints

<details>
<summary>Hint 1</summary>

[`slice::split_at_checked`](https://doc.rust-lang.org/std/primitive.slice.html#method.split_at_checked) is all a cursor needs.
</details>

<details>
<summary>Hint 2</summary>

A Retry packet has no length field: the token is whatever remains except the final 16 bytes. Check that there are at least 16.
</details>

### Pitfalls

- A Version Negotiation packet is recognised by its version, before you look at the fixed bit or the type.
- A list of versions must be a whole number of 4-byte entries, and at least one.
- Lengths come from the wire. A huge `token_length` must produce "truncated", not a huge allocation.

### Go further

- Run `sudo tcpdump -i lo0 -x udp port 4433` (`-i lo` on Linux) once stage 4 works, copy the UDP payload of the first datagram into a file and inspect it. Only do this on your own machine.

## Stage 3: certificates (`cert`)

### Goal

`quiver cert` makes a test authority and a server certificate.

### Concepts

QUIC has no unencrypted mode, so even your tests need certificates. You met authorities and names in tutorial 52; here is the same thing in a smaller form.

### Steps

1. Generate a key pair for the authority, and certificate parameters that mark it as a CA. See [`rcgen::CertifiedIssuer`](https://docs.rs/rcgen/0.14/rcgen/struct.CertifiedIssuer.html).
2. Generate a second key pair, parameters carrying the requested names, and sign them with the authority.
3. Before writing anything, check that none of the four files exists (unless `--force`).
4. Write the PEM files, creating the folder. Key files must be readable by their owner only: set the mode when you create the file, not afterwards ([`std::os::unix::fs::OpenOptionsExt`](https://doc.rust-lang.org/std/os/unix/fs/trait.OpenOptionsExt.html)).

### Check

```console
$ quiver cert --dir certs
wrote certs/ca.pem
wrote certs/ca.key
wrote certs/server.pem
wrote certs/server.key
$ quiver cert --dir certs; echo $?
quiver: certs/ca.pem exists; use --force
1
```

```bash
cargo run -p draugr-harness -- 61 --bin /path/to/quiver --stage cert
```

### Hints

<details>
<summary>Hint 1</summary>

Names that look like IP addresses become IP entries in the certificate; `rcgen` does this for you from a list of strings.
</details>

### Pitfalls

- Never add your test authority to your operating system's trusted roots. Your client is told about it with `--ca`.
- A failed second file must not leave you believing the set is complete. Check everything first.

### Go further

- Add `--days` to set an expiry date.

## Stage 4: connections (`handshake`)

### Goal

`quiver serve` completes QUIC handshakes with ALPN `quiver/1`. It does nothing else yet.

### Concepts

- [QUIC in brief](SPEC.md#quic-in-brief)
- A `quinn` [`Endpoint`](https://docs.rs/quinn/0.11/quinn/struct.Endpoint.html) is one UDP socket with a background task that drives it. A server endpoint yields [`Incoming`](https://docs.rs/quinn/0.11/quinn/struct.Incoming.html) connections; each can be accepted or refused.
- `quinn` needs a `rustls` configuration wrapped in [`QuicServerConfig`](https://docs.rs/quinn/0.11/quinn/crypto/rustls/struct.QuicServerConfig.html) or `QuicClientConfig`. QUIC allows only TLS 1.3.

### Steps

1. Read the certificate chain and key with [`PemObject`](https://docs.rs/rustls-pki-types/1/rustls_pki_types/pem/trait.PemObject.html). Failure here is status 2, before you listen.
2. Build a `rustls::ServerConfig` with TLS 1.3 only, no client authentication, your chain, and `alpn_protocols`. Choose the crypto provider explicitly: `builder_with_provider`.
3. Wrap it, make a `quinn::ServerConfig`, make the endpoint, log `listening on ...` with [`Endpoint::local_addr`](https://docs.rs/quinn/0.11/quinn/struct.Endpoint.html#method.local_addr).
4. Loop over [`Endpoint::accept`](https://docs.rs/quinn/0.11/quinn/struct.Endpoint.html#method.accept). Spawn a task per connection that waits for the handshake and logs success or failure. The accept loop must never await a handshake itself.
5. Log when a connection ends, with [`Connection::closed`](https://docs.rs/quinn/0.11/quinn/struct.Connection.html#method.closed).

### Check

```console
$ quiver cert
$ quiver serve
... INFO quiver::server: listening on 127.0.0.1:4433
```

The client comes in the next stage; the harness connects for now.

```bash
cargo run -p draugr-harness -- 61 --bin /path/to/quiver --stage handshake
```

### Hints

<details>
<summary>Hint 1</summary>

A current-thread runtime is not enough for good behaviour: build a multi-threaded one in `main` and keep file and crypto work off the accept loop.
</details>

<details>
<summary>Hint 2</summary>

`quinn` rejects a client with no common ALPN protocol by itself once `alpn_protocols` is not empty.
</details>

### Pitfalls

- A `serve` that reports errors only after the first connection is hard to debug. Load files first.
- Logs go to stderr. Configure the subscriber to write there.

### Go further

- Log the client's address and the negotiated protocol from [`handshake_data`](https://docs.rs/quinn/0.11/quinn/struct.Connection.html#method.handshake_data).

## Stage 5: listing (`list`)

### Goal

The server answers `LIST`, and `quiver list` prints the files.

### Concepts

- [Streams](SPEC.md#quic-in-brief), [framing](SPEC.md#framing-and-notation), [requests](SPEC.md#requests) and [responses](SPEC.md#responses)
- [`Connection::accept_bi`](https://docs.rs/quinn/0.11/quinn/struct.Connection.html#method.accept_bi) and `open_bi` give a [`SendStream`](https://docs.rs/quinn/0.11/quinn/struct.SendStream.html) and a [`RecvStream`](https://docs.rs/quinn/0.11/quinn/struct.RecvStream.html). A stream exists for the other side only after something was sent on it.
- [`SendStream::finish`](https://docs.rs/quinn/0.11/quinn/struct.SendStream.html#method.finish) sends FIN.

### Steps

1. In `wire`, define your request and status types, and write functions that turn them into bytes.
2. Reading is different: bytes arrive in pieces. Write a small async reader over a `RecvStream` with "read one varint", "read exactly `n` bytes" and "expect FIN", which returns a protocol error for early or extra data.
3. Server: a loop on `accept_bi` per connection, one task per stream. Read the op, check for FIN, answer.
4. Build the listing: folder entries that are regular files (do not follow links) with valid names, sorted by bytes.
5. Client: build the TLS client config with only your `--ca` as root, connect, open a stream, send, `finish`, read the response, print.
6. When done, [`Connection::close`](https://docs.rs/quinn/0.11/quinn/struct.Connection.html#method.close) with code 0, then [`Endpoint::wait_idle`](https://docs.rs/quinn/0.11/quinn/struct.Endpoint.html#method.wait_idle) before exiting.
7. Map connection failures to exit status 3.

### Check

```console
$ printf 'alpha\n' > shared/a.txt
$ quiver serve --dir shared &
$ quiver list
6 a.txt
```

```bash
cargo run -p draugr-harness -- 61 --bin /path/to/quiver --stage list
```

### Hints

<details>
<summary>Hint 1</summary>

For a symbolic link, [`DirEntry::file_type`](https://doc.rust-lang.org/std/fs/struct.DirEntry.html#method.file_type) tells you it is a link without following it. `Path::is_file` follows it.
</details>

<details>
<summary>Hint 2</summary>

[`RecvStream::read_exact`](https://docs.rs/quinn/0.11/quinn/struct.RecvStream.html#method.read_exact) reports an early FIN as its own error. `read` returns `None` at FIN.
</details>

<details>
<summary>Hint 3</summary>

`close` only queues a packet. If you exit at once it may never leave, and the server then holds the connection until the idle timeout. That is what `wait_idle` is for.
</details>

### Pitfalls

- A count or length from the server is untrusted input too. Cap it before allocating.
- `read_to_end` needs a limit. Do not use it for file data.
- Reading the directory is blocking work; use `tokio::fs` or [`spawn_blocking`](https://docs.rs/tokio/1/tokio/task/fn.spawn_blocking.html).

### Go further

- Sort and print sizes in human units behind a `--human` flag.

## Stage 6: downloading (`download`)

### Goal

`GET` works with an offset, and `quiver get` writes files safely and resumes.

### Concepts

- [The GET response](SPEC.md#responses) sends the digest **after** the data, so the server can compute it while sending instead of reading the file twice. The digest covers the whole file, including bytes you skip for an offset.
- QUIC already protects packets against damage. What does the digest add? Think about a file that changes while being served, a part file from last week, or a disk that lies.

### Steps

1. Check the name before touching the disk, then open the file without following a link.
2. Read the file in fixed-size pieces. Feed every piece to the hasher; send only the part at or beyond `offset`. See [`sha2::Sha256`](https://docs.rs/sha2/0.11/sha2/struct.Sha256.html) and the `Digest` trait.
3. Client: see whether `.NAME.part` exists, ask for its length, hash what you already have, then append and hash as data arrives.
4. When the digest matches, rename to `NAME`. When it does not, delete the part.
5. Handle `--force` before doing any network work.

### Check

```console
$ mkdir -p out
$ quiver get a.txt -o out
b6a98d9ce9a2d9149288fa3df42d377c3e42737afdcdaf714e33c0a100b51060 6 a.txt
$ shasum -a 256 out/a.txt
b6a98d9ce9a2d9149288fa3df42d377c3e42737afdcdaf714e33c0a100b51060  out/a.txt
```

```bash
cargo run -p draugr-harness -- 61 --bin /path/to/quiver --stage download
```

### Hints

<details>
<summary>Hint 1</summary>

The number of data bytes on the stream is `size - offset`. Read exactly that many, then 32 bytes of digest, then expect FIN.
</details>

<details>
<summary>Hint 2</summary>

A file can grow or shrink while you send it. You announced `size`; send exactly `size - offset` bytes, or give up with a reset code `FAILED`.
</details>

### Pitfalls

- `offset == size` is valid: nothing but the digest follows.
- An interrupted download must leave the part file behind, and must never leave a half file under the real name.
- Do not hold the whole file in memory on either side.

### Go further

- Show progress on stderr, but only when stderr is a terminal ([`IsTerminal`](https://doc.rust-lang.org/std/io/trait.IsTerminal.html)).

## Stage 7: uploading (`upload`)

### Goal

`PUT` and `quiver put` work, including every way an upload can fail.

### Concepts

- [Early answers](SPEC.md#early-answers): a server can reply before the client has finished sending, because the two directions are independent.
- [`RecvStream::stop`](https://docs.rs/quinn/0.11/quinn/struct.RecvStream.html#method.stop) sends `STOP_SENDING`. The client's write then fails with `WriteError::Stopped`.
- Dropping a `RecvStream` also sends `STOP_SENDING`, with code 0. Stop it yourself with the right code.

### Steps

1. Check the name and the size before reading data. On refusal: status, `finish`, `stop(REFUSED)`.
2. Write into a new hidden temporary file in the served folder, hashing as you go.
3. Require exactly `size` bytes, 32 digest bytes and FIN. Compare, then rename.
4. Make sure the temporary file is removed on **every** other path out, including a client reset and a cancelled task. A small type with a `Drop` implementation is the usual way.
5. Client: compute the digest while sending. If a write fails because the stream was stopped, still read the response.

### Check

```console
$ quiver put notes.txt
... 12 notes.txt
$ quiver serve --max-size 5 &
$ quiver put notes.txt; echo $?
notes.txt: server refused: too large
quiver: some transfers failed
1
```

```bash
cargo run -p draugr-harness -- 61 --bin /path/to/quiver --stage upload
```

### Hints

<details>
<summary>Hint 1</summary>

Give temporary files a name that starts with `.` so that `LIST` and `GET` cannot see them, and make it unique per upload: two uploads of one name may run at once.
</details>

<details>
<summary>Hint 2</summary>

Use [`OpenOptions::create_new`](https://doc.rust-lang.org/std/fs/struct.OpenOptions.html#method.create_new) so an existing file is never reused.
</details>

### Pitfalls

- `rename` within one folder is atomic; copying into place is not.
- A `Drop` cleanup must not delete the file after it has been renamed.
- A client that stops reading responses must not make your server wait forever: that is stage 9.

### Go further

- Add a `--no-clobber` server option and a new status. Change the specification first.

## Stage 8: many streams (`streams`)

### Goal

Several files move at once over one connection, within the server's stream limit.

### Concepts

- [Streams and flow control](SPEC.md#quic-in-brief): open streams cost credit that the server gives.
- Head-of-line blocking: compare this with tutorial 7's one-request-per-connection design, or HTTP/1.1.
- [`TransportConfig::max_concurrent_bidi_streams`](https://docs.rs/quinn/0.11/quinn/struct.TransportConfig.html#method.max_concurrent_bidi_streams) and `max_concurrent_uni_streams`.

### Steps

1. Server: put your transport settings in the server config: `--max-streams` bidirectional, zero unidirectional. Make sure the accept loop only spawns, never serves.
2. Client: for each file in argument order, open a stream and **send its request**, then hand the stream to a task. Do not wait for any response first.
3. `open_bi` waits when you are out of credit. That wait must not stop the streams already open from being read.
4. Collect results in argument order; one failure does not cancel the rest. [`JoinSet`](https://docs.rs/tokio/1/tokio/task/struct.JoinSet.html) returns results as they finish, so carry the index with each.

### Check

```console
$ quiver get a.txt b.txt c.txt -o out
```

The harness holds back the answers to prove that all requests are on the wire first.

```bash
cargo run -p draugr-harness -- 61 --bin /path/to/quiver --stage streams
```

### Hints

<details>
<summary>Hint 1</summary>

If `--max-streams 1` with two files hangs, you are waiting to open the second stream before anybody is reading the first response. Who returns credit, and what must happen first?
</details>

<details>
<summary>Hint 2</summary>

Run the loop that opens streams and the tasks that finish them at the same time, not one phase after the other.
</details>

### Pitfalls

- Stream credit returns only after a stream is finished in **both** directions.
- Do not spawn an unbounded number of tasks for thousands of file names; the stream limit already bounds the work in flight if you open and spawn in step.

### Go further

- Give `--priority` to a file with [`SendStream::set_priority`](https://docs.rs/quinn/0.11/quinn/struct.SendStream.html#method.set_priority) and watch the finishing order.

## Stage 9: timeouts and limits (`limits`)

### Goal

A stuck stream or connection cannot hold resources forever, and the server refuses more connections than it can serve.

### Concepts

- [Timing](SPEC.md#timing): there are two clocks. The idle timeout is for the connection and is `quinn`'s job; the progress timeout is for a stream and is yours.
- A transfer may take hours and be healthy. So you limit the time **without progress**, not the total time.

### Steps

1. Wrap each read and each write in [`tokio::time::timeout`](https://docs.rs/tokio/1/tokio/time/fn.timeout.html). On expiry, [`SendStream::reset`](https://docs.rs/quinn/0.11/quinn/struct.SendStream.html#method.reset) and `stop` with `TIMEOUT`.
2. Write large data in pieces, so that each piece has its own deadline.
3. Set [`max_idle_timeout`](https://docs.rs/quinn/0.11/quinn/struct.TransportConfig.html#method.max_idle_timeout) on both sides, and `keep_alive_interval` on the client.
4. Count open connections. At the limit, call [`Incoming::refuse`](https://docs.rs/quinn/0.11/quinn/struct.Incoming.html#method.refuse) without starting a handshake. A [`Semaphore`](https://docs.rs/tokio/1/tokio/sync/struct.Semaphore.html) permit that lives as long as the connection task makes the count right on every path.
5. Client: the same per-step timeout, and one for connecting, giving status 3.

### Check

```console
$ quiver serve --max-connections 1 &
```

The harness opens two connections and expects the second to be refused.

```bash
cargo run -p draugr-harness -- 61 --bin /path/to/quiver --stage limits
```

### Hints

<details>
<summary>Hint 1</summary>

`try_acquire_owned` never waits, which is what a refusal needs.
</details>

<details>
<summary>Hint 2</summary>

One helper that takes a future and a description, and turns a timeout into your error type, keeps the call sites readable.
</details>

### Pitfalls

- A keep-alive on the **server** would defeat the idle timeout.
- A permit dropped when the accept loop moves on, not when the connection ends, limits nothing.

### Go further

- Use [`Incoming::retry`](https://docs.rs/quinn/0.11/quinn/struct.Incoming.html#method.retry) to make clients prove their address first, and inspect the Retry packet.

## Stage 10: migration (`migration`)

### Goal

A transfer survives the client moving to a new port.

### Concepts

- [Connection IDs and migration](SPEC.md#quic-in-brief)
- `quinn` handles path validation. A server notices because [`Connection::remote_address`](https://docs.rs/quinn/0.11/quinn/struct.Connection.html#method.remote_address) changes.
- [`Endpoint::rebind`](https://docs.rs/quinn/0.11/quinn/struct.Endpoint.html#method.rebind) moves all of an endpoint's connections to a new socket.

### Steps

1. Server: watch the address of each connection and log `peer moved from A to B` when it changes. Choose something that notices within a second even if no new stream starts.
2. Client: share a count of file bytes received across streams. When it crosses `--migrate-after`, and only once, bind a new UDP socket and rebind the endpoint. Log `migrated from A to B`.
3. Do nothing else. No request is repeated, no stream is reopened.

### Check

```console
$ head -c 50000000 /dev/urandom > shared/big.bin
$ quiver get big.bin -o out --migrate-after 1000000
... INFO quiver::client: migrated from 0.0.0.0:54001 to 0.0.0.0:60332
... 50000000 big.bin
```

The server logs `peer moved from 127.0.0.1:54001 to 127.0.0.1:60332`.

```bash
cargo run -p draugr-harness -- 61 --bin /path/to/quiver --stage migration
```

### Hints

<details>
<summary>Hint 1</summary>

[`tokio::time::interval`](https://docs.rs/tokio/1/tokio/time/fn.interval.html) in a `select!` next to `accept_bi` and `closed` is enough for the server's watch.
</details>

<details>
<summary>Hint 2</summary>

A shared [`AtomicU64`](https://doc.rust-lang.org/std/sync/atomic/type.AtomicU64.html) counts bytes; `compare_exchange` on a flag makes "only once" true with several streams.
</details>

<details>
<summary>Hint 3</summary>

`rebind` takes a `std::net::UdpSocket` of the same address family as the old one.
</details>

### Pitfalls

- A client that only moves on the next request has not moved in the middle of a transfer.
- Migration is only for the client. Do not try to move the server.
- Some networks and load balancers do not route by connection ID, so real migrations can still fail. That is outside this tutorial.

### Go further

- On a machine with two networks, start a download over Wi-Fi and switch networks. You will need to detect the change yourself before rebinding.

## Stage 11: shutdown and configuration (`shutdown`)

### Goal

Ctrl-C drains, and every setting can come from a file, the environment or a flag.

### Concepts

- [R25](SPEC.md#behavior): stop taking new work, give current work a deadline, then close.
- Precedence, as in earlier tutorials: flag, environment, file, default.

### Steps

1. Listen for Ctrl-C with [`tokio::signal::ctrl_c`](https://docs.rs/tokio/1/tokio/signal/fn.ctrl_c.html) and cancel a [`CancellationToken`](https://docs.rs/tokio-util/0.7/tokio_util/sync/struct.CancellationToken.html).
2. Accept loop: on cancel, keep refusing new connections. Connection loop: stop accepting new streams but keep running its current ones.
3. Track stream tasks with a [`TaskTracker`](https://docs.rs/tokio-util/0.7/tokio_util/task/task_tracker/struct.TaskTracker.html), and wait for them for at most `--grace`.
4. Then close every connection with `SHUTDOWN`, let the tasks end so that temporary files are deleted, `wait_idle`, and exit 0.
5. Configuration: deserialize into structs of `Option`s with `deny_unknown_fields`, merge, then validate the **merged** values. `clap` can read the environment for you with `env`; make sure an absent flag stays `None` so the file is not overridden by a default.

### Check

```console
$ quiver serve --config quiver.toml
^C
```

```bash
cargo run -p draugr-harness -- 61 --bin /path/to/quiver
```

The last run has no `--stage` and checks everything.

### Hints

<details>
<summary>Hint 1</summary>

A response you have written is not yet delivered. Before closing a connection, wait until the peer has acknowledged your finished streams: [`SendStream::stopped`](https://docs.rs/quinn/0.11/quinn/struct.SendStream.html#method.stopped) resolves when that has happened. Do not wait for it without a timeout.
</details>

<details>
<summary>Hint 2</summary>

To remove temporary files from tasks you have to abort, the tasks must actually be dropped before the process exits. Wait for them after closing.
</details>

<details>
<summary>Hint 3</summary>

`Connection::close` makes every pending read on that connection fail, so your stream tasks end by themselves and their cleanup runs.
</details>

### Pitfalls

- Do not use a default value in a `clap` attribute for a setting the file can also set.
- A server with no connections must not sit out the whole grace period.

### Go further

- Handle `SIGTERM` as well as Ctrl-C.

## Finishing

- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings`.
- Unit tests for varints, packet headers, name validation and message parsing.
- An integration test that starts your server on `127.0.0.1:0` in the same process, uploads a file and downloads it again.
- Search your code for `unwrap`, `expect` and `[` on input data.
