# 51. Load balancer and reverse proxy: guide

Fifteen stages. Stages 1 to 7 build a proxy in front of one server, stages 8 to 11 make it a load balancer, and stages 12 to 15 make it something you could run. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R13** refer to it.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new turnstile
```

```bash
cd turnstile
```

Add these dependencies to `Cargo.toml`:

```toml
[dependencies]
anyhow = "1.0.105"
clap = { version = "4.6.10", features = ["derive", "env"] }
httpdate = "1.0.4"
serde = { version = "1.0.230", features = ["derive"] }
thiserror = "2.0.24"
tokio = { version = "1.55.0", features = ["rt-multi-thread", "macros", "net", "io-util", "time", "sync", "signal"] }
tokio-util = { version = "0.7.20", features = ["rt"] }
toml = "1.2.3"
tracing = "0.1.45"
tracing-subscriber = { version = "0.3.24", features = ["env-filter"] }

[dev-dependencies]
tokio = { version = "1.55.0", features = ["test-util"] }
```

| Crate | Why |
|---|---|
| [`tokio`](https://docs.rs/tokio) | The runtime: tasks, sockets, timers and signals |
| [`tokio-util`](https://docs.rs/tokio-util) | [`CancellationToken`](https://docs.rs/tokio-util/latest/tokio_util/sync/struct.CancellationToken.html) and [`TaskTracker`](https://docs.rs/tokio-util/latest/tokio_util/task/task_tracker/struct.TaskTracker.html) |
| [`httpdate`](https://docs.rs/httpdate) | The `Date` field |
| [`clap`](https://docs.rs/clap) | Command line parsing; its `env` feature reads environment variables too |
| [`thiserror`](https://docs.rs/thiserror), [`anyhow`](https://docs.rs/anyhow) | Library errors, and context in the binary |
| [`tracing`](https://docs.rs/tracing), [`tracing-subscriber`](https://docs.rs/tracing-subscriber) | Diagnostics on stderr |
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | The configuration file (stage 15) |

There is **no HTTP crate** here: not `hyper`, not `httparse`, not `reqwest`. Reading, rewriting and pooling HTTP is the subject. (In real work you would use `hyper`, and after this you will know what it does for you.)

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs       parse arguments, set up logging, build the runtime, choose the exit code
  lib.rs        declares the modules
  config.rs     settings, backends, precedence
  wire.rs       bounded reading of lines and heads; parsing; body framing
  body.rs       moving a body from one stream to another
  server.rs     listeners, connection limit, shutdown
  proxy.rs      one client connection
  balance.rs    backends, their state, the two policies; no sockets
  pool.rs       idle backend connections
  health.rs     probes
  metrics.rs    counters and the text page
  admin.rs      the admin listener and the status client
```

### Two backends to practise on

In two other terminals, make two folders and serve them:

```bash
mkdir -p one && echo "this is one" > one/index.html && python3 -m http.server 9001 --bind 127.0.0.1 --directory one --protocol HTTP/1.1
```

```bash
mkdir -p two && echo "this is two" > two/index.html && python3 -m http.server 9002 --bind 127.0.0.1 --directory two --protocol HTTP/1.1
```

### The harness

Stay in the Draugr repository and point it at your binary:

```bash
cargo run -p draugr-harness -- 51 --bin /path/to/turnstile/target/debug/turnstile --stage listen
```

`--stage` runs every stage up to and including the one named, so earlier work stays checked. Run `cargo build` in your project first. In most tests **the harness plays the backends**, so it sees exactly what you send them. A failing test prints what it expected and what arrived.

Run these in your project as you go:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

## Stage 1: Command line and two listeners (`listen`)

### Goal

`turnstile serve --backend …` binds the proxy and admin ports on a tokio runtime and logs both addresses (**R1**, **R2**).

### Concepts

- **Two listeners, one runtime.** The proxy and the admin page are separate doors. Each gets its own accept loop in its own task.
- **Usage errors and run errors** have different exit statuses. `clap` already exits with 2 for bad arguments.

### Steps

1. Define the command line with `clap`'s derive API: `serve` and `status`, with the flags in the [specification](SPEC.md#command-line) that you want now. `--backend` may be repeated; `serve` without one is a usage error.
2. Set up `tracing_subscriber`: write to stderr, level from `RUST_LOG`.
3. Bind both listeners, then log each with the address it actually got.
4. Accept connections on both and drop them, for now.
5. Return an [`ExitCode`](https://doc.rust-lang.org/std/process/struct.ExitCode.html): 1 if you cannot bind, with a message naming the address.

### Check

```console
$ turnstile serve --backend 127.0.0.1:9001
2026-12-26T17:00:00.000000Z  INFO turnstile::server: listening on 127.0.0.1:8080 (proxy)
2026-12-26T17:00:00.000000Z  INFO turnstile::server: listening on 127.0.0.1:9901 (admin)
```

Your timestamps and module path will differ. Then run the harness with `--stage listen`.

### Hints

<details>
<summary>Hint 1</summary>

[`TcpListener::local_addr`](https://docs.rs/tokio/latest/tokio/net/struct.TcpListener.html#method.local_addr) tells you the port the system chose when you asked for port 0.
</details>

<details>
<summary>Hint 2</summary>

A settings struct with every field already resolved and checked, built once in `main`, keeps `clap` types out of your library and makes stage 15 small.
</details>

### Pitfalls

- A repeated option whose environment variable holds a comma-separated list needs both a repeat action and a [value delimiter](https://docs.rs/clap/latest/clap/struct.Arg.html#method.value_delimiter).

### Go further

- Accept `--port 0` and try `lsof -nP -iTCP -sTCP:LISTEN` to see what you got.

## Stage 2: Read request heads and refuse bad ones (`parse`)

### Goal

Every malformed, oversized or unsupported request gets the right error, and the connection closes cleanly (**R3**).

### Concepts

- **Framing is yours to do.** A `read` returns whatever has arrived: half a line, or a head and part of the next request. Keep a buffer of bytes not yet used.
- **Limits are checked while reading**, not after. A server that reads first and measures later can be made to hold a gigabyte.
- **A proxy must be strict.** If you and the backend disagree about where one request ends, an attacker can hide a second request inside the first. This is *request smuggling*, and it is why `Content-Length` with `Transfer-Encoding` is refused. Read RFC 9112 [section 11.2](https://www.rfc-editor.org/rfc/rfc9112#section-11.2).
- **A deadline for a whole head** is different from a timeout for each read: a client sending one byte every second passes the second kind for ever.

### Steps

1. Write a reader that owns the socket's read half and a buffer, and can return one line, up to a given length. Everything else in the program reads through it.
2. Build a head on top of it, counting bytes, with the two limits.
3. Parse the request line and field lines into a type of your own. Keep field values as **bytes**, and keep the lines in order.
4. Work out the body framing as a value, such as "none", "this many bytes", "chunked". You will use it in stage 7.
5. Apply the [checks](SPEC.md#handling-a-request) in the order of the table.
6. Write one function that produces a gateway error response, then [drains](SPEC.md#errors-of-the-gateways-own) the connection before closing it.
7. Put the head deadline on reading the head.
8. A request that passes can be answered with `502` for now.

### Check

```console
$ printf 'TRACE / HTTP/1.1\r\nHost: h\r\n\r\n' | nc 127.0.0.1 8080
HTTP/1.1 501 Not Implemented
Date: Sat, 26 Dec 2026 09:00:00 GMT
Content-Type: text/plain; charset=utf-8
Content-Length: 20
Connection: close

501 Not Implemented
```

### Hints

<details>
<summary>Hint 1</summary>

[`AsyncBufReadExt::fill_buf`](https://docs.rs/tokio/latest/tokio/io/trait.AsyncBufReadExt.html#method.fill_buf) and `consume` let you look at what has arrived and take only part of it. `read_line` and `read_until` alone cannot enforce a limit.
</details>

<details>
<summary>Hint 2</summary>

[`tokio::time::timeout`](https://docs.rs/tokio/latest/tokio/time/fn.timeout.html) wraps any future. Wrap the whole head, but start it only once the first byte is there, because waiting for a request to *begin* has a different limit.
</details>

<details>
<summary>Hint 3</summary>

Make your parsing functions take bytes and return `Result`, with an error enum whose variants say which status to send. Then unit tests need no sockets.
</details>

### Pitfalls

- Closing a socket while the client is still sending makes the system send a reset, which can destroy the error before the client reads it. Shut down the write side first.
- Indexing a slice by a position you computed from input. Use `get`, `split_first` and `strip_suffix`.

### Go further

- Run a fuzzer such as [`cargo-fuzz`](https://rust-fuzz.github.io/book/cargo-fuzz.html) on your head parser.

## Stage 3: Forward to one backend (`forward`)

### Goal

A request with no body goes to the first backend, and its response with a `Content-Length` comes back (**R4**, **R5**).

### Concepts

- **A gateway is a client and a server at once.** You read a request, write a *different* request, read a response and write a *different* response. Treat each head as data you rebuild, never as bytes you copy.
- **The backend connection gets its own reader.** The same bounded line reader works on it.
- **Host** tells a web server which site is wanted. A reverse proxy passes the client's on.

### Steps

1. Connect to the first backend, with `connect_timeout`.
2. Build the forwarded head in the [order given](SPEC.md#forwarding-the-request) into one buffer, and write it with one call.
3. Parse the response status line and fields. Check what a status line may contain.
4. Rebuild the response head, and write it.
5. Copy the body from backend to client **as it arrives**, counting down the length. Flush so that the client does not wait for bytes that you hold.
6. Put `timeout` on every read and write.

### Check

```console
$ curl -si http://127.0.0.1:8080/
HTTP/1.1 200 OK
Server: SimpleHTTP/0.6 Python/3.14.3
Date: Sat, 26 Dec 2026 09:00:00 GMT
Content-type: text/html
Last-Modified: Sat, 26 Dec 2026 08:59:00 GMT
Via: 1.1 turnstile
Content-Length: 12

this is one
```

### Hints

<details>
<summary>Hint 1</summary>

[`peer_addr`](https://docs.rs/tokio/latest/tokio/net/struct.TcpStream.html#method.peer_addr) gives the address for `X-Forwarded-For`. An [`IpAddr`](https://doc.rust-lang.org/std/net/enum.IpAddr.html) prints without brackets or port.
</details>

<details>
<summary>Hint 2</summary>

[`TcpStream::connect`](https://docs.rs/tokio/latest/tokio/net/struct.TcpStream.html#method.connect) accepts a `"host:port"` string and tries each address of a name.
</details>

<details>
<summary>Hint 3</summary>

`httpdate::fmt_http_date` formats a `SystemTime` for the `Date` field.
</details>

### Pitfalls

- Reading the response body into one `Vec`. A backend can send more than your memory holds.
- Passing on `Content-Length` from the backend's lines *and* adding your own.

### Go further

- Turn on [`TCP_NODELAY`](https://docs.rs/tokio/latest/tokio/net/struct.TcpStream.html#method.set_nodelay) and measure the difference with `curl -w '%{time_total}\n'` on small requests.

## Stage 4: Connection fields, forwarding fields and Via (`headers`)

### Goal

Fields that belong to one connection stop at the gateway, the forwarding fields are yours, loops are refused, and `Max-Forwards` is obeyed (**R6**).

### Concepts

- **Hop by hop and end to end.** Some fields describe the message and travel with it. Others describe *this connection* and mean nothing on the next one. `Connection` can name more of the second kind. RFC 9110 [section 7.6.1](https://www.rfc-editor.org/rfc/rfc9110#section-7.6.1).
- **Trust.** Your backends will likely use `X-Forwarded-For` to decide who someone is. Only you know who connected.
- **`Via`** records the gateways a message has passed, which is how a loop is noticed.

### Steps

1. Write one function that, given the fields of a message, says which names are to be removed, including those listed in `Connection`. Use it for requests and responses.
2. Compare names without regard to case.
3. Remove the client's forwarding fields, and add your three.
4. Add the `Via` loop check, and `--name`.
5. Answer `OPTIONS` with `Max-Forwards: 0` yourself; count down larger values.

### Check

```console
$ python3 -c 'import socket; s=socket.create_server(("127.0.0.1",9009)); c,_=s.accept(); print(c.recv(4096).decode())'
```

With `turnstile serve --backend 127.0.0.1:9009` running:

```console
$ curl -s -m 2 http://127.0.0.1:8080/ -H 'X-Forwarded-For: 10.0.0.1' -H 'Connection: X-Hop' -H 'X-Hop: 1'
502 Bad Gateway
```

The Python terminal shows what reached the backend: `X-Forwarded-For: 127.0.0.1`, and no `X-Hop`.

### Hints

<details>
<summary>Hint 1</summary>

[`eq_ignore_ascii_case`](https://doc.rust-lang.org/std/primitive.slice.html#method.eq_ignore_ascii_case) works on byte slices. A list value such as `a, b` can be spread over several lines with the same name.
</details>

### Pitfalls

- Removing only the fields you thought of, and forgetting the ones `Connection` names.
- Joining repeated lines before forwarding. Two `Set-Cookie` lines must stay two.

### Go further

- Read [RFC 7239](https://www.rfc-editor.org/rfc/rfc7239) and add `Forwarded` behind a flag.

## Stage 5: Every way a response can end (`responses`)

### Goal

Chunked and close-delimited bodies, responses that have no body, interim responses and broken responses are all handled (**R7**, **R5**).

### Concepts

- **The body's end** is told in four ways, and the request method is part of the answer. See [response bodies](SPEC.md#response-bodies).
- **You translate framing.** What the backend used and what the client can read are separate choices. An HTTP/1.0 client knows no chunks.
- **After the head is sent there is no way to take it back.** If the body breaks, the only honest signal is to close without finishing.

### Steps

1. Turn the response framing rules into a function of method, version, status and fields.
2. Write a chunk **decoder** that returns decoded data piece by piece, and a chunk **encoder** that frames pieces.
3. Give the body copy a source (length, chunked, until close) and a sink (raw or chunked), so that any source can meet any sink.
4. Loop over response heads: pass `1xx` on to HTTP/1.1 clients, until a final one arrives.
5. On a broken body, close the client connection without the closing chunk.

### Check

`curl` shows the framing with `--raw`. Against `python3 -m http.server`, ask for a directory listing and for a `HEAD`:

```console
$ curl -sI http://127.0.0.1:8080/ | grep -i content-length
Content-Length: 12
```

Then run the harness with `--stage responses`.

### Hints

<details>
<summary>Hint 1</summary>

An `enum` for the source that holds its own progress (bytes left, position within a chunk) lets one loop ask it for "the next piece".
</details>

<details>
<summary>Hint 2</summary>

A chunk may be far larger than your buffer. The decoder must hand out part of a chunk and remember how much of it is left.
</details>

<details>
<summary>Hint 3</summary>

A `0`-sized chunk ends the body, so never encode an empty piece.
</details>

### Pitfalls

- Waiting for a body after `HEAD`, `204` or `304`, because `Content-Length` says there is one.
- [`u64::from_str_radix`](https://doc.rust-lang.org/std/primitive.u64.html#method.from_str_radix) accepts a leading `+`. Check the characters first.

### Go further

- Stream server-sent events through your proxy and watch that each arrives at once.

## Stage 6: Persistent client connections (`keepalive`)

### Goal

A client connection carries many requests, pipelined or not, and closes when it should (**R8**).

### Concepts

- **One connection, one loop.** Read a head, answer it, go round again. The buffer survives from one round to the next, which is all that pipelining needs.
- **Idle is not slow.** Waiting for the next request to start has its own, separate timeout.

### Steps

1. Wrap the whole of one exchange in a loop, and have it return whether to continue.
2. Decide persistence from the request version, its `Connection` field and the response framing, and write `Connection: close` when you will close.
3. Before each head, wait at most `idle_timeout` for the first byte; on timeout or EOF, close without a word.

### Check

```console
$ curl -sv http://127.0.0.1:8080/ http://127.0.0.1:8080/ -o /dev/null -o /dev/null 2>&1 | grep -i 're-us'
* Re-using existing connection with host 127.0.0.1
```

The exact wording varies with the `curl` version.

### Hints

<details>
<summary>Hint 1</summary>

`fill_buf` returns at once if bytes are already buffered. That is your "a request has started" test.
</details>

### Pitfalls

- Creating a new reader for each request, and losing the bytes it had already read.
- Continuing to read requests after you sent `Connection: close`.

### Go further

- Add a limit on requests per connection, as nginx does with `keepalive_requests`.

## Stage 7: Request bodies and 100-continue (`bodies`)

### Goal

Bodies of any size go to the backend as they arrive, and the backend may answer early (**R9**).

### Concepts

- **The same copy, the other way.** Your source and sink types work for requests too.
- **`Expect: 100-continue`** lets a client wait for permission before sending a large body.
- **Full duplex.** A backend may reject an upload while it is still arriving. A gateway that only reads the response after sending the whole body will not notice until the end, and some servers close first, so your write fails.

### Steps

1. Write the framing fields for the backend, and copy the body with the same code as in stage 5.
2. Handle `Expect` after you have a backend connection.
3. Map errors by side: a bad chunk or a timeout **from the client** is `400` or `408`; trouble with the backend is `502` or `504`.
4. If writing to the backend fails partway, still try to read its response before giving up.
5. If the response came before the body was done, close both connections after relaying it.

### Check

```console
$ head -c 100000000 /dev/urandom > big.bin
$ curl -s -o /dev/null -w '%{http_code}\n' --data-binary @big.bin http://127.0.0.1:8080/
501
```

(`python3 -m http.server` does not accept `POST`.) Watch the memory of `turnstile` while it runs: it should hardly move.

### Hints

<details>
<summary>Hint 1</summary>

Your copy needs to report *which side* failed. A small enum returned as the error type does that.
</details>

<details>
<summary>Hint 2</summary>

To watch for an early answer while you send, [split](https://docs.rs/tokio/latest/tokio/net/struct.TcpStream.html#method.into_split) the backend stream and use [`tokio::select!`](https://docs.rs/tokio/latest/tokio/macro.select.html) between the upload and "the backend has sent something". Waiting for bytes without consuming them is cancel safe.
</details>

### Pitfalls

- Cancelling a future that has read half a line, and losing that half. Know which of your futures are safe to drop.
- Leaving unread body bytes in the client's buffer, and then parsing them as the next request.

### Go further

- Forward `Expect` to the backend and relay its `100`, which lets the backend refuse before any byte is uploaded.

## Stage 8: Several backends and two policies (`balance`)

### Goal

Requests are shared by round-robin or least-connections, with weights (**R10**).

### Concepts

- **Shared state.** Every connection task must see the same turn counter and the same in-flight counts. Put them in one place behind an [`Arc`](https://doc.rust-lang.org/std/sync/struct.Arc.html).
- **A std mutex is fine in async code** when you hold it only for a few instructions and never across an `.await`. An atomic is fine too.
- **Counting that cannot leak.** A request can end in a dozen ways, including a task being cancelled. Tie the decrement to a value's [`Drop`](https://doc.rust-lang.org/std/ops/trait.Drop.html).

### Steps

1. Parse `HOST:PORT[=WEIGHT]` into a type, rejecting duplicates and bad values at startup.
2. Keep the backends in a module with no sockets in it. Give it an operation: "choose one, not among these", returning a guard that counts it as in flight.
3. Implement both [policies](SPEC.md#choosing-a-backend).
4. Unit test the order of choices, with weights and with a backend marked down.

### Check

```console
$ turnstile serve --backend 127.0.0.1:9001 --backend 127.0.0.1:9002
$ for i in 1 2 3 4; do curl -s http://127.0.0.1:8080/; done
this is one
this is two
this is one
this is two
```

### Hints

<details>
<summary>Hint 1</summary>

For weighted round-robin, what is the smallest state that says where you are in the list `A A B`? You need not build the list.
</details>

<details>
<summary>Hint 2</summary>

To compare `a/wa` with `b/wb` without fractions, cross-multiply.
</details>

### Pitfalls

- Holding the lock while connecting.
- Choosing and counting as two separate locked steps: two tasks can then both pick the "least busy" one.

### Go further

- Spread a weighted turn evenly (nginx's *smooth* weighted round-robin), or try "power of two choices".

## Stage 9: When a backend fails (`errors`)

### Goal

A backend that cannot be reached is passed over, and one that misbehaves gives `502` or `504` (**R11**).

### Concepts

- **What is safe to try again** depends on what the backend may have seen. If the connection never opened, it saw nothing.
- **502 and 504** tell the person on call where to look: a broken answer, or a silent server.

### Steps

1. When a connect fails or times out, choose again among the backends not yet tried.
2. Remember whether the last failure was a timeout.
3. Check the response head strictly; see [bad responses](SPEC.md#error-and-edge-case-examples).
4. Make one error type for "why the backend let us down", and map it to a status in one place.

### Check

Stop the second server, keep `turnstile` running, and repeat the loop of stage 8: every answer is `this is one`.

### Hints

<details>
<summary>Hint 1</summary>

`timeout(…)` around `connect` gives a `Result` inside a `Result`. The outer one is the timeout.
</details>

<details>
<summary>Hint 2</summary>

The harness makes a connection hang by filling a listener's queue. To try it by hand, connect to an address that never answers, such as one in `192.0.2.0/24` (reserved for documentation), but expect "no route" on some networks.
</details>

### Pitfalls

- Trying a backend again that you already tried, and looping.
- Sending an error response after you have already sent a response head.

### Go further

- Add a circuit breaker: after several failures in a row, do not even try for a while.

## Stage 10: Reuse backend connections (`pool`)

### Goal

Backend connections are kept and reused, and the stale-connection race is handled without ever repeating an unsafe request (**R12**, **R13**).

### Concepts

- **Why pool.** A new TCP connection costs a round trip, and more with TLS; a closed one lingers in `TIME_WAIT`.
- **A connection is reusable only in a known state**: the response fully read, nothing extra received, neither side asked to close.
- **The race.** The backend's idle timer and your next request can cross on the wire. You cannot prevent it, only recognise it.
- **Idempotent** means doing it twice has the effect of doing it once. RFC 9110 [section 9.2.2](https://www.rfc-editor.org/rfc/rfc9110#section-9.2.2).

### Steps

1. Make a pool keyed by backend. Store the whole connection, reader and buffer included, and when it went idle.
2. Return a connection to the pool only when every rule of [the pool](SPEC.md#the-connection-pool) holds. Remember what `Connection: close` on the backend's response means, even though you remove the field.
3. On taking one out, throw it away if it is too old, closed, or has unread bytes.
4. Close expired idle connections even when no request comes.
5. Tell "failed before any byte of response" apart from other failures, and apply the resend rule.
6. Send `Connection: close` when `pool_size` is 0.

### Check

```console
$ for i in 1 2 3 4; do curl -s http://127.0.0.1:8080/; done
$ netstat -an | grep -E '127\.0\.0\.1\.900[12].*ESTABLISHED'
```

You should see one connection to each backend, not four. On Linux use `ss -tn`.

### Hints

<details>
<summary>Hint 1</summary>

[`try_read`](https://docs.rs/tokio/latest/tokio/net/struct.TcpStream.html#method.try_read) does not wait. On a healthy idle connection it fails with `WouldBlock`; anything else means the connection is unusable. You may also need to look at your own buffer.
</details>

<details>
<summary>Hint 2</summary>

`try_read` answers from what the runtime has noticed so far. [`std::future::poll_fn`](https://doc.rust-lang.org/std/future/fn.poll_fn.html) with [`poll_peek`](https://docs.rs/tokio/latest/tokio/net/struct.TcpStream.html#method.poll_peek) asks the socket, and need not wait. Or give each idle connection a small task that watches it.
</details>

<details>
<summary>Hint 3</summary>

A background task with [`tokio::time::interval`](https://docs.rs/tokio/latest/tokio/time/fn.interval.html) can sweep the pool.
</details>

### Pitfalls

- Pooling a connection whose response ended by close, or a `HEAD` response whose length you mistook for a body.
- Taking the oldest idle connection first. The newest is the least likely to have been closed.
- Retrying a `POST` because "it probably did not arrive". Someone pays twice.

### Go further

- Add a limit on *all* connections to a backend, not just idle ones, and queue requests when it is reached.

## Stage 11: Active health checks (`health`)

### Goal

Backends that stop answering their probe get no requests until they recover (**R14**, **R15**).

### Concepts

- **Active and passive.** An active check asks on a timer, whether or not there is traffic.
- **Hysteresis.** One failed probe is noise; several are a fact. `fall` and `rise` stop a backend from flapping.
- **A state machine with no I/O** is easy to test: feed it "good" and "bad" and read the changes.

### Steps

1. Put the up/down state and the two counts beside the in-flight count. Return the change, if any, so that the caller can log it.
2. Spawn one probing task per backend. Probe at once, then on the interval.
3. Put one timeout around the whole probe.
4. Skip down backends when choosing; answer `503` with `Retry-After` when none is left.
5. Empty the pool of a backend that goes down.

### Check

```console
$ turnstile serve --backend 127.0.0.1:9001 --backend 127.0.0.1:9002 --health-path / --health-interval 1000
```

Stop the second server, wait, and start it again:

```console
2026-12-26T17:00:05.000000Z  INFO turnstile::health: backend 127.0.0.1:9002 down
2026-12-26T17:00:12.000000Z  INFO turnstile::health: backend 127.0.0.1:9002 up
```

### Hints

<details>
<summary>Hint 1</summary>

`interval`'s first tick completes immediately. Look at [`MissedTickBehavior`](https://docs.rs/tokio/latest/tokio/time/enum.MissedTickBehavior.html) for what happens when a probe takes longer than the interval.
</details>

<details>
<summary>Hint 2</summary>

Reset the count of successes on a failure, and of failures on a success.
</details>

### Pitfalls

- One task probing all backends in turn: one slow server delays news of all the others.
- Probing through the pool. A probe should show that a *new* connection works.

### Go further

- Add passive checks: count failed requests, and combine them with the active ones. Think about how a backend comes back without traffic.

## Stage 12: Status page, metrics and the status command (`admin`)

### Goal

The admin listener reports health, state and numbers, and `turnstile status` shows them (**R16**, **R17**).

### Concepts

- **A separate listener** keeps your internals off the public port.
- **Counters and gauges.** A monitoring system reads the page every few seconds and works out rates itself, so you only ever count.
- **Histograms** answer "how many requests were slow?", which an average hides.
- **Atomics** let many tasks count without a lock. For independent counters, [`Ordering::Relaxed`](https://doc.rust-lang.org/std/sync/atomic/enum.Ordering.html) is enough; read why.

### Steps

1. Create a metrics type, shared like the backends, and count at the places the [table](SPEC.md#metrics) names.
2. Write a function that renders the whole page as a `String`, and unit test it.
3. Serve the three paths, reusing your head reader and limits. One request per connection.
4. Write `status`: connect, send the request, read the response, print the body.

### Check

```console
$ turnstile status
127.0.0.1:9001 up in_flight=0 requests=2
127.0.0.1:9002 up in_flight=0 requests=2
```

```console
$ curl -s http://127.0.0.1:9901/metrics | grep -v '^#' | head -4
```

The first lines are samples such as `turnstile_responses_total{class="2xx"} 4`. If you have Prometheus installed, `curl -s http://127.0.0.1:9901/metrics | promtool check metrics` should say nothing.

### Hints

<details>
<summary>Hint 1</summary>

[`std::fmt::Write`](https://doc.rust-lang.org/std/fmt/trait.Write.html) lets you `writeln!` into a `String`.
</details>

<details>
<summary>Hint 2</summary>

You can store each histogram bucket either cumulative or not. One of the two makes observing a single increment; then rendering does the adding.
</details>

<details>
<summary>Hint 3</summary>

The client gauge is another job for a `Drop` guard.
</details>

### Pitfalls

- Leaving out series until something happens. A monitoring system cannot alert on a number that does not exist yet.
- Printing `status` with an extra newline.

### Go further

- Add a `ratatui` view, `turnstile top`, that polls `/status` and draws each backend's load.

## Stage 13: Limits and many clients (`limits`)

### Goal

No client can hold up another, and the number of clients is bounded (**R18**).

### Concepts

- **A task per connection** already gives independence, unless something is shared and held across an `.await`.
- **A limit** turns overload into quick, clear refusals.

### Steps

1. Take a permit from a [`Semaphore`](https://docs.rs/tokio/latest/tokio/sync/struct.Semaphore.html) for each client, held for as long as its task lives.
2. Without a permit, answer `503` with `Retry-After: 1` in a task of its own, so that the accept loop is never delayed.
3. Handle accept errors without spinning.

### Check

```console
$ turnstile serve --backend 127.0.0.1:9001 --max-connections 1
$ sleep 30 | nc 127.0.0.1 8080 &
$ curl -si http://127.0.0.1:8080/ | head -1
HTTP/1.1 503 Service Unavailable
```

### Hints

<details>
<summary>Hint 1</summary>

[`try_acquire_owned`](https://docs.rs/tokio/latest/tokio/sync/struct.Semaphore.html#method.try_acquire_owned) gives a permit you can move into the task, or an error at once.
</details>

### Pitfalls

- When the process runs out of file descriptors, `accept` fails immediately and for ever. Wait a little before trying again.

### Go further

- Limit connections per client address.

## Stage 14: Stop without dropping requests (`shutdown`)

### Goal

Ctrl-C stops new work, finishes what is in progress within a time limit, and exits 0 (**R19**).

### Concepts

- **Tell, wait, then force.** A token tells; a task tracker lets you wait; dropping or aborting is the last resort.
- **Idle and busy connections** must be treated differently: one closes now, the other after its response.

### Steps

1. Wait for [`ctrl_c`](https://docs.rs/tokio/latest/tokio/signal/fn.ctrl_c.html), then cancel a token.
2. Stop both accept loops and close the listeners.
3. Where a connection waits for its next request, also watch the token. During an exchange, do not; but write `Connection: close` on the response.
4. Stop the probes and the pool sweeper.
5. Wait for the tracker, for at most `shutdown_timeout`, then return and let the runtime drop the rest.

### Check

Start a slow download, press Ctrl-C while it runs, and see it finish:

```console
$ curl -s --limit-rate 1M -o copy.bin http://127.0.0.1:8080/big.bin
```

(Put a large `big.bin` in a backend's folder.) Then set `--shutdown-timeout 1` and see it cut off.

### Hints

<details>
<summary>Hint 1</summary>

[`CancellationToken::run_until_cancelled`](https://docs.rs/tokio-util/latest/tokio_util/sync/struct.CancellationToken.html#method.run_until_cancelled) wraps one wait and returns `None` if you are told to stop.
</details>

### Pitfalls

- Listening for Ctrl-C only after setup is done, or once per loop turn so that a signal can be missed.
- `TaskTracker::wait` never returns until you `close` the tracker.

### Go further

- Make a second Ctrl-C exit at once. Add a way to *drain* one backend for maintenance.

## Stage 15: Configuration file and access log (`config`)

### Goal

Settings come from flags, environment, file and defaults, in that order, and every response is logged (**R20**, **R21**).

### Concepts

- **Precedence** is easy when each source is a struct of `Option`s that you merge.
- **`deny_unknown_fields`** turns a misspelled key into an error instead of a silent default.
- **Log injection.** Text from a client must not be able to forge a log line or send escape codes to your terminal.

### Steps

1. Define the file's tables with `serde`, every field optional.
2. Merge the sources, then validate the result once. Flags and file values must pass the same checks.
3. Every configuration problem is exit status 2, and names the file.
4. Write one access log line per response, escaping the request line.

### Check

```console
$ turnstile serve --config turnstile.toml
```

```console
2026-12-26T17:00:00.000000Z  INFO turnstile::proxy: 127.0.0.1:52114 "GET / HTTP/1.1" 200 12 127.0.0.1:9001
```

### Hints

<details>
<summary>Hint 1</summary>

With `clap`, leave defaults out of the argument definitions, so that `None` means "not given". Put the default in the `--help` text yourself.
</details>

<details>
<summary>Hint 2</summary>

[`Option::or`](https://doc.rust-lang.org/std/option/enum.Option.html#method.or) is the whole of the precedence rule.
</details>

<details>
<summary>Hint 3</summary>

[`u8::is_ascii_graphic`](https://doc.rust-lang.org/std/primitive.u8.html#method.is_ascii_graphic) is "visible ASCII".
</details>

### Pitfalls

- An empty list of backends in a flag source hiding the file's list. "Not given" and "empty" differ.

### Go further

- Reload the backends on `SIGHUP` without dropping connections.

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

Last, try it under load, **against your own backends only**. With [`hey`](https://github.com/rakyll/hey) or `ab`, send a few thousand requests, watch `/metrics`, and stop and restart a backend in the middle. Compare the number of failed requests with and without health checks.
