# 01. Echo server and client: guide

Work through the stages in order. Each one leaves you with a program that compiles and runs. Keep the [specification](SPEC.md) open; the requirement numbers (R1, R2, ...) refer to it.

## Setup

Create your project **outside** the Draugr repository:

```bash
cargo new recho
cd recho
```

Add these to `Cargo.toml`:

```toml
[dependencies]
anyhow = "1.0"
clap = { version = "4.6", features = ["derive", "env"] }
ctrlc = "3.5"
env_logger = "0.11"
humantime = "2.4"
log = "0.4"
thiserror = "2.0"
```

| Crate | Why |
|-------|-----|
| [`clap`](https://docs.rs/clap) | Parses the command line. `derive` builds the parser from your types; `env` lets a flag fall back to an environment variable |
| [`humantime`](https://docs.rs/humantime) | Reads durations that people write, such as `90s` or `2m` |
| [`thiserror`](https://docs.rs/thiserror) | Defines your library's error type |
| [`anyhow`](https://docs.rs/anyhow) | Carries errors with added context in the binary |
| [`log`](https://docs.rs/log), [`env_logger`](https://docs.rs/env_logger) | Diagnostics on standard error |
| [`ctrlc`](https://docs.rs/ctrlc) | Runs your function when Ctrl-C is pressed. The standard library has no way to do this |

All networking uses [`std::net`](https://doc.rust-lang.org/std/net/index.html).

Split the project from the start: `src/lib.rs` holds the logic, and `src/main.rs` only parses arguments, sets up logging, calls the library and turns errors into an exit status. A library can be tested without starting a process.

Run the harness **from the Draugr folder**, giving the path to your binary:

```bash
cargo run -p draugr-harness -- 1 --bin /path/to/recho/target/debug/recho --stage cli
```

## Stage 1: A command line with two subcommands (`cli`)

### Goal

`recho --help` lists `serve` and `send`, with their flags. Nothing touches the network yet.

### Concepts

- A **subcommand** selects what the program does, as in `git commit`. With clap's derive API, the set of subcommands is an `enum` and each variant's fields are its flags. Read the [derive tutorial](https://docs.rs/clap/latest/clap/_derive/_tutorial/index.html).
- **Exit status** is how a program reports to its caller: 0 for success, 1 for a failure, 2 for wrong usage. clap already exits with 2 on a usage error.
- Validate at the edge. If a port has the right integer type and range on the command line, the rest of the program never has to check it.
- A [`Duration`](https://doc.rust-lang.org/std/time/struct.Duration.html) carries its own unit, which a bare `u64` does not. A **value parser** is a function from the text the user typed to the type you want, or to an error message. [`humantime::parse_duration`](https://docs.rs/humantime/latest/humantime/fn.parse_duration.html) does most of that work for a duration.

### Steps

1. Describe the command line from the specification as types: a top-level parser, and an enum with `Serve` and `Send`.
2. Both subcommands share `--host`, `--port` and `--timeout`, but their defaults and ranges differ. Decide how to express that. Leave the environment variables for stage 7.
3. Reject `send --port 0` with a [ranged value parser](https://docs.rs/clap/latest/clap/builder/struct.RangedI64ValueParser.html).
4. Give `--timeout` the type `Duration`, with your own value parser that follows [Durations](SPEC.md#durations) in the specification. Name the function in the flag's [`value_parser`](https://docs.rs/clap/latest/clap/struct.Arg.html#method.value_parser) attribute. It has this shape:

   ```rust,ignore
   fn parse_timeout(text: &str) -> Result<Duration, String> {
       todo!() // a bare number is seconds; anything else goes to humantime
   }
   ```

5. Write unit tests for it: each accepted form, and each rejected one.
6. Make `recho --version` print the program's name and version, such as `recho 0.1.0`. clap provides `--help` on its own, but it adds `--version` only if you turn it on: put the `version` setting in the [`#[command(...)]` attribute](https://docs.rs/clap/latest/clap/_derive/index.html#command-attributes) of your top-level parser. clap then takes the number from your `Cargo.toml`, so you never type it twice. Check it with `cargo run -q -- --version`.
7. In `main`, parse and then `match` on the subcommand. A placeholder that returns an error saying "not implemented" is enough. Do not use `todo!()`, which panics.
8. Make every failure from now on end the same way: the reason on standard error, then exit status 1. Arrange this once, so that later stages get it for free.

   - Move the `match` from step 7 into a second function that returns `anyhow::Result<()>`. Inside it, `?` can pass any error up to the caller.
   - Have `main` call that function and return an [`ExitCode`](https://doc.rust-lang.org/std/process/struct.ExitCode.html): success if it worked. If it failed, print the error and return failure.
   - Print the error with `{:#}`. Later you will add context to errors, which wraps one message around another and builds a chain of causes. `{}` shows only the outermost message. For example, if a dinner planner cannot read a recipe file, the two formats print:

     ```text
     {}     cannot plan dinner
     {:#}   cannot plan dinner: cannot open the recipe: No such file or directory (os error 2)
     ```

     See [display representations](https://docs.rs/anyhow/latest/anyhow/struct.Error.html#display-representations).

   To try it, run `cargo run -q -- serve; echo "exit $?"`. You should see your "not implemented" message, then `exit 1`.

### Check

```bash
cargo run -- --help
```

You should see `serve` and `send` listed under `Commands:`. Then:

```bash
cargo run -- serve --port 70000; echo "exit $?"
```

The last line is `exit 2`. Then run the harness with `--stage cli`.

### Hints

<details>
<summary>Hint 1: different defaults</summary>

The simplest way is to declare the flags separately in each variant. A few repeated lines are clearer than a clever shared struct.

</details>

<details>
<summary>Hint 2: range checking</summary>

`clap::value_parser!(u16).range(1..)` rejects 0 for the client's port.

</details>

<details>
<summary>Hint 3: the default timeout does not compile</summary>

`default_value_t` needs a type that implements `Display`, and `Duration` does not. Give the default as text with `default_value`. It goes through your parser like anything the user types.

</details>

### Pitfalls

- A doc comment (`///`) on a variant or field becomes its help text. Write them for the user.
- Without a range, `--port 0` parses happily and fails much later, with a confusing error.
- `humantime` rejects `60` because it has no unit. Your parser has to handle that case itself.
- `humantime` accepts `0` and `500ms`. The minimum of 1 second is your check.

### Go further

Run `cargo run -- send --help` and improve any line that would not help a stranger.

**Say which build this is.** Make `recho --version` also show the git tag, the commit hash and the build time, while `recho -V` stays short:

```text
recho v0.1.0
commit: 6a5f4cd1bbef0fb523c65082fb7b2d5807c91243
built: 2026-12-31T06:27:40.612782000Z
```

- A [build script](https://doc.rust-lang.org/cargo/reference/build-scripts.html), `build.rs`, runs before your crate is compiled. It can hand values to your code, which reads them with [`env!`](https://doc.rust-lang.org/std/macro.env.html).
- [`vergen-gitcl`](https://docs.rs/vergen-gitcl/latest/vergen_gitcl/) collects those values for you. Add it with `cargo add --build vergen-gitcl --features build`. In `build.rs`, look up `Emitter`, `Build` and `Gitcl`. Version 10.2 needs Rust 1.96 or newer, so you may have to run `rustup update stable`.
- The variables you want are `VERGEN_GIT_DESCRIBE`, `VERGEN_GIT_SHA` and `VERGEN_BUILD_TIMESTAMP`.
- clap's [`long_version`](https://docs.rs/clap/latest/clap/struct.Command.html#method.long_version) is what `--version` prints, and `version` is what `-V` prints. Both need text that is fixed at compile time, so join the parts with [`concat!`](https://doc.rust-lang.org/std/macro.concat.html), not `format!`.

Watch for these:

- Commit at least once first. Outside a git repository, or before the first commit, the git variables are not set and `env!` stops the build. Decide what a build from a downloaded archive should do.
- Until you create an annotated tag (`git tag -a v0.1.0 -m "first release"`), describe shows only a short hash. A lightweight tag is ignored unless you configure `Gitcl` to include it.
- Cargo does not rerun the script on every build, so the time can be older than the binary.

## Stage 2: Echo one connection (`echo`)

### Goal

`recho serve` listens, accepts a connection and sends back whatever arrives until the client stops sending.

### Concepts

- [`TcpListener`](https://doc.rust-lang.org/std/net/struct.TcpListener.html) is a socket waiting for connections. **Binding** claims an address and port; **accepting** hands you one [`TcpStream`](https://doc.rust-lang.org/std/net/struct.TcpStream.html) per client.
- `TcpStream` implements [`Read`](https://doc.rust-lang.org/std/io/trait.Read.html) and [`Write`](https://doc.rust-lang.org/std/io/trait.Write.html). Read both pages carefully, especially what `read` and `write` may do with less than you asked for.
- **TCP is a byte stream.** One `read` returns whatever has arrived: part of a line, or three lines. See [Framing](SPEC.md#framing).
- **EOF**: `read` returning `Ok(0)` (into a non-empty buffer) means the peer will send nothing more.
- `write` may accept only part of your buffer. `write_all` loops until it is all written.

### How the server is organised

The server is split into four functions in your library, each with one job. `main` only parses the arguments, sets up logging and starts the server.

It starts by calling `bind`, which claims the address and returns a listener. `main` hands that listener to `serve`, whose job is to take clients from it. Both of these run once for each run of the program.

When a client connects, `serve` passes its stream to `handle_connection`, which looks after that one client. `handle_connection` in turn calls `echo`, which moves the bytes. These two run once for each client.

The split follows how long each thing lives. The listener lives as long as the server. A stream lives as long as one client. `echo` does not know that there is a network at all.

All four live in `src/lib.rs`. Their names and what each must do:

- **`bind`** (public). Takes the host, as text, and the port, as a 16-bit unsigned number. It claims that address and returns the [`TcpListener`](https://doc.rust-lang.org/std/net/struct.TcpListener.html), or the I/O error that stopped it.
- **`serve`** (public). Takes the listener and owns it. It logs that the server is listening, waits for a client and has that client looked after. In this stage it returns after one client. It returns nothing on success, or an I/O error.
- **`handle_connection`** (private). Takes one connected [`TcpStream`](https://doc.rust-lang.org/std/net/struct.TcpStream.html) and owns it. It echoes on that stream until the client has finished, then returns, which closes the connection. It returns nothing on success, or an I/O error.
- **`echo`** (public). Takes a mutable reference to anything that implements `Read`, and one to anything that implements `Write`. It copies every byte from the first to the second until end of file. It returns the number of bytes copied, as a `u64`, or an I/O error.

All four return [`std::io::Result`](https://doc.rust-lang.org/std/io/type.Result.html), not `anyhow::Result`. They are library code, and a library should tell its caller exactly what kind of error happened, so that the caller can act on it. `anyhow` wraps every error in one general type, which suits the binary: there the error only needs some context and printing. The `?` operator in your `main.rs` converts an `io::Error` into an `anyhow::Error` for you. In stage 3 the library gets its own error type, built with `thiserror`.

The listener and the stream are different sockets. The listener never carries data: its only use is to hand you streams, one for each client.

### Steps

Work from the inside out, so that you can test the first piece before any networking exists.

1. **`echo`: move the bytes.** It is a loop with a fixed buffer: read into it, write what you read, repeat. Decide what each possible result of `read` means: some bytes, zero bytes, `ErrorKind::Interrupted`, another error. It is generic over [`Read`](https://doc.rust-lang.org/std/io/trait.Read.html) and [`Write`](https://doc.rust-lang.org/std/io/trait.Write.html), not tied to `TcpStream`.
2. **Test it.** A byte slice is a reader and a `Vec<u8>` is a writer. Give it input that contains a zero byte and invalid UTF-8, and check that the output is identical.
3. **`handle_connection`: one client.** It receives a connected stream and calls `echo` with that stream as both the reader and the writer. You do not need two sockets or a clone: a shared reference, `&TcpStream`, implements `Read` and `Write` itself. When the function returns, the stream is dropped, and dropping it closes the connection.
4. **`bind`: claim the address.** Call [`TcpListener::bind`](https://doc.rust-lang.org/std/net/struct.TcpListener.html#method.bind) and return what it gives you.
5. **`serve`: wait for a client.** First log the line in R9, using [`local_addr`](https://doc.rust-lang.org/std/net/struct.TcpListener.html#method.local_addr) so that the port is the real one even if you asked for 0. Then call [`accept`](https://doc.rust-lang.org/std/net/struct.TcpListener.html#method.accept) once. It blocks until a client connects and returns the stream and the client's address. Pass the stream to `handle_connection`. There is no loop here yet: stage 3 adds it.
6. **`main`: connect the parts.** Initialise [`env_logger`](https://docs.rs/env_logger) before anything can log, with `info` as the default level when `RUST_LOG` is unset. In the `Serve` arm of your `match`, call `bind`, then `serve`, passing errors up with `?`.

`bind` and `serve` are separate so that a test can bind port 0, ask the listener which port it got, and then hand it to `serve`. You will use this in stage 4.

### Check

In one terminal:

```bash
cargo run -- serve
```

In another:

```bash
nc 127.0.0.1 7007
```

Type `hello` and press Enter; `hello` comes back. Press Ctrl-C to leave.

For bytes you cannot type:

```bash
printf '\000\377\376\r\n\200' | nc -w 1 127.0.0.1 7007 | xxd
```

```text
00000000: 00ff fe0d 0a80                           ......
```

Your server may stop after one connection at this stage, so restart it between these two checks. Then run the harness with `--stage echo`.

### Hints

<details>
<summary>Hint: one stream as both reader and writer</summary>

`echo` asks for `&mut impl Read`, and the type that implements `Read` here is `&TcpStream`. So each argument is a mutable reference to a reference to the stream. Both arguments can point at the same stream, because neither needs the stream itself to be mutable.

</details>

<details>
<summary>Hint 1: which bytes to send back</summary>

`read` tells you how many bytes it put at the start of the buffer. The rest of the buffer is left over from earlier reads.

</details>

<details>
<summary>Hint 2: the 16 MiB test hangs</summary>

It fails if the server collects the input before answering. Write each chunk back before reading the next one.

</details>

<details>
<summary>Hint 3: std::io::copy</summary>

The standard library has [`io::copy`](https://doc.rust-lang.org/std/io/fn.copy.html), which does this loop. Write it yourself this time: in stage 5 you need to stop on timeouts and on a shutdown request, and you need to know what happens between the read and the write.

</details>

### Pitfalls

- Do not use `read_line`, `BufRead::lines` or `String`. They wait for a newline and reject bytes that are not UTF-8.
- `read_to_end` waits for EOF, so a client that is still connected gets nothing.
- "Address already in use" usually means an earlier server is still running.

### Go further

Log the peer's address and the number of bytes echoed when a connection ends.

## Stage 3: Keep serving, and survive errors (`loop`)

### Goal

The server handles one connection after another. A badly behaved client affects only itself. A port that is taken produces a clear message.

### Concepts

- [`incoming`](https://doc.rust-lang.org/std/net/struct.TcpListener.html#method.incoming) or repeated [`accept`](https://doc.rust-lang.org/std/net/struct.TcpListener.html#method.accept).
- An **iterative server** finishes one client before accepting the next. The operating system queues the others. Tutorial 03 removes this limit.
- Errors have a **scope**. A failed bind ends the program. A reset connection ends only that connection. The `?` operator sends an error to your caller, so where you use it decides the scope.
- A **reset** (`RST`) is an abrupt end. You see it as `ConnectionReset` or `BrokenPipe`. Rust programs ignore the `SIGPIPE` signal, so a write to a closed connection returns an error instead of killing the process.
- `thiserror` gives a library error type with a variant for each way of failing. Put in the variant what a person needs to act: for a bind failure, the address. See [Error Handling in the book](https://doc.rust-lang.org/book/ch09-00-error-handling.html).

### Steps

1. Define your library's error enum, starting with "cannot listen on this address", keeping the `io::Error` as its source. `bind` now returns this type instead of `io::Error`.
2. Put the loop in `serve`, around `accept` and the call to `handle_connection`. `bind`, `handle_connection` and `echo` keep their shape. Handle each connection's `Result` inside the loop: log it and continue.

   | What fails | Where you handle it | What happens next |
   |------------|---------------------|-------------------|
   | `bind` | Return it to `main` | The program exits 1 |
   | `accept` | Inside the loop in `serve` | Log, pause, accept again |
   | `handle_connection` | Inside the loop in `serve` | Log, accept the next client |

3. Treat a failed `accept` with care. Some causes, such as running out of file descriptors, persist, so pause briefly before retrying to avoid a busy loop.
4. In `main`, add context with [`Context`](https://docs.rs/anyhow/latest/anyhow/trait.Context.html) where it helps.

### Check

Start a server, then start a second one on the same port:

```bash
cargo run -- serve
```

```bash
cargo run -q -- serve; echo "exit $?"
```

The second prints an error that names `127.0.0.1:7007` and says the address is in use, then `exit 1`. Run the harness with `--stage loop`.

### Hints

<details>
<summary>Hint 1: where the error goes</summary>

If your program exits when a client disconnects rudely, there is a `?` between the accept loop and `main` that should be a `match` or `if let Err`.

</details>

<details>
<summary>Hint 2: the address in the message</summary>

`#[error("...")]` can use the variant's fields, as in `{address}`. Do not repeat the source error in the message if you also print the chain with `{:#}`, or it appears twice.

</details>

### Pitfalls

- `--host` can be a name. `TcpListener::bind` accepts `(host, port)`, which also handles IPv6 addresses such as `::1`. Gluing the two into one string does not.
- Never `unwrap` the result of `accept`.

### Go further

Start two `nc` clients and type in the second. Nothing returns until you close the first. Explain why the second one could still connect.

## Stage 4: Send one message and check the echo (`client`)

### Goal

`recho send "hello"` prints `hello`, and fails loudly if the server returns anything else.

### Concepts

- [`TcpStream::connect`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.connect) opens a connection.
- [`ToSocketAddrs`](https://doc.rust-lang.org/std/net/trait.ToSocketAddrs.html) turns a host and port into one or more addresses. `localhost` often means both `::1` and `127.0.0.1`.
- [`read_exact`](https://doc.rust-lang.org/std/io/trait.Read.html#method.read_exact) keeps reading until a buffer is full, and returns `UnexpectedEof` if the stream ends first. You know how long the echo must be, so this is the tool.
- Standard output is data. [`Write`](https://doc.rust-lang.org/std/io/trait.Write.html) to [`stdout`](https://doc.rust-lang.org/std/io/fn.stdout.html) sends bytes unchanged; `println!` needs text and panics if the pipe is closed.

### Steps

1. Build the bytes to send: the message and one `\n`.
2. Resolve the host and port, try each address until one connects, and keep the last error for your report.
3. Send, read back the same number of bytes, and compare.
4. Write what came back to standard output and flush.
5. Add error variants for: cannot connect (with the address), the server closed early, and the echo differs.
6. Write an integration test in `tests/`: start your server function on port 0 in a thread, then run your client function against it. The test calls `bind` with port 0, reads the port with `local_addr`, and passes the listener to `serve`.

### Check

With `cargo run -- serve` in one terminal:

```bash
cargo run -q -- send "hello, wire"
```

```text
hello, wire
```

With no server running:

```bash
cargo run -q -- send hello; echo "exit $?"
```

You get an error naming `127.0.0.1:7007`, then `exit 1`. Run the harness with `--stage client`.

### Hints

<details>
<summary>Hint 1: the two-part echo test fails</summary>

One `read` returns what has arrived so far. Use `read_exact`, or loop until you have the count you expect.

</details>

<details>
<summary>Hint 2: testability</summary>

Let the client logic read from any `impl Read` and write to any `impl Write`. A message is then just a byte slice, and stage 5 becomes much smaller.

</details>

### Pitfalls

- Turning `UnexpectedEof` straight into a message such as "failed to fill whole buffer" tells the user nothing. Map it to your "closed early" variant.

### Go further

Measure and log, at `debug` level, how long the round trip took. Try `RUST_LOG=debug`.

## Stage 5: Relay standard input and half-close (`stream`)

### Goal

Without a message, the client sends its standard input, however large, and prints the echo as it goes.

### Concepts

- **Deadlock.** Each direction of a connection has buffers of limited size. Suppose your client writes all its input before reading anything. The server echoes, your receive buffer fills, the server's write blocks, so it stops reading, so your write blocks too. Both wait for ever. It only happens with large inputs, which is why small tests miss it.
- The cure without threads is to **alternate**: send a small chunk, read that chunk back, repeat. Threads allow sending and receiving at once; you meet them in tutorial 03.
- **Half-close.** [`shutdown(Shutdown::Write)`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.shutdown) says "I have finished sending" while you can still read. The server sees EOF.

### Steps

1. Rework the client logic to handle its input in pieces, so that it never has more than one small piece of unanswered data in flight. The checks from stage 4 now apply to each piece.
2. Treat the message case as just another input source.
3. When the input ends, half-close. Then read once more: the only good answer is EOF.
4. Add the "server sent extra data" error.
5. Extend your integration test with an input of a few megabytes.

### Check

```bash
head -c 1000000 /dev/urandom > blob
cargo run -q -- send < blob | cmp - blob && echo identical
```

```text
identical
```

Your client should also work against somebody else's echo server. If you have `socat`, stop your server and run:

```bash
socat TCP-LISTEN:7007,bind=127.0.0.1,reuseaddr,fork EXEC:cat
```

Run the harness with `--stage stream`.

### Hints

<details>
<summary>Hint 1: chunk size</summary>

A few kilobytes. It must be small compared with the socket buffers, and large enough that a big file does not take thousands of times longer than it should.

</details>

<details>
<summary>Hint 2: interactive use</summary>

`read` on a terminal returns after each line, so chunk-by-chunk relaying already works when you type. Do not wait for your chunk to fill.

</details>

### Pitfalls

- `Shutdown::Both` throws away your ability to read what is still coming.
- Dropping the stream closes both directions. It is not a half-close.
- Forgetting to flush standard output makes interactive use look broken.
- `recho send < blob | head -c 10` closes your output early. Return the error; do not panic.

### Go further

Count the bytes and report the total and the throughput on standard error.

## Stage 6: Never wait for ever (`timeouts`)

### Goal

An idle or stuck client is dropped, so the next one gets served. The client gives up on a silent server.

### Concepts

- By default, `connect`, `read` and `write` block for as long as the network lets them, which can be for ever.
- [`set_read_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.set_read_timeout), [`set_write_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.set_write_timeout) and [`connect_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.connect_timeout) set limits. An expired read or write returns `WouldBlock` on Unix and `TimedOut` on Windows. Handle both.
- These are limits on **one call**, so the timer restarts whenever data moves. That is what "idle" means.
- In a server that handles one client at a time, one silent client blocks everybody. A timeout is what protects you.

### Steps

1. Pass the `--timeout` value, already a [`Duration`](https://doc.rust-lang.org/std/time/struct.Duration.html), into the library.
2. On the server, set both timeouts on each accepted stream, before the first read. Log an idle close as a normal event, not as an error.
3. On the client, use `connect_timeout` for each address, then set both timeouts.
4. Turn the timeout error kinds into a message that says what timed out.

### Check

```bash
cargo run -q -- serve --timeout 2s
```

```bash
time nc 127.0.0.1 7007
```

Type nothing. `nc` returns after about two seconds. (Some versions of `nc` wait until you press Enter.)

Now a client that sends and never reads:

```bash
yes | socat -u - TCP:127.0.0.1:7007
```

`-u` makes `socat` copy in one direction only. After a short while the server's buffers fill, its write times out, it drops the connection, and `socat` stops with an error. Then check that `recho send ok` still works.

Run the harness with `--stage timeouts`.

### Hints

<details>
<summary>Hint 1</summary>

`connect_timeout` takes a `SocketAddr`, not a host name. You already resolve the addresses yourself.

</details>

### Pitfalls

- A timeout of zero is an error for these methods. Your value parser already forbids it.
- A timeout on standard input is not part of this: only the network has one.

### Go further

A client that sends one byte every few seconds is never idle and can hold your server for ever. Sketch how you would add an overall limit. Why does it make sense for some services and not for this one?

## Stage 7: Settings from the environment (`env`)

### Goal

`RECHO_HOST`, `RECHO_PORT` and `RECHO_TIMEOUT` work, and flags still win.

### Concepts

- **Precedence**: flag, then environment, then default. Each layer is more specific than the one below it. Every later tutorial uses the same order, with a file added.
- clap's [`env`](https://docs.rs/clap/latest/clap/struct.Arg.html#method.env) attribute does this, including validation of the value.

### Steps

1. Add the environment variable to each of the six flags.
2. Check that `--help` now shows the variables.

### Check

```bash
RECHO_PORT=7100 cargo run -q -- serve
```

The log line ends in `127.0.0.1:7100`. Then:

```bash
RECHO_PORT=abc cargo run -q -- serve; echo "exit $?"
```

The last line is `exit 2`. Run the harness with `--stage env`.

### Hints

<details>
<summary>Hint 1</summary>

It is one more item inside the `#[arg(...)]` you already have.

</details>

### Pitfalls

- Variables stay set in your shell after `export`. Unset them if a later run behaves strangely.

### Go further

Write tests for the precedence with [`Cli::try_parse_from`](https://docs.rs/clap/latest/clap/trait.Parser.html#method.try_parse_from). Changing environment variables inside tests is `unsafe` in Rust 2024; find out why.

## Stage 8: Stop cleanly on Ctrl-C (`shutdown`)

### Goal

Ctrl-C ends the server with a log line and exit status 0, whether or not a client is connected.

### Concepts

- Ctrl-C sends the `SIGINT` signal. By default it kills the process at once. [`ctrlc::set_handler`](https://docs.rs/ctrlc/latest/ctrlc/fn.set_handler.html) replaces that with your function.
- The handler runs on another thread, so keep it tiny. It sets an [`AtomicBool`](https://doc.rust-lang.org/std/sync/atomic/type.AtomicBool.html), shared through an [`Arc`](https://doc.rust-lang.org/std/sync/struct.Arc.html) or a `static`; your loops look at it.
- A blocked `accept` or `read` will not notice a flag. The standard library's answer is to **not block for long**:
  - [`set_nonblocking`](https://doc.rust-lang.org/std/net/struct.TcpListener.html#method.set_nonblocking) makes `accept` return `WouldBlock` at once when nobody is waiting.
  - A short read timeout makes `read` return regularly. Your own [`Instant`](https://doc.rust-lang.org/std/time/struct.Instant.html) then measures the idle time.
- This is **polling**. It wastes a little CPU and adds a little delay. Tutorial 49 shows the alternative, where the operating system tells you which socket is ready.

### Steps

1. In `main`, install the handler for `serve` only, before you start listening. The client can keep the default behaviour.
2. Give the server function the flag as a parameter. Your tests can then stop it without a signal.
3. Make the listener non-blocking. When `accept` returns `WouldBlock`, sleep for a moment, check the flag, and try again.
4. Set each accepted stream back to blocking.
5. Use a short read timeout. When it expires, check the flag, then check how long it has been since the last data. Keep R7 working.
6. When the flag is set, log it and **return** from your functions. Returning drops the sockets, which closes them. Do not call `std::process::exit`.

### Check

Start a server, connect with `nc`, type a line, then press Ctrl-C **in the server's terminal**. The server logs that it is stopping and `nc` sees the connection close. In the server's terminal:

```bash
echo $?
```

```text
0
```

Now run every stage:

```bash
cargo run -p draugr-harness -- 1 --bin /path/to/recho/target/debug/recho
```

```text
All checks passed.
```

### Hints

<details>
<summary>Hint 1: how short</summary>

Between 50 and 200 milliseconds is a good poll interval. If `--timeout` is shorter than your interval, something is wrong with your interval.

</details>

<details>
<summary>Hint 2: large transfers now fail, or an idle connection uses a whole CPU</summary>

On macOS and BSD, an accepted socket inherits the listener's non-blocking mode; on Linux it does not. Set the mode you want on every accepted stream.

</details>

<details>
<summary>Hint 3: your echo function</summary>

It can stay generic. It needs a way to learn, when a read times out, whether to go on waiting. Consider passing in a small closure or checking in a wrapper that implements `Read`.

</details>

### Pitfalls

- A user can ask for an enormous timeout, and `Instant::now() + timeout` panics if the result is out of range. Compare the [elapsed](https://doc.rust-lang.org/std/time/struct.Instant.html#method.elapsed) time with the timeout.
- A client that keeps sending never causes a read timeout. Check the flag on every turn of the loop, not only on timeouts.
- `write_all` that fails part way does not tell you how much was written. Do not retry it; close the connection.

### Go further

Let a second Ctrl-C exit immediately.

## Finishing

Your utility is done when all of this is true:

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

- No `unwrap`, `expect` or `panic!` on any path that handles input or I/O. Clippy can find the first two: add `#![warn(clippy::unwrap_used, clippy::expect_used)]` to `lib.rs` and `main.rs`, and allow them in test modules.
- `--help` explains every flag.
- Standard output holds only echoed data.
- Read your own code once more and ask of every blocking call: what ends this wait?

Next: tutorial 02 builds the discard and chargen services, where buffers, throughput and disconnects take centre stage.
