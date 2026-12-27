# 11. Finger: guide

Thirteen stages. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R6** refer to it.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new fingr
```

```bash
cd fingr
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
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | User profiles (stage 5) and the configuration file (stage 12) |
| [`ctrlc`](https://docs.rs/ctrlc) | Running your code on Ctrl-C (stage 13) |

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs     parse arguments, set up logging, call the library, choose the exit code
  lib.rs      declares the modules
  text.rs     making untrusted text safe, used by client and server
  query.rs    the query line: building it and parsing it
  client.rs   asking a question
  users.rs    the user directory
  report.rs   turning users into answers
  server.rs   listening and serving
  config.rs   the configuration file and precedence
```

Keep the package name `fingr`, so that log lines read as in the spec.

To run the harness, stay in the Draugr repository and point it at your binary:

```bash
cargo run -p draugr-harness -- 11 --bin /path/to/fingr/target/debug/fingr --stage query
```

`--stage` runs every stage up to and including the one named, so earlier work stays checked. Run `cargo build` in your project first.

Run these in your project as you go, not only at the end:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

## Stage 1: Ask a question, print the answer (`query`)

### Goal

`fingr query [USER]` sends one line and prints what comes back (**R1**, **R4**, **R5**).

### Concepts

- **The client speaks first.** Until your line arrives, a Finger server does nothing.
- **A line ends in CRLF.** In tutorial 03 the message ended when the connection did. Your request cannot: you are still waiting for the answer on that connection, so it needs a delimiter.
- **The answer ends at EOF**, as in Quote of the Day.

See [Protocol](SPEC.md#protocol).

### Steps

1. Define the command line with `clap`'s derive API: `--version`, `--help`, and a subcommand `query` with an optional positional user name, `--host` and `--port`.
2. Turn on `env_logger` in `main`, at `info` when `RUST_LOG` is unset.
3. In the library, write a function that connects, sends the line followed by CRLF, and returns every byte of the reply.
4. Print the reply with CRs removed and a final newline added if needed. Stage 2 finishes the job.
5. Make `main` return an [`ExitCode`](https://doc.rust-lang.org/std/process/struct.ExitCode.html) and print errors to stderr.

### Check

Play the server with `nc` in one terminal:

```bash
nc -l 127.0.0.1 7979
```

In another, run `fingr query alice`. The `nc` terminal shows `alice`. Type a line such as `hello` there and press Ctrl-D, or Ctrl-C: your client prints it and exits.

Then run the harness with `--stage query`.

### Hints

<details>
<summary>Hint 1</summary>

The `Write` trait has `write_all`; the `Read` trait has a method that reads to EOF into a `Vec`.
</details>

<details>
<summary>Hint 2</summary>

Build the whole line, CRLF included, before writing it. One write is kinder to the network than two, and the function that builds it is easy to test.
</details>

### Pitfalls

- Using `writeln!`, which sends LF only.
- Shutting down your sending side after the query. The spec says not to; some servers take it to mean you have gone.

### Go further

Watch the two segments with `sudo tcpdump -i lo0 -X port 7979` (`-i lo` on Linux), on your own machine only.

## Stage 2: Do not trust the answer (`sanitize`)

### Goal

Nothing a server sends can move your cursor, clear your screen or hide text (**R4**). `--utf8` lets real non-ASCII text through.

### Concepts

- **Terminals execute what they print.** The byte `0x1B` starts a command to the terminal. A bare CR returns to the start of the line so that later text covers earlier text.
- **Allow, do not deny.** List what may pass; everything else becomes `?`. A list of dangerous things is never complete.
- **Bytes and characters.** ASCII filtering is a decision per byte. UTF-8 filtering is a decision per character, after decoding, and decoding can fail partway.
- **C1 controls.** U+0080 to U+009F are control characters too. U+009B is perfectly valid UTF-8, and some terminals treat it like ESC `[`.

Read [What the client prints](SPEC.md#what-the-client-prints).

### Steps

1. In `text.rs`, write the two filters as functions from bytes to a `String`. Keep them free of I/O.
2. Add `--utf8` to `query` and choose between them.
3. Write unit tests: ESC, DEL, NUL, TAB, a lone CR, `é`, a C1 control, a lone `0xFF`, and a multi-byte character cut in half.
4. Write output with `write_all` on [`stdout`](https://doc.rust-lang.org/std/io/fn.stdout.html) and handle the error. `println!` panics if stdout is closed.

### Check

With `nc` as the server again, but feeding it bytes:

```bash
printf 'a\033[2Jb\rc caf\303\251\r\n' | nc -l 127.0.0.1 7979
```

```console
$ fingr query alice
a?[2Jbc caf??
```

Run the same pair again with `--utf8` and the end reads `café`. As in stage 1, if the client does not return, press Ctrl-C in the `nc` terminal.

Run the harness with `--stage sanitize`.

### Hints

<details>
<summary>Hint 1</summary>

[`char::is_control`](https://doc.rust-lang.org/std/primitive.char.html#method.is_control) is true for C0, DEL and C1. TAB and LF are controls too, so test for what you keep first.
</details>

<details>
<summary>Hint 2</summary>

[`slice::utf8_chunks`](https://doc.rust-lang.org/std/primitive.slice.html#method.utf8_chunks) splits bytes into valid text and invalid sequences. That gives you "one `?` per invalid sequence" directly.
</details>

### Pitfalls

- Filtering each read separately with `--utf8`. A character can be split across two reads. Collect first, then filter.
- `String::from_utf8_lossy` alone is not a filter: it keeps every control character.

### Go further

Some non-control characters can still mislead, such as the bidirectional overrides (U+202E). Read about "Trojan Source" and decide what a stricter mode would refuse.

## Stage 3: Users, hosts and /W (`target`)

### Goal

`fingr query alice@host --long` behaves as in [TARGET](SPEC.md#target) (**R2**, **R3**).

### Concepts

- **The host is not sent**, only used. In `a@b@c` you connect to `c` and send `a@b`; `c` is then expected to pass the question on. Each hop peels off one name.
- **Injection.** Your protocol separates messages with CRLF. A TARGET that contains CRLF would send two lines where the user meant one. Every program that builds a line protocol from outside input has to check for this; web and mail software have both been broken this way.

### Steps

1. In `query.rs`, define a type for a parsed target: the host, if any, and the line to send. Its constructor rejects what **R3** lists, so that an invalid line cannot exist.

   ```rust,ignore
   pub struct Target { /* private */ }

   impl Target {
       pub fn parse(target: Option<&str>, long: bool) -> Result<Self, TargetError> {
           todo!()
       }
   }
   ```

2. Add `-l`/`--long`.
3. A host from the target beats `--host`.
4. A bad target is exit status 2.
5. Unit test every row of the table in the spec, both with and without `--long`.

### Check

With `nc -l 127.0.0.1 7979` listening, run `fingr query -l alice@inner@127.0.0.1`. `nc` shows:

```text
/W alice@inner
```

Then `fingr query "$(printf 'alice\r\nbob')"` must fail without connecting. Run the harness with `--stage target`.

### Hints

<details>
<summary>Hint 1</summary>

[`str::rsplit_once`](https://doc.rust-lang.org/std/primitive.str.html#method.rsplit_once) splits at the last occurrence.
</details>

<details>
<summary>Hint 2</summary>

[`u8::is_ascii_graphic`](https://doc.rust-lang.org/std/primitive.u8.html#method.is_ascii_graphic) is exactly the range `0x21` to `0x7E`.
</details>

### Pitfalls

- Counting the 256-byte limit without the CRLF.
- A space left behind after `/W` when there is no user.

### Go further

Accept IPv6 literals, as in `alice@[::1]`. Which part of your code has to know about the brackets?

## Stage 4: Fail cleanly (`client-limits`)

### Goal

The client never hangs, never uses unbounded memory, and says what went wrong (**R6** to **R9**).

### Concepts

You built this in tutorial 03; the ideas are a deadline for the whole answer, a ceiling on its size, and connecting with a timeout to each resolved address.

- [`set_read_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.set_read_timeout) limits one `read`, not the whole answer.
- [`connect_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.connect_timeout) takes a `SocketAddr`; resolve names with [`ToSocketAddrs`](https://doc.rust-lang.org/std/net/trait.ToSocketAddrs.html).

### Steps

1. Add `--timeout`. Let `clap` reject values out of range, and port 0.
2. Connect with a timeout, trying each address.
3. Replace the read-to-end with a loop that enforces the deadline and 65536 bytes.
4. Define a `ClientError` with `thiserror`: cannot connect (with the address), no reply, timed out, too large, other I/O.
5. Network failures are exit status 1.

### Check

```console
$ fingr query --port 9
fingr: error: cannot connect to 127.0.0.1:9: Connection refused (os error 61)
```

The wording and error number are yours and your system's; the address must be there. Run the harness with `--stage client-limits`.

### Hints

<details>
<summary>Hint 1</summary>

[`Instant::saturating_duration_since`](https://doc.rust-lang.org/std/time/struct.Instant.html#method.saturating_duration_since) gives the time left. A socket timeout of zero is an error, so treat "nothing left" as timed out first.
</details>

<details>
<summary>Hint 2</summary>

A timed-out read reports [`ErrorKind`](https://doc.rust-lang.org/std/io/enum.ErrorKind.html) `WouldBlock` on Unix and `TimedOut` on Windows.
</details>

### Pitfalls

- Printing part of an oversized answer before noticing its size.
- Refusing exactly 65536 bytes.

### Go further

Unit test the read loop with your own `Read` type that returns one byte per call.

## Stage 5: Read the user directory (`users`)

### Goal

`fingr check --users people` counts users, ignoring everything that is not one, and reports bad profiles (**R10** to **R12**, **R22**).

### Concepts

- **Parse into a type you can trust.** A `Login` value that can only be constructed from a valid login means no later code can build a path from `../`.
- **Symbolic links.** [`std::fs::metadata`](https://doc.rust-lang.org/std/fs/fn.metadata.html) follows links; [`symlink_metadata`](https://doc.rust-lang.org/std/fs/fn.symlink_metadata.html) describes the link itself. Old Finger daemons ran with full privileges and followed a user's `plan` link to any file on the machine.
- **Named pipes** in a file's place make `open` wait forever. Insisting on a regular file avoids them as well.

Read [User directory](SPEC.md#user-directory).

### Steps

1. Create a sample directory to work with:

   ```bash
   mkdir -p people/alice people/bob
   ```

   ```bash
   printf 'name = "Alice Liddell"\noffice = "Room 12"\nonline = true\n' > people/alice/profile.toml
   ```

   ```bash
   printf 'name = "Bob Liddell"\n' > people/bob/profile.toml
   ```

2. In `users.rs`, define the profile type with `serde`, refusing unknown fields.
3. Write a function that loads **one** user by login, and another that lists the logins present. The server will need both. A shape to aim at:

   ```rust,ignore
   pub fn load(dir: &Path, login: &Login) -> Result<Option<User>, UserError> {
       todo!()
   }
   ```

   `Ok(None)` means "there is no such user"; an error means "there is, but the profile is bad".

4. Write one helper that reads at most N bytes of a regular file and treats anything else as absent. Stage 9 reuses it.
5. `check` loads every user and prints the count. A bad profile or a missing directory is exit status 2, with the path in the message.

### Check

```console
$ fingr check --users people
users: 2
```

Run the harness with `--stage users`.

### Hints

<details>
<summary>Hint 1</summary>

[`std::fs::read_dir`](https://doc.rust-lang.org/std/fs/fn.read_dir.html) returns entries in no particular order. You will want them sorted.
</details>

<details>
<summary>Hint 2</summary>

To find out that a file is over the limit, ask [`Read::take`](https://doc.rust-lang.org/std/io/trait.Read.html#method.take) for one byte more than the limit.
</details>

<details>
<summary>Hint 3</summary>

The user's directory must be checked too, not only the files inside it.
</details>

### Pitfalls

- `Path::is_file` and `Path::is_dir` follow symbolic links.
- A name that is not valid UTF-8 is not a login; skip it rather than failing.

### Go further

There is a gap between checking a file and opening it, in which it can be replaced (a "time-of-check to time-of-use" race). Read about `O_NOFOLLOW` and how Unix closes it.

## Stage 6: Answer queries (`serve`)

### Goal

`fingr serve` answers the empty query and a login (**R13** to **R15**, **R19** for logins, **R26**, **R27**). One connection at a time is fine for now.

### Concepts

- **Read one line, with a ceiling.** A client chooses how long its line is. Never read "until newline" into a buffer that can grow without limit.
- **Drain before closing**, as in tutorial 03: shut down your sending side, read and discard until EOF or two seconds, then close. Otherwise unread bytes can reset the connection and lose your answer.
- **Separate deciding from doing.** A function from (query, users) to answer text needs no socket, so you can test every answer directly.
- **Log injection.** What a client sent goes into your log. Escape it, so it cannot add lines or send terminal commands to whoever reads the log.

### Steps

1. Add `serve` with `--host`, `--port` (0 allowed) and `--users`. Refuse to start if the directory cannot be read.
2. Split binding from running, so a test can learn the port in between. Log `listening on HOST:PORT` with the bound address.
3. For each connection: read up to the first LF, turn it into an answer, send it, shut down, drain.
4. In `report.rs`, write the user report and the list. Match a login ignoring ASCII case, and answer `no such user` when there is none. For now, every user who has no plan gets `No Plan.`; plans come in stage 9. Implement `/W` as in [The user report](SPEC.md#the-user-report): extra fields, and the long list.
5. Log each query at `info`. A failure on one connection is logged and the loop continues.

### Check

```bash
fingr serve --users people
```

In another terminal:

```console
$ fingr query
Login            Name
alice            Alice Liddell
$ fingr query bob
Login: bob
Name: Bob Liddell
Status: offline
No Plan.
```

Run the harness with `--stage serve`.

### Hints

<details>
<summary>Hint 1</summary>

A small buffer, one `Vec`, and a loop: append, then look for LF, then check the length. [`BufRead::read_until`](https://doc.rust-lang.org/std/io/trait.BufRead.html#method.read_until) on a `take`-limited reader is another way.
</details>

<details>
<summary>Hint 2</summary>

Format width specifiers can pad for you: see [`std::fmt`](https://doc.rust-lang.org/std/fmt/#width).
</details>

<details>
<summary>Hint 3</summary>

The `Debug` format of a string, `{:?}`, escapes control characters. That is exactly what a log line wants.
</details>

### Pitfalls

- Assuming one `read` returns the whole line.
- Loading the users once at startup. The spec says to read at each query.

### Go further

Add the time each user was last modified, from the file metadata, as a `Since` line.

## Stage 7: Parse the query strictly (`parse`)

### Goal

Every possible line gets exactly the answer in [Message format](SPEC.md#message-format) and [Framing](SPEC.md#framing) (**R16** to **R18**).

### Concepts

- **Be liberal in what you accept, within a grammar you can state.** Extra spaces and a bare LF are harmless. A control byte or a path is not.
- **Make illegal states unrepresentable.** An enum with one variant per kind of query means the rest of the server cannot receive a bad one:

  ```rust,ignore
  pub enum Query { /* list, lookup, forward */ }
  ```

- **Which rule wins matters.** A line can break more than one rule. `../x@host` is a forwarding query, not an invalid one.
- **A deadline for the request.** The idea from stage 4, now on the server: one point in time by which the LF must have arrived.

### Steps

1. Write the parser in `query.rs`, from bytes without the line ending to `Result<Query, _>`. Test it with the examples in [Error and edge-case examples](SPEC.md#error-and-edge-case-examples).
2. Refuse forwarding with the exact text in the spec.
3. Enforce 256 bytes and answer `fingr: query too long`.
4. EOF before LF: close without answering.
5. Add `--timeout` to `serve`: a deadline for the whole query, and a write timeout.

### Check

```bash
printf '../etc\r\n' | nc 127.0.0.1 7979
```

prints `fingr: invalid query`, and

```bash
printf '/W bob@example.org\r\n' | nc 127.0.0.1 7979
```

prints `Finger forwarding service denied`. Run the harness with `--stage parse`.

### Hints

<details>
<summary>Hint 1</summary>

[`str::split`](https://doc.rust-lang.org/std/primitive.str.html#method.split) on a space, followed by a filter for empty pieces, handles any spacing. Do not use `split_whitespace`: a TAB must be refused, not skipped.
</details>

<details>
<summary>Hint 2</summary>

Once every byte is known to be `0x20` to `0x7E`, converting to `&str` cannot fail. Handle the `Result` anyway.
</details>

### Pitfalls

- Testing for too long only after finding no LF at EOF.
- Closing straight after `query too long` while the client is still sending: the message is lost to a reset. Drain here too.

### Go further

Feed your parser random bytes in a loop and check that it never panics. Then look at [`cargo-fuzz`](https://rust-fuzz.github.io/book/cargo-fuzz.html).

## Stage 8: Match real names (`search`)

### Goal

`fingr query liddell` finds both Liddells (**R19**).

### Concepts

- RFC 1288 [section 2.5.3](https://www.rfc-editor.org/rfc/rfc1288#section-2.5.3) says names must be searchable by login **and** by the system's idea of the user's name.
- **Whole words only.** A substring search would let someone list your users by trying one letter at a time.

### Steps

1. Try the query as a login first, ignoring case.
2. Otherwise search the words of every name.
3. Join several reports with one empty line.
4. Unit test: a login that is also another user's surname.

### Check

`fingr query LIDDELL` prints two reports with an empty line between them. Run the harness with `--stage search`.

### Hints

<details>
<summary>Hint 1</summary>

[`str::eq_ignore_ascii_case`](https://doc.rust-lang.org/std/primitive.str.html#method.eq_ignore_ascii_case) compares without allocating.
</details>

<details>
<summary>Hint 2</summary>

A login is lowercase. What should happen to the query text before you build a `Login` from it?
</details>

### Pitfalls

- Printing `no such user` with the lowercased name. The spec wants it as sent.

### Go further

Support names with non-ASCII letters. What can a query, which is ASCII, match against `Zoë`?

## Stage 9: Plans, projects and hostile files (`files`)

### Goal

Reports show `Project:` and `Plan:`, safely (**R20** to **R22**).

### Concepts

- The plan file is why people used Finger: the first status update.
- **Sanitize on output too.** You wrote a client filter, but your server does not know who is asking; `nc` has no filter. A user's file is input to your server.
- **The profile is input too.** A TOML string may contain `\u001b` or `\r\n`, which would forge lines in your report.

### Steps

1. Read `project` and `plan` with the helper from stage 5, at most 4096 bytes each.
2. Reuse the UTF-8 rule from `text.rs` for **every** value that comes from a user's files. Decide in one place, so that no field is forgotten.
3. Split the plan into lines and send each with CRLF.

### Check

```bash
printf 'Back on Monday.\nFeed the cat.\n' > people/alice/plan
```

`fingr query alice` now ends with:

```text
Plan:
Back on Monday.
Feed the cat.
```

Then try the attack:

```bash
ln -s /etc/hosts people/bob/plan
```

`fingr query bob` must still say `No Plan.`. Remove the link afterwards with `rm people/bob/plan`. Run the harness with `--stage files`.

### Hints

<details>
<summary>Hint 1</summary>

Reading stops at 4096 bytes, which may be in the middle of a character. Your filter already has an answer for that.
</details>

<details>
<summary>Hint 2</summary>

[`slice::strip_suffix`](https://doc.rust-lang.org/std/primitive.slice.html#method.strip_suffix) handles the final LF and the CR before each one.
</details>

### Pitfalls

- Filtering the plan before splitting it, which turns every newline into `?`.
- `read_to_end` on the plan followed by truncation: a huge file is then held in memory first.

### Go further

Add a `fingr plan --users DIR LOGIN` command that prints what the server would send.

## Stage 10: Control what is disclosed (`policy`)

### Goal

The administrator decides what strangers learn (**R23**).

### Concepts

Finger gave away login names, office numbers and whether someone was at their desk: everything an attacker needs to pretend to be a colleague. That is why most of the Internet turned it off. RFC 1288 [section 3.2](https://www.rfc-editor.org/rfc/rfc1288#section-3.2) asks for switches, and you should be able to say what each one protects.

### Steps

1. Add `--list`, `--ambiguous`, `--plans` (each `true` or `false`) and `--hide` (comma-separated).
2. Group them in one settings type that the report functions take.
3. Let `clap` reject unknown field names. Look at [`ValueEnum`](https://docs.rs/clap/latest/clap/trait.ValueEnum.html) and `value_delimiter`.

### Check

```console
$ fingr serve --users people --list false     # one terminal
$ fingr query                                  # another
Finger online user list denied
```

Run the harness with `--stage policy`.

### Hints

<details>
<summary>Hint 1</summary>

A `bool` field in `clap`'s derive is a flag without a value. To take `true` or `false`, look at `action = ArgAction::Set`.
</details>

### Pitfalls

- Refusing the long list (`/W`) less firmly than the short one.
- Reading a plan and then not showing it, when `--plans false` says not to read it.

### Go further

With `--ambiguous false`, what can a stranger still learn by guessing names? Add a delay or a rate limit per address.

## Stage 11: Serve many clients, within limits (`concurrency`)

### Goal

A slow client delays nobody, and no number of clients exhausts your server (**R24**, **R25**).

### Concepts

As in tutorial 03: a thread per connection, an [`Arc`](https://doc.rust-lang.org/std/sync/struct.Arc.html) for what they share, a count of open connections, and a guard whose [`Drop`](https://doc.rust-lang.org/std/ops/trait.Drop.html) gives the place back on every path.

### Steps

1. Spawn with [`thread::Builder`](https://doc.rust-lang.org/std/thread/struct.Builder.html), which returns an error instead of panicking.
2. Count open connections with an [`AtomicUsize`](https://doc.rust-lang.org/std/sync/atomic/struct.AtomicUsize.html), raised by the accept loop.
3. Add `--max-connections`. At the limit, drop the new stream and log it.
4. Check again that your query deadline is for the whole line: a client dripping bytes must not hold a place.

### Check

```bash
(printf 'ali'; sleep 8) | nc 127.0.0.1 7979
```

While that waits, `fingr query bob` in another terminal answers at once. Run the harness with `--stage concurrency`.

### Hints

<details>
<summary>Hint 1</summary>

Create the guard in the accept loop and **move** it into the thread.
</details>

### Pitfalls

- Lowering the count with a plain statement at the end of the thread.

### Go further

Write an integration test in `tests/` that binds port 0, holds one connection open and queries on another.

## Stage 12: Configuration file and environment (`config`)

### Goal

Every setting comes from a flag, the environment, the file or a default, in that order (**R28**).

### Concepts

The pattern from tutorial 03: clap arguments are `Option<T>` with `env` attached and **no** clap default; a `serde` struct mirrors the file with [`deny_unknown_fields`](https://serde.rs/container-attrs.html#deny_unknown_fields) on every level; one pure function merges them.

### Steps

1. Attach the environment variables.
2. Define the file structure in `config.rs`.
3. Write the merge, and unit test it.
4. Apply the same ranges and allowed names to file values as to flags, and name the key in the message.
5. All configuration problems are exit status 2.

### Check

```bash
printf '[server]\nusers = "people"\nlist = false\n' > fingr.toml
```

```console
$ fingr check --config fingr.toml
users: 2
```

Run the harness with `--stage config`.

### Hints

<details>
<summary>Hint 1</summary>

[`Option::or`](https://doc.rust-lang.org/std/option/enum.Option.html#method.or) then [`unwrap_or`](https://doc.rust-lang.org/std/option/enum.Option.html#method.unwrap_or) reads like the precedence rule.
</details>

<details>
<summary>Hint 2</summary>

`serde` can deserialize your `--hide` enum too. Look at [`rename_all`](https://serde.rs/container-attrs.html#rename_all), and check that the names match the command line's.
</details>

### Pitfalls

- An empty `hide` list in the file is not the same as no `hide` key, though here both hide nothing. A list from a flag **replaces** the file's.
- Printing only the outer error. With `anyhow`, `{:#}` shows the causes.

### Go further

Add `serve --print-config`, showing each setting and where it came from.

## Stage 13: Stop cleanly on Ctrl-C (`shutdown`)

### Goal

Ctrl-C stops new connections, lets open ones finish, and exits with status 0 (**R29**).

### Concepts

The accept loop has to notice a shared [`AtomicBool`](https://doc.rust-lang.org/std/sync/atomic/struct.AtomicBool.html) while it would otherwise be blocked, and `main` must not return while connections are open. You solved both in tutorials 01 and 03: a [non-blocking listener](https://doc.rust-lang.org/std/net/struct.TcpListener.html#method.set_nonblocking), or waking `accept` by connecting to yourself.

### Steps

1. Install the handler in `main`, for `serve` only, and pass the flag to the library.
2. End the accept loop, close the listener, then wait for the open connections.
3. Every connection has a deadline, so the wait is bounded.

### Check

Start the server, send a query, press Ctrl-C, then:

```console
$ echo $?
0
```

Run the whole suite by leaving out `--stage`.

### Hints

<details>
<summary>Hint 1</summary>

With a non-blocking listener, the accepted stream inherits non-blocking mode on some systems. Set it back explicitly, or your timeouts will misbehave.
</details>

### Pitfalls

- [`std::process::exit`](https://doc.rust-lang.org/std/process/fn.exit.html) in the handler cuts off answers in flight.

### Go further

Make a second Ctrl-C exit at once.

## Finishing

Go through the [acceptance criteria](SPEC.md#acceptance-criteria):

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

Your system has a `finger` client of its own. It only talks to port 79, which you can use by running `fingr serve --port 79` with the rights that requires on your system. Do this only on your own machine, and keep the address at `127.0.0.1` where your system allows it.
