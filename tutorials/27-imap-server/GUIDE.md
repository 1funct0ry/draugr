# 27. IMAP server: guide

Fourteen stages. Stages 1 to 5 build the command reader and login. Stages 6 to 12 build the mailbox: identifiers, fetching, flags, expunging and telling other sessions about changes. Stages 13 and 14 add `APPEND` and the production limits. Every stage leaves your program compiling and runnable. Ids such as **R12** refer to the [specification](SPEC.md).

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new mailroom
cd mailroom
```

```toml
[dependencies]
anyhow = "1.0.105"
base64 = "0.23.1"
clap = { version = "4.6.10", features = ["derive", "env"] }
ctrlc = { version = "3.5.4", features = ["termination"] }
env_logger = "0.11.13"
jiff = "1.1.1"
log = "0.4.35"
md-5 = "0.11.0"
serde = { version = "1.0.230", features = ["derive"] }
subtle = "2.6.1"
thiserror = "2.0.24"
toml = "1.2.3"
```

| Crate | Why |
|---|---|
| [`clap`](https://docs.rs/clap) | Command line; `env` reads environment variables |
| [`thiserror`](https://docs.rs/thiserror), [`anyhow`](https://docs.rs/anyhow) | Typed errors in the library, context in `main.rs` |
| [`log`](https://docs.rs/log), [`env_logger`](https://docs.rs/env_logger) | Diagnostics on stderr |
| [`md-5`](https://docs.rs/md-5), [`subtle`](https://docs.rs/subtle) | Constant-time password comparison, as in tutorial 25 (stage 3) |
| [`base64`](https://docs.rs/base64) | SASL messages (stage 5). You wrote an encoder in tutorial 26, so use the crate here |
| [`jiff`](https://docs.rs/jiff) | IMAP dates (stages 8 and 13) |
| [`ctrlc`](https://docs.rs/ctrlc) | Ctrl-C (stage 14) |
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | Configuration file (stage 14) |

There is no IMAP crate and no async runtime.

A layout to grow into:

```text
src/
  main.rs       parse the CLI, start logging, map errors to exit codes
  lib.rs        module declarations
  config.rs     settings and precedence
  users.rs      users file and credential checks
  reader.rs     bounded lines and literals, with a deadline
  parse.rs      tags, atoms, strings, sequence sets (no I/O)
  mailbox.rs    state file, synchronising with the spool, APPEND, expunge
  message.rs    sections of a message file
  session.rs    per-connection state, view and responses
  server.rs     listener, client limit, shutdown
```

To run the harness, `cargo build` your project, then from the Draugr repository:

```bash
cargo run -p draugr-harness -- 27 --bin /path/to/mailroom/target/debug/mailroom --stage greet
```

`--stage` runs every stage up to and including the one named. Keep these clean as you go:

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
```

For manual sessions use `nc -c 127.0.0.1 1143` on macOS or `nc -C 127.0.0.1 1143` on Linux, so that Enter sends CRLF.

## Stage 1: Greet, `CAPABILITY`, `NOOP`, `LOGOUT` (`greet`)

### Goal

`mailroom serve` checks its inputs, locks the spool, listens, greets, and answers three commands (**R1** to **R4**).

### Concepts

- **Tags.** The client names each command. Untagged `*` lines carry data; the tagged line ends the command. Read [Overview](SPEC.md#overview) twice; everything else rests on it.
- **One server per spool.** You will keep state in files. Two processes rewriting them would lose changes, so the first one takes an exclusive [`File::try_lock`](https://doc.rust-lang.org/std/fs/struct.File.html#method.try_lock) and holds it for life. You used the same call in tutorial 25.

### Steps

1. Define the `clap` command line with a `serve` subcommand and every flag from [Command line](SPEC.md#command-line). Parse `--config` now and load it in stage 14.
2. Check that the spool is a directory and the users file can be read. Create `.imap/` in the spool and lock `.imap/server.lock`. Keep the `File` alive: dropping it releases the lock.
3. Bind, then log the address from `local_addr()`, not from your settings.
4. Give each connection its own thread. Send the greeting, then read lines. Split off the tag at the first space and answer `CAPABILITY`, `NOOP` and `LOGOUT` in any letter case. A simple line reader is enough for this stage.

### Check

```console
$ mkdir -p spool && printf 'alice@example.com:secret\n' > users.txt && chmod 600 users.txt
$ mailroom serve --domain example.com
[2026-12-26T09:00:00Z INFO  mailroom::server] listening on 127.0.0.1:1143
```

```console
$ printf 'a1 CAPABILITY\r\na2 LOGOUT\r\n' | nc 127.0.0.1 1143
* OK [CAPABILITY IMAP4rev2 IMAP4rev1 AUTH=PLAIN SASL-IR LITERAL- ENABLE UNSELECT] mailroom ready
* CAPABILITY IMAP4rev2 IMAP4rev1 AUTH=PLAIN SASL-IR LITERAL- ENABLE UNSELECT
a1 OK CAPABILITY completed
* BYE Logging out
a2 OK LOGOUT completed
```

Run the harness with `--stage greet`.

### Hints

<details>
<summary>Hint 1</summary>

The capability string appears in two places. Make it one constant.
</details>

<details>
<summary>Hint 2</summary>

Spawn with [`std::thread::Builder`](https://doc.rust-lang.org/std/thread/struct.Builder.html), which returns an error instead of panicking when the system cannot make a thread.
</details>

### Pitfalls

- `let _ = lock_file();` drops the file, and the lock, at once. A binding such as `_lock` keeps it.
- One client's I/O error must end that session only.

### Go further

Log connects and disconnects, with the peer address, at `debug` level.

## Stage 2: Bounded command lines (`lines`)

### Goal

Lines end only at CRLF, have a limit, and bad ones get the right `BAD` (**R5**, **R6**).

### Concepts

- **Framing on a byte stream**, as in earlier tutorials: keep a buffer across reads.
- **Drain, don't store.** An over-long line must be read to its end so that the next command starts in the right place, but you must not keep what you drain.
- **Which error.** [Framing](SPEC.md#framing) separates lines with no usable tag (`* BAD`) from tagged ones. Decide the tag first.

### Steps

1. Write a reader that owns a buffer and returns one line at a time, or "too long", or "connection closed". Lines end at `CR LF`; a lone `CR` or `LF` is ordinary content that you later reject.
2. Count the limit **with** the CRLF. 8192 bytes is accepted, 8193 is not.
3. Even from a drained line you need the tag (from its start) and, in stage 4, its last few bytes. Keep just those.
4. In a module with no I/O, split a line into tag, command name and the rest. Validate the tag character by character against [Message format](SPEC.md#message-format). Add unit tests.
5. Reply in the order given under [States](SPEC.md#states). Teach your program the **whole** table of command names and states now, even for commands you have not written: a later stage expects `FETCH` or `CHECK` in the wrong state to be `BAD Command not valid in this state`, not `Unknown command`.

### Check

```console
$ printf '\r\na1\r\na2 FROB\r\na3 SELECT INBOX\r\na4 LOGOUT\r\n' | nc 127.0.0.1 1143
```

```text
* BAD Invalid command
a1 BAD Syntax error
a2 BAD Unknown command
a3 BAD Command not valid in this state
* BYE Logging out
a4 OK LOGOUT completed
```

(after the greeting). Run the harness with `--stage lines`.

### Hints

<details>
<summary>Hint 1</summary>

Keep lines as `Vec<u8>`. Turning input into `String` early forces you to decide what to do with non-UTF-8 bytes before you know whether they matter.
</details>

<details>
<summary>Hint 2</summary>

The CR may be the last byte of one read and the LF the first of the next. A test that sends `OP\r`, pauses, then sends `\n` covers this.
</details>

### Pitfalls

- Searching only the newly read bytes for `\r\n`.
- Throwing away the buffer after a command: a second command may already be in it.

### Go further

Write a test that feeds your reader one byte at a time.

## Stage 3: Strings and `LOGIN` (`login`)

### Goal

Parse atoms and quoted strings, load the users file, and log in (**R7** to **R9**).

### Concepts

- **`astring`.** One argument can be written as a bare atom or a quoted string (and, next stage, a literal). Parse all forms into the same bytes, so that commands never care which was used.
- **A cursor parser.** Instead of `split(' ')`, keep a position into the command and write small methods that consume one thing or fail. Spaces inside quotes then need no special case.
- **Constant-time comparison**, as in [tutorial 25](https://github.com/1funct0ry/draugr/blob/main/ROADMAP.md): compare fixed-length digests, with a dummy for unknown users.

A parser interface you could use (the bodies are yours):

```rust
pub struct Cursor<'a> { /* ... */ }

impl<'a> Cursor<'a> {
    pub fn space(&mut self) -> Result<(), SyntaxError> { todo!() }
    pub fn atom(&mut self) -> Result<&'a [u8], SyntaxError> { todo!() }
    pub fn astring(&mut self) -> Result<Vec<u8>, SyntaxError> { todo!() }
    pub fn end(&self) -> Result<(), SyntaxError> { todo!() }
}
```

### Steps

1. Load and validate the [users file](SPEC.md#users-file) at start-up. Reuse your rules from tutorial 25.
2. Write the cursor with unit tests: escapes, an unterminated quote, double spaces, a trailing space.
3. Add `LOGIN`. Lower-case the name and apply `--domain`.
4. Represent the session state as an enum, so that "selected without being logged in" cannot exist.

### Check

```console
$ curl -s -v "imap://127.0.0.1:1143" --user alice:secret 2>&1 | grep -E '^[<>]'
```

`curl` asks for `CAPABILITY`, then logs in with `AUTHENTICATE`, which you do not have until stage 5. With `nc`:

```text
a1 LOGIN alice secret
a1 OK LOGIN completed
a2 LOGIN alice secret
a2 BAD Command not valid in this state
```

Run the harness with `--stage login`.

### Hints

<details>
<summary>Hint 1</summary>

`ASTRING-CHAR` is easiest written as "printable ASCII, except these few". Put it in one function with a `match`.
</details>

### Pitfalls

- Using `eq_ignore_ascii_case` on passwords.
- Logging the whole command line at `trace` level: `LOGIN` carries the password. Log the command name.

### Go further

Count failed logins per connection and close after three.

## Stage 4: Literals (`literals`)

### Goal

Accept `{n}` and `{n+}` wherever a string may appear, within limits (**R10**).

### Concepts

- **Line protocol meets length prefix.** A literal switches the reader from "find CRLF" to "take exactly n bytes", then back again. The command is finished by the first line that does **not** end in a literal marker.
- **Flow control by invitation.** With `{n}` the client waits for your `+`. That lets you refuse before a single byte is sent. With `{n+}` the bytes are already on the way, so a refusal you cannot read past means closing the connection.
- **Assemble first, judge second.** Read the whole command (lines and literals) before deciding that it is unknown or not allowed. Otherwise bytes inside a literal run as commands.

### Steps

1. Teach your reader to recognise a marker at the end of a line. The count may be absurdly large: parsing it must not overflow or allocate.
2. Represent a command as something that holds text and literal blocks in order, and let `astring` in your cursor consume either.
3. For `{n}` within the limit, send the continuation and read exactly `n` bytes, including any already in your buffer. Then read the next line.
4. Apply the limits from [Framing](SPEC.md#framing), including the 8192-byte budget for text across all lines of a command.

### Check

```console
$ printf 'a1 LOGIN {5+}\r\nalice {6+}\r\nsecret\r\na2 LOGOUT\r\n' | nc 127.0.0.1 1143
```

Both commands succeed. Then type `a1 LOGIN {5}` into `nc` yourself and watch the `+` arrive before you type the name. Run the harness with `--stage literals`.

### Hints

<details>
<summary>Hint 1</summary>

A shape for the command: a list of pieces, each either a line of text or a literal's bytes. The cursor walks the current text piece and, when it reaches a marker at its end, hands out the next literal.
</details>

<details>
<summary>Hint 2</summary>

[`str::parse`](https://doc.rust-lang.org/std/primitive.str.html#method.parse) into `u64` fails on overflow. For the reply, "too big to parse" and "too big to accept" are the same thing.
</details>

<details>
<summary>Hint 3</summary>

The reader needs to send `+`, so it needs access to the writer, or it must return to its caller between lines. The second choice keeps the reader free of policy, and you will be glad in stage 13.
</details>

### Pitfalls

- `Vec::with_capacity(n)` with `n` taken from the client, before checking the limit.
- A literal marker inside a quoted string is not a marker unless it is at the very end of the line.

### Go further

Fuzz your command assembler with [`cargo-fuzz`](https://rust-fuzz.github.io/book/cargo-fuzz.html): no input may panic or grow memory past the limits.

## Stage 5: `AUTHENTICATE PLAIN` (`sasl`)

### Goal

Log in the way real clients do (**R11**).

### Concepts

- **SASL** separates *how to prove who you are* (the mechanism) from the protocol carrying it. You met the client side of `PLAIN` in tutorial 26; now you decode it.
- **Initial response.** Saves a round trip. Both forms must work.
- **`authzid` and `authcid`**: whom to act as, and whose password this is ([RFC 4616](https://www.rfc-editor.org/rfc/rfc4616)).

### Steps

1. Parse the mechanism name and the optional initial response.
2. Without one, send `+ ` and read one more line. `*` cancels.
3. Decode with [`base64::engine::general_purpose::STANDARD`](https://docs.rs/base64/latest/base64/engine/general_purpose/constant.STANDARD.html) through the [`Engine`](https://docs.rs/base64/latest/base64/engine/trait.Engine.html) trait, split on NUL, and check the fields through the same code `LOGIN` uses.

### Check

```console
$ curl -s "imap://127.0.0.1:1143" --user alice:secret; echo "exit $?"
```

`curl` now logs in and then sends `LIST`, which fails until stage 7, so expect a non-zero exit. Run the harness with `--stage sasl`.

### Hints

<details>
<summary>Hint 1</summary>

An `authzid` needs the same normalising as a login name before you compare it.
</details>

### Pitfalls

- Treating the continuation answer as a new command: it has no tag.

### Go further

Read about [SCRAM](https://www.rfc-editor.org/rfc/rfc5802): what does the server need to store, compared with `PLAIN`?

## Stage 6: UIDs, `SELECT` and `EXAMINE` (`select`)

### Goal

Open the mailbox, give every message a permanent UID, and report it (**R12**, **R13**).

### Concepts

- **Sequence number and UID.** One is a position that shifts; the other is a name for ever. A client that reconnects asks "what is new since UID 40?", and that only works if UIDs are never reused. `UIDVALIDITY` is the server's way of saying "forget what you knew".
- **Identity for files.** `postbox` can reuse `3.eml`. The spec identifies a message by number, size and modification time: see [the state file](SPEC.md#the-mailbox-state-file). [`Metadata::modified`](https://doc.rust-lang.org/std/fs/struct.Metadata.html#method.modified) has sub-second precision.
- **Atomic replacement.** Write a new file next to the old one, then [`rename`](https://doc.rust-lang.org/std/fs/fn.rename.html) over it. A crash leaves one whole version or the other.
- **Shared data.** Two sessions on one mailbox must see one set of flags. Keep a registry that hands out an `Arc<Mutex<Mailbox>>` per account.

### Steps

1. Write parsing and printing of the state file as pure functions, and round-trip them in tests.
2. Write "synchronise": read the state, list the message files, keep matching entries, number the rest, save if changed. Ignore everything that is not a `<number>.eml` regular file.
3. Add the mailbox registry, then `SELECT` and `EXAMINE` with the replies from [the spec](SPEC.md#select-and-examine).
4. Give the session a **view**: the UIDs in order, with the flags it last reported.
5. Handle `[CLOSED]`, `NONEXISTENT` and a broken state file.

### Check

```console
$ mkdir -p spool/alice@example.com
$ printf 'From: bob@example.org\r\nSubject: hello\r\n\r\nHi Alice.\r\n' > spool/alice@example.com/1.eml
$ printf 'a1 LOGIN alice secret\r\na2 SELECT INBOX\r\na3 LOGOUT\r\n' | nc 127.0.0.1 1143
$ cat spool/.imap/alice@example.com.state
```

Your `UIDVALIDITY` and time differ:

```text
mailroom 1
uidvalidity 1798275600
uidnext 2
1 1 52 1798275600123456789
```

Run the harness with `--stage select`.

### Hints

<details>
<summary>Hint 1</summary>

The registry is a `Mutex<HashMap<String, Arc<Mutex<Mailbox>>>>`. Hold the outer lock only long enough to clone the `Arc`.
</details>

<details>
<summary>Hint 2</summary>

A missing state file and an unreadable one are different cases: match on [`ErrorKind::NotFound`](https://doc.rust-lang.org/std/io/enum.ErrorKind.html). Treating every error as "missing" silently renumbers the mailbox.
</details>

<details>
<summary>Hint 3</summary>

Use [`DirEntry::file_type`](https://doc.rust-lang.org/std/fs/struct.DirEntry.html#method.file_type), which does not follow symbolic links.
</details>

### Pitfalls

- Sorting file names as strings: `10.eml` sorts before `2.eml`.
- Locking a mutex with `unwrap()`. Decide what a poisoned lock means; [`PoisonError::into_inner`](https://doc.rust-lang.org/std/sync/struct.PoisonError.html) is one answer.

### Go further

Why would a digest of the content be a stronger identity? What would it cost on every `NOOP`?

## Stage 7: `LIST`, `STATUS`, `ENABLE` (`mailboxes`)

### Goal

Answer the questions a client asks before opening a mailbox (**R14** to **R16**).

### Concepts

- **Wildcard matching.** `*` matches any run of characters. A naive recursive matcher can take exponential time on patterns like `*a*a*a*`; there is a simple linear-memory way that remembers only the last `*`.
- **Capability negotiation.** You advertise two revisions; `ENABLE` lets the client choose.

### Steps

1. Parse the pattern: like an `astring`, but `%` and `*` are also allowed in the bare form.
2. Implement `LIST` with the empty-pattern special case.
3. Implement `STATUS` by synchronising the mailbox and counting. Do not touch the session's view.
4. Implement `ENABLE` and remember it in the session.

### Check

```console
$ curl -s "imap://127.0.0.1:1143" --user alice:secret
* LIST () "/" INBOX
```

```console
$ python3 -c '
import imaplib
m = imaplib.IMAP4("127.0.0.1", 1143)
m.login("alice", "secret")
print(m.list())
print(m.status("INBOX", "(MESSAGES UNSEEN UIDNEXT)"))
print(m.select())
m.logout()'
('OK', [b'() "/" INBOX'])
('OK', [b'INBOX (MESSAGES 1 UNSEEN 1 UIDNEXT 2)'])
('OK', [b'1'])
```

Run the harness with `--stage mailboxes`.

### Hints

<details>
<summary>Hint 1</summary>

There is only one name, so write the matcher as a pure function of pattern and name, and test it hard.
</details>

### Pitfalls

- Answering `STATUS` items in your own order.

### Go further

Add the `RECURSIVEMATCH` reading from RFC 9051 section 6.3.9 to your notes: what would hierarchy need?

## Stage 8: Sequence sets and `FETCH` attributes (`fetch`)

### Goal

`FETCH` and `UID FETCH` of `UID`, `FLAGS`, `INTERNALDATE`, `RFC822.SIZE` and `FAST` (**R17**, **R18**).

### Concepts

- **Sets, not lists.** `3,2:1,*` must become "messages 1, 2, 3, once each". Think about what `1:4294967295` costs if you expand it: it is a legal request.
- **Two number spaces.** The same parser serves both; only the lookup differs. See the [table](SPEC.md#sequence-numbers-uids-and-sets) for what is an error.
- **Parse everything before answering.** A command that turns out to be `BAD` must have sent nothing.

### Steps

1. Parse a sequence set into ranges, and write a function that selects positions in the view for a set of sequence numbers or of UIDs. Unit-test `*`, reversed ranges, overlaps and an empty mailbox.
2. Parse the item list into an enum.
3. Build each `FETCH` line and write it. For UID commands add `UID` if it was not asked for.
4. Format dates with [`jiff`](https://docs.rs/jiff): look for [`Timestamp::strftime`](https://docs.rs/jiff/latest/jiff/struct.Timestamp.html#method.strftime) and the `%e`, `%b` and `%z` specifiers.

### Check

```console
$ python3 -c '
import imaplib
m = imaplib.IMAP4("127.0.0.1", 1143)
m.login("alice", "secret")
m.select()
print(m.fetch("1", "(UID FLAGS RFC822.SIZE)"))
print(m.uid("fetch", "1:*", "FAST"))
m.logout()'
('OK', [b'1 (UID 1 FLAGS () RFC822.SIZE 52)'])
('OK', [b'1 (FLAGS () INTERNALDATE "26-Dec-2026 09:00:00 +0000" RFC822.SIZE 52 UID 1)'])
```

The date is your file's. Run the harness with `--stage fetch`.

### Hints

<details>
<summary>Hint 1</summary>

Do not expand ranges. For each message in the view, ask whether any range contains its number.
</details>

<details>
<summary>Hint 2</summary>

`*` depends on the view, so resolve it when you select, not when you parse.
</details>

### Pitfalls

- `seq - 1` when `seq` is 0.
- Accepting `0`: the grammar says `nz-number`.

### Go further

Coalesce your ranges before matching. When would it matter?

## Stage 9: Message bytes as literals (`body`)

### Goal

`BODY[]`, `HEADER`, `TEXT`, `HEADER.FIELDS`, partial fetches, and the implicit `\Seen` (**R19**, **R20**).

### Concepts

- **The literal promises a length.** You announce `{n}` before you send, so you must know `n` first, and then deliver exactly `n` bytes. If the file cannot supply them, the only honest thing left is to close the connection.
- **Ranges of a file.** Every section except `HEADER.FIELDS` is one contiguous range. Find where the header ends, then [`seek`](https://doc.rust-lang.org/std/io/trait.Seek.html) and copy through a fixed buffer, for example with [`Read::take`](https://doc.rust-lang.org/std/io/trait.Read.html#method.take) and [`std::io::copy`](https://doc.rust-lang.org/std/io/fn.copy.html).
- **`PEEK`.** Reading normally marks a message as read. A client that only previews says `.PEEK`.

A boundary you might give `message.rs`:

```rust
pub enum Section {
    Full,
    Header,
    Text,
    HeaderFields(Vec<String>),
}
```

### Steps

1. Extend the item parser with sections and `<start.count>`.
2. Find the header's end by scanning in chunks. The `CRLF CRLF` can straddle two chunks.
3. For `HEADER.FIELDS`, group each field with its continuation lines, then filter by name.
4. Clip partial ranges to the section's length with arithmetic that cannot underflow.
5. Set `\Seen` before writing the reply, so that `FLAGS` in it is up to date. Save the state file.
6. **Never write to the socket while holding the mailbox lock.** Lock, copy out what you need (path, size, flags), unlock, then send.

### Check

```console
$ curl -s "imap://127.0.0.1:1143/INBOX;UID=1" --user alice:secret
From: bob@example.org
Subject: hello

Hi Alice.
$ curl -s "imap://127.0.0.1:1143/INBOX;UID=1;SECTION=HEADER.FIELDS%20(SUBJECT)" --user alice:secret
Subject: hello

```

Run the harness with `--stage body`.

### Hints

<details>
<summary>Hint 1</summary>

To find a four-byte pattern across chunk boundaries you need only remember how much of it you have matched so far, or the last three bytes seen.
</details>

<details>
<summary>Hint 2</summary>

Wrap the socket in a [`BufWriter`](https://doc.rust-lang.org/std/io/struct.BufWriter.html) and flush once per command, or once per message. Many small writes make `FETCH` crawl.
</details>

### Pitfalls

- Reading a file into a `String`: mail need not be UTF-8.
- Forgetting the space between a literal and the next item.

### Go further

Add `BODY.PEEK[HEADER.FIELDS.NOT (...)]`.

## Stage 10: `STORE` (`store`)

### Goal

Change flags and keep them across restarts (**R21**, **R22**).

### Concepts

- **A set of five.** A struct of booleans or a bit set both work; print in the fixed order.
- **Durability before acknowledgement.** When the client reads `OK`, the change must already be in the file.

### Steps

1. Parse the action (`FLAGS`, `+FLAGS`, `-FLAGS`, `.SILENT`) and the flags, with or without parentheses. Check all flags before changing any message.
2. Apply to the shared mailbox, save once, update this session's view, unlock, reply.
3. Refuse in a read-only mailbox.

### Check

```console
$ printf 'a1 LOGIN alice secret\r\na2 SELECT INBOX\r\na3 STORE 1 +FLAGS (\\Flagged)\r\na4 LOGOUT\r\n' | nc 127.0.0.1 1143 | grep FETCH
* 1 FETCH (FLAGS (\Flagged \Seen))
```

`\Seen` is there if you ran the `curl` check in stage 9. Restart the server and fetch the flags again. Run the harness with `--stage store`.

### Hints

<details>
<summary>Hint 1</summary>

If you save the whole state on every change, saving is trivially correct. Measure before optimising.
</details>

### Pitfalls

- Saving once per message inside the loop.

### Go further

Call [`File::sync_all`](https://doc.rust-lang.org/std/fs/struct.File.html#method.sync_all) before the rename. What does it protect against that the rename alone does not?

## Stage 11: `EXPUNGE`, `CLOSE`, `UNSELECT` (`expunge`)

### Goal

Remove `\Deleted` messages, announcing the right numbers (**R23**, **R24**).

### Concepts

- **Numbers shift while you report them.** Deleting message 2 makes message 3 into message 2 before the next line is sent.
- **Two phases of deletion.** `STORE \Deleted` marks; `EXPUNGE` removes. `CLOSE` removes quietly, `UNSELECT` not at all. Compare POP3's `UPDATE`.

### Steps

1. Write one function that compares the session's view with the mailbox and produces `EXPUNGE` lines while updating the view. Test it with nothing but vectors of UIDs; stage 12 builds on it.
2. `EXPUNGE`: delete the files of flagged messages, drop their entries, save, then report.
3. `UID EXPUNGE`, `CLOSE`, `UNSELECT` and the read-only rules.
4. A file already gone is fine; one that cannot be deleted stays in the mailbox and the command is `NO`.

### Check

Deliver two more messages with copies of the first, mark 1 and 3, and expunge: you should see `* 1 EXPUNGE` then `* 2 EXPUNGE`. Run the harness with `--stage expunge`.

### Hints

<details>
<summary>Hint 1</summary>

Walk the view from the front. When you remove the element at an index, the next one is now at that same index.
</details>

### Pitfalls

- Never reusing a UID includes the highest one: `uidnext` only grows.

### Go further

`UID EXPUNGE` exists for offline clients. Construct the situation where plain `EXPUNGE` loses a message the user wanted.

## Stage 12: Tell each session what changed (`updates`)

### Goal

Two sessions and `postbox` can all work on one mailbox (**R25**, **R26**).

### Concepts

- **Views diverge.** The mailbox is the truth; each view is what one client believes. Only particular responses may change a client's belief, and only at particular moments.
- **Polling.** Nothing wakes your session thread when another one changes something. The next `NOOP` notices, which is allowed and simple. (`IDLE` would change that.)
- **Gone but still numbered.** During `FETCH` you may not renumber, so a removed message is skipped and admitted with `[EXPUNGEISSUED]`.

### Steps

1. Make `NOOP`, `CHECK` and `EXPUNGE` synchronise, then send expunges, `EXISTS` and changed flags in that [order](SPEC.md#changes-made-by-others).
2. In `FETCH` and `STORE`, detect messages that are in the view but no longer in the mailbox, or whose file has vanished.
3. Check your lock discipline again with one client that fetches a large message and never reads.

### Check

Open two `nc` sessions, log in and select in both. In one, `b1 STORE 1 +FLAGS (\Answered)`. In the other, `a1 NOOP` shows:

```text
* 1 FETCH (UID 1 FLAGS (\Answered \Seen))
a1 OK NOOP completed
```

(with whatever other flags message 1 has). Run the harness with `--stage updates`.

### Hints

<details>
<summary>Hint 1</summary>

Compare the view with a snapshot of the mailbox taken under the lock; produce the lines after releasing it.
</details>

<details>
<summary>Hint 2</summary>

Messages new to a view always have higher UIDs than everything in it, so they go at the end.
</details>

### Pitfalls

- Sending `EXISTS` before the `EXPUNGE` lines: the count would be wrong for the client.

### Go further

Implement `IDLE` using a [`Condvar`](https://doc.rust-lang.org/std/sync/struct.Condvar.html) or channels. What must still be polled?

## Stage 13: `APPEND` (`append`)

### Goal

Clients can add messages: drafts, sent mail (**R27**).

### Concepts

- **Refuse before the data.** This is the payoff of synchronizing literals. Your reader must let you inspect the command so far before it sends `+`.
- **Claiming a file name.** `postbox` may take the same number at the same moment. You solved this in tutorial 24: a step that *fails* when the name is taken, such as [`hard_link`](https://doc.rust-lang.org/std/fs/fn.hard_link.html), lets you try the next.
- **Don't buffer 10 MB per client.** Stream the literal into a file under `spool/tmp/`. A guard whose `Drop` removes that file covers every early return.

### Steps

1. Treat the message literal of `APPEND` specially: parse mailbox, flags and date, run the checks in the [table](SPEC.md#append), and only then send `+`.
2. Copy exactly `n` bytes to the temporary file, watching for NUL. Then read the rest of the line.
3. Set the date with [`File::set_modified`](https://doc.rust-lang.org/std/fs/struct.File.html#method.set_modified). Parse it with [`jiff`](https://docs.rs/jiff) (`strptime`).
4. Link into the mailbox, add the entry with its flags, save, and reply with `APPENDUID`.
5. If the mailbox is selected, report changes first.

### Check

```console
$ printf 'From: alice@example.com\r\nSubject: draft\r\n\r\nlater\r\n' > draft.eml
$ curl -s -T draft.eml "imap://127.0.0.1:1143/INBOX" --user alice:secret
$ curl -s "imap://127.0.0.1:1143/INBOX;UID=2" --user alice:secret
From: alice@example.com
Subject: draft

later
```

Your UID depends on what you appended and expunged before. Run the harness with `--stage append`.

### Hints

<details>
<summary>Hint 1</summary>

A successful synchronise would number your new file without its flags. Do the link and the entry under one lock of the mailbox.
</details>

<details>
<summary>Hint 2</summary>

Take the size and modification time for the entry **after** setting the date.
</details>

### Pitfalls

- Using `rename` to claim the number: it replaces an existing message without a word.
- Leaving temporary files behind when the client disconnects.

### Go further

Accept `APPEND` of several messages in one command ([RFC 3502](https://www.rfc-editor.org/rfc/rfc3502)).

## Stage 14: Limits, timeouts, shutdown, configuration (`finish`)

### Goal

Make it production grade (**R28** to **R31**).

### Concepts

- **A deadline is not a socket timeout.** `set_read_timeout` restarts on every byte. Keep an [`Instant`](https://doc.rust-lang.org/std/time/struct.Instant.html) for the whole command and give each read only the time left.
- **Noticing Ctrl-C.** A thread blocked in `read` sees nothing. Either read with short timeouts and check a flag, or keep a clone of each socket and [`shutdown`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.shutdown) its read side from the main thread. Either way the session thread sends `BYE` itself.
- **Absent is not default.** To let a file supply a value, the command line field must be an `Option`.

### Steps

1. Count active sessions with a guard that decrements on `Drop`. Turn extra connections away with `BYE`.
2. Add both deadlines and a write timeout.
3. Install a [`ctrlc`](https://docs.rs/ctrlc) handler, stop accepting, tell sessions, wait for them (with a bound), exit 0.
4. Add the TOML file with `deny_unknown_fields`, merge with flags and environment, and validate the result.
5. Review every `unwrap`, `expect`, index and arithmetic operation on client input.

### Check

Run the whole harness with no `--stage`. Then the full chain from earlier tutorials: send mail to `postbox` with `missive` (tutorial 26) or `curl`, and read it here.

```console
$ postbox serve --domain example.com --spool spool --port 2525 &
$ printf 'From: bob@example.org\r\nSubject: hello\r\n\r\nHi Alice.\r\n' > msg.eml
$ curl -s smtp://127.0.0.1:2525/laptop --mail-from bob@example.org --mail-rcpt alice@example.com -T msg.eml
$ curl -s "imap://127.0.0.1:1143" --user alice:secret -X "STATUS INBOX (MESSAGES)"
* STATUS INBOX (MESSAGES 2)
```

The last command reports one more message than before (your count may differ).

### Hints

<details>
<summary>Hint 1</summary>

With `clap`'s `env` feature, an `Option<T>` field already gives "flag, else environment". `.or(file_value).unwrap_or(default)` does the rest.
</details>

<details>
<summary>Hint 2</summary>

To wake a blocked `accept`, connect to your own listener once after setting the flag.
</details>

### Pitfalls

- Restarting the deadline when a partial line arrives.
- Exit status 1, not 2, for a bad configuration value.

### Go further

- Try a graphical mail client and watch which command it sends that you lack. `ENVELOPE` and `BODYSTRUCTURE` are the usual ones.
- Add `SEARCH` with `UNSEEN`, `SUBJECT` and `UID`.
- Run `maildrop` on the same spool and delete over POP3 while an IMAP session is selected.
