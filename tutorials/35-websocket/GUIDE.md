# 35. WebSocket server and client: guide

Seventeen stages. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R6** refer to it.

The first five stages make an echo server. The next eight make it correct and able to serve many clients. Three build the client, and the last reads a configuration file.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new tether
```

```bash
cd tether
```

Add these dependencies to `Cargo.toml`:

```toml
[dependencies]
anyhow = "1.0.105"
base64 = "0.23.1"
clap = { version = "4.6.10", features = ["derive", "env"] }
ctrlc = { version = "3.5.4", features = ["termination"] }
env_logger = "0.11.13"
getrandom = "0.4.4"
log = "0.4.35"
serde = { version = "1.0.230", features = ["derive"] }
sha1 = "0.11.0"
thiserror = "2.0.24"
toml = "1.2.3"
```

| Crate | Why |
|---|---|
| [`clap`](https://docs.rs/clap) | Command line parsing; its `env` feature reads environment variables too |
| [`thiserror`](https://docs.rs/thiserror), [`anyhow`](https://docs.rs/anyhow) | Error types in the library, context in the binary |
| [`log`](https://docs.rs/log), [`env_logger`](https://docs.rs/env_logger) | Diagnostics, on stderr |
| [`sha1`](https://docs.rs/sha1), [`base64`](https://docs.rs/base64) | The handshake's two encodings. Hashing is not what this tutorial teaches |
| [`getrandom`](https://docs.rs/getrandom) | Random keys from the operating system, for the client |
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | The configuration file (stage 17) |
| [`ctrlc`](https://docs.rs/ctrlc) | Running your code on Ctrl-C (stages 13 and 15) |

Do not add a WebSocket or HTTP crate: they are the lesson.

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs        parse arguments, set up logging, call the library, choose the exit code
  lib.rs         declares the modules
  handshake.rs   HTTP heads, checks, the accept value; no sockets
  frame.rs       frame headers, masking, writing frames; no sockets
  message.rs     fragments, UTF-8, close codes; no sockets
  server.rs      listening, connections, broadcast, shutdown
  client.rs      connect, standard input and output
  config.rs      the configuration file and precedence
```

The three files without sockets hold most of the rules. Keeping them free of I/O means unit tests can feed them any bytes, and both the server and the client can use them.

To run the harness, stay in the Draugr repository and point it at your binary:

```bash
cargo run -p draugr-harness -- 35 --bin /path/to/tether/target/debug/tether --stage listen
```

`--stage` runs every stage up to and including the one named, so earlier work stays checked. Run `cargo build` in your project first.

Run these in your project as you go, not only at the end:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

## Stage 1: Listen and refuse what is not a WebSocket (`listen`)

### Goal

`tether serve` listens, reads a request head, and answers everything it cannot accept with the right refusal (**R1**, **R2**, **R3**).

### Concepts

- **It starts as HTTP.** A WebSocket begins with an ordinary `GET`. That lets it share a port with a web server and pass through proxies. Read [The opening handshake](SPEC.md#the-opening-handshake).
- **Order of checks.** Two things may be wrong with one request. The [table of checks](SPEC.md#how-the-server-handles-a-request) says which one you report.
- **Lingering close.** See [Closing after a failure](SPEC.md#closing-after-a-failure).

### Steps

1. Define the `serve` and `connect` subcommands with `clap`'s derive API. Declare all of `serve`'s flags now, since the harness reads `--help`; most do nothing yet.
2. Bind a [`TcpListener`](https://doc.rust-lang.org/std/net/struct.TcpListener.html), log `listening on` with [`local_addr`](https://doc.rust-lang.org/std/net/struct.TcpListener.html#method.local_addr), and handle each connection on its own thread.
3. Write a function that reads a head of at most 8192 bytes. Keep whatever arrives after the empty line: you will need it in stage 4.
4. Parse the head into your own type. It will serve for responses too, in stage 14.
5. Make one error type for everything you can refuse, and one place that turns it into bytes. This is a starting point:

   ```rust,ignore
   pub enum Refusal {
       BadRequest,
       // one variant for each status in the specification
   }

   impl Refusal {
       pub fn response(&self) -> &'static [u8] {
           todo!()
       }
   }
   ```

6. Send the refusal and close as the specification describes. A request that passes every check has nowhere to go yet: close the connection.

### Check

```bash
curl -i http://127.0.0.1:9001/
```

```text
HTTP/1.1 426 Upgrade Required
Upgrade: websocket
Sec-WebSocket-Version: 13
Content-Length: 0
Connection: Upgrade, close
```

```bash
cargo run -p draugr-harness -- 35 --bin /path/to/tether/target/debug/tether --stage listen
```

### Hints

<details>
<summary>Hint 1</summary>

The simplest head reader appends what [`read`](https://doc.rust-lang.org/std/io/trait.Read.html#tymethod.read) returns to a `Vec<u8>` and looks for the empty line after each read. What is past it stays in the vector.
</details>

<details>
<summary>Hint 2</summary>

To check that a key decodes to 16 bytes, look at the [`Engine`](https://docs.rs/base64/latest/base64/engine/trait.Engine.html) trait and the `STANDARD` engine.
</details>

<details>
<summary>Hint 3</summary>

[`TcpStream::shutdown`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.shutdown) with `Shutdown::Write` sends your end of stream and still lets you read.
</details>

### Pitfalls

- Comparing `Connection` to `Upgrade` as a whole string. Browsers may send `keep-alive, Upgrade`.
- Splitting the request line with [`split_whitespace`](https://doc.rust-lang.org/std/primitive.str.html#method.split_whitespace), which accepts what you must refuse.

### Go further

Write a unit test that feeds your parser random bytes. It may refuse anything; it may never panic.

## Stage 2: Accept the handshake (`handshake`)

### Goal

A valid request gets `101 Switching Protocols` with the right accept value (**R4**).

### Concepts

- **Proof of understanding.** The accept value shows the client that it reached a WebSocket server, and not a cache or an HTTP server echoing headers.
- **One deadline, later.** For now, block for as long as the client takes.

### Steps

1. Write a function from the key text to the accept text, following the four steps under [Response](SPEC.md#response). This signature fixes it:

   ```rust,ignore
   pub fn accept_value(key: &str) -> String {
       todo!()
   }
   ```

2. Unit test it with the sample from the specification before you go near a socket.
3. Write the `101` response with one `write_all`.
4. Keep the connection open and discard what arrives, until the client closes.

### Check

```bash
printf 'GET /chat HTTP/1.1\r\nHost: x\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n' | nc 127.0.0.1 9001
```

```text
HTTP/1.1 101 Switching Protocols
Upgrade: websocket
Connection: Upgrade
Sec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=
```

`nc` then waits; press Ctrl-C.

### Hints

<details>
<summary>Hint 1</summary>

The [`Digest`](https://docs.rs/sha1/latest/sha1/trait.Digest.html) trait of `sha1` can hash in one call or be fed in pieces.
</details>

### Pitfalls

- Decoding the key before hashing it. It is hashed as the text you received.

## Stage 3: Subprotocols and origins (`negotiate`)

### Goal

The server picks a subprotocol and can refuse foreign origins (**R5**).

### Concepts

- **Subprotocols** say what the messages mean, since WebSocket does not.
- **The same-origin problem.** Any web page can ask a browser to open a WebSocket to `127.0.0.1`. The browser allows it, and tells you who asked in `Origin`.

### Steps

1. Collect every value of `Sec-WebSocket-Protocol`, across lines and commas, in order.
2. Choose as the specification says and add the line to the response.
3. Apply check 9.

### Check

```bash
curl -i -m 1 -H 'Upgrade: websocket' -H 'Connection: Upgrade' -H 'Sec-WebSocket-Version: 13' -H 'Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==' -H 'Origin: http://evil.example' http://127.0.0.1:9001/
```

With `--origin http://a.example`, the first line is `HTTP/1.1 403 Forbidden`.

### Pitfalls

- Matching an origin by prefix. `http://a.example.evil.net` starts with `http://a.example`.

## Stage 4: Read a frame, send it back (`echo`)

### Goal

A text or binary frame of up to 125 bytes comes back unmasked (**R6**).

### Concepts

- **Bit fields.** The first two bytes pack six values. Draw them from the [layout](SPEC.md#message-format).
- **Masking** is its own inverse: the same operation hides and reveals.
- **Parse from a buffer.** Do not read from the socket inside the parser. Read whatever has arrived into a buffer, then ask the parser whether a whole frame is at the front. It answers "not yet", a frame, or a violation. Every later difficulty (split reads, many frames at once, ping intervals) becomes easy with this shape.

### Steps

1. Define types for the opcode and the header. These are a starting point:

   ```rust,ignore
   pub enum Opcode {
       Continuation,
       Text,
       Binary,
       Close,
       Ping,
       Pong,
   }

   /// `Ok(None)` means more bytes are needed. On success, also returns how
   /// many bytes the header took.
   pub fn parse_header(input: &[u8]) -> Result<Option<(Header, usize)>, Violation> {
       todo!()
   }
   ```

2. Write masking as a function over `&mut [u8]` and a 4-byte key. Test it with the RFC's `Hello`.
3. Write a function that appends a frame to a `Vec<u8>`, with an optional key. The server passes none; the client will pass one.
4. In the connection, loop: take every whole frame off the front of the buffer, then read more. Start with the bytes left over from the head.

### Check

```bash
(printf 'GET / HTTP/1.1\r\nHost: x\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n'; sleep 0.3; printf '\x81\x85\x37\xfa\x21\x3d\x7f\x9f\x4d\x51\x58'; sleep 0.3) | nc 127.0.0.1 9001 | tail -c 7 | xxd
```

```text
00000000: 8105 4865 6c6c 6f                        ..Hello
```

### Hints

<details>
<summary>Hint 1</summary>

The bit operators are `&`, `|` and `>>`. Name each mask as a constant.
</details>

<details>
<summary>Hint 2</summary>

[`Iterator::cycle`](https://doc.rust-lang.org/std/iter/trait.Iterator.html#method.cycle) repeats a short sequence for as long as you need it.
</details>

<details>
<summary>Hint 3</summary>

[`Vec::drain`](https://doc.rust-lang.org/std/vec/struct.Vec.html#method.drain) removes a frame from the front of your buffer once you are done with it.
</details>

### Pitfalls

- Restarting the mask at the wrong place. Byte 0 of **each payload** uses byte 0 of its key.
- Treating a `read` of zero bytes as "try again". It is the end of the stream.

## Stage 5: Every length, however it arrives (`lengths`)

### Goal

Messages of any size up to `--max-message` work, in any pieces (**R7**).

### Concepts

- **Three length forms.** See [Message format](SPEC.md#message-format).
- **A length is a claim.** A peer can claim 9 exabytes in ten bytes. Judge the number before you make room for it.

### Steps

1. Extend `parse_header` to the 16-bit and 64-bit forms, and your writer too.
2. Reject a message over the limit as soon as the header is complete, with a Close of code 1009.
3. Unit test the header at 125, 126, 65535 and 65536, and every header cut short at every byte.
4. Implement [Closing after a failure](SPEC.md#closing-after-a-failure) for frames.

### Check

```bash
cargo run -p draugr-harness -- 35 --bin /path/to/tether/target/debug/tether --stage lengths
```

### Hints

<details>
<summary>Hint 1</summary>

[`u16::from_be_bytes`](https://doc.rust-lang.org/std/primitive.u16.html#method.from_be_bytes) takes an array; a slice becomes one with [`try_into`](https://doc.rust-lang.org/std/convert/trait.TryInto.html).
</details>

<details>
<summary>Hint 2</summary>

Keep the length as `u64` until you have checked it, then convert with [`usize::try_from`](https://doc.rust-lang.org/std/convert/trait.TryFrom.html).
</details>

### Pitfalls

- A [`Vec::with_capacity`](https://doc.rust-lang.org/std/vec/struct.Vec.html#method.with_capacity) from an unchecked length. It aborts the whole server.
- Parsing a big message again from the start after every small read, in a way that copies it each time.

### Go further

Unmask eight bytes at a time and measure the difference on a 16 MiB message.

## Stage 6: Refuse broken frames (`errors`)

### Goal

Every rule in [Failing a connection](SPEC.md#failing-a-connection) that concerns a single header is enforced (**R8**).

### Concepts

- **Fail, do not repair.** After a framing mistake you no longer know where the next frame starts.
- **Direction matters.** A server demands a mask; a client will forbid one. Give your parser that knowledge.

### Steps

1. Give `Violation` a close code.
2. Check the first two bytes: RSV, opcode, mask, control rules.
3. Check the length forms.
4. Send the Close and drop the connection. Process nothing after it.
5. Log the reason at `warn` (**R21**).

### Check

```bash
cargo run -p draugr-harness -- 35 --bin /path/to/tether/target/debug/tether --stage errors
```

### Pitfalls

- Waiting for the payload of a frame you already know to be wrong.
- A catch-all arm in the opcode match that silently accepts `0x3`.

## Stage 7: Put fragments together (`fragments`)

### Goal

A message sent in pieces arrives as one (**R9**).

### Concepts

- **Messages and frames are different things.** Fragmenting lets a sender start before it knows the total length, and lets a ping slip into a long transfer.
- **A second state machine.** You are either idle or inside a message. See [States](SPEC.md#states).

### Steps

1. Make an assembler that takes frames and gives back messages. It owns the partial message:

   ```rust,ignore
   pub enum Message {
       Text(String),
       Binary(Vec<u8>),
   }

   impl Assembler {
       /// Takes one data frame. Returns a message when it is complete.
       pub fn push(&mut self, fin: bool, opcode: Opcode, payload: Vec<u8>) -> Result<Option<Message>, Violation> {
           todo!()
       }
   }
   ```

2. Apply the size limit to the total, still before reading a frame's payload.
3. Control frames do not go through the assembler.

### Check

```bash
cargo run -p draugr-harness -- 35 --bin /path/to/tether/target/debug/tether --stage fragments
```

### Pitfalls

- Keeping a list of fragments. A million empty ones then cost memory. Append to one buffer.

## Stage 8: Check that text is text (`utf8`)

### Goal

Bad UTF-8 in a text message fails with 1007 (**R10**).

### Concepts

- **The unit is the message.** A frame may end in the middle of a character.
- **Some byte sequences are never valid**: surrogates and overlong forms among them. The standard library already knows.

### Steps

1. When a text message is complete, convert its bytes to a `String`, or fail.

### Check

```bash
cargo run -p draugr-harness -- 35 --bin /path/to/tether/target/debug/tether --stage utf8
```

### Hints

<details>
<summary>Hint 1</summary>

[`String::from_utf8`](https://doc.rust-lang.org/std/string/struct.String.html#method.from_utf8) takes the vector without copying it.
</details>

### Pitfalls

- `from_utf8_lossy`, which turns the mistake into `U+FFFD` and hides it.

### Go further

Fail as soon as a fragment makes the text impossible. [`Utf8Error::error_len`](https://doc.rust-lang.org/std/str/struct.Utf8Error.html#method.error_len) tells a wrong byte from an unfinished character.

## Stage 9: Close properly (`close`)

### Goal

The closing handshake works, and bad Close frames are refused (**R11**).

### Concepts

- **Why two Closes.** TCP can say "I have finished sending", but not why, and not whether the other side got everything. Read [Close](SPEC.md#close-0x8).
- **Who closes TCP.** The side that does so keeps the connection in `TIME_WAIT`. The protocol gives that to the server.
- **Three codes are not for the wire.** 1005 and 1006 describe what did *not* arrive.

### Steps

1. Parse a close payload into an optional code and a reason, with all its failures. Unit test every row of the code table.
2. Answer, then stop processing and end the connection.
3. Drop any partial message.

### Check

```bash
cargo run -p draugr-harness -- 35 --bin /path/to/tether/target/debug/tether --stage close
```

### Pitfalls

- Echoing the peer's whole payload. Echo the code only.

## Stage 10: Pings, pongs and deadlines (`keepalive`)

### Goal

Pings are answered, silent peers are dropped, and a slow handshake cannot hold a thread forever (**R12**, **R13**).

### Concepts

- **A dead connection looks like a quiet one.** If a laptop sleeps or a router forgets you, no bytes and no error arrive. Only asking finds out.
- **A read timeout is not a deadline.** It limits one `read`. A peer sending a byte a second never trips it.

### Steps

1. Answer a ping with its payload.
2. Give the handshake a single deadline, measured from the accept.
3. After the handshake, set the read timeout to the ping interval. A timeout means: ping the first time, give up the second time. Any byte resets this.
4. Set a write timeout too.

### Check

Run `tether serve --ping-interval 2`, connect with the command from stage 4 but `sleep 10` after the head, and pipe to `xxd`. You see `8900` after two seconds and `8802 03e9` after four.

```bash
cargo run -p draugr-harness -- 35 --bin /path/to/tether/target/debug/tether --stage keepalive
```

### Hints

<details>
<summary>Hint 1</summary>

A timed out read returns [`ErrorKind::WouldBlock`](https://doc.rust-lang.org/std/io/enum.ErrorKind.html) on Unix and `TimedOut` on Windows. Handle both.
</details>

<details>
<summary>Hint 2</summary>

Because you parse from a buffer, a timeout in the middle of a frame loses nothing.
</details>

### Pitfalls

- Using `read_exact` with a timeout. When it fails, the bytes it had read are gone.
- `set_read_timeout(Some(Duration::ZERO))` is an error. `--ping-interval 0` means `None`.

## Stage 11: Many clients, but not too many (`clients`)

### Goal

Connections do not disturb each other, and their number is bounded (**R14**, **R21**).

### Concepts

- **A counter that cannot leak.** A slot must be freed however the thread ends. Let a value's [`Drop`](https://doc.rust-lang.org/std/ops/trait.Drop.html) free it.

### Steps

1. Count connections from the accept. Over the limit, drop the stream.
2. Split each connection into a reader and a writer: the writer thread owns a clone of the stream and takes frames from a bounded [`sync_channel`](https://doc.rust-lang.org/std/sync/mpsc/fn.sync_channel.html). Everything that is written goes through it, so frames can never be mixed together.
3. Make sure both threads end when the connection does.

### Check

```bash
cargo run -p draugr-harness -- 35 --bin /path/to/tether/target/debug/tether --stage clients
```

### Hints

<details>
<summary>Hint 1</summary>

[`TcpStream::try_clone`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.try_clone) gives a second handle to the same connection.
</details>

<details>
<summary>Hint 2</summary>

A receiver's iterator ends when every sender has been dropped.
</details>

### Pitfalls

- Closing the connection before the writer has sent your Close frame.

## Stage 12: Pass messages to everyone else (`broadcast`)

### Goal

With `--broadcast`, a message goes to every other client (**R15**).

### Concepts

- **The registry.** Shared state: for each open client, the sending end of its queue.
- **The slow reader.** One client that stops reading must not stop everyone. See [Broadcast](SPEC.md#broadcast).

### Steps

1. Register a client after its handshake and remove it when it ends.
2. Build the frame once and share it between the queues.
3. Use [`try_send`](https://doc.rust-lang.org/std/sync/mpsc/struct.SyncSender.html#method.try_send) for other clients. When a queue is full, shut that client's socket down.

### Check

```bash
cargo run -p draugr-harness -- 35 --bin /path/to/tether/target/debug/tether --stage broadcast
```

A browser makes a good second client. Open `http://127.0.0.1:8000/` from `python3 -m http.server 8000 --bind 127.0.0.1` in another folder, then in the developer console:

```js
const ws = new WebSocket("ws://127.0.0.1:9001/");
ws.onmessage = (event) => console.log(event.data);
ws.onopen = () => ws.send("hello from the browser");
```

### Hints

<details>
<summary>Hint 1</summary>

An [`Arc<[u8]>`](https://doc.rust-lang.org/std/sync/struct.Arc.html) is cheap to clone, however long the frame.
</details>

### Pitfalls

- Holding the registry's lock while you do something that can block.
- Registering a client after sending its `101`. A message sent in between would miss it, though the client believes it is connected.

## Stage 13: Say goodbye on Ctrl-C (`shutdown`)

### Goal

Ctrl-C sends every client a Close and ends the server within two seconds (**R16**).

### Concepts

- **A blocked `accept`.** Something must wake the accept loop. Connecting to your own port is one way.

### Steps

1. Set a flag from a [`ctrlc`](https://docs.rs/ctrlc) handler and wake the loop.
2. Queue a Close 1001 for each open client; shut down those still in the handshake.
3. Wait for the connections to finish, for at most 2 seconds, then return from `main`.

### Check

```bash
cargo run -p draugr-harness -- 35 --bin /path/to/tether/target/debug/tether --stage shutdown
```

### Hints

<details>
<summary>Hint 1</summary>

[`Condvar::wait_timeout_while`](https://doc.rust-lang.org/std/sync/struct.Condvar.html#method.wait_timeout_while) can wait for a count to reach zero with a time limit.
</details>

### Pitfalls

- Treating the client's answering Close as a new one and answering it again.

## Stage 14: The client's handshake (`connect`)

### Goal

`tether connect` upgrades a connection and checks the answer (**R17**).

### Concepts

- **Now you are on the other side.** The same head parser reads a response.
- **Randomness.** The key, and from the next stage every mask, comes from the operating system.

### Steps

1. Parse the URL into host, port and path. Unit test every rejection in [URL](SPEC.md#url).
2. Connect with a timeout, trying each address the name resolves to.
3. Send the request lines in the order given, and check the response.
4. For this stage, at end of input send a masked Close 1000, wait for the answer and exit.

### Check

Start your server, then:

```bash
tether connect ws://127.0.0.1:9001/ </dev/null
```

It prints nothing and exits with status 0, and the server logs a connection that opened and closed.

### Hints

<details>
<summary>Hint 1</summary>

[`getrandom::fill`](https://docs.rs/getrandom/latest/getrandom/fn.fill.html) fills a byte array.
</details>

<details>
<summary>Hint 2</summary>

[`ToSocketAddrs`](https://doc.rust-lang.org/std/net/trait.ToSocketAddrs.html) and [`TcpStream::connect_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.connect_timeout). A name with no port or an IPv6 literal in brackets needs care before you hand it over.
</details>

### Pitfalls

- Reusing one key. It must be new for each connection.
- Throwing away the bytes after the response head.

## Stage 15: Send what is typed, print what arrives (`talk`)

### Goal

A full duplex client (**R18**).

### Concepts

- **Two sources of events.** The keyboard and the network are both blocking, so each needs a thread. Both want to write to the socket, so writing needs one owner or one lock.
- **Close is a state.** After sending one, whoever tries to send data must be stopped.

### Steps

1. Read standard input on its own thread, with a limit on the line length.
2. Read frames on the main thread, using your parser (now forbidding masks) and assembler.
3. Put the writing half behind a [`Mutex`](https://doc.rust-lang.org/std/sync/struct.Mutex.html), together with the fact that a Close has been sent. Mask each frame with a new key.
4. Make end of input and Ctrl-C send the Close, then give the server `--timeout` seconds.
5. Print each message with one write and a flush.

### Check

```bash
printf 'one\ntwo\n' | tether connect ws://127.0.0.1:9001/
```

```text
one
two
```

### Hints

<details>
<summary>Hint 1</summary>

The main thread may return while the input thread is still blocked in a read. The process ends anyway.
</details>

<details>
<summary>Hint 2</summary>

[`BufRead::read_until`](https://doc.rust-lang.org/std/io/trait.BufRead.html#method.read_until) has no limit of its own; [`Read::take`](https://doc.rust-lang.org/std/io/trait.Read.html#method.take) gives it one.
</details>

### Pitfalls

- Holding the writer's lock while blocked on a read.
- [`println!`](https://doc.rust-lang.org/std/macro.println.html), which panics if stdout is a closed pipe.

## Stage 16: When the server ends it, or breaks the rules (`client-errors`)

### Goal

The exit status tells how the session ended (**R19**).

### Concepts

- **The same rules, mirrored.** A client fails a connection just as a server does, with masked frames.

### Steps

1. Answer a server's Close and choose the status from its code.
2. Treat an end of stream without a Close as an error.
3. Answer pings.
4. Fail the connection on each violation, and on a bad input line close with 1000.

### Check

```bash
cargo run -p draugr-harness -- 35 --bin /path/to/tether/target/debug/tether --stage client-errors
```

Then, with a server running, start a client and press Ctrl-C in the **server's** terminal. The client should exit with status 0.

Other servers do not all keep the rules. Some close TCP without answering your Close; `tether` then reports a connection that ended without one, and is right to.

### Pitfalls

- Calling [`std::process::exit`](https://doc.rust-lang.org/std/process/fn.exit.html) from a thread while output is still in a buffer.

## Stage 17: Settings from a file (`config`)

### Goal

The configuration file, with the right precedence (**R20**). Then a last pass for quality.

### Concepts

- **Four layers.** Flag, environment, file, default. `clap` handles the first two, so it must be able to tell you that neither was given.

### Steps

1. Make the flags `Option`s without `clap` defaults. Merge them with the file, then apply defaults.
2. Deserialize with `deny_unknown_fields`, and check ranges after merging.
3. Return exit status 2 for every mistake in what the user gave you.
4. Go through the [acceptance criteria](SPEC.md#acceptance-criteria). Add integration tests that start your server on port 0 and drive it from your client code.

### Check

```bash
cargo run -p draugr-harness -- 35 --bin /path/to/tether/target/debug/tether
```

### Hints

<details>
<summary>Hint 1</summary>

[`Option::or`](https://doc.rust-lang.org/std/option/enum.Option.html#method.or) chains two layers.
</details>

<details>
<summary>Hint 2</summary>

A `bool` flag that can also be "not given" needs `num_args = 0..=1` and `default_missing_value`. An argument with several values from the environment needs `value_delimiter`.
</details>

### Pitfalls

- A default in `clap` that silently beats the file.

### Go further

- Test your server with the [Autobahn testsuite](https://github.com/crossbario/autobahn-testsuite), against your own machine only.
- Fragment large outgoing messages, and let pings pass between the pieces.
- Implement `permessage-deflate` from [RFC 7692](https://www.rfc-editor.org/rfc/rfc7692).
