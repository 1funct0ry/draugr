# 39. RPC framework: guide

Eleven stages. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R6** refer to it.

The first six stages make a server that understands all of JSON-RPC. The next two make it run calls concurrently and keep that under control. Two more build the client, and the last finishes the tool.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new hermod
```

```bash
cd hermod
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
serde_json = "1.0.157"
thiserror = "2.0.24"
toml = "1.2.3"
```

| Crate | Why |
|---|---|
| [`serde_json`](https://docs.rs/serde_json) | Reading and writing JSON. JSON is the encoding here, not the lesson |
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | Typed method parameters, and the configuration file |
| [`clap`](https://docs.rs/clap) | Command line parsing; its `env` feature reads environment variables too |
| [`thiserror`](https://docs.rs/thiserror), [`anyhow`](https://docs.rs/anyhow) | Error types in the library, context in the binary |
| [`log`](https://docs.rs/log), [`env_logger`](https://docs.rs/env_logger) | Diagnostics, on stderr |
| [`ctrlc`](https://docs.rs/ctrlc) | Running your code on Ctrl-C (stage 11) |

Do not add a JSON-RPC crate or a thread pool crate: they are the lesson.

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs       parse arguments, set up logging, call the library, choose the exit code
  lib.rs        declares the modules
  protocol.rs   a line into requests; results and errors into lines; no sockets
  registry.rs   the table of methods; knows nothing about JSON-RPC messages or sockets
  methods.rs    the built-in methods and the counters
  framing.rs    reading one bounded line
  server.rs     listening, the worker pool, shutdown
  session.rs    one connection: reading, in-flight accounting, writing
  client.rs     call, notify and pipe
  config.rs     settings and precedence
```

Keep the two ends of this list apart. `protocol.rs` and `registry.rs` are the framework: they can be tested with strings, without opening a socket. Everything that touches the network sits around them.

Watch how the pieces meet. A message travels like this once the server is complete:

```mermaid
flowchart LR
    R[reader thread<br/>per connection] -->|bounded queue| W[worker threads<br/>shared by all]
    W -->|reply channel| O[writer thread<br/>per connection]
    R -. waits when too many<br/>are in flight .-> O
```

You start with just the reader doing everything, and grow the rest in stages 7 and 8.

Run the harness from the Draugr repository, giving it the path to your program:

```bash
cargo run -p draugr-harness -- 39 --bin /path/to/hermod/target/debug/hermod --stage request
```

## Stage 1: Answer one request (`request`)

### Goal

`hermod serve` listens, reads one JSON request per line and answers `echo`, with the request's `id`. (R1, R2, R3)

### Concepts

A **remote procedure call** looks like calling a function, but the function runs in another process. Three things must cross the network: which function, its arguments, and something that ties the answer to the question. In JSON-RPC these are `method`, `params` and `id`.

The `id` belongs to the client. The server never interprets it; it hands back exactly what it was given, whether that was `7`, `"abc"` or `1.5`. Think about which Rust type can hold "whatever JSON value was there".

Framing is by line. A read returns whatever has arrived, which may be half a line or three of them.

### Steps

1. Define the command line with `clap` derive: a subcommand `serve` with `--host` and `--port`. Add `--help` and `--version`.
2. Listen, log the address as SPEC says, and give each connection its own thread.
3. Read lines through a buffered reader. Ignore blank ones, and drop a final piece that has no line feed.
4. Parse a line into a [`serde_json::Value`](https://docs.rs/serde_json/latest/serde_json/value/enum.Value.html). For now, assume it is a good `echo` request.
5. Build the response and write it as one line, members in the order SPEC gives. A struct that derives [`Serialize`](https://serde.rs/derive.html) is written in the order of its fields.

### Check

```bash
printf '{"jsonrpc":"2.0","method":"echo","params":{"colour":"blue"},"id":1}\n' | nc -w 1 127.0.0.1 4040
```

```text
{"jsonrpc":"2.0","result":{"colour":"blue"},"id":1}
```

`-w 1` makes `nc` give up after a second of quiet; the server keeps the connection open.

```bash
cargo run -p draugr-harness -- 39 --bin /path/to/hermod/target/debug/hermod --stage request
```

### Hints

<details>
<summary>Hint 1</summary>

[`BufRead::read_until`](https://doc.rust-lang.org/std/io/trait.BufRead.html#method.read_until) hands you the bytes up to a delimiter, however many reads that takes. How can you tell whether the delimiter was actually there?
</details>

<details>
<summary>Hint 2</summary>

Work on bytes, not `String`. [`serde_json::from_slice`](https://docs.rs/serde_json/latest/serde_json/fn.from_slice.html) takes a byte slice and checks UTF-8 for you, and it does not mind the `\r` left at the end.
</details>

### Pitfalls

- [`read_line`](https://doc.rust-lang.org/std/io/trait.BufRead.html#method.read_line) fails with an error on bytes that are not UTF-8, which would make you drop a connection you should answer.
- Writing JSON with `{:#}` or `to_string_pretty` puts line breaks inside a message and breaks the framing.
- A `TcpStream` wrapped in a `BufWriter` sends nothing until you flush.

## Stage 2: Refuse what is wrong and carry on (`errors`)

### Goal

Bad lines get `-32700` or `-32600`, unknown methods get `-32601`, and the connection keeps working. (R4, R5)

### Concepts

There are two layers of "wrong", and JSON-RPC keeps them apart. A **parse error** means you could not read the line at all. An **invalid request** means you read it, but it is not a request.

Because each message is one line, a broken message cannot damage the next one. That is why the server can carry on, where a length-prefixed protocol often has to hang up.

An error response never guesses: for these two, `id` is `null`.

### Steps

1. In `protocol.rs`, write a function from a line's bytes to either a request or an error. Give the request a type of its own, so the rest of the program never looks at raw JSON.
2. Check the rules in SPEC under [Request object](SPEC.md#request-object) one by one. Which `Value` variants are allowed for each member?
3. Define an error type for RPC failures that carries `code`, `message` and optional `data`. It is what goes into the `error` member.
4. Answer `-32601` for anything but `echo`.
5. Unit test the function with every row of the [error table](SPEC.md#error-and-edge-case-examples).

A shape to start from:

```rust
pub struct RpcError {
    pub code: i64,
    pub message: String,
    pub data: Option<serde_json::Value>,
}

pub struct Request {
    pub method: String,
    pub params: Option<serde_json::Value>,
    pub id: Option<serde_json::Value>,
}

pub fn parse_request(value: serde_json::Value) -> Result<Request, RpcError> {
    todo!()
}
```

Splitting the work so that turning bytes into a `Value` happens first will pay off in stage 5.

### Check

```bash
printf '{"jsonrpc":"2.0",\n"hello"\n{"jsonrpc":"2.0","method":"foobar","id":"1"}\n' | nc -w 1 127.0.0.1 4040
```

```text
{"jsonrpc":"2.0","error":{"code":-32700,"message":"Parse error"},"id":null}
{"jsonrpc":"2.0","error":{"code":-32600,"message":"Invalid Request"},"id":null}
{"jsonrpc":"2.0","error":{"code":-32601,"message":"Method not found"},"id":"1"}
```

### Hints

<details>
<summary>Hint 1</summary>

Deriving `Deserialize` straight onto `Request` is tempting. It makes it hard to tell "not JSON" from "not a request", and it cannot tell an `id` that is missing from one that is `null`. Parse to a `Value` first, then take it apart.
</details>

<details>
<summary>Hint 2</summary>

A [`Map`](https://docs.rs/serde_json/latest/serde_json/struct.Map.html) has `remove`, which gives you `Option<Value>`: `None` for absent, `Some(Value::Null)` for `null`.
</details>

### Pitfalls

- `serde_json` refuses deeply nested input by itself, which protects your stack. Do not switch that off.
- A missing `jsonrpc` member is as wrong as a bad one.

## Stage 3: A table of typed methods (`dispatch`)

### Goal

`add`, `subtract`, `sum` and `divide` work, by position and by name. Wrong parameters get `-32602`. (R5, R6)

### Concepts

This is the part that makes `hermod` a framework rather than a program. A **registry** maps a name to a function. The server asks it to run a name with some parameters, and it knows nothing about any particular method. Adding a method means adding one registration.

The methods have different parameter types, yet they must all fit in one map. The usual answer is to store one uniform signature, "a `Value` in, a `Value` or an `RpcError` out", and to wrap each typed function in a closure that does the conversion. A generic `register` method can write that wrapper once.

### Steps

1. Give the registry a map from names to boxed closures. They will be called from several threads, so think about which bounds the closure type needs.
2. Write a generic registration method for typed functions. It takes a function whose argument is any deserializable type and whose result is any serializable one.
3. Turn a failed conversion into `-32602`.
4. Register `echo` and the four arithmetic methods. Use checked arithmetic.
5. Refuse to register a name that starts with `rpc.`.

An interface you might aim for:

```rust
impl Registry {
    pub fn register<P, R, F>(&mut self, name: &'static str, method: F)
    where
        P: serde::de::DeserializeOwned,
        R: serde::Serialize,
        F: Fn(P) -> Result<R, RpcError> + Send + Sync + 'static,
    {
        todo!()
    }

    pub fn call(
        &self,
        method: &str,
        params: Option<serde_json::Value>,
    ) -> Result<serde_json::Value, RpcError> {
        todo!()
    }
}
```

`echo` and `sum` do not fit a struct of named members. Find the simplest `P` for each.

### Check

```bash
printf '{"jsonrpc":"2.0","method":"subtract","params":{"subtrahend":23,"minuend":42},"id":3}\n' | nc -w 1 127.0.0.1 4040
```

```text
{"jsonrpc":"2.0","result":19,"id":3}
```

### Hints

<details>
<summary>Hint 1</summary>

[`serde_json::from_value`](https://docs.rs/serde_json/latest/serde_json/fn.from_value.html) does the conversion. Experiment in a unit test: what does a derived struct accept when you hand it an array instead of an object? What about an array that is too long?
</details>

<details>
<summary>Hint 2</summary>

By name, extra members must be refused too. Look through serde's [container attributes](https://serde.rs/container-attrs.html).
</details>

<details>
<summary>Hint 3</summary>

Rounding toward zero is what `i64` division already does. There is one quotient besides division by zero that does not fit; [`checked_div`](https://doc.rust-lang.org/std/primitive.i64.html#method.checked_div) returns `None` for both, so tell them apart.
</details>

### Pitfalls

- `2.0` is not an integer. An `i64` field already refuses it; an `f64` would not.
- In debug builds `+` panics on overflow, and in release it wraps silently. Both are wrong here.

## Stage 4: Notifications and counters (`notify`)

### Goal

A request without an `id` runs and gets no reply. `count` and `tally` keep counters that all connections share. (R6, R7)

### Concepts

A **notification** is a call whose caller does not want to know how it went. Saying nothing includes saying nothing about errors, even "no such method".

Counters are the first state your methods share. The registry's closures are `Fn`, not `FnMut`, so shared data needs interior mutability, and it has to be moved into the closures.

### Steps

1. Make the path from request to response return "maybe a response".
2. Run notifications exactly like requests, and discard the outcome.
3. Add the counters behind a `Mutex`, shared by the `count` and `tally` closures.
4. Enforce the name length and the number of counters.

### Check

Restart your server, then send a notification. Nothing comes back:

```bash
printf '{"jsonrpc":"2.0","method":"count","params":["visits"]}\n' | nc -w 1 127.0.0.1 4040
```

Now ask for the counter, on a new connection:

```bash
printf '{"jsonrpc":"2.0","method":"tally","params":["visits"],"id":1}\n' | nc -w 1 127.0.0.1 4040
```

```text
{"jsonrpc":"2.0","result":1,"id":1}
```

### Hints

<details>
<summary>Hint 1</summary>

[`Arc`](https://doc.rust-lang.org/std/sync/struct.Arc.html) gives both closures the same [`Mutex`](https://doc.rust-lang.org/std/sync/struct.Mutex.html). A [`HashMap::entry`](https://doc.rust-lang.org/std/collections/struct.HashMap.html#method.entry) call covers "create it at zero, then add one", but check the limit before you create.
</details>

<details>
<summary>Hint 2</summary>

`lock` returns an error if another thread panicked while holding the lock. A counter map is still sound after that; read about [`PoisonError::into_inner`](https://doc.rust-lang.org/std/sync/struct.PoisonError.html#method.into_inner).
</details>

### Pitfalls

- Treating `"id":null` as a notification. Only an absent `id` makes one.
- A blank response line for a notification is still a response. Write nothing.

## Stage 5: Batches (`batch`)

### Goal

An array of requests gets an array of responses, with all the edge cases in [Batches](SPEC.md#batches). `--max-batch` limits its size. (R8)

### Concepts

A **batch** saves round trips without needing any new message types: each element is an ordinary request or notification. That means your single-request path already does most of the work, if it takes a `Value` rather than bytes.

The edge cases are where implementations disagree. Notice that the answer to a batch is sometimes an array, sometimes one object, and sometimes nothing.

### Steps

1. After parsing a line, branch on whether the value is an array.
2. Check for empty and too long before running anything.
3. Run the elements in order through your single-request path, keeping the responses there are.
4. Send nothing if there are none.
5. Add `--max-batch` to `serve`.

It helps to give "what to send back" a type: nothing, one response, or many.

### Check

```bash
printf '[{"jsonrpc":"2.0","method":"sum","params":[1,2,4],"id":"1"},{"foo":"boo"}]\n' | nc -w 1 127.0.0.1 4040
```

```text
[{"jsonrpc":"2.0","result":7,"id":"1"},{"jsonrpc":"2.0","error":{"code":-32600,"message":"Invalid Request"},"id":null}]
```

### Hints

<details>
<summary>Hint 1</summary>

[`Iterator::filter_map`](https://doc.rust-lang.org/std/iter/trait.Iterator.html#method.filter_map) is a natural fit for "run each, keep those that answer".
</details>

### Pitfalls

- A batch inside a batch is not run recursively. Your single-request path should already refuse an array.
- `[]` in reply to a batch of notifications is wrong, though it looks harmless.

## Stage 6: Bounded lines and contained panics (`robust`)

### Goal

A line over `--max-line` is refused without being collected. `crash` panics, and the client gets `-32603` while everything else carries on. (R9, R10)

### Concepts

Reading "until a line feed" with no limit lets any client make you allocate until you run out of memory. The limit has to be enforced **while** reading.

A framework runs code its author did not write. A **panic** in one method must cost that call and nothing else. Rust can catch an unwinding panic at a boundary; the dispatch point is that boundary.

### Steps

1. Move line reading into `framing.rs`, with a limit. It has three outcomes: a line, the end of the stream, and too long.
2. On too long, send the error, then close. Shut down your sending side and discard what is still arriving for a short, bounded time, so that the error is not lost to a reset.
3. Register `crash`, a method that always panics.
4. Catch panics around the method call and turn them into `-32603`.
5. Add `--max-line`. Add `--workers` to the command line now; stage 7 gives it its meaning.

### Check

```bash
printf '{"jsonrpc":"2.0","method":"crash","id":1}\n{"jsonrpc":"2.0","method":"echo","id":2}\n' | nc -w 1 127.0.0.1 4040
```

```text
{"jsonrpc":"2.0","error":{"code":-32603,"message":"Internal error"},"id":1}
{"jsonrpc":"2.0","result":null,"id":2}
```

The server's stderr shows the panic message. That is fine: the operator should know. The two answers come in this order for now. From stage 7 they may swap.

### Hints

<details>
<summary>Hint 1</summary>

[`Read::take`](https://doc.rust-lang.org/std/io/trait.Read.html#method.take) caps how much a `read_until` can consume. A `BufReader` is a `Read`, and you can take from a mutable borrow of it.
</details>

<details>
<summary>Hint 2</summary>

[`std::panic::catch_unwind`](https://doc.rust-lang.org/std/panic/fn.catch_unwind.html) refuses closures it cannot prove are safe to resume from. Read what [`AssertUnwindSafe`](https://doc.rust-lang.org/std/panic/struct.AssertUnwindSafe.html) asserts, and decide whether that is true for your registry.
</details>

### Pitfalls

- A line of exactly `--max-line` bytes plus its line feed must be accepted. Test both sides of the boundary.
- With `panic = "abort"` in a build profile, nothing can be caught.
- Panicking while holding the counter lock poisons it. Keep `crash` away from shared state.

## Stage 7: A worker pool and replies out of order (`workers`)

### Goal

Calls run on a fixed pool of threads. A fast call sent after a slow one is answered first. `sleep` and `methods` complete the method table. (R6, R11, R12)

### Concepts

So far each connection runs its calls one at a time, so one slow call blocks everything behind it. This is **head-of-line blocking**, and request ids are what allow you to fix it: the client can tell answers apart, so their order stops mattering.

Separate the three jobs. A **reader** turns bytes into jobs. A shared set of **workers** runs them. Something must then **route** each answer back to the connection it came from. The simplest way is for every job to carry the sending end of its connection's channel.

Two threads writing to one socket at once can interleave their bytes. Give each connection a single writer.

This also gives you half-close for free, if you think about when a channel closes.

### Steps

1. Create a bounded job channel and `--workers` threads that take from it.
2. Define a job: the parsed line, and where the answer goes.
3. Give each connection a writer thread that receives finished lines and writes them, with a write timeout.
4. Have the reader only read, parse and enqueue. Decide where parse errors are sent from.
5. When the reader reaches the end of input, make sure the connection stays open until every job it enqueued has been answered.
6. Add `sleep` and `methods`.

### Check

```bash
printf '{"jsonrpc":"2.0","method":"sleep","params":[300],"id":1}\n{"jsonrpc":"2.0","method":"add","params":[2,3],"id":2}\n' | nc -w 1 127.0.0.1 4040
```

```text
{"jsonrpc":"2.0","result":5,"id":2}
{"jsonrpc":"2.0","result":300,"id":1}
```

### Hints

<details>
<summary>Hint 1</summary>

A standard [`Receiver`](https://doc.rust-lang.org/std/sync/mpsc/struct.Receiver.html) has one owner. To share it between workers, wrap it. Then ask: does your worker still hold the lock while it runs the job? Watch the lifetime of the guard.
</details>

<details>
<summary>Hint 2</summary>

A writer that loops over its receiver stops when **every** sender has been dropped. Who holds senders, and when does each let go?
</details>

<details>
<summary>Hint 3</summary>

`methods` needs the list of names, but it lives inside the registry it is listing. You can collect the names once everything else is registered, or let `call` treat it specially.
</details>

### Pitfalls

- If the lock on the receiver is held while the job runs, you have one worker however many threads you started. The `--workers 1` check will not notice, but the overtaking check will.
- A `while let` on a locked receiver is the classic way to make that mistake.
- Keep-alive clones of a sender, left in a struct that lives as long as the connection, mean the writer never ends.

## Stage 8: Backpressure and limits (`limits`)

### Goal

Each connection has at most `--max-inflight` unanswered messages, the server serves at most `--max-connections`, and silent connections are closed. (R13, R14, R15)

### Concepts

A pipelining client can send faster than you can work. **Backpressure** means you stop reading. TCP's receive window then fills and the client's writes block. Nothing is refused and nothing grows.

A permit is taken before a message is queued and given back **after** its response is written. Giving it back when the method finishes would let answers pile up in memory for a client that never reads.

The standard library has no semaphore. A count behind a `Mutex` with a [`Condvar`](https://doc.rust-lang.org/std/sync/struct.Condvar.html) is one.

A connection that is waiting for you is not idle, however quiet it is.

### Steps

1. Build a small counting semaphore whose permit is a value that releases itself when dropped.
2. Acquire a permit for each message before enqueuing it. Send the permit along with the job, and then along with the response, to the writer.
3. Count open connections. Over the limit, send `Server busy` and close. Make sure the count goes down on every exit path.
4. Set a read timeout. When it fires, close only if nothing is in flight.
5. Add the flags.

### Check

```bash
hermod serve --max-inflight 1
```

```bash
printf '{"jsonrpc":"2.0","method":"sleep","params":[300],"id":1}\n{"jsonrpc":"2.0","method":"add","params":[2,3],"id":2}\n' | nc -w 1 127.0.0.1 4040
```

```text
{"jsonrpc":"2.0","result":300,"id":1}
{"jsonrpc":"2.0","result":5,"id":2}
```

With a single permit, the second call cannot start until the first has been answered.

### Hints

<details>
<summary>Hint 1</summary>

Implement [`Drop`](https://doc.rust-lang.org/std/ops/trait.Drop.html) for the permit. Then a notification, a failed write and a dropped channel all give it back without a line of code at each place. The same idea works for the connection count.
</details>

<details>
<summary>Hint 2</summary>

[`Condvar::wait_while`](https://doc.rust-lang.org/std/sync/struct.Condvar.html#method.wait_while) handles the loop around spurious wakeups for you.
</details>

<details>
<summary>Hint 3</summary>

A read timeout can strike in the middle of a line. What happens to the bytes you have already collected if you try again? Make sure your line reader keeps them.
</details>

### Pitfalls

- A read timeout shows up as `WouldBlock` on some systems and `TimedOut` on others. Handle both.
- A blank line must not use up a permit that nobody returns.
- A busy rejection must not block the accept loop on a slow client.

## Stage 9: `call` and `notify` (`client`)

### Goal

The client sends one request or notification, prints the result, and reports failures with the right exit code. (R16, R17, R18, R22)

### Concepts

The client trusts the server no more than the server trusts it. A response must be an object with `"jsonrpc":"2.0"`, the `id` you sent, and exactly one of `result` and `error`. Anything else means you are not talking to what you think you are.

Keep two kinds of failure apart in your types. "The server answered with an error" is a successful exchange. "I could not get an answer" is not. A script tells them apart by the exit code.

### Steps

1. Add the `call` and `notify` subcommands. Parse `PARAMS` while parsing the command line, so that `clap` reports bad input as a usage error.
2. Resolve the host and connect with a timeout. Set read and write timeouts.
3. Write the request line. Your protocol module can build it.
4. Read one bounded line and validate it in `protocol.rs`, returning either a result or an `RpcError`.
5. Print, and map outcomes to exit codes in `main.rs` only.
6. Replace control characters in the error message before printing.

### Check

With your server running:

```bash
hermod call subtract '{"minuend":42,"subtrahend":23}'
```

```text
19
```

```bash
hermod call nope; echo "exit $?"
```

```text
hermod: error -32601: Method not found
exit 3
```

You can also play the server with `nc -l 4040` in one terminal, run `hermod call add '[2,3]'` in another, and type the response by hand.

### Hints

<details>
<summary>Hint 1</summary>

A clap [`value_parser`](https://docs.rs/clap/latest/clap/_derive/index.html#arg-attributes) may be your own function returning a `Result`.
</details>

<details>
<summary>Hint 2</summary>

[`TcpStream::connect_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.connect_timeout) takes one `SocketAddr`. [`ToSocketAddrs`](https://doc.rust-lang.org/std/net/trait.ToSocketAddrs.html) may give you several; try them in turn.
</details>

<details>
<summary>Hint 3</summary>

[`char::is_control`](https://doc.rust-lang.org/std/primitive.char.html#method.is_control) covers escape, line feed and the rest.
</details>

### Pitfalls

- `id` is compared as a JSON value: `"1"` is not `1`.
- A `result` of `null` is a success. Test for the member's presence, not for a non-null value.
- `println!` panics if stdout is a closed pipe. Use `writeln!` and handle the error.

## Stage 10: Pipeline many calls (`pipeline`)

### Goal

`hermod pipe` sends a stream of calls without waiting, at most `--window` at once, and prints the results in input order. `--batch` sends them as one batch. (R19, R20, R21)

### Concepts

With one call per round trip, a hundred calls over a 50 ms link take five seconds before any work is done. Pipelining overlaps the waiting.

The **window** is the client's half of backpressure: the number of questions you are willing to have open.

Answers arrive in any order, but the output is in input order. So keep the answers that are early, and print whenever the next one you owe is present.

Writing everything and then reading is a deadlock waiting to happen: if the server stops reading until you read its answers, and you read nothing until you have finished writing, neither moves. Sending and receiving need to make progress independently.

### Steps

1. Read and validate all of stdin first, within the size limit.
2. If there are no calls, stop before connecting.
3. Send from one thread and receive on another. The sender waits when the window is full; each response opens one place.
4. For each response, find its request by `id`. Refuse an id that is unknown or already answered.
5. Print the ready prefix after each response.
6. Make sure that when the receiver gives up, the sender does not wait forever.
7. Add `--batch`: one array out, one array back.

### Check

```bash
printf 'sleep [300]\nsum [1,2,4]\ndivide [1,0]\n' | hermod pipe
```

```text
300
7
error 1 Division by zero
```

The exit code is 3, because one call failed.

### Hints

<details>
<summary>Hint 1</summary>

A bounded channel can serve as the window: putting a token in blocks when it is full, and fails when the other end is gone. That second property is step 6.
</details>

<details>
<summary>Hint 2</summary>

The ids are 1 to n, so a `Vec<Option<...>>` and the index of the next line to print are all the bookkeeping you need.
</details>

<details>
<summary>Hint 3</summary>

[`TcpStream::try_clone`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.try_clone) gives the second thread its own handle. [`std::thread::scope`](https://doc.rust-lang.org/std/thread/fn.scope.html) lets it borrow your list of calls.
</details>

### Pitfalls

- A `--window` larger than the server's `--max-inflight` is fine. TCP holds the extra requests until the server reads them.
- Do not index your list with an id from the network before checking its range.
- The answer to a batch may be a single error object, not an array.

## Stage 11: Configuration and shutdown (`finish`)

### Goal

Settings come from flags, environment, file and defaults. Ctrl-C lets running calls finish. (R23, R24)

### Concepts

**Precedence** is easiest when every source produces the same shape: a set of optional values. Merge them, then fill in the defaults and validate once.

**Graceful shutdown** is a sequence: stop accepting, stop reading, finish what you have, leave. You already built the third step in stage 7, because a half-closed connection drains. You need a way to make the server half-close from its own side.

The **grace period** is the promise to whoever stops the server that it will really stop.

### Steps

1. Load the TOML file into a struct of `Option`s that rejects unknown keys.
2. Merge it under the values `clap` collected from flags and the environment, then apply defaults and ranges.
3. On Ctrl-C, set a flag and wake the accept loop.
4. Keep a handle to each open connection, and shut down its reading side.
5. Wait until the connections are gone or the grace period ends, then return.
6. Run `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test`. Add integration tests that start your server on port 0 and drive it over loopback.

### Check

In one terminal run `hermod serve`, in another `hermod call sleep '[3000]'`, then press Ctrl-C on the server straight away. The client still prints `3000`, and both programs exit 0.

```bash
cargo run -p draugr-harness -- 39 --bin /path/to/hermod/target/debug/hermod
```

### Hints

<details>
<summary>Hint 1</summary>

[`ctrlc::set_handler`](https://docs.rs/ctrlc/latest/ctrlc/fn.set_handler.html) runs your closure on its own thread. Connecting to your own listening address is one way to make `accept` return.
</details>

<details>
<summary>Hint 2</summary>

[`TcpStream::shutdown`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.shutdown) with `Shutdown::Read` makes a blocked read return end of stream, on a clone of the handle too. Your existing drain path then runs.
</details>

<details>
<summary>Hint 3</summary>

[`Condvar::wait_timeout_while`](https://doc.rust-lang.org/std/sync/struct.Condvar.html#method.wait_timeout_while) is "wait until the count is zero, but no longer than this".
</details>

### Pitfalls

- A connection that arrives between the flag being set and the listener closing must not be served.
- Removing a connection from your list of handles must happen when it ends, or the list grows forever and keeps sockets open.
- A `sleep` still running after the grace period must not keep the process alive. What happens to other threads when `main` returns?

### Go further

- Run the elements of a batch concurrently while keeping the response order.
- Give each call a deadline, and answer with a server error in the reserved range when it passes.
- Measure `pipe` with `--window 1` and `--window 64` over ten thousand calls.
- Turn your registry into a public library API, and write a second binary that registers its own methods.
- Read how the [Language Server Protocol](https://microsoft.github.io/language-server-protocol/) frames JSON-RPC with `Content-Length`, and make the framing replaceable.
