# 29. FTP server and client: guide

Seventeen stages. Stages 1 to 4 build the control connection, stages 5 to 8 add data connections and downloads, stages 9 to 12 complete the server, stages 13 to 16 write the client, and stage 17 makes it something you could leave running. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R9** refer to it.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new porter
```

```bash
cd porter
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
| [`clap`](https://docs.rs/clap) | Command line parsing, subcommands and environment variables |
| [`thiserror`](https://docs.rs/thiserror) | Error types for your library |
| [`anyhow`](https://docs.rs/anyhow) | Adding context to errors in the binary |
| [`log`](https://docs.rs/log), [`env_logger`](https://docs.rs/env_logger) | Diagnostics on stderr |
| [`jiff`](https://docs.rs/jiff) | Dates in listings and `MDTM` |
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | The configuration file |
| [`ctrlc`](https://docs.rs/ctrlc) | Running your code on Ctrl-C |

There is no FTP crate and no async runtime. Those are what you are writing.

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs       parse arguments, set up logging, call the library, choose the exit code
  lib.rs        declares the modules
  config.rs     flags, the configuration file and precedence
  server.rs     listening, accepting, counting and shutting down
  session.rs    one conversation and its state
  lines.rs      control lines: Telnet bytes, limits
  paths.rs      virtual paths and the root
  ascii.rs      line end conversion
  client.rs     replies, data connections, ls, get, put
```

To run the harness, stay in the Draugr repository and point it at your binary:

```bash
cargo run -p draugr-harness -- 29 --bin /path/to/porter/target/debug/porter --stage greet
```

`--stage` runs every stage up to and including the one named, so earlier work stays checked. Run `cargo build` in your project first. From stage 5 on, the harness starts your server with `--data-ports` naming a single port.

Run these in your project as you go:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

To talk to your server by hand, use `nc -c 127.0.0.1 2121` on macOS or `nc -C 127.0.0.1 2121` on Linux. The flag makes `nc` send CRLF when you press Enter.

For the checks below, make a folder to serve and a configuration file:

```bash
mkdir -p shared/docs
```

```bash
printf 'hello\n' > shared/notes.txt
```

```bash
printf '[server.users]\nalice = "wonderland"\n' > porter.toml
```

## Stage 1: Listen, greet, say goodbye (`greet`)

### Goal

`porter serve` listens, greets each client and answers `QUIT`, many clients at once (**R1** to **R3**).

### Concepts

- **The server speaks first.** The greeting is a [reply](SPEC.md#message-format) like any other.
- **One thread per session** suits FTP: a session is long, stateful and mostly waiting.

### Steps

1. Define the command line with `clap`'s derive API: `serve`, `ls`, `get` and `put`. Only `serve` needs to work, with `--host`, `--port` and `--root`. Accept `--config` too; the harness passes it from the next stages on, and you may ignore its contents until stage 3.
2. Check that the root is a directory, and remember its [canonical](https://doc.rust-lang.org/std/fs/fn.canonicalize.html) form. Bind, and log the address you actually got.
3. Accept in a loop and hand each connection to a thread. A failure in one session must not reach the others.
4. Send the greeting, read lines, answer `QUIT`, close.

### Check

```console
$ printf 'QUIT\r\n' | nc 127.0.0.1 2121
220 porter ready
221 Goodbye
```

### Hints

<details>
<summary>Hint 1</summary>

For now [`BufRead::read_until`](https://doc.rust-lang.org/std/io/trait.BufRead.html#method.read_until) is enough. You will replace it in the next stage.
</details>

### Pitfalls

- Logging to standard output. The client's `ls` and `get -o -` need it for data.

### Go further

Read [RFC 959 section 5.4](https://www.rfc-editor.org/rfc/rfc959#section-5.4): when may a server answer `120` before `220`?

## Stage 2: Read command lines of any shape (`commands`)

### Goal

Lines are read correctly however they arrive. `NOOP`, `SYST`, `FEAT`, `HELP` and `ABOR` work, and nonsense is refused (**R4**, **R5**).

### Concepts

- **[Framing](SPEC.md#framing)** of the control connection, including the limit of 4096 bytes.
- **Telnet.** FTP's control channel is defined as a Telnet terminal session, so bytes starting with `0xFF` are not part of your text.
- **A small state machine** is the reliable way to remove them: the next byte's meaning depends on what came before, and the two may arrive in different reads.

### Steps

1. Write a line reader that is fed chunks of bytes and hands back complete lines, or "too long". Keep it separate from the socket, so you can unit test it by splitting input at every position.
2. Remove Telnet commands as bytes go in. Think about what state has to survive between chunks.
3. After a line is too long, keep reading up to its LF without storing anything.
4. Split a line into keyword and argument as the [grammar](SPEC.md#message-format) says. Do not trim the argument.
5. Answer the commands. A multi-line reply is one string; send each reply with one `write_all`.

### Check

```console
$ printf 'syst\r\nFEAT\r\nHELLO\r\nQUIT\r\n' | nc 127.0.0.1 2121
220 porter ready
215 UNIX Type: L8
211-Features:
 EPRT
 EPSV
 MDTM
 REST STREAM
 SIZE
211 End
500 Unknown command
221 Goodbye
```

### Hints

<details>
<summary>Hint 1</summary>

Your reader has two inputs that matter: "here are some bytes" and "how far did you get". One read may hold several commands, so it must be able to stop after the first and be called again with the rest.
</details>

<details>
<summary>Hint 2</summary>

The states are: ordinary text; just saw `IAC`; just saw `IAC` and an option verb. The table in [framing](SPEC.md#framing) gives every transition.
</details>

### Pitfalls

- Converting each chunk to a `String` before splitting it. A UTF-8 character can be cut in two, and `0xFF` is never valid UTF-8.
- Counting the limit per read instead of per line.

### Go further

Feed your reader random bytes in a loop and assert that it never holds more than 4096 of them.

## Stage 3: Log users in (`login`)

### Goal

Users from the configuration file, and anonymous users if allowed, can log in. Everything else needs a login first (**R6**).

### Concepts

- **State changes what a command means.** `PASS` is only valid right after `USER`.
- **Not telling strangers which names exist**, and slowing down guessing ([RFC 2577](https://www.rfc-editor.org/rfc/rfc2577#section-5)).

### Steps

1. Read `[server.users]` from `--config` with `serde` and `toml`. Reject unknown keys. Add `--anonymous`.
2. Model the login state so that impossible combinations cannot be written down.
3. Make one place that decides, before any command runs, whether it is unknown, needs a login or is not implemented. The order is in [commands and replies](SPEC.md#commands-and-replies).
4. Count failures per connection.

### Check

```console
$ printf 'PWD\r\nUSER alice\r\nPASS wonderland\r\nSITE x\r\nQUIT\r\n' | nc 127.0.0.1 2121
220 porter ready
530 Please log in
331 Password required
230 Logged in
502 Command not implemented
221 Goodbye
```

Start the server with `--config porter.toml`.

### Hints

<details>
<summary>Hint 1</summary>

"The previous command was `USER`" is a piece of state that every other command destroys. [`Option::take`](https://doc.rust-lang.org/std/option/enum.Option.html#method.take) at the top of your dispatcher does that for free.
</details>

### Pitfalls

- Answering `530` at once for an unknown name and after a second for a wrong password. That tells the two apart again.
- Logging passwords.

### Go further

Store password hashes instead of passwords. Which crate would you trust for that, and why not write it yourself?

## Stage 4: Move around inside the root (`paths`)

### Goal

`PWD`, `CWD`, `CDUP`, `TYPE`, `MODE` and `STRU` work, and no path leaves the root (**R7**, **R8**).

### Concepts

- **A virtual file system.** The client's `/` is your `--root`. The current directory belongs to the session, so never call `set_current_dir`: it is one per process.
- **Two checks.** Resolving `..` as text stops `../..`; it does nothing against a symbolic link. For that you ask the file system where the path really is.

### Steps

1. Write a function that takes the current directory and an argument and returns the parts below the root. Make it pure and unit test it with hostile input.
2. Write a second one that turns those parts into a real path, only if it exists and really lies inside the root. Everything that touches the disk from now on goes through it. See [paths](SPEC.md#paths), and remember the `.porter-` names.
3. Implement the commands. Mind the quoting in `257`.

### Check

```console
$ printf 'USER alice\r\nPASS wonderland\r\nCWD docs\r\nPWD\r\nCWD ../../..\r\nPWD\r\nTYPE I\r\nQUIT\r\n' | nc 127.0.0.1 2121
220 porter ready
331 Password required
230 Logged in
250 Directory changed
257 "/docs" is the current directory
250 Directory changed
257 "/" is the current directory
200 Type set to I
221 Goodbye
```

### Hints

<details>
<summary>Hint 1</summary>

A `Vec<String>` of parts is easier to reason about than a `PathBuf`: `..` is `pop`, and an empty vector is the root.
</details>

<details>
<summary>Hint 2</summary>

[`Path::starts_with`](https://doc.rust-lang.org/std/path/struct.Path.html#method.starts_with) compares whole components, unlike `str::starts_with`. It only means something if both sides are canonical.
</details>

### Pitfalls

- [`Path::join`](https://doc.rust-lang.org/std/path/struct.Path.html#method.join) with an argument starting with `/` **replaces** the whole path.

### Go further

The check and the use of a path are two separate steps. What could someone with write access to the folder do in between?

## Stage 5: Offer a passive data connection (`passive`)

### Goal

`PASV` and `EPSV` open a listener and say where it is (**R9**).

### Concepts

- **The [second connection](SPEC.md#overview).** Its address travels as text inside a reply.
- **Port numbers as two bytes** in `227`, and as one number in `229`.
- **Firewalls** need to know which ports to open, hence `--data-ports`.

### Steps

1. Add `--data-ports`, parsed into a type that cannot hold a backwards range.
2. Keep the pending data setup in the session as an `enum`. Stage 12 adds its second variant.
3. Listen on the IP address of the control connection, on port `0` or on a free port from the range.
4. Handle `EPSV`'s arguments and the promise of `EPSV ALL`.
5. A new setup replaces the old one. With a range of one port, what must happen to the old listener first?

### Check

```console
$ printf 'USER alice\r\nPASS wonderland\r\nEPSV\r\nPASV\r\nEPSV 2\r\nQUIT\r\n' | nc 127.0.0.1 2121
220 porter ready
331 Password required
230 Logged in
229 Entering Extended Passive Mode (|||50000|)
227 Entering Passive Mode (127,0,0,1,195,80).
522 Network protocol not supported, use (1)
221 Goodbye
```

Start the server with `--data-ports 50000-50000` to see these numbers.

### Hints

<details>
<summary>Hint 1</summary>

[`TcpStream::local_addr`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.local_addr) gives the address the client reached. [`u16::to_be_bytes`](https://doc.rust-lang.org/std/primitive.u16.html#method.to_be_bytes) gives the two bytes.
</details>

### Pitfalls

- Advertising `0.0.0.0` when the server listens on every interface.

### Go further

A server behind NAT sees a private address. How do real servers cope, and why does `EPSV` not have the problem?

## Stage 6: Send directory listings (`list`)

### Goal

`LIST` and `NLST` work over passive connections (**R10**).

### Concepts

- **The [transfer sequence](SPEC.md#transfers-the-common-sequence)**: one command, two replies, with a connection in between. Every later transfer reuses it, so give it one home.
- **Accepting with a time limit.** [`TcpListener`](https://doc.rust-lang.org/std/net/struct.TcpListener.html) has no accept timeout. Think about non-blocking mode and a deadline.
- **Closing is the end marker.**

### Steps

1. Write the common sequence: take the setup, check the request, `150`, accept, move bytes, close, `226`. Everything that can be refused is refused before `150`.
2. Only accept from the control connection's IP address.
3. Build the listing as the [format](SPEC.md#list-and-nlst) says. Sort it. Leave out what the specification leaves out, using your function from stage 4.
4. Format dates from a file's modification time.

### Check

```console
$ curl -u alice:wonderland ftp://127.0.0.1:2121/
drwxr-xr-x 1 ftp ftp 0 Dec 26 2026 docs
-rw-r--r-- 1 ftp ftp 6 Dec 26 2026 notes.txt
```

Your dates will differ. Add `-v` to watch `curl` talk to your server: it is the best FTP debugger you have.

### Hints

<details>
<summary>Hint 1</summary>

[`jiff::Timestamp`](https://docs.rs/jiff/latest/jiff/struct.Timestamp.html) can be made from a [`SystemTime`](https://doc.rust-lang.org/std/time/struct.SystemTime.html) with `try_from`, is in UTC, and has a `strftime` method.
</details>

<details>
<summary>Hint 2</summary>

On some systems, including macOS, an accepted socket inherits the listener's non-blocking mode. Set it back.
</details>

### Pitfalls

- Sending `226` before the data connection is closed. A client may then think the listing ended early.
- One unreadable entry failing the whole listing.

### Go further

`LIST` output was never standardised. Read about [`MLSD`](https://www.rfc-editor.org/rfc/rfc3659#section-7), which was, and add it.

## Stage 7: Send files (`retrieve`)

### Goal

`RETR` sends any file, of any size, byte for byte in type `I` (**R11**).

### Concepts

- **Constant memory.** A fixed buffer, not `fs::read`.
- **Failure after `150`** still needs a reply, and the session must survive it.

### Steps

1. Refuse anything that is not a regular file inside the root.
2. Copy in pieces. Decide which errors are the disk's (`451`) and which the network's (`426`).
3. Set write and read timeouts on the data connection.
4. Handle the case where nobody connects: `425` after `data-timeout`. Add that flag.

### Check

```console
$ curl -s -u alice:wonderland ftp://127.0.0.1:2121/notes.txt
hello
```

Try a large file, and compare:

```bash
head -c 100000000 /dev/urandom > shared/big
```

```bash
curl -s -u alice:wonderland -o copy ftp://127.0.0.1:2121/big && cmp copy shared/big && echo same
```

### Hints

<details>
<summary>Hint 1</summary>

[`std::io::copy`](https://doc.rust-lang.org/std/io/fn.copy.html) does the loop, but cannot tell you which side failed, and stage 11 has to change the bytes on the way. A loop of your own is worth it.
</details>

### Pitfalls

- A single `write` instead of `write_all`.

### Go further

Watch memory use with `/usr/bin/time -l` (macOS) or `-v` (Linux) while serving a huge file.

## Stage 8: Sizes, times and resuming (`resume`)

### Goal

`SIZE`, `MDTM` and `REST` work, so a client can continue a broken download (**R12**, **R13**).

### Concepts

- **Extensions** announce themselves in `FEAT`, which you already send.
- **A command that only takes effect later.** `REST` changes the next transfer.

### Steps

1. Implement `SIZE` and `MDTM`.
2. Keep the offset in the session. Decide exactly where it is taken, so that no path through your transfer code leaves it behind.
3. Seek before copying, after checking the rules in the [table](SPEC.md#size-mdtm-rest).

### Check

```console
$ curl -s -u alice:wonderland -r 2- ftp://127.0.0.1:2121/notes.txt
llo
```

### Hints

<details>
<summary>Hint 1</summary>

The trait is [`Seek`](https://doc.rust-lang.org/std/io/trait.Seek.html). `curl -v` shows the `SIZE` and `REST` it sends for `-r`.
</details>

### Pitfalls

- Parsing the offset with a parser that accepts `+5`.

### Go further

Why does `SIZE` in type `A` make a server read the whole file?

## Stage 9: Receive files, all or nothing (`store`)

### Goal

`STOR` uploads a file, and a failed upload changes nothing (**R14**).

### Concepts

- **The missing end marker.** In stream mode a closed connection means "complete". A reset or a silence clearly does not.
- **Atomic replacement**: write elsewhere, then [rename](https://doc.rust-lang.org/std/fs/fn.rename.html).
- **A limit on what strangers can write.**

### Steps

1. Refuse anonymous users, and names that cannot be written, before `150`. The parent must be a real directory inside the root; the last part need not exist yet.
2. Write to a temporary file with a `.porter-` name that no other upload can share, in the same directory.
3. Count the bytes and stop at `--max-file-bytes`.
4. Rename only after a clean end. In every other case remove the temporary file. Only then reply.

### Check

```bash
printf 'quarterly figures\n' > report.txt
```

```bash
curl -s -u alice:wonderland -T report.txt ftp://127.0.0.1:2121/
```

```console
$ cat shared/report.txt
quarterly figures
```

### Hints

<details>
<summary>Hint 1</summary>

[`File::create_new`](https://doc.rust-lang.org/std/fs/struct.File.html#method.create_new) fails rather than reusing a file. A process id and a counter in an [`AtomicU64`](https://doc.rust-lang.org/std/sync/atomic/struct.AtomicU64.html) make a good name.
</details>

<details>
<summary>Hint 2</summary>

There are many ways to leave the receiving function early. Arrange your code so that cleaning up happens in one place, whatever went wrong.
</details>

### Pitfalls

- A temporary file in `/tmp`: renaming across file systems fails.
- Sending `226` before the rename.

### Go further

Add `APPE`. What can it no longer promise?

## Stage 10: Delete, create and rename (`manage`)

### Goal

`DELE`, `MKD`, `RMD`, `RNFR` and `RNTO` work, and anonymous users are read-only (**R15**, **R16**).

### Concepts

- **A two-command operation.** `RNFR` then `RNTO`, with nothing in between.
- **Acting on a name, not its target**: deleting a symbolic link removes the link.

### Steps

1. Implement the five commands with the replies in the [table](SPEC.md#dele-mkd-rmd-rnfr-rnto).
2. Guard them all with one permission check.
3. Refuse to remove or rename the root, to overwrite, and to move a directory into itself.

### Check

```console
$ curl -s -u alice:wonderland ftp://127.0.0.1:2121/ -Q 'MKD inbox' -Q 'RNFR report.txt' -Q 'RNTO inbox/report.txt'
drwxr-xr-x 1 ftp ftp 0 Dec 26 2026 docs
drwxr-xr-x 1 ftp ftp 0 Dec 26 2026 inbox
-rw-r--r-- 1 ftp ftp 6 Dec 26 2026 notes.txt
```

If you made `shared/big` in stage 7, it is listed too.

### Hints

<details>
<summary>Hint 1</summary>

[`symlink_metadata`](https://doc.rust-lang.org/std/path/struct.Path.html#method.symlink_metadata) asks about the name itself. [`fs::remove_dir`](https://doc.rust-lang.org/std/fs/fn.remove_dir.html) already refuses a folder that is not empty.
</details>

### Pitfalls

- [`fs::rename`](https://doc.rust-lang.org/std/fs/fn.rename.html) silently replaces an existing file.

### Go further

Add per-user root directories to the configuration.

## Stage 11: Convert line ends (`ascii`)

### Goal

Type `A`, the default, converts between LF on disk and CRLF on the wire (**R17**).

### Concepts

- **Why it exists**: systems disagree about line ends, and FTP predates the agreement to leave bytes alone.
- **Streaming conversion.** Your buffer boundary can fall between a CR and its LF, in either direction.

### Steps

1. Write an encoder and a decoder as small values that are fed chunks and keep what they need between them. Read the two rules in [types](SPEC.md#types) carefully; they are not mirror images.
2. What does the decoder still hold when the data ends?
3. Unit test by splitting the same input at every possible position.
4. Plug them into `RETR` and `STOR`.

### Check

```console
$ printf 'USER alice\r\nPASS wonderland\r\nSIZE notes.txt\r\nQUIT\r\n' | nc 127.0.0.1 2121
220 porter ready
331 Password required
230 Logged in
550 SIZE needs TYPE I
221 Goodbye
```

`curl -B` undoes the conversion as it saves, so look at the raw bytes with Python's `ftplib`:

```bash
python3 -c "import ftplib; f=ftplib.FTP(); f.connect('127.0.0.1',2121); f.login('alice','wonderland'); f.voidcmd('TYPE A'); print(f.transfercmd('RETR notes.txt').recv(100))"
```

```text
b'hello\r\n'
```

### Hints

<details>
<summary>Hint 1</summary>

Each direction needs to remember one bit about the previous byte.
</details>

### Pitfalls

- Turning an existing CRLF on disk into CR CRLF.

### Go further

Why does downloading a JPEG in type `A` corrupt it? Find two bytes that show it.

## Stage 12: Active mode (`active`)

### Goal

`PORT` and `EPRT` work, and cannot be abused (**R18**).

### Concepts

- **The reverse direction**: the server connects out.
- **The bounce attack.** A server that connects anywhere it is told is a tool for attacking others. Read [RFC 2577 section 3](https://www.rfc-editor.org/rfc/rfc2577#section-3).

### Steps

1. Parse both forms strictly. Every number has a range.
2. Apply the two refusal rules.
3. Add the second variant to your data setup and connect with a time limit. The rest of the transfer code should not change.

### Check

```console
$ curl -s -u alice:wonderland -P - ftp://127.0.0.1:2121/notes.txt
hello
```

```console
$ printf 'USER alice\r\nPASS wonderland\r\nPORT 192,0,2,1,0,25\r\nQUIT\r\n' | nc 127.0.0.1 2121
220 porter ready
331 Password required
230 Logged in
504 Refused data address
221 Goodbye
```

`curl -P -` uses `EPRT`; add `--disable-eprt` to see `PORT`.

### Hints

<details>
<summary>Hint 1</summary>

[`TcpStream::connect_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.connect_timeout). For the parsers, matching a [slice pattern](https://doc.rust-lang.org/reference/patterns.html#slice-patterns) against the split fields rejects a wrong count in the same step.
</details>

### Pitfalls

- `"|1|host|port|".split('|')` gives five pieces, two of them empty.

### Go further

FTP's third-party transfer (FXP) moves a file between two servers. Which of your rules forbids it?

## Stage 13: The client logs in and lists (`client-ls`)

### Goal

`porter ls` logs in, opens a passive connection and prints a listing (**R19**).

### Concepts

- **The [client's side](SPEC.md#the-clients-side)**: judge replies by their first digit.
- **Multi-line replies** must be consumed whole, or every later reply is read one step late.
- **Never trust the server either**: bound what you read, and ignore the address in `227`.

### Steps

1. Write a reply reader that returns the code and the text. Give it limits and timeouts.
2. Write a `command` helper: send, read one reply.
3. Log in, `TYPE I`, `EPSV` with `PASV` as the fallback, connect, then `LIST` or `NLST`.
4. Read the data to its end, then the final reply, then `QUIT`.
5. Separate "the server said no" (exit 3) from "something broke" (exit 1) in your error type.
6. Refuse line breaks in paths and names before connecting.

### Check

With your server running:

```console
$ PORTER_USER=alice PORTER_PASSWORD=wonderland porter ls --names docs
$ PORTER_USER=alice PORTER_PASSWORD=wrong porter ls
error: server replied 530 Login incorrect
```

The first prints nothing, because `docs` is empty.

### Hints

<details>
<summary>Hint 1</summary>

[`Read::take`](https://doc.rust-lang.org/std/io/trait.Read.html#method.take) in front of `read_until` bounds a line without any code of your own for counting.
</details>

<details>
<summary>Hint 2</summary>

Open the data connection **before** sending `LIST`. Servers may wait for it before they answer.
</details>

### Pitfalls

- Creating a new `BufReader` for each reply. Whatever it had buffered is lost.
- Reading the final reply before closing your end of the data connection.

### Go further

Point your client at a public FTP server you are allowed to use and see what its replies really look like.

## Stage 14: Download and resume (`client-get`)

### Goal

`porter get` downloads a file safely and can continue with `--continue` (**R20**).

### Concepts

- **A partial file** with its own name, so that nobody mistakes it for the whole one.
- **Verifying**: `226` says the server finished; `SIZE` says how much that should be.

### Steps

1. Ask `SIZE` and, when continuing, `REST`.
2. Do not create the file until the server has agreed to send it.
3. Append or truncate as appropriate; copy without loading the file into memory.
4. Rename only after the final reply and the size check.
5. `-o -` writes to standard output.

### Check

```console
$ export PORTER_USER=alice PORTER_PASSWORD=wonderland
$ printf 'hel' > notes.txt.part
$ porter get notes.txt --continue
$ cat notes.txt
hello
```

### Hints

<details>
<summary>Hint 1</summary>

[`OpenOptions`](https://doc.rust-lang.org/std/fs/struct.OpenOptions.html) chooses between `append` and `truncate`.
</details>

### Pitfalls

- Treating a refusal of `SIZE` as fatal. Not every server has it.

### Go further

`--continue` trusts that the file on the server has not changed. How could `MDTM` help?

## Stage 15: Upload (`client-put`)

### Goal

`porter put` uploads a file (**R21**).

### Concepts

- **Closing is how you say "that was all".**
- **The reason for a failure arrives on the other connection.** If the server stops reading, your write fails; the useful message is in its reply.

### Steps

1. Open the local file before connecting.
2. `STOR`, copy, close the data connection, read the final reply.
3. When the copy fails, still read the reply before reporting.

### Check

```console
$ porter put report.txt inbox/copy.txt
$ porter get inbox/copy.txt -o -
quarterly figures
```

### Hints

<details>
<summary>Hint 1</summary>

Keep the result of the copy in a variable instead of returning with `?`. Decide which of the two errors to report once you have both.
</details>

### Pitfalls

- Holding the data socket open while waiting for `226`. Both sides then wait forever.

### Go further

Add `--recursive` for folders, with `MKD`.

## Stage 16: Active mode in the client (`client-active`)

### Goal

`--active` works against your server and others (**R22**).

### Concepts

- The client now plays the server's part of stage 5, and the same suspicion applies: accept only the server's address.

### Steps

1. Listen on the local address of your control connection, within `--data-ports` if given.
2. Send `EPRT`, falling back to `PORT`.
3. Send the transfer command, and only then accept, with a time limit.

### Check

```console
$ porter get --active notes.txt -o -
hello
```

With `RUST_LOG=debug` and a log line for each reply, you can watch the `200 EPRT accepted` go by.

### Hints

<details>
<summary>Hint 1</summary>

Your data setup now has two shapes, a connected stream or a listener. Both become a stream after the preliminary reply.
</details>

### Pitfalls

- Accepting before the transfer command is sent. The server does not connect until it has it.

### Go further

Explain why active mode fails from behind a home router.

## Stage 17: Make it something you could run (`production`)

### Goal

Full configuration, a limit on sessions, an idle timeout and a clean shutdown (**R23**, **R24**).

### Concepts

- **Precedence**: flags, environment, file, defaults.
- **Two clocks**: an idle session and a stalled transfer are different problems.
- **Graceful shutdown** means finishing what was promised.

### Steps

1. Complete the [configuration](SPEC.md#configuration) for both halves. Let `clap` cover flags and environment, and fill the gaps from the file in one place.
2. Count sessions. Make sure the count goes down however a session ends.
3. Give the control connection a short read timeout, so the session can look at the clock and at a shutdown flag between reads. The idle deadline is for a whole line.
4. On Ctrl-C, stop accepting, tell idle sessions, wait up to 10 seconds for the rest.
5. Go through the [limits](SPEC.md#limits-and-timeouts), and search your code for `unwrap`.

### Check

```console
$ porter serve --root shared --timeout 2
```

and in another terminal:

```console
$ nc 127.0.0.1 2121
220 porter ready
421 Idle timeout
```

Then run the whole harness, without `--stage`.

### Hints

<details>
<summary>Hint 1</summary>

A small type whose [`Drop`](https://doc.rust-lang.org/std/ops/trait.Drop.html) decrements the counter covers early returns and panics.
</details>

<details>
<summary>Hint 2</summary>

A timed-out read reports [`WouldBlock`](https://doc.rust-lang.org/std/io/enum.ErrorKind.html#variant.WouldBlock) or `TimedOut`, depending on the system.
</details>

### Pitfalls

- A read timeout taken for an idle timeout: one byte every second keeps the session alive forever.

### Go further

Read [RFC 4217](https://www.rfc-editor.org/rfc/rfc4217) on FTP over TLS. Why must the data connections be protected too?

Then look at `ABOR` during a transfer. Clients send it as TCP [urgent data](https://www.rfc-editor.org/rfc/rfc959#page-35), and Python's `ftp.abort()` hangs against `porter`. Find out why one byte goes missing, and what `SO_OOBINLINE` does.
