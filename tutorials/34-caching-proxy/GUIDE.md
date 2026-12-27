# 34. HTTP caching proxy: guide

Fifteen stages. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R6** refer to it.

The first seven stages make a correct proxy. The next six make it cache. The last two bound it and finish it.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new larder
```

```bash
cd larder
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
| [`thiserror`](https://docs.rs/thiserror), [`anyhow`](https://docs.rs/anyhow) | Error types in the library, context in the binary |
| [`log`](https://docs.rs/log), [`env_logger`](https://docs.rs/env_logger) | Diagnostics and the access log, on stderr |
| [`httpdate`](https://docs.rs/httpdate) | Writing and reading HTTP dates. Calendars are not what this tutorial teaches |
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | The configuration file (stage 15) |
| [`ctrlc`](https://docs.rs/ctrlc) | Running your code on Ctrl-C (stage 15) |

Do not add an HTTP or caching crate: they are the lesson.

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs        parse arguments, set up logging, call the library, choose the exit code
  lib.rs         declares the modules
  head.rs        request and response heads, fields; no sockets
  body.rs        reading and writing the three framings
  server.rs      listening, client connections, errors, shutdown
  forward.rs     talking to the origin
  tunnel.rs      CONNECT
  directives.rs  Cache-Control
  freshness.rs   lifetime and age; no sockets, no clock of its own
  cache.rs       entries, Vary, invalidation, eviction; no sockets
  config.rs      the configuration file and precedence
```

The caching rules are where the subtle mistakes live. Keep `directives.rs`, `freshness.rs` and `cache.rs` free of sockets, and pass the time in as an argument, so that unit tests can make a response a day old in no time.

To run the harness, stay in the Draugr repository and point it at your binary:

```bash
cargo run -p draugr-harness -- 34 --bin /path/to/larder/target/debug/larder --stage listen
```

`--stage` runs every stage up to and including the one named, so earlier work stays checked. Run `cargo build` in your project first.

Run these in your project as you go, not only at the end:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

### An origin to practise on

In a terminal of its own, serve a folder with an old file in it:

```bash
mkdir -p site && echo 'hello from the origin' > site/hello.txt && TZ=UTC touch -t 202001010000 site/hello.txt
```

```bash
python3 -m http.server 8000 --bind 127.0.0.1 --directory site
```

It logs each request it gets, which is how you will see whether your proxy asked. The old modification time matters from stage 8 on.

## Stage 1: Listen and refuse bad requests (`listen`)

### Goal

`larder` listens, reads a request head, and answers everything it cannot accept with the right error (**R1**, **R2**, **R3**).

### Concepts

- **A proxy is addressed differently.** A web server gets `GET /a`; a proxy gets `GET http://host/a`, because it has to be told where to go. Study [Message format](SPEC.md#message-format).
- **Order of checks.** Two things may be wrong with one request. [Handling a request](SPEC.md#handling-a-request) says which one you report.
- **Refuse, do not repair.** A proxy that guesses what a malformed request meant may guess differently from the server behind it. That disagreement is how requests get smuggled past a proxy.
- **Lingering close.** Closing a socket that still holds unread bytes resets the connection, and the peer may lose your error. See [Errors of the proxy's own](SPEC.md#errors-of-the-proxys-own).

### Steps

1. Define the flags with `clap`'s derive API. All of them can wait except `--host`, `--port` and `--timeout`, but the harness reads `--help`, so declare `--connect-port` and `--max-size` now.
2. Bind a [`TcpListener`](https://doc.rust-lang.org/std/net/struct.TcpListener.html), log `listening on` with [`local_addr`](https://doc.rust-lang.org/std/net/struct.TcpListener.html#method.local_addr), and handle each connection on its own thread.
3. Write a head reader that works on any [`BufRead`](https://doc.rust-lang.org/std/io/trait.BufRead.html), with a limit on the total. You will use it for the client's side and the origin's side.
4. Parse the head into your own types. Field values are bytes, not `str`.
5. Parse the target into a form your code can use: scheme, host, port, path and query. Keep the authority exactly as written too.
6. Make one error type for everything you can refuse, and one place that turns it into a status. These signatures are a starting point:

   ```rust,ignore
   pub enum Refusal {
       BadRequest,
       // one variant for each status in the specification
   }

   impl Refusal {
       pub fn status(&self) -> (u16, &'static str) {
           todo!()
       }
   }
   ```

7. Give the head a deadline that starts at its first byte.
8. A request that passes every check has nowhere to go yet. Close the connection.

### Check

```bash
printf 'GET /hello.txt HTTP/1.1\r\nHost: x\r\n\r\n' | nc 127.0.0.1 3128
```

```text
HTTP/1.1 400 Bad Request
Date: Sat, 26 Dec 2026 09:00:00 GMT
Content-Type: text/plain; charset=utf-8
Content-Length: 16
Connection: close

400 Bad Request
```

```bash
cargo run -p draugr-harness -- 34 --bin /path/to/larder/target/debug/larder --stage listen
```

### Hints

<details>
<summary>Hint 1</summary>

[`BufRead::read_until`](https://doc.rust-lang.org/std/io/trait.BufRead.html#method.read_until) reads one line. It has no limit of its own; [`Read::take`](https://doc.rust-lang.org/std/io/trait.Read.html#method.take) on `by_ref()` gives it one.
</details>

<details>
<summary>Hint 2</summary>

[`TcpStream::set_read_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.set_read_timeout) limits one read. For a deadline, wrap the stream in a type of your own that sets the timeout to the time left before each read.
</details>

<details>
<summary>Hint 3</summary>

[`TcpStream::shutdown`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.shutdown) with `Shutdown::Write` sends your end of stream and still lets you read.
</details>

### Pitfalls

- Splitting the request line with [`split_whitespace`](https://doc.rust-lang.org/std/primitive.str.html#method.split_whitespace), which accepts what you must refuse.
- Reading a head into a `String`. A field value need not be UTF-8.
- Splitting host from port at the first `:`, which breaks `[::1]:80`.

### Go further

Fuzz your head parser with random bytes in a unit test. It may refuse anything; it may never panic.

## Stage 2: Forward a request (`forward`)

### Goal

A `GET` goes to the origin and its answer comes back (**R4**, **R5**).

### Concepts

- **Two connections, two roles.** To the client you are a server; to the origin, a client.
- **The target decides.** The client's `Host` field is not trusted. See [Forwarding the request](SPEC.md#forwarding-the-request).
- **You write every head yourself.** You never copy the bytes of a head through. You parse, decide, and write a new one.

### Steps

1. Connect to the target's host and port. [`ToSocketAddrs`](https://doc.rust-lang.org/std/net/trait.ToSocketAddrs.html) may give several addresses: try each with [`connect_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.connect_timeout).
2. Write the request in the order the specification lists. Build the head in a buffer and send it with one `write_all`.
3. Read the response head with your reader from stage 1.
4. Write your own response head: status line, fields, `Via`, `Cache-Status`, length. Until stage 8 there is no cache, so the value is `fwd=uri-miss` for every `GET`.
5. Pass on a body that has a `Content-Length`. Other framings come in stage 4.

### Check

```bash
curl -i -x http://127.0.0.1:3128 http://127.0.0.1:8000/hello.txt
```

```text
HTTP/1.1 200 OK
Server: SimpleHTTP/0.6 Python/3.14.3
Date: Sat, 26 Dec 2026 09:00:00 GMT
Content-type: text/plain
Last-Modified: Wed, 01 Jan 2020 00:00:00 GMT
Via: 1.0 larder
Cache-Status: larder; fwd=uri-miss
Content-Length: 22

hello from the origin
```

Your `Server` line and dates will differ. `Via` says `1.0` because Python's server speaks HTTP/1.0.

### Hints

<details>
<summary>Hint 1</summary>

[`io::copy`](https://doc.rust-lang.org/std/io/fn.copy.html) from `reader.by_ref().take(length)` passes exactly the body, and tells you how much arrived.
</details>

<details>
<summary>Hint 2</summary>

Read the response through the same `BufReader` that read its head. Bytes of the body are already in its buffer.
</details>

### Pitfalls

- Waiting for the origin to close when the length is known. An origin may keep the connection open.
- Writing the head in many small writes. It works, slowly, and every test of exact bytes still passes.
- Joining two lines of the same name. `Set-Cookie` cannot be joined.

### Go further

Fetch a page from an `http` site you are allowed to use, and read every field it sends.

## Stage 3: Clean the fields and add Via (`headers`)

### Goal

Fields that belong to one connection stop at the proxy, in both directions, and a request that loops is caught (**R6**).

### Concepts

- **End-to-end and hop-by-hop.** Some fields describe the message and travel with it. Others describe one TCP connection. `Connection` names further ones, chosen by the sender.
- **`Via`** records the proxies a message has passed. Its practical use is finding loops.

### Steps

1. Write one function that answers "is this field removed?" from a list of names and the values of `Connection`. Use it for both directions.
2. Keep the `Via` lines that are there and add yours after them, with the version of the message you **received**.
3. Refuse a request whose `Via` already names you with `508`. Make `--name` work.
4. Add `Date` to a response that has none.

### Check

Send a request that claims to have been through your proxy already:

```bash
curl -s -x http://127.0.0.1:3128 -H 'Via: 1.1 larder' http://127.0.0.1:8000/hello.txt
```

```text
508 Loop Detected
```

Now ask the proxy for itself, with `curl -s -x http://127.0.0.1:3128 http://127.0.0.1:3128/`. You get `400 Bad Request`, because what you forwarded to yourself is in origin form. The `Via` check is for longer loops, through other proxies.

### Hints

<details>
<summary>Hint 1</summary>

[`eq_ignore_ascii_case`](https://doc.rust-lang.org/std/primitive.slice.html#method.eq_ignore_ascii_case) compares without allocating.
</details>

<details>
<summary>Hint 2</summary>

[`httpdate::fmt_http_date`](https://docs.rs/httpdate/latest/httpdate/fn.fmt_http_date.html) formats a [`SystemTime`](https://doc.rust-lang.org/std/time/struct.SystemTime.html).
</details>

### Pitfalls

- Looking at only the first `Connection` line.
- Matching your name anywhere in a `Via` line: `larder2` is somebody else.

### Go further

Read RFC 9110 [section 7.6](https://www.rfc-editor.org/rfc/rfc9110#section-7.6) and list what else it asks of an intermediary.

## Stage 4: Frame responses and keep connections (`framing`)

### Goal

Every way a response can end works, bodies flow as they arrive, and a client connection serves several requests (**R5**, **R7**, **R8**, **R10**).

### Concepts

- **The framing of each side is separate.** How the origin marked the end has nothing to do with how you do. Read [Response bodies](SPEC.md#response-bodies) and [Sending the response](SPEC.md#sending-the-response).
- **Streaming.** Holding a whole response before sending it costs memory and time. Pass on what you have.
- **Backpressure.** A blocking write to a slow client stops your reading from the origin, which in time stops the origin. You get this for nothing if you copy through a fixed buffer.
- **Persistence.** After the last byte of one response the next request may already be waiting in your buffer.

### Steps

1. Model the three framings as an `enum` and decide it in one function from the method, status, version and fields.
2. Write a reader for each that yields decoded pieces, and a writer that can send them as they are or as chunks. A type that implements [`Read`](https://doc.rust-lang.org/std/io/trait.Read.html) and decodes on the way makes the rest of the program simple.
3. Make the copy loop flush after every piece.
4. Relay `1xx` heads and keep reading until a final one.
5. Loop over requests on the client connection, using one `BufReader` for its whole life. Add `--idle-timeout`.
6. When the origin's body ends too soon, do not finish your framing: close.

### Check

Two URLs in one `curl` command use one connection:

```bash
curl -sv -x http://127.0.0.1:3128 http://127.0.0.1:8000/hello.txt http://127.0.0.1:8000/hello.txt -o /dev/null -o /dev/null 2>&1 | grep -i 're-using'
```

```text
* Re-using existing connection with proxy 127.0.0.1
```

(The wording depends on your version of `curl`.)

### Hints

<details>
<summary>Hint 1</summary>

A chunk on the wire is the length in hexadecimal (`{:x}`), CRLF, the data, CRLF. An empty chunk means the end, so never send one for an empty read.
</details>

<details>
<summary>Hint 2</summary>

Your decoder's `read` returns `Ok(0)` only for a complete body. A body that stops early is an `Err` of kind [`UnexpectedEof`](https://doc.rust-lang.org/std/io/enum.ErrorKind.html#variant.UnexpectedEof). Then "ended" and "broke" cannot be confused, here or in the cache.
</details>

<details>
<summary>Hint 3</summary>

[`BufRead::buffer`](https://doc.rust-lang.org/std/io/struct.BufReader.html#method.buffer) shows what you already hold. Look there before you wait on the socket with the idle timeout.
</details>

### Pitfalls

- A new `BufReader` for each request, which throws away pipelined bytes.
- Using `read_to_end` anywhere in the relay.
- Sending `Transfer-Encoding: chunked` to an HTTP/1.0 client.

### Go further

Watch your process's memory while you download a large file through the proxy, slowly (`curl --limit-rate 1M`). It should not move.

## Stage 5: Methods and request bodies (`bodies`)

### Goal

`POST`, `PUT` and the rest pass through with their bodies (**R9**).

### Concepts

- **The same framing question, from the other side.** See [Request bodies](SPEC.md#request-bodies). The refusals matter: two ways to measure one body is the classic smuggling attack.
- **`Expect: 100-continue`.** `curl` sends it for large uploads and then waits a second for an answer.
- **`Max-Forwards`** lets a client ask which proxy it is talking to.

### Steps

1. Decide the request's framing before you connect to the origin, and refuse bad ones.
2. Stream a body with a length. Collect a chunked one, counting against the limit **before** you read each chunk.
3. Answer `100 Continue` yourself.
4. Handle `OPTIONS` with `Max-Forwards`, and the empty path that becomes `*`.
5. A method other than `GET` or `HEAD` now reports `fwd=method` in `Cache-Status`.

### Check

Python's server refuses `POST`, which is fine: the refusal comes from the origin, through you.

```bash
curl -s -o /dev/null -w '%{http_code}\n' -x http://127.0.0.1:3128 -d a=1 http://127.0.0.1:8000/hello.txt
```

```text
501
```

### Hints

<details>
<summary>Hint 1</summary>

If writing the body to the origin fails, still try to read a response. An origin may answer early and close, and its answer is more useful than your `502`.
</details>

<details>
<summary>Hint 2</summary>

Parse lengths yourself or check the digits first: `"+1".parse::<u64>()` succeeds.
</details>

### Pitfalls

- Trusting a chunk size enough to allocate it.
- Forwarding `Expect`, then waiting for a `100` that you already sent.

### Go further

Forward the expectation instead of answering it, and copy in both directions until the origin replies. Which cases become possible?

## Stage 6: When the origin fails (`errors`)

### Goal

Every failure of an origin becomes a clear `502` or `504`, and never takes the proxy down (**R10**).

### Concepts

- **Whose fault.** `4xx` says the client's request was wrong. `502` says the server behind you answered badly or not at all; `504`, that it took too long.
- **The point of no return.** Before you send the response head you can still send an error. After it you can only close.

### Steps

1. Give the origin side its own error type, with variants for connecting, timing out, closing early and invalid data.
2. Put timeouts on connect, read and write.
3. Apply the invalid cases of [Response bodies](SPEC.md#response-bodies), and the status and version rules.
4. Turn each error into a status in one place, and log the cause.

### Check

```bash
curl -s -x http://127.0.0.1:3128 http://127.0.0.1:9/
```

```text
502 Bad Gateway
```

### Hints

<details>
<summary>Hint 1</summary>

A read timeout shows up as [`WouldBlock`](https://doc.rust-lang.org/std/io/enum.ErrorKind.html#variant.WouldBlock) on Unix and `TimedOut` on Windows. Handle both.
</details>

### Pitfalls

- Using `?` to carry an origin's error out of the connection handler, so that the client sees a silent close.
- Losing the difference between a read timeout and other errors when you wrap them.

### Go further

Include a short reason in your log that names the origin, and nothing about it in the response. Why not tell the client more?

## Stage 7: CONNECT tunnels (`connect`)

### Goal

`CONNECT` opens a two-way pipe to an allowed port (**R11**).

### Concepts

- **A tunnel is blind.** This is how `https` passes a proxy: the bytes are encrypted end to end.
- **Why ports are limited.** A proxy that connects to any port will send mail for a stranger.
- **Closing.** Unlike the forwarder of tutorial 20, a tunnel does not keep a half-closed pair alive: see [CONNECT tunnels](SPEC.md#connect-tunnels).
- **Optimistic data.** A client may talk before you answer. Read what [RFC 9931](https://www.rfc-editor.org/rfc/rfc9931) says can go wrong.

### Steps

1. Check the form of the target and the port.
2. Connect, then send the fixed `200`.
3. Send the origin whatever your client reader already holds.
4. Copy in both directions, one thread each, with [`try_clone`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.try_clone) or shared references to the streams.
5. When one direction ends, end the other: something has to wake its blocked read.
6. Add the idle limit over **both** directions.

### Check

`--proxytunnel` makes `curl` use `CONNECT` even for `http`. Restart with `larder --connect-port 8000`:

```bash
curl -s -p -x http://127.0.0.1:3128 http://127.0.0.1:8000/hello.txt
```

```text
hello from the origin
```

### Hints

<details>
<summary>Hint 1</summary>

[`shutdown(Shutdown::Both)`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.shutdown) on a socket makes a read blocked on it, in another thread, return.
</details>

<details>
<summary>Hint 2</summary>

Both threads can note the time of their last byte in one shared place, such as a `Mutex<Instant>`. A read timeout then means: look there, and decide whether the **tunnel** has been quiet long enough.
</details>

<details>
<summary>Hint 3</summary>

[`thread::scope`](https://doc.rust-lang.org/std/thread/fn.scope.html) lets two threads borrow two streams without an `Arc`.
</details>

### Pitfalls

- Adding `Content-Length: 0` to the `200`.
- A tunnel that goes back to reading requests after a refusal.
- One direction finishing while the other sleeps in `read` for ever.

### Go further

Fetch an `https` page through your proxy with `curl -x`, and confirm your log shows only a host and byte counts.

## Stage 8: Store and serve again (`store`)

### Goal

A response with `max-age` is kept, and the next request for it does not reach the origin (**R12**).

### Concepts

- **The key** is the URL, normalised a little: [The cache](SPEC.md#the-cache).
- **Store the message, not the bytes.** What goes back out is built anew, with a fresh `Age` and `Cache-Status`.
- **Sharing.** Many threads read and write one cache. Hold its lock to look something up or to put something in, and never while you wait on a socket.

### Steps

1. Define an entry: status, reason, fields, body, the two times and, later, the `Vary` values. Define a cache that maps a key to entries.

   ```rust,ignore
   pub struct Entry {
       // what the specification says is stored
   }

   pub struct Cache {
       // your map, and what you need for eviction later
   }
   ```

2. While you relay a `GET` response, collect the body on the side. Stop collecting, but keep relaying, when it passes `max_object`.
3. Insert only when the body ended properly.
4. On a lookup, take what you need out of the lock: an [`Arc`](https://doc.rust-lang.org/std/sync/struct.Arc.html) makes that cheap however large the body is.
5. Serve `GET` and `HEAD` from the entry. For now treat it as fresh if `s-maxage`, or else `max-age`, says so, comparing with the time since it arrived.
6. Write `Age` and `Cache-Status`.

### Check

Python's server sends no `max-age`, so test this stage with the harness. From stage 10 your `curl` commands hit too.

```bash
cargo run -p draugr-harness -- 34 --bin /path/to/larder/target/debug/larder --stage store
```

### Hints

<details>
<summary>Hint 1</summary>

[`Instant`](https://doc.rust-lang.org/std/time/struct.Instant.html) measures how long ago; [`SystemTime`](https://doc.rust-lang.org/std/time/struct.SystemTime.html) says what the date is. You need both, for different things.
</details>

<details>
<summary>Hint 2</summary>

Make `Cache-Status` an `enum` that knows how to print itself. It will gain cases.
</details>

### Pitfalls

- Storing a truncated body. The next hundred clients get it.
- Holding the `MutexGuard` while writing to the client, so that one slow reader stops everyone.
- Storing `Content-Length` or `Age` and then adding them a second time.

### Go further

Add the `ttl` parameter of RFC 9211 to your hits, and check the harness still passes.

## Stage 9: What must not be stored (`storable`)

### Goal

Private, forbidden and partial responses are never reused (**R13**).

### Concepts

- **A shared cache can leak.** If one user's page is served to another, your proxy has published it.
- **`Cache-Control` is a small language**: quoted strings can hold commas. See [Cache-Control](SPEC.md#cache-control).

### Steps

1. Write a parser that turns all `Cache-Control` lines into a struct with one field per directive you know. Unit test it hard.
2. Write [What is stored](SPEC.md#what-is-stored) as one function from the request and response heads to yes or no. Test each line of the list.
3. Send `Range`, `If-Match` and `If-Unmodified-Since` around the cache, and make `--max-size 0` turn it off.
4. Do not use an entry for a request with `Authorization` unless the entry allows it.

### Check

```bash
cargo run -p draugr-harness -- 34 --bin /path/to/larder/target/debug/larder --stage storable
```

### Hints

<details>
<summary>Hint 1</summary>

Walk the value byte by byte with a small state: in a name, in a token value, in quotes. [`str::split(',')`](https://doc.rust-lang.org/std/primitive.str.html#method.split) is not enough.
</details>

<details>
<summary>Hint 2</summary>

[`Option::get_or_insert`](https://doc.rust-lang.org/std/option/enum.Option.html#method.get_or_insert) keeps the first of two directives.
</details>

### Pitfalls

- Treating `no-cache` as `no-store`. They mean different things, despite the names.
- Deciding from the response alone: the request has a say.

### Go further

Read RFC 9111 [section 7](https://www.rfc-editor.org/rfc/rfc9111#section-7) on cache poisoning, and say which of your rules defend against what.

## Stage 10: Freshness, age and request directives (`freshness`)

### Goal

Entries go stale at the right moment, and clients can ask for stricter or looser answers (**R14**, **R15**).

### Concepts

- **Lifetime against age.** One comes from what the origin said, the other from clocks. Keep them as two separate functions.
- **Age starts before you got it.** Another cache may have held the response, and the origin's clock may disagree with yours. See [Age](SPEC.md#age).
- **Heuristics.** A file unchanged for a year will probably not change in the next minute.

### Steps

1. Write the lifetime function, following the order in [Freshness](SPEC.md#freshness).
2. Write the age function exactly as given. All its inputs are arguments.
3. Unit test both with made-up times.
4. Write [Deciding how to answer](SPEC.md#deciding-how-to-answer) as one function from the request and the entry to an `enum` of actions. Rows 7 and 8 forward the request for now.
5. Add `only-if-cached`.

### Check

With the practice origin running:

```bash
curl -si -x http://127.0.0.1:3128 http://127.0.0.1:8000/hello.txt | grep -i -e '^cache-status' -e '^age'
```

Run it twice. The first prints `Cache-Status: larder; fwd=uri-miss`, the second an `Age` and `Cache-Status: larder; hit`, and the origin's log shows one request. The file is years old, so a tenth of its age is far more than a day, and the entry is fresh for a day.

### Hints

<details>
<summary>Hint 1</summary>

[`httpdate::parse_http_date`](https://docs.rs/httpdate/latest/httpdate/fn.parse_http_date.html) returns an error for `0`, which is what you want.
</details>

<details>
<summary>Hint 2</summary>

Times can be in the "wrong" order. [`duration_since`](https://doc.rust-lang.org/std/time/struct.SystemTime.html#method.duration_since) returns an `Err` then, and [`saturating_sub`](https://doc.rust-lang.org/std/primitive.u64.html#method.saturating_sub) stops integer arithmetic at zero.
</details>

### Pitfalls

- `>=` where the rule says `>`: `max-age=0` must be stale at once.
- Overflow on `max-age=99999999999999999999`.
- Restarting the age at zero on every hit.

### Go further

Add `stale-while-revalidate` from [RFC 5861](https://www.rfc-editor.org/rfc/rfc5861). What has to run after the client is gone?

## Stage 11: Validate stale responses (`validation`)

### Goal

A stale entry is confirmed with a conditional request, and still serves when the origin is gone (**R16**, **R17**).

### Concepts

- **Validators** are the origin's names for a version: `ETag` and `Last-Modified`.
- **`304`** costs a few hundred bytes where the body may be megabytes.
- **Stale is better than nothing, unless the origin said otherwise.**

### Steps

1. Read [Validation](SPEC.md#validation), then add the two conditions to the request you forward, removing the client's.
2. On `304`, apply the update to a **copy** of the entry, then replace the old one.
3. Handle the other answers of the table.
4. Handle the mismatched tag by sending again, once.
5. Handle the [unreachable origin](SPEC.md#when-the-origin-cannot-be-reached).

### Check

Make the entry stale on request:

```bash
curl -si -x http://127.0.0.1:3128 -H 'Cache-Control: no-cache' http://127.0.0.1:8000/hello.txt | grep -i '^cache-status'
```

```text
Cache-Status: larder; fwd=request; fwd-status=304
```

The origin's log shows `304`. Now stop the origin, wait, and check the harness for the offline cases.

### Hints

<details>
<summary>Hint 1</summary>

[`Vec::retain`](https://doc.rust-lang.org/std/vec/struct.Vec.html#method.retain) removes the stored lines that the `304` replaces. Remove them all first, then add the new ones, or a repeated field loses all but its last line.
</details>

<details>
<summary>Hint 2</summary>

A function that sends one request to the origin and returns its response head can be called twice.
</details>

### Pitfalls

- Sending a `304` to a client that sent no condition.
- Keeping the old `request_time` after a `304`, so the entry is stale again at once.

### Go further

Update stored entries from `HEAD` responses, as RFC 9111 section 4.3.5 describes.

## Stage 12: Answer the client's conditions (`conditional`)

### Goal

A client with its own copy gets `304` from your cache (**R18**).

### Concepts

- **Now you are the server** of the conditional request.
- **Weak comparison**: `W/"v1"` and `"v1"` are the same version for this purpose.

### Steps

1. Write a function from the client's head and the entry to "not modified" or not. See [Conditional requests from clients](SPEC.md#conditional-requests-from-clients).
2. Build the `304` from the short list of fields.
3. Apply it in all three places where a stored response is served.

### Check

```bash
curl -si -x http://127.0.0.1:3128 -H 'If-Modified-Since: Wed, 01 Jan 2020 00:00:00 GMT' http://127.0.0.1:8000/hello.txt
```

```text
HTTP/1.1 304 Not Modified
Date: Sat, 26 Dec 2026 09:00:00 GMT
Last-Modified: Wed, 01 Jan 2020 00:00:00 GMT
Via: 1.0 larder
Age: 12
Cache-Status: larder; hit
```

### Hints

<details>
<summary>Hint 1</summary>

Entity tags are quoted strings, and a comma may appear inside the quotes. Your quote-aware splitting from stage 9 helps.
</details>

### Pitfalls

- A `Content-Length` or a body on the `304`.
- Reading `If-Modified-Since` when `If-None-Match` is there.

### Go further

Answer `Range` requests from the cache with `206`. Count how many new rules that brings.

## Stage 13: Vary and invalidation (`vary`)

### Goal

Different requests get different entries, and writing to a resource throws its copies away (**R19**, **R20**).

### Concepts

- **One URL, several answers**: a language, a compression. `Vary` names the request fields that chose.
- **Invalidation** is the cache admitting that it has probably become wrong.

### Steps

1. Store with each entry the values of the fields that `Vary` names, from the request that fetched it. Distinguish absent from empty in the type.
2. Match on lookup, and report `vary-miss`.
3. On insert, replace what this request matches.
4. After an unsafe request succeeds, remove the entries for its target and for `Location` and `Content-Location` on the same origin.

### Check

```bash
cargo run -p draugr-harness -- 34 --bin /path/to/larder/target/debug/larder --stage vary
```

### Hints

<details>
<summary>Hint 1</summary>

A `Vec<(String, Option<Vec<u8>>)>` says everything: the name, and its value or its absence.
</details>

<details>
<summary>Hint 2</summary>

`//host/path` starts with a slash and is not a path on your origin.
</details>

### Pitfalls

- Comparing the new request against the fields of the newest entry only. Each entry has its own `Vary`.
- Invalidating after a `403`, which lets anyone empty your cache.

### Go further

Treat `Accept-Encoding: gzip, br` and `br,gzip` as equal. What else would you dare to normalise?

## Stage 14: Limits and many clients (`limits`)

### Goal

Memory and connections are bounded, and one client cannot delay another (**R21**, **R22**).

### Concepts

- **Least recently used**: when something must go, let it be what nobody has asked for.
- **Bounded concurrency**: each connection is a thread and its memory.

### Steps

1. Count the size of each entry and the total. Keep the total right on insert, replace, invalidate and update.
2. Record when each entry was last used. Evict until the new one fits.
3. Count open connections, and close new ones over the limit.
4. Check that no lock is held across any socket call.

### Check

```bash
cargo run -p draugr-harness -- 34 --bin /path/to/larder/target/debug/larder --stage limits
```

### Hints

<details>
<summary>Hint 1</summary>

A counter that goes up on every use orders entries better than a clock. Finding the smallest by looking at every entry is fine here; [`min_by_key`](https://doc.rust-lang.org/std/iter/trait.Iterator.html#method.min_by_key) does it.
</details>

<details>
<summary>Hint 2</summary>

A guard type that gives the connection's place back in [`Drop`](https://doc.rust-lang.org/std/ops/trait.Drop.html) covers every way out of the handler.
</details>

### Pitfalls

- A total that drifts, because one removal path forgets to subtract.
- Collecting a body you already know is too large to store.

### Go further

Make the eviction cost independent of the number of entries. Tutorial 36 does it.

## Stage 15: Configuration, shutdown and logs (`production`)

### Goal

A configuration file, an orderly stop and an access log (**R23**, **R24**, **R25**).

### Concepts

- **One precedence rule** for every setting.
- **Draining**: stop accepting, close what is idle, finish what has begun.
- **Logs are read in terminals.** The request line is a stranger's text.

### Steps

1. Read the TOML file with `serde`, refusing unknown keys. Merge flag or environment (which `clap` gives you as one `Option`), then file, then default. Validate the result, naming the file in errors.
2. Install the handler. It sets a flag and must wake the accept loop, idle connections and tunnels.
3. A request in progress finishes, with `Connection: close`.
4. Log every response once, escaped, with its result.

### Check

Press Ctrl-C while `nc 127.0.0.1 3128` is connected in another terminal. Both end at once, and `echo $?` prints `0`. Then run every stage:

```bash
cargo run -p draugr-harness -- 34 --bin /path/to/larder/target/debug/larder
```

### Hints

<details>
<summary>Hint 1</summary>

Keep a registry of `try_clone`d streams that are idle or tunnelling. Shutting one down wakes the thread blocked on it.
</details>

<details>
<summary>Hint 2</summary>

[`#[serde(deny_unknown_fields)]`](https://serde.rs/container-attrs.html#deny_unknown_fields) refuses a misspelt key.
</details>

<details>
<summary>Hint 3</summary>

For the accept loop, either poll a [non-blocking](https://doc.rust-lang.org/std/net/struct.TcpListener.html#method.set_nonblocking) listener, or connect to yourself from the handler. With the first, make each accepted stream blocking again.
</details>

### Pitfalls

- Defaults set in `clap`, which then always beat the file.
- `process::exit` in the handler, which cuts off every response.

### Go further

Add a status page to `larder` itself, served only to clients on the loopback address, with hits, misses and bytes held. Which request form will reach it?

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

Finally, live with it for an hour: set `http_proxy=http://127.0.0.1:3128` and `https_proxy=http://127.0.0.1:3128` in a shell, use your tools, and read the log.
