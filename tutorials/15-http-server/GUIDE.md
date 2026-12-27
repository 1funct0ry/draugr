# 15. HTTP static file server: guide

Keep the [specification](SPEC.md) open. This guide tells you what to build and in what order; the specification says exactly how it must behave.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new servr
```

```bash
cd servr
```

Add these dependencies to `Cargo.toml`:

```toml
[dependencies]
anyhow = "1.0.105"
clap = { version = "4.6.10", features = ["derive", "env"] }
ctrlc = { version = "3.5.4", features = ["termination"] }
env_logger = "0.11.13"
httpdate = "1.0.4"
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
| [`httpdate`](https://docs.rs/httpdate) | Writing and reading HTTP dates. Calendars are not what this tutorial teaches |
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | The configuration file (stage 11) |
| [`ctrlc`](https://docs.rs/ctrlc) | Running your code on Ctrl-C (stage 12) |

No HTTP, MIME or URL crate: those are what you are writing.

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs       parse arguments, set up logging, call the library, choose the exit code
  lib.rs        declares the modules
  server.rs     accepting, the connection limit, shutdown
  connection.rs the life of one connection: request after request
  request.rs    parsing the head
  body.rs       framing and discarding request bodies
  target.rs     from request target to a path inside the root
  files.rs      opening files, content types
  response.rs   status lines, fields, sending
  config.rs     the configuration file and precedence
```

To run the harness, stay in the Draugr repository and point it at your binary:

```bash
cargo run -p draugr-harness -- 15 --bin /path/to/servr/target/debug/servr --stage start
```

`--stage` runs every stage up to and including the one named, so earlier work stays checked. Run `cargo build` in your project first.

Run these in your project as you go, not only at the end:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

Make a small site in your project to try things on:

```bash
mkdir -p site/docs && printf 'hello\n' > site/hello.txt && printf '<h1>home</h1>\n' > site/index.html && printf '<p>docs</p>\n' > site/docs/index.html
```

## Stage 1: Parse the command line and listen (`start`)

### Goal

`servr --root site` checks the directory, binds, logs its address and waits (**R1** to **R3**).

### Concepts

- **Fail before you serve.** A bad root or a port in use should end the program at once, with a message naming the thing that is wrong, not turn every request into an error.
- **Exit statuses** say whose fault it was: 2 for what the user gave, 1 for what the system refused.
- **Port 0** asks the system for a free port, which is why you log the address you *got*, not the one you asked for.

Read [Command line](SPEC.md#command-line) and [Errors and exit codes](SPEC.md#errors-and-exit-codes).

### Steps

1. Define the flags with clap's derive. Only `--root`, `--host` and `--port` need to do anything yet.
2. Set up `env_logger` with `info` as the default level.
3. In the library, check that the root is a directory you can read.
4. Bind, log `listening on ...`, and for now accept and drop connections.
5. Give your library an error type that lets `main` choose between status 1 and 2.

### Check

```console
$ servr --root nowhere; echo $?
servr: error: cannot read root directory nowhere: No such file or directory (os error 2)
2
```

The exact words are yours; the path and the status are not. Run the harness with `--stage start`.

### Hints

<details>
<summary>Hint 1</summary>

A directory you cannot list is not "readable". [`fs::read_dir`](https://doc.rust-lang.org/std/fs/fn.read_dir.html) fails for a file, a missing path and a forbidden one.
</details>

<details>
<summary>Hint 2</summary>

[`TcpListener::local_addr`](https://doc.rust-lang.org/std/net/struct.TcpListener.html#method.local_addr) gives the address after binding.
</details>

### Pitfalls

- Making `--root` required in clap. Stage 11 lets it come from a file, so check it yourself.

### Go further

Accept the root as an optional positional argument too.

## Stage 2: Read a request and answer it (`head`)

### Goal

The server reads one request head, answers `404` to every well-formed request and `400` to a malformed one, then closes safely (**R6** to **R8**).

### Concepts

- **The same stream problem, from the other side.** A `read` may return half a line, or a request and the start of the next one. Read through a buffer that lives as long as the connection.
- **Be strict with requests.** A server often sits behind another one. If the two read the same bytes differently, an attacker can hide a second request inside the first (*request smuggling*). So white space before a colon, folded lines and stray CRs are refused rather than repaired.
- **Fixed response order.** Status line, `Date`, `Server`, then the rest. Build the head as one buffer and write it once.

Read [The request head](SPEC.md#the-request-head), [Processing a request](SPEC.md#processing-a-request) steps 2 and 4, [Responses](SPEC.md#responses) and *Closing safely* under [Persistent connections](SPEC.md#persistent-connections).

### Steps

1. Write a function that reads one line, up to a byte limit, from any [`BufRead`](https://doc.rust-lang.org/std/io/trait.BufRead.html). It must be able to say "too long" and "the stream ended" separately.
2. Define what a parsed request is, and parse the request line and the field lines into it. Work in bytes: a field value need not be UTF-8.

   ```rust,ignore
   pub struct Request {
       pub method: String,
       pub target: String,
       pub minor_version: u8,
       pub fields: Vec<(String, Vec<u8>)>,
   }
   ```

3. Write the response head builder. [`httpdate::fmt_http_date`](https://docs.rs/httpdate/latest/httpdate/fn.fmt_http_date.html) formats a `SystemTime`.
4. Send the `404` or `400` with its one-line body and `Connection: close`.
5. Close in two steps: [`shutdown(Shutdown::Write)`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.shutdown), then read and discard for a short while.
6. Unit test the parser with input that arrives one byte at a time.

### Check

```bash
cargo run -- --root site
```

```bash
printf 'GET /x HTTP/1.1\r\nHost: h\r\n\r\n' | nc 127.0.0.1 8080
```

```console
HTTP/1.1 404 Not Found
Date: Sat, 26 Dec 2026 09:00:00 GMT
Server: servr
Content-Type: text/plain; charset=utf-8
Content-Length: 14
Connection: close

404 Not Found
```

Send `printf 'GET /\r\n\r\n'` and get a `400`. Run the harness with `--stage head`.

### Hints

<details>
<summary>Hint 1</summary>

[`Read::take`](https://doc.rust-lang.org/std/io/trait.Read.html#method.take) on a `&mut` reader caps how much [`read_until`](https://doc.rust-lang.org/std/io/trait.BufRead.html#method.read_until) can collect.
</details>

<details>
<summary>Hint 2</summary>

`split(' ')` keeps empty pieces, so two spaces give four parts. That is what you want. `split_whitespace` would hide the mistake.
</details>

<details>
<summary>Hint 3</summary>

A `&TcpStream` implements both `Read` and `Write`, so a `BufReader<&TcpStream>` and writes to the same stream can live side by side.
</details>

### Pitfalls

- Creating a new `BufReader` for each line: it throws away what it had buffered.
- Using `lines()`, which needs UTF-8 and has no length limit.
- Several small writes for one head. They can go out as several packets.

### Go further

Feed your parser random bytes in a loop and check that it never panics.

## Stage 3: Serve a file (`files`)

### Goal

A request for a file gets its bytes, type, length and date. `HEAD` gets the same without the bytes (**R11**, **R13**, **R14**).

### Concepts

- **Content-Type** is how the other side knows whether it received a page, a picture or a program. Guess wrong and a browser shows your CSS as text. There is no magic: here it is a table from extension to type.
- **`Content-Length` is a promise.** It is what will let the connection stay open in stage 6, so it must be exactly right.
- **Stream, do not load.** Memory must not grow with the file.

Read [Content types](SPEC.md#content-types) and [Responses](SPEC.md#responses).

For now, treat the path as a plain file name under the root: drop the query and the leading `/`. **This is not safe yet.** Do not run it on anything but `127.0.0.1` before stage 4.

### Steps

1. Write the content type function and test it, including upper case and names without an extension.
2. Open the file, then ask **the open file** for its [`metadata`](https://doc.rust-lang.org/std/fs/struct.File.html#method.metadata). Length and date then describe the bytes you will read.
3. Send the head, then copy exactly the promised number of bytes.
4. For `HEAD`, stop after the head. Make sure error responses do too.
5. Add `Last-Modified`, following the rules for odd times.

### Check

```console
$ curl -sI http://127.0.0.1:8080/hello.txt
HTTP/1.1 200 OK
Date: Sat, 26 Dec 2026 09:00:00 GMT
Server: servr
Content-Type: text/plain; charset=utf-8
Content-Length: 6
Last-Modified: Sat, 26 Dec 2026 08:59:00 GMT
Connection: close
```

Run the harness with `--stage files`.

### Hints

<details>
<summary>Hint 1</summary>

[`std::io::copy`](https://doc.rust-lang.org/std/io/fn.copy.html) from `file.take(length)` returns how much it copied. If that is less than `length`, the file shrank.
</details>

<details>
<summary>Hint 2</summary>

[`Path::extension`](https://doc.rust-lang.org/std/path/struct.Path.html#method.extension) and [`eq_ignore_ascii_case`](https://doc.rust-lang.org/std/primitive.str.html#method.eq_ignore_ascii_case).
</details>

### Pitfalls

- [`httpdate::fmt_http_date`](https://docs.rs/httpdate/latest/httpdate/fn.fmt_http_date.html) **panics** for a time before 1970. A file can have one.
- Asking the path for the size and then opening it: the file may have changed in between.

### Go further

Add `X-Content-Type-Options: nosniff` and find out what it stops. (Remove it before running the harness, which expects the listed fields.)

## Stage 4: Turn a path into a file, safely (`paths`)

### Goal

Paths are decoded and checked, hidden files and links stay private, and directories redirect or serve their index (**R15** to **R17**).

### Concepts

- **Path traversal** is the oldest web server bug: `/../../etc/passwd`, or the same thing disguised as `%2e%2e`.
- **Decode once, then check.** Checking before decoding misses the disguise; decoding twice creates a new one.
- **Check pieces, not strings.** Split at `/` first, decode each piece, and judge each piece. A list of safe names cannot climb.
- **A redirect is output built from input.** The spec's rule about leading slashes prevents sending people to another site.

Read [From path to file](SPEC.md#from-path-to-file) twice. Tutorial 12 had the same problem without the percent signs.

### Steps

1. Write a pure function from the request path to a checked result:

   ```rust,ignore
   pub struct RelativePath {
       pub segments: Vec<String>,
       pub trailing_slash: bool,
   }

   pub fn decode_path(path: &str) -> Result<RelativePath, PathError> {
       todo!()
   }
   ```

2. Test it hard. It needs no network and no file system.
3. Walk the segments from the root, looking at each with [`fs::symlink_metadata`](https://doc.rust-lang.org/std/fs/fn.symlink_metadata.html), which does not follow links.
4. Decide between file, redirect, index, `403` and `404`. An `enum` for the decision keeps this apart from the sending.
5. Add `--index`.

### Check

`curl` tidies `..` away before sending unless you tell it not to:

```console
$ curl -s --path-as-is http://127.0.0.1:8080/%2e%2e/Cargo.toml
400 Bad Request
$ curl -si http://127.0.0.1:8080/docs | grep -e HTTP -e Location
HTTP/1.1 301 Moved Permanently
Location: /docs/
```

Run the harness with `--stage paths`.

### Hints

<details>
<summary>Hint 1</summary>

Decode into bytes (`Vec<u8>`), then use [`String::from_utf8`](https://doc.rust-lang.org/std/string/struct.String.html#method.from_utf8) once per piece. `%C3%A9` is two bytes and one character.
</details>

<details>
<summary>Hint 2</summary>

[`u8::is_ascii_hexdigit`](https://doc.rust-lang.org/std/primitive.u8.html#method.is_ascii_hexdigit) and [`char::to_digit`](https://doc.rust-lang.org/std/primitive.char.html#method.to_digit).
</details>

<details>
<summary>Hint 3</summary>

Look at [`io::ErrorKind`](https://doc.rust-lang.org/std/io/enum.ErrorKind.html) to tell "not there" from "not allowed". Two kinds beyond `NotFound` also mean the path does not exist.
</details>

### Pitfalls

- [`Path::join`](https://doc.rust-lang.org/std/path/struct.Path.html#method.join) **replaces** the whole path when the argument is absolute.
- Using [`canonicalize`](https://doc.rust-lang.org/std/fs/fn.canonicalize.html) and then `starts_with`: it follows links, which you must refuse.
- Opening a named pipe blocks until someone writes to it. Check the file type **before** opening.

### Go further

There is a gap between checking a file and opening it. What would someone need to do in that gap, and who is able to? Read about `openat` and `O_NOFOLLOW`.

## Stage 5: Versions, Host, methods and targets (`rules`)

### Goal

The server enforces HTTP's rules about what may be asked (**R9** to **R12**).

### Concepts

- **`Host`** lets one address serve many sites. HTTP/1.1 made it mandatory, and ambiguity about it is dangerous, so zero or two is an error.
- **`405` or `501`?** "I know the word, but not here" against "I do not know the word". A `405` must say what would work.
- **Order matters.** A request can be wrong in several ways. The table of steps picks one answer.

Read [Host](SPEC.md#host), [Methods](SPEC.md#methods) and [The request target](SPEC.md#the-request-target).

### Steps

1. Turn the method into an `enum` with a variant for each of the three answers.
2. Add the version and `Host` checks in their places in the order.
3. Accept absolute-form. Reduce both forms to a path and an optional query before anything else looks at them.
4. Give your request type one method that returns every value of a field, ignoring case. You will use it all the time from here.

### Check

```console
$ curl -si -X DELETE http://127.0.0.1:8080/hello.txt | grep -e HTTP -e Allow
HTTP/1.1 405 Method Not Allowed
Allow: GET, HEAD
$ printf 'GET http://x/hello.txt HTTP/1.1\r\nHost: h\r\n\r\n' | nc 127.0.0.1 8080 | tail -n 1
hello
```

Run the harness with `--stage rules`.

### Hints

<details>
<summary>Hint 1</summary>

[`str::get`](https://doc.rust-lang.org/std/primitive.str.html#method.get) takes a range and returns `None` rather than panicking when the target is shorter than `http://`.
</details>

### Pitfalls

- Matching methods without regard to case.
- Sending `Allow` on the `501`, or forgetting it on the `405`.

### Go further

Answer `OPTIONS` with `204` and `Allow`. The harness expects `405`, so keep it on a branch.

## Stage 6: Keep the connection open (`keepalive`)

### Goal

One connection serves many requests, in order, until a rule says stop (**R19** to **R21**).

### Concepts

- **Why keep it open.** A new TCP connection costs a round trip before anything is sent, and starts slowly. A page with twenty files should not pay that twenty times.
- **Framing is now everything.** When the server closed after each response, a wrong length hurt one response. Now it corrupts all that follow.
- **Pipelined** requests may already be in your buffer. Do not wait for the network before looking there.
- **Who decides.** The rules differ between HTTP/1.0 and 1.1, and the response must say what you chose.

Read [Persistent connections](SPEC.md#persistent-connections).

### Steps

1. Turn the connection code into a loop: read a request, respond, decide.
2. Write the decision as a pure function of the version, the `Connection` values, the request count and whether the failure closes. Test the list in the spec.
3. Have each error say whether it allows the connection to continue.
4. A client that closes between requests is normal. It is not an error and gets no response.
5. Add `--max-requests`.

### Check

```console
$ curl -sv http://127.0.0.1:8080/hello.txt http://127.0.0.1:8080/docs/ 2>&1 | grep -i 're-using\|reusing'
* Re-using existing connection with host 127.0.0.1
```

Your version of `curl` may word this differently. Run the harness with `--stage keepalive`.

### Hints

<details>
<summary>Hint 1</summary>

The `BufReader` must be made **outside** the loop.
</details>

<details>
<summary>Hint 2</summary>

A field that is a list: split every value at commas, trim each item, compare without case.
</details>

<details>
<summary>Hint 3</summary>

A response that waits a few tenths of a second on a kept connection is often the head and the body going out as two small writes. Read about [Nagle's algorithm](https://en.wikipedia.org/wiki/Nagle%27s_algorithm) and [`set_nodelay`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.set_nodelay).
</details>

### Pitfalls

- Treating end of stream before the first byte as a `400`.
- Forgetting `Content-Length` on some response. The client then waits for ever.

### Go further

Measure 1000 requests on one connection against 1000 connections.

## Stage 7: Serve many connections at once (`many`)

### Goal

Slow clients do not delay others, and the number of connections is bounded (**R27** to **R29**).

### Concepts

- **Keep-alive raises the stakes.** A connection that is doing nothing still holds its thread.
- **Thread per connection with a cap**, as in tutorials 03 and 12.
- **A count that cannot leak.** If a thread panics or returns early, its place must still be freed.

Read [Timing](SPEC.md#timing) and **R28**.

### Steps

1. Spawn a thread for each accepted connection.
2. Count open connections. Over `max_connections`, drop the new stream.
3. Free the place in a [`Drop`](https://doc.rust-lang.org/std/ops/trait.Drop.html) implementation.
4. Log and carry on after errors from one connection, and from `accept` itself.

### Check

Leave a connection idle in one terminal with `nc 127.0.0.1 8080`, and fetch from another. Run the harness with `--stage many`.

### Hints

<details>
<summary>Hint 1</summary>

An [`Arc`](https://doc.rust-lang.org/std/sync/struct.Arc.html) around an [`AtomicUsize`](https://doc.rust-lang.org/std/sync/atomic/struct.AtomicUsize.html), and a small guard type that decrements it.
</details>

<details>
<summary>Hint 2</summary>

[`thread::Builder::spawn`](https://doc.rust-lang.org/std/thread/struct.Builder.html#method.spawn) returns an error where `thread::spawn` panics.
</details>

### Pitfalls

- An `accept` loop that spins at full speed when the system is out of file descriptors. Sleep a moment after an accept error.

### Go further

Replace the threads with a fixed pool fed by a bounded channel. What happens to an idle keep-alive connection now?

## Stage 8: Read request bodies (`bodies`)

### Goal

A request body of either framing is read and discarded, and `Expect: 100-continue` is answered (**R22**, **R23**).

### Concepts

- **You do not want the body, but you must read it.** Otherwise it becomes the next "request". A body crafted to look like one is exactly how smuggling works.
- **Two framings that disagree** (`Content-Length` and `Transfer-Encoding`) are the other classic route. Refuse, and close.
- **`100 Continue`** lets a client ask before sending a large upload, so it can be refused without sending it.
- You wrote a chunked decoder in tutorial 14. This one checks more limits and keeps nothing.

Read [The request body](SPEC.md#the-request-body), [Chunked bodies](SPEC.md#chunked-bodies) and [Expect: 100-continue](SPEC.md#expect-100-continue). Follow the hex dump there.

### Steps

1. Decide the framing as a pure function of the version and fields:

   ```rust,ignore
   pub enum Framing {
       None,
       Length(u64),
       Chunked,
   }

   pub fn framing(request: &Request, max_body: u64) -> Result<Framing, HttpError> {
       todo!()
   }
   ```

2. Write the discarding of a length-framed body, then of a chunked one, over `BufRead`.
3. Send `100 Continue` when the rules say so, between the two.
4. Slot this in **before** the method check.
5. Unit test the chunked reader one byte at a time, and with every size of limit around the body's size.

### Check

```console
$ curl -s -d 'name=ada' http://127.0.0.1:8080/x
405 Method Not Allowed
$ curl -sv -H 'Expect: 100-continue' -d 'name=ada' http://127.0.0.1:8080/x 2>&1 | grep '< HTTP'
< HTTP/1.1 100 Continue
< HTTP/1.1 405 Method Not Allowed
```

Run the harness with `--stage bodies`.

### Hints

<details>
<summary>Hint 1</summary>

[`std::io::copy`](https://doc.rust-lang.org/std/io/fn.copy.html) into [`std::io::sink()`](https://doc.rust-lang.org/std/io/fn.sink.html) discards without allocating. Check how much it copied.
</details>

<details>
<summary>Hint 2</summary>

[`u64::from_str_radix`](https://doc.rust-lang.org/std/primitive.u64.html#method.from_str_radix) accepts a leading `+`, and so does `str::parse` for decimals. Check the characters first.
</details>

<details>
<summary>Hint 3</summary>

Test the running total with [`checked_add`](https://doc.rust-lang.org/std/primitive.u64.html#method.checked_add) **before** reading the chunk, not after.
</details>

### Pitfalls

- Allocating a buffer as large as the client says.
- Sending `100` and then `413`. Decide first.

### Go further

Read about [request smuggling](https://www.rfc-editor.org/rfc/rfc9112#section-11.2) and write down which rule in your server stops each variant.

## Stage 9: Bound size and time (`limits`)

### Goal

Oversized requests get `414`, `431` or `413`, idle connections are closed and slow requests get `408` (**R24** to **R26**).

### Concepts

- **Everything a client controls needs a limit**: the length of a line, of the head, the number of fields, the body, the time, the number of connections.
- **A socket timeout is not a deadline.** [`set_read_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.set_read_timeout) restarts with every `read`, so a client sending one byte every few seconds stays for ever (the *slowloris* attack).
- **Two clocks**: one for waiting for a request to begin, another for it to finish.
- **Answering a client that is still sending** is why stage 2 closed in two steps.

Read [Limits and timeouts](SPEC.md#limits-and-timeouts) and [States](SPEC.md#states).

### Steps

1. Give the head reader a remaining budget for the whole head, a limit for the request line and a count of fields.
2. Put a type of your own between the `TcpStream` and the `BufReader`. It implements `Read`, holds an optional deadline, and before each read sets the socket timeout to the time that is left.
3. Wait for the first byte with the idle limit, without consuming it. Then start the request deadline.
4. Tell a timeout apart from other errors, and answer `408` only if the request had started.
5. Set a write timeout.
6. Bound the drain before closing by time as well, so that a client that never stops cannot hold you.

### Check

```console
$ (printf 'GET / HT'; sleep 15) | nc 127.0.0.1 8080 | head -n 1
HTTP/1.1 408 Request Timeout
$ printf 'GET /%09000d HTTP/1.1\r\n\r\n' 0 | nc 127.0.0.1 8080 | head -n 1
HTTP/1.1 414 URI Too Long
```

Run the harness with `--stage limits`.

### Hints

<details>
<summary>Hint 1</summary>

[`BufRead::fill_buf`](https://doc.rust-lang.org/std/io/trait.BufRead.html#tymethod.fill_buf) waits for data without consuming it, and returns at once if a pipelined request is already buffered.
</details>

<details>
<summary>Hint 2</summary>

A read timeout appears as `WouldBlock` on some systems and `TimedOut` on others. A timeout of zero is refused by `set_read_timeout`.
</details>

<details>
<summary>Hint 3</summary>

[`BufReader::get_mut`](https://doc.rust-lang.org/std/io/struct.BufReader.html#method.get_mut) lets you change the deadline inside the reader between requests.
</details>

### Pitfalls

- [`Instant`](https://doc.rust-lang.org/std/time/struct.Instant.html) subtraction can panic. Use `saturating_duration_since`.
- A limit on each line but none on the whole head.

### Go further

Limit the connections per client address, so that one client cannot take every place.

## Stage 10: Answer 304 Not Modified (`conditional`)

### Goal

A client with a current copy is told so, and nothing is sent twice (**R18**).

### Concepts

- **Caching by date.** You send `Last-Modified`; the client sends it back as `If-Modified-Since`.
- **Whole seconds.** The HTTP date has no fractions, but the file system's time does.
- **Old formats.** Servers must still read two obsolete date forms.
- **A `304` has no body and no `Content-Length`**, and the connection goes on.

Read [If-Modified-Since](SPEC.md#if-modified-since).

### Steps

1. Parse the field with [`httpdate::parse_http_date`](https://docs.rs/httpdate/latest/httpdate/fn.parse_http_date.html), which knows all three forms.
2. Write the decision as a function of the request and the file's time, with every reason to ignore the field. Test it.
3. Add the `304` response.

### Check

```console
$ curl -s -o /dev/null -w '%{http_code}\n' -H "If-Modified-Since: $(date -u '+%a, %d %b %Y %H:%M:%S GMT')" http://127.0.0.1:8080/hello.txt
304
$ curl -s -o copy.txt http://127.0.0.1:8080/hello.txt -R
$ curl -s -o /dev/null -w '%{http_code}\n' -z copy.txt http://127.0.0.1:8080/hello.txt
304
```

(`date` prints English names only in an English or `C` locale.) Run the harness with `--stage conditional`.

### Hints

<details>
<summary>Hint 1</summary>

[`duration_since(UNIX_EPOCH)`](https://doc.rust-lang.org/std/time/struct.SystemTime.html#method.duration_since) then [`as_secs`](https://doc.rust-lang.org/std/time/struct.Duration.html#method.as_secs) drops the fraction.
</details>

### Pitfalls

- Comparing the full `SystemTime`: the file then always looks newer than the date you sent, and nothing is ever `304`.

### Go further

Add an `ETag` made from size and time, and `If-None-Match`. (The harness sends a tag that never matches.)

## Stage 11: Read a configuration file (`config`)

### Goal

Every setting comes from a flag, the environment, the file or a default, in that order, and extra content types can be listed (**R4**, **R14**).

### Concepts

The pattern from tutorial 03: clap arguments are `Option<T>` with `env` attached and **no** clap default; a `serde` struct mirrors the file with [`deny_unknown_fields`](https://serde.rs/container-attrs.html#deny_unknown_fields); one pure function merges them.

One new thing: `[types]` has keys you do not know in advance, and its values go **into a response field**. A value with a line break would let the file add fields. Check it when you load it.

Read [Configuration](SPEC.md#configuration).

### Steps

1. Attach the environment variables.
2. Define the file structure; make `[types]` a map.
3. Write the merge, and unit test it.
4. Apply the same range checks to file values as to flags, and name the key in the message.
5. Share the finished settings with every connection thread.

### Check

```bash
printf '[server]\nroot = "site"\n[types]\ntxt = "text/x-mine"\n' > servr.toml
```

```bash
cargo run -- --config servr.toml
```

```console
$ curl -sI http://127.0.0.1:8080/hello.txt | grep Content-Type
Content-Type: text/x-mine
```

Run the harness with `--stage config`.

### Hints

<details>
<summary>Hint 1</summary>

A [`BTreeMap<String, String>`](https://doc.rust-lang.org/std/collections/struct.BTreeMap.html) field with `#[serde(default)]` takes any keys. Lower-case them after loading.
</details>

<details>
<summary>Hint 2</summary>

[`Option::or`](https://doc.rust-lang.org/std/option/enum.Option.html#method.or) then [`unwrap_or`](https://doc.rust-lang.org/std/option/enum.Option.html#method.unwrap_or) reads like the precedence rule.
</details>

### Pitfalls

- Printing only the outer error. With `anyhow`, `{:#}` shows the causes.

### Go further

Add `[[mount]]` entries that publish other directories under a prefix, and see what it does to your path rules.

## Stage 12: Stop cleanly, and log every response (`shutdown`)

### Goal

Ctrl-C stops the server without cutting a request in half, and every response is in the log (**R5**, **R30**).

### Concepts

- **Draining.** Stop accepting, close what is idle, finish what has begun, then exit.
- **Blocked threads cannot read a flag.** An idle keep-alive connection sits in a `read`. Something has to wake it, or the read has to be short.
- **Access logs** record who asked for what and what they got. The request line is text a stranger chose, going to your terminal: escape it.

Read **R5** and **R30** under [Behavior](SPEC.md#behavior).

### Steps

1. Install the handler. It sets a flag that the accept loop and every connection can see.
2. Choose how to wake the accept loop: a non-blocking listener that you poll, or a connection to yourself from the handler.
3. Choose how to wake idle connections. Either wait for the first byte in short slices and check the flag between them; or keep a registry of streams with their state, and shut down the reading side of the idle ones.
4. A request that has started keeps its deadline, and its response says `Connection: close`.
5. Wait for the connection threads before returning from the library.
6. Log each response once, in one place. That includes the errors that never had a full request.

### Check

Start the server, leave `nc 127.0.0.1 8080` open in another terminal, and press Ctrl-C. Both end at once, and `echo $?` prints `0`. Then run the whole suite by leaving out `--stage`.

### Hints

<details>
<summary>Hint 1</summary>

[`thread::scope`](https://doc.rust-lang.org/std/thread/fn.scope.html) waits for every thread started in it, and lets them borrow the settings.
</details>

<details>
<summary>Hint 2</summary>

[`TcpStream::peek`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.peek) with a short read timeout waits for data without taking it. Check your buffer first: a pipelined request is there, not in the socket.
</details>

<details>
<summary>Hint 3</summary>

[`u8::is_ascii_graphic`](https://doc.rust-lang.org/std/primitive.u8.html#method.is_ascii_graphic) and `{:02x}` cover the escaping.
</details>

### Pitfalls

- A short slice that times out is not the idle limit. Keep track of both.
- On macOS and some other systems, a stream accepted from a non-blocking listener is non-blocking too. Call [`set_nonblocking(false)`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.set_nonblocking).
- `process::exit` in the handler, which cuts every response.

### Go further

Exit at once on a second Ctrl-C, and add a `--grace` period that bounds the first.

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

Finally, serve a real page: put some HTML, a stylesheet and a picture in `site/`, open `http://127.0.0.1:8080/` in your browser, and watch the log. Reload, and see which requests come back `304`.
