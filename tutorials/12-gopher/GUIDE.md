# 12. Gopher: guide

Fourteen stages. Stages 1 to 6 build the client, stages 7 to 12 the server, and the last two finish both. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R6** refer to it.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new gophr
```

```bash
cd gophr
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
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | The configuration file (stage 13) |
| [`ctrlc`](https://docs.rs/ctrlc) | Running your code on Ctrl-C (stage 14) |

There is no Gopher crate and no URL crate. Both parsers are yours to write.

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs       parse arguments, set up logging, call the library, choose the exit code
  lib.rs        declares the modules
  url.rs        Gopher URLs
  item.rs       item types and menu lines, used by client and server
  text.rs       text framing, and making untrusted text safe
  client.rs     fetching one item
  browse.rs     the interactive loop
  fs.rs         from a selector to a file, or to nothing
  menu.rs       building menus from folders and gophermaps
  server.rs     listening and serving
  config.rs     the configuration file and precedence
```

Keep the package name `gophr`, so that log lines read as in the spec.

To run the harness, stay in the Draugr repository and point it at your binary:

```bash
cargo run -p draugr-harness -- 12 --bin /path/to/gophr/target/debug/gophr --stage fetch
```

`--stage` runs every stage up to and including the one named, so earlier work stays checked. Run `cargo build` in your project first.

Run these in your project as you go, not only at the end:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

## Stage 1: Ask for an item, keep what comes back (`fetch`)

### Goal

`gophr get --raw 127.0.0.1:7070` sends one selector and writes the reply exactly as it arrived (**R1**, **R6**).

### Concepts

- **The whole protocol is one exchange.** Connect, send a line, read until the server closes. You have written this before.
- **The reply carries no label.** Nothing in it says whether it is a menu, text or a picture. The client knows because of how it got there, which is why a Gopher URL carries a *type* that is never sent.
- **Bytes, not strings.** A picture is not UTF-8. Keep the reply as bytes until something proves otherwise.

Read [Protocol](SPEC.md#protocol) as far as "Framing".

### Steps

1. Define the command line with `clap`'s derive API: `--help`, `--version`, and a subcommand `get` with a URL and `--raw`.
2. Turn on `env_logger` in `main`, at `warn` when `RUST_LOG` is unset.
3. For now accept only `host:port`, optionally followed by `/`, one type character and a selector.
4. In the library, connect, send the selector with CRLF, and return every byte of the reply.
5. Write those bytes to stdout. Without `--raw`, do the same for binary types (`5`, `9`, `g`, `I`); the other types get their treatment in later stages.
6. Make `main` return an [`ExitCode`](https://doc.rust-lang.org/std/process/struct.ExitCode.html) and print errors to stderr.

### Check

Play the server with `nc` in one terminal:

```bash
printf 'iIt works\t\terror.host\t1\r\n.\r\n' | nc -l 127.0.0.1 7070
```

In another, run `gophr get --raw 127.0.0.1:7070`. You see the line `iIt works ...` and the dot, and the `nc` terminal shows an empty line: the empty selector. If the client does not return, press Ctrl-C in the `nc` terminal.

Then run the harness with `--stage fetch`.

### Hints

<details>
<summary>Hint 1</summary>

The `Write` trait has `write_all`; the `Read` trait has a method that reads to EOF into a `Vec`.
</details>

<details>
<summary>Hint 2</summary>

[`std::io::stdout`](https://doc.rust-lang.org/std/io/fn.stdout.html) gives you a writer. It is line buffered, so `flush` it before you exit, and handle the error.
</details>

### Pitfalls

- Using `println!` for the reply. It takes text, adds a newline, and panics when stdout is closed.
- Sending the type character. In `/0/about.txt` the selector is `/about.txt`.

### Go further

Point your client at your own system's `nc` and type a reply by hand, one line at a time. When does your client print it, and why?

## Stage 2: Read a Gopher URL, and refuse a bad one (`url`)

### Goal

Every URL is parsed as [URL](SPEC.md#url) says, and a bad one never reaches the network (**R1**, **R2**).

### Concepts

- **Percent encoding.** `%20` stands for the byte `0x20`. It encodes *bytes*, so the result need not be text.
- **Injection, again.** As in Finger, a CR or LF inside the selector would send two requests. Here the bytes can be smuggled in as `%0D%0A`, so check **after** decoding.
- **Parse, don't validate.** A URL value that can only be constructed from a valid string means nothing downstream has to check it.

### Steps

1. In `url.rs`, define your type and implement [`FromStr`](https://doc.rust-lang.org/std/str/trait.FromStr.html) for it, so that `clap` parses it for you. A shape to aim at:

   ```rust,ignore
   pub struct GopherUrl { /* host, port, item type, selector bytes */ }

   impl std::str::FromStr for GopherUrl {
       type Err = UrlError;

       fn from_str(text: &str) -> Result<Self, Self::Err> {
           todo!()
       }
   }
   ```

2. Define `UrlError` with `thiserror`.
3. Refuse the types `get` cannot fetch, before connecting.
4. All of these are exit status 2.
5. Unit test each row of the URL table, and each rejection.

### Check

```console
$ gophr get gopher://127.0.0.1:7070/0/a%0D%0Ab
error: invalid value 'gopher://127.0.0.1:7070/0/a%0D%0Ab' for '<URL>': the selector holds a TAB, CR, LF or NUL
```

`clap` adds a line or two around it, and the words after the colon are yours. Run the harness with `--stage url`.

### Hints

<details>
<summary>Hint 1</summary>

[`str::split_once`](https://doc.rust-lang.org/std/primitive.str.html#method.split_once) takes the URL apart from the left: scheme, then authority, then path.
</details>

<details>
<summary>Hint 2</summary>

[`u8::from_str_radix`](https://doc.rust-lang.org/std/primitive.u8.html#method.from_str_radix) accepts a leading `+`, so check [`is_ascii_hexdigit`](https://doc.rust-lang.org/std/primitive.u8.html#method.is_ascii_hexdigit) yourself.
</details>

<details>
<summary>Hint 3</summary>

Decode from the string's **bytes**. Slicing a `&str` two characters after a `%` panics if a multi-byte character is there.
</details>

### Pitfalls

- Storing the decoded selector in a `String`.
- Accepting port 0, which means something only to a server.

### Go further

RFC 4266 lets a URL carry a search string after `%09`. What would your type and `get` need in order to support item type `7`?

## Stage 3: Unframe a text document and make it safe (`text`)

### Goal

`gophr get` on a type `0` URL prints the document as it was written (**R3**, **R5**).

### Concepts

- **In-band framing.** A lone `.` ends the text, so a document line that *is* a dot must be disguised: the sender doubles the first dot of every line that starts with one, and the receiver takes one away. Compare tutorial 07, where a length prefix made any disguise unnecessary. What did that cost, and what does this cost?
- **Be liberal about the end.** Old servers close without sending the dot.
- **The terminal is an interpreter.** Filtering is the same problem as in Finger, with one difference: you work line by line, after removing the line ending, so any CR still inside a line is an attack.

Read [What it does with a reply](SPEC.md#what-it-does-with-a-reply).

### Steps

1. In `text.rs`, write a function that splits a reply into document lines, applying the three rules: line endings, the end marker, the doubled dot. No I/O in it.
2. Write the filter as a function from bytes to a `String`.
3. Join the two in `get` for type `0`.
4. Unit test them: `..`, `.`, `...`, a missing terminator, a last line with no ending, ESC, a C1 control, a lone `0xFF`.

### Check

```bash
printf 'safe\rEVIL \033[2J\r\n..dot\r\n.\r\nignored\r\n' | nc -l 127.0.0.1 7070
```

```console
$ gophr get gopher://127.0.0.1:7070/0/x
safe?EVIL ?[2J
.dot
```

Run the harness with `--stage text`.

### Hints

<details>
<summary>Hint 1</summary>

[`slice::split_inclusive`](https://doc.rust-lang.org/std/primitive.slice.html#method.split_inclusive) keeps the LF with each piece and does not invent an empty piece after a final one.
</details>

<details>
<summary>Hint 2</summary>

[`slice::utf8_chunks`](https://doc.rust-lang.org/std/primitive.slice.html#method.utf8_chunks) gives you valid text and invalid sequences in turn. [`char::is_control`](https://doc.rust-lang.org/std/primitive.char.html#method.is_control) is true for C0, DEL and C1; TAB is one of them, so test for it first.
</details>

### Pitfalls

- Unstuffing each `read` separately. The dot may be the first byte of the next one. Collect the whole reply first.
- [`str::lines`](https://doc.rust-lang.org/std/primitive.str.html#method.lines) on a lossy string: it strips CR for you, and you would not notice what else you let through.

### Go further

`gophr` holds the whole document before printing. Redesign the function so that it prints as lines arrive. What new failure can the user now see?

## Stage 4: Parse and print a menu (`menu`)

### Goal

`gophr get` on a type `1` URL prints one line per item with its kind, name and URL, and a server error becomes a failure (**R4**, **R5**, **R7**).

### Concepts

- **A menu is a table** with TAB between columns, and the first byte of the first column is the type. Read [Message format](SPEC.md#message-format).
- **Skip, do not fail.** Real menus contain broken lines. One bad line should not hide the rest.
- **One definition, two users.** Your server will write the lines your client reads. Put the item type and the menu line where both can use them.

### Steps

1. In `item.rs`, define the item type as an enum with a variant for unknown characters, and the menu item as a struct. Signatures to start from:

   ```rust,ignore
   pub struct Item { /* type, display, selector, host, port */ }

   impl Item {
       /// `None` for a line that R4 says to skip.
       pub fn parse(line: &[u8]) -> Option<Self> {
           todo!()
       }
   }
   ```

2. Keep display and selector as bytes. Only printing needs them safe.
3. Build the URL of an item: add percent **encoding** to `url.rs`. Implement [`Display`](https://doc.rust-lang.org/std/fmt/trait.Display.html) for your URL type.
4. Handle the `h` type with `URL:`.
5. Recognize the error reply **before** treating the reply as what the URL promised. It applies to every type unless `--raw` is given.
6. Unit test the parser with each kind of broken line, and check that parsing your printed URL gives back the same selector.

### Check

```bash
printf 'iHello\r\n0About\t/about me.txt\texample.org\t70\r\n.\r\n' | nc -l 127.0.0.1 7070
```

```console
$ gophr get 127.0.0.1:7070
info	Hello
text	About	gopher://example.org:70/0/about%20me.txt
```

With `printf '3Not here\t\terror.host\t1\r\n.\r\n'` as the reply instead, `gophr` prints `Not here` to stderr and `echo $?` shows `1`. Run the harness with `--stage menu`.

### Hints

<details>
<summary>Hint 1</summary>

[`slice::split`](https://doc.rust-lang.org/std/primitive.slice.html#method.split) on TAB, then `next()` for each field you need. A missing field is `None`, which `?` handles.
</details>

<details>
<summary>Hint 2</summary>

The line splitting and end marker from stage 3 are needed here too. Dot unstuffing is not: a menu line cannot start with a stuffed dot.
</details>

<details>
<summary>Hint 3</summary>

A port is digits only. What does [`u16::from_str`](https://doc.rust-lang.org/std/primitive.u16.html#method.from_str) accept besides digits, and is port 0 a port?
</details>

### Pitfalls

- Indexing `line[0]` on an empty line.
- Trusting the host field. It ends up in your output and, in stage 6, in a connection.

### Go further

Add `--long` to `get`, printing the selector as a separate column.

## Stage 5: Fail cleanly, and save to a file (`client-limits`)

### Goal

The client never hangs, never uses unbounded memory, says what went wrong, and writes files only when the fetch succeeded (**R8** to **R12**).

### Concepts

You met the first three in tutorials 03 and 11:

- [`set_read_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.set_read_timeout) limits one `read`, not the whole reply.
- [`connect_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.connect_timeout) takes a `SocketAddr`; resolve names with [`ToSocketAddrs`](https://doc.rust-lang.org/std/net/trait.ToSocketAddrs.html).
- A ceiling on size is checked while reading, not after.

The new one is **all or nothing**: with `-o`, a failure must not leave an empty or half-written file behind, nor destroy the old one.

### Steps

1. Add `--timeout`, `--max-size` and `-o`/`--output`, with their ranges and environment variables.
2. Connect with a timeout, trying each address. Report failure with `HOST:PORT`.
3. Replace read-to-end with a loop that enforces the deadline and the size.
4. Define a `ClientError` with `thiserror`: cannot connect, no reply, timed out, too large, server said, other I/O.
5. Open the output file only once you have the bytes to put in it.
6. Refuse to write a binary item to a terminal: see [`IsTerminal`](https://doc.rust-lang.org/std/io/trait.IsTerminal.html).
7. Network failures and write failures are exit status 1.

### Check

```console
$ gophr get 127.0.0.1:9
gophr: error: cannot connect to 127.0.0.1:9: Connection refused (os error 61)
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

- Refusing a reply of exactly `--max-size` bytes.
- Calling an empty binary file an error.

### Go further

For a binary item with `-o`, stream to a temporary file beside the target and [`rename`](https://doc.rust-lang.org/std/fs/fn.rename.html) it at the end. Which limits still apply, and what must happen to the temporary file on failure?

## Stage 6: Walk from menu to menu (`browse`)

### Goal

`gophr browse` shows numbered menus and follows your choices (**R13**).

### Concepts

- **History is a stack.** RFC 1436 [section 3.5](https://www.rfc-editor.org/rfc/rfc1436#section-3.5) suggests exactly that. Gopher has no "back"; your client remembers.
- **Two output streams.** The menu and documents are data and go to stdout. The prompt and complaints are conversation and go to stderr. That is why `echo 1 | gophr browse ...` gives clean output.
- **An error in a loop is not the end of the loop.** `?` is right for the first menu and wrong for everything after it.

Read [`browse`](SPEC.md#browse).

### Steps

1. Add the subcommand. Refuse a URL that is not a menu.
2. Separate the command parser (a line in, a command out) from the loop that acts on it.
3. Make the loop generic over its input and outputs, so that a test can run it with byte slices and `Vec`s: see [`BufRead`](https://doc.rust-lang.org/std/io/trait.BufRead.html) and [`Write`](https://doc.rust-lang.org/std/io/trait.Write.html).
4. Keep the current menu's URL and items, and a history of at most 100 URLs.
5. Flush stdout before each prompt.

### Check

Browse a public server, if you wish, or wait for stage 9 and browse your own. To try it now, run the harness with `--stage browse`.

### Hints

<details>
<summary>Hint 1</summary>

[`VecDeque`](https://doc.rust-lang.org/std/collections/struct.VecDeque.html) drops the oldest entry cheaply.
</details>

<details>
<summary>Hint 2</summary>

`read_line` returns `Ok(0)` at end of input. An empty line returns at least `1`.
</details>

### Pitfalls

- Popping the history before the fetch of the previous menu has succeeded.
- Treating item number `0` as the first item.
- A line of input that is not UTF-8 is a bad command, not a crash.

### Go further

Add a `?` command that lists the others, or a pager for long documents. A full-screen browser with [`ratatui`](https://ratatui.rs) is a good project once the server works.

## Stage 7: Serve files (`serve`)

### Goal

`gophr serve --root site` answers a selector naming a file with its contents, framed by its type (**R14**, **R16**, **R17**). One connection at a time is fine for now.

### Concepts

- **The server must know the type** too, since it chooses the framing. It has only the file name to go on. Read [Published directory](SPEC.md#published-directory).
- **Stuff while you stream.** A file can be larger than you want to hold. Text can be handled one line at a time, binary in blocks.
- **Drain before closing**, as in tutorial 03: shut down your sending side, read and discard until EOF or two seconds, then close.

For the moment, do not try to be safe against hostile selectors. Keep the server on `127.0.0.1`; stage 8 is next.

### Steps

1. Add `serve` with `--root`, `--host` and `--port`. Refuse to start if the root is not a readable directory.
2. Split binding from running, so a test can learn the port in between. Log `listening on HOST:PORT` with the bound address, and set the default log level for `serve` to `info`.
3. For each connection: read up to the first LF, find the file, send it, shut down, drain.
4. In `text.rs`, write the encoder that matches your stage 3 decoder, from a [`BufRead`](https://doc.rust-lang.org/std/io/trait.BufRead.html) to a `Write`. Test that decoding its output gives back the original.
5. Send other files with a plain copy.
6. A failure on one connection is logged and the loop continues.

### Check

```bash
mkdir -p site/docs
```

```bash
printf 'I keep gophers.\n' > site/about.txt
```

```bash
gophr serve --root site
```

In another terminal, use a client you did not write:

```console
$ curl gopher://127.0.0.1:7070/0/about.txt
I keep gophers.
.
```

Then `gophr get gopher://127.0.0.1:7070/0/about.txt` prints the line without the dot. Run the harness with `--stage serve`.

### Hints

<details>
<summary>Hint 1</summary>

[`std::io::copy`](https://doc.rust-lang.org/std/io/fn.copy.html) uses a buffer of fixed size.
</details>

<details>
<summary>Hint 2</summary>

[`read_until`](https://doc.rust-lang.org/std/io/trait.BufRead.html#method.read_until) reuses a `Vec` for each line. A "line" in a file with no newlines is the whole file: think about how you would bound it.
</details>

<details>
<summary>Hint 3</summary>

Wrap the stream in a [`BufWriter`](https://doc.rust-lang.org/std/io/struct.BufWriter.html), and remember that dropping it swallows the error from its last flush.
</details>

### Pitfalls

- Sending a binary file through anything that looks at lines.
- A blank line in the middle of a document lost, or one added at the end.

### Go further

Serve a 1 GB file and watch your server's memory. Then look for a line longer than your memory would like, and decide what your encoder does with it.

## Stage 8: Refuse everything outside the root (`paths`)

### Goal

No selector reads anything but a plain, visible file or folder inside the root, and every refusal gets an error menu (**R18** to **R20**).

### Concepts

This is the heart of the tutorial. A selector looks like a path, and the tempting line of code is `root.join(selector)`. Read what [`Path::join`](https://doc.rust-lang.org/std/path/struct.Path.html#method.join) does when its argument starts with `/`, and then what `..` means to the operating system.

- **Do not sanitize, decide.** Removing bad parts from a string (`replace("../", "")`) has a long history of being fooled. Split the selector into names, accept or refuse each, and build the path only from names you accepted.
- **Symbolic links** make a harmless-looking name point anywhere. [`symlink_metadata`](https://doc.rust-lang.org/std/fs/fn.symlink_metadata.html) describes the link itself; `metadata`, `is_file` and `is_dir` follow it. Every step of the path can be a link, not only the last.
- **Say little.** "Hidden", "link" and "missing" all get the same answer, so that a stranger cannot tell them apart.

Read [From selector to file](SPEC.md#from-selector-to-file) and [Errors](SPEC.md#errors).

### Steps

1. In `fs.rs`, define the outcome of a lookup and the reasons it can fail:

   ```rust,ignore
   pub enum Found { /* a folder, or a file */ }

   pub fn lookup(root: &Path, selector: &[u8]) -> Result<Found, LookupError> {
       todo!()
   }
   ```

2. Check the whole selector first, then walk it one name at a time.
3. Give the server a way to send the error menu, and use it for every failure.
4. Unit test `lookup` against a temporary tree with a secret beside the root. Test every row in [Error and edge-case examples](SPEC.md#error-and-edge-case-examples) that concerns selectors.

### Check

```bash
printf '/../Cargo.toml\r\n' | nc 127.0.0.1 7070
```

```console
3gophr: bad selector		error.host	1
.
```

Then try a link:

```bash
ln -s /etc/hosts site/hosts.txt
```

`gophr get gopher://127.0.0.1:7070/0/hosts.txt` must fail with `gophr: not found`. Remove the link with `rm site/hosts.txt`. Run the harness with `--stage paths`.

### Hints

<details>
<summary>Hint 1</summary>

If you push only single names that are not `.`, `..`, empty or starting with a dot, onto a [`PathBuf`](https://doc.rust-lang.org/std/path/struct.PathBuf.html) that started at the root, where can it end up?
</details>

<details>
<summary>Hint 2</summary>

[`std::str::from_utf8`](https://doc.rust-lang.org/std/str/fn.from_utf8.html) settles the encoding question once, for the whole selector.
</details>

<details>
<summary>Hint 3</summary>

On Windows, `\` also separates names and `C:` names a drive. If you want to run there, decide what your name check says about them.
</details>

### Pitfalls

- [`canonicalize`](https://doc.rust-lang.org/std/fs/fn.canonicalize.html) followed by `starts_with` follows links, which the spec forbids, and says nothing about hidden names.
- Refusing the root itself when it is a link.
- Opening a named pipe, which blocks. Insist on a regular file.

### Go further

Between your check and your `open`, the file can be replaced (a "time-of-check to time-of-use" race). Who could do that here? Read about `openat` and `O_NOFOLLOW`.

## Stage 9: List directories (`menus`)

### Goal

A selector naming a folder gets a menu that your client, and `curl`, can follow (**R15**).

### Concepts

- **The menu says where to go next**, including the host and port. A server cannot guess the name a client used to reach it, so you tell it: `--public-host` and `--public-port`.
- **You are writing a protocol from file names.** A file name may contain a TAB or a newline, which would add columns or forge a whole line. Such files do not exist, as far as you are concerned.
- **Order.** `read_dir` promises none.

### Steps

1. Give `Item` a way to write itself as a menu line, and test that parsing gives it back.
2. In `menu.rs`, turn a folder into items. Apply the same visibility rules as your lookup: one function for both, so that nothing can be listed but not served, or the other way round.
3. Sort by name. Leave out entries whose selector is over 255 bytes.
4. Add `--public-host` and `--public-port` with their defaults and checks. Work out the public port **after** binding.

### Check

```console
$ gophr get 127.0.0.1:7070
text	about.txt	gopher://127.0.0.1:7070/0/about.txt
dir	docs	gopher://127.0.0.1:7070/1/docs
```

Then try `gophr browse 127.0.0.1:7070`. Run the harness with `--stage menus`.

### Hints

<details>
<summary>Hint 1</summary>

[`DirEntry::file_type`](https://doc.rust-lang.org/std/fs/struct.DirEntry.html#method.file_type) does not follow links.
</details>

<details>
<summary>Hint 2</summary>

[`OsString::into_string`](https://doc.rust-lang.org/std/ffi/struct.OsString.html#method.into_string) fails for a name that is not UTF-8, which is the answer you need.
</details>

<details>
<summary>Hint 3</summary>

A request for `//docs/` must produce selectors starting `/docs/`. Which value should you build them from: the request, or what your lookup accepted?
</details>

### Pitfalls

- Using `--port` in menus when it is `0`.
- Failing the whole menu because one entry vanished or cannot be read.

### Go further

Add each file's size to the display string, keeping it under the 70 characters RFC 1436 recommends.

## Stage 10: Hand-written menus (`gophermap`)

### Goal

A folder with a `gophermap` file gets the menu its author wrote (**R21**).

### Concepts

- A listing is a file system; a `gophermap` is a **page**: headings, explanations, links to other servers. Real Gopher sites are built from them. The format is a convention of server software, not part of RFC 1436.
- **Your own files are input too.** A stray ESC or a mistyped port should not reach a client. Skip the line and log why.
- **Relative links** save the author from typing full paths.

Read [Gophermap](SPEC.md#gophermap).

### Steps

1. Write the line parser as a pure function, given the folder's selector and the public host and port. It returns an item, or the reason to skip.
2. Read the file only if it is a regular file (not a link), and no further than one byte past the limit.
3. Too large, or not UTF-8: `bad gophermap`.
4. Unit test each row of the table in the spec, and each reason to skip.

### Check

```bash
printf 'Welcome to my hole.\n0About me\tabout.txt\n1Documents\tdocs\n' > site/gophermap
```

```console
$ gophr get 127.0.0.1:7070
info	Welcome to my hole.
text	About me	gopher://127.0.0.1:7070/0/about.txt
dir	Documents	gopher://127.0.0.1:7070/1/docs
```

Run the harness with `--stage gophermap`.

### Hints

<details>
<summary>Hint 1</summary>

"Has no TAB" and "has a TAB and an empty first field" are different lines. Test for the TAB first.
</details>

<details>
<summary>Hint 2</summary>

[`Read::take`](https://doc.rust-lang.org/std/io/trait.Read.html#method.take) on the file, then look at how much you got.
</details>

### Pitfalls

- Editors that turn TAB into spaces. If a link shows up as `info`, look at the bytes with `cat -t site/gophermap`.
- Prefixing the folder onto a `URL:` selector, or onto one for another host.

### Go further

Let a `gophermap` line of just `*` insert the automatic listing, as several real servers do.

## Stage 11: Read the request with care (`framing`)

### Goal

Every way of sending a request, including the rude ones, gets the response in [Framing](SPEC.md#framing) and [States](SPEC.md#states) (**R22**, **R26**).

### Concepts

- **One read is not one line.** Loop until you see LF, and stop at 1024 bytes however many arrive.
- **A deadline, not a timeout.** A client that sends a byte every few seconds satisfies `set_read_timeout` for ever. You solved this for the client in stage 5.
- **Closing with unread input** resets the connection and can destroy the reply you just sent. That is why the oversized request is drained too.
- **Log injection.** The selector goes into your log. Escape it.

### Steps

1. Write the request reader as its own function over [`Read`](https://doc.rust-lang.org/std/io/trait.Read.html), returning the selector or why there is none. Test it with a reader of your own that returns one byte per call.
2. Handle the four endings: LF, too long, EOF, deadline.
3. Cut at the first TAB.
4. Add `--timeout` to `serve`, used for the request deadline and as the write timeout.
5. Log every request at `info` with the client's address.

### Check

```bash
printf '/about.txt\tsearch words\n' | nc 127.0.0.1 7070
```

returns the document. Run the harness with `--stage framing`.

### Hints

<details>
<summary>Hint 1</summary>

An enum says "four endings" better than `Option<Vec<u8>>`.
</details>

<details>
<summary>Hint 2</summary>

The `Debug` format of a string, `{:?}`, escapes control characters. [`String::from_utf8_lossy`](https://doc.rust-lang.org/std/string/struct.String.html#method.from_utf8_lossy) gets you a string from any bytes.
</details>

### Pitfalls

- Refusing a line of exactly 1024 bytes.
- Looking for the LF only in the bytes of the latest `read` is fine; looking for the TAB only there is not.

### Go further

Feed your request reader and `lookup` random bytes in a loop, or use [`cargo-fuzz`](https://rust-fuzz.github.io/book/cargo-fuzz.html).

## Stage 12: Many clients, within limits (`concurrency`)

### Goal

A slow client delays nobody, and no number of clients exhausts your server (**R23** to **R25**, **R27**).

### Concepts

As in tutorials 03 and 11: a thread per connection, an [`Arc`](https://doc.rust-lang.org/std/sync/struct.Arc.html) for what they share, a count of open connections, and a guard whose [`Drop`](https://doc.rust-lang.org/std/ops/trait.Drop.html) gives the place back on every path.

Gopher adds one thing: a reply can be large and slow. The write timeout is what frees the place of a client that stops reading.

### Steps

1. Spawn with [`thread::Builder`](https://doc.rust-lang.org/std/thread/struct.Builder.html), which returns an error instead of panicking.
2. Count open connections with an [`AtomicUsize`](https://doc.rust-lang.org/std/sync/atomic/struct.AtomicUsize.html), raised by the accept loop.
3. Add `--max-connections`. At the limit, drop the new stream and log it.
4. An error from `accept` is logged, not fatal.

### Check

```bash
(printf '/abo'; sleep 8) | nc 127.0.0.1 7070
```

While that waits, `gophr get 127.0.0.1:7070` in another terminal answers at once. Run the harness with `--stage concurrency`.

### Hints

<details>
<summary>Hint 1</summary>

Create the guard in the accept loop and **move** it into the thread.
</details>

### Pitfalls

- Lowering the count with a plain statement at the end of the thread.
- Holding the place only until the reply is written, and not through the drain.

### Go further

Write an integration test in `tests/` that binds port 0, holds one connection open and fetches on another.

## Stage 13: Configuration file and environment (`config`)

### Goal

Every setting comes from a flag, the environment, the file or a default, in that order (**R28**).

### Concepts

The pattern from tutorial 03: clap arguments are `Option<T>` with `env` attached and **no** clap default; a `serde` struct mirrors the file with [`deny_unknown_fields`](https://serde.rs/container-attrs.html#deny_unknown_fields) on every level; one pure function merges them.

This program has two tables, `[server]` and `[client]`. The whole file is checked whichever command reads it, so that a mistake does not wait for the day you start the server.

### Steps

1. Attach any environment variables you have not yet.
2. Define the file structure in `config.rs`.
3. Write the two merges, and unit test them.
4. Apply the same ranges to file values as to flags, and name the key in the message.
5. All configuration problems are exit status 2.

### Check

```bash
printf '[server]\nroot = "site"\nport = 7071\n' > gophr.toml
```

```bash
gophr serve --config gophr.toml
```

It listens on port 7071. Stop it, change `port` to `prot`, and it refuses to start, naming the key. Run the harness with `--stage config`.

### Hints

<details>
<summary>Hint 1</summary>

[`Option::or`](https://doc.rust-lang.org/std/option/enum.Option.html#method.or) then [`unwrap_or`](https://doc.rust-lang.org/std/option/enum.Option.html#method.unwrap_or) reads like the precedence rule.
</details>

<details>
<summary>Hint 2</summary>

Arguments shared by several subcommands can live in one struct that each includes with [`#[command(flatten)]`](https://docs.rs/clap/latest/clap/_derive/index.html#command-attributes).
</details>

### Pitfalls

- A `default_value` in `clap`, which makes "not given" look like "given".
- Printing only the outer error. With `anyhow`, `{:#}` shows the causes.

### Go further

Add `serve --print-config`, showing each setting and where it came from.

## Stage 14: Stop cleanly on Ctrl-C (`shutdown`)

### Goal

Ctrl-C stops new connections, lets open ones finish, and exits with status 0 (**R29**).

### Concepts

The accept loop has to notice a shared [`AtomicBool`](https://doc.rust-lang.org/std/sync/atomic/struct.AtomicBool.html) while it would otherwise be blocked, and `main` must not return while connections are open. You solved both in tutorials 01 and 03: a [non-blocking listener](https://doc.rust-lang.org/std/net/struct.TcpListener.html#method.set_nonblocking), or waking `accept` by connecting to yourself.

### Steps

1. Install the handler in `main`, for `serve` only, and pass the flag to the library.
2. End the accept loop, close the listener, then wait for the open connections.
3. Every connection has a deadline and every write a timeout, so no idle client can hold you.

### Check

Start the server, fetch something, press Ctrl-C, then:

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

- [`std::process::exit`](https://doc.rust-lang.org/std/process/fn.exit.html) in the handler cuts off replies in flight.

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

Finally, show your server to clients you did not write: `curl gopher://127.0.0.1:7070/1/`, and a graphical Gopher browser if you have one. Keep it on `127.0.0.1` unless you mean to publish the folder to everyone who can reach you.
