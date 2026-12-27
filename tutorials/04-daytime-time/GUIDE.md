# 04. Daytime and Time: guide

Ten stages. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R6** refer to it.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new tod
```

```bash
cd tod
```

Add these dependencies to `Cargo.toml`:

```toml
[dependencies]
anyhow = "1.0.105"
clap = { version = "4.6.10", features = ["derive", "env"] }
ctrlc = { version = "3.5.4", features = ["termination"] }
env_logger = "0.11.13"
jiff = "1.1.1"
log = "0.4.35"
serde = { version = "1.0.230", features = ["derive"] }
thiserror = "2.0.24"
toml = "1.2.3"
```

| Crate | Why |
|---|---|
| [`clap`](https://docs.rs/clap) | Command line parsing; its `env` feature reads environment variables too |
| [`thiserror`](https://docs.rs/thiserror), [`anyhow`](https://docs.rs/anyhow) | Error types in the library, context in the binary |
| [`log`](https://docs.rs/log), [`env_logger`](https://docs.rs/env_logger) | Diagnostics on stderr |
| [`jiff`](https://docs.rs/jiff) | Turning a count of seconds into a calendar date. Calendars are not what this tutorial teaches |
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | The configuration file (stage 9) |
| [`ctrlc`](https://docs.rs/ctrlc) | Running your code on Ctrl-C (stage 10) |

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs     parse arguments, set up logging, call the library, choose the exit code
  lib.rs      declares the modules
  wire.rs     encoding and decoding both reply formats; no I/O
  client.rs   asking, over TCP and UDP
  server.rs   listening and answering
  config.rs   the configuration file and precedence
```

The `log` calls appear under your **crate** name. Keep the package name `tod`, so that the logs read as in the spec.

To run the harness, stay in the Draugr repository and point it at your binary:

```bash
cargo run -p draugr-harness -- 4 --bin /path/to/tod/target/debug/tod --stage daytime
```

`--stage` runs every stage up to and including the one named, so earlier work stays checked. Run `cargo build` in your project first.

Run these in your project as you go, not only at the end:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

## Stage 1: Ask a Daytime server (`daytime`)

### Goal

`tod daytime` connects over TCP, reads the reply, and prints it safely (**R1**, **R2**, **R3**).

### Concepts

This is familiar ground: one message, ended by the close of the connection, as in [tutorial 03](https://github.com/1funct0ry/draugr/blob/main/tutorials/03-quote-of-the-day/GUIDE.md). Use the stage to lay out a project that will grow to two protocols and two transports.

- **Two axes.** *What* is asked (daytime or time) and *how* it travels (TCP or UDP) are independent. If your types keep them apart, you will not write four clients.
- **Untrusted output.** A server's bytes must be cleaned before they reach your terminal (**R2**).

### Steps

1. Define the command line with `clap`'s derive API: a top-level struct with `--version` and `--help`, and a subcommand enum with `daytime`. Give it `--host` and `--port` with the defaults from the spec. The `time` subcommand will take the same options; look at [`#[command(flatten)]`](https://docs.rs/clap/latest/clap/_derive/index.html#flattening) and [`Args`](https://docs.rs/clap/latest/clap/trait.Args.html) so that you write them once.
2. Turn on `env_logger` in `main`, at `info` when `RUST_LOG` is unset.
3. In the library, write a function that fetches the raw bytes of a TCP reply.
4. In `wire.rs`, write a separate function from raw bytes to printable text.
5. Print to stdout with [`write_all`](https://doc.rust-lang.org/std/io/trait.Write.html#method.write_all), and errors to stderr. Return an [`ExitCode`](https://doc.rust-lang.org/std/process/struct.ExitCode.html) from `main`.

### Check

Play the server with `nc` in one terminal:

```bash
printf 'Friday, December 25, 2026 09:00:00-UTC\r\n' | nc -l 127.0.0.1 1313
```

and ask in another:

```console
$ tod daytime
Friday, December 25, 2026 09:00:00-UTC
```

If `tod` does not return, your `nc` is holding the connection open; press Ctrl-C there. Then run the harness with `--stage daytime`.

### Hints

<details>
<summary>Hint 1</summary>

The `Read` trait can read until EOF into a growable buffer, however many pieces the reply arrives in.
</details>

<details>
<summary>Hint 2</summary>

[`TcpStream::connect`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.connect) accepts a `(host, port)` pair. You will change this in the next stage.
</details>

### Pitfalls

- Calling `read` once and taking that for the whole reply.
- `println!` panics when stdout is closed.

### Go further

Point your client at another Daytime server you run yourself, for example `socat TCP-LISTEN:1313,bind=127.0.0.1,reuseaddr,fork SYSTEM:date`.

## Stage 2: Fail cleanly (`client-limits`)

### Goal

The client never hangs, never uses unbounded memory, and says what went wrong (**R4** to **R7**).

### Concepts

- **A deadline** is a point in time ([`Instant`](https://doc.rust-lang.org/std/time/struct.Instant.html)) that the whole operation must finish by. A [read timeout](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.set_read_timeout) only limits one `read`, so give each call just the time that is left.
- **Bounded reads.** You must be able to tell "exactly the limit" from "more than the limit".

### Steps

1. Add `--timeout`. Let `clap` reject values out of range, and port 0 too (see `value_parser` ranges).
2. Resolve the host with [`ToSocketAddrs`](https://doc.rust-lang.org/std/net/trait.ToSocketAddrs.html) and use [`connect_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.connect_timeout) on each address until one works.
3. Write your own read loop that enforces the deadline and the 1024-byte limit.
4. Define an error enum with `thiserror`. Make every network message carry the address.

### Check

```console
$ tod daytime --port 9
error: cannot connect to 127.0.0.1:9: Connection refused (os error 61)
```

The wording and error number are yours and your system's. Then point the client at an `nc -l 127.0.0.1 1313` that sends nothing: after three seconds you should see "timed out". Run the harness with `--stage client-limits`.

### Hints

<details>
<summary>Hint 1</summary>

[`saturating_duration_since`](https://doc.rust-lang.org/std/time/struct.Instant.html#method.saturating_duration_since) gives the time left. A timeout of zero is an error, so treat "nothing left" as timed out before you set it.
</details>

<details>
<summary>Hint 2</summary>

A timed-out read has [`ErrorKind`](https://doc.rust-lang.org/std/io/enum.ErrorKind.html) `WouldBlock` on Unix and `TimedOut` on Windows. `Interrupted` means try again.
</details>

### Pitfalls

- Refusing exactly 1024 bytes, or accepting 1025.
- Losing the address when you convert an `io::Error` with `?`.

### Go further

Make your read loop accept any `R: Read` and unit test it with a reader of your own that returns one byte per call.

## Stage 3: Decode four bytes (`time`)

### Goal

`tod time` reads a Time reply over TCP and prints the date (**R8**, **R9**).

### Concepts

- **Byte order.** A `u32` is four bytes, and a computer may store them either way round. A protocol must pick one. Internet protocols use **network byte order**, which is big-endian. Never rely on your machine's own order. Look at [`u32::from_be_bytes`](https://doc.rust-lang.org/std/primitive.u32.html#method.from_be_bytes) and [`to_be_bytes`](https://doc.rust-lang.org/std/primitive.u32.html#method.to_be_bytes). Here is the idea in another setting, the width field of a made-up image header:

  ```rust
  fn main() {
      let width: u16 = 640;
      println!("{:02x?}", width.to_be_bytes()); // [02, 80]
      println!("{:02x?}", width.to_le_bytes()); // [80, 02]
      println!("{}", u16::from_be_bytes([0x02, 0x80])); // 640
  }
  ```

- **Epochs.** A count of seconds means nothing without its starting point. This protocol counts from 1900; Unix and Rust's libraries count from 1970.
- **Wrap-around.** Read [The year 2036](SPEC.md#the-year-2036). Decide which integer type you need for the arithmetic *before* it can overflow or go negative.
- **Fixed-length framing.** You know exactly how many bytes you want, so you do not wait for the close.

### Steps

1. In `wire.rs`, write the two conversions, between Unix seconds and the four bytes. You need only the decoding half now; the server will need the other.

   ```rust,ignore
   pub fn encode_time(unix: i64) -> [u8; 4] {
       todo!()
   }

   pub fn decode_time(bytes: [u8; 4]) -> i64 {
       todo!()
   }
   ```

2. Unit test them against every row of the table in [Example sessions](SPEC.md#example-sessions). Do this before touching a socket.
3. Turn Unix seconds into text with [`jiff::Timestamp::from_second`](https://docs.rs/jiff/latest/jiff/struct.Timestamp.html#method.from_second). See what its `Display` prints.
4. Add the `time` subcommand. Its default port differs from that of `daytime`.
5. Read exactly four bytes within your deadline. An early close is its own error.

### Check

```bash
printf '\xee\xd8\xaf\x10' | nc -l 127.0.0.1 3737
```

```console
$ tod time
2026-12-25T09:00:00Z
```

Run the harness with `--stage time`.

### Hints

<details>
<summary>Hint 1</summary>

[`i64`](https://doc.rust-lang.org/std/primitive.i64.html) holds every value in this problem with room to spare. [`i64::from`](https://doc.rust-lang.org/std/convert/trait.From.html) widens a `u32` without loss.
</details>

<details>
<summary>Hint 2</summary>

Keeping the low 32 bits of a larger number is exactly what the remainder after 2³² gives you. [`rem_euclid`](https://doc.rust-lang.org/std/primitive.i64.html#method.rem_euclid) stays non-negative.
</details>

<details>
<summary>Hint 3</summary>

[`read_exact`](https://doc.rust-lang.org/std/io/trait.Read.html#method.read_exact) reads a fixed number of bytes, but a read timeout restarts on every internal call. Can your stage 2 loop do this job with a different limit?
</details>

### Pitfalls

- Testing the highest bit after you have added the epoch offset instead of before.
- `as` casts that silently drop bits. Use them only where dropping bits is the point, and say so in a comment.

### Go further

Print how far the server's clock is from yours. Why is the answer only good to within a second or so?

## Stage 4: Ask over UDP (`udp-client`)

### Goal

`--udp` asks either service with a datagram (**R10**, **R12**).

### Concepts

- **Datagrams, not streams.** UDP sends packets one at a time. Each arrives whole or not at all, in any order, possibly twice. There is no connection, no EOF and no `Read`/`Write` as you know them.
- **[`UdpSocket`](https://doc.rust-lang.org/std/net/struct.UdpSocket.html).** You [`bind`](https://doc.rust-lang.org/std/net/struct.UdpSocket.html#method.bind) it first, even as a client; port 0 lets the system choose.
- **A "connected" UDP socket** sends nothing to establish anything. [`connect`](https://doc.rust-lang.org/std/net/struct.UdpSocket.html#method.connect) only records the other address: then `send` and `recv` work, datagrams from anyone else are filtered out, and most systems report "port unreachable" to you.
- **Truncation.** [`recv`](https://doc.rust-lang.org/std/net/struct.UdpSocket.html#method.recv) puts a datagram into your buffer and throws away what does not fit, usually without saying so.
- **Address families.** A socket bound to an IPv4 address cannot send to an IPv6 one.

### Steps

1. Add the `--udp` flag.
2. Bind a socket of the same family as the server's address, connect it, send an empty datagram, receive one datagram.
3. Set a read timeout before receiving. Without one, a lost datagram hangs your program forever.
4. Choose your buffer size so that a reply that is too long cannot pass for a good one. This applies to both protocols.
5. Reuse your `wire.rs` functions; only the transport is new.

### Check

`nc` cannot play this server: on some systems it exits when the empty request arrives. [`socat`](http://www.dest-unreach.org/socat/) can. This answers every datagram on port 1313 with a line of text:

```bash
socat UDP4-RECVFROM:1313,bind=127.0.0.1,fork SYSTEM:'echo typed reply'
```

```console
$ tod daytime --udp
typed reply
```

For the Time service, put the four bytes in a file and have it send that:

```bash
printf '\xee\xd8\xaf\x10' > reply.bin
```

```bash
socat UDP4-RECVFROM:3737,bind=127.0.0.1,fork SYSTEM:'cat reply.bin'
```

```console
$ tod time --udp
2026-12-25T09:00:00Z
```

Stop `socat` with Ctrl-C. Run the harness with `--stage udp-client`.

### Hints

<details>
<summary>Hint 1</summary>

If a buffer is one byte bigger than the largest acceptable reply, what does a full buffer tell you?
</details>

<details>
<summary>Hint 2</summary>

`SocketAddr` can tell you whether it [`is_ipv4`](https://doc.rust-lang.org/std/net/enum.SocketAddr.html#method.is_ipv4). The "any address" constants are on [`Ipv4Addr`](https://doc.rust-lang.org/std/net/struct.Ipv4Addr.html#associatedconstant.UNSPECIFIED) and [`Ipv6Addr`](https://doc.rust-lang.org/std/net/struct.Ipv6Addr.html#associatedconstant.UNSPECIFIED).
</details>

### Pitfalls

- A 4-byte buffer for a 4-byte reply: a 5-byte datagram then looks perfectly good.
- `localhost` may resolve to `::1` first while your server listens on `127.0.0.1`. Try each address.

### Go further

Capture your own traffic with `sudo tcpdump -i lo0 -X udp port 1313` (`-i lo` on Linux) and find the empty request.

## Stage 5: Cope with loss (`udp-retry`)

### Goal

A lost datagram is sent again; a dead server is given up on (**R6**, **R11**).

### Concepts

TCP notices lost data and resends it for you. UDP does not, so reliability is now your job:

- **You cannot detect loss.** You can only run out of patience. Whether the request was lost, the reply was lost, or the server is slow looks the same to you.
- **So a request may be handled twice.** That is harmless here, because asking the time changes nothing. Such requests are called **idempotent**, and they are what makes blind resending safe.
- **Bounded retries.** Give up eventually, and make the total wait something a user can predict.

### Steps

1. Add `--retries`.
2. Put send and receive in a loop. Only a timeout leads to another attempt; other errors end it at once.
3. Log each retry at `warn` or `debug`. It goes to stderr, so scripts are not disturbed.
4. Report "timed out" with the address after the last attempt.

### Check

```console
$ tod time --udp --port 9 --timeout 1
error: cannot receive from 127.0.0.1:9: Connection refused (os error 61)
```

Here the system told you that nobody is there. To see real silence, run a server that receives and never answers, and reports each datagram:

```bash
socat -u -d -d UDP4-RECV:3737,bind=127.0.0.1 /dev/null
```

`tod time --udp --timeout 1` should give up after about three seconds, and `socat` should log `received packet with 0 bytes` three times. Run the harness with `--stage udp-retry`.

### Hints

<details>
<summary>Hint 1</summary>

Is `retries` the number of attempts, or the number of extra ones? Check what your loop does when it is 0.
</details>

<details>
<summary>Hint 2</summary>

The socket stays the same across attempts, so a slow reply to the first can satisfy the second.
</details>

### Pitfalls

- Making a new socket for each attempt: the late reply is then sent to a port nobody holds.
- Retrying at once on "connection refused", in a tight burst.

### Go further

Double the wait after each attempt (exponential backoff), behind a flag. Why do real protocols also add a random amount?

## Stage 6: Serve over TCP (`serve-tcp`)

### Goal

`tod serve` answers both services over TCP, with a real or a fixed clock (**R13** to **R16**). One client at a time per service is fine for now.

### Concepts

- **Two listeners.** `accept` blocks, so two ports need two threads. See [`std::thread`](https://doc.rust-lang.org/std/thread/).
- **Bind first, then serve.** If the second port is taken, you want to fail before answering anyone on the first.
- **Making time testable.** Code that reads the system clock cannot be given an expected answer. Ask a value of your own type for "now", and let it be fixed or real. [`SystemTime`](https://doc.rust-lang.org/std/time/struct.SystemTime.html) is the standard library's clock; `jiff::Timestamp::now` is another way in.

### Steps

1. Add the `serve` subcommand with its flags. `--clock` must accept negative numbers when written `--clock=-5`; give it a range.
2. Reject equal non-zero ports as a usage error.
3. Define the clock, something like:

   ```rust,ignore
   #[derive(Debug, Clone, Copy)]
   pub enum Clock { System, Fixed(i64) }
   ```

4. Add the daytime formatting to `wire.rs`. [`strftime`](https://docs.rs/jiff/latest/jiff/fmt/strtime/index.html) can produce the whole line; check which specifier gives a day with no leading zero.
5. Separate creating the server from running it, so that a test can bind port 0 and ask which ports it got:

   ```rust,ignore
   pub struct Server { /* listeners and settings */ }

   impl Server {
       pub fn bind(/* settings */) -> Result<Self, ServerError> {
           todo!()
       }

       pub fn run(self) -> Result<(), ServerError> {
           todo!()
       }
   }
   ```

6. For each connection: write the whole reply, then [shut down](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.shutdown) the sending side.
7. Log the two `listening on` lines.

### Check

```console
$ tod serve --clock 1798189200
[2026-12-25T09:00:00Z INFO  tod::server] daytime listening on 127.0.0.1:1313
[2026-12-25T09:00:00Z INFO  tod::server] time listening on 127.0.0.1:3737
```

The timestamps on your log lines are the real time. In another terminal:

```console
$ nc 127.0.0.1 1313
Friday, December 25, 2026 09:00:00-UTC
$ nc 127.0.0.1 3737 | xxd
00000000: eed8 af10                                ....
```

Run the harness with `--stage serve-tcp`.

### Hints

<details>
<summary>Hint 1</summary>

Which service a listener belongs to is data. One accept loop that takes it as a parameter serves both.
</details>

<details>
<summary>Hint 2</summary>

The same function can produce the reply bytes for either service from a Unix time. You will need it again for UDP.
</details>

### Pitfalls

- Reading the system clock once at startup and serving that forever.
- Ending the server when one `accept` or write fails (**R23**). Log it and carry on. After a failed `accept`, sleep briefly so a repeating error cannot spin the loop.

### Go further

Serve your own `tod time` from a `--clock` in 2040 and check that the date survives the round trip.

## Stage 7: Treat TCP clients well (`tcp-clients`)

### Goal

Clients that talk, linger or arrive in crowds cannot disturb the others (**R19** to **R22**).

### Concepts

You solved each of these in tutorial 03:

- Closing a socket with unread input causes a **reset**, so **drain** after you shut down your sending side.
- A drain needs a **deadline**, or a silent client holds it open.
- A slow client must have its own **thread**, and the number of threads needs a **ceiling**, held by a guard whose [`Drop`](https://doc.rust-lang.org/std/ops/trait.Drop.html) gives the place back.

What differs: two accept loops now share **one** ceiling. Checking a counter and then raising it was safe with a single accept loop. Is it still?

### Steps

1. Spawn a thread per connection with [`thread::Builder`](https://doc.rust-lang.org/std/thread/struct.Builder.html).
2. After the half-close, discard input until EOF or until 1 second has passed. Set a write timeout too.
3. Keep one shared count of open connections, and take a place from it in a single atomic step.

### Check

```console
$ (printf 'hello\n'; sleep 1) | nc 127.0.0.1 1313
Friday, December 25, 2026 09:00:00-UTC
```

Run the harness with `--stage tcp-clients`.

### Hints

<details>
<summary>Hint 1</summary>

[`AtomicUsize::fetch_update`](https://doc.rust-lang.org/std/sync/atomic/type.AtomicUsize.html#method.fetch_update) changes a value only if your closure agrees, without another thread getting in between. Rust 1.95 added the same method under the name [`try_update`](https://doc.rust-lang.org/std/sync/atomic/type.AtomicUsize.html#method.try_update), and Rust 1.99 deprecated `fetch_update`, so use `try_update` if your toolchain has it.
</details>

<details>
<summary>Hint 2</summary>

Make the guard the only way to obtain a place: a function that returns `Option<Guard>`.
</details>

### Pitfalls

- `load` followed by `fetch_add` from two accept loops: both can see 63.
- A `read_to_end` to discard input lets a client fill your memory.

### Go further

Replace the drain threads with one thread that keeps a list of draining sockets in non-blocking mode. What did you gain, and what did it cost?

## Stage 8: Serve over UDP (`serve-udp`)

### Goal

The server answers datagrams on both ports (**R17**, **R18**, **R21**).

### Concepts

- **No connections.** One socket hears every client. [`recv_from`](https://doc.rust-lang.org/std/net/struct.UdpSocket.html#method.recv_from) tells you who sent each datagram, and [`send_to`](https://doc.rust-lang.org/std/net/struct.UdpSocket.html#method.send_to) answers that address. Do not `connect` a server socket.
- **No need for a thread per request.** Answering takes microseconds and never waits for the client, so one thread per socket is enough. That makes four threads in all.
- **Same number, separate worlds.** TCP port 1313 and UDP port 1313 are different ports. With port 0, the system picks the TCP one and you ask for the same number on UDP (**R14**).
- **Reflection.** A UDP source address can be forged, so a reply can be aimed at a third party. A forged source can even be another automatic responder, and then the two answer each other endlessly. **R18** closes the best known form of that.

### Steps

1. Bind the two UDP sockets in `Server::bind`, after the listeners.
2. Run a receive loop on each. A small buffer is enough, since you ignore the contents.
3. Check the source port before answering. Make the rule a tiny function and unit test it: the harness cannot send from a port below 1024.
4. Log errors and continue.

### Check

```console
$ echo | nc -u -w1 127.0.0.1 1313
Friday, December 25, 2026 09:00:00-UTC
$ echo | nc -u -w1 127.0.0.1 3737 | xxd
00000000: eed8 af10                                ....
$ tod daytime --udp
Friday, December 25, 2026 09:00:00-UTC
```

`nc -u` cannot send an empty datagram, which is why `echo` sends a newline. Run the harness with `--stage serve-udp`.

### Hints

<details>
<summary>Hint 1</summary>

On Linux and macOS an oversized datagram is silently cut to your buffer, which is fine here. On Windows `recv_from` returns an error instead.
</details>

<details>
<summary>Hint 2</summary>

On Windows, a "port unreachable" from an earlier reply can surface as an error on the next `recv_from`. Treating receive errors as non-fatal covers it.
</details>

### Pitfalls

- Replying to your own address or port instead of the sender's.
- Returning from the loop on the first error, which silently turns the service off.

### Go further

Write integration tests in `tests/` that bind port 0, run the server on a background thread and query all four sockets.

## Stage 9: Configuration file (`config`)

### Goal

Settings can come from a flag, the environment or a TOML file, in that order (**R24**).

### Concepts

As in tutorial 03, with one difference: `daytime` and `time` share options but read **different keys** from the file.

### Steps

1. Attach environment variable names to your `clap` arguments, and make them `Option<T>` without clap defaults, so that the file can win.
2. Define the file structure with `serde` and reject unknown keys in every table.
3. Write the merge as a pure function and test it. Each setting is: command line or environment, else file, else default.
4. Check file values against the same ranges as the flags, and name the key in the message.

### Check

```toml
[server]
clock = 0

[client]
timeout = 1
```

Save it as `tod.toml`:

```console
$ tod serve --config tod.toml
```

and `tod daytime` then prints `Thursday, January 1, 1970 00:00:00-UTC`. Run the harness with `--stage config`.

### Hints

<details>
<summary>Hint 1</summary>

[`Option::or`](https://doc.rust-lang.org/std/option/enum.Option.html#method.or) then [`unwrap_or`](https://doc.rust-lang.org/std/option/enum.Option.html#method.unwrap_or) is the whole precedence chain.
</details>

<details>
<summary>Hint 2</summary>

Keep `toml`'s error as the source of yours, and print the whole chain (`{:#}` with `anyhow`): it names the unknown key and the line.
</details>

### Pitfalls

- Validating ports that must differ before the file has been merged in.

### Go further

Add `--print-config` to show the effective settings.

## Stage 10: Stop cleanly on Ctrl-C (`shutdown`)

### Goal

Ctrl-C stops all four loops, lets open connections finish, and exits with status 0 (**R25**).

### Concepts

You have four blocked calls: two `accept`s and two `recv_from`s. A shared [`AtomicBool`](https://doc.rust-lang.org/std/sync/atomic/type.AtomicBool.html) only helps if each loop wakes often enough to look at it.

- A listener can be made [non-blocking](https://doc.rust-lang.org/std/net/struct.TcpListener.html#method.set_nonblocking), with a short sleep when there is nothing to accept.
- A UDP socket can have a short [read timeout](https://doc.rust-lang.org/std/net/struct.UdpSocket.html#method.set_read_timeout), so `recv_from` returns regularly.

### Steps

1. Let `main` install the `ctrlc` handler and hand the library the flag.
2. Make each loop check it.
3. Join the four threads, then wait until the open-connection count is zero.
4. Return normally.

### Check

```console
$ tod serve
[2026-12-25T09:00:00Z INFO  tod::server] daytime listening on 127.0.0.1:1313
[2026-12-25T09:00:00Z INFO  tod::server] time listening on 127.0.0.1:3737
^C
$ echo $?
0
```

Run the whole suite by leaving out `--stage`.

### Hints

<details>
<summary>Hint 1</summary>

[`thread::scope`](https://doc.rust-lang.org/std/thread/fn.scope.html) joins its threads for you and lets them borrow from the server.
</details>

<details>
<summary>Hint 2</summary>

A timeout from the UDP read is now normal, not worth a log line. On some systems an accepted stream inherits non-blocking mode; set it back.
</details>

### Pitfalls

- [`std::process::exit`](https://doc.rust-lang.org/std/process/fn.exit.html) in the handler cuts off replies in flight.
- Installing the handler for the client commands too.

## Finishing

Before you call it done, go through the [acceptance criteria](SPEC.md#acceptance-criteria):

```bash
cargo fmt --check
```

```bash
cargo clippy --all-targets -- -D warnings
```

```bash
cargo test
```

Then search your code for `unwrap`, `expect`, `[` indexing, `as` and `panic!`. For each, ask what input could reach it.
