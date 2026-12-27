# 49. Event-loop echo server: guide

Thirteen stages. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R9** refer to it.

The first eight stages are the server. The next three are the load client. The last two finish both.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new gyre
```

```bash
cd gyre
```

Add these dependencies to `Cargo.toml`:

```toml
[dependencies]
anyhow = "1.0.105"
clap = { version = "4.6.10", features = ["derive", "env"] }
env_logger = "0.11.13"
log = "0.4.35"
mio = { version = "1.2.6", features = ["os-poll", "net"] }
serde = { version = "1.0.230", features = ["derive"] }
signal-hook = "0.4.6"
signal-hook-mio = { version = "0.3.0", features = ["support-v1_0"] }
thiserror = "2.0.24"
toml = "1.2.3"
```

| Crate | Why |
|---|---|
| [`mio`](https://docs.rs/mio) | A thin, portable layer over `epoll` (Linux) and `kqueue` (macOS), with non-blocking sockets |
| [`signal-hook`](https://docs.rs/signal-hook), [`signal-hook-mio`](https://docs.rs/signal-hook-mio) | Signals delivered as events in your loop (stage 13) |
| [`clap`](https://docs.rs/clap) | Command line parsing; its `env` feature reads environment variables too |
| [`thiserror`](https://docs.rs/thiserror), [`anyhow`](https://docs.rs/anyhow) | Error types in the library, context in the binary |
| [`log`](https://docs.rs/log), [`env_logger`](https://docs.rs/env_logger) | Diagnostics, on stderr |
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | The configuration file (stage 12) |

`mio` is not an async runtime. It tells you which sockets are ready and leaves every decision to you. That is the point.

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs        parse arguments, set up logging, call the library, choose the exit code
  lib.rs         declares the modules
  config.rs      flags, file and defaults merged into plain settings
  conn.rs        one server connection: its buffer and what to do next
  server.rs      the server's event loop
  pattern.rs     the bytes the load client sends
  swarm.rs       the load client's event loop
```

Three rules will save you rewrites:

- **Nothing blocks except the poll.** No `sleep`, no `write_all`, no `read_exact`, no `std::net` socket calls inside the loop.
- **A connection is a value.** Everything you need to continue it later is in one struct. The loop's job is to find the right struct and ask it to make progress.
- **Keep the connection logic free of `mio`.** If `conn.rs` takes anything that implements `Read + Write`, a unit test can hand it a fake socket that accepts three bytes and then says `WouldBlock`.

To run the harness, stay in the Draugr repository and point it at your binary:

```bash
cargo run -p draugr-harness -- 49 --bin /path/to/gyre/target/debug/gyre --stage cli
```

`--stage` runs every stage up to and including the one named, so earlier work stays checked. Run `cargo build` in your project first.

Run these in your project as you go:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

## Stage 1: Parse the command line (`cli`)

### Goal

`gyre serve` and `gyre swarm` accept their flags and reject bad values (**R1**). Neither does anything yet.

### Concepts

- [The command line](SPEC.md#command-line) is the whole interface. Declaring ranges in the parser means the rest of the program never sees a bad value.

### Steps

1. Declare the two subcommands with `clap`'s derive API, with every flag and its environment variable.
2. Give each number the range from the specification.
3. In `main`, call a function in your library for each subcommand, and turn its error into exit status 1.

### Check

```bash
cargo run -- serve --buffer 63
```

prints a usage error and exits with status 2.

```bash
cargo run -p draugr-harness -- 49 --bin /path/to/gyre --stage cli
```

### Hints

<details>
<summary>Hint 1</summary>

[`clap::value_parser!(u64).range(1..=3600)`](https://docs.rs/clap/latest/clap/macro.value_parser.html) checks a range. `range` is available for the fixed-width integer types; convert to `usize` afterwards.

</details>

<details>
<summary>Hint 2</summary>

In stage 12 a configuration file joins in, and you will need to know whether a flag was *given*. Make the settings `Option`s now, and apply defaults in your own code.

</details>

### Pitfalls

- `--port 0` is allowed for `serve` and not for `swarm`.

## Stage 2: Wait for events (`listen`)

### Goal

`gyre serve` listens, logs the address, and accepts connections from an event loop. It holds them and says nothing (**R2**, **R3**).

### Concepts

- A **blocking** call parks the thread until it can finish. With one thread and many sockets, parking on one of them starves the rest.
- A **non-blocking** socket never parks. An operation that cannot proceed fails at once with [`ErrorKind::WouldBlock`](https://doc.rust-lang.org/std/io/enum.ErrorKind.html#variant.WouldBlock). This is not a failure, it means "later".
- **Readiness**: you register each socket with a [`Poll`](https://docs.rs/mio/latest/mio/struct.Poll.html), and one call sleeps until at least one of them can make progress. A [`Token`](https://docs.rs/mio/latest/mio/struct.Token.html), a number you choose, says which.
- `mio` is **edge-triggered**: it reports that something *changed*, not that it is still true. After an event you must repeat the operation until it returns `WouldBlock`, or you may never hear of that socket again. Read [draining readiness](https://docs.rs/mio/latest/mio/struct.Poll.html#draining-readiness) carefully; half the bugs in this tutorial are this one.

### Steps

1. Bind a [`mio::net::TcpListener`](https://docs.rs/mio/latest/mio/net/struct.TcpListener.html) and register it for reading under a token of its own.
2. Log the address the listener really has.
3. Loop: poll with no timeout, then handle each event.
4. On a listener event, accept **until `WouldBlock`**. Give each new socket a token and keep it in a map from token to connection.
5. Treat an interrupted poll as nothing having happened.

### Check

```bash
cargo run -- serve
```

```bash
nc 127.0.0.1 7007
```

`nc` stays connected and silent. Start a second copy of the server: it fails, names the address and exits with status 1.

### Hints

<details>
<summary>Hint 1</summary>

`mio::net::TcpListener::bind` takes a `SocketAddr`, not a string. [`ToSocketAddrs`](https://doc.rust-lang.org/std/net/trait.ToSocketAddrs.html) resolves a host name, once, before the loop starts.

</details>

<details>
<summary>Hint 2</summary>

A dropped `TcpStream` is closed. If `nc` exits at once, you are not storing the accepted sockets.

</details>

### Pitfalls

- Events are not promises. A wakeup can be spurious, and the next operation may still say `WouldBlock`.
- Never reuse a token while its old socket is still registered.

### Go further

- Run `strace -f` (Linux) or `sudo dtruss` (macOS) on your server and watch which system call it sleeps in.

## Stage 3: Echo many connections (`echo`)

### Goal

Every connection gets its bytes back, all at the same time, and a half-close is answered with everything and then EOF (**R4** to **R7**).

### Concepts

- [Framing](SPEC.md#framing): there is none.
- With threads, "where I am with this client" lived on the thread's stack. Here it must live in the connection value.

### Steps

1. Register each accepted socket for reading **and** writing. With edge triggering, a socket that is simply writable does not wake you again and again.
2. On a readable event, read until `WouldBlock`, writing back what each read returned.
3. A read of 0 bytes is EOF. Remove the connection and drop the socket.
4. Any other error: log it, remove that connection, carry on.
5. For now, assume each write takes everything. The next stage removes that assumption.

### Check

Open two terminals with `nc 127.0.0.1 7007` and type in both. Then:

```bash
printf 'hello\n' | nc -w 1 127.0.0.1 7007
```

```text
hello
```

### Hints

<details>
<summary>Hint 1</summary>

`Interrupted` means "call again". `WouldBlock` means "stop, and wait for an event". Everything else ends the connection. Decide this in one place.

</details>

<details>
<summary>Hint 2</summary>

The borrow checker will object if you remove a connection from the map while you hold a reference into it. Let the connection's method **return** whether it is finished, and remove it afterwards.

</details>

### Pitfalls

- Reading once per event works with a small test and hangs with a large one.
- Use one fixed read buffer for the whole server. There is only one thread, so there is only ever one user.

## Stage 4: Keep what the socket would not take (`partial`)

### Goal

Large transfers arrive intact, even when the client reads slowly (**R8**).

### Concepts

- A non-blocking `write` may take **some** of your bytes, or none. The rest is now your problem.
- **Writable events**: when a full socket has room again, `mio` tells you. That is your cue to continue.
- Order: nothing new may be written while older bytes are still waiting.

### Steps

1. Give each connection a buffer of bytes waiting to be sent, and remember how much of it has gone.
2. On every event for a connection, first try to empty the buffer, then read more.
3. Append what you read, and write from the front.
4. Handle EOF when bytes are waiting: do not close yet.

For now the buffer may grow as large as it needs to.

### Check

```bash
cargo run -p draugr-harness -- 49 --bin /path/to/gyre --stage partial
```

### Hints

<details>
<summary>Hint 1</summary>

[`VecDeque<u8>`](https://doc.rust-lang.org/std/collections/struct.VecDeque.html) with `as_slices` and `drain` works. So does a `Vec<u8>` with an offset, or a fixed ring. Whichever you choose, the next stage caps its size.

</details>

<details>
<summary>Hint 2</summary>

Write a fake socket for your tests: a type implementing `Read` and `Write` that returns data in small pieces, accepts a few bytes per write, and sometimes fails with `WouldBlock`. It finds ordering bugs in milliseconds that a real network shows once a week.

</details>

### Pitfalls

- `write_all` on a non-blocking socket returns an error half-way and does not say how much it wrote. Do not use it.
- A write that returns `Ok(0)` for a non-empty slice is an error. Do not loop on it.

### Go further

- You could instead change a connection's [`Interest`](https://docs.rs/mio/latest/mio/struct.Interest.html) with `reregister`, asking for writable only while bytes wait. Compare the system calls each design makes.

## Stage 5: Stop reading when full (`backpressure`)

### Goal

A client that sends and never reads costs the server `--buffer` bytes and no more, and delays nobody (**R9**).

### Concepts

- **Backpressure**: if you stop reading, the kernel's receive buffer fills, TCP closes the window, and the sender's writes block. See [the example](SPEC.md#error-and-edge-case-examples).
- The edge-triggered trap. When you stop reading with data still in the socket, **no new event will remind you** that it is there.
- **Fairness**: "read until `WouldBlock`" never ends for a client that sends as fast as you echo.

### Steps

1. Cap the waiting bytes at `--buffer`, and never read more than there is room for.
2. When a writable event lets you send waiting bytes, go back to reading in the same turn. Keep going until something says `WouldBlock`.
3. Limit how much work one connection gets in one turn.
4. If a connection used up its turn but could still go on, remember that yourself, give the others their turn, and come back to it **without** waiting for an event.

### Check

In one terminal, with the server running:

```bash
cat /dev/zero | nc 127.0.0.1 7007 > /dev/null
```

In another, `nc 127.0.0.1 7007` still answers at once. Then:

```bash
cargo run -p draugr-harness -- 49 --bin /path/to/gyre --stage backpressure
```

The harness writes without reading until your server stops taking data. It fails if 64 MiB go in.

### Hints

<details>
<summary>Hint 1</summary>

Think of a connection as having work to do while either of two things can move: waiting bytes to the socket, or socket bytes into free room. A turn ends when both are blocked, or when its budget is spent. Those are two different results, and the loop needs to know which it got.

</details>

<details>
<summary>Hint 2</summary>

A list of tokens that are still ready, plus a poll timeout of zero while the list is not empty, is enough. `poll` takes `Option<Duration>`.

</details>

<details>
<summary>Hint 3</summary>

A read into an empty slice returns `Ok(0)`, which looks exactly like EOF. Check for room before you read.

</details>

### Pitfalls

- A server that hangs on large transfers here is almost always waiting for an event that will never come.
- A server using 100% of a processor while idle is retrying something that said `WouldBlock`.

### Go further

- Measure throughput with `--buffer 64`, `1024`, `16384` and `1048576`. Explain the curve.

## Stage 6: Finish what is waiting (`halfclose`)

### Goal

EOF while bytes wait sends every byte before closing, and a client that vanishes mid-way takes only its own connection with it (**R6**, **R7**).

### Concepts

- [The states](SPEC.md#states): *Open*, *Full*, *Draining*, *Closed*.
- After EOF there is nothing more to read, but plenty of reasons to keep the socket.

### Steps

1. Record that EOF has arrived, instead of closing on it.
2. Close when EOF has arrived **and** nothing waits.
3. Check what happens when a write fails with `BrokenPipe` or `ConnectionReset`.

### Check

```bash
head -c 10000000 /dev/urandom > in.bin
```

```bash
nc -w 2 127.0.0.1 7007 < in.bin > out.bin
```

```bash
cmp in.bin out.bin
```

`cmp` prints nothing. (`-w 2` makes `nc` give up after two quiet seconds. Versions of `nc` differ in whether they half-close at the end of their input, and the harness checks the half-close exactly.)

### Hints

<details>
<summary>Hint 1</summary>

An `enum` for the state, or two facts (`eof_seen`, waiting bytes), both work. Write the unit test with your fake socket first: EOF arrives while the fake refuses all writes.

</details>

### Pitfalls

- Once you have seen EOF, do not read again. It will return 0 again, at once, for ever.
- Rust ignores `SIGPIPE`, so writing to a closed connection is an ordinary error, not the end of your program.

## Stage 7: Cap the number of connections (`limit`)

### Goal

`--max-conns` is enforced, and failing to accept never breaks or spins the server (**R10**, **R11**).

### Concepts

- Each connection holds a **file descriptor**, and a process has a limited number (`ulimit -n`).
- When `accept` fails with "too many open files", what happens to the waiting connection depends on the system. Linux leaves it **in the queue**: retrying at once fails again, and waiting for a new event may wait for ever. macOS may drop it, and the client sees its connection close.

### Steps

1. When the map is full, accept, log `connection limit reached`, and drop the new socket.
2. Treat `ConnectionAborted` from `accept` as one lost client: go on accepting.
3. On any other accept error, log it, and arrange to try again about 100 ms later, from the loop, without sleeping.

### Check

```bash
cargo run -- serve --max-conns 1
```

Connect two `nc` clients: the second ends at once. Then try the descriptor limit:

```bash
(ulimit -n 24; ./target/debug/gyre serve)
```

```bash
./target/debug/gyre swarm --connections 60
```

(The second command works after stage 10.) The server logs the errors, keeps running, and does not use a whole processor.

### Hints

<details>
<summary>Hint 1</summary>

Keep an `Option<Instant>` for "try accepting again at". It becomes one more deadline that shortens the poll timeout, like the ones in the next stage.

</details>

### Pitfalls

- Returning the accept error from your loop stops the whole server because of one bad moment.

## Stage 8: Close what has gone quiet (`idle`)

### Goal

A connection that moves no bytes for `--idle-timeout` seconds is closed (**R12**).

### Concepts

- There is no `set_read_timeout` on a non-blocking socket. A timer is **your** data: a time of last progress per connection.
- The poll timeout turns time into one more event: sleep until the earliest deadline, or until a socket is ready.

### Steps

1. Record an [`Instant`](https://doc.rust-lang.org/std/time/struct.Instant.html) on each connection when it is created and whenever a byte is read or written.
2. Before each poll, work out how long until the next deadline.
3. After each poll, close the connections whose deadline has passed, and log `idle timeout`.

### Check

```bash
cargo run -- serve --idle-timeout 3
```

A silent `nc` is disconnected after three seconds. One in which you type every second is not.

### Hints

<details>
<summary>Hint 1</summary>

Scanning every connection is fine for a thousand. [`saturating_duration_since`](https://doc.rust-lang.org/std/time/struct.Instant.html#method.saturating_duration_since) avoids a negative result.

</details>

<details>
<summary>Hint 2</summary>

With no connections and no pending retry there is no deadline: the timeout is `None`, and the server sleeps.

</details>

### Pitfalls

- Restarting the timer on every *event*, rather than on every byte, lets a stuck connection live for ever.
- A timeout shorter than a millisecond may be rounded. Make sure a deadline that is nearly due cannot turn into a busy loop.

### Go further

- Replace the scan with a [`BinaryHeap`](https://doc.rust-lang.org/std/collections/struct.BinaryHeap.html) or a `BTreeSet` of deadlines. What happens to a heap entry when its connection makes progress? Look up "timer wheel".

## Stage 9: Connect without blocking (`swarm`)

### Goal

`gyre swarm` connects, sends one message, checks the echo, half-closes, reads EOF and prints the summary (**R15**, **R17**).

### Concepts

- [The load client's data](SPEC.md#the-load-clients-data).
- A **non-blocking connect** returns before the connection exists. `mio` documents a [three-step check](https://docs.rs/mio/latest/mio/net/struct.TcpStream.html#method.connect): wait for writable, ask [`take_error`](https://docs.rs/mio/latest/mio/net/struct.TcpStream.html#method.take_error), then [`peer_addr`](https://docs.rs/mio/latest/mio/net/struct.TcpStream.html#method.peer_addr).
- A connection now has **phases**: connecting, exchanging, closing, done.

### Steps

1. Write `pattern` with unit tests from the table in the specification, for example `pub fn pattern(connection: usize, round: usize, size: usize) -> Vec<u8>`.
2. Start the connections and register them for reading and writing.
3. Give each one a state for its phase, and move it forward on events, with the same "until `WouldBlock`" discipline as the server.
4. While sending, also read.
5. Half-close with [`shutdown`](https://docs.rs/mio/latest/mio/net/struct.TcpStream.html#method.shutdown), then read until 0.
6. Leave the loop when every connection is done, and print the three lines.

### Check

With your server running:

```bash
cargo run -- swarm --connections 1 --rounds 1
```

```text
connections: 1 ok, 0 failed
bytes: 64 echoed
elapsed: 0 ms
```

### Hints

<details>
<summary>Hint 1</summary>

A connection that is not up yet can report `NotConnected`, or `raw_os_error` equal to `EINPROGRESS`, from `peer_addr`. Both mean "keep waiting".

</details>

<details>
<summary>Hint 2</summary>

An `enum` with one variant per phase, each holding what only that phase needs (bytes sent, bytes received), makes wrong states hard to write.

</details>

### Pitfalls

- A writable event may arrive before the connection is established. Check, do not assume.
- `println!` panics if stdout is a closed pipe. Use `writeln!` and handle the error.

## Stage 10: Many connections, many rounds (`rounds`)

### Goal

`--connections`, `--rounds` and `--size` work at any value, all connections in flight together (**R14**, **R15**).

### Concepts

- **Deadlock between two polite peers**: a client that sends a whole message before reading any of it, to a server that stops reading when full, stops for ever. Reading while writing is what prevents it.
- One connection may finish rounds while another is still connecting. Each keeps its own count.

### Steps

1. Start all connections before waiting for any of them.
2. When a round's bytes have all come back, start the next round **at once**: an idle writable socket sends no new event.
3. Compare each piece as it arrives, so a large message is not held twice.

### Check

```bash
cargo run -- swarm --connections 200 --rounds 100 --size 1024
```

```text
connections: 200 ok, 0 failed
bytes: 20480000 echoed
elapsed: 250 ms
```

Your time will differ. Build with `--release` and compare. While it runs, count the server's threads with `ps -M <pid>` (macOS) or `ps -T -p <pid>` (Linux): there is one.

### Hints

<details>
<summary>Hint 1</summary>

The pattern repeats every 26 bytes. You can build each round's message once, or produce any part of it from its offset.

</details>

<details>
<summary>Hint 2</summary>

Every place where you change phase is a place where you must try the next operation immediately. The fairness rule from stage 5 applies here too.

</details>

### Pitfalls

- Never read past the end of the current round into the next: the server cannot send bytes you have not sent, so more than expected is an error.

### Go further

- Add latency percentiles to the log: time each round, and report the median and 99th percentile with `--verbose`.

## Stage 11: Report what went wrong (`failures`)

### Goal

Refused, silent, wrong, short and long replies each fail their own connection, with a reason, and the exit status says so (**R16**, **R17**).

### Concepts

- One failure is a result, not an error of the program. Collect it and go on.
- A client needs timeouts for all three waits: connect, read and write. They are one rule: *no progress for `--timeout` seconds*.

### Steps

1. Make a `thiserror` enum for the ways a connection can fail, with messages a person can act on.
2. On failure, drop the socket, log `connection <c>: <reason>`, and count it.
3. Reuse your deadline idea from stage 8.
4. Return the counts from the library; let `main` choose the exit status.

### Check

With no server running:

```bash
cargo run -- swarm --connections 2
```

```text
connections: 0 ok, 2 failed
bytes: 0 echoed
elapsed: 0 ms
```

The reasons appear on stderr, and the status is 1.

### Hints

<details>
<summary>Hint 1</summary>

A refused connection shows up in `take_error`, or as an error from the first read or write. Handle both.

</details>

<details>
<summary>Hint 2</summary>

Extra bytes are seen while reading to EOF after your half-close, or as more bytes than the round has left.

</details>

### Pitfalls

- A loop that ends only when all connections succeed never ends.

## Stage 12: Read a configuration file (`config`)

### Goal

`--config` reads a TOML file; flags and environment variables override it (**R18**).

### Concepts

- [Configuration](SPEC.md#configuration): four sources, one order.
- `Option` as "this source said nothing", which is different from a default.

### Steps

1. Model the file with `serde`: two optional tables, unknown keys rejected.
2. Merge: flag or environment, else file, else default.
3. Check file values against the same ranges as flags.
4. Exit with status 2 for any problem with the file, naming it.

### Check

```bash
cargo run -- serve --config gyre.toml
```

with the sample from the specification, then:

```bash
cargo run -p draugr-harness -- 49 --bin /path/to/gyre --stage config
```

### Hints

<details>
<summary>Hint 1</summary>

`#[serde(deny_unknown_fields)]` and `#[serde(default)]` cover the shape. With the `env` feature, `clap` has already merged flags and environment for you.

</details>

<details>
<summary>Hint 2</summary>

To exit 2 for a file problem, `main` must be able to tell it apart from a run-time failure. A separate error type, or variant, does that.

</details>

### Pitfalls

- A `clap` `default_value` makes a flag look given and silently beats the file.

## Stage 13: Stop cleanly (`shutdown`)

### Goal

On `SIGINT` or `SIGTERM`, the server closes up and reports its totals, and `swarm` prints what it has (**R19**, **R20**).

### Concepts

- A signal handler may do almost nothing safely. The usual trick is the **self-pipe**: the handler writes a byte, and the loop sees a readable file descriptor.
- So a signal becomes one more event with one more token. No flags to poll, no second thread.

### Steps

1. Create a [`Signals`](https://docs.rs/signal-hook-mio/latest/signal_hook_mio/v1_0/type.Signals.html) for `SIGINT` and `SIGTERM`, and register it with your `Poll`.
2. On its event, leave the loop. Drop the listener and the connections.
3. Count accepted connections and bytes written as you go, and log `served N connections, echoed B bytes`.
4. In `swarm`, count the unfinished connections as failed and print the summary.

### Check

Start the server, echo a line through `nc`, and press Ctrl-C in the server's terminal:

```text
[2026-12-26T17:00:00Z INFO  gyre::server] listening on 127.0.0.1:7007
[2026-12-26T17:00:04Z INFO  gyre::server] served 1 connections, echoed 6 bytes
```

```bash
cargo run -p draugr-harness -- 49 --bin /path/to/gyre
```

With no `--stage`, this runs everything.

### Hints

<details>
<summary>Hint 1</summary>

Call `pending()` on the signals to consume what arrived. Reserve tokens for the listener and the signals that can never collide with a connection's.

</details>

### Pitfalls

- A signal can make `poll` return `Interrupted` before the pipe's event is seen. Poll again.
- Do not wait for stuck clients on the way out. Their waiting bytes may be thrown away.

### Go further

- Give connections up to one second to take their waiting bytes before closing, and stop reading from them meanwhile.
- Replace your token map with the [`slab`](https://docs.rs/slab) crate, and think about what happens when a token is reused within one batch of events.
- Use a [`mio::Waker`](https://docs.rs/mio/latest/mio/struct.Waker.html) to have a second thread print statistics once a second by waking the loop. This is how async runtimes wake their reactors.

## Done

Check the [acceptance criteria](SPEC.md#acceptance-criteria): unit tests for the pattern, the configuration and the connection states, an integration test that runs the server on port 0, and a clean `clippy`.

Look back at your two event loops. Both keep a map of state machines, a set of deadlines and a list of who is still ready. An async runtime provides exactly these, and `async fn` writes the state machines for you. That is tutorial 50.
