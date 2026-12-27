# 39. RPC framework: specification

## Scope

You build `hermod`, a **remote procedure call** (RPC) framework: a server that holds a table of named functions, and a client that calls them over the network as if they were its own. It speaks [JSON-RPC 2.0](https://www.jsonrpc.org/specification). This page teaches everything you need, so you do not have to read that document.

JSON-RPC says what a request and a response look like. It deliberately does **not** say how they travel. The transport, the framing, the functions offered and the limits are `hermod`'s own.

**Implemented:** all of JSON-RPC 2.0 (requests, notifications, responses, the error object, the predefined error codes and batches) over TCP, with one message per line.

**Left out:**

- JSON-RPC **1.0**. A message without `"jsonrpc":"2.0"` is refused.
- Other transports: HTTP, WebSocket, standard input and output, and `Content-Length` framing as used by the Language Server Protocol.
- **Server-to-client calls.** Only the client sends requests on a connection.
- **Cancelling** a running call, progress reports and subscriptions.
- **Schema discovery** (OpenRPC, `rpc.discover`). Names that begin with `rpc.` are reserved by JSON-RPC, and `hermod` registers none.
- **Authentication and TLS.**

Where `hermod` chooses something that JSON-RPC leaves open, or is stricter than it, the rule is marked *(our choice)*.

> Anyone who can reach the port can call every method. Keep `hermod` on `127.0.0.1`.

## Command line

```text
hermod serve  [--host <HOST>] [--port <PORT>] [--config <FILE>]
              [--max-connections <N>] [--workers <N>] [--max-inflight <N>]
              [--max-line <BYTES>] [--max-batch <N>]
              [--idle-timeout <SECS>] [--grace <SECS>]

hermod call   [--host <HOST>] [--port <PORT>] [--config <FILE>] [--timeout <SECS>]
              <METHOD> [PARAMS]

hermod notify [--host <HOST>] [--port <PORT>] [--config <FILE>] [--timeout <SECS>]
              <METHOD> [PARAMS]

hermod pipe   [--host <HOST>] [--port <PORT>] [--config <FILE>] [--timeout <SECS>]
              [--window <N>] [--batch]
```

| Subcommand | What it does |
|---|---|
| `serve` | Run the server |
| `call` | Call one method and print its result |
| `notify` | Send one notification and exit |
| `pipe` | Read calls from standard input, send them without waiting for each answer, print the results in input order |

| Flag | Default | Allowed | Meaning |
|---|---|---|---|
| `--host` | `127.0.0.1` | IP address or host name | Address to listen on, or to connect to |
| `--port` | `4040` | 1 to 65535 | TCP port |
| `--config` | none | a readable TOML file | See [Configuration](#configuration) |
| `--max-connections` | `64` | 1 to 10000 | Connections served at once |
| `--workers` | `4` | 1 to 256 | Threads that run methods |
| `--max-inflight` | `16` | 1 to 1024 | Unanswered messages allowed per connection |
| `--max-line` | `65536` | 64 to 1048576 | Longest message accepted, in bytes, without its `LF` |
| `--max-batch` | `100` | 1 to 1000 | Most elements in a batch |
| `--idle-timeout` | `60` | 1 to 86400 | Seconds of silence before the server closes a connection |
| `--grace` | `5` | 1 to 300 | Seconds a stopping server waits for running calls |
| `--timeout` | `10` | 1 to 86400 | Seconds the client waits for the server |
| `--window` | `16` | 1 to 1024 | Most unanswered requests `pipe` keeps open |
| `--batch` | off | | `pipe` sends every call as one batch |

`hermod --help`, `hermod --version` and `hermod <subcommand> --help` work and exit 0.

`PARAMS` is one argument holding a JSON array or object, such as `'[2,3]'` or `'{"a":2,"b":3}'`. Anything else is a usage error.

## Configuration

`--config <FILE>` (or `HERMOD_CONFIG`) names a TOML file. All keys are optional. Unknown keys are an error. One file serves both sides: the server ignores `timeout` and `window`, and the client ignores the server's keys.

```toml
host = "127.0.0.1"
port = 4040
max_connections = 64
workers = 4
max_inflight = 16
max_line = 65536
max_batch = 100
idle_timeout = 60
grace = 5
timeout = 10
window = 16
```

Each key also has an environment variable: `HERMOD_` followed by the key in capitals, such as `HERMOD_PORT` or `HERMOD_MAX_INFLIGHT`.

Precedence, highest first: **flag, environment variable, configuration file, default**. A value outside the allowed range is an error wherever it came from.

## Protocol

### Overview

There are two roles. The **client** sends requests; the **server** runs the named method and sends back responses. The transport is TCP. JSON-RPC has no registered port; `hermod` uses **4040** by default.

The client speaks first. There is no greeting, no handshake and no goodbye: a session begins when the TCP connection opens and ends when either side closes it. One connection carries any number of messages.

A client may send its next message without waiting for the answer to the last one. This is called **pipelining**. Each request carries an `id` of the client's choosing, and the response carries the same `id`, so answers can come back in any order and still be matched.

### Message format

A message is one [JSON](https://www.rfc-editor.org/rfc/rfc8259) value followed by a line feed.

```text
message  = JSON-value [ CR ] LF
```

From the client, `JSON-value` is a **request object** or a **batch** (an array). From the server it is a **response object** or an array of them.

#### Request object

| Member | Required | Type | Meaning |
|---|---|---|---|
| `jsonrpc` | yes | string | Exactly `"2.0"` |
| `method` | yes | string | Name of the method; case matters |
| `params` | no | array or object | Arguments, by position or by name |
| `id` | no | string, number or null | Matches the response to this request |

A message is a **valid request object** only if it is a JSON object, `jsonrpc` is the string `"2.0"`, `method` is a string, `params` is absent or an array or object, and `id` is absent or a string, number or null. Extra members are ignored *(our choice)*.

A valid request object **without an `id` member** is a **notification**: the server runs it and sends nothing back, even if the method does not exist or the parameters are wrong. A request with `"id": null` is **not** a notification and is answered. (JSON-RPC discourages `null` and fractional ids, but a server must still echo them.)

#### Response object

| Member | Present | Type | Meaning |
|---|---|---|---|
| `jsonrpc` | always | string | `"2.0"` |
| `result` | on success only | any | What the method returned, which may be `null` |
| `error` | on failure only | object | See below |
| `id` | always | string, number or null | The request's `id`; `null` when it could not be read |

Exactly one of `result` and `error` is present.

| Error member | Type | Meaning |
|---|---|---|
| `code` | integer | Which error |
| `message` | string | One short sentence |
| `data` | any, optional | Extra detail |

#### How `hermod` writes JSON

So that two implementations produce the same bytes *(our choice)*:

- Compact: no spaces or line breaks between tokens.
- A request's members come in the order `jsonrpc`, `method`, `params`, `id`. `params` and `id` are left out when there are none; they are never written as `null` placeholders.
- A response's members come in the order `jsonrpc`, `result` or `error`, `id`.
- An error object's members come in the order `code`, `message`, `data`. `data` appears only where this page says so.
- Lines sent end with `LF` alone.
- Inside `params` and `result` values, the order of object members does not matter. The examples and tests use alphabetical order.
- Integers that fit in 64 bits, including ids, are written back exactly.

### Framing

Each message ends at the first `LF` byte (`0x0a`). JSON never needs a raw line break inside a value (strings write it as `\n`), so there is no escaping or length prefix. TCP has no message boundaries: one message may arrive in many reads, and one read may hold many messages.

- A `CR` before the `LF` is accepted and ignored.
- A line that is empty, or holds only spaces and tabs, is ignored *(our choice)*.
- A message longer than `--max-line` bytes (not counting the `LF`; a `CR` counts) is answered with the error below, and the server closes the connection. It does this as soon as the limit is passed, without waiting for an `LF`.

  ```json
  {"jsonrpc":"2.0","error":{"code":-32600,"message":"Invalid Request","data":"line too long"},"id":null}
  ```

- Bytes after the last `LF` when the client closes are discarded without a reply.
- A line that is not valid UTF-8 or not one complete JSON value, including a value followed by more text, is a **parse error**. Values nested more than 127 deep may also be treated as a parse error. The connection **stays open**: the next line starts clean.

### Error codes

| Code | Message | When |
|---|---|---|
| `-32700` | `Parse error` | The line is not JSON |
| `-32600` | `Invalid Request` | It is JSON but not a valid request object; an empty batch; a line or batch over its limit |
| `-32601` | `Method not found` | No method has that name |
| `-32602` | `Invalid params` | The method exists, but not for these parameters |
| `-32603` | `Internal error` | The method failed unexpectedly |
| `-32000` | `Server busy` | The connection limit is reached |
| `1` | `Division by zero` | `divide` |
| `2` | `Integer overflow` | A result does not fit in a signed 64-bit integer |
| `3` | `Too many counters` | `count` |

Codes from `-32768` to `-32000` are reserved by JSON-RPC: the first five rows are predefined, and `-32099` to `-32000` are for servers to define. Codes outside the range belong to the application.

A response to a parse error or an invalid request always has `"id":null`, even if the line seemed to hold an id *(our choice, following the specification's examples)*.

### Methods

An **integer** below is a JSON number with no fraction or exponent that fits in a signed 64-bit integer. `2.0` and `"2"` are not integers. "By position" means `params` is an array of exactly the listed values; "by name" means it is an object with exactly the listed members. Any mismatch, including a missing or extra member or absent `params`, is `-32602`.

| Method | By position | By name | Result | Errors |
|---|---|---|---|---|
| `echo` | any array | any object | `params` itself; `null` if absent | none |
| `add` | `[a, b]` | `a`, `b` | integer `a + b` | `2` |
| `subtract` | `[minuend, subtrahend]` | `minuend`, `subtrahend` | integer `minuend - subtrahend` | `2` |
| `sum` | any number of integers | not allowed | their total; `[]` gives `0` | `2` |
| `divide` | `[a, b]` | `a`, `b` | `a / b`, rounded toward zero | `1`, `2` |
| `count` | `[name]` | `name` | adds one to counter `name`, returns the new value | `3` |
| `tally` | `[name]` | `name` | the value of counter `name`, `0` if it has none | none |
| `sleep` | `[ms]` | `ms` | waits `ms` milliseconds, then returns `ms`; 0 to 10000 | none |
| `crash` | ignored | ignored | never succeeds | always `-32603` |
| `methods` | ignored | ignored | every method name, sorted by byte value | none |

- A counter name is a string of 1 to 64 bytes. Counters are shared by all connections and live until the server stops. At most 1024 may exist; counting a new name beyond that fails with `3`.
- `sum` overflows if a running total, taken left to right, leaves the 64-bit range.
- `crash` exists to show that a method which panics, the way a buggy one would, costs one call and nothing else.

Examples, one per method. `C:` is the client, `S:` the server, and each line ends with `LF`.

```text
C: {"jsonrpc":"2.0","method":"echo","params":{"colour":"blue"},"id":1}
S: {"jsonrpc":"2.0","result":{"colour":"blue"},"id":1}

C: {"jsonrpc":"2.0","method":"add","params":[2,3],"id":"a"}
S: {"jsonrpc":"2.0","result":5,"id":"a"}

C: {"jsonrpc":"2.0","method":"subtract","params":{"minuend":42,"subtrahend":23},"id":3}
S: {"jsonrpc":"2.0","result":19,"id":3}

C: {"jsonrpc":"2.0","method":"sum","params":[1,2,4],"id":4}
S: {"jsonrpc":"2.0","result":7,"id":4}

C: {"jsonrpc":"2.0","method":"divide","params":[7,-2],"id":5}
S: {"jsonrpc":"2.0","result":-3,"id":5}

C: {"jsonrpc":"2.0","method":"divide","params":[1,0],"id":6}
S: {"jsonrpc":"2.0","error":{"code":1,"message":"Division by zero"},"id":6}

C: {"jsonrpc":"2.0","method":"count","params":["visits"],"id":7}
S: {"jsonrpc":"2.0","result":1,"id":7}

C: {"jsonrpc":"2.0","method":"tally","params":{"name":"visits"},"id":8}
S: {"jsonrpc":"2.0","result":1,"id":8}

C: {"jsonrpc":"2.0","method":"sleep","params":[20],"id":9}
S: {"jsonrpc":"2.0","result":20,"id":9}

C: {"jsonrpc":"2.0","method":"crash","id":10}
S: {"jsonrpc":"2.0","error":{"code":-32603,"message":"Internal error"},"id":10}

C: {"jsonrpc":"2.0","method":"methods","id":11}
S: {"jsonrpc":"2.0","result":["add","count","crash","divide","echo","methods","sleep","subtract","sum","tally"],"id":11}
```

### Notifications

```text
C: {"jsonrpc":"2.0","method":"count","params":["visits"]}
C: {"jsonrpc":"2.0","method":"no_such_method"}
```

The server sends nothing for either. The first still adds one to `visits`.

### Batches

A batch is a JSON array on one line. Its elements are handled **one after another, in order** *(our choice)*, each as a request or notification on its own. The answers go back as one array on one line, in the order of the requests that produced them, with nothing for notifications.

```text
C: [{"jsonrpc":"2.0","method":"sum","params":[1,2,4],"id":"1"},{"jsonrpc":"2.0","method":"count","params":["b"]},{"foo":"boo"},{"jsonrpc":"2.0","method":"tally","params":["b"],"id":"2"}]
S: [{"jsonrpc":"2.0","result":7,"id":"1"},{"jsonrpc":"2.0","error":{"code":-32600,"message":"Invalid Request"},"id":null},{"jsonrpc":"2.0","result":1,"id":"2"}]
```

The edges:

| Batch | Response |
|---|---|
| `[]` | One object, not an array: `{"jsonrpc":"2.0","error":{"code":-32600,"message":"Invalid Request"},"id":null}` |
| `[1]` | An array holding one such error |
| Only notifications | Nothing at all, not even `[]` |
| More than `--max-batch` elements | One object: `{"jsonrpc":"2.0","error":{"code":-32600,"message":"Invalid Request","data":"batch too large"},"id":null}`. No element runs; the connection stays open |
| A batch inside a batch | The inner array is an invalid element |
| Broken JSON | One `Parse error` object |

### States

The server keeps no session state between messages: every message is valid at any time, and nothing needs to happen first. A connection passes through these states.

| State | Entered when | The server |
|---|---|---|
| Open | Accepted | Reads messages and writes responses |
| Full | `--max-inflight` messages are unanswered | Reads no more until a response has been written |
| Draining | The client closes its sending side, or the server is stopping | Reads no more, writes the remaining responses, then closes |
| Closed | Drained, idle too long, a line over the limit, or a failed write | Nothing |

On the client, a response is valid only if its `id` belongs to a request that is still unanswered.

### Timing

- **Ordering.** Messages on one connection may be run at the same time, and their responses are written **in the order they finish**, not the order they arrived. If one call must see another's effect, wait for the first response, or put both in one batch. A batch's own response order is fixed.
- **Workers.** At most `--workers` messages run at once, over all connections. The rest wait in a bounded queue. A batch occupies one worker.
- **In flight.** A message is *in flight* from the moment it is read until its response has been written, or, if it has none, until it has been run. A connection has at most `--max-inflight` in flight. A blank line does not count.
- **Idle.** A connection with nothing in flight from which no bytes arrive for `--idle-timeout` seconds is closed without a message.
- **Slow readers.** A write that makes no progress for 10 seconds closes the connection.
- **Keepalives and retransmission.** None. TCP delivers in order, and `hermod` never repeats a call: it cannot know whether repeating one is safe.

### Example session

Every byte of a short session, with line feeds shown as `\n`:

```text
(client connects)
C: {"jsonrpc":"2.0","method":"sleep","params":[200],"id":1}\n
C: {"jsonrpc":"2.0","method":"add","params":[2,3],"id":2}\n
S: {"jsonrpc":"2.0","result":5,"id":2}\n
S: {"jsonrpc":"2.0","result":200,"id":1}\n
C: {"jsonrpc":"2.0","method":"count","params":["visits"]}\n
C: {"jsonrpc":"2.0","method":"nope","id":3}\n
S: {"jsonrpc":"2.0","error":{"code":-32601,"message":"Method not found"},"id":3}\n
(client closes its sending side; server closes)
```

The second request overtook the first.

### Error and edge-case examples

Each row is what the client sends and what comes back.

| Sent | Received |
|---|---|
| `{"jsonrpc":"2.0","method":"add",` then `LF` | `{"jsonrpc":"2.0","error":{"code":-32700,"message":"Parse error"},"id":null}` |
| `{"jsonrpc":"2.0","method":1,"id":5}` | `{"jsonrpc":"2.0","error":{"code":-32600,"message":"Invalid Request"},"id":null}` |
| `{"method":"add","params":[1,2],"id":5}` | the same `Invalid Request` |
| `{"jsonrpc":"2.0","method":"add","params":5,"id":5}` | the same `Invalid Request` |
| `"hello"` | the same `Invalid Request` |
| `{"jsonrpc":"2.0","method":"add","params":[1],"id":5}` | `{"jsonrpc":"2.0","error":{"code":-32602,"message":"Invalid params"},"id":5}` |
| `{"jsonrpc":"2.0","method":"add","params":[9223372036854775807,1],"id":5}` | `{"jsonrpc":"2.0","error":{"code":2,"message":"Integer overflow"},"id":5}` |
| `{"jsonrpc":"2.0","method":"echo","id":null}` | `{"jsonrpc":"2.0","result":null,"id":null}` |

**Split delivery.** The client sends `{"jsonrpc":"2.0","met`, waits, then sends `hod":"echo","id":1}` and `LF`. The server answers once, after the `LF`:

```text
S: {"jsonrpc":"2.0","result":null,"id":1}
```

**Several messages in one read.** Two lines sent in one write get two responses, in either order.

**Truncated input.** The client sends `{"jsonrpc":"2.0","method":"echo","id":1}` with no `LF` and closes its sending side. The server sends nothing and closes.

**Too many connections.** With `--max-connections 1`, a second connection receives this line and is closed:

```text
S: {"jsonrpc":"2.0","error":{"code":-32000,"message":"Server busy"},"id":null}
```

## Behavior

### Server

- **R1** `serve` listens on `--host`:`--port`, logs `listening on <host>:<port>` to stderr once it accepts connections, and serves each connection independently. A connection that sends nothing does not delay others.
- **R2** Messages are framed by `LF`, as in [Framing](#framing): split and joined delivery, an optional `CR`, blank lines, and an unterminated last line behave as described.
- **R3** A valid request is answered with exactly one response carrying its `id`, unchanged in type and value, written as in [How `hermod` writes JSON](#how-hermod-writes-json).
- **R4** A line that is not JSON gets `-32700`, and one that is not a valid request object gets `-32600`, both with `"id":null`. The connection stays usable.
- **R5** An unknown method gets `-32601`. Parameters a method cannot accept get `-32602`.
- **R6** The methods behave as in [Methods](#methods), including their application errors.
- **R7** A notification is run and never answered. A request with `"id":null` is answered.
- **R8** Batches behave as in [Batches](#batches), including `--max-batch`.
- **R9** A line longer than `--max-line` gets the `line too long` error and the connection is closed.
- **R10** A method that panics produces `-32603`. The connection, the worker and the server carry on.
- **R11** At most `--workers` messages run at once. Responses are written as calls finish, each as one unbroken line.
- **R12** When the client closes its sending side, every message already received is still run and answered before the server closes.
- **R13** A connection has at most `--max-inflight` messages in flight. Further ones are read only as earlier ones are answered.
- **R14** A connection over `--max-connections` receives `Server busy` and is closed. A place freed by a closing connection can be used again.
- **R15** A connection with nothing in flight and no incoming bytes for `--idle-timeout` seconds is closed. A connection waiting for a slow call is not idle.

### Client

- **R16** `call` connects, sends one request with `"id":1`, waits for the response and exits. It prints the `result` as one line of compact JSON on stdout and exits 0. An error response prints `hermod: error <code>: <message>` to stderr, followed by ` (<data as compact JSON>)` if there is data, and exits 3. An error with `"id":null` is reported the same way.
- **R17** `notify` connects, sends one notification, closes and exits 0. It prints nothing and waits for no reply.
- **R18** A client that cannot connect, gets no bytes for `--timeout` seconds while awaiting a response, sees the connection close early, or receives something that is not a valid response to an unanswered request, prints a message to stderr and exits 1. It accepts lines of up to 1 MiB; a longer one is such a failure.
- **R19** `pipe` reads calls from stdin until it ends, one per line: a method name, then optionally white space and `PARAMS`. Blank lines are skipped. The requests get the ids 1, 2, 3 and so on. A line with bad parameters is a usage error (exit 2) and nothing is sent. Input over 1 MiB is a usage error.
- **R20** `pipe` sends requests without waiting for answers, with at most `--window` unanswered. It accepts responses in any order and prints one line per request **in input order**, as soon as that line and all before it are known: the result as compact JSON, or `error <code> <message>`. It exits 3 if any request got an error and 0 otherwise. With no calls it exits 0 without connecting. An error with `"id":null` cannot be matched to a request, so it is a failure (exit 1).
- **R21** `pipe --batch` sends all the calls as a single batch and reads a single array in any order, printing as in R20. If the server answers with one error object instead, it is a failure (exit 1) and the error is shown on stderr. `--window` is ignored.
- **R22** Control characters in text the server chose (`message`) are printed as `?`, so a server cannot write escape sequences to your terminal or add lines to your output.

### Configuration and shutdown

- **R23** Settings come from flags, environment, file and defaults in that order of precedence. A bad value, an unknown key or an unreadable file is reported on stderr, with exit 2, before anything is bound or connected.
- **R24** On Ctrl-C (`SIGINT`) the server stops accepting and reading, runs and answers what it has already received, closes its connections and exits 0. It exits 0 after `--grace` seconds even if calls are still running.

## Limits and timeouts

| Limit | Value |
|---|---|
| Message line | `--max-line`, 64 KiB |
| Batch elements | `--max-batch`, 100 |
| Messages in flight per connection | `--max-inflight`, 16 |
| Connections | `--max-connections`, 64 |
| Counters | 1024, names of 1 to 64 bytes |
| `sleep` | 10000 ms |
| Server write stall | 10 s |
| Client response line and `pipe` input | 1 MiB |

The queue that feeds the workers must be bounded too.

## Errors and exit codes

| Code | Meaning |
|---|---|
| 0 | Success; a server stopped by Ctrl-C |
| 1 | Runtime failure: cannot bind or connect, timeout, lost connection, bad response |
| 2 | Usage or configuration error |
| 3 | The server answered a `call` or `pipe` request with an error |

Errors and logs go to stderr. Stdout holds only results.

## Acceptance criteria

- The harness passes every stage.
- `nc` can drive the server by hand using only this page.
- A slow call does not hold up a fast one on the same connection.
- No input from the network can make the server or the client panic (`crash` is the one deliberate, contained exception).
- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test` are clean.
