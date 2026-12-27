# 02. Discard and chargen: guide

Work through the stages in order. Each one leaves you with a program that compiles and runs. Keep the [specification](SPEC.md) open; the requirement numbers (R1, R2, ...) refer to it.

This tutorial assumes you have done [tutorial 01](https://github.com/1funct0ry/draugr/blob/main/tutorials/01-echo/GUIDE.md). Command lines, errors, timeouts and Ctrl-C work the same way here, so this guide only reminds you of them and spends its time on what is new: moving a lot of data.

## Setup

Create the project outside the Draugr repository:

```bash
cargo new firehose
cd firehose
```

The dependencies are the ones from tutorial 01:

```toml
[dependencies]
anyhow = "1.0"
clap = { version = "4.6", features = ["derive", "env"] }
ctrlc = "3.5"
env_logger = "0.11"
log = "0.4"
thiserror = "2.0"
```

Keep `src/main.rs` thin and put the logic in `src/lib.rs`. Split the library into modules as it grows: pattern, server and client are natural seams.

In the commands below, run the harness from the Draugr folder and replace `/path/to/firehose` with your built binary, for example `~/code/firehose/target/debug/firehose`. The other commands assume `firehose` is on your `PATH`; `cargo install --path .` puts it there.

## Stage 1: Command line (`cli`)

### Goal

`firehose --help` describes three commands. Mistakes on the command line are reported and exit with status 2.

### Concepts

You built subcommands in tutorial 01. New here are a choice with a fixed set of values (`discard` or `chargen`), and defaults that depend on that choice: the port for `serve` is 9009 or 9019.

### Steps

1. Describe `serve <discard|chargen>`, `send` and `recv` from the [specification](SPEC.md#command-line). Look up [`ValueEnum`](https://docs.rs/clap/latest/clap/trait.ValueEnum.html) for the service.
2. Four flags are shared by all commands. You may repeat them as before, or try [`Args`](https://docs.rs/clap/latest/clap/trait.Args.html) with `flatten`.
3. Give each one its `FIREHOSE_` environment variable.
4. A flag whose default depends on something else should be an `Option<T>` with no `default_value`. Fill in the default in your own code.
5. Restrict the ranges in the parser.
6. Set up `env_logger`, and have each command return a "not implemented" error.

### Check

```bash
cargo run -p draugr-harness -- 2 --bin /path/to/firehose --stage cli
```

```text
[cli] Command line
  ok    R1: help lists the commands
  ...
All checks passed.
```

### Hints

<details>
<summary>Hint 1</summary>

The ranges differ between `serve` and the clients only for the port: `serve` allows 0. If you share one argument struct, decide where the extra client check goes, and make sure it still exits with status 2. See [`Error::exit`](https://docs.rs/clap/latest/clap/error/struct.Error.html#method.exit) and [`Command::error`](https://docs.rs/clap/latest/clap/struct.Command.html#method.error).
</details>

### Pitfalls

- `value_parser!(usize)` has no `range` method. Parse the number as `u64`, limit it there, and convert afterwards.

## Stage 2: Swallow everything (`discard`)

### Goal

`firehose serve discard` accepts connections one after another and reads everything each client sends (R3 to R6).

### Concepts

A TCP connection is a stream. You do not receive "messages": each `read` returns however many bytes happen to be available, up to the size of your buffer. For discard that is convenient, because you only need to count.

`read` returning `Ok(0)` means **end of file**: the other side has closed its sending half and no more data will ever come.

The buffer size is your main tuning knob. Every `read` is a system call with a fixed cost, so a tiny buffer spends most of its time crossing into the kernel. Allocate the buffer once and reuse it; memory use must not grow with the amount of data (compare `read` with [`read_to_end`](https://doc.rust-lang.org/std/io/trait.Read.html#method.read_to_end)).

### Steps

1. Listen, and log `listening on <address>:<port>` with the actual port. Add context to the error so a busy port names the address.
2. Loop over incoming connections. For each, read until end of file into a `--buffer-size` buffer and count the bytes.
3. Put "handle one connection" in its own function. An error inside it is logged, and the loop goes on.
4. Never write to the connection.
5. When a connection ends, log the peer address and the byte count. Stage 3 gives you the throughput to add to this line.

A signature to aim for (adjust it as later stages require):

```rust
/// Reads and drops everything from `input`; returns the number of bytes.
pub fn drain(input: &mut impl std::io::Read, buffer: &mut [u8]) -> std::io::Result<u64> {
    todo!()
}
```

Because it accepts any `Read`, you can unit test it with a byte slice instead of a socket. Do that.

### Check

Start the server, then in a second terminal:

```bash
printf 'hello\n' | nc -w 1 127.0.0.1 9009
```

`nc` prints nothing and returns you to the prompt. The server's log shows that it received 6 bytes. Then:

```bash
cargo run -p draugr-harness -- 2 --bin /path/to/firehose --stage discard
```

### Hints

<details>
<summary>Hint 1</summary>

Match on the result of `read`: zero, some bytes, or an error. One kind of error, [`Interrupted`](https://doc.rust-lang.org/std/io/enum.ErrorKind.html#variant.Interrupted), only means "try again".
</details>

<details>
<summary>Hint 2</summary>

[`std::io::copy`](https://doc.rust-lang.org/std/io/fn.copy.html) into [`io::sink`](https://doc.rust-lang.org/std/io/fn.sink.html) would discard data in one line, but it chooses its own buffer. Write the loop yourself: `--buffer-size` has to mean something, and stage 7 needs it in this shape.
</details>

### Pitfalls

- A client that vanishes can produce a "connection reset" error. Do not let `?` carry it out of your accept loop.
- While one client is connected, others wait in the operating system's queue. That is expected until tutorial 03.

## Stage 3: Send and measure (`send`)

### Goal

`firehose send` pushes standard input, or `--bytes` zero bytes, to a discard server and reports the throughput (R14, R15, R21).

### Concepts

`write` hands bytes to your operating system. Success means they are queued, not that they arrived. If you stop the clock and exit right after the last `write`, you measure how fast you can fill a local buffer.

You met the half-close in tutorial 01. Here it has a second use: a discard server reads to the end of your data and then closes, so **waiting for its end of file** proves that it got everything.

### Steps

1. Connect as you did in tutorial 01: every address, each with a time limit.
2. Start the clock with [`Instant`](https://doc.rust-lang.org/std/time/struct.Instant.html).
3. Send the source a block at a time. Both sources can be a `Read`: look at [`io::repeat`](https://doc.rust-lang.org/std/io/fn.repeat.html) and [`Read::take`](https://doc.rust-lang.org/std/io/trait.Read.html#method.take).
4. Shut down the write half, then read until end of file, ignoring any data.
5. Stop the clock and print the summary to standard output.

There is no echo, so unlike tutorial 01 nothing forces you to alternate between sending and receiving.

Write the rate calculation as a small function and unit test it, including an elapsed time of zero. Use it in the discard server's log line too (R7), and later in two more places.

### Check

With your server running:

```bash
firehose send --bytes 104857600
```

```text
sent 104857600 bytes in 0.043s (2306.85 MiB/s)
```

Your time and rate will differ. Then:

```bash
cargo run -p draugr-harness -- 2 --bin /path/to/firehose --stage send
```

### Hints

<details>
<summary>Hint 1</summary>

For each block you read from the source, [`write_all`](https://doc.rust-lang.org/std/io/trait.Write.html#method.write_all) repeats `write` until the whole block is accepted.
</details>

<details>
<summary>Hint 2</summary>

[`Duration::as_secs_f64`](https://doc.rust-lang.org/std/time/struct.Duration.html#method.as_secs_f64) gives you the seconds. Put a floor under it with `f64::max` before dividing.
</details>

### Pitfalls

- Without the shutdown, client and server wait for each other forever.
- Lock standard input once (`io::stdin().lock()`) instead of on every read.

## Stage 4: Generate the pattern (`pattern`)

### Goal

`firehose serve chargen` sends the [pattern](SPEC.md#message-format) as fast as the client takes it (R8, R9).

### Concepts

A chargen server never runs out of data, so it cannot build the output first and send it afterwards. It needs a **generator**: something that can produce the next part of an endless sequence on demand, in pieces of any size.

The subtle part is [`write`](https://doc.rust-lang.org/std/io/trait.Write.html#tymethod.write). It returns how many bytes it accepted, which may be fewer than you offered. The next call must continue from exactly there, which may be in the middle of a line or between CR and LF.

`write_all` hides this, but it has a cost here: when it fails or times out, you cannot tell how much was written. You need that number for the summary, and in stage 7 you retry after timeouts.

### Steps

1. Write the generator as a type with no I/O in it. It knows where in the pattern it is.
2. Unit test it: the first line, line 94 (it starts with a space), line 95 (same as line 0), and that taking pieces of 1, 7 and 1000 bytes gives the same stream.
3. Add the chargen branch of `serve`. Loop: ask the generator for bytes, call `write`, tell the generator how many were accepted, count them.
4. Each new connection starts a fresh generator.

### Check

```bash
nc 127.0.0.1 9019 | head -n 3
```

```text
!"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\]^_`abcdefgh
"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\]^_`abcdefghi
#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\]^_`abcdefghij
```

```bash
cargo run -p draugr-harness -- 2 --bin /path/to/firehose --stage pattern
```

Your server may exit or complain after `head` leaves. The next stage deals with that.

### Hints

<details>
<summary>Hint 1</summary>

The pattern repeats after 95 lines. How big is one full repetition? Is that small enough to build once and keep?
</details>

<details>
<summary>Hint 2</summary>

One possible interface. Separating "show me the next bytes" from "this many were used" fits partial writes well.

```rust
pub struct Pattern {
    // your state
}

impl Pattern {
    /// The next bytes of the stream: at least one, at most `max` (`max` is not 0).
    pub fn peek(&self, max: usize) -> &[u8] {
        todo!()
    }

    /// Moves past `n` bytes that have been written.
    pub fn advance(&mut self, n: usize) {
        todo!()
    }
}
```
</details>

<details>
<summary>Hint 3</summary>

If `peek` hands out slices of one stored repetition, a slice stops at its end, so a large buffer size gives small writes. Store enough repetitions that a slice of `max` bytes fits from any starting position.
</details>

### Pitfalls

- `\n` alone is wrong: lines end with CR LF.
- An `Ok(0)` from `write` for a non-empty slice means no progress is possible. Treat it as an error, or you spin forever.

## Stage 5: Clients that leave (`hangup`)

### Goal

Clients come and go, politely or not, and the chargen server carries on (R5, R10, R11).

### Concepts

A client ends a chargen session by leaving, so most of what looks like errors here is normal:

| What the client does | What your server sees |
|----------------------|-----------------------|
| Closes while you are writing | `write` fails with `BrokenPipe` or `ConnectionReset` |
| Closes with your data still unread | `ConnectionReset` |
| Closes its sending side only | `read` returns `Ok(0)`, writes keep working |
| Sends something | `read` returns bytes |

Rust programs ignore the Unix `SIGPIPE` signal, which is why you get an error value instead of being killed.

Input must be thrown away. If you never read it, a client that sends a lot eventually blocks. But you are busy writing, and a plain `read` would block when there is nothing to read.

### Steps

1. Decide which [`ErrorKind`](https://doc.rust-lang.org/std/io/enum.ErrorKind.html)s mean "the client left". Log those sessions normally, with the peer address and the byte count. Log other errors as errors. Neither stops the server.
2. Between writes, discard any input that is waiting, without blocking. Two approaches:
   - switch the socket with [`set_nonblocking`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.set_nonblocking) for one `read`, then switch it back;
   - or [`try_clone`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.try_clone) the stream and give the reading side its own thread. Make sure the thread ends when the session does.
3. End of file on input is not the end of the session.

### Check

```bash
nc 127.0.0.1 9019 | head -c 100000 | wc -c
```

prints `100000` (perhaps with leading spaces), and running it again works just as well. Then:

```bash
cargo run -p draugr-harness -- 2 --bin /path/to/firehose --stage hangup
```

### Hints

<details>
<summary>Hint 1</summary>

With a non-blocking socket, "nothing to read" is the error [`WouldBlock`](https://doc.rust-lang.org/std/io/enum.ErrorKind.html#variant.WouldBlock).
</details>

<details>
<summary>Hint 2</summary>

Read at most one buffer of input for each write. A loop that reads "until there is nothing left" never returns to writing if the client sends without pause.
</details>

### Pitfalls

- Non-blocking mode applies to writes too. Forget to switch back and your write loop starts failing with `WouldBlock`.
- Using one buffer for both input and the pattern corrupts the output.

## Stage 6: Receive (`recv`)

### Goal

`firehose recv` writes exactly `--bytes` bytes from a chargen server to standard output, or only measures them with `--null` (R16 to R19).

### Concepts

You know how much you want, but a `read` may return more or less than that. Asking for too much is avoidable: you choose the length of the slice you pass to `read`.

Standard output can be closed on you, as with `firehose recv --bytes 10000000 | head -n 1`. The `print!` family panics when that happens. Writing with [`write_all`](https://doc.rust-lang.org/std/io/trait.Write.html#method.write_all) to a locked [`stdout`](https://doc.rust-lang.org/std/io/fn.stdout.html) gives you an error you can inspect.

### Steps

1. Connect as `send` does (port 9019 by default).
2. Read until you have the bytes, never asking for more than remain.
3. Write each block to standard output, unless `--null` is set.
4. On early end of file, keep what you wrote, and fail with `server closed after <X> of <N> bytes`. This is a good variant for your library's `thiserror` enum.
5. If writing to standard output fails with `BrokenPipe`, stop quietly with status 0. Remember to `flush`.
6. With `--null`, print the summary using your rate function.

### Check

```bash
firehose recv --bytes 148
```

```text
!"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\]^_`abcdefgh
"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\]^_`abcdefghi
```

```bash
firehose recv --bytes 10000000 | head -n 1
```

prints one line and no error.

```bash
cargo run -p draugr-harness -- 2 --bin /path/to/firehose --stage recv
```

### Hints

<details>
<summary>Hint 1</summary>

The slice to read into is limited by two things: your buffer's length and the bytes still wanted. Take the smaller. Watch the conversion between `u64` and `usize`.
</details>

<details>
<summary>Hint 2</summary>

A broken pipe on standard output and a broken connection are both `io::Error`s. Handle them where you still know which one you have.
</details>

### Pitfalls

- Do not turn the data into a `String`. It is bytes, and a block can end anywhere.

## Stage 7: Idle connections (`timeouts`)

### Goal

A peer that goes silent, or stops reading, is dropped after `--timeout` seconds (R12, R20).

### Concepts

You know socket timeouts from tutorial 01. What is different here is the chargen server: it is stuck not when the client stops *talking* but when it stops *reading*.

Try it: with `firehose serve chargen` running, connect with `nc 127.0.0.1 9019` and press Ctrl-Z to suspend it. The buffers on both sides fill, and your server's `write` waits. Without a limit nobody else is ever served. (`fg`, then Ctrl-C, ends it.)

A write timeout can expire after *part* of a block was accepted. Then `write` reports success with a short count, which your loop from stage 4 already handles.

### Steps

1. Stage 8 needs the server to notice Ctrl-C while it waits, so, as in tutorial 01, use a **short** socket timeout and remember when you last made progress. Give up when that is `--timeout` ago.
2. Apply this to the discard read loop and the chargen write loop.
3. In the clients, apply the limit to writing, to waiting for the server's close, and to receiving. A stalled client exits with status 1 and says what it was waiting for.

### Check

With `firehose serve discard --timeout 2`:

```bash
nc 127.0.0.1 9009
```

Type nothing. After two seconds the server closes the connection and logs it. (Some versions of `nc` only notice when you press Enter.) Then:

```bash
cargo run -p draugr-harness -- 2 --bin /path/to/firehose --stage timeouts
```

### Hints

<details>
<summary>Hint 1</summary>

A timed-out `write` that accepted nothing returns an error, so your pattern has not moved and you can simply try again.
</details>

<details>
<summary>Hint 2</summary>

`send` must not use `write_all` any more: when it gives up, you do not know how much of the block has gone. Keep your own count of the part already written.
</details>

### Pitfalls

- Input from a chargen client must not reset the idle clock. Only successful writes count.
- Time spent waiting for standard input in `send` does not count.

## Stage 8: Ctrl-C (`shutdown`)

### Goal

Ctrl-C stops a server promptly: it logs the summary for the current connection and exits with status 0 (R7, R11, R13).

### Concepts

The mechanism is the one from tutorial 01: a handler sets an atomic flag, the listener is non-blocking, and short timeouts bring every loop round to check the flag. The new part is that a chargen session never ends by itself, and may be writing flat out when the signal arrives.

### Steps

1. Install the handler for `serve` only, and pass the flag into the library.
2. Check it in the accept loop and in both connection loops, on every turn.
3. When stopping in the middle of a session, log its summary as usual and return.
4. Write an integration test in `tests/`: run a server on port 0 in a thread, connect over loopback, check what you receive, set the flag and join the thread.

### Check

Start `firehose serve chargen`, run `nc 127.0.0.1 9019 > /dev/null` elsewhere, then press Ctrl-C in the server's terminal. It logs `sent ... bytes in ...` and exits.

```bash
cargo run -p draugr-harness -- 2 --bin /path/to/firehose
```

```text
All checks passed.
```

Finally, in your project:

```bash
cargo fmt --check
```

```bash
cargo clippy --all-targets -- -D warnings
```

```bash
cargo test
```

### Hints

<details>
<summary>Hint 1</summary>

On macOS, an accepted stream inherits the listener's non-blocking mode. You met this in tutorial 01; it matters again because a non-blocking chargen loop spins the processor.
</details>

### Pitfalls

- A chargen loop whose writes always succeed never reaches your timeout branch. The flag must be checked there too.

## Go further

Measure, and write down what you find. Build with `cargo build --release` first.

1. Send 1 GiB with `--buffer-size` 1, 64, 1024, 65536 and 1048576 (use fewer bytes for the smallest). Set it on the server too. Where does the curve flatten, and why?
2. Compare `recv --null` with `recv > /dev/null`.
3. Run the same tests between two of your own machines. What limits the speed now?
4. Watch your server's memory while it moves several gigabytes. It should not change.
5. Print a progress line on standard error once a second during long transfers, without slowing them down.
6. Read RFC 864's UDP section, and think about why it sends only one datagram per request. Tutorial 04 introduces UDP.
