# 14. HTTP client: guide

Fifteen stages. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R9** refer to it.

For most checks you play the server yourself with `nc -l`, so you see every byte your client sends and decide every byte it receives.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new httpr
```

```bash
cd httpr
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
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | The configuration file (stage 14) |
| [`ctrlc`](https://docs.rs/ctrlc) | Running your code on Ctrl-C (stage 15) |

No HTTP or URL crate: those are what you are writing.

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs       parse arguments, set up logging, call the library, choose the exit code
  lib.rs        declares the modules
  url.rs        parsing and resolving URLs
  request.rs    building the bytes to send
  response.rs   parsing the head, deciding the body length
  body.rs       reading the three kinds of body
  net.rs        connecting, and reading with a deadline
  client.rs     one exchange, then the redirect loop
  output.rs     standard output or a file
  config.rs     the configuration file and precedence
```

To run the harness, stay in the Draugr repository and point it at your binary:

```bash
cargo run -p draugr-harness -- 14 --bin /path/to/httpr/target/debug/httpr --stage url
```

`--stage` runs every stage up to and including the one named, so earlier work stays checked. Run `cargo build` in your project first.

Run these in your project as you go, not only at the end:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

## Stage 1: Read a URL and connect (`url`)

### Goal

`httpr URL` takes a URL apart, refuses what it cannot do, and connects (**R1** to **R3**).

### Concepts

- **The URL is your configuration for one request.** It says where to connect and what to ask for. Those are different parts, used at different moments.
- **Two kinds of failure.** A bad URL is the user's mistake, found without touching the network (exit 2). A refused connection is the network's (exit 1).
- **Parse, don't validate.** Turn the string into a type that cannot hold a bad URL, once, at the edge. Everything after uses the type.
- **Brackets.** `[::1]:8000` needs them, because an IPv6 address is full of colons.

Read [URLs](SPEC.md#urls).

### Steps

1. Define the command line with `clap`'s derive API: a required positional `URL`, `--help`, `--version`. No subcommands this time.
2. Make `main` return an [`ExitCode`](https://doc.rust-lang.org/std/process/struct.ExitCode.html), print errors to stderr, and turn on `env_logger` at `warn` when `RUST_LOG` is unset.
3. In `url.rs`, define the type and its parser, with no I/O:

   ```rust,ignore
   pub struct Url { /* host, port, path, query */ }

   impl std::str::FromStr for Url {
       type Err = UrlError;

       fn from_str(text: &str) -> Result<Self, Self::Err> {
           todo!()
       }
   }
   ```

4. Unit test it, including an IPv6 host, a URL with no path and one with only a query.
5. Resolve the host and port and connect, trying each address in turn with a timeout.

### Check

With nothing listening on port 8000:

```console
$ httpr http://127.0.0.1:8000/
httpr: error: cannot connect to 127.0.0.1:8000: Connection refused (os error 61)
$ httpr https://example.com/
httpr: error: unsupported URL scheme "https"
```

The number in the first message differs by system. Run the harness with `--stage url`.

### Hints

<details>
<summary>Hint 1</summary>

Cut from the outside in: fragment, then scheme, then find where the authority ends (the first `/`, `?` or `#`). [`str::split_once`](https://doc.rust-lang.org/std/primitive.str.html#method.split_once) and [`str::find`](https://doc.rust-lang.org/std/primitive.str.html#method.find) do most of it.
</details>

<details>
<summary>Hint 2</summary>

[`u8::is_ascii_graphic`](https://doc.rust-lang.org/std/primitive.u8.html#method.is_ascii_graphic) is exactly "visible ASCII". Check the whole string first and the rest gets simpler.
</details>

<details>
<summary>Hint 3</summary>

[`ToSocketAddrs`](https://doc.rust-lang.org/std/net/trait.ToSocketAddrs.html) is implemented for `(&str, u16)`. It wants an IPv6 address without the brackets.
</details>

### Pitfalls

- Splitting host from port at the first colon.
- Accepting `"+80".parse::<u16>()`, which succeeds. A port is digits only.

### Go further

Print the parsed parts at `debug` level and try some odd URLs.

## Stage 2: Send a request (`request`)

### Goal

Your client sends a correct `GET` and reads until the server closes (**R4**).

### Concepts

- **The request is text** with CRLF line endings and an empty line at the end. Forget the empty line and both sides wait for ever.
- **`Host` is required** in HTTP/1.1. One server address serves many sites, and this field says which you mean.
- **`Connection: close`** tells the server you will not reuse the connection.
- **`Accept-Encoding: identity`** asks for the body uncompressed. Leaving the field out means "anything goes".

Read [Request fields](SPEC.md#request-fields).

### Steps

1. In `request.rs`, write something that turns a method, a URL, extra fields and an optional body into bytes. Keep it free of I/O, so a test can compare bytes.
2. Build the whole head first, then send it with one [`write_all`](https://doc.rust-lang.org/std/io/trait.Write.html#method.write_all).
3. Read and discard until EOF. Set read and write timeouts on the socket.

### Check

In one terminal:

```bash
printf 'HTTP/1.1 200 OK\r\n\r\n' | nc -l 8000
```

In another:

```bash
httpr http://127.0.0.1:8000/a?b=1
```

The first terminal shows what you sent:

```text
GET /a?b=1 HTTP/1.1
Host: 127.0.0.1:8000
User-Agent: httpr
Accept: */*
Accept-Encoding: identity
Connection: close
```

Some versions of `nc` need `nc -l 127.0.0.1 8000` or `nc -l -p 8000`, and some stay open after `printf` ends: press Ctrl-C in that terminal. Run the harness with `--stage request`.

### Hints

<details>
<summary>Hint 1</summary>

[`write!`](https://doc.rust-lang.org/std/macro.write.html) works on a `Vec<u8>`. Spell out `\r\n`; `writeln!` gives you only LF.
</details>

<details>
<summary>Hint 2</summary>

Implementing [`Display`](https://doc.rust-lang.org/std/fmt/trait.Display.html) for the authority (`host` or `host:port`) pays off again in stage 11.
</details>

### Pitfalls

- Shutting down your sending side after the request. Some servers take that as the client giving up.

### Go further

Run `python3 -m http.server --bind 127.0.0.1` in a folder and watch its log as you request files.

## Stage 3: Read the response head (`head`)

### Goal

The head is parsed, `-i` prints it, and the body is streamed to standard output (**R5** to **R8**, **R10**).

### Concepts

- **The head ends at an empty line**, and you do not know where that is until you have read it. One `read` may give you half a line, or the head and some body together. **The bytes after the head belong to the body.** Keep them.
- **Bound everything.** A server that never sends the empty line must not fill your memory.
- **Bytes, not strings.** Field values need not be UTF-8, and the body need not be text.
- **Strict where it matters.** Lenience in parsing lengths and field names is how two programs come to disagree about where a message ends, which attackers exploit (request smuggling).

Read [The head](SPEC.md#the-head).

### Steps

1. Write a buffered reader of your own, or use [`BufReader`](https://doc.rust-lang.org/std/io/struct.BufReader.html) with a limit: read one line at a time and count the bytes. [`BufRead::read_until`](https://doc.rust-lang.org/std/io/trait.BufRead.html#method.read_until) has no limit by itself; [`Read::take`](https://doc.rust-lang.org/std/io/trait.Read.html#method.take) provides one.
2. Parse into a type:

   ```rust,ignore
   pub struct Head {
       pub status: u16,
       // the status line and fields, as bytes, ready to print or look up
   }

   pub fn read_head<R: std::io::BufRead>(reader: &mut R) -> Result<Head, ResponseError> {
       todo!()
   }
   ```

3. Because it takes any [`BufRead`](https://doc.rust-lang.org/std/io/trait.BufRead.html), unit test it with a byte slice, then with a [`BufReader`](https://doc.rust-lang.org/std/io/struct.BufReader.html) of capacity 1, which splits everything.
4. Add `-i`. Then copy the rest of the stream to standard output as it arrives, flushing after each write.

### Check

```bash
printf 'HTTP/1.1 200 OK\nX-Long: one\n  two\n\nhello\n' | nc -l 8000
```

```console
$ httpr -i http://127.0.0.1:8000/
HTTP/1.1 200 OK
X-Long: one two

hello
```

(Press Ctrl-C in the `nc` terminal if your `nc` keeps the connection open.)

Run the harness with `--stage head`.

### Hints

<details>
<summary>Hint 1</summary>

[`slice::strip_suffix`](https://doc.rust-lang.org/std/primitive.slice.html#method.strip_suffix) removes LF, then an optional CR.
</details>

<details>
<summary>Hint 2</summary>

A line that does not end in LF means you hit either the limit or EOF. Your counter tells which.
</details>

<details>
<summary>Hint 3</summary>

[`io::copy`](https://doc.rust-lang.org/std/io/fn.copy.html) gives you no chance to flush in between. A short loop over `read`, or [`fill_buf`](https://doc.rust-lang.org/std/io/trait.BufRead.html#tymethod.fill_buf) and [`consume`](https://doc.rust-lang.org/std/io/trait.BufRead.html#tymethod.consume), does.
</details>

### Pitfalls

- [`Stdout`](https://doc.rust-lang.org/std/io/fn.stdout.html) is line buffered: without a flush, a body with no newline waits.
- `print!` panics when the pipe is closed (`httpr URL | head -c1`). Use `write_all` and handle the error.

### Go further

Feed `read_head` random bytes and check that it never panics.

## Stage 4: Stop at Content-Length (`length`)

### Goal

The client finishes as soon as the body is complete, and knows when it is not (**R9** to **R12**).

### Concepts

- **The length rules come in an order.** The request method and the status can overrule any field: a `HEAD` response describes a body that is not there.
- **Waiting for EOF is not enough.** A server may keep the connection open whatever you asked. And EOF cannot tell you that something is missing.
- **Ambiguity is an error.** Two different lengths mean one of them is wrong, and you cannot know which.

Read [The body length](SPEC.md#the-body-length).

### Steps

1. Express the decision as a type and a pure function, so that the order of the rules lives in one place:

   ```rust,ignore
   pub enum BodyKind {
       None,
       Length(u64),
       // chunked arrives in the next stage
       UntilClose,
   }

   pub fn body_kind(method: &str, head: &Head) -> Result<BodyKind, ResponseError> {
       todo!()
   }
   ```

2. Read exactly that many bytes, still in small pieces. EOF before the end is an error.
3. Add `-I`: method `HEAD`, print the head, no body.
4. Unit test every row of the order.

### Check

```bash
printf 'HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nabc' | nc -l 8000
```

```console
$ httpr http://127.0.0.1:8000/
abchttpr: error: the response is incomplete
```

If `nc` keeps running, press Ctrl-C in its terminal to end the connection. The `abc` came before the failure was known, and that is right. Run the harness with `--stage length`.

### Hints

<details>
<summary>Hint 1</summary>

`"+2".parse::<u64>()` succeeds. Check for digits yourself before parsing.
</details>

<details>
<summary>Hint 2</summary>

[`Read::take`](https://doc.rust-lang.org/std/io/trait.Read.html#method.take) limits a reader to the length; count what you got and compare.
</details>

### Pitfalls

- Allocating `vec![0; length]` from a number a stranger chose.
- Reading past the body from the socket and printing it. The buffer may already hold more than the body.

### Go further

Explain to yourself why a proxy and a server that pick different ones of two `Content-Length` lines are a security problem.

## Stage 5: Decode chunked bodies (`chunked`)

### Goal

`Transfer-Encoding: chunked` bodies are decoded and checked (**R12** to **R14**).

### Concepts

- **A second kind of framing.** You met length-prefixed messages in tutorial 07. Here the prefix is a line of hexadecimal, and a zero ends the list.
- **The data is opaque.** It may contain CRLF or a line that looks like a size. Count bytes; never search inside a chunk.
- **A state machine over a stream**: size line, data, CRLF, and again; then trailer lines up to an empty one.
- **Numbers from the network overflow.**

Read [Chunked bodies](SPEC.md#chunked-bodies) and follow the hex dump byte by byte.

### Steps

1. Add `BodyKind::Chunked` and complete the rules for `Transfer-Encoding`.
2. Write the decoder over a `BufRead`, writing data to any [`Write`](https://doc.rust-lang.org/std/io/trait.Write.html):

   ```rust,ignore
   pub fn read_chunked<R: std::io::BufRead, W: std::io::Write>(
       source: &mut R,
       sink: &mut W,
   ) -> Result<(), BodyError> {
       todo!()
   }
   ```

3. Reuse your limited line reader for size and trailer lines, but require CRLF this time.
4. Unit test the hex dump from the spec, one byte per `read`.

### Check

```bash
printf 'HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nWiki\r\n13;n=1\r\npedia in\r\n\r\nchunks.\r\n0\r\n\r\n' | nc -l 8000
```

```console
$ httpr http://127.0.0.1:8000/
Wikipedia in

chunks.
```

Run the harness with `--stage chunked`.

### Hints

<details>
<summary>Hint 1</summary>

[`u64::from_str_radix`](https://doc.rust-lang.org/std/primitive.u64.html#method.from_str_radix) reads hexadecimal and reports overflow. It also accepts a leading `+`, so check the characters first.
</details>

<details>
<summary>Hint 2</summary>

One chunk's data is a `Content-Length` body. Write the code once.
</details>

<details>
<summary>Hint 3</summary>

[`read_exact`](https://doc.rust-lang.org/std/io/trait.Read.html#method.read_exact) into a two-byte array reads the CRLF after the data. Its [`UnexpectedEof`](https://doc.rust-lang.org/std/io/enum.ErrorKind.html) means incomplete, not invalid.
</details>

### Pitfalls

- Allocating a buffer of the chunk's size.
- Stopping at the zero chunk without reading the trailer and the final empty line.

### Go further

Write an encoder in your tests, and check that decoding what you encoded gives back random input.

## Stage 6: Add, replace and remove fields (`headers`)

### Goal

`-H` and `-A` shape the request, and cannot be used to break it (**R15**).

### Concepts

- **Header injection.** If a value may contain CR LF, whoever controls it controls your request: they can add fields or a second request. This is a real class of vulnerability in programs that build requests from user data.
- **Some fields are not the user's.** A wrong `Content-Length` breaks the framing.
- **Names compare without case**, values do not.

Read [Request fields](SPEC.md#request-fields) again, including the list after it.

### Steps

1. Make a `Field` type whose only constructor validates name and value.
2. Accept `-H` repeatedly (a `Vec<String>` with clap) and `-A`.
3. Write the merge of built-in and user fields as a pure function, and unit test each rule.

### Check

```bash
httpr -H $'X-A: 1\r\nX-Evil: 1' http://127.0.0.1:8000/
```

It fails with status 2 before connecting. (`$'…'` is a shell feature that turns `\r\n` into real bytes.) Run the harness with `--stage headers`.

### Hints

<details>
<summary>Hint 1</summary>

[`str::trim_matches`](https://doc.rust-lang.org/std/primitive.str.html#method.trim_matches) with a list of `[' ', '\t']` trims only HTTP's white space.
</details>

<details>
<summary>Hint 2</summary>

Check the value **before** trimming with anything that would eat a CR or LF.
</details>

<details>
<summary>Hint 3</summary>

Keep the built-in fields in a list and use [`Vec::retain`](https://doc.rust-lang.org/std/vec/struct.Vec.html#method.retain) to drop the replaced ones.
</details>

### Pitfalls

- [`str::trim`](https://doc.rust-lang.org/std/primitive.str.html#method.trim) removes CR and LF too, which hides the attack you meant to catch at the ends.

### Go further

Support `-H @file`, one field per line.

## Stage 7: Choose a method and send a body (`body`)

### Goal

`-X` and `-d` work, with files and standard input (**R16**).

### Concepts

- **Methods say what you want done.** `GET` and `HEAD` only read; `POST`, `PUT`, `PATCH` and `DELETE` may change things (RFC 9110 [section 9](https://www.rfc-editor.org/rfc/rfc9110#section-9)).
- **Your body needs framing too.** You know its length, so you send `Content-Length`. It counts bytes, not characters.
- **A file is bytes.** Send it as it is.

### Steps

1. Add `-X` and `-d`. Choose the default method from the flags. Let clap declare that `-I` [conflicts](https://docs.rs/clap/latest/clap/struct.Arg.html#method.conflicts_with) with `-d` and `-X`.
2. Read `@FILE` or `@-` **before** connecting, with a limit of 16 MiB.
3. Add the two content fields.
4. Treat the method `HEAD` the same whether it came from `-I` or `-X`.

### Check

```bash
printf 'HTTP/1.1 204 No Content\r\n\r\n' | nc -l 8000
```

```bash
httpr -d name=ada http://127.0.0.1:8000/form
```

The `nc` terminal shows:

```text
POST /form HTTP/1.1
Host: 127.0.0.1:8000
User-Agent: httpr
Accept: */*
Accept-Encoding: identity
Connection: close
Content-Type: application/x-www-form-urlencoded
Content-Length: 8

name=ada
```

Run the harness with `--stage body`.

### Hints

<details>
<summary>Hint 1</summary>

[`str::strip_prefix`](https://doc.rust-lang.org/std/primitive.str.html#method.strip_prefix) tells `@file` from text.
</details>

<details>
<summary>Hint 2</summary>

Read one byte more than the limit to learn that it was exceeded.
</details>

### Pitfalls

- [`read_to_string`](https://doc.rust-lang.org/std/fs/fn.read_to_string.html) fails on a binary file.

### Go further

A server may answer `413` and close while you are still sending a large body. Make your client read that answer instead of only reporting the failed write (RFC 9112 [section 9.5](https://www.rfc-editor.org/rfc/rfc9112#section-9.5)).

## Stage 8: Write to a file, and show the conversation (`output`)

### Goal

`-o` writes a file that is either complete or absent, and `-v` shows both heads (**R17**, **R18**).

### Concepts

- **Publish atomically**, as in tutorial 07: write under a temporary name in the same folder, then [`rename`](https://doc.rust-lang.org/std/fs/fn.rename.html).
- **Diagnostics are not data.** `-v` goes to stderr, so `httpr -v URL > file` still works.
- **A server's text can drive your terminal.** Replace control characters before showing it.

### Steps

1. Give the body code a `&mut dyn Write` (or a generic one), so it does not care where bytes go.
2. Make an output type that opens the temporary file and renames it on success. Implement [`Drop`](https://doc.rust-lang.org/std/ops/trait.Drop.html) to remove it otherwise.
3. Open it only when there is a response worth writing.
4. Add `-v`.

### Check

```console
$ python3 -m http.server --bind 127.0.0.1 8000 &
$ httpr -v -o page.html http://127.0.0.1:8000/
> GET / HTTP/1.1
> Host: 127.0.0.1:8000
> User-Agent: httpr
> Accept: */*
> Accept-Encoding: identity
> Connection: close
>
< HTTP/1.0 200 OK
< Server: SimpleHTTP/0.6 Python/3.13.0
...
<
```

Versions and dates differ. Stop the server with `kill %1`. Run the harness with `--stage output`.

### Hints

<details>
<summary>Hint 1</summary>

[`OpenOptions::create_new`](https://doc.rust-lang.org/std/fs/struct.OpenOptions.html#method.create_new) never overwrites an existing file. Put the process ID in the temporary name.
</details>

<details>
<summary>Hint 2</summary>

[`Path::parent`](https://doc.rust-lang.org/std/path/struct.Path.html#method.parent) of `out.txt` is the empty path, not `.`. [`Path::with_file_name`](https://doc.rust-lang.org/std/path/struct.Path.html#method.with_file_name) avoids the question.
</details>

### Pitfalls

- A temporary file in `/tmp`: `rename` does not cross file systems.
- A [`BufWriter`](https://doc.rust-lang.org/std/io/struct.BufWriter.html) that is dropped without `flush` swallows the last error.

### Go further

Add `-D <FILE>` to write the heads to their own file.

## Stage 9: Statuses, interim responses and --fail (`fail`)

### Goal

`-f` turns error statuses into failures, and `1xx` responses are passed over (**R19**, **R20**).

### Concepts

- **A 404 is a successful exchange.** The request arrived and was answered. Whether that is a failure depends on the caller, hence the flag.
- **Scripts read exit statuses.** `httpr -f URL && use-the-file` must be safe.
- **Several responses to one request.** Interim ones come first and have no body, so the next head starts right after the empty line, possibly already in your buffer.

Read [Interim responses](SPEC.md#interim-responses).

### Steps

1. Loop on reading heads until the status is not `1xx`.
2. Refuse `101`.
3. Add `-f`. Decide before anything is written. Give it its own error variant and exit status 3.

### Check

With the Python server running:

```console
$ httpr -f http://127.0.0.1:8000/nope; echo $?
httpr: error: the server answered 404
3
```

Run the harness with `--stage fail`.

### Hints

<details>
<summary>Hint 1</summary>

The buffered reader must be the same one for all heads on a connection.
</details>

<details>
<summary>Hint 2</summary>

A range pattern, `100..=199`, reads well in a `match`.
</details>

### Pitfalls

- Creating the output file before looking at the status.

### Go further

Add `-w` to print the final status code after the body.

## Stage 10: Bound size and time (`limits`)

### Goal

No server can make your client use unbounded memory, disk or time (**R21** to **R23**).

### Concepts

- **Socket timeouts are per call.** A server sending one byte every few seconds never trips them. You need a **deadline**, and before each read you set the timeout to what is left of it.
- **A wrapper type** that implements `Read` can do this, so that the rest of your code does not think about time at all.
- **Check the declared length early**, and count what actually arrives.

Read [Timing](SPEC.md#timing) and [Limits](SPEC.md#limits-and-timeouts).

### Steps

1. Wrap the `TcpStream`:

   ```rust,ignore
   pub struct DeadlineStream {
       stream: std::net::TcpStream,
       deadline: std::time::Instant,
   }

   impl std::io::Read for DeadlineStream {
       fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
           todo!()
       }
   }
   ```

2. Do the same for writing. Cap the connect timeout by the deadline.
3. Add `--connect-timeout`, `--timeout` and `--max-size`, with ranges checked by clap.
4. Count body bytes in one place that all three body kinds pass through.
5. Check your head limit against **R21**.

### Check

```bash
nc -l 8000
```

```console
$ httpr --timeout 2 http://127.0.0.1:8000/
httpr: error: timed out
```

The wording of your message may differ; it must contain `timed out`. Run the harness with `--stage limits`.

### Hints

<details>
<summary>Hint 1</summary>

[`set_read_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.set_read_timeout) refuses a zero duration. [`checked_duration_since`](https://doc.rust-lang.org/std/time/struct.Instant.html#method.checked_duration_since) says when the deadline has passed.
</details>

<details>
<summary>Hint 2</summary>

A timed out read is `WouldBlock` on Unix and `TimedOut` on Windows.
</details>

<details>
<summary>Hint 3</summary>

A writer that wraps your output and counts is a short `impl Write`.
</details>

### Pitfalls

- A new deadline for each redirect.
- A limit on the head that only applies to each line.

### Go further

Add `--limit-rate` to slow a download on purpose.

## Stage 11: Follow redirects (`redirect`)

### Goal

With `-L`, the client follows `Location` to a new URL, up to a limit (**R24** to **R26**).

### Concepts

- **A redirect is a new request**, on a new connection, built from the old one and the response.
- **Loops happen.** Count, and stop.
- **The server chooses where you go next**, so the new URL is input and gets the same checks as one typed by the user.

Read [Redirects](SPEC.md#redirects).

### Steps

1. Separate "perform one exchange" from "decide what next". The first returns either a finished response or a place to go. A shape to aim at:

   ```rust,ignore
   enum Outcome {
       Done(/* ... */),
       Redirect { /* status, location */ },
   }
   ```

2. Add `-L` and `--max-redirs`, and write the loop.
3. For now, accept absolute URLs, and paths starting with `/`.
4. With `-i`, print each head as it arrives. Do not read the redirect's body.

### Check

```console
$ mkdir -p site/docs && echo hi > site/docs/index.html
$ python3 -m http.server --bind 127.0.0.1 --directory site 8000 &
$ httpr -L http://127.0.0.1:8000/docs
hi
```

Python redirects `/docs` to `/docs/`. Run the harness with `--stage redirect`.

### Hints

<details>
<summary>Hint 1</summary>

The output (file or stdout) lives outside the loop, so that only the last body reaches it.
</details>

<details>
<summary>Hint 2</summary>

A `for` over `0..=max_redirs` makes the limit hard to get wrong.
</details>

### Pitfalls

- With `-f`, failing on a `302`.
- Renaming the output file after a redirect response.

### Go further

Add `-w` support for the final URL.

## Stage 12: Resolve relative references (`resolve`)

### Goal

Every form of `Location` leads to the right URL (**R27**).

### Concepts

- **Relative references** work like paths in a shell: `../d` from `/a/b/c` is `/a/d`. The last segment of the base (`c`) is not a folder.
- **A written algorithm.** RFC 3986 gives this one exactly; browsers, servers and libraries must all agree on it.
- **It is pure.** Base plus reference gives a URL or an error. This is the easiest thing in the project to test well.

Read [Resolving `Location`](SPEC.md#resolving-location).

### Steps

1. Add to `url.rs`:

   ```rust,ignore
   impl Url {
       pub fn resolve(&self, reference: &str) -> Result<Url, UrlError> {
           todo!()
       }
   }
   ```

2. Turn the table of examples in the spec into unit tests **first**.
3. Write dot segment removal as its own function.

### Check

```bash
cargo test resolve
```

Name your tests so that this finds them. Then run the harness with `--stage resolve`.

### Hints

<details>
<summary>Hint 1</summary>

[`str::split('/')`](https://doc.rust-lang.org/std/primitive.str.html#method.split) and a `Vec` used as a stack handle `..`. Watch what `split` gives for a leading and a trailing slash.
</details>

<details>
<summary>Hint 2</summary>

Separate the reference into path and query before touching the path: a `..` inside a query is just text.
</details>

### Pitfalls

- Testing for `http:` with `contains("://")`: a query may hold a URL.
- Treating `..g` as a dot segment.

### Go further

RFC 3986 [section 5.4](https://www.rfc-editor.org/rfc/rfc3986#section-5.4) has more examples. Add them all.

## Stage 13: Rewrite methods and protect secrets (`methods`)

### Goal

The right method, body and fields reach each new URL (**R28**, **R29**).

### Concepts

- **History.** Browsers turned `POST` into `GET` on `301` and `302`, so the standard allows it, and `307` and `308` were added to mean "really do the same thing again".
- **Credentials belong to an origin.** A server you trust with a token can redirect you to one you do not.

Read [What the next request looks like](SPEC.md#what-the-next-request-looks-like).

### Steps

1. Keep the request as a value that each hop can change.
2. Write the rewrite as a pure function of the status, the old request and the two URLs. Test the table.
3. Once a field is dropped, it stays dropped.

### Check

Run the harness with `--stage methods`. To watch it by hand, run two `nc -l` servers on ports 8000 and 8001, answer the first with a `Location` pointing at the second, and send `-H 'Authorization: secret'`.

### Hints

<details>
<summary>Hint 1</summary>

Removing from the request value itself, not from a copy, gives you "stays dropped" for nothing.
</details>

### Pitfalls

- Comparing host names with case.
- Comparing the port as written, so that `http://a/` and `http://a:80/` differ.

### Go further

Add `-u user:password` with `Authorization: Basic` (RFC 7617; you will need to write base64), and make sure it obeys **R29**.

## Stage 14: Configuration file and environment (`config`)

### Goal

Every setting comes from a flag, the environment, the file or a default, in that order (**R30**).

### Concepts

The pattern from tutorial 03: clap arguments are `Option<T>` with `env` attached and **no** clap default; a `serde` struct mirrors the file with [`deny_unknown_fields`](https://serde.rs/container-attrs.html#deny_unknown_fields) on every level; one pure function merges them.

### Steps

1. Attach the environment variables.
2. Define the file structure in `config.rs`.
3. Write the merge, and unit test it.
4. Apply the same checks to file values as to flags: ranges, field syntax, user agent. Name the key in the message.
5. All configuration problems are exit status 2.

### Check

```bash
printf '[client]\nfollow = true\nheaders = ["X-From: file"]\n' > httpr.toml
```

```bash
httpr -v --config httpr.toml http://127.0.0.1:8000/docs
```

The request has `X-From: file` and the redirect is followed. Run the harness with `--stage config`.

### Hints

<details>
<summary>Hint 1</summary>

[`Option::or`](https://doc.rust-lang.org/std/option/enum.Option.html#method.or) then [`unwrap_or`](https://doc.rust-lang.org/std/option/enum.Option.html#method.unwrap_or) reads like the precedence rule.
</details>

### Pitfalls

- Printing only the outer error. With `anyhow`, `{:#}` shows the causes.

### Go further

Read a default configuration file from your home directory, and add `--no-config`.

## Stage 15: Stop cleanly on Ctrl-C (`interrupt`)

### Goal

Ctrl-C ends a download at once, leaves no temporary file and exits with status 130 (**R31**).

### Concepts

- **The default action of SIGINT** kills the process where it stands: no `Drop` runs, and your temporary file stays behind.
- **The main thread is blocked** in a read, perhaps for a long time. It cannot poll a flag unless the read returns.
- **130** is 128 plus the signal number 2, the shell's way of saying "interrupted".

### Steps

1. Choose between two designs. Either the handler itself removes the temporary file and calls [`process::exit`](https://doc.rust-lang.org/std/process/fn.exit.html), sharing the path with the rest of the program through a [`Mutex`](https://doc.rust-lang.org/std/sync/struct.Mutex.html); or it sets an [`AtomicBool`](https://doc.rust-lang.org/std/sync/atomic/struct.AtomicBool.html) that your deadline reader checks between short reads, so that the error returns up the stack and `Drop` cleans up.
2. Install the handler in `main`.

### Check

```bash
python3 -c 'print("HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\nabc", end="", flush=True); import time; time.sleep(60)' | nc -l 8000
```

```console
$ httpr -o out http://127.0.0.1:8000/
^C
$ echo $?
130
$ ls -a | grep out
```

`grep` finds nothing: neither `out` nor a temporary file is there. Run the whole suite by leaving out `--stage`.

### Hints

<details>
<summary>Hint 1</summary>

In the second design, a slice that times out is not the deadline: check both, and read again.
</details>

<details>
<summary>Hint 2</summary>

Connecting and resolving block too. What happens if Ctrl-C arrives then?
</details>

### Pitfalls

- `process::exit` in the middle of the code, which skips every `Drop`.

### Go further

Print how many bytes had arrived when you were interrupted.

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

Finally, fetch something from a server you did not write, and compare with `curl`:

```bash
python3 -m http.server --bind 127.0.0.1 8000
```

```bash
httpr -o mine http://127.0.0.1:8000/Cargo.toml && curl -s -o theirs http://127.0.0.1:8000/Cargo.toml && cmp mine theirs
```
