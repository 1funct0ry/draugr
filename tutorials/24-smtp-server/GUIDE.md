# 24. SMTP server: guide

Fourteen stages. Stages 1 to 4 build a line server that many clients can use, stages 5 to 7 build the mail transaction, stages 8 to 12 store mail and defend it, and stages 13 and 14 make it something you could leave running. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R9** refer to it.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new postbox
```

```bash
cd postbox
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
| [`thiserror`](https://docs.rs/thiserror) | Error types for your library |
| [`anyhow`](https://docs.rs/anyhow) | Adding context to errors in the binary |
| [`log`](https://docs.rs/log), [`env_logger`](https://docs.rs/env_logger) | Diagnostics on stderr |
| [`jiff`](https://docs.rs/jiff) | The date in the `Received` line (stage 9) |
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | The configuration file (stage 14) |
| [`ctrlc`](https://docs.rs/ctrlc) | Running your code on Ctrl-C (stage 13) |

There is no SMTP crate, no mail parsing crate and no async runtime. Those are what you are writing.

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs       parse arguments, set up logging, call the library, choose the exit code
  lib.rs        declares the modules
  config.rs     settings, the configuration file and precedence
  server.rs     listening, accepting, counting and shutting down
  lines.rs      reading bounded CRLF lines with a deadline
  command.rs    turning a line into a command
  address.rs    paths, domains and mailbox names
  session.rs    the state of one conversation
  data.rs       receiving a message
  spool.rs      storing, listing and reading messages
  message.rs    header fields
```

Keep the package name `postbox`, so that log lines read as in the spec.

To run the harness, stay in the Draugr repository and point it at your binary:

```bash
cargo run -p draugr-harness -- 24 --bin /path/to/postbox/target/debug/postbox --stage greet
```

`--stage` runs every stage up to and including the one named, so earlier work stays checked. Run `cargo build` in your project first.

Run these in your project as you go, not only at the end:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

To talk to your server by hand, use `nc -c 127.0.0.1 2525` on macOS or `nc -C 127.0.0.1 2525` on Linux. The flag makes `nc` send CRLF when you press Enter. Without it your server will wait forever for a line that never ends, which is correct.

## Stage 1: Listen, greet, say goodbye (`greet`)

### Goal

`postbox serve` creates the spool folder, listens, greets each connection and answers `QUIT` (**R1** to **R3**). One client at a time is enough for now.

### Concepts

- **The server speaks first.** In many protocols you have built, the server waits. Here the client waits for `220`.
- **Reply codes** are for programs, the text after them is for people. See [Replies](SPEC.md#replies).
- **Fail at startup.** A spool that cannot be written should stop the server before it promises anything to anyone.

### Steps

1. Define the command line with `clap`'s derive API, with the three subcommands `serve`, `list` and `show`. The last two may say "not yet". For `serve`, you need `--host`, `--port`, `--hostname`, `--domain` and `--spool` now. `--domain` is only stored until stage 6, but the harness passes it from the start.
2. Create the spool and its `tmp` folder. Then bind, and log the address you actually got.
3. For each connection: send the greeting, read lines, answer `QUIT`, close. Read with [`BufRead`](https://doc.rust-lang.org/std/io/trait.BufRead.html) if you like; you will replace it in stage 2.
4. A client that fails must never take the server down. Decide where each error stops.
5. Exit with status 1 for a runtime failure and 2 for a usage error.

### Check

```console
$ postbox serve --hostname mail.example.com
[2026-12-26T09:00:00Z INFO  postbox::server] listening on 127.0.0.1:2525
```

```console
$ printf 'QUIT\r\n' | nc 127.0.0.1 2525
220 mail.example.com ESMTP postbox
221 mail.example.com Closing connection
```

Run the harness with `--stage greet`.

### Hints

<details>
<summary>Hint 1</summary>

[`std::fs::create_dir_all`](https://doc.rust-lang.org/std/fs/fn.create_dir_all.html) succeeds if the folder is already there, and fails if a file is in the way.
</details>

<details>
<summary>Hint 2</summary>

Write each reply with one `write_all` call. Building it up with several small writes to a socket is slow, and can be seen by the client in pieces.
</details>

### Pitfalls

- Using `println!` for logs. Standard output belongs to `list` and `show`.
- Ending replies with `\n` only.

### Go further

Read [RFC 5321 section 3.1](https://www.rfc-editor.org/rfc/rfc5321#section-3.1) on the `554` greeting. When would a server use it?

## Stage 2: Read command lines of any shape (`lines`)

### Goal

Lines are read correctly however they arrive, have a length limit, and unknown commands get an answer. `NOOP` works (**R5**, **R6** for unknown commands, **R17** for command lines).

### Concepts

- **Only CRLF ends a line.** A lone LF is an ordinary byte, and a forbidden one. This matters far more than it looks: see [smuggling](SPEC.md#bare-cr-and-lf-and-smtp-smuggling).
- **Bounded reading.** `read_until` and `read_line` grow their buffer for as long as the peer keeps sending. A stranger must never decide how much memory you use. After a line that is too long, you still have to find its end, or you will read its tail as a new command.
- **Bytes, not text.** The network gives you bytes. Turn them into `str` only after checking them.

### Steps

1. Write your own line reader in `lines.rs`. It should give back one of: a line, "a line that was too long", or "the peer has gone". The limit is a parameter, because data lines in stage 7 have another one. A shape to aim at:

   ```rust,ignore
   pub enum Line<'a> { Complete(&'a [u8]), TooLong, Closed }

   pub struct LineReader<R> { /* your buffer and position */ }

   impl<R: std::io::Read> LineReader<R> {
       pub fn next_line(&mut self, limit: usize) -> std::io::Result<Line<'_>> {
           todo!()
       }
   }
   ```

2. Unit test it before you wire it in. `R: Read` means a test can feed it a slice, or your own type that hands out one byte per call.
3. In `command.rs`, turn a line into a verb and an argument. Check for forbidden bytes first.
4. Answer `NOOP`, `QUIT` and everything else. An over-long line gets one `500`, and only one.

### Check

```console
$ printf 'noop\r\nTURN\r\nNOOP\nNOOP\r\nQUIT\r\n' | nc 127.0.0.1 2525
220 localhost ESMTP postbox
250 OK
500 Command not recognized
500 Command not recognized
221 localhost Closing connection
```

The third command is `NOOP\nNOOP`: one line with a forbidden byte in it. Run the harness with `--stage lines`.

### Hints

<details>
<summary>Hint 1</summary>

The CR may arrive in one read and the LF in the next. Searching each new chunk on its own will miss that.
</details>

<details>
<summary>Hint 2</summary>

One read may hold many lines. Whatever follows the line you return must still be there on the next call. That is also all that [pipelining](SPEC.md#pipelining) asks of you here.
</details>

<details>
<summary>Hint 3</summary>

While throwing away a long line, keep just enough to notice a CRLF that straddles two reads: one byte.
</details>

### Pitfalls

- Counting the limit without the CRLF. 512 includes it.
- Treating `Ok(0)` from `read` as "nothing yet". It means the peer has closed.
- Retrying nothing on [`ErrorKind::Interrupted`](https://doc.rust-lang.org/std/io/enum.ErrorKind.html#variant.Interrupted).

### Go further

`BufRead::skip_until` and `Read::take` can do parts of this. Would they give you the CRLF rule?

## Stage 3: Hello, and the small commands (`hello`)

### Goal

`EHLO` and `HELO` are answered, and so are `RSET`, `VRFY`, `HELP` and `EXPN` (**R4**, **R6**).

### Concepts

- **Extensions.** `EHLO` is how SMTP grew without breaking old clients: the server lists what else it can do. See [RFC 5321 section 2.2](https://www.rfc-editor.org/rfc/rfc5321#section-2.2).
- **Multi-line replies** use `250-` for every line but the last.
- **Header injection.** The name from `EHLO` will later be written into the message. Decide what may be in it *now*.
- **`VRFY` is a harvesting tool** if it answers honestly. `252` is the polite way to say nothing.

### Steps

1. Make your commands an `enum`, so that the compiler makes you handle each one. Parsing returns a command or the reply that says why not.
2. Make your replies values too, rather than strings scattered through the code. A list of every one is in [Commands and replies](SPEC.md#commands-and-replies).
3. Add `--max-size`, because the `SIZE` line needs it.
4. Store the client's name and whether it used `EHLO`. You need both in stage 9.

### Check

```console
$ printf 'EHLO laptop\r\nVRFY alice\r\nQUIT\r\n' | nc 127.0.0.1 2525
220 localhost ESMTP postbox
250-localhost
250-SIZE 10485760
250-8BITMIME
250-PIPELINING
250 HELP
252 Cannot verify user, will accept message
221 localhost Closing connection
```

Run the harness with `--stage hello`.

### Hints

<details>
<summary>Hint 1</summary>

Implement [`Display`](https://doc.rust-lang.org/std/fmt/trait.Display.html) for your reply type and write the code, the text and the CRLF in one place.
</details>

<details>
<summary>Hint 2</summary>

[`str::split_once`](https://doc.rust-lang.org/std/primitive.str.html#method.split_once) separates the verb from the rest; [`eq_ignore_ascii_case`](https://doc.rust-lang.org/std/primitive.str.html#method.eq_ignore_ascii_case) compares verbs without allocating.
</details>

### Pitfalls

- Sending the extension list to `HELO`. A server MUST NOT.
- Changing state when `EHLO` is refused.

## Stage 4: Many clients, but not too many (`clients`)

### Goal

Each connection has its own thread, and at most `--max-clients` of them run at once (**R7**, **R21**).

### Concepts

- **A place that gives itself back.** A counter that you increase on accept must decrease on *every* way out, including a panic. A value with a [`Drop`](https://doc.rust-lang.org/std/ops/trait.Drop.html) implementation does that for you.
- **Refuse loudly.** `421` tells the client to try later. Silently not accepting leaves it guessing.

### Steps

1. Spawn a thread per connection. Keep the session logic in `session.rs`, knowing nothing about threads.
2. Count the open sessions. Over the limit, send `421` and close, without starting a session.
3. Log each connection and its end, with the peer's address.

### Check

With `--max-clients 1`, open `nc -c 127.0.0.1 2525` in one terminal and leave it. In another:

```console
$ nc 127.0.0.1 2525
421 localhost Too many connections
```

Run the harness with `--stage clients`.

### Hints

<details>
<summary>Hint 1</summary>

An [`Arc`](https://doc.rust-lang.org/std/sync/struct.Arc.html) holding an [`AtomicUsize`](https://doc.rust-lang.org/std/sync/atomic/struct.AtomicUsize.html), or a `Mutex` around a set of sessions. You will want the set in stage 13.
</details>

<details>
<summary>Hint 2</summary>

Move the guard into the thread. When the thread ends, however it ends, the guard is dropped.
</details>

### Pitfalls

- Checking the count in one step and increasing it in another, with other threads in between.
- Using [`thread::spawn`](https://doc.rust-lang.org/std/thread/fn.spawn.html), which panics if the system is out of threads. [`thread::Builder`](https://doc.rust-lang.org/std/thread/struct.Builder.html) returns an error instead.

## Stage 5: Who is it from? (`envelope`)

### Goal

`MAIL` starts a transaction, with its address and parameters checked, and only at the right time (**R8**, and part of **R10**).

### Concepts

- **The envelope is not the header.** See [Overview](SPEC.md#overview).
- **A state machine in the types.** "A sender, and a list of recipients" exists only during a transaction. If your session holds `Option<Transaction>`, a recipient without a sender cannot even be written down.
- **Parsing with a grammar.** `split('>')` breaks on `<"a>b"@x>`. Write small functions that each consume one rule of the [grammar](SPEC.md#addresses) and return what is left.

### Steps

1. In `address.rs`, parse a path: brackets, an optional source route, a local part (dot-string or quoted), `@`, a domain or address literal. Enforce the three length limits.
2. A shape to aim at:

   ```rust,ignore
   pub struct Mailbox { pub local: String /* unquoted */, pub domain: String /* ... */ }

   /// Parses a path at the start of `text`; returns it and what follows.
   pub fn parse_path(text: &str) -> Result<(Path, &str), AddressError> {
       todo!()
   }
   ```

3. Table-test it with every `MAIL` line in the harness and the spec, good and bad.
4. Parse the parameters. Then check the state: the state is checked **before** the arguments.
5. Make `RSET`, `EHLO` and `HELO` drop the transaction.

### Check

```console
$ printf 'MAIL FROM:<bob@example.org>\r\nEHLO x\r\nMAIL FROM: <bob@example.org>\r\nMAIL FROM:<bob@example.org> SIZE=100\r\nQUIT\r\n' | nc 127.0.0.1 2525
220 localhost ESMTP postbox
503 Bad sequence of commands
250-localhost
250-SIZE 10485760
250-8BITMIME
250-PIPELINING
250 HELP
501 Syntax error in parameters
250 OK
221 localhost Closing connection
```

Run the harness with `--stage envelope`.

### Hints

<details>
<summary>Hint 1</summary>

[`str::strip_prefix`](https://doc.rust-lang.org/std/primitive.str.html#method.strip_prefix) is exact about case. For `FROM:`, compare the first five bytes ignoring case, and use [`str::get`](https://doc.rust-lang.org/std/primitive.str.html#method.get) so that a short line cannot panic.
</details>

<details>
<summary>Hint 2</summary>

In a quoted string, a backslash makes the next character ordinary. Walk the characters with [`char_indices`](https://doc.rust-lang.org/std/primitive.str.html#method.char_indices).
</details>

<details>
<summary>Hint 3</summary>

A `SIZE` of twenty nines does not fit in a `u64`. It is still "too big", not "bad syntax".
</details>

### Pitfalls

- Keeping the old recipients when a new transaction starts. Mail then goes to the wrong people.
- Slicing a `str` at a byte offset you have not checked.

## Stage 6: Who is it for? (`recipients`)

### Goal

`RCPT` accepts local mailboxes only, up to a limit, and `DATA` is refused when there is no one to send to (**R9**, **R10**, **R11**).

### Concepts

- **Open relays.** Read [`RCPT`](SPEC.md#rcpt). The domain check is the most important line in the program.
- **Allow, do not block.** A [mailbox name](SPEC.md#mailbox-names) will become a folder name. Say which bytes are allowed, rather than listing the dangerous ones.
- **postmaster** is the one address every mail server must accept, so that people can report problems with it.

### Steps

1. Add `--user` and `--max-recipients`, and put `--domain` to work.
2. Make a type for a valid mailbox name plus domain, with a constructor as the only way to get one. The spool in stage 8 should accept nothing else.
3. Apply the checks in the order the spec gives.
4. Make `DATA` answer `503` or `554` in the states where it must. With a recipient, it may answer `502` until stage 7.

### Check

```console
$ printf 'EHLO x\r\nMAIL FROM:<>\r\nDATA\r\nRCPT TO:<a@elsewhere.org>\r\nRCPT TO:<Postmaster>\r\nQUIT\r\n' | nc 127.0.0.1 2525
220 localhost ESMTP postbox
250-localhost
250-SIZE 10485760
250-8BITMIME
250-PIPELINING
250 HELP
250 OK
554 No valid recipients
550 Relaying denied
250 OK
221 localhost Closing connection
```

Run the harness with `--stage recipients`.

### Hints

<details>
<summary>Hint 1</summary>

[`TryFrom`](https://doc.rust-lang.org/std/convert/trait.TryFrom.html) or `FromStr` on a type with private fields gives you "cannot be built wrong".
</details>

<details>
<summary>Hint 2</summary>

`--user` and `--domain` may be repeated, and their environment variables hold commas. See clap's [`value_delimiter`](https://docs.rs/clap/latest/clap/struct.Arg.html#method.value_delimiter).
</details>

### Pitfalls

- Comparing domains with `==` before lowercasing both.
- Checking the local part before unquoting it: `<"../x"@example.com>` is a valid path and a very bad folder name.

## Stage 7: Read the message (`data`)

### Goal

`DATA` answers `354`, reads up to the final dot and answers `250`. Nothing is stored yet (**R12**).

### Concepts

- **Dot-stuffing.** Work through the [table](SPEC.md#dot-stuffing). You met it from the reading side if you built a POP3 or DICT client.
- **The terminator is a line, not a string.** Searching the raw bytes for `\r\n.\r\n` misses a message that is only a dot, and needs care across reads. Your line reader already solves both.

### Steps

1. In `data.rs`, write a function that takes your line reader and collects a message. It uses the 1000 byte limit, plus one for a stuffed dot.
2. Return a value that says what happened: a message, or why it is refused. A client that vanishes is neither.
3. After the reply, the transaction is over.

### Check

```console
$ printf 'EHLO x\r\nMAIL FROM:<>\r\nRCPT TO:<postmaster>\r\nDATA\r\n..\r\n.\r\nDATA\r\nQUIT\r\n' | nc 127.0.0.1 2525
220 localhost ESMTP postbox
250-localhost
250-SIZE 10485760
250-8BITMIME
250-PIPELINING
250 HELP
250 OK
250 OK
354 End data with <CRLF>.<CRLF>
250 OK: message delivered
503 Bad sequence of commands
221 localhost Closing connection
```

Run the harness with `--stage data`.

### Hints

<details>
<summary>Hint 1</summary>

[`strip_prefix`](https://doc.rust-lang.org/std/primitive.slice.html#method.strip_prefix) works on byte slices too.
</details>

<details>
<summary>Hint 2</summary>

The message is `Vec<u8>`, never `String`. Its bytes need not be UTF-8.
</details>

### Pitfalls

- Losing the CRLF of the last line, or adding one.
- Starting a new line reader for `DATA`. The bytes the old one already read, perhaps the whole message, are lost.

## Stage 8: Put it in the spool (`spool`)

### Goal

Each recipient gets a numbered file, written so that a half-written message is never seen (**R13**, **R23**).

### Concepts

- **`250` is a promise.** After it, the client deletes its copy. If your machine loses power one second later, the message must still be there. [`File::sync_all`](https://doc.rust-lang.org/std/fs/struct.File.html#method.sync_all) asks the system to put data on disk; closing a file does not.
- **Write elsewhere, then publish.** Write the whole file in `tmp/`, and only then make it appear under its final name, in one step the system cannot do half of.
- **Claiming a name.** "Look for the highest number, then write the next one" has a gap in it: another thread can take that number in between. You need a step that *fails* if the name is taken, so you can try the following one. Compare what [`std::fs::rename`](https://doc.rust-lang.org/std/fs/fn.rename.html) and [`std::fs::hard_link`](https://doc.rust-lang.org/std/fs/fn.hard_link.html) do when the target exists.

### Steps

1. In `spool.rs`, define a `Spool` that owns the folder path, with one method that delivers a message to a set of mailboxes and returns your error type.
2. Give each temporary file a name no other thread or process can be using.
3. Deliver once to each different mailbox, however often it was named.
4. Remove the temporary file on every path, success or not.
5. On failure, reply `451` and log the cause. Stage 12 finishes this.

### Check

With the server running with `--domain example.com`, send a message:

```console
$ printf 'Subject: hi\n\nFirst!\n' | curl -s --crlf smtp://127.0.0.1:2525/laptop --mail-from bob@example.org --mail-rcpt alice@example.com -T -
```

```console
$ ls spool/alice@example.com spool/tmp
spool/alice@example.com:
1.eml

spool/tmp:
```

Run the harness with `--stage spool`.

### Hints

<details>
<summary>Hint 1</summary>

A process id and a counter in an [`AtomicU64`](https://doc.rust-lang.org/std/sync/atomic/struct.AtomicU64.html) make a unique name. [`File::create_new`](https://doc.rust-lang.org/std/fs/struct.File.html#method.create_new) fails if you are wrong.
</details>

<details>
<summary>Hint 2</summary>

A file's name in a folder is a *link* to its contents. Adding a second link and removing the first moves it, and adding a link never replaces one.
</details>

<details>
<summary>Hint 3</summary>

On Unix you can open a folder with `File::open` and call `sync_all` on it too, so that the new name itself is on disk.
</details>

### Pitfalls

- `rename` on Unix replaces the target without a word. That is a lost message.
- Creating `tmp` files on another disk. Links only work within one file system, which is why `tmp/` is inside the spool.

### Go further

A crash can leave files in `tmp/`. When is it safe to delete them at startup, if two servers might share a spool?

## Stage 9: Trace lines and `show` (`show`)

### Goal

Stored messages begin with `Return-Path` and `Received`, and `postbox show` prints them (**R14**, **R25**).

### Concepts

- **Trace fields** are how you find out, later, which way a message came. Only the server knows the client's real address.
- **Folding.** A long header field continues on lines that start with a space or tab. See [The message](SPEC.md#the-message).
- **Dates** in mail have their own format, in [RFC 5322 section 3.3](https://www.rfc-editor.org/rfc/rfc5322#section-3.3). `jiff` can print it (RFC 2822 is the older edition of RFC 5322): look at [`jiff::fmt::rfc2822`](https://docs.rs/jiff/latest/jiff/fmt/rfc2822/index.html). jiff 1.0 renamed `Zoned` to `ZonedDateTime`, so older examples on the web may not compile.

### Steps

1. Build the two fields from the envelope, the client's name, its address and the time, and store them ahead of the message.
2. Add `show` with `--original`. Parse `MAILBOX` with the same type as `RCPT` uses.
3. To skip a field you need to know where it ends. Put that in `message.rs`; `list` needs it too.

### Check

```console
$ postbox show alice@example.com 1
Return-Path: <bob@example.org>
Received: from laptop ([127.0.0.1])
	by localhost with ESMTP; Sat, 26 Dec 2026 09:00:00 +0000
Subject: hi

First!
```

Your date and zone will differ. `laptop` is the name `curl` took from the end of the URL. Run the harness with `--stage show`.

### Hints

<details>
<summary>Hint 1</summary>

[`IpAddr`](https://doc.rust-lang.org/std/net/enum.IpAddr.html) tells you whether it is IPv4 or IPv6.
</details>

<details>
<summary>Hint 2</summary>

Write to standard output with [`write_all`](https://doc.rust-lang.org/std/io/trait.Write.html#method.write_all) on a locked handle. `println!` cannot print bytes that are not UTF-8.
</details>

### Pitfalls

- A closed pipe (`postbox show ... | head -1`) must not panic.

## Stage 10: Refuse what must be refused (`strict`)

### Goal

Bare CR and LF, long lines, oversized messages and mail loops are all refused, and the session goes on (**R16** to **R19**).

### Concepts

- **Read to the end first.** The client is still sending. If you reply early, the rest of its message arrives as commands, which is exactly the smuggling you are preventing.
- **Refuse, do not repair.** Turning a bare LF into CRLF makes a message that nobody sent.
- **Stop storing, keep reading.** Once a message is refused, the bytes after that point have no use. A client can send gigabytes; your memory must not notice.
- **Loops.** Two servers that forward to each other add a `Received` line on every hop. Counting them ends it ([RFC 5321 section 6.3](https://www.rfc-editor.org/rfc/rfc5321#section-6.3)).

### Steps

1. While reading, note each kind of fault. After the final dot, reply with the first in the [order](SPEC.md#data) the spec gives.
2. Count the size after unstuffing, and drop what you have collected as soon as it is over.
3. Count `Received` fields in the header section only.

### Check

```console
$ printf 'EHLO x\r\nMAIL FROM:<>\r\nRCPT TO:<postmaster>\r\nDATA\r\nhello\n.\nMAIL FROM:<m@x.org>\r\n.\r\nQUIT\r\n' | nc 127.0.0.1 2525
220 localhost ESMTP postbox
250-localhost
250-SIZE 10485760
250-8BITMIME
250-PIPELINING
250 HELP
250 OK
250 OK
354 End data with <CRLF>.<CRLF>
554 Bare CR or LF in message
221 localhost Closing connection
```

Run the harness with `--stage strict`.

### Hints

<details>
<summary>Hint 1</summary>

A line from your reader has no ending CRLF. So any CR or LF left in it is a bare one.
</details>

<details>
<summary>Hint 2</summary>

A too-long line is already thrown away by your reader. You only have to remember that it happened.
</details>

### Pitfalls

- Testing the size only after collecting everything.
- Counting `Received` in the body, or missing `received` in another case.

### Go further

Read about the 2023 SMTP smuggling disclosure, and work out which pair of server behaviors it needed.

## Stage 11: List the spool (`list`)

### Goal

`postbox list` prints a tab-separated line for each message (**R24**).

### Concepts

- **Unfolding** is the reverse of folding: remove the CRLF, keep the space.
- **Terminal injection.** A subject is chosen by a stranger. Printed raw, it can move your cursor, clear your screen or worse. Escape at the moment of output.
- **Machine-readable output.** One record per line and tabs between fields means `cut`, `sort` and `awk` work on it.

### Steps

1. In `message.rs`, find a header field by name and return its unfolded value. Work on bytes.
2. In `spool.rs`, list the mailboxes and their numbers. Skip everything that does not look like yours.
3. Sort as the spec says, and print.
4. You do not need to read a whole large message to see its header. You do need its size.

### Check

```console
$ postbox list
alice@example.com	1	23	<bob@example.org>	hi
```

Run the harness with `--stage list`.

### Hints

<details>
<summary>Hint 1</summary>

[`str::parse::<u64>`](https://doc.rust-lang.org/std/primitive.str.html#method.parse) on the file stem, then sort by the number, not the name.
</details>

<details>
<summary>Hint 2</summary>

[`char::is_control`](https://doc.rust-lang.org/std/primitive.char.html#method.is_control) and [`String::from_utf8_lossy`](https://doc.rust-lang.org/std/string/struct.String.html#method.from_utf8_lossy).
</details>

<details>
<summary>Hint 3</summary>

[`Metadata::len`](https://doc.rust-lang.org/std/fs/struct.Metadata.html#method.len) is the size of the whole file. What do you have to subtract?
</details>

### Pitfalls

- [`read_dir`](https://doc.rust-lang.org/std/fs/fn.read_dir.html) returns entries in no particular order.

## Stage 12: All or nothing (`deliver`)

### Goal

Many sessions can deliver to one mailbox at once, and a message that cannot reach every recipient reaches none (**R15**).

### Concepts

- **Partial failure.** SMTP has one reply for all recipients. If you say `451` but two of three got the message, the client sends it again and they get it twice.
- **Undo.** Keep note of what you have published, so that you can take it back.

### Steps

1. If anything fails part way, remove what this delivery already published.
2. Check your numbering under load: the harness delivers from three connections at once.
3. Test the spool on its own, in a temporary folder, with a file standing where a mailbox folder should be.

### Check

```bash
touch spool/carol@example.com
```

```console
$ printf 'x\n' | curl -sS --crlf smtp://127.0.0.1:2525/laptop --mail-from bob@example.org --mail-rcpt alice@example.com --mail-rcpt carol@example.com -T -
curl: (8) Weird server reply
```

`postbox list` shows nothing new for alice. The exact wording of `curl`'s complaint depends on its version; add `-v` to see your `451`. Run the harness with `--stage deliver`.

### Hints

<details>
<summary>Hint 1</summary>

The delivery function can keep a `Vec` of the paths it created, and walk it when a later step returns an error.
</details>

### Pitfalls

- Using `?` in the middle of the loop, which returns before you have cleaned up.

### Go further

A crash between two recipients still leaves one with the message. How do real mail servers use a queue to close that gap?

## Stage 13: Timeouts and Ctrl-C (`shutdown`)

### Goal

A client that does not finish a line in time is dropped, and Ctrl-C tells everyone before the server exits (**R20**, **R22**).

### Concepts

- **A read timeout is not a deadline.** [`set_read_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.set_read_timeout) limits one `read`. A client sending a byte every few seconds satisfies it forever. A deadline is a fixed [`Instant`](https://doc.rust-lang.org/std/time/struct.Instant.html): before each read, give it only the time that is left.
- **Waking a blocked thread.** A thread waiting in `read` cannot check a flag. Either it wakes often and looks, or someone else calls [`shutdown`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.shutdown) on its socket, or both.
- **Finish what you promised.** A delivery that has begun should complete and be acknowledged. Think about where each session checks the flag.

### Steps

1. Add `--timeout`. Give your line reader a deadline for each line, and apply a write timeout too.
2. On timeout, send `421` and close.
3. Set up [`ctrlc`](https://docs.rs/ctrlc) to set a flag and wake everything, including the accept loop.
4. Make each session send `421 ... Service shutting down`, and wait for them all before exiting, but not forever.

### Check

```console
$ postbox serve --timeout 2
```

```console
$ nc 127.0.0.1 2525
220 localhost ESMTP postbox
421 localhost Timeout, closing connection
```

Then start it again without `--timeout`, connect with `nc`, and press Ctrl-C in the server's terminal:

```console
$ nc 127.0.0.1 2525
220 localhost ESMTP postbox
421 localhost Service shutting down
```

Run the harness with `--stage shutdown`.

### Hints

<details>
<summary>Hint 1</summary>

`set_read_timeout(Some(Duration::ZERO))` is an error. Treat "no time left" separately.
</details>

<details>
<summary>Hint 2</summary>

A blocked `accept` can be woken by connecting to your own listener. `shutdown(Shutdown::Read)` makes a blocked `read` return, and leaves you able to write.
</details>

<details>
<summary>Hint 3</summary>

A timed out read reports `WouldBlock` on some systems and `TimedOut` on others. Handle both.
</details>

### Pitfalls

- A session that was woken sees the end of the stream. Check the flag before deciding that the client hung up.
- Holding a lock while writing to a client.

## Stage 14: A configuration file (`config`)

### Goal

Settings come from flags, the environment, a TOML file and defaults, in that order, and bad ones are refused (**R26**).

### Concepts

- **Merge, then validate.** Collect each source as a struct of `Option`s, merge them, and check the result once.
- **Strict files.** A misspelled key that is silently ignored is a setting that the user believes is on.

### Steps

1. Describe the file with `serde`, refusing unknown keys.
2. Let `clap` give you `Option`s: it must not fill in defaults.
3. Merge the three, apply defaults and check every limit, whatever its source.
4. Use the same loading for `list` and `show`.
5. Return exit status 2 for anything wrong.

### Check

```console
$ postbox serve --max-size 100; echo $?
error: max_size must be between 65536 and 104857600
2
```

The wording is yours. Run the harness without `--stage`: everything should pass.

### Hints

<details>
<summary>Hint 1</summary>

[`#[serde(deny_unknown_fields)]`](https://serde.rs/container-attrs.html#deny_unknown_fields) does what it says.
</details>

<details>
<summary>Hint 2</summary>

[`Option::or`](https://doc.rust-lang.org/std/option/enum.Option.html#method.or) expresses precedence in one line per setting.
</details>

### Pitfalls

- An empty list from a source is not the same as no list.

## Finishing

- Write integration tests in `tests/` that start your server on port 0 and drive it over loopback.
- Deliver with a second client, and compare what comes back byte for byte:

  ```bash
  python3 -c 'import smtplib; s = smtplib.SMTP("127.0.0.1", 2525); s.sendmail("bob@example.org", ["postmaster@localhost"], "Subject: from python\r\n\r\n.leading dot\r\n"); s.quit()'
  ```

  ```bash
  postbox list
  ```

- If you have `swaks`, watch the whole dialogue:

  ```bash
  swaks --server 127.0.0.1:2525 --from bob@example.org --to postmaster@localhost
  ```

- Read your own code for every `unwrap`, `expect` and index into a slice that a client could reach.

Next, [tutorial 25](https://github.com/1funct0ry/draugr/blob/main/ROADMAP.md) serves this spool to a mail reader over POP3.
