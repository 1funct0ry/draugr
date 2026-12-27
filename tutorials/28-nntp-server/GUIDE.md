# 28. NNTP server: guide

Fifteen stages. Stages 1 to 3 build a line server for many clients, stages 4 and 5 add groups and the session state, stages 6 to 9 store articles and give them back, stages 10 to 12 build the indexes that make a news server useful, and stages 13 to 15 make it something you could leave running. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R9** refer to it.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new gazette
```

```bash
cd gazette
```

Add these dependencies to `Cargo.toml`, and set `rust-version = "1.89"` under `[package]`:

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
| [`clap`](https://docs.rs/clap) | Command line parsing, with nested subcommands and environment variables |
| [`thiserror`](https://docs.rs/thiserror) | Error types for your library |
| [`anyhow`](https://docs.rs/anyhow) | Adding context to errors in the binary |
| [`log`](https://docs.rs/log), [`env_logger`](https://docs.rs/env_logger) | Diagnostics on stderr |
| [`jiff`](https://docs.rs/jiff) | Dates in headers, `DATE`, `NEWNEWS` |
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | The configuration file (stage 15) |
| [`ctrlc`](https://docs.rs/ctrlc) | Running your code on Ctrl-C (stage 14) |

There is no NNTP crate, no mail parsing crate, no database and no async runtime. Those are what you are writing.

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs       parse arguments, set up logging, call the library, choose the exit code
  lib.rs        declares the modules
  config.rs     settings, the configuration file and precedence
  server.rs     listening, accepting, counting and shutting down
  lines.rs      reading bounded CRLF lines with a deadline
  command.rs    turning a line into a command
  session.rs    one conversation: current group, current number
  block.rs      reading and writing dot-stuffed blocks
  article.rs    header fields, validation, injection, overview
  wildmat.rs    pattern matching
  spool.rs      files, locking, atomic writes
  index.rs      groups, numbers and message-ids in memory
```

Keep the package name `gazette`, so that log lines read as in the spec.

To run the harness, stay in the Draugr repository and point it at your binary:

```bash
cargo run -p draugr-harness -- 28 --bin /path/to/gazette/target/debug/gazette --stage greet
```

`--stage` runs every stage up to and including the one named, so earlier work stays checked. Run `cargo build` in your project first.

Run these in your project as you go, not only at the end:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

To talk to your server by hand, use `nc -c 127.0.0.1 1119` on macOS or `nc -C 127.0.0.1 1119` on Linux. The flag makes `nc` send CRLF when you press Enter.

## Stage 1: Listen, greet, say goodbye (`greet`)

### Goal

`gazette serve` listens, greets each connection and answers `QUIT` (**R1** to **R3**). One client at a time is enough for now.

### Concepts

- **The server speaks first**, and the greeting also tells the client whether posting is allowed. See [Greeting](SPEC.md#greeting).
- **Response codes** are for programs. In NNTP the arguments after some codes are data, so their order matters.

### Steps

1. Define the command line with `clap`'s derive API: `serve`, `group` (with `add` and `list` beneath it) and `remove`. The last two may say "not yet". For `serve` you need `--host`, `--port`, `--hostname` and `--spool` now; the harness passes them from the start.
2. Create the spool folder. Bind, and log the address you actually got.
3. For each connection: send the greeting, read lines, answer `QUIT`, close. You will replace the line reading in stage 2.
4. A client that fails must never take the server down. Exit with status 1 for a runtime failure and 2 for a usage error.

### Check

```console
$ printf 'QUIT\r\n' | nc 127.0.0.1 1119
200 localhost gazette ready, posting allowed
205 Closing connection
```

Run the harness with `--stage greet`.

### Hints

<details>
<summary>Hint 1</summary>

A subcommand can have its own subcommands: look for `#[command(subcommand)]` in the [derive reference](https://docs.rs/clap/latest/clap/_derive/index.html).
</details>

### Pitfalls

- Using `println!` for logs. Standard output belongs to `group list`.

### Go further

Read [RFC 3977 section 5.1](https://www.rfc-editor.org/rfc/rfc3977#section-5.1): when is `502` right instead of `400`?

## Stage 2: Read command lines of any shape (`commands`)

### Goal

Lines are read correctly however they arrive and have a length limit. `CAPABILITIES`, `MODE READER`, `HELP` and `DATE` work, and everything else gets `500` or `501` (**R4**, **R5**).

### Concepts

- **`500` or `501`?** "I do not know that word" against "I know it, but not like that". Decide the verb first, then the arguments.
- **Bounded reading.** A stranger must never decide how much memory you use. After a line that is too long, you still have to find its end.
- **Capabilities** are how a client learns what a server can do, instead of guessing.

### Steps

1. Write your line reader, or adapt the one from tutorial 24. It returns a line, "too long", or "gone". The limit is a parameter, because article lines have a different one.
2. In `command.rs`, turn a line into a value of your own `Command` enum. Check the bytes first, then split on runs of SP and TAB, then match the keyword without regard to case. An enum variant that holds already-parsed arguments means the code that runs a command never sees a string it has to doubt.

   ```rust,ignore
   pub enum ParseError { Unknown, Syntax }

   pub fn parse(line: &[u8]) -> Result<Command, ParseError> {
       todo!()
   }
   ```

3. Unit test the parser: every command you plan, with no argument, the right number and one too many. It is much cheaper than testing through a socket.
4. Answer the four commands. Send each response with one `write_all`, including its whole block.

### Check

```console
$ printf 'capabilities\r\nMAIL\r\nMODE STREAM\r\nQUIT\r\n' | nc 127.0.0.1 1119
200 localhost gazette ready, posting allowed
101 Capability list follows
VERSION 2
READER
POST
NEWNEWS
HDR
OVER MSGID
LIST ACTIVE NEWSGROUPS OVERVIEW.FMT HEADERS
IMPLEMENTATION gazette
.
500 Unknown command
501 Syntax error
205 Closing connection
```

Run the harness with `--stage commands`.

### Hints

<details>
<summary>Hint 1</summary>

The CR may arrive in one read and the LF in the next. One read may also hold many lines; what follows the line you return must still be there next time. That is all [pipelining](SPEC.md#framing) asks of you.
</details>

<details>
<summary>Hint 2</summary>

[`jiff::Timestamp::now`](https://docs.rs/jiff/latest/jiff/struct.Timestamp.html) is already in UTC. Look at its `strftime` method for `DATE`.
</details>

### Pitfalls

- `str::split_whitespace` also splits on characters NNTP does not treat as space.
- Replying twice to one over-long line.
- Closing a socket while the client's pipelined input is still unread. The operating system may then reset the connection, and your last reply is lost.

### Go further

Fuzz your parser with random bytes in a test loop. Nothing should ever panic.

## Stage 3: Many readers, but not too many (`clients`)

### Goal

Every client has its own thread, and there is a ceiling (**R6**).

### Concepts

- **Counting with a guard.** The count must go down however a session ends, including by an error or a panic. A type with a [`Drop`](https://doc.rust-lang.org/std/ops/trait.Drop.html) implementation does that.

### Steps

1. Spawn a thread for each accepted connection.
2. Add `--max-clients`. Refuse the extra connection with `400` and close it, without making the accept loop wait.

### Check

With `gazette serve --max-clients 1` running and one `nc` connected, a second one shows:

```console
$ nc 127.0.0.1 1119
400 Server busy, try again later
```

Run the harness with `--stage clients`.

### Hints

<details>
<summary>Hint 1</summary>

[`AtomicUsize`](https://doc.rust-lang.org/std/sync/atomic/struct.AtomicUsize.html) inside an [`Arc`](https://doc.rust-lang.org/std/sync/struct.Arc.html) is enough. Check and increment in one operation, or decide where only one thread can.
</details>

### Pitfalls

- Decrementing by hand at the end of the session function, then adding an early `?` return above it.

## Stage 4: Groups on disk (`groups`)

### Goal

`group add` and `group list` work, and `LIST`, `LIST ACTIVE` and `LIST NEWSGROUPS` report them. A spool in use cannot be changed by another command (**R7**, **R8**, **R19**).

### Concepts

- **Validate at the door.** A group name will end up in file names and replies. If only [valid names](SPEC.md#groups) can ever become a `GroupName` value, nothing later has to wonder about `../`.
- **Advisory file locks.** The operating system can keep a lock on an open file, and drops it when the process dies, however it dies. A "lock file that exists" does not have that property.
- **Atomic replacement.** Write a new file beside the old one, flush it to disk, then rename it over the old one.

### Steps

1. Design the spool. Write down where a group's description, status, creation time and highest number live. You will need all of them, and the last one again in stage 13.
2. Write `GroupName`, with one way to make it:

   ```rust,ignore
   pub struct GroupName(String);

   impl std::str::FromStr for GroupName {
       type Err = NameError;

       fn from_str(text: &str) -> Result<Self, Self::Err> {
           todo!()
       }
   }
   ```

3. Take the lock with [`File::try_lock`](https://doc.rust-lang.org/std/fs/struct.File.html#method.try_lock) in `serve` and `group add`. Keep the file open for as long as you need the lock.
4. Load the groups when the server starts, into a structure all sessions share. A [`BTreeMap`](https://doc.rust-lang.org/std/collections/struct.BTreeMap.html) keeps names sorted for you.
5. Add `LIST` and its variants. Note the order: **high, then low**.

### Check

```console
$ gazette group add --description "General testing" misc.test
$ gazette group add --read-only local.chat
$ gazette group list
local.chat	0	1	0	n	
misc.test	0	1	0	y	General testing
```

With the server running, `gazette group add alt.late` must print an error and exit with status 1. Run the harness with `--stage groups`.

### Hints

<details>
<summary>Hint 1</summary>

The lock belongs to the open file handle. `let _ = file;` or returning from the function that opened it releases the lock at once. Put the handle inside your `Spool` value.
</details>

<details>
<summary>Hint 2</summary>

For a durable rename: write, [`sync_all`](https://doc.rust-lang.org/std/fs/struct.File.html#method.sync_all) the file, [`rename`](https://doc.rust-lang.org/std/fs/fn.rename.html), then `sync_all` the folder, which on Unix you can open like a file.
</details>

### Pitfalls

- Turning a group name into nested folders and then meeting a group `a` and a group `a.b`.
- Stopping `group add` because `GAZETTE_READ_ONLY` is set. That setting is only for `serve`.

## Stage 5: Know where you are (`select`)

### Goal

`GROUP` and `LISTGROUP` select a group, and every command that needs a group or a current article refuses correctly when there is none (**R9**, and the failure cases of **R10**).

### Concepts

- **Session state**: a current group and a current article number, either of which may be absent. See [States](SPEC.md#states).
- **Make bad states hard to write.** `Option` says "may be absent" far better than 0 does. Can you even have a number without a group?
- **Empty group** has its own [representation](SPEC.md#article-numbers): count 0 and low one above high.

### Steps

1. Give each session its state.
2. Add `GROUP` and `LISTGROUP`. A failed command must leave the state exactly as it was.
3. Add the reply paths of `ARTICLE`, `HEAD`, `BODY`, `STAT`, `NEXT` and `LAST`. With no articles yet, all of them fail, each in its own way. Parse the three argument forms now: nothing, number, message-id.

### Check

```console
$ printf 'NEXT\r\nGROUP misc.test\r\nSTAT\r\nSTAT 1\r\nSTAT <x@example.com>\r\nQUIT\r\n' | nc 127.0.0.1 1119
200 localhost gazette ready, posting allowed
412 No newsgroup selected
211 0 1 0 misc.test
420 Current article number is invalid
423 No article with that number
430 No such article
205 Closing connection
```

Run the harness with `--stage select`.

### Hints

<details>
<summary>Hint 1</summary>

Check in the order the spec gives: no group first, then no current article.
</details>

### Pitfalls

- Treating a 17-digit number as "not found". It is a syntax error.

## Stage 6: Accept an article (`post`)

### Goal

`POST` takes an article and stores it, gives it a number, and the article can be found again (**R11**, **R13** on input). Validation comes in stage 9.

### Concepts

- **Two-stage commands.** After `340` the bytes are no longer commands. See [POST](SPEC.md#post).
- **Dot-stuffing**, in reverse: see [framing](SPEC.md#framing).
- **One lock for "choose a number and publish it".** If two sessions can each read "highest is 4" before either writes, you get two number 5s.
- **Responsibility.** `240` is a promise. Say it only when the article is on disk.

### Steps

1. In `block.rs`, read lines until the terminator, undoing the stuffing. Use your line reader, with the article line limit.
2. Split headers from the body at the first empty line, and read the headers you need: `Newsgroups`, `Message-ID`.
3. Store the article and give it a number in each group. Think about what the disk looks like if the power fails between any two of your steps.
4. Keep two indexes in memory, one by message-id and one by group and number. Rebuild them at start from what is on disk.
5. A connection that closes before the terminator stores nothing.

### Check

```console
$ printf 'POST\r\nFrom: a@example.com\r\nNewsgroups: misc.test\r\nSubject: one\r\nMessage-ID: <1@example.com>\r\n\r\nQUIT\r\n..\r\n.\r\nGROUP misc.test\r\nSTAT <1@example.com>\r\nQUIT\r\n' | nc 127.0.0.1 1119
200 localhost gazette ready, posting allowed
340 Send article
240 Article received
211 1 1 1 misc.test
223 0 <1@example.com>
205 Closing connection
```

The first `QUIT` is part of the article. Run the harness with `--stage post`.

### Hints

<details>
<summary>Hint 1</summary>

The terminator is a line that is exactly `.`. A line `..` is the body line `.`, so remove the dot only after you have checked for the terminator.
</details>

<details>
<summary>Hint 2</summary>

[`RwLock`](https://doc.rust-lang.org/std/sync/struct.RwLock.html) lets many readers in at once. Do not hold the write lock while reading the article from a slow client.
</details>

### Pitfalls

- Holding any lock across a network read or write.
- Treating header names as case-sensitive.

## Stage 7: Send articles back (`read`)

### Goal

`ARTICLE`, `HEAD`, `BODY` and `STAT` return stored articles, and the server adds the headers a posted article lacks (**R10**, **R11**, **R13**).

### Concepts

- **Injection.** The server that first accepts an article completes it: see [what the server stores](SPEC.md#post). Everything else is kept byte for byte.
- **Unique ids without a random number crate.** What combination of things can never happen twice on one machine? Think of the time, the process and a counter.
- **Message-id lookups do not touch the session.** The reply number is 0.

### Steps

1. Build the stored article: `Path` first, the client's other lines, the additions, `Xref`. `Xref` can only be written once the numbers are known.
2. Format dates exactly as the spec shows.
3. Send blocks with stuffing added. One function should serve all three block-sending commands.

### Check

```console
$ printf 'ARTICLE <1@example.com>\r\nQUIT\r\n' | nc 127.0.0.1 1119
200 localhost gazette ready, posting allowed
220 0 <1@example.com>
Path: localhost!not-for-mail
From: a@example.com
Newsgroups: misc.test
Subject: one
Message-ID: <1@example.com>
Date: Sat, 26 Dec 2026 09:00:00 +0000
Injection-Date: Sat, 26 Dec 2026 09:00:00 +0000
Xref: localhost misc.test:1

QUIT
..
.
205 Closing connection
```

Your dates will differ. `nc` shows the stuffed dot, as it should. Run the harness with `--stage read`.

### Hints

<details>
<summary>Hint 1</summary>

Keep the article as bytes. `String::from_utf8_lossy` changes the bytes you promised to keep.
</details>

<details>
<summary>Hint 2</summary>

`jiff`'s [`strtime`](https://docs.rs/jiff/latest/jiff/fmt/strtime/index.html) module lists the directives, including ones for abbreviated day and month names and a numeric offset.
</details>

### Pitfalls

- Splitting the body on `\n` and losing a final empty line.
- `HEAD` including the empty line. It must not.

## Stage 8: Move through a group (`walk`)

### Goal

`NEXT`, `LAST`, ranges in `LISTGROUP`, article numbers and cross-posting work (**R9**, **R10**).

### Concepts

- **Numbers have gaps** (they will, after stage 13), so "next" means the next number that exists, not the current one plus one.
- **A range** is a type of its own: `n`, `n-`, `n-m`. You need it again for `OVER` and `HDR`.

### Steps

1. Ask your per-group index for the nearest entry above and below a number.
2. Write `Range` with a parser and unit tests, including the backwards range.
3. Make sure an article in two groups is stored once and numbered twice, and that a name repeated in `Newsgroups` counts once.

### Check

```console
$ printf 'GROUP misc.test\r\nNEXT\r\nLAST\r\nLAST\r\nQUIT\r\n' | nc 127.0.0.1 1119
200 localhost gazette ready, posting allowed
211 1 1 1 misc.test
421 No next article
422 No previous article
422 No previous article
205 Closing connection
```

Post a second article and see the first two commands move. Run the harness with `--stage walk`.

### Hints

<details>
<summary>Hint 1</summary>

[`BTreeMap::range`](https://doc.rust-lang.org/std/collections/struct.BTreeMap.html#method.range) gives you an iterator you can take from either end. Look at what it does when the start is above the end, before a client shows you.
</details>

### Pitfalls

- `number + 1` overflowing, or a reversed range causing a panic.

## Stage 9: Refuse what must be refused (`validate`)

### Goal

Every fault in the [POST table](SPEC.md#post) gets `441`, stores nothing and leaves the session in step (**R12**).

### Concepts

- **Drain, then judge.** If you reply before reading the terminator, the rest of the article becomes commands. That is how smuggling attacks work.
- **Bounded memory while draining.** Once an article is too big you can stop keeping it, but you cannot stop reading it.
- **Errors as a type.** One enum variant for each reason, with its text, keeps the reply in one place. `thiserror` writes the `Display` for you.

### Steps

1. Make the block reader report "too big", "line too long" and "illegal byte" after it reaches the terminator.
2. Validate the headers in one function that takes the article and returns either what you need from it or an error. It needs no sockets and no disk, so test it hard.
3. Check groups and duplicates under the same lock that stores the article.

### Check

```console
$ printf 'POST\r\nNewsgroups: misc.test\r\nSubject: s\r\n\r\nDATE\r\n.\r\nQUIT\r\n' | nc 127.0.0.1 1119
200 localhost gazette ready, posting allowed
340 Send article
441 Posting failed: missing From
205 Closing connection
```

Run the harness with `--stage validate`.

### Hints

<details>
<summary>Hint 1</summary>

A line longer than 998 bytes can still be a stuffed line of 999. Decide where you remove the dot and where you count.
</details>

<details>
<summary>Hint 2</summary>

Unfold first, then judge the value: `Newsgroups` and `Subject` may be continued on a second line.
</details>

### Pitfalls

- Checking for a duplicate id, releasing the lock, then inserting.

## Stage 10: The overview (`over`)

### Goal

`LIST OVERVIEW.FMT` and `OVER` summarise articles (**R14**).

### Concepts

- **The overview database.** A newsreader that shows 500 subjects should not make the server open 500 articles. See [OVER](SPEC.md#list-overviewfmt-and-over).
- **Metadata is computed, headers are copied.** `:bytes` and `:lines` come from the article, never from what it claims.
- **Unfolding**: a header may span lines; the overview may not.

### Steps

1. When an article is stored, or loaded at start, work out its overview fields once and keep them in the index.
2. Add the three forms of `OVER`.

### Check

With an article in the group:

```console
$ printf 'GROUP misc.test\r\nOVER 1-\r\nQUIT\r\n' | nc 127.0.0.1 1119
200 localhost gazette ready, posting allowed
211 1 1 1 misc.test
224 Overview follows
1	one	a@example.com	Sat, 26 Dec 2026 09:00:00 +0000	<1@example.com>		245	2	Xref: localhost misc.test:1
.
205 Closing connection
```

Your date, size and line count depend on what you posted. Count the bytes of one `ARTICLE` reply by hand once, to be sure you measure what the spec says. Run the harness with `--stage over`.

### Hints

<details>
<summary>Hint 1</summary>

The number is not part of the article's overview: the same article has a different one in another group, and `0` when asked for by id.
</details>

### Pitfalls

- An empty `References` field must still have its TABs on both sides.

## Stage 11: One field at a time (`hdr`)

### Goal

`HDR` and `LIST HEADERS` work for any header and the two metadata items (**R15**).

### Concepts

- `HDR` accepts any header name, so your index cannot hold every answer. Decide what you read from disk and what you already have.
- **Absent is not missing.** An article without the header still gets a line.

### Steps

1. Parse the field argument into its own type: a header name, `:bytes`, `:lines`, or not supported.
2. Reuse the article selection of `OVER`. If you have not already, give the two commands one shared function that turns an argument into a list of articles or an error reply.

### Check

```console
$ printf 'GROUP misc.test\r\nHDR subject 1-\r\nHDR :lines <1@example.com>\r\nQUIT\r\n' | nc 127.0.0.1 1119
200 localhost gazette ready, posting allowed
211 1 1 1 misc.test
225 Headers follow
1 one
.
225 Headers follow
0 2
.
205 Closing connection
```

Run the harness with `--stage hdr`.

## Stage 12: Find what is new (`news`)

### Goal

Wildmats narrow `LIST ACTIVE` and `LIST NEWSGROUPS`, and `NEWGROUPS` and `NEWNEWS` select by time (**R16**).

### Concepts

- **[Wildmats](SPEC.md#wildmats)**: the rightmost matching pattern wins, and `!` turns a win into a refusal.
- **The third index**: arrival time. An article's `Date` header is what its author claimed; arrival time is what you saw, and it must survive a restart.
- **Clients pick up where they left off** by remembering the server's `DATE`, so the comparison is "at or after".

### Steps

1. Write `Wildmat` with a parser and a `matches` method, and unit test every row of the table in the spec before connecting it.

   ```rust,ignore
   pub struct Wildmat { /* your parsed patterns */ }

   impl Wildmat {
       pub fn matches(&self, name: &str) -> bool {
           todo!()
       }
   }
   ```

2. Parse the date and time into a timestamp. Let a date library decide whether the day exists.
3. Record each article's arrival time somewhere durable, and list by it.

### Check

```console
$ printf 'LIST ACTIVE misc.*,!*.test\r\nNEWNEWS misc.* 19700101 000000 GMT\r\nQUIT\r\n' | nc 127.0.0.1 1119
200 localhost gazette ready, posting allowed
215 List follows
.
230 New articles follow
<1@example.com>
.
205 Closing connection
```

Run the harness with `--stage news`.

### Hints

<details>
<summary>Hint 1</summary>

Think about what a pattern with several `*` costs on a name that almost matches. A matcher that tries every split again and again grows very fast; there is a way to remember only the last `*` and back up to it.
</details>

<details>
<summary>Hint 2</summary>

[`jiff::civil::Date::new`](https://docs.rs/jiff/latest/jiff/civil/struct.Date.html#method.new) returns an error for 30 February. A leap second needs your own decision: see the spec's range for seconds.
</details>

### Pitfalls

- Matching `?` against one byte instead of one character.
- Trusting the file's `Date` header as arrival time.

## Stage 13: Restarts and removal (`persist`)

### Goal

Everything survives a restart, and `gazette remove` deletes an article without ever letting its number return (**R17**, **R18**, **R19**).

### Concepts

- **The high water mark is data**, not something you can derive: after removing the newest article, the files no longer say it existed.
- **Order of writes.** Whatever order you choose, a crash between two steps must leave a state you can load.
- **Start-up is a repair pass.** Leftover temporary files and half-finished steps are normal after a crash.

### Steps

1. Check what you load at start against what you write. Is anything only in memory?
2. Add `remove`, holding the lock. Make the high water mark durable before the article disappears.
3. Sweep leftovers when the spool is opened.

### Check

Post two articles, stop the server, then:

```console
$ gazette remove '<2@example.com>'
$ gazette group list
local.chat	0	1	0	n	
misc.test	1	1	2	y	General testing
```

Run the harness with `--stage persist`.

### Hints

<details>
<summary>Hint 1</summary>

One safe rule at load time: the high water mark is the larger of the recorded one and the largest number found.
</details>

### Pitfalls

- A removed cross-posted article left behind in one of its groups.
- Failing to start because one file in the spool is damaged. Log it and carry on, or stop with a message that names the file: choose, and be able to say why.

## Stage 14: Post at once, time out, shut down (`harden`)

### Goal

Simultaneous posts stay consistent, idle sessions end, and Ctrl-C leaves the spool clean (**R20**, **R21**).

### Concepts

- **Check-then-act** races only show under load. The harness posts the same id on two connections at the same moment.
- **Deadlines** apply to each wait, so a slow but busy client survives.
- **A blocked thread does not notice a flag.** Something has to wake it.

### Steps

1. Review every place where you read shared state and later change it.
2. Add `--timeout`, for reading and writing.
3. On Ctrl-C: stop accepting, let a fully received article finish storing, close every connection, exit with status 0.

### Check

With `gazette serve --timeout 2`, connect with `nc` and wait: the connection closes with no message. Run the harness with `--stage harden`.

### Hints

<details>
<summary>Hint 1</summary>

[`TcpStream::set_read_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.set_read_timeout) reports a timeout as `WouldBlock` or `TimedOut`, depending on the platform.
</details>

<details>
<summary>Hint 2</summary>

A clone of each stream kept by the server can be `shutdown` from outside. An accept loop can be woken by a connection to itself, or made non-blocking and polled.
</details>

### Pitfalls

- Treating a read timeout in the middle of an article as the end of the article.
- A panic in one session poisoning a lock and stopping all the others.

## Stage 15: Configuration and read-only mode (`config`)

### Goal

Every setting can come from a flag, the environment or a file, and `--read-only` turns off posting (**R22**, **R23**).

### Concepts

- **Precedence**: flag, then environment, then file, then default. `clap` handles the first two; the file is yours.
- **Fail early.** A bad value should stop the program before it listens.

### Steps

1. Parse the file with `serde` into a struct of `Option`s, with [`deny_unknown_fields`](https://serde.rs/container-attrs.html#deny_unknown_fields).
2. Merge into one `Settings` value that has no options in it, and validate it in one place.
3. Make the greeting, `MODE READER`, `CAPABILITIES` and `POST` follow read-only mode.

### Check

```console
$ GAZETTE_READ_ONLY=true gazette serve
```

```console
$ printf 'POST\r\nMODE READER\r\nQUIT\r\n' | nc 127.0.0.1 1119
201 localhost gazette ready, posting prohibited
440 Posting not permitted
201 Posting prohibited
205 Closing connection
```

Run the harness with `--stage config`, which is the whole tutorial.

### Hints

<details>
<summary>Hint 1</summary>

A boolean flag that can also come from a variable holding `true` or `false` needs a look at clap's `ArgAction` and value parsers.
</details>

### Pitfalls

- Giving a flag a `clap` default, which then silently beats the file.

## Finishing

Read through the [acceptance criteria](SPEC.md#acceptance-criteria). Add integration tests that start the server on port 0 and talk to it over loopback.

Then try a client you did not write. With Python 3.12 or older:

```bash
python3.12 -c 'import nntplib; s = nntplib.NNTP("127.0.0.1", 1119); print(s.group("misc.test")); print(s.over((1, None))); s.quit()'
```

### Go further

- `IHAVE`, so that two copies of `gazette` can pass articles to each other (RFC 3977 section 6.3.2). `Path` tells you who has seen what.
- Expiry: remove articles older than a given age.
- `AUTHINFO USER` and `PASS` (RFC 4643). Think about why that needs TLS.
- A benchmark: how long does start-up take with 100,000 articles, and what would an on-disk index change?
