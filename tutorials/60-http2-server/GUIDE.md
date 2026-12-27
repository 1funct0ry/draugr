# 60. HTTP/2 server: guide

You build `weft` in fifteen stages. The first four need no network: a frame printer, then an HPACK decoder you can test from the command line. The server comes next, and grows from a handshake to a multiplexing, flow-controlled, TLS web server.

Keep the [specification](SPEC.md) open. It holds every byte layout and rule; this guide says in what order to meet them.

## Setup

Create the project outside the Draugr repository:

```bash
cargo new weft
```

Add these to `Cargo.toml`:

```toml
[dependencies]
anyhow = "1.0.105"
bytes = "1.12.2"
clap = { version = "4.6.10", features = ["derive", "env"] }
httpdate = "1.0.3"
serde = { version = "1.0.230", features = ["derive"] }
thiserror = "2.0.24"
tokio = { version = "1.55.0", features = ["rt-multi-thread", "macros", "net", "io-util", "time", "sync", "signal", "fs"] }
tokio-rustls = "0.26.6"
tokio-util = { version = "0.7.20", features = ["rt"] }
toml = "1.2.3"
tracing = "0.1.45"
tracing-subscriber = { version = "0.3.24", features = ["env-filter"] }
```

| Crate | Why |
|---|---|
| [`tokio`](https://docs.rs/tokio), [`tokio-util`](https://docs.rs/tokio-util) | Runtime, sockets, timers, `CancellationToken`, `TaskTracker` |
| [`tokio-rustls`](https://docs.rs/tokio-rustls) | TLS. It re-exports [`rustls`](https://docs.rs/rustls) as `tokio_rustls::rustls` |
| [`bytes`](https://docs.rs/bytes) | A growable read buffer you can cheaply split frames off |
| [`httpdate`](https://docs.rs/httpdate) | Formats the `date` field |
| [`clap`](https://docs.rs/clap), [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | Command line and configuration |
| [`thiserror`](https://docs.rs/thiserror), [`anyhow`](https://docs.rs/anyhow) | Errors in the library and in the binary |
| [`tracing`](https://docs.rs/tracing), [`tracing-subscriber`](https://docs.rs/tracing-subscriber) | Logs on stderr |

There is no HTTP/2 or HPACK crate on the list, and you should not add one: writing them is the point. The default cryptography provider of `rustls` compiles some C code, so the first build takes a while.

A layout that works:

```text
src/main.rs        parse arguments, set up logging, map errors to exit codes
src/lib.rs
src/config.rs      flags, environment, file, defaults
src/frame.rs       frame header, frame parsing and building
src/hpack/         integers, Huffman, tables, decoder, encoder
src/request.rs     header list -> request, or the reason it is malformed
src/files.rs       path -> file
src/connection.rs  one connection: streams, windows, errors
src/server.rs      listener, limits, TLS, shutdown
```

Make two files to serve, for the checks:

```bash
mkdir -p public && printf 'hello\n' > public/hello.txt && printf '<h1>weft</h1>\n' > public/index.html
```

Run each stage's tests with the harness, from your clone of Draugr:

```bash
cargo run -p draugr-harness -- 60 --bin /path/to/weft/target/debug/weft --stage frames
```

Each stage's tests keep passing in later stages, so run the whole harness (leave out `--stage`) now and then.

## Stage 1: Read frames from a file (`frames`)

### Goal

`weft frames capture.bin` lists the frames in a file (R1).

### Concepts

HTTP/2 is binary: nine bytes say how long the next piece is, what it is and which stream it belongs to. Read [Frame layout](SPEC.md#frame-layout), [Frame types](SPEC.md#frame-types) and [The `frames` subcommand](SPEC.md#the-frames-subcommand).

### Steps

1. Set up `clap` with three subcommands: `serve`, `decode`, `frames`. Only `frames` does anything yet.
2. Write a frame header type, and a function from bytes to header. There is no 24-bit integer in Rust; build it from [`u32::from_be_bytes`](https://doc.rust-lang.org/std/primitive.u32.html#method.from_be_bytes) or shifts.
3. Write it so that it can say "not enough bytes yet". The server will call the same code on a half-filled buffer.
4. Give frame types, flags and error codes names. You will use them in logs for the rest of the tutorial.

A sketch of the interface:

```rust
pub struct FrameHeader {
    pub length: u32,
    pub kind: u8,
    pub flags: u8,
    pub stream: u32,
}

/// `None` if `bytes` holds less than a header.
pub fn parse_header(bytes: &[u8]) -> Option<FrameHeader> {
    todo!()
}
```

### Check

Capture what `curl` really sends. In one terminal:

```bash
nc -l 127.0.0.1 8080 > capture.bin
```

In another (it gives up after two seconds, since `nc` never answers):

```bash
curl --http2-prior-knowledge --max-time 2 http://127.0.0.1:8080/hello.txt
```

```bash
cargo run -q -- frames capture.bin
```

```text
preface
SETTINGS stream=0 length=18 flags=- MAX_CONCURRENT_STREAMS=100 INITIAL_WINDOW_SIZE=10485760 ENABLE_PUSH=0
WINDOW_UPDATE stream=0 length=4 flags=- increment=1048510465
HEADERS stream=1 length=39 flags=END_STREAM|END_HEADERS
```

Your `curl` may send different numbers. Press Ctrl-C on `nc` if it is still running.

### Hints

<details>
<summary>Hint 1</summary>

[`split_at_checked`](https://doc.rust-lang.org/std/primitive.slice.html#method.split_at_checked) and [`chunks_exact`](https://doc.rust-lang.org/std/primitive.slice.html#method.chunks_exact) cover everything here without indexing that can panic.

</details>

### Pitfalls

- The reserved top bit of the stream identifier must be masked off.
- Flags mean different things on different types: `0x1` is `END_STREAM` on `DATA` and `ACK` on `PING`.

### Go further

Print the header block of `HEADERS` frames in hex, ready to paste into `decode`.

## Stage 2: Decode integers and the static table (`static`)

### Goal

`weft decode` handles blocks that use the static table and plain strings (R2).

### Concepts

HTTP/1.1 sends the same long header names with every request. HPACK replaces the common ones by a number. Read [HPACK](SPEC.md#hpack), [Integers](SPEC.md#integers), [Strings](SPEC.md#strings) and [The static table](SPEC.md#the-static-table).

### Steps

1. Write the integer decoder first, taking the prefix width, and unit test it on the three examples. Then write the encoder; you need it in stage 7.
2. Put the static table in a `const` array of pairs.
3. Decode the representations, choosing by the leading bits. For now, treat "add to the table" like "not added".
4. Make decoding errors a `thiserror` enum. Every read can run off the end.
5. Keep fields as bytes (`Vec<u8>`), not `String`.

### Check

```bash
cargo run -q -- decode 828684
```

```text
:method: GET
:scheme: http
:path: /
table: 0 octets, 0 entries
```

### Hints

<details>
<summary>Hint 1</summary>

[`checked_shl`](https://doc.rust-lang.org/std/primitive.u32.html#method.checked_shl) does not catch bits shifted out of the value. Accumulate in a `u64` and compare against your limit.

</details>

<details>
<summary>Hint 2</summary>

Test the leading bits from the most specific pattern down: `match` with guards, or [`leading_zeros`](https://doc.rust-lang.org/std/primitive.u8.html#method.leading_zeros) on the first byte.

</details>

### Pitfalls

- A string length is chosen by the peer. Check it against what is left before allocating.
- Index 0 means "a new name follows" in a literal, and is an error in an indexed field.

### Go further

Write a test that feeds every prefix of a valid block to the decoder and expects an error or a clean result, never a panic.

## Stage 3: Huffman-coded strings (`huffman`)

### Goal

`decode` understands compressed strings (R3).

### Concepts

A Huffman code gives frequent symbols short bit strings, and no code is the start of another, so a decoder knows where each one ends. Read [Huffman code](SPEC.md#huffman-code).

### Steps

1. Put the specification's table in your source: lengths, with their symbols in order. Generate the codes from it, as described; do not type 257 codes by hand.
2. Test your generated codes: 257 of them, and the examples of the table's "First code" column.
3. Decode bit by bit at first. At each length, a canonical code lets you tell from a number range whether the bits so far are a symbol.
4. Check the three padding and EOS errors.

### Check

```bash
cargo run -q -- decode "8286 8441 8cf1 e3c2 e5f2 3a6b a0ab 90f4 ff"
```

```text
:method: GET
:scheme: http
:path: /
:authority: www.example.com
table: 0 octets, 0 entries
```

The last line becomes `table: 57 octets, 1 entries` after the next stage.

### Hints

<details>
<summary>Hint 1</summary>

For each length you know the first code and how many there are. If `code - first < count`, the symbol is found at that offset in the length's list.

</details>

<details>
<summary>Hint 2</summary>

At the end of the string, look at what you have collected but not matched: how many bits, and are they all ones?

</details>

### Pitfalls

- The bit accumulator needs at least 30 bits.
- The decoded string can be longer than the coded one, by up to 8/5.

### Go further

Replace the bit loop by a table that consumes four or eight bits at a time, and compare with `cargo bench` or a timing loop.

## Stage 4: The dynamic table (`dynamic`)

### Goal

Blocks can add entries and refer back to them (R4).

### Concepts

The second half of HPACK: each side of a connection keeps a table of recent fields, so that repeating `:authority` costs one byte. Both ends must apply exactly the same additions and evictions, or every later field is wrong. Read [The dynamic table](SPEC.md#the-dynamic-table).

### Steps

1. Build the table on [`VecDeque`](https://doc.rust-lang.org/std/collections/struct.VecDeque.html), newest at the front, with a running size.
2. Make one function resolve an index across both tables.
3. Add eviction, then size updates, with their two errors.
4. Make the decoder a struct that lives across blocks. `decode` creates one for all its arguments.

```rust
pub struct Field {
    pub name: Vec<u8>,
    pub value: Vec<u8>,
}

impl Decoder {
    /// `limit` is the largest table size the peer may choose.
    pub fn new(limit: usize) -> Self {
        todo!()
    }

    pub fn decode(&mut self, block: &[u8]) -> Result<Vec<Field>, HpackError> {
        todo!()
    }
}
```

### Check

```bash
cargo run -q -- decode 828684410f7777772e6578616d706c652e636f6d 828684be58086e6f2d6361636865
```

```text
:method: GET
:scheme: http
:path: /
:authority: www.example.com
table: 57 octets, 1 entries
:method: GET
:scheme: http
:path: /
:authority: www.example.com
cache-control: no-cache
table: 110 octets, 2 entries
```

### Hints

<details>
<summary>Hint 1</summary>

When a new entry takes its name from the table, copy the name out before you evict anything.

</details>

### Pitfalls

- The size uses decoded lengths, plus 32 per entry.
- An entry that does not fit is not an error.

### Go further

The specification's [three-request example](SPEC.md#the-dynamic-table) has a third block. Predict its table, then check.

## Stage 5: The preface and SETTINGS (`handshake`)

### Goal

`weft serve` accepts connections, exchanges prefaces and settings, answers `PING` and ends cleanly on `GOAWAY` (R5, R6).

### Concepts

Read [The connection preface](SPEC.md#the-connection-preface), [SETTINGS](SPEC.md#settings), [PING](SPEC.md#ping) and [GOAWAY from the client](SPEC.md#goaway-from-the-client).

Think about the shape of a connection now, because everything else hangs on it. It must react to incoming frames, to its own pending output, to timers and to shutdown, at any moment. A design that works well:

- one **reader task** owns the read half. It cuts the byte stream into frames and sends them over a bounded [`mpsc`](https://docs.rs/tokio/latest/tokio/sync/mpsc/index.html) channel;
- one **connection task** owns the write half and **all** the state: settings, HPACK tables, streams, windows. It takes frames from the channel.

No locks, and no half-read frame lost when `select!` cancels a branch.

### Steps

1. `serve`: parse the flags (all of them can wait except `--root`, `--listen`, `--max-streams`, `--max-header-list` and `--no-date`), bind, log the address, spawn a task per connection.
2. Read the preface, comparing as bytes arrive.
3. Split the stream with [`tokio::io::split`](https://docs.rs/tokio/latest/tokio/io/fn.split.html). Being generic over `AsyncRead + AsyncWrite` now saves rewriting when TLS arrives.
4. In the reader, fill a [`BytesMut`](https://docs.rs/bytes/latest/bytes/struct.BytesMut.html) with [`read_buf`](https://docs.rs/tokio/latest/tokio/io/trait.AsyncReadExt.html#method.read_buf) and [`split_to`](https://docs.rs/bytes/latest/bytes/struct.BytesMut.html#method.split_to) whole frames off it.
5. In the connection task, send your `SETTINGS`, require the client's first, then dispatch on frame type: `SETTINGS`, `PING`, `GOAWAY`, and ignore the rest for now.
6. Collect output in a buffer and write it in one call when the incoming queue is empty.

### Check

```bash
cargo run -q -- serve --root public
```

```bash
printf 'PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n\0\0\0\4\0\0\0\0\0\0\0\10\6\0\0\0\0\0ABCDEFGH' | nc -w 1 127.0.0.1 8080 | xxd
```

```text
00000000: 0000 0c04 0000 0000 0000 0300 0000 6400  ..............d.
00000010: 0600 0040 0000 0000 0401 0000 0000 0000  ...@............
00000020: 0806 0100 0000 0041 4243 4445 4647 48    .......ABCDEFGH
```

Three frames: your `SETTINGS`, the acknowledgement, and the `PING` echoed.

### Hints

<details>
<summary>Hint 1</summary>

The bytes after the preface may arrive in the same read as the preface. Do not throw away what is left in the buffer.

</details>

<details>
<summary>Hint 2</summary>

A closed channel tells the connection task that the client has gone. A dropped receiver tells the reader to stop.

</details>

### Pitfalls

- Sending your `SETTINGS` before the preface has matched answers HTTP/1.1 clients with binary noise.
- `read_buf` returning 0 is the end of the stream only if the buffer had room.

### Go further

Send your own `PING` and log the round-trip time.

## Stage 6: Connection errors (`errors`)

### Goal

Every frame-level violation ends the connection with the right `GOAWAY` (R7).

### Concepts

A binary protocol has no way to resynchronize after a bad frame, so the answer is to say why and hang up. Read [Errors](SPEC.md#errors) and, for each frame type, its rules in the specification.

### Steps

1. Make an error type that carries an HTTP/2 error code, and let frame handlers return it with `?`. One place turns it into `GOAWAY`.
2. Turn raw frames into a typed `enum`, checking stream identifiers and lengths as you do. Padding rules belong here too.
3. Check the length limit in the reader, from the header alone.
4. Track the highest client stream identifier seen, to tell idle streams from others. No stream is ever opened yet.
5. Close as the specification describes: write, shut down your side, drain briefly.

### Check

```bash
printf 'PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n\0\0\0\4\0\0\0\0\0\377\377\377\0\0\0\0\0\1' | nc -w 2 127.0.0.1 8080 | xxd | tail -2
```

```text
00000010: 0600 0040 0000 0000 0401 0000 0000 0000  ...@............
00000020: 0807 0000 0000 0000 0000 0000 0000 06    ...............
```

The last 17 bytes are `GOAWAY`, last stream 0, `FRAME_SIZE_ERROR`.

### Hints

<details>
<summary>Hint 1</summary>

The reader can report a bad length to the connection task through the same channel as frames.

</details>

### Pitfalls

- If `GOAWAY` sometimes never arrives, you are closing with unread input. See [`AsyncWriteExt::shutdown`](https://docs.rs/tokio/latest/tokio/io/trait.AsyncWriteExt.html#method.shutdown).
- The draining must have a time limit and must not fill memory.

### Go further

Put a short text in the `GOAWAY` debug data when `RUST_LOG=debug`, and read it with `weft frames`.

## Stage 7: Serve files (`requests`)

### Goal

`curl --http2-prior-knowledge` downloads a file (R8, R9).

### Concepts

A request is a header list with pseudo-headers; the response is another, then `DATA`. Read [Requests](SPEC.md#requests), [Responses](SPEC.md#responses) and [Response headers](SPEC.md#response-headers).

### Steps

1. Handle `HEADERS` with `END_HEADERS`: decode with the connection's decoder (a failure is `COMPRESSION_ERROR`), pull out `:method` and `:path`.
2. Write path resolution as a function you can unit test without a socket. [`tokio::fs::canonicalize`](https://docs.rs/tokio/latest/tokio/fs/fn.canonicalize.html) and [`Path::starts_with`](https://doc.rust-lang.org/std/path/struct.Path.html#method.starts_with) deal with symbolic links.
3. Write the response encoder: just indexed fields and literals without indexing.
4. Send `HEADERS`, then `DATA` in pieces of at most 16384 bytes, read from the file as you go. Windows come in stage 10; files under 64 KiB are safe without them.
5. Answer only requests that end with `END_STREAM`. Bodies come in stage 12.

### Check

```bash
curl -si --http2-prior-knowledge --fail-with-body http://127.0.0.1:8080/hello.txt
```

```text
HTTP/2 200 
content-type: text/plain; charset=utf-8
content-length: 6
date: Sun, 27 Dec 2026 17:00:05 GMT

hello
```

```bash
curl -s --http2-prior-knowledge -o /dev/null -w '%{http_code} %{http_version}\n' http://127.0.0.1:8080/nope
```

```text
404 2
```

`curl` sends Huffman-coded values and adds them to the dynamic table, so stages 3 and 4 are now working for real.

### Hints

<details>
<summary>Hint 1</summary>

Represent a response body as an enum: bytes you already hold (error pages), or an open file and how much is left.

</details>

<details>
<summary>Hint 2</summary>

Get the length from the opened file's metadata, not from the path: the file may change in between.

</details>

### Pitfalls

- Percent-decode **after** splitting at `/`, or `%2F` becomes a separator.
- `HEAD` must announce the length of the body it does not send.

### Go further

Add `last-modified`, using a literal with name index 44.

## Stage 8: Header blocks and their limits (`headers`)

### Goal

Requests with continued, padded and oversized header blocks are handled (R10, R11).

### Concepts

A header block is the one thing in HTTP/2 that may not be interleaved, because both sides' tables depend on it. Read [Header blocks](SPEC.md#header-blocks) again, limits included.

### Steps

1. After a `HEADERS` without `END_HEADERS`, keep a "block in progress": the stream, the flags that matter, the bytes. While it exists, only its `CONTINUATION` is legal.
2. Count frames and bytes before appending.
3. Strip padding and priority fields.
4. Give the decoder a size budget. When the fields exceed it, keep decoding (the table must stay right) but stop keeping them, and report it.
5. Honor a smaller `HEADER_TABLE_SIZE`: remember that your next block owes a size update.

### Check

`curl` splits large headers into `CONTINUATION` frames by itself:

```bash
curl -s --http2-prior-knowledge -o /dev/null -w '%{http_code}\n' -H "x-big: $(head -c 30000 /dev/zero | tr '\0' a)" http://127.0.0.1:8080/hello.txt
```

```text
431
```

Then run the server with `--max-header-list 40000` and the same command prints `200`.

### Hints

<details>
<summary>Hint 1</summary>

`Option<Pending>` in the connection state, checked at the very top of frame dispatch, makes "nothing in between" a single test.

</details>

### Pitfalls

- A tiny block can expand to gigabytes: one large table entry, referred to thousands of times. The budget must apply while decoding, not after.
- `END_STREAM` is on the `HEADERS`, not on the last `CONTINUATION`.

### Go further

Split your own response blocks into `CONTINUATION` frames at a small size, and see that `curl` still accepts them.

## Stage 9: Malformed requests (`malformed`)

### Goal

A bad request resets its own stream and nothing else (R12).

### Concepts

The frames were fine and the tables are intact; only this one message is wrong. That makes it a **stream error**. Read [Requests](SPEC.md#requests).

### Steps

1. Write one function from a list of fields to either a request or a reason. Keep it free of I/O and test it well.
2. Check every name and value, then pseudo-header order and count, then the forbidden fields.
3. Send `RST_STREAM` `PROTOCOL_ERROR`. Remember the stream as one you reset.

```rust
pub struct Request {
    pub method: Vec<u8>,
    pub path: Vec<u8>,
    pub content_length: Option<u64>,
}

pub fn validate(fields: &[Field]) -> Result<Request, Malformed> {
    todo!()
}
```

### Check

```bash
curl -s --http2-prior-knowledge -H 'te: gzip' http://127.0.0.1:8080/hello.txt -o /dev/null; echo "curl exit $?"
```

```text
curl exit 92
```

Code 92 is "stream was not closed cleanly".

### Hints

<details>
<summary>Hint 1</summary>

[`u8::is_ascii_uppercase`](https://doc.rust-lang.org/std/primitive.u8.html#method.is_ascii_uppercase) and `matches!` on byte ranges keep the character rules readable.

</details>

### Pitfalls

- `curl` lowercases field names for you, so it cannot test that rule. The harness can.
- Do not decide anything from a request before all of it has been validated.

### Go further

Answer `400` before the reset, and see how `curl`'s report changes.

## Stage 10: Flow control and multiplexing (`flow`)

### Goal

Large files arrive whole, several at a time, never exceeding a window (R16, R17).

### Concepts

TCP already slows a sender down, but it cannot slow down **one stream** of many. Windows do. Read [Flow control](SPEC.md#flow-control).

This changes the shape of sending. A response is no longer written in one go: it is a **pending body** attached to a stream, and the connection sends one frame at a time whenever some stream may.

### Steps

1. Keep a map from stream number to state, including its send window as a **signed** number.
2. Keep the connection window separately.
3. Write the pump: pick the next stream that has data and window, send one frame, move on. Between frames, handle any frames waiting in the channel ([`try_recv`](https://docs.rs/tokio/latest/tokio/sync/mpsc/struct.Receiver.html#method.try_recv)). When nothing can be sent, wait for input.
4. Handle `WINDOW_UPDATE` with its faults, and `INITIAL_WINDOW_SIZE` changes for open streams.
5. Handle `RST_STREAM`: forget the pending body.
6. After the client's `GOAWAY`, finish the pending bodies, then close.

### Check

```bash
head -c 10000000 /dev/urandom > public/big.bin
```

```bash
curl -s --http2-prior-knowledge http://127.0.0.1:8080/big.bin | cmp - public/big.bin && echo same
```

```text
same
```

Then several streams at once on one connection:

```bash
curl -s --parallel --http2-prior-knowledge -w '%{http_code} %{num_connects}\n' -o /dev/null http://127.0.0.1:8080/big.bin -o /dev/null http://127.0.0.1:8080/hello.txt
```

The small file finishes first. A `num_connects` of 0 means that request reused the other's connection.

### Hints

<details>
<summary>Hint 1</summary>

For round-robin, a `VecDeque` of stream numbers that have something to send is enough: take from the front, send, push to the back if more remains.

</details>

<details>
<summary>Hint 2</summary>

A stream with window 0 must leave the queue, or be skipped without spinning. Something has to put it back when its window grows.

</details>

### Pitfalls

- A pump that does not look at input between frames cannot be cancelled and, with a large window, never hears a `PING`.
- A busy loop at 100% CPU means "nothing can be sent" is not reaching the wait.

### Go further

Honor the client's priority hints from [RFC 9218](https://www.rfc-editor.org/rfc/rfc9218): the `priority` request field.

## Stage 11: Stream states and abuse (`streams`)

### Goal

Frames in the wrong state get the right answer, and no client can open unlimited work (R13, R14, R15).

### Concepts

Read [Streams](SPEC.md#streams). The table there is the specification of your `match`.

### Steps

1. Make stream state explicit. Closed streams leave the map; you then need the highest number seen, and the set of streams you reset.
2. Bound that set: a `VecDeque` of the last few hundred is fine.
3. Go through the table cell by cell.
4. Count open streams and refuse beyond `--max-streams`, after decoding the block.
5. Add the rapid reset counter.

### Check

This needs hand-made frames. A `GET`, then `DATA` for the stream it finished:

```bash
(printf 'PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n\0\0\0\4\0\0\0\0\0\0\0\3\1\5\0\0\0\1\202\206\204'; sleep 0.5; printf '\0\0\1\0\0\0\0\0\1z') | nc -w 1 127.0.0.1 8080 > reply.bin
```

```bash
cargo run -q -- frames reply.bin
```

The last two lines:

```text
WINDOW_UPDATE stream=0 length=4 flags=- increment=1
RST_STREAM stream=1 length=4 flags=- error=STREAM_CLOSED
```

### Hints

<details>
<summary>Hint 1</summary>

One function `state_of(stream)` returning idle, open, half-closed, reset or closed keeps the frame handlers short.

</details>

### Pitfalls

- A stream waiting for window is still open for counting.
- After a refusal or reset, the client's `DATA` still uses the connection window. Give it back.

### Go further

Also count the resets **you** send because of the client, and stop after too many.

## Stage 12: Request bodies (`echo`)

### Goal

`POST /echo` returns what was sent, of any size up to `--max-body` (R18, R19, R20).

### Concepts

Now you are the one granting windows. Forget a single `WINDOW_UPDATE` and uploads hang after 65535 bytes. Read [Receiving](SPEC.md#receiving) and [Responses](SPEC.md#responses).

### Steps

1. Keep open requests in the stream map: what was asked, the body so far, the announced length.
2. On each `DATA`, return the credit first, then deal with the frame.
3. On `END_STREAM`, check `content-length` and respond. Trailers end a request too.
4. Enforce `--max-body` as early as you can, with the early response.
5. Send the echo through the same pump as files.

### Check

```bash
head -c 1000000 /dev/urandom > up.bin
```

```bash
curl -s --http2-prior-knowledge --data-binary @up.bin http://127.0.0.1:8080/echo | cmp - up.bin && echo same
```

```text
same
```

```bash
curl -s --http2-prior-knowledge --data-binary @public/big.bin -w '%{http_code}\n' http://127.0.0.1:8080/echo
```

```text
413 content too large
413
```

### Hints

<details>
<summary>Hint 1</summary>

The connection update is owed even when the stream is unknown to you. Put it before the lookup.

</details>

### Pitfalls

- A `WINDOW_UPDATE` with increment 0 is an error: send none for an empty frame.
- Do not reserve `content-length` bytes up front just because the client says so.

### Go further

Stream the echo: send the response headers at once and pass data through as it arrives, granting window only as you manage to send. That is real backpressure.

## Stage 13: TLS and ALPN (`tls`)

### Goal

The same server over TLS, chosen by ALPN (R21).

### Concepts

Browsers speak HTTP/2 only over TLS, and agree on it inside the handshake. Read [TLS](SPEC.md#tls), and tutorial 52 if certificates are new to you.

### Steps

1. Load the chain and key with the [`PemObject`](https://docs.rs/rustls-pki-types/latest/rustls_pki_types/pem/trait.PemObject.html) trait, found under `tokio_rustls::rustls::pki_types`.
2. Build a [`ServerConfig`](https://docs.rs/rustls/latest/rustls/server/struct.ServerConfig.html) and set its [`alpn_protocols`](https://docs.rs/rustls/latest/rustls/server/struct.ServerConfig.html#structfield.alpn_protocols).
3. Accept with [`TlsAcceptor`](https://docs.rs/tokio-rustls/latest/tokio_rustls/struct.TlsAcceptor.html), inside the connection's task.
4. Ask the session what was agreed: [`alpn_protocol`](https://docs.rs/rustls/latest/rustls/struct.CommonState.html#method.alpn_protocol).
5. Pass the TLS stream to the connection code you already have. Remember to flush after writing, and `shutdown` when closing.

### Check

Make an authority and a certificate for `localhost`:

```bash
openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -days 30 -subj /CN=weft-ca -keyout ca.key -out ca.pem
```

```bash
openssl req -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -subj /CN=localhost -keyout server.key -out server.csr
```

```bash
printf 'subjectAltName=DNS:localhost,IP:127.0.0.1\nextendedKeyUsage=serverAuth\nbasicConstraints=CA:FALSE\n' > ext.cnf && openssl x509 -req -in server.csr -CA ca.pem -CAkey ca.key -CAcreateserial -days 30 -extfile ext.cnf -out server.pem
```

```bash
cargo run -q -- serve --root public --listen 127.0.0.1:8443 --tls-cert server.pem --tls-key server.key
```

```bash
curl -s --http2 --cacert ca.pem -o /dev/null -w '%{http_code} %{http_version}\n' https://localhost:8443/hello.txt
```

```text
200 2
```

A browser will warn about your private authority unless you add `ca.pem` to its trust store; remove it again afterwards.

### Hints

<details>
<summary>Hint 1</summary>

If everything works in cleartext but TLS clients hang, something is sitting in the TLS write buffer.

</details>

### Pitfalls

- Never run the handshake in the accept loop: one slow client would block all others.

### Go further

Reload the certificate on `SIGHUP`.

## Stage 14: Timeouts and connection limits (`limits`)

### Goal

Silent, idle and surplus connections are closed (R22, R23).

### Concepts

Read [Timing](SPEC.md#timing). The preface timeout bounds the whole introduction; the idle timeout restarts with progress.

### Steps

1. Wrap handshake, preface and first `SETTINGS` in one [`timeout`](https://docs.rs/tokio/latest/tokio/time/fn.timeout.html).
2. In the connection task's wait, add a deadline that moves with progress: [`sleep_until`](https://docs.rs/tokio/latest/tokio/time/fn.sleep_until.html).
3. Bound each write by the same duration.
4. Limit connections with a [`Semaphore`](https://docs.rs/tokio/latest/tokio/sync/struct.Semaphore.html) and `try_acquire_owned`.

### Check

```bash
cargo run -q -- serve --root public --idle-timeout 2
```

```bash
(printf 'PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n\0\0\0\4\0\0\0\0\0'; sleep 5) | nc 127.0.0.1 8080 | xxd | tail -1
```

After two seconds the last bytes of your `GOAWAY` with `NO_ERROR` appear.

### Hints

<details>
<summary>Hint 1</summary>

The idle deadline is state, not something to create anew on each pass of a loop without thought: decide exactly what moves it.

</details>

### Pitfalls

- A timeout per read restarts with every byte: a client sending one byte a second is never cut off.

### Go further

Limit connections per client address.

## Stage 15: Shutdown and configuration (`shutdown`)

### Goal

Ctrl-C lets requests finish, and every setting can come from a flag, the environment or a file (R24, R25).

### Concepts

`GOAWAY` is how HTTP/2 shuts down politely: it tells the client which requests will be answered and which to send elsewhere. Read [Timing](SPEC.md#timing) and [Configuration](SPEC.md#configuration).

### Steps

1. On [`ctrl_c`](https://docs.rs/tokio/latest/tokio/signal/fn.ctrl_c.html), stop accepting and cancel a [`CancellationToken`](https://docs.rs/tokio-util/latest/tokio_util/sync/struct.CancellationToken.html).
2. Each connection sends `GOAWAY`, stops taking new streams, and ends when its map is empty. Before its first `SETTINGS`, it may simply close.
3. Wait for the connections with a [`TaskTracker`](https://docs.rs/tokio-util/latest/tokio_util/task/task_tracker/struct.TaskTracker.html), at most `--grace`.
4. Add the config file: `serde` structs of `Option`s with `deny_unknown_fields`, merged under `clap`'s values, then validated once.
5. Check the exit codes, `--help` and `--version`.

### Check

Start the server with a config file, then download something slowly:

```bash
curl -s --http2-prior-knowledge --limit-rate 2M http://127.0.0.1:8080/big.bin -o copy.bin; echo "curl exit $?"
```

Press Ctrl-C on the server while it runs: `curl` still ends with `curl exit 0` if the file takes less than `--grace` seconds more. Then run the whole harness:

```bash
cargo run -p draugr-harness -- 60 --bin /path/to/weft/target/debug/weft
```

### Hints

<details>
<summary>Hint 1</summary>

`clap`'s `Option<T>` fields with `env` give you "flag, else environment" for free; your merge adds file and default.

</details>

### Pitfalls

- A second `GOAWAY` when the connection finally ends is not needed.
- `select!` on a cancelled token is ready for ever: act on it once.

## Where to go next

- Test with [`h2spec`](https://github.com/summerwind/h2spec), a conformance suite. It expects some things this tutorial leaves out; read each failure against the specification.
- Load your own server with [`h2load`](https://nghttp2.org/documentation/h2load-howto.html).
- Encode responses with Huffman codes and your own dynamic table.
- Tutorial 61 moves to QUIC, where streams and flow control live in the transport and HTTP/3 builds on them.
