# 06. netcat clone: guide

Eleven stages. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R7** refer to it.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new duplex
```

```bash
cd duplex
```

Add these dependencies to `Cargo.toml`:

```toml
[dependencies]
anyhow = "1.0.105"
clap = { version = "4.6.10", features = ["derive", "env"] }
ctrlc = "3.5.4"
env_logger = "0.11.13"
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
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | The configuration file (stage 10) |
| [`ctrlc`](https://docs.rs/ctrlc) | Running your code on Ctrl-C (stage 11) |

Everything else is in the standard library.

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs       parse arguments, set up logging, call the library, choose the exit code
  lib.rs        declares the modules
  connect.rs    getting a TcpStream, by connecting or by accepting
  session.rs    copying both ways and deciding when to stop
  crlf.rs       the line ending conversion; no I/O
  config.rs     the configuration file and precedence
```

The split between `connect.rs` and `session.rs` is the point: once you hold a connected stream, it does not matter who called whom.

To run the harness, stay in the Draugr repository and point it at your binary:

```bash
cargo run -p draugr-harness -- 6 --bin /path/to/duplex/target/debug/duplex --stage receive
```

`--stage` runs every stage up to and including the one named, so earlier work stays checked. Run `cargo build` in your project first.

Run these in your project as you go, not only at the end:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

In the checks below, `duplex` means your built program. From your project, `cargo run -q --` does the same.

## Stage 1: The command line (`cli`)

### Goal

`duplex connect` and `duplex listen` exist and reject bad input (**R1**).

### Concepts

netcat takes its host and port as plain words, without flag names. In `clap` these are **positional arguments**.

### Steps

1. Define a top-level struct with `--version` and `--help` and a subcommand enum with `connect` and `listen`.
2. Give `connect` a host and a port, and `listen` a port. Make `clap` enforce the two different port ranges (look at `value_parser` with a range).
3. Add `-v` as a counting flag ([`ArgAction::Count`](https://docs.rs/clap/latest/clap/enum.ArgAction.html#variant.Count)) and set up `env_logger` so that the default level follows it: `warn`, `info`, `debug`. `RUST_LOG` must still win.
4. Put the options that both commands share in one [`Args`](https://docs.rs/clap/latest/clap/trait.Args.html) struct and [flatten](https://docs.rs/clap/latest/clap/_derive/index.html#flattening) it into both. It will grow.
5. Make the commands themselves return "not implemented yet" as an error, so that everything compiles.

### Check

```console
$ duplex connect 127.0.0.1 0
error: invalid value '0' for '<PORT>': 0 is not in 1..=65535
...
```

Run the harness with `--stage cli`.

### Hints

<details>
<summary>Hint 1</summary>

[`clap::value_parser!(u16).range(..)`](https://docs.rs/clap/latest/clap/macro.value_parser.html) builds a parser for a ranged integer. `clap` exits with status 2 on usage errors by itself.
</details>

### Pitfalls

- Using `-h` for a host: it is `--help`.

## Stage 2: Connect and print (`receive`)

### Goal

`duplex connect HOST PORT` prints everything the server sends, the moment it arrives, and exits when the server is done (**R2**, **R3**, **R4**).

### Concepts

- **Resolving.** A name can stand for several addresses. See [`ToSocketAddrs`](https://doc.rust-lang.org/std/net/trait.ToSocketAddrs.html), and [`connect_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.connect_timeout), which takes one address at a time.
- **Copying a stream.** Read into a fixed buffer, write what you got, repeat until `read` returns 0.
- **Buffered output.** Rust's standard output holds text back until it sees a newline. A prompt such as `password: ` has none. You must [`flush`](https://doc.rust-lang.org/std/io/trait.Write.html#tymethod.flush).

### Steps

1. Write the function that turns a host and port into a connected `TcpStream`, trying each address. Use 10 seconds for now.
2. Write the copy loop. Make it generic over [`Read`](https://doc.rust-lang.org/std/io/trait.Read.html) and [`Write`](https://doc.rust-lang.org/std/io/trait.Write.html), so that you can test it without a network. You will use it in both directions, so think about how its caller can tell a failed read from a failed write.
3. Define an error enum with `thiserror` whose messages name the address.
4. Return an [`ExitCode`](https://doc.rust-lang.org/std/process/struct.ExitCode.html) from `main`.

### Check

In one terminal:

```bash
printf 'hello from nc\n' | nc -l 127.0.0.1 7006
```

In another:

```console
$ duplex connect 127.0.0.1 7006
hello from nc
```

Your `nc` may hold the connection open after sending; press Ctrl-C there and `duplex` should exit. Run the harness with `--stage receive`.

### Hints

<details>
<summary>Hint 1</summary>

[`std::io::copy`](https://doc.rust-lang.org/std/io/fn.copy.html) does most of this, but it flushes only when you do, and you cannot tell which side failed. Write the loop.
</details>

<details>
<summary>Hint 2</summary>

A `read` that fails with [`ErrorKind::Interrupted`](https://doc.rust-lang.org/std/io/enum.ErrorKind.html) should simply be tried again.
</details>

### Pitfalls

- Writing the whole buffer instead of the part that `read` filled.
- Treating the data as text. Never go through `String`.

### Go further

Unit test the copy loop with a reader that returns one byte at a time.

## Stage 3: Copy both ways (`two-way`)

### Goal

Input goes to the server while output comes back, in any order, for any amount (**R5**, **R6**).

### Concepts

- **Why one loop cannot do it.** `read` blocks. While you wait for the keyboard you cannot see the server, and the other way round.
- **Deadlock.** A program that sends all its input before reading anything works until the data outgrows the socket buffers. Then you are stuck writing, the peer is stuck writing to you, and neither reads. Stage 3's largest test does exactly this to you.
- **One thread per direction.** A `TcpStream` is one connection, but you may read it from one thread and write it from another. `Read` and `Write` are implemented for [`&TcpStream`](https://doc.rust-lang.org/std/net/struct.TcpStream.html), and [`try_clone`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.try_clone) gives a second handle to the **same** socket. [`Arc`](https://doc.rust-lang.org/std/sync/struct.Arc.html) shares one value between threads.

### Steps

1. Spawn a thread that copies standard input to the socket.
2. Spawn another, or use the current one, that copies the socket to standard output.
3. End the program when receiving ends. You will make this smarter in the next stage.

### Check

Run `nc -l 127.0.0.1 7006` in one terminal and `duplex connect 127.0.0.1 7006` in another. Type in either; it appears in the other. Stop with Ctrl-C.

Run the harness with `--stage two-way`.

### Hints

<details>
<summary>Hint 1</summary>

[`std::io::stdin`](https://doc.rust-lang.org/std/io/fn.stdin.html) hands out what is available; a `read` does not wait to fill your buffer.
</details>

<details>
<summary>Hint 2</summary>

Think before using [`thread::scope`](https://doc.rust-lang.org/std/thread/fn.scope.html) here: a scope waits for all its threads. What is the input thread doing when the server hangs up?
</details>

### Pitfalls

- A `Mutex` around the stream, so that each direction has to wait for the other. You are back to one loop.

## Stage 4: Half-close (`half-close`)

### Goal

The two directions end separately, and the program exits when both have (**R4**, **R7**, **R8**).

### Concepts

Read [Half-close](SPEC.md#half-close) first.

- [`shutdown(Shutdown::Write)`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.shutdown) sends a `FIN` and leaves reading alone. Dropping one of two cloned handles does **not**: the socket stays open until the last handle goes.
- **Waiting for two things.** You need to know when the first direction finishes, whichever it is. [`std::sync::mpsc`](https://doc.rust-lang.org/std/sync/mpsc/) is a queue between threads: each worker [sends](https://doc.rust-lang.org/std/sync/mpsc/struct.Sender.html#method.send) a message when it ends, and one thread [receives](https://doc.rust-lang.org/std/sync/mpsc/struct.Receiver.html#method.recv) them. Here is the idea with a kitchen timer:

  ```rust,ignore
  use std::sync::mpsc;
  use std::{thread, time::Duration};

  fn main() {
      let (done, events) = mpsc::channel();
      for (dish, minutes) in [("eggs", 3), ("rice", 2)] {
          let done = done.clone();
          thread::spawn(move || {
              thread::sleep(Duration::from_millis(minutes * 10));
              let _ = done.send(dish);
          });
      }
      for _ in 0..2 {
          if let Ok(dish) = events.recv() {
              println!("{dish} ready");
          }
      }
  }
  ```

- **A thread you cannot interrupt.** A thread blocked reading standard input stays blocked. You cannot kill it. When `main` returns, the process ends and takes it along, so do not join a thread you cannot wake.

### Steps

1. When input ends, shut down the sending side.
2. Define an enum for the events: at least "sending is done" and "receiving is done", each with its result.
3. Make the session function a loop over those events that returns when both directions are done. Later stages add events and reasons to stop, all in this one place.

### Check

`sort` cannot answer until it has seen all its input. In one terminal:

```bash
socat -t 5 TCP-LISTEN:7006,bind=127.0.0.1,reuseaddr SYSTEM:sort
```

In another:

```console
$ printf 'pear\napple\n' | duplex connect 127.0.0.1 7006
apple
pear
```

Run the harness with `--stage half-close`.

### Hints

<details>
<summary>Hint 1</summary>

The input thread is the one that knows input has ended. It can shut down the socket before it reports.
</details>

<details>
<summary>Hint 2</summary>

`recv` returns an error when every `Sender` is gone. If you keep one in the receiving code, that never happens. Decide which you want.
</details>

### Pitfalls

- Using `Shutdown::Both`: the reply is lost.
- Shutting down when **receiving** ends. The peer's `FIN` says nothing about your direction.

## Stage 5: Broken connections (`failures`)

### Goal

A reset or a failed send ends in a clear error and status 1, without hanging or panicking (**R9**, **R10**, **R11**).

### Concepts

- **`FIN` and `RST` differ.** A `FIN` is an orderly end: `read` returns 0. A `RST` is a failure: `read` or `write` returns an error such as `ConnectionReset` or `BrokenPipe`.
- **The two failures are not equal.** If receiving fails, nothing more will come, so stop at once. If sending fails, the peer's last words may still be on their way, so keep receiving.
- **`SIGPIPE`.** Rust programs ignore this signal, so writing to a closed pipe or socket returns an error instead of killing you. [`println!`](https://doc.rust-lang.org/std/macro.println.html) panics on such an error; [`write_all`](https://doc.rust-lang.org/std/io/trait.Write.html#method.write_all) returns it.

### Steps

1. Carry each direction's result to the session loop.
2. Stop at once on a receive failure or a standard output failure.
3. Remember a send failure, and turn it into status 1 when the session ends.
4. Print each error with its whole chain of causes, on stderr.

### Check

```console
$ duplex connect 127.0.0.1 9
error: cannot connect to 127.0.0.1:9: Connection refused (os error 61)
```

Then make your standard output a pipe that closes early. Start a server that never stops talking:

```bash
yes hello | nc -l 127.0.0.1 7006
```

and in another terminal read only six bytes of it:

```console
$ duplex connect 127.0.0.1 7006 | head -c 6
hello
error: cannot write to standard output: Broken pipe (os error 32)
```

The command must end by itself, with an error message and no panic. Your wording will differ, and so will the error numbers on Linux.

Run the harness with `--stage failures`.

### Hints

<details>
<summary>Hint 1</summary>

Let the copy loop return an error type with two variants, one for the reading side and one for the writing side. The caller knows which side was the network.
</details>

<details>
<summary>Hint 2</summary>

If the receiving thread fails, the session loop must return even though the input thread has not reported. Which message makes it do that?
</details>

### Pitfalls

- `let _ =` on the result of a copy. A truncated file then looks like success.

## Stage 6: Listen (`listen`)

### Goal

`duplex listen PORT` accepts one connection and behaves exactly like `connect` from then on (**R12**, **R13**, **R14**).

### Concepts

A [`TcpListener`](https://doc.rust-lang.org/std/net/struct.TcpListener.html) is a different object from the connection it accepts. Dropping the listener stops new connections and does not touch the one you have.

### Steps

1. Add `--host` with its default.
2. Bind, log the actual address with [`local_addr`](https://doc.rust-lang.org/std/net/struct.TcpListener.html#method.local_addr), accept one connection, drop the listener.
3. Hand the stream to the session function you already have. If that needs any change, something in it assumes a client.
4. Log `connection from` and `connected to` at level `info`.

### Check

Terminal one:

```console
$ duplex listen -v 7006 < /dev/null > copy.bin
[2026-12-25T09:00:00Z INFO  duplex::connect] listening on 127.0.0.1:7006
```

Terminal two:

```bash
head -c 10000000 /dev/urandom > original.bin
```

```bash
duplex connect 127.0.0.1 7006 < original.bin
```

Both exit by themselves. Then `cmp original.bin copy.bin` prints nothing. Run the harness with `--stage listen`.

### Hints

<details>
<summary>Hint 1</summary>

Give the binding step and the accepting step separate functions, so that a test can bind port 0 and learn the port before anything blocks.
</details>

### Pitfalls

- Keeping the listener alive: a second client connects, waits in the queue, and is never served.
- Printing the "listening" line on stdout, where it becomes part of the received file.

## Stage 7: Timeouts (`timeouts`)

### Goal

`--idle-timeout`, `--quit-after` and `--connect-timeout` work (**R15**, **R16**, **R17**).

### Concepts

- **Two different clocks.** The idle timer restarts with every byte. The quit timer starts once and never restarts.
- **A timeout on the session, not on a call.** A read timeout on the socket only tells you that *receiving* was quiet. A file upload receives nothing for minutes and is not idle. Both directions must report activity.
- **Waiting with a limit.** [`Receiver::recv_timeout`](https://doc.rust-lang.org/std/sync/mpsc/struct.Receiver.html#method.recv_timeout) waits for an event *or* a deadline.
- **Sharing a time.** Threads can share "when did something last happen" as an [`Instant`](https://doc.rust-lang.org/std/time/struct.Instant.html) behind a [`Mutex`](https://doc.rust-lang.org/std/sync/struct.Mutex.html), or send it as an event. Compare the two.

### Steps

1. Add the three flags, with their ranges and environment variables. Note that `0` is allowed for `--quit-after` and for neither of the others.
2. Record activity in both copy directions.
3. In the session loop, work out the nearest deadline and wait no longer than that.
4. Give `--connect-timeout` to your connect function.

### Check

Start `nc -l 127.0.0.1 7006` in one terminal. In another, connect and then type nothing:

```console
$ duplex connect --idle-timeout 2 127.0.0.1 7006
error: idle for 2 seconds
$ echo $?
1
```

Run the harness with `--stage timeouts`.

### Hints

<details>
<summary>Hint 1</summary>

After `recv_timeout` times out on the idle deadline, look at the last activity again: there may have been some since you calculated it.
</details>

<details>
<summary>Hint 2</summary>

With no timeout flags there is no deadline. [`Option`](https://doc.rust-lang.org/std/option/enum.Option.html) expresses that better than a very large number. [`Option::min`](https://doc.rust-lang.org/std/cmp/trait.Ord.html#method.min) treats `None` as the smallest, which is not what you want.
</details>

### Pitfalls

- Starting `--quit-after` when standard input closes but before the last bytes are sent.
- Counting a lock that was poisoned as impossible. See [`PoisonError::into_inner`](https://doc.rust-lang.org/std/sync/struct.PoisonError.html#method.into_inner).

### Go further

A peer that is switched off sends no `FIN`. Find out what TCP keepalive is, and why the standard library does not let you turn it on.

## Stage 8: Choose how it ends (`endings`)

### Goal

`--close-on-eof` and `--no-shutdown` work (**R18**, **R19**).

### Concepts

Neither behavior is right for every peer:

- Waiting for your input after the server has hung up is correct TCP, and annoying at a keyboard.
- Some servers treat a `FIN` as "the client has gone" and drop the reply.

So netcat lets the user decide.

### Steps

1. Add both flags.
2. Make each one a small change in the session loop or the input thread. Try to keep the copy loop unaware of both.

### Check

With `nc -l 127.0.0.1 7006` running:

```bash
duplex connect --close-on-eof 127.0.0.1 7006
```

Press Ctrl-C in the `nc` terminal: `duplex` returns to the prompt at once. Without the flag it waits for you to press Ctrl-D. Run the harness with `--stage endings`.

### Hints

<details>
<summary>Hint 1</summary>

With `--close-on-eof`, "receiving is done" is enough to leave the loop.
</details>

### Pitfalls

- Forgetting that a send failure that already happened still means status 1.

## Stage 9: CRLF, receive only, keep open (`modes`)

### Goal

`--crlf`, `--recv-only` and `--keep-open` work (**R20**, **R21**, **R22**).

### Concepts

- **Transforming a stream.** A conversion that looks at pairs of bytes cannot treat each chunk alone: the pair may straddle two reads. The converter needs memory, so make it a value with state, not a plain function. An interface like this keeps it free of I/O and easy to test:

  ```rust,ignore
  #[derive(Debug, Default)]
  pub struct CrlfEncoder { /* what must be remembered between chunks */ }

  impl CrlfEncoder {
      /// Appends the converted form of `input` to `output`.
      pub fn encode(&mut self, input: &[u8], output: &mut Vec<u8>) {
          todo!()
      }
  }
  ```

- **Where to plug it in.** It changes only what is sent. Something that implements `Write` and wraps the socket leaves your copy loop alone.
- **A server that serves one at a time** is all that `--keep-open` needs: no new threads for connections, only a loop around what you have.
- **Why `--keep-open` needs `--recv-only`.** You have one standard input and no rule for which of several connections should get it.

### Steps

1. Write the encoder and test it, splitting one input at every possible position.
2. Use it on the sending side when `--crlf` is set.
3. Add `--recv-only`: no input thread, no shutdown.
4. Add `--keep-open`; let `clap` demand `--recv-only` ([`requires`](https://docs.rs/clap/latest/clap/struct.Arg.html#method.requires)).
5. In the keep-open loop, log a failed session and accept the next one.

### Check

Start a listener that only receives, and dumps what it gets:

```bash
socat -u TCP-LISTEN:7006,bind=127.0.0.1,reuseaddr STDOUT | xxd
```

In another terminal:

```bash
printf 'a\nb\r\nc' | duplex connect --crlf 127.0.0.1 7006
```

The listener shows:

```text
00000000: 610d 0a62 0d0a 63                        a..b..c
```

Then run a listener that collects whatever is sent to it:

```bash
duplex listen --keep-open --recv-only 7006
```

```bash
echo one | duplex connect 127.0.0.1 7006
```

```bash
echo two | duplex connect 127.0.0.1 7006
```

The listener prints both lines and keeps running. Run the harness with `--stage modes`.

### Hints

<details>
<summary>Hint 1</summary>

The only memory needed is about the last byte of the previous chunk.
</details>

<details>
<summary>Hint 2</summary>

A wrapper's [`write`](https://doc.rust-lang.org/std/io/trait.Write.html#tymethod.write) must report how many bytes **of the input** it consumed, not how many it sent. Consume them all and use `write_all` underneath.
</details>

<details>
<summary>Hint 3</summary>

Each connection gets its own threads and channel. What happens to an old thread that is still blocked on an old socket after an idle timeout? [`shutdown(Shutdown::Both)`](https://doc.rust-lang.org/std/net/enum.Shutdown.html) wakes it.
</details>

### Pitfalls

- Turning a lone CR into CR LF.
- Ending the listener with `?` when one session fails.

## Stage 10: Configuration (`config`)

### Goal

Settings come from a flag, the environment or a TOML file, in that order (**R23**).

### Concepts

As in [tutorial 03](https://github.com/1funct0ry/draugr/blob/main/tutorials/03-quote-of-the-day/GUIDE.md): parse into `Option`s, then merge. Boolean flags stay on the command line only.

### Steps

1. Remove `clap` defaults from the settings that the file may supply.
2. Define the file structure with `serde`, rejecting unknown keys in every table.
3. Merge in one pure function and test it.
4. Check file values against the same ranges as the flags, naming the key in the message.
5. A configuration problem is status 2, unlike a network problem. Make your error types keep them apart.

### Check

```toml
[transfer]
quit_after = 0
```

Save it as `duplex.toml`. With `nc -l 127.0.0.1 7006` running:

```bash
echo hi | duplex connect --config duplex.toml 127.0.0.1 7006
```

returns at once. Run the harness with `--stage config`.

### Hints

<details>
<summary>Hint 1</summary>

[`Option::or`](https://doc.rust-lang.org/std/option/enum.Option.html#method.or) chains the sources; `clap` has already merged flag and environment for you.
</details>

### Pitfalls

- Reading a file that the user did not name.

## Stage 11: Ctrl-C (`shutdown`)

### Goal

Ctrl-C closes the connection properly and reports it in the exit status (**R24**).

### Concepts

- **130** is what shells report for a program ended by Ctrl-C (128 plus signal number 2). A script then knows that a transfer did not finish.
- **A signal is one more event.** The `ctrlc` handler runs on its own thread, so it can send to a channel like any worker. The sessions then need no flag to poll.
- **Before there is a session,** you may be blocked in `accept` or `connect`. Neither can be cancelled. A [non-blocking](https://doc.rust-lang.org/std/net/struct.TcpListener.html#method.set_nonblocking) listener polled with a short sleep works; so does doing the blocking call on another thread.

### Steps

1. Install the handler once, in `main`, and pass what it signals into the library.
2. In the session loop, treat the interrupt as a reason to stop: shut down the sending side and return.
3. Make waiting for a connection stop too.
4. Map the outcome to 130, or to 0 for a `--keep-open` listener.

### Check

```console
$ duplex listen -v 7006
[2026-12-25T09:00:00Z INFO  duplex::connect] listening on 127.0.0.1:7006
^C
$ echo $?
130
```

Run the whole suite by leaving out `--stage`.

### Hints

<details>
<summary>Hint 1</summary>

`ctrlc::set_handler` may be called only once per process. With `--keep-open`, each session has a new channel: what can live as long as the program?
</details>

<details>
<summary>Hint 2</summary>

An [`AtomicBool`](https://doc.rust-lang.org/std/sync/atomic/struct.AtomicBool.html) that the session loop checks when `recv_timeout` returns is enough, if you never wait longer than a fraction of a second.
</details>

<details>
<summary>Hint 3</summary>

On some systems a stream accepted from a non-blocking listener is non-blocking too. Set it back with [`set_nonblocking(false)`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.set_nonblocking).
</details>

### Pitfalls

- [`std::process::exit`](https://doc.rust-lang.org/std/process/fn.exit.html) in the handler, which skips flushing and the half-close.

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

Finally, use your tool against your earlier ones: `duplex connect` to an echo server from tutorial 01 or a quote server from tutorial 03, and `duplex listen` to see exactly what their clients send.
