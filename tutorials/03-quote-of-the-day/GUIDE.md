# 03. Quote of the day: guide

Nine stages. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R6** refer to it.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new qotd
```

```bash
cd qotd
```

Add these dependencies to `Cargo.toml`:

```toml
[dependencies]
anyhow = "1.0.105"
clap = { version = "4.6.10", features = ["derive", "env"] }
ctrlc = { version = "3.5.4", features = ["termination"] }
env_logger = "0.11.13"
log = "0.4.35"
serde = { version = "1.0.230", features = ["derive"] }
thiserror = "2.0.24"
toml = "1.2.3"
```

| Crate | Why |
|---|---|
| [`clap`](https://docs.rs/clap) | Command line parsing; its `env` feature reads environment variables too |
| [`thiserror`](https://docs.rs/thiserror) | Error types for your library |
| [`anyhow`](https://docs.rs/anyhow) | Adding context to errors in the binary |
| [`log`](https://docs.rs/log), [`env_logger`](https://docs.rs/env_logger) | Diagnostics on stderr |
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | The configuration file (stage 8) |
| [`ctrlc`](https://docs.rs/ctrlc) | Running your code on Ctrl-C (stage 9) |

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs     parse arguments, set up logging, call the library, choose the exit code
  lib.rs      declares the modules
  client.rs   fetching a quote
  quotes.rs   the quote file
  server.rs   listening and serving
  config.rs   the configuration file and precedence
```

The `log` calls appear under your **crate** name. Keep the package name `qotd`, so that the logs read as in the spec.

To run the harness, stay in the Draugr repository and point it at your binary:

```bash
cargo run -p draugr-harness -- 3 --bin /path/to/qotd/target/debug/qotd --stage client
```

`--stage` runs every stage up to and including the one named, so earlier work stays checked. Run `cargo build` in your project first.

Run these in your project as you go, not only at the end:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

## Stage 1: Fetch and print a quote (`client`)

### Goal

`qotd get` connects, reads everything the server sends, and prints it safely (**R1**, **R2**, **R3**).

### Concepts

The client comes first because it is the smaller half, and because `nc` can play the server.

- **Framing by close.** This protocol has no length and no terminator. The message ends at EOF, which `read` reports as `Ok(0)`. See [Framing](SPEC.md#framing).
- **Never trust bytes on their way to a terminal.** A terminal obeys control sequences. A server you do not control could clear your screen or worse, so you decide which bytes get through.
- **Bytes are not text.** A reply may not be valid UTF-8, so work with `&[u8]` until you have cleaned it.

### Steps

1. As in tutorial 01, define the command line with `clap`'s derive API: a top-level struct with `--version` and `--help`, and an enum of subcommands with just `get` for now. Give it `--host` and `--port` with the defaults from the spec. Write a doc comment on each item; `clap` turns them into help text.
2. Turn on `env_logger` in `main`, at `info` when `RUST_LOG` is unset.
3. In the library, write the function that fetches a reply. It takes where to connect and returns the raw bytes. Something like:

   ```rust,ignore
   pub fn fetch(host: &str, port: u16) -> Result<Vec<u8>, ClientError> {
       todo!()
   }
   ```

4. Write a **separate** function that turns raw bytes into printable text following **R2**. Keeping it apart from the networking makes it trivial to unit test.
5. Print the result to stdout, and nothing else there.
6. Make `main` return an [`ExitCode`](https://doc.rust-lang.org/std/process/struct.ExitCode.html), and print errors to stderr.

### Check

Play the server with `nc` in one terminal:

```bash
printf 'Hello\r\nworld\r\n' | nc -l 127.0.0.1 1717
```

and fetch in another:

```console
$ qotd get
Hello
world
```

`nc` may keep the connection open after sending its input. If `qotd get` does not return, press Ctrl-C in the `nc` terminal: that closes the connection, and your client should then print and exit. That wait is exactly the framing rule at work.

Then run the harness with `--stage client`.

### Hints

<details>
<summary>Hint 1</summary>

The `Read` trait has a method that reads until EOF into a growable buffer. It handles replies that arrive in pieces for you.
</details>

<details>
<summary>Hint 2</summary>

For cleaning, think of a transformation from each input byte to either nothing or one output character. Iterator adapters express that well.
</details>

<details>
<summary>Hint 3</summary>

[`TcpStream::connect`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.connect) accepts a `(host, port)` pair, so host names work without extra effort. You will change this in the next stage.
</details>

### Pitfalls

- Calling `read` once and assuming you have the whole reply. It works on your machine until it does not.
- Using `println!` on the cleaned text when it already ends in a newline.
- `println!` panics if stdout is closed, for example in `qotd get | head -c0`. Write to [`stdout`](https://doc.rust-lang.org/std/io/fn.stdout.html) with `write_all` and handle the error.

### Go further

Add a `--raw` flag that writes the bytes untouched, and explain in its help text why that is risky.

## Stage 2: Fail cleanly (`client-limits`)

### Goal

The client never hangs, never uses unbounded memory, and says what went wrong (**R4** to **R7**).

### Concepts

Your stage 1 client trusts the server completely. Tutorial 01 gave you socket timeouts; here you need something stronger. A server that says nothing holds it forever; a server that never stops talking fills your memory.

- **Read timeouts are per call.** [`set_read_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.set_read_timeout) limits how long one `read` may block. A server that sends one byte every few seconds never trips it.
- **A deadline** is a point in time ([`Instant`](https://doc.rust-lang.org/std/time/struct.Instant.html)) that the whole operation must finish by. Before each blocking call you give it only the time that is left.
- **Bounded reads.** Decide the most you will hold, and be able to tell "exactly the limit" from "more than the limit".

### Steps

1. Add `--timeout`, in whole seconds. Let `clap` reject values outside the allowed range, and port 0 too (look at `value_parser` ranges). That gives you exit status 2 for free.
2. Connect with a timeout. [`connect_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.connect_timeout) takes a `SocketAddr`, not a host name, so resolve the name first with [`ToSocketAddrs`](https://doc.rust-lang.org/std/net/trait.ToSocketAddrs.html). A name may resolve to several addresses: try each, and report the last failure.
3. Replace the read-to-end with your own read loop that enforces the deadline and the 4096-byte limit.
4. Define a `ClientError` enum with `thiserror`: cannot connect (with the address), no quote, timed out, too large, other I/O. Put the words the spec requires in the messages.
5. In `main`, map errors to exit status 1.

### Check

```console
$ qotd get --port 9
error: cannot connect to 127.0.0.1:9: Connection refused (os error 61)
```

The exact wording and error number are yours and your system's; the address must be there. Then point `qotd get` at an `nc -l 127.0.0.1 1717` that sends nothing: after ten seconds you should get a "timed out" message. Run the harness with `--stage client-limits`.

### Hints

<details>
<summary>Hint 1</summary>

A fixed-size buffer on the stack receives each `read`; a `Vec` accumulates. Check the accumulated length after each append.
</details>

<details>
<summary>Hint 2</summary>

`Instant::checked_duration_since` or `saturating_duration_since` gives the time left. A read timeout of zero is an error, so treat "no time left" as timed out before you call `set_read_timeout`.
</details>

<details>
<summary>Hint 3</summary>

A read that times out returns an error whose [`kind`](https://doc.rust-lang.org/std/io/enum.ErrorKind.html) is `WouldBlock` on Unix and `TimedOut` on Windows. Treat both the same. An `Interrupted` error just means try again.
</details>

### Pitfalls

- Setting one read timeout at the start and calling that a deadline. The harness sends a slow reply to catch this.
- Refusing a reply of exactly 4096 bytes, or accepting 4097.
- Printing part of an oversized reply before noticing its size.

### Go further

Unit test the read loop without a network: write it to accept any `R: Read`, and feed it a type of your own that returns one byte per call. You will need to think about how the deadline gets set on something that is not a socket.

## Stage 3: Load the quote file (`quotes`)

### Goal

`qotd check --quotes FILE` reports the number of quotes, or says exactly what is wrong (**R8** to **R12**).

### Concepts

A server that discovers a bad file while a client is waiting has discovered it too late. Parse everything up front into a type that can only hold valid quotes; then the rest of the program has nothing left to check. This is often called "parse, don't validate".

Read [Quote file](SPEC.md#quote-file) twice. Note where lengths are counted **as sent** (with CRLF), not as stored.

### Steps

1. Add the `check` subcommand with a `--quotes` path.
2. In `quotes.rs`, define a type for the whole collection. Decide what each entry stores: the exact bytes to send is a convenient choice.

   ```rust,ignore
   pub struct Quotes { /* private */ }

   impl Quotes {
       pub fn parse(text: &[u8]) -> Result<Self, QuoteError> {
           todo!()
       }

       pub fn load(path: &Path) -> Result<Self, QuoteError> {
           todo!()
       }
   }
   ```

3. `parse` does the format rules; `load` does the file, including the 1 MiB limit. Because `parse` takes bytes, you can test it without touching the disk.
4. Give each error variant what the user needs to find the problem: the path, the line number, the quote number.
5. A quote file problem, and a missing `--quotes`, are both exit status 2.
6. Write unit tests. Start with the examples in the spec, then 511 and 512 bytes, then an empty file.

### Check

```bash
printf 'One.\n%%\nTwo,\nstill two.\n%%\n' > quotes.txt
```

```console
$ qotd check --quotes quotes.txt
quotes: 2
```

Run the harness with `--stage quotes`.

### Hints

<details>
<summary>Hint 1</summary>

Work line by line. Keep the lines of the current block; a separator, or the end of the file, finishes the block. What to do with a finished block is then written only once.
</details>

<details>
<summary>Hint 2</summary>

[`slice::split`](https://doc.rust-lang.org/std/primitive.slice.html#method.split) on `b'\n'` gives lines as bytes, and [`strip_suffix`](https://doc.rust-lang.org/std/primitive.slice.html#method.strip_suffix) removes a `\r`. Think about the empty piece after a final newline.
</details>

<details>
<summary>Hint 3</summary>

To enforce a size limit without trusting file metadata, look at [`Read::take`](https://doc.rust-lang.org/std/io/trait.Read.html#method.take). How many bytes should you ask for to know the file is too big?
</details>

### Pitfalls

- Using [`str::lines`](https://doc.rust-lang.org/std/primitive.str.html#method.lines) on a `String` from `read_to_string` gives a vague "invalid UTF-8" error for non-ASCII files instead of a line number.
- Trimming spaces. Only **empty** lines at the edges of a quote are removed; leading spaces are part of attributions and poems.
- Counting ignored blocks in the quote number.

### Go further

Add a `check --list` flag that prints each quote with its number and wire size.

## Stage 4: Serve quotes in order (`serve`)

### Goal

`qotd serve` gives each connection the next quote and closes it (**R13** to **R15**, **R20**). One connection at a time is fine for now.

### Concepts

- **Listener and stream.** A [`TcpListener`](https://doc.rust-lang.org/std/net/struct.TcpListener.html) produces one `TcpStream` per client.
- **Half-close**, from tutorial 01. [`shutdown(Shutdown::Write)`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.shutdown) says "I will send no more" while you can still receive. The client sees EOF.
- **Port 0** asks the system for any free port. It is how your tests avoid collisions, which is why the log line reports the address you **actually** bound ([`local_addr`](https://doc.rust-lang.org/std/net/struct.TcpListener.html#method.local_addr)).

### Steps

1. Add the `serve` subcommand with `--host`, `--port` and `--quotes`. Unlike `get`, `serve` accepts port 0.
2. Load the quotes **before** binding.
3. In `server.rs`, separate creating the server from running it, so a test can learn the port in between:

   ```rust,ignore
   pub struct Server { /* listener, quotes, settings */ }

   impl Server {
       pub fn bind(/* address, quotes */) -> Result<Self, ServerError> {
           todo!()
       }

       pub fn local_addr(&self) -> std::io::Result<SocketAddr> {
           todo!()
       }

       pub fn run(self) -> Result<(), ServerError> {
           todo!()
       }
   }
   ```

4. In the accept loop, choose the next quote, send all of it, and shut down the sending side. Put the handling of one connection in its own function.
5. An error while accepting or serving one client is logged and the loop continues. Only failing to start is fatal.
6. Log `listening on HOST:PORT` at `info`.

### Check

```console
$ qotd serve --quotes quotes.txt
$ nc 127.0.0.1 1717     # in another terminal
One.
$ nc 127.0.0.1 1717
Two,
still two.
```

Run the harness with `--stage serve`.

### Hints

<details>
<summary>Hint 1</summary>

The position in the list is a counter that wraps around. The remainder operator is enough.
</details>

<details>
<summary>Hint 2</summary>

[`write_all`](https://doc.rust-lang.org/std/io/trait.Write.html#method.write_all) keeps writing until everything is accepted. `write` may take only part of your buffer.
</details>

<details>
<summary>Hint 3</summary>

Some accept errors, such as running out of file descriptors, repeat immediately. A short sleep after a failed accept keeps your loop from spinning at full speed.
</details>

### Pitfalls

- `for stream in listener.incoming()` with `?` on each item: one bad connection ends the server.
- Trying port 17 and getting "permission denied". Stay above 1023.

### Go further

Log each client's address and which quote it received, at `debug`. Try it with `RUST_LOG=debug`.

## Stage 5: Discard what the client sends (`discard`)

### Goal

A client that sends data, or never closes, still behaves as **R16** and **R17** say.

### Concepts

First, see the bug. With your stage 4 server running:

```bash
printf 'GET / HTTP/1.1\r\n\r\n' | nc 127.0.0.1 1717
```

You will probably see the quote. You were lucky. Your server closes the socket while the client's bytes are unread, and TCP answers that with a **reset**, which tells the other side the connection failed and may make it discard data it has received but not yet handed to the program. It depends on timing and on the operating system, which is the worst kind of bug.

The cure is the sequence in [States](SPEC.md#states): send, shut down your sending side, **drain** the client's data until its EOF, then drop the socket.

Draining brings a new problem: a client that never closes. You already solved the same problem in stage 2.

### Steps

1. After the half-close, read into a scratch buffer and throw the bytes away until EOF or an error.
2. Add `--linger`, and give the **whole** drain that long. Reuse the idea of a deadline.
3. Set a [write timeout](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.set_write_timeout) too, so that no call on a connection can block forever.

### Check

```console
$ (printf 'hello\n'; sleep 1) | nc 127.0.0.1 1717
One.
```

Now you need a client that connects and then **stays** connected. `nc` will not do: many versions close as soon as the server does. This `bash` command reads the quote and then holds the connection for 30 seconds:

```bash
bash -c 'exec 3<>/dev/tcp/127.0.0.1/1717; cat <&3; sleep 30'
```

Start the server with `--linger 3`, run that command, and at once run `qotd get` in a third terminal. The `get` **waits** about three seconds, because your server is still busy with the first connection. That is the next stage.

Run the harness with `--stage discard`.

### Hints

<details>
<summary>Hint 1</summary>

You do not care what you read, only when it ends. A small fixed buffer reused each time uses constant memory no matter how much arrives.
</details>

<details>
<summary>Hint 2</summary>

A reset from the client during the drain is not worth a warning. The client got what it came for. Log it at `debug`.
</details>

### Pitfalls

- `read_to_end` into a `Vec` to discard data: a client can then make your server use all its memory.
- Calling `shutdown(Shutdown::Both)`, which closes the receiving side too and brings the reset back.

### Go further

Watch the difference with `sudo tcpdump -i lo0 port 1717` (use `-i lo` on Linux) before and after your change, and find the `[R]` flag. Only capture on your own machine.

## Stage 6: Serve clients at the same time (`threads`)

### Goal

A slow or idle client delays nobody (**R18**).

### Concepts

- **A thread per connection** is the simplest concurrent server: the accept loop only accepts, and each connection gets its own thread running your one-connection function. See [`std::thread`](https://doc.rust-lang.org/std/thread/).
- **`move` closures.** A spawned thread may outlive the function that started it, so it must own what it uses.
- **[`Arc`](https://doc.rust-lang.org/std/sync/struct.Arc.html)** lets many threads share one read-only value, such as your quotes, without copying it. Here is the idea in another setting:

  ```rust
  use std::sync::Arc;
  use std::thread;

  fn main() {
      let ingredients = Arc::new(vec!["flour", "water", "salt"]);
      let cooks: Vec<_> = (0..3)
          .map(|n| {
              let shelf = Arc::clone(&ingredients);
              thread::spawn(move || println!("cook {n} takes {}", shelf[n]))
          })
          .collect();
      for cook in cooks {
          if cook.join().is_err() {
              eprintln!("a cook dropped the pan");
          }
      }
  }
  ```

- **Who owns the counter?** **R15** promises quotes in the order connections are **accepted**. Think about which thread should pick the quote to make that true without any locking.

### Steps

1. Spawn a thread for each accepted connection. Use [`thread::Builder::spawn`](https://doc.rust-lang.org/std/thread/struct.Builder.html#method.spawn), which returns an error where `thread::spawn` panics.
2. Share the quotes with `Arc`.
3. Log errors inside the connection's thread; nobody else will see them.

### Check

Repeat the experiment from stage 5 with `--linger 30`: `qotd get` now answers at once while the other connection is held. Run the harness with `--stage threads`.

### Hints

<details>
<summary>Hint 1</summary>

The accept loop is a single thread. A plain local counter there is already in accept order.
</details>

<details>
<summary>Hint 2</summary>

The thread needs the quote's bytes, not the whole collection. You can give it an `Arc` and an index.
</details>

### Pitfalls

- Calling `join` right after `spawn` in the accept loop: that is a sequential server with extra steps.
- Keeping every `JoinHandle` in a `Vec` that only grows.

### Go further

Write an integration test in `tests/` that binds port 0, runs the server on a background thread, holds one connection open and fetches on another.

## Stage 7: Bound the work (`limits`)

### Goal

At most `max_connections` connections are open at once (**R19**).

### Concepts

A thread per connection is fine until someone opens ten thousand connections. Every resource a stranger can consume needs a ceiling. The choice at the ceiling is a design decision: you could stop accepting and let clients queue, or accept and close at once. The spec chooses to close, so that a client learns its fate quickly.

To enforce a ceiling you must count connections that are open, which means knowing when each thread **ends**, on every path, including an early return on error and a panic.

Rust's answer is a **guard**: a value whose [`Drop`](https://doc.rust-lang.org/std/ops/trait.Drop.html) implementation releases something. Whoever owns the guard holds the resource.

### Steps

1. Add `--max-connections`.
2. Keep a shared count of open connections. Look at [`AtomicUsize`](https://doc.rust-lang.org/std/sync/atomic/type.AtomicUsize.html).
3. In the accept loop, check the count. At the limit, drop the new stream and log it, without advancing to the next quote.
4. Otherwise create a guard that raises the count now and lowers it when dropped, and move it into the thread.

### Check

```bash
qotd serve --quotes quotes.txt --max-connections 1 --linger 10
```

Hold a connection open with the `bash` command from stage 5, then run `qotd get` elsewhere:

```console
$ qotd get
error: the server sent no quote
```

Run the harness with `--stage limits`.

### Hints

<details>
<summary>Hint 1</summary>

Only the accept loop **raises** the count, so checking and then raising cannot be beaten by another acceptor. Connection threads only lower it.
</details>

<details>
<summary>Hint 2</summary>

The guard can hold an `Arc<AtomicUsize>`. Its `drop` method does one thing.
</details>

### Pitfalls

- Lowering the count with an ordinary statement at the end of the thread. An early `?` skips it, and the server slowly fills up with connections that no longer exist.
- Creating the guard inside the thread: the accept loop may then check the count before the previous thread has raised it.

### Go further

Offer a second policy, chosen by a flag, that waits for a free place. Compare what clients experience. A [`Condvar`](https://doc.rust-lang.org/std/sync/struct.Condvar.html) lets the accept loop sleep until there is room.

## Stage 8: Configuration file and environment (`config`)

### Goal

Every setting can come from a flag, the environment or a TOML file, in that order of precedence (**R21**).

### Concepts

- Flags suit one-off runs, environment variables suit containers and services, files suit anything you want to keep under version control. Users expect the more specific one to win.
- **Deserialization.** `serde` fills your struct from TOML. An `Option<T>` field means "may be absent", which is how you tell "not set" from "set to the default".
- **Strictness.** By default unknown keys are ignored, so a typo silently does nothing. Look up [`deny_unknown_fields`](https://serde.rs/container-attrs.html#deny_unknown_fields).

### Steps

1. In `clap`, attach the environment variable names to your arguments. A flag then beats the variable without any work from you.
2. For that to leave room for the file, the arguments must be `Option<T>` **without** clap defaults. Keep the defaults in one place of your own, and mention them in the help text.
3. In `config.rs`, define the file's structure:

   ```rust,ignore
   #[derive(Debug, Default, Deserialize)]
   pub struct FileConfig { /* the server and client tables */ }
   ```

4. Write the merge: for each setting, the value from the command line or environment, else from the file, else the default. The result is a plain settings struct with no `Option` where a value is guaranteed. This function needs no I/O, so test it thoroughly.
5. Validate file values against the same ranges as the flags. Name the offending key in the message.
6. All configuration problems are exit status 2.

Write this `qotd.toml`, then check which quote file wins:

```toml
[server]
quotes = "quotes.txt"
linger = 1
```

### Check

```console
$ qotd check --config qotd.toml
quotes: 2
$ printf 'Only one.\n' > one.txt
$ QOTD_QUOTES=one.txt qotd check --config qotd.toml
quotes: 1
$ QOTD_QUOTES=one.txt qotd check --config qotd.toml --quotes quotes.txt
quotes: 2
```

Run the harness with `--stage config`.

### Hints

<details>
<summary>Hint 1</summary>

[`Option::or`](https://doc.rust-lang.org/std/option/enum.Option.html#method.or) and [`unwrap_or`](https://doc.rust-lang.org/std/option/enum.Option.html#method.unwrap_or) express a precedence chain directly. `unwrap_or` cannot panic.
</details>

<details>
<summary>Hint 2</summary>

Types can do some validation for you. A `u16` cannot hold 70000, and [`NonZeroU16`](https://doc.rust-lang.org/std/num/type.NonZeroU16.html) cannot hold 0.
</details>

<details>
<summary>Hint 3</summary>

`toml`'s parse error already points at the line and names the unknown key. Do not throw it away: keep it as the source of your error and print the whole chain.
</details>

### Pitfalls

- A clap `default_value` left in place: the file can then never win.
- `serde`'s `deny_unknown_fields` applies to the struct it is written on, not to the structs inside it.
- Printing only the outermost error, so the user sees "bad configuration" and nothing else. With `anyhow`, `{:#}` shows the causes.

### Go further

Add `qotd serve --print-config`, which shows the effective settings and where each came from.

## Stage 9: Stop cleanly on Ctrl-C (`shutdown`)

### Goal

Ctrl-C stops new connections, lets open ones finish, and exits with status 0 (**R22**).

### Concepts

You met `ctrlc`, a shared [`AtomicBool`](https://doc.rust-lang.org/std/sync/atomic/type.AtomicBool.html) and the blocked-`accept` problem in tutorial 01. What is new is that other threads may still be busy when the flag is set. Returning from `main` ends the process and every thread with it, finished or not, so the accept loop must stop first and then **wait** for the connections.

For the blocked `accept` there are two common answers:

- **Do not block:** make the listener [non-blocking](https://doc.rust-lang.org/std/net/struct.TcpListener.html#method.set_nonblocking) and sleep briefly when there is nothing to accept, as in tutorial 01.
- **Wake it up:** the handler sets the flag, then connects to your own listener, so that `accept` returns.

Choose one and be able to say what it costs.

### Steps

1. Share an [`AtomicBool`](https://doc.rust-lang.org/std/sync/atomic/type.AtomicBool.html) "stop" flag. Let `main` install the handler and give the library the flag, so that your tests can stop a server without sending signals.
2. Make the accept loop notice the flag and end.
3. Close the listener, then wait until every open connection has finished. You already know how many there are, and you know each one ends within `linger` seconds.
4. Return normally, so that `main` exits with status 0.

### Check

Start the server, fetch a quote, press Ctrl-C:

```console
$ qotd serve --quotes quotes.txt
[2026-12-25T09:00:00Z INFO  qotd::server] listening on 127.0.0.1:1717
^C
$ echo $?
0
```

Run the whole suite by leaving out `--stage`.

### Hints

<details>
<summary>Hint 1</summary>

With a non-blocking listener, "nothing to accept" is an error of kind `WouldBlock`, not a failure. On some systems the accepted stream inherits non-blocking mode; set it back explicitly, or your timeouts will misbehave.
</details>

<details>
<summary>Hint 2</summary>

To wait for the connections, you can poll your open-connection count with a short sleep, or keep join handles and prune the finished ones. [`thread::scope`](https://doc.rust-lang.org/std/thread/fn.scope.html) is a third way worth reading about.
</details>

<details>
<summary>Hint 3</summary>

If you wake `accept` by connecting to yourself and you listen on `0.0.0.0`, which address should you connect to?
</details>

### Pitfalls

- Calling [`std::process::exit`](https://doc.rust-lang.org/std/process/fn.exit.html) in the handler: that cuts off replies in flight, which is what you were trying to avoid.
- Installing a handler in the client too. There, the default behavior is correct.

### Go further

Make a second Ctrl-C exit immediately, and say what that client might see.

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

Then search your code for `unwrap`, `expect`, `[` indexing and `panic!`. For each, ask what input could reach it.
