# 22. POP3 client: guide

Eighteen stages. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R6** refer to it.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new popr
```

```bash
cd popr
```

Add these dependencies to `Cargo.toml`:

```toml
[dependencies]
anyhow = "1.0.105"
clap = { version = "4.6.10", features = ["derive", "env"] }
ctrlc = { version = "3.5.4", features = ["termination"] }
env_logger = "0.11.13"
log = "0.4.35"
md-5 = "0.11.0"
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
| [`md-5`](https://docs.rs/md-5) | The digest for `APOP` (stage 12). Hashing is not what you are here to learn |
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | The configuration file (stage 17) |
| [`ctrlc`](https://docs.rs/ctrlc) | Running your code on Ctrl-C (stage 18) |

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs       parse arguments, set up logging, call the library, choose the exit code
  lib.rs        declares the modules
  wire.rs       reading lines and multi-line responses
  reply.rs      what a status line or a listing line means
  session.rs    the POP3 session and its states
  fetch.rs      saving messages
  shell.rs      the interactive commands
  config.rs     settings and precedence
  error.rs      one error type
```

Keep the package name `popr`.

To run the harness, stay in the Draugr repository and point it at your binary:

```bash
cargo run -p draugr-harness -- 22 --bin /path/to/popr/target/debug/popr --stage banner
```

`--stage` runs every stage up to and including the one named, so earlier work stays checked. Run `cargo build` in your project first.

Run these in your project as you go, not only at the end:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

### Playing the server

For most checks, `nc` is the server and you type its lines. Start it with:

```bash
nc -l 127.0.0.1 1110
```

Some versions of netcat want `nc -l -s 127.0.0.1 -p 1110`. What you type is sent with a bare LF, and POP3 wants CR LF. If your `nc` has a `-c` flag that converts them (macOS does; on others look for `-C`), use it. The checks below assume you do.

## Stage 1: Read the greeting and leave (`banner`)

### Goal

`popr banner` connects, prints the greeting, says `QUIT` and exits (**R1** to **R4**).

### Concepts

- **The server speaks first.** A client that sends before reading the greeting is talking over it.
- **Exit statuses are an interface.** Scripts read them. Look at [Errors and exit codes](SPEC.md#errors-and-exit-codes) now, and make your error type able to say which one applies.
- **A name may have several addresses.** See [`ToSocketAddrs`](https://doc.rust-lang.org/std/net/trait.ToSocketAddrs.html) and [`TcpStream::connect_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.connect_timeout), which takes one address.

### Steps

1. Define the command line with `clap`'s derive API: `--version`, `--help`, the `banner` subcommand, and `--host`, `--port` and `--timeout` with their environment variables and ranges. Make them usable after the subcommand (look up `global`).
2. Turn on `env_logger`, at `warn` when `RUST_LOG` is unset.
3. Make `main` return an [`ExitCode`](https://doc.rust-lang.org/std/process/struct.ExitCode.html).
4. Resolve, try each address in turn, and set the read and write timeouts on the stream.
5. Read one line, print the text after `+OK `, send `QUIT`, read the reply. A [`BufReader`](https://doc.rust-lang.org/std/io/struct.BufReader.html) is enough for now.

### Check

In one terminal run `nc -c -l 127.0.0.1 1110`. In another:

```bash
popr banner --port 1110
```

Type `+OK hello from nc` in the first and press Return. `popr` prints `hello from nc`, and `nc` shows `QUIT`. Type `+OK bye`; both finish.

Run the harness with `--stage banner`.

### Hints

<details>
<summary>Hint 1</summary>

`clap` uses exit status 2 for its own usage errors, which is what the spec wants. A range on a numeric argument is a [value parser](https://docs.rs/clap/latest/clap/macro.value_parser.html).
</details>

<details>
<summary>Hint 2</summary>

Keep the last connection error while you try addresses, so there is something to report if none works.
</details>

### Pitfalls

- Creating a second `BufReader` for the reply to `QUIT`. The first one may already have read it.
- `connect` without a timeout can hang for more than a minute.

### Go further

Accept `--host [::1]` with brackets as well as without.

## Stage 2: Frame lines and judge the status (`lines`)

### Goal

Greetings are accepted however they arrive, and everything that is not one is refused for the right reason (**R5** to **R9**).

### Concepts

- **A read is not a line.** One may bring half a status, another two responses and a half.
- **The buffer outlives the response.** Whatever follows the first CR LF is the start of the next one.
- **Bound what a peer can make you hold.** `read_until` keeps reading into your `Vec` as long as no LF appears.
- **Three different failures.** The stream ended (`incomplete`), the line is too long (`too large`), the line is not a status (`invalid`).

Read [Framing](SPEC.md#framing).

### Steps

1. Write your own line reader on top of [`BufRead`](https://doc.rust-lang.org/std/io/trait.BufRead.html), taking the limit as an argument. A shape to aim at:

   ```rust,ignore
   pub fn read_line<R: std::io::BufRead>(
       input: &mut R,
       limit: usize,
       line: &mut Vec<u8>,
   ) -> Result<(), Error> {
       todo!()
   }
   ```

   Because it takes any `BufRead`, you can test it with no socket: wrap a byte slice in a `BufReader` of capacity 1.
2. Parse a status line into a type that says whether it was `+OK` or `-ERR` and holds the text.
3. Define your error enum with `thiserror`: at least network, refused by the server, invalid, incomplete, too large, timed out and usage. Map each to an exit status in one place.
4. Replace control characters in server text before you print it.

### Check

Play the server again, and type `-ERR go away`:

```console
$ popr banner --port 1110
popr: error: server refused: go away
$ echo $?
3
```

The wording is yours; the server's text and the status are not. Run the harness with `--stage lines`.

### Hints

<details>
<summary>Hint 1</summary>

[`fill_buf` and `consume`](https://doc.rust-lang.org/std/io/trait.BufRead.html#tymethod.fill_buf) let you look at what is buffered, take up to the LF, and leave the rest.
</details>

<details>
<summary>Hint 2</summary>

`+OKAY` starts with `+OK`. Ask what the byte after the status is.
</details>

### Pitfalls

- Trimming the line with `trim`. It removes spaces that are part of the text, and accepts a bare LF as if it were CR LF.
- Converting to `String` while reading. Server bytes need not be UTF-8; [`String::from_utf8_lossy`](https://doc.rust-lang.org/std/string/struct.String.html#method.from_utf8_lossy) is for showing them.

### Go further

Test your reader with every possible split point of one input.

## Stage 3: Log in and count (`login`)

### Goal

`popr stat` logs in with `USER` and `PASS` and prints how much mail there is (**R10**, **R12**).

### Concepts

- **Strict turns.** Send a command, read its whole response, then send the next.
- **A state machine in the types.** A `STAT` before login is a bug. If logging in *consumes* one type and returns another, and only the second has a `stat` method, that bug cannot compile. This is the typestate pattern; [The Rust Book](https://doc.rust-lang.org/book/ch18-03-oo-design-patterns.html#encoding-states-and-behavior-as-types) shows it with blog posts.
- **Command injection.** A user name holding CR LF would be two commands. Check what goes into a command before you build it.

Read [Commands and replies](SPEC.md#commands-and-replies) and [States](SPEC.md#states).

### Steps

1. Add `-u`/`--user` and the `stat` subcommand. Take the password from `POPR_PASSWORD` for now.
2. Write one function that sends a command (one `write_all`, CR LF included) and returns the parsed status. Turn `-ERR` into your "refused" error.
3. Give the states types. For example:

   ```rust,ignore
   pub struct Connection { /* stream and buffered reader */ }
   pub struct Session { /* a Connection that has logged in */ }

   impl Connection {
       pub fn login(self, user: &str, password: &str) -> Result<Session, Error> {
           todo!()
       }
   }
   ```

4. Parse the two numbers after `+OK` in the `STAT` reply, ignoring anything after them.
5. Check user name and password before connecting.

### Check

Play the server and answer `+OK` to the greeting, `USER`, `PASS`; then `+OK 2 320`, then `+OK`:

```console
$ POPR_PASSWORD=secret popr stat --port 1110 -u mrose
messages: 2
octets: 320
```

Run the harness with `--stage login`.

### Hints

<details>
<summary>Hint 1</summary>

[`str::parse::<u64>`](https://doc.rust-lang.org/std/primitive.str.html#method.parse) accepts a leading `+`, which the grammar does not. Check for digits first.
</details>

### Pitfalls

- Sending `USER` and `PASS` in one write. It works with many servers and breaks with the rest.
- Leaving your "refused" message to say which command failed by printing the command. `PASS` holds the password.

### Go further

Log each command at `debug`, with the argument of `PASS` replaced by `****`.

## Stage 4: Find the password and keep it quiet (`password`)

### Goal

The password can come from a file, and never shows up in output or logs (**R2**, **R11**).

### Concepts

- **Command lines are public.** `ps` shows them to everyone on the machine, and shells keep them in history. Environment variables are better, files with tight permissions better still.
- **Logs outlive sessions.** `RUST_LOG=trace` must be safe to paste into a bug report.

Read [Passwords](SPEC.md#passwords).

### Steps

1. Add `--password-file`, and the order between it and `POPR_PASSWORD`.
2. Read at most a few hundred bytes of the file (look at [`Read::take`](https://doc.rust-lang.org/std/io/trait.Read.html#method.take)). Keep the bytes before the first LF, without one CR.
3. Validate: 1 to 248 printable ASCII bytes. Your error message must not quote the value.
4. Skip all of this for `banner`.
5. Consider a `Password` newtype whose `Debug` prints nothing secret.

### Check

```bash
printf 'secret\n' > mrose.password
```

```bash
chmod 600 mrose.password
```

```bash
popr stat --port 1110 -u mrose --password-file mrose.password
```

The fake server receives `PASS secret`. Run the harness with `--stage password`.

### Hints

<details>
<summary>Hint 1</summary>

Do not let `clap` hold the password itself: `#[derive(Debug)]` on your arguments would print it. It only needs to hold the file's path.
</details>

### Pitfalls

- `trim()` on the file's contents. A password may end in a space.

### Go further

On Unix, warn when the password file is readable by other users.

## Stage 5: When the server says no (`refusals`)

### Goal

A refusal ends the session properly and exits with status 3 (**R7**, **R10**, **R31**).

### Concepts

- **`-ERR` is an answer, not a broken connection.** Both sides still agree where they are, so you can say goodbye.
- **A broken reply is different.** If you cannot tell what the server said, you cannot tell what it will say next. Close.
- **The first error wins.** If the `QUIT` after a refusal fails too, report the refusal.

Read [How `popr` ends a session](SPEC.md#how-popr-ends-a-session). Stages 11 and 15 build on this table.

### Steps

1. Decide in one place what happens after each kind of failure. An enum method such as "can the session still be used?" keeps this honest.
2. Send `QUIT` after `-ERR` to `USER`, `PASS` or `STAT`, ignoring its outcome.
3. When `QUIT` fails after successful work that removed nothing, log a warning and succeed.

### Check

Answer `-ERR no such mailbox` to `USER`. `popr` sends `QUIT` and no `PASS`. Run the harness with `--stage refusals`.

### Hints

<details>
<summary>Hint 1</summary>

If `login` consumes the connection, it has to do its own `QUIT` before returning the error.
</details>

### Pitfalls

- Sending `QUIT` from a `Drop` implementation. It then runs after errors where the spec says it must not, and stage 15 will punish you for it.

### Go further

Recognise the `[IN-USE]` and `[LOGIN-DELAY]` response codes and add advice to your message.

## Stage 6: List the messages (`list`)

### Goal

`popr list` and `popr list N` print sizes (**R13**).

### Concepts

- **Multi-line responses** end with a line holding only `.`, and only follow `+OK`. After `-ERR` there is nothing more to read; if you wait for a dot, you wait until the timeout.
- **One command, two shapes.** `LIST` answers with many lines, `LIST 2` with one.
- **A count is a claim.** The server's `+OK 2 messages` is text for people. Count lines, and stop at your own limit.

Read [LIST](SPEC.md#list).

### Steps

1. Add the `list` subcommand with an optional number from 1 to 4294967295.
2. After `+OK`, read lines (limit 512) until `.`. Parse each as a scan listing and collect them, up to 100000.
3. Parse the single-line form with the same function.
4. Print with a buffered, locked [`stdout`](https://doc.rust-lang.org/std/io/fn.stdout.html), and report write errors.

### Check

```console
$ popr list --port 1110 -u mrose
1 120
2 200
```

Here you type `1 120`, `2 200` and `.` after the `+OK` to `LIST`. Run the harness with `--stage list`.

### Hints

<details>
<summary>Hint 1</summary>

[`split_ascii_whitespace`](https://doc.rust-lang.org/std/primitive.str.html#method.split_ascii_whitespace) gives the fields. Extra ones are allowed here.
</details>

### Pitfalls

- `println!` panics if standard output is a closed pipe, as in `popr list | head -1`.

### Go further

Print a total line to standard error.

## Stage 7: List the unique ids (`uidl`)

### Goal

`popr uidl` and `popr uidl N` print ids, and refuse bad ones (**R14**).

### Concepts

- **Numbers are per session.** Message 1 today may be another message tomorrow. The unique-id is how you know what you already have.
- **Optional commands.** A server may answer `-ERR` to `UIDL`. That is a refusal like any other.

Read [UIDL](SPEC.md#uidl).

### Steps

1. Add the subcommand. Reuse your listing reader, with a different line parser.
2. Accept an id of 1 to 70 bytes in `0x21` to `0x7E`, and nothing after it.

### Check

As in stage 6, typing `1 whqtswO00WBw418f9t5JxYwZ` and `.`. Run the harness with `--stage uidl`.

### Hints

<details>
<summary>Hint 1</summary>

A generic function that takes the line parser as a closure, or a small trait, saves writing the loop twice. [`u8::is_ascii_graphic`](https://doc.rust-lang.org/std/primitive.u8.html#method.is_ascii_graphic) is exactly the range.
</details>

### Pitfalls

- Turning the line into text with a lossy conversion before checking it. Check the bytes.

## Stage 8: Print a message (`show`)

### Goal

`popr show N` writes a message, byte for byte, while it is still arriving (**R15**, **R16**).

### Concepts

- **Dot-stuffing.** Read [Multi-line responses](SPEC.md#multi-line-responses) until you can say what the lines `.`, `..` and `..x` each mean.
- **A line ends at CR LF only.** A lone LF is data. A `.` after it is not the start of a line. Programs that disagree on this can be tricked into reading one message as two, which is how [SMTP smuggling](https://sec-consult.com/blog/detail/smtp-smuggling-spoofing-e-mails-worldwide/) works.
- **Streaming.** A message with attachments can be large. Pass each line on; keep none.

### Steps

1. Write the message reader: it reads from your buffered input and writes to any [`Write`](https://doc.rust-lang.org/std/io/trait.Write.html).

   ```rust,ignore
   pub fn read_message<R: std::io::Read, W: std::io::Write>(
       input: &mut std::io::BufReader<R>,
       output: &mut W,
       max_size: u64,
   ) -> Result<u64, Error> {
       todo!()
   }
   ```

2. Your line reader stops at LF. Decide what to do when that LF has no CR before it, and remember that the next piece is then *not* the start of a line.
3. Add the `show` subcommand.
4. Arrange for output to reach the terminal without waiting for the end of the message, and without one system call per line when the data comes fast.

Test this function hard: it is the heart of the program. Feed it through a `BufReader` of capacity 1.

### Check

Play the server, answer `RETR 1` with:

```text
+OK
Subject: dots

..one dot
..
.
```

`popr` prints `Subject: dots`, an empty line, `.one dot` and `.`. Run the harness with `--stage show`.

### Hints

<details>
<summary>Hint 1</summary>

You need one piece of state between pieces: was the last one ended by CR LF?
</details>

<details>
<summary>Hint 2</summary>

A good moment to flush is when nothing more is waiting in the input buffer; [`BufReader::buffer`](https://doc.rust-lang.org/std/io/struct.BufReader.html#method.buffer) shows what is.
</details>

### Pitfalls

- Comparing with `".\n"` or using `lines()`. Both rewrite line endings.
- A CR and its LF can arrive in different reads.

### Go further

Read [`std::io::Stdout`](https://doc.rust-lang.org/std/io/struct.Stdout.html)'s notes on buffering, and measure `popr show` of a 50 MiB message into `/dev/null`.

## Stage 9: Cut off, too long, too big (`limits`)

### Goal

Every truncated or oversized message is reported, and memory stays bounded (**R8**, **R9**, **R18**).

### Concepts

- **The end marker is the only proof of completeness.** A closed connection is not the end of a message.
- **Two limits.** One per line, to bound memory; one per message, to bound disk and patience.

### Steps

1. Add `--max-size` with `POPR_MAX_SIZE`.
2. Give data lines their own limit of 1048576 bytes, CR LF included.
3. Count the bytes you output, not the stuffed bytes you read.
4. After any of these errors, close without `QUIT`: the rest of the message is still coming.

### Check

Answer `RETR 1` with `+OK` and one line, then stop `nc` with Ctrl-C. `popr` reports `incomplete` and exits 1. Run the harness with `--stage limits`.

### Hints

<details>
<summary>Hint 1</summary>

The limit on a line has to apply while it is being collected, not after you have it all. A lone LF does not reset it.
</details>

### Pitfalls

- Adding to a counter that can overflow. See [`saturating_add`](https://doc.rust-lang.org/std/primitive.u64.html#method.saturating_add).

## Stage 10: Read only the top (`top`)

### Goal

`popr top N -n K` prints the header and `K` body lines (**R17**).

### Concepts

- **The same framing, a shorter message.** `TOP` answers exactly like `RETR`.

Read [TOP](SPEC.md#top).

### Steps

1. Add the subcommand and its `-n`/`--lines` flag, default 0.
2. Reuse the message reader.

### Check

```bash
popr top 1 -n 2 --port 1110 -u mrose
```

The fake server receives `TOP 1 2`. Run the harness with `--stage top`.

### Hints

<details>
<summary>Hint 1</summary>

If this takes more than a few lines, your `show` code is doing too much in one function.
</details>

### Go further

Write `popr headers N`, which prints only the `From`, `Date` and `Subject` fields. Folded header lines start with a space or a tab (RFC 5322 [section 2.2.3](https://www.rfc-editor.org/rfc/rfc5322#section-2.2.3)).

## Stage 11: Delete, all or nothing (`delete`)

### Goal

`popr delete 1 2` removes both messages or neither, and says so only when it is true (**R19**, **R20**, **R31**).

### Concepts

- **`DELE` marks, `QUIT` commits.** Until then, `RSET` undoes and a lost connection undoes.
- **The uncertain outcome.** You sent `QUIT` and the connection died. Did the server remove the messages? You cannot know, and the honest program says so. Every system that commits over a network has this case.

Read [Deleting](SPEC.md#deleting).

### Steps

1. Add the subcommand with one or more numbers.
2. Drop repeats, keeping the first of each.
3. Track on the session whether anything is marked. After `-ERR`, that decides whether `RSET` comes before `QUIT`.
4. Make `quit` consume the session and report what happened: accepted, refused, or unknown.
5. Print only after acceptance.

### Check

```console
$ popr delete 1 9 --port 1110 -u mrose
popr: error: server refused: cannot delete message 9: no such message
```

Answer `-ERR no such message` to `DELE 9`; the fake server then receives `RSET` and `QUIT`. Run the harness with `--stage delete`.

### Hints

<details>
<summary>Hint 1</summary>

A method that takes `self` leaves no session behind to send another command on.
</details>

### Pitfalls

- Reporting the unknown case as failure *or* success. The message must contain `unknown`.

### Go further

Add `--dry-run`, which lists what would be deleted using `TOP`.

## Stage 12: Log in without sending the password (`apop`)

### Goal

`--apop` answers the greeting's challenge with a digest (**R21**).

### Concepts

- **Challenge and response.** The server sends something new each time; you prove you know the secret by hashing it with the challenge. Capturing one answer does not help with the next session.
- **What it does not do.** MD5 is broken, the mail is still readable on the way, and a captured exchange allows guessing. APOP is better than `PASS`, and much worse than TLS.

Read [APOP](SPEC.md#apop).

### Steps

1. Keep the greeting text in your connection type.
2. Find the timestamp: first `<`, then the first `>` after it, brackets included.
3. Hash timestamp then password with `md5::Md5` (see the [`Digest` trait](https://docs.rs/md-5)), and write the 16 bytes as 32 lower-case hex digits.
4. Test against the example in RFC 1939 before you test against anything else.

### Check

Start the fake server, type `+OK ready <1896.697170952@dbc.mtview.ca.us>`, and run:

```bash
POPR_PASSWORD=tanstaaf popr stat --apop --port 1110 -u mrose
```

It sends `APOP mrose c4c9334bac560ecc979e58001b3e22fb`. Run the harness with `--stage apop`.

### Hints

<details>
<summary>Hint 1</summary>

`{:02x}` formats one byte. Fold the sixteen into a `String`, or `write!` them into one.
</details>

### Pitfalls

- Stripping the angle brackets. They are part of what is hashed.
- Falling back to `PASS` when there is no timestamp. An attacker could remove it to get your password.

## Stage 13: Keep the password off the network (`cleartext`)

### Goal

`popr` refuses to send a password to another machine unless told to (**R22**).

### Concepts

- **Secure by default.** The safe behavior needs no flag; the risky one asks for it by name.
- **Loopback** traffic never leaves the machine. [`IpAddr::is_loopback`](https://doc.rust-lang.org/std/net/enum.IpAddr.html#method.is_loopback) tells you.

Read [Cleartext passwords](SPEC.md#cleartext-passwords).

### Steps

1. Separate resolving from connecting.
2. Add `--allow-cleartext`. Before connecting, apply the rule to **all** resolved addresses.
3. Do not apply it to `banner` or `--apop`.

### Check

`192.0.2.1` is an address reserved for documentation; nothing answers it.

```console
$ POPR_PASSWORD=secret popr stat -u mrose --host 192.0.2.1
popr: error: refusing to send a password in cleartext to 192.0.2.1:110 (use --apop or --allow-cleartext)
```

Run the harness with `--stage cleartext`.

### Hints

<details>
<summary>Hint 1</summary>

[`Iterator::all`](https://doc.rust-lang.org/std/iter/trait.Iterator.html#method.all) returns `true` for no items. Handle an empty list of addresses first.
</details>

## Stage 14: Download what you do not have (`fetch`)

### Goal

`popr fetch DIR` saves new messages, and a failure never leaves a partial file (**R23**, **R24**).

### Concepts

- **Names from strangers.** A unique-id may be `../x`. Never join an outside string to a path without rewriting it.
- **Atomic replacement.** Write under a temporary name in the same directory, [`sync_all`](https://doc.rust-lang.org/std/fs/struct.File.html#method.sync_all), then [`rename`](https://doc.rust-lang.org/std/fs/fn.rename.html). A reader sees the whole file or no file.
- **The directory is the record.** What you have is what is there; no separate list can disagree with it.

Read [Fetching](SPEC.md#fetching).

### Steps

1. Write the function from unique-id to file name, and test it with the table in the spec.
2. Create the directory, log in, send `UIDL`, and read the **whole** listing before sending anything else.
3. For each entry whose file is missing, `RETR` into a temporary file, then rename. Your message reader already writes to any `Write`.
4. Remove the temporary file on every failure path. A small guard type with [`Drop`](https://doc.rust-lang.org/std/ops/trait.Drop.html) does it once for all of them.
5. Print each new file name.

### Check

With a fake server offering `1 a1` to `UIDL` and one line to `RETR 1`:

```console
$ popr fetch inbox --port 1110 -u mrose
a1.eml
$ ls inbox
a1.eml
```

Run it again with the same `UIDL` answer: no `RETR` is sent. Run the harness with `--stage fetch`.

### Hints

<details>
<summary>Hint 1</summary>

[`OpenOptions::create_new`](https://doc.rust-lang.org/std/fs/struct.OpenOptions.html#method.create_new) refuses to write through something that is already there. Put your process id in the temporary name.
</details>

<details>
<summary>Hint 2</summary>

A guard that deletes on drop needs a way to be told that the rename happened.
</details>

### Pitfalls

- Creating the final file and writing into it. Interrupt it once, and the next run believes you have the message.
- Writing to the file line by line without a [`BufWriter`](https://doc.rust-lang.org/std/io/struct.BufWriter.html), or dropping one without `flush`, which hides errors.

### Go further

Deliver into a [Maildir](https://cr.yp.to/proto/maildir.html) instead of a flat directory.

## Stage 15: Delete only what is safe (`fetch-delete`)

### Goal

`--delete` empties the maildrop without ever being able to lose a message (**R20**, **R25**, **R31**).

### Concepts

- **Order matters.** Save, sync, rename, then `DELE`. Any other order has a moment where the only copy is in your memory.
- **Failing safe.** After a crash or a lost line, the server still has the mail and you have some files. The next run sorts it out. Duplicated work is acceptable; lost mail is not.

### Steps

1. Add the flag. Send `DELE` after each file is in place, and for files you already had.
2. Check your failure paths against [How `popr` ends a session](SPEC.md#how-popr-ends-a-session): a server `-ERR` means `RSET`; a broken stream or a disk error means close without `QUIT`.
3. Report `QUIT`'s outcome as in stage 11.

### Check

Give the fake server two messages and close `nc` in the middle of the second. It never receives `QUIT`, and `inbox` holds the first message only. Run the harness with `--stage fetch-delete`.

### Hints

<details>
<summary>Hint 1</summary>

If stage 5 put the decision in one place, this stage is mostly already done.
</details>

### Pitfalls

- A `?` that returns early from the loop is fine only if nothing commits behind your back on the way out.

## Stage 16: Many commands, one session (`shell`)

### Goal

`popr shell` reads commands from standard input and runs them in one session (**R26**, **R27**).

### Concepts

- **The state now lives across commands.** Marks collect until `quit` commits them or something discards them.
- **End of input is not consent.** A script that died halfway must not delete anything.
- **Parse, then act.** Turn each line into an enum before anything is sent. A bad line then cannot reach the server.

Read [Shell](SPEC.md#shell).

### Steps

1. Read lines from a locked [`stdin`](https://doc.rust-lang.org/std/io/fn.stdin.html), with a limit of 1024 bytes. A longer line is thrown away whole.
2. Parse into a `Command` enum, and test the parser on its own.
3. Run each with the functions you already have. After each, flush standard output.
4. Handle errors by kind: refusal, carry on; anything else, stop.
5. At end of input: `RSET` if something is marked, then `QUIT`.

### Check

```console
$ popr shell --port 1110 -u mrose
dele 1
marked 1
rset
restored
quit
```

You answer the fake server's side as each command arrives. Run the harness with `--stage shell`.

### Hints

<details>
<summary>Hint 1</summary>

Your line reader from stage 2 works on any `BufRead`, standard input included, though you will want it to skip the rest of an oversized line.
</details>

### Pitfalls

- [`Stdin::lines`](https://doc.rust-lang.org/std/io/struct.Stdin.html#method.lines) has no length limit.

### Go further

Send `NOOP` every few minutes while waiting for input, so that the server's autologout does not fire. You will need a thread and a channel. Keep turns strict.

## Stage 17: A configuration file and precedence (`config`)

### Goal

Settings come from flags, the environment, a file and defaults, in that order (**R28**).

### Concepts

- **Keep "not given" distinct from "default".** If `clap` fills in a default, you can no longer tell whether the file should win. Use `Option` for every setting and apply defaults last.

Read [Configuration](SPEC.md#configuration).

### Steps

1. Add `--config` and `POPR_CONFIG`.
2. Deserialize into structs of `Option`s, with [`deny_unknown_fields`](https://serde.rs/container-attrs.html#deny_unknown_fields) on both levels.
3. Validate values from the file with the same rules as flags.
4. Merge into one `Settings` struct with no `Option` for anything that has a default.

### Check

```toml
# popr.toml
[client]
port = 1110
user = "mrose"
password_file = "mrose.password"
```

```bash
popr stat --config popr.toml
```

Run the harness with `--stage config`.

### Hints

<details>
<summary>Hint 1</summary>

[`Option::or`](https://doc.rust-lang.org/std/option/enum.Option.html#method.or) reads like the precedence rule. `clap`'s `env` already puts the flag above the variable.
</details>

### Pitfalls

- A boolean flag is always present as `false`. Combine it with the file's value deliberately.

## Stage 18: Silence and Ctrl-C (`patience`)

### Goal

A silent server ends in `timed out`; Ctrl-C ends at once, leaving no temporary file and committing nothing (**R29**, **R30**).

### Concepts

- **Idle timeout, not deadline.** The clock restarts whenever something arrives.
- **Two names for one thing.** A read timeout shows up as [`ErrorKind::WouldBlock`](https://doc.rust-lang.org/std/io/enum.ErrorKind.html) on Unix and `TimedOut` on Windows.
- **Ctrl-C runs on another thread.** Your handler cannot reach into the session, and does not need to: exiting closes the socket, and a socket closed without `QUIT` removes nothing. Only the temporary file needs your help.

### Steps

1. Map timeout errors to your "timed out" variant wherever you read or write.
2. Share the path of the current temporary file, if any, with the handler, for example in an [`Arc`](https://doc.rust-lang.org/std/sync/struct.Arc.html)`<`[`Mutex`](https://doc.rust-lang.org/std/sync/struct.Mutex.html)`<Option<PathBuf>>>`.
3. In the handler: remove the file, then [`exit(130)`](https://doc.rust-lang.org/std/process/fn.exit.html).
4. Finish the job: unit tests, a loopback integration test with a server thread, `clippy`, and a read through `popr --help`.

### Check

```bash
popr banner --port 1110 --timeout 3
```

Type nothing into the fake server. After three seconds `popr` reports `timed out`. Then run the whole harness:

```bash
cargo run -p draugr-harness -- 22 --bin /path/to/popr/target/debug/popr
```

### Hints

<details>
<summary>Hint 1</summary>

Hold the mutex while you create the file and record its path, and in the handler hold it while you remove the file and exit. There is then no moment in between.
</details>

### Pitfalls

- `exit` runs no destructors. Flush what matters before relying on it, and do not expect your guard from stage 14 to fire.

### Go further

- Add `CAPA` (RFC 2449 [section 5](https://www.rfc-editor.org/rfc/rfc2449#section-5)) and use it to explain what the server offers.
- In tutorial 25 you build the server for this client. In tutorial 52 you meet TLS; come back and add port 995.
