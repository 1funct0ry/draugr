# 09. Ident: guide

Nine stages. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R6** refer to it.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new whose
```

```bash
cd whose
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
| [`thiserror`](https://docs.rs/thiserror), [`anyhow`](https://docs.rs/anyhow) | Error types in the library, context in the binary |
| [`log`](https://docs.rs/log), [`env_logger`](https://docs.rs/env_logger) | Diagnostics on stderr |
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | The connection table (stage 5) and the configuration file (stage 8) |
| [`ctrlc`](https://docs.rs/ctrlc) | Running your code on Ctrl-C (stage 9) |

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs     parse arguments, set up logging, call the library, choose the exit code
  lib.rs      declares the modules
  wire.rs     queries and replies, to and from bytes; no I/O
  line.rs     reading one bounded line before a deadline
  client.rs   asking
  server.rs   listening and answering
  table.rs    the connection table
  config.rs   the configuration file and precedence
```

The `log` calls appear under your **crate** name. Keep the package name `whose`, so that the logs read as in the spec.

To run the harness, stay in the Draugr repository and point it at your binary:

```bash
cargo run -p draugr-harness -- 9 --bin /path/to/whose/target/debug/whose --stage query
```

`--stage` runs every stage up to and including the one named, so earlier work stays checked. Run `cargo build` in your project first.

Run these in your project as you go, not only at the end:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

## Stage 1: Ask a question (`query`)

### Goal

`whose query 6193 23` sends one query and prints the user ID from a `USERID` reply (**R1**, **R2**, **R4**).

### Concepts

Read the [protocol section](SPEC.md#protocol) first, and the picture in its overview until the port order is obvious to you.

- **A request with a reply.** In the earlier services, connecting was the request. Here the client sends something, and the server's answer depends on it.
- **The line is the message.** The server may keep the connection open after replying, so waiting for EOF would hang. Stop at the first line ending (**R2**).
- **One `read` is not one line.** It may return half a line, or a line and part of the next.

### Steps

1. Define the command line with `clap`'s derive API: `--version`, `--help`, and a subcommand enum with `query`. It takes two positional ports plus `--host` and `--port`. Let `clap` refuse port 0 (see `value_parser` ranges).
2. Turn on `env_logger` in `main`, at `info` when `RUST_LOG` is unset.
3. In `wire.rs`, give the pair of ports its own type, and write the function that renders it as a query line.

   ```rust,ignore
   #[derive(Debug, Clone, Copy, PartialEq, Eq)]
   pub struct PortPair {
       pub server: u16,
       pub client: u16,
   }
   ```

4. Connect, send the query, then collect bytes until you have seen a line feed.
5. For now, take the user ID from the simplest form of the reply only, the one in [Commands and replies](SPEC.md#commands-and-replies). Stage 2 does it properly.
6. Print to stdout with [`write_all`](https://doc.rust-lang.org/std/io/trait.Write.html#method.write_all), and errors to stderr. Return an [`ExitCode`](https://doc.rust-lang.org/std/process/struct.ExitCode.html) from `main`.

### Check

Play the server with `nc` in one terminal. It sends its reply as soon as you connect, and shows what your client sent:

```bash
printf '6193,23:USERID:UNIX:stjohns\r\n' | nc -l 127.0.0.1 1113
```

and ask in another:

```console
$ whose query 6193 23
stjohns
```

The `nc` terminal shows `6193,23`. Then run the harness with `--stage query`.

### Hints

<details>
<summary>Hint 1</summary>

Keep a growable buffer. After each `read`, append what arrived, then look for `b'\n'` in the whole buffer.
</details>

<details>
<summary>Hint 2</summary>

The names `server` and `client` in `PortPair` always mean the machine being asked and the machine asking. Never "local" and "remote", which swap meaning depending on where you stand.
</details>

### Pitfalls

- Using `read_to_end`, which waits for a close that may not come.
- `println!` panics when stdout is closed.

### Go further

Open a connection between two programs on your machine, find both port numbers with `lsof -i -P` or `ss -tnp`, and work out which two numbers you would ask about.

## Stage 2: Read every reply (`replies`)

### Goal

The client understands every legal reply, refuses illegal ones, and never passes a stranger's bytes to your terminal (**R3** to **R8**).

### Concepts

- **Be liberal in what you accept.** Spaces and tabs may surround almost every part. Read [Message format](SPEC.md#message-format) and note the one place where white space is data.
- **Split only as far as the grammar says.** A user ID may contain colons. Splitting on every `:` destroys it. [`splitn`](https://doc.rust-lang.org/std/primitive.slice.html#method.splitn) stops after a number of pieces. In another setting:

  ```rust
  fn main() {
      let setting = "motd=2+2=4";
      let parts: Vec<&str> = setting.splitn(2, '=').collect();
      println!("{parts:?}"); // ["motd", "2+2=4"]
  }
  ```

- **Make illegal states unrepresentable.** A reply is either a user ID or an error, never both and never neither. That is an `enum`.
- **Bytes first, text later.** The user ID may be in any character set, so keep it as bytes. Only the other fields are sure to be ASCII.

### Steps

1. Define the reply types in `wire.rs`. Something like:

   ```rust,ignore
   pub enum Outcome {
       UserId { os: String, charset: Option<String>, user: Vec<u8> },
       Error(ErrorKind),
   }

   pub struct Reply {
       pub ports: PortPair,
       pub outcome: Outcome,
   }
   ```

2. Write `parse_reply`: a line without its ending goes in, a `Reply` or a parse error comes out. It does no I/O.
3. Unit test it with every reply in the spec's [edge cases](SPEC.md#error-and-edge-case-examples), before you wire it up.
4. In the client, check the ports, then print the user ID as **R4** or **R5** says, or fail as **R6** says.
5. Define a `ClientError` enum with `thiserror`. The messages must contain the words the spec requires.

### Check

```console
$ printf '6193 , 23 : ERROR : NO-USER\r\n' | nc -l 127.0.0.1 1113 >/dev/null &
$ whose query 6193 23
error: the server answered NO-USER
```

The wording is yours; `NO-USER` must be in it. Run the harness with `--stage replies`.

### Hints

<details>
<summary>Hint 1</summary>

The first field is the port pair, the second the reply type. What the third and fourth mean depends on the second, so decide that before you split further. An error reply has exactly three fields.
</details>

<details>
<summary>Hint 2</summary>

[`trim_ascii`](https://doc.rust-lang.org/std/primitive.slice.html#method.trim_ascii) removes white space from a byte slice. It also removes line feeds, form feeds and carriage returns, which the grammar does not treat as white space. Is that what you want? And which field must not be trimmed at all?
</details>

<details>
<summary>Hint 3</summary>

To print bytes as hex, format each with `{:02x}`.
</details>

### Pitfalls

- Trimming the whole line first: it eats spaces at the end of the user ID.
- Logging the operating system name at `info`, which clutters every answer. **R4** says `debug`; try `RUST_LOG=debug`.
- `String::from_utf8_lossy` on the user ID before printing hex: the bytes you show are then not the bytes received.

### Go further

Add a `--raw` flag that prints the whole reply line, cleaned.

## Stage 3: Fail cleanly (`client-limits`)

### Goal

The client never hangs, never uses unbounded memory, and says what went wrong (**R9** to **R12**).

### Concepts

- **A deadline** is a point in time ([`Instant`](https://doc.rust-lang.org/std/time/struct.Instant.html)) that the whole operation must finish by. A [read timeout](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.set_read_timeout) only limits one `read`, so give each call just the time that is left.
- **A bounded line.** "Read until newline" with no limit lets the other side choose how much memory you use.
- **A close can be an answer.** This protocol gives a premature close a meaning (**R10**).

### Steps

1. Add `--timeout`, with the range from the spec.
2. Resolve the host with [`ToSocketAddrs`](https://doc.rust-lang.org/std/net/trait.ToSocketAddrs.html) and use [`connect_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.connect_timeout) on each address until one works.
3. Move line reading into `line.rs`, with a limit and a deadline. The server needs the same thing later, so make it able to say *which* way it ended: a line, end of file, too long, or out of time.

   ```rust,ignore
   pub struct LineReader { /* bytes received but not yet returned */ }

   impl LineReader {
       pub fn read_line(
           &mut self,
           stream: &mut TcpStream,
           deadline: Instant,
       ) -> Result<Line, std::io::Error> {
           todo!()
       }
   }
   ```

4. Make every network error message carry the address.

### Check

```console
$ whose query 6193 23 --port 9
error: cannot connect to 127.0.0.1:9: Connection refused (os error 61)
```

The wording and error number are yours and your system's. Then point the client at a server that says nothing, `nc -l 127.0.0.1 1113`, with `--timeout 2`: after two seconds you should see "timed out". Run the harness with `--stage client-limits`.

### Hints

<details>
<summary>Hint 1</summary>

Bytes left over after a line belong to the next one. That is why the reader is a value that lives as long as the connection, not a function with a local buffer.
</details>

<details>
<summary>Hint 2</summary>

The limit counts bytes **before** the ending. A line of exactly 1000 bytes arrives as 1002 with CR LF. At what buffer length, with no line feed yet, is the line certainly too long? Think about the CR.
</details>

<details>
<summary>Hint 3</summary>

A timed-out read has [`ErrorKind`](https://doc.rust-lang.org/std/io/enum.ErrorKind.html) `WouldBlock` on Unix and `TimedOut` on Windows. `Interrupted` means try again. A read timeout of zero is refused, so treat "no time left" as timed out before you set it.
</details>

### Pitfalls

- Seeing "Connection refused" twice: your error message includes its source, and `{:#}` prints the source again. Pick one.
- [`read_line`](https://doc.rust-lang.org/std/io/trait.BufRead.html#method.read_line) on a `BufReader`: unbounded, and it insists on UTF-8.
- Checking the length only once a line feed arrives. An endless line never has one.

### Go further

Make the reader accept any `R: Read` and unit test it with a reader of your own that returns one byte per call.

## Stage 4: Read queries, answer with errors (`parse`)

### Goal

`whose serve` answers each connection's first query with the right error (**R13** to **R15**). With no table yet, every valid query gets `NO-USER`. One client at a time, and closing after the reply, is fine for now.

### Concepts

- **The server is where strangers write to you.** Read [Invalid queries](SPEC.md#invalid-queries): the input is arbitrary bytes, and every case has one defined answer.
- **Two kinds of wrong.** `70000` is a number that is not a port. `sixty` is not a number. The replies differ, so your parse result must keep them apart.
- **Parsers for numbers are generous.** [`u32::from_str`](https://doc.rust-lang.org/std/primitive.u32.html#impl-FromStr-for-u32) accepts a leading `+`. Check what you accept against the grammar, not against what the library happens to allow.

### Steps

1. Add the `serve` subcommand with `--host` and `--port`; here port 0 is allowed.
2. In `wire.rs`, write `parse_query`, from a line without its ending to one of three results:

   ```rust,ignore
   pub enum Query {
       Valid(PortPair),
       OutOfRange(u32, u32),
       Garbled,
   }
   ```

3. Write the other direction too: from a `Reply` to the exact bytes of **R14**.
4. Unit test both with every line in the spec's tables. This is most of the protocol and needs no socket.
5. Separate creating the server from running it, so that a test can bind port 0 and ask which port it got:

   ```rust,ignore
   pub struct Server { /* listener and settings */ }

   impl Server {
       pub fn bind(/* settings */) -> Result<Self, ServerError> {
           todo!()
       }

       pub fn run(self) -> Result<(), ServerError> {
           todo!()
       }
   }
   ```

6. For each connection, read a line with your `line.rs`, reply, then [shut down](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.shutdown) the sending side.
7. Log the `listening on` line.

### Check

```console
$ whose serve
[2026-12-25T09:00:00Z INFO  whose::server] listening on 127.0.0.1:1113
```

In another terminal:

```console
$ printf '6193 , 23\r\n' | nc -w 1 127.0.0.1 1113
6193,23:ERROR:NO-USER
$ printf 'hello\r\n' | nc -w 1 127.0.0.1 1113
0,0:ERROR:INVALID-PORT
```

Run the harness with `--stage parse`.

### Hints

<details>
<summary>Hint 1</summary>

First split the line at the comma, then judge each side on its own: trim spaces and tabs, then require 1 to 5 bytes that are all [`is_ascii_digit`](https://doc.rust-lang.org/std/primitive.u8.html#method.is_ascii_digit). A second comma then fails by itself.
</details>

<details>
<summary>Hint 2</summary>

Five digits reach 99999, which does not fit in a `u16`. Hold the number in a wider type first, and let [`u16::try_from`](https://doc.rust-lang.org/std/primitive.u16.html#impl-TryFrom%3Cu32%3E-for-u16) decide the range. Zero needs its own check.
</details>

### Pitfalls

- Using `?` on a parse so that a bad query closes the connection with no reply.
- Echoing the client's text back in a reply. Echo only numbers you have parsed.
- Ending the server when one `accept` or write fails (**R26**). After a failed `accept`, sleep briefly so a repeating error cannot spin the loop.

### Go further

Fuzz `parse_query` by hand: write a test that feeds it every string of up to four characters from a small alphabet such as `0 9,- ` and asserts that it never panics.

## Stage 5: Answer from the table (`table`)

### Goal

`--table` loads a connection table, and queries are answered from it (**R16** to **R19**).

### Concepts

- **What names a connection.** Two ports are not enough: many hosts may hold connections with the same pair. Read [Connection table](SPEC.md#connection-table) for where the two addresses come from.
- **Not revealing things.** A query from the wrong host gets the same answer as a query about nothing. `--hide-errors` goes further and merges "hidden" with "no such connection".
- **Load, check, then serve.** Turn the file into a type that cannot hold a bad entry, before you listen.

### Steps

1. In `table.rs`, deserialize the file with `serde`, rejecting unknown keys. `[[connection]]` is TOML's [array of tables](https://toml.io/en/v1.0.0#array-of-tables).
2. Check the rules serde cannot: port ranges, the user's length and bytes, the names, the charset rule. Name the key in each message.
3. Give the table one lookup method. It takes the ports and the two addresses of the query connection and returns an `Outcome`. It does no I/O, so test it thoroughly.
4. Get the addresses from [`peer_addr`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.peer_addr) and [`local_addr`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.local_addr) of the accepted stream.
5. Add `--hide-errors`. It takes an optional value; see [`num_args`](https://docs.rs/clap/latest/clap/struct.Arg.html#method.num_args), [`default_missing_value`](https://docs.rs/clap/latest/clap/struct.Arg.html#method.default_missing_value) and [`require_equals`](https://docs.rs/clap/latest/clap/struct.Arg.html#method.require_equals). Why not a plain switch? Stage 8 will show you.

### Check

Save the spec's [sample table](SPEC.md#connection-table) as `connections.toml`:

```console
$ whose serve --table connections.toml
$ whose query 6193 23     # in another terminal
stjohns
$ whose query 6195 23
error: the server answered HIDDEN-USER
$ whose query 6201 25
7a6fc3ab
```

Run the harness with `--stage table`.

### Hints

<details>
<summary>Hint 1</summary>

[`IpAddr`](https://doc.rust-lang.org/std/net/enum.IpAddr.html) implements `FromStr` and `Deserialize`, so a bad address is refused for you. Check that the error names the key.
</details>

<details>
<summary>Hint 2</summary>

An absent `remote` matches everything. [`Option::is_none_or`](https://doc.rust-lang.org/std/option/enum.Option.html#method.is_none_or) says exactly that.
</details>

<details>
<summary>Hint 3</summary>

A server listening on `::` sees IPv4 peers as [IPv4-mapped](https://doc.rust-lang.org/std/net/enum.IpAddr.html#method.to_canonical) IPv6 addresses. Which form do you compare?
</details>

### Pitfalls

- Using `String::len` as if it counted characters, or `chars().count()` where the limit is in bytes.
- Applying `--hide-errors` inside the table, where your tests of the true answer can no longer see it.

### Go further

On Linux, add a second source of answers that reads `/proc/net/tcp`, behind a flag. It gives a numeric user ID; turn it into a name by reading `/etc/passwd`. A trait with a `lookup` method lets the server not care which source it has.

## Stage 6: Many queries, one connection (`persistent`)

### Goal

A connection serves any number of queries, however TCP cuts them up, in bounded memory (**R20** to **R22**).

### Concepts

- **A stream has no message boundaries.** Two queries can arrive in one `read`, or one query in ten. Your `LineReader` already keeps what is left over; now it matters.
- **Recovering or giving up.** After a bad *line* you know where the next one starts, so you carry on. After an endless line you do not, so you reply and close.
- **Closing politely.** Closing a socket with unread input causes a **reset**, which can destroy the reply in flight. As in [tutorial 03](https://github.com/1funct0ry/draugr/blob/main/tutorials/03-quote-of-the-day/GUIDE.md): shut down your sending side, drain for a limited time, then close.

### Steps

1. Loop: read a line, reply, repeat, until EOF or an error.
2. On a line that is too long, send the reply of **R21** and run the closing procedure in [States](SPEC.md#states).
3. Discard an unfinished line at EOF.
4. Set a [write timeout](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.set_write_timeout).

### Check

```console
$ printf '6193,23\r\n6195,23\r\n1,1\r\n' | nc -w 1 127.0.0.1 1113
6193,23:USERID:UNIX:stjohns
6195,23:ERROR:HIDDEN-USER
1,1:ERROR:NO-USER
```

Run the harness with `--stage persistent`.

### Hints

<details>
<summary>Hint 1</summary>

Look in your buffer for a complete line **before** you read from the socket. Otherwise the second of two queries waits for a third that never comes.
</details>

<details>
<summary>Hint 2</summary>

The leftover can itself be too long. Apply the limit wherever a line is taken from the buffer, not only after a `read`.
</details>

### Pitfalls

- Clearing the buffer after each reply.
- Draining with `read_to_end`, which lets a client fill your memory.

### Go further

Write integration tests in `tests/` that run the server on port 0 and send one query one byte at a time.

## Stage 7: Time limits and many clients (`limits`)

### Goal

Silent, slow or numerous clients cannot tie up the server (**R23** to **R26**).

### Concepts

- **An idle timeout per query.** A read timeout restarts with every byte, so a client sending one byte a minute holds a connection for ever. You want a deadline for each whole line.
- **A thread per connection, with a ceiling.** Hold each place with a guard whose [`Drop`](https://doc.rust-lang.org/std/ops/trait.Drop.html) gives it back, so that no early return can leak it.

### Steps

1. Add `--idle-timeout` and `--max-connections`.
2. Set a new deadline after the accept and after each reply.
3. When it passes, follow [States](SPEC.md#states): send nothing, shut down, drain, close.
4. Spawn a thread per connection with [`thread::Builder`](https://doc.rust-lang.org/std/thread/struct.Builder.html), and share the table with [`Arc`](https://doc.rust-lang.org/std/sync/struct.Arc.html).
5. Count open connections; at the limit, drop the new stream.

### Check

```bash
whose serve --table connections.toml --idle-timeout 2
```

`nc 127.0.0.1 1113`, then wait without typing: after two seconds the server closes its side (some versions of `nc` need one more Return to notice). Run the harness with `--stage limits`.

### Hints

<details>
<summary>Hint 1</summary>

Your `read_line` already takes a deadline. Where you compute it decides whether it is per line or per read.
</details>

<details>
<summary>Hint 2</summary>

With one accept loop, only that thread raises the count, so checking and then raising is safe. An [`AtomicUsize`](https://doc.rust-lang.org/std/sync/atomic/struct.AtomicUsize.html) is enough.
</details>

### Pitfalls

- A write error from a client that has gone away must end that thread, not the server.
- Decrementing the count by hand at the end of the thread function: a `?` or a panic skips it.

### Go further

Limit connections per client address too. Why is one global limit not enough on a public server?

## Stage 8: Configuration file and environment (`config`)

### Goal

Settings can come from a flag, the environment or a TOML file, in that order (**R27**).

### Concepts

As in tutorial 03. The point to watch is a boolean: "not given" and "false" are different things, or a file could never be overridden.

### Steps

1. Attach environment variable names to your `clap` arguments, and make them `Option<T>` without clap defaults, so that the file can win.
2. Define the file structure with `serde` and reject unknown keys in every table.
3. Write the merge as a pure function and test it. Each setting is: command line or environment, else file, else default.
4. Check file values against the same ranges as the flags, and name the key in the message.

### Check

```toml
[server]
table = "connections.toml"
hide_errors = true
```

Save it as `whose.toml`:

```bash
whose serve --config whose.toml
```

Now `whose query 6195 23` reports `UNKNOWN-ERROR`. Restart with `--hide-errors=false` as well, and it reports `HIDDEN-USER`. Run the harness with `--stage config`.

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

- A `bool` flag field: `false` then overrides the file even when the user said nothing.

### Go further

Reload the table when the file changes, without dropping connections. What should happen if the new file is broken?

## Stage 9: Stop cleanly on Ctrl-C (`shutdown`)

### Goal

Ctrl-C stops the accept loop, ends open connections within two seconds, and exits with status 0 (**R28**).

### Concepts

Your connection threads may now wait up to 600 seconds for a query. A shared [`AtomicBool`](https://doc.rust-lang.org/std/sync/atomic/struct.AtomicBool.html) helps only if each blocked thread wakes often enough to look at it.

- A listener can be made [non-blocking](https://doc.rust-lang.org/std/net/struct.TcpListener.html#method.set_nonblocking), with a short sleep when there is nothing to accept.
- A blocked read can be given a short timeout inside the longer deadline. Or another thread can [`shutdown`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.shutdown) a clone of the stream, which wakes it.

### Steps

1. Let `main` install the `ctrlc` handler and hand the library the flag.
2. Make the accept loop and the line reader notice it.
3. After the accept loop ends, wait until the open-connection count is zero.
4. Return normally.

### Check

```console
$ whose serve
[2026-12-25T09:00:00Z INFO  whose::server] listening on 127.0.0.1:1113
^C
$ echo $?
0
```

Try it again while `nc 127.0.0.1 1113` is connected and silent. Run the whole suite by leaving out `--stage`.

### Hints

<details>
<summary>Hint 1</summary>

Waking every 100 ms is cheap. A wake-up with no data is then normal, and only the *deadline* means "timed out".
</details>

<details>
<summary>Hint 2</summary>

On some systems an accepted stream inherits non-blocking mode from the listener. Set it back.
</details>

### Pitfalls

- [`std::process::exit`](https://doc.rust-lang.org/std/process/fn.exit.html) in the handler cuts off replies in flight.
- Installing the handler for `query`, which then ignores Ctrl-C while it waits.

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
