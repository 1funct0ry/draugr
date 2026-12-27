# 38. STOMP message broker: specification

## Scope

You build `courier`, a **message broker**: a server that takes messages from programs that produce them and hands them to programs that consume them, so that the two never talk to each other directly. It speaks [STOMP 1.2](https://stomp.github.io/stomp-specification-1.2.html), a small text protocol. This page teaches everything you need, so you do not have to read that document.

STOMP says how frames are written and what the commands mean. It deliberately does **not** say what a destination is or how messages are delivered. Those rules are `courier`'s own.

**Implemented:** all of STOMP 1.2's client frames (`CONNECT`, `STOMP`, `SEND`, `SUBSCRIBE`, `UNSUBSCRIBE`, `ACK`, `NACK`, `BEGIN`, `COMMIT`, `ABORT`, `DISCONNECT`) and server frames (`CONNECTED`, `MESSAGE`, `RECEIPT`, `ERROR`), header escaping, `content-length`, receipts, heart-beats, login, and two kinds of destination: queues and topics.

**Left out:**

- STOMP **1.0** and **1.1**. A client that cannot speak 1.2 is refused.
- **Saving messages to disk.** Everything is in memory and is lost when `courier` stops.
- Selectors, message expiry, priorities, delayed delivery, durable topic subscriptions, wildcard destinations and request/reply helpers. These are extensions of particular brokers, not part of STOMP.
- **Virtual hosts.** The `host` header must be present and may say anything.
- **TLS** and STOMP over WebSocket.

Where `courier` chooses something that STOMP leaves open, or is stricter than STOMP, the rule is marked *(our choice)*.

> Login and passcode cross the network in clear text, and there are none by default. Keep `courier` on `127.0.0.1`.

## Command line

```text
courier [--host <HOST>] [--port <PORT>] [--max-connections <N>]
        [--max-queued-bytes <BYTES>] [--prefetch <N>] [--max-redeliveries <N>]
        [--max-subscriptions <N>] [--max-headers <N>] [--max-header-line <BYTES>]
        [--max-body <BYTES>] [--connect-timeout <SECS>] [--timeout <SECS>]
        [--heartbeat-send <MS>] [--heartbeat-recv <MS>] [--config <FILE>]
courier --help | --version
```

| Flag | Meaning | Environment variable | Default | Allowed |
|---|---|---|---|---|
| `--host` | Address to listen on | `COURIER_HOST` | `127.0.0.1` | IP address or host name |
| `--port` | Port to listen on | `COURIER_PORT` | `61613` | 0 to 65535; 0 lets the system choose |
| `--max-connections` | Clients served at once | `COURIER_MAX_CONNECTIONS` | `1024` | 1 to 4096 |
| `--max-queued-bytes` | Most bytes of [queue messages](#memory) held | `COURIER_MAX_QUEUED_BYTES` | `67108864` | 1024 to 1099511627776 |
| `--prefetch` | Messages [in flight](#prefetch) per subscription | `COURIER_PREFETCH` | `1000` | 1 to 100000 |
| `--max-redeliveries` | `NACK`s a message survives before it is [dead-lettered](#dead-letters) | `COURIER_MAX_REDELIVERIES` | `5` | 0 to 1000 |
| `--max-subscriptions` | Subscriptions per connection | `COURIER_MAX_SUBSCRIPTIONS` | `100` | 1 to 10000 |
| `--max-headers` | Header lines per frame | `COURIER_MAX_HEADERS` | `64` | 8 to 1000 |
| `--max-header-line` | Longest command or header line, with its ending | `COURIER_MAX_HEADER_LINE` | `8192` | 128 to 65536 |
| `--max-body` | Longest body | `COURIER_MAX_BODY` | `1048576` | 0 to 134217728 |
| `--connect-timeout` | Seconds for the first frame to arrive | `COURIER_CONNECT_TIMEOUT` | `10` | 1 to 3600 |
| `--timeout` | Seconds for a started frame to arrive in full, and for each write | `COURIER_TIMEOUT` | `10` | 1 to 3600 |
| `--heartbeat-send` | Smallest [heart-beat](#heart-beats) gap the server offers to keep | `COURIER_HEARTBEAT_SEND` | `10000` | 0, or 100 to 3600000 ms |
| `--heartbeat-recv` | Heart-beat gap the server asks of clients | `COURIER_HEARTBEAT_RECV` | `10000` | 0, or 100 to 3600000 ms |
| `--config` | A TOML file | `COURIER_CONFIG` | none | a path |

**Login and passcode** have no flags, because other users of the machine can read your command line. They come from `COURIER_LOGIN` and `COURIER_PASSCODE`, or from the configuration file. Set both or neither. An empty environment variable counts as set and is an error.

`courier` writes nothing to standard output (except for `--help` and `--version`). Logs and errors go to standard error. `RUST_LOG` controls logging; without it, the level is `info`. A passcode is never logged.

## Configuration

`--config` (or `COURIER_CONFIG`) names a TOML file. No file is read unless one is named. A named file that cannot be read is an error.

```toml
# courier.toml
[server]
host = "127.0.0.1"
port = 61613
max_connections = 1024
connect_timeout = 10
timeout = 10
heartbeat_send = 10000
heartbeat_recv = 10000

[broker]
max_queued_bytes = 67108864
prefetch = 1000
max_redeliveries = 5
max_subscriptions = 100

[frame]
max_headers = 64
max_header_line = 8192
max_body = 1048576

[auth]
login = "worker"
passcode = "sesame"
```

All tables and keys are optional, except that `login` and `passcode` come together. An unknown table or key, a value of the wrong type, or a value outside the allowed range is an error.

For each setting, the first of these that is present wins: **flag, environment variable, configuration file, default**.

## Protocol

### Overview

There are two roles. The **server** (the broker) listens on TCP; 61613 is the port STOMP brokers commonly use, and needs no special rights. A **client** connects and **speaks first**, with `CONNECT`. The server answers `CONNECTED`, and then both sides may send at any time: the client sends commands, and the server sends messages whenever it has some.

A client that sends messages to a destination is a **producer**. A client that subscribes to a destination is a **consumer**. One connection may be both.

The session ends with `DISCONNECT`, or when either side closes the connection. When anything is wrong, the server sends `ERROR` and closes: **there are no errors that a session survives**.

### Message format

Everything on the wire is a **frame**:

```text
COMMAND
header1:value1
header2:value2

body^@
```

That is a command line, any number of header lines, one empty line, a body of zero or more bytes, and a NUL byte (written `^@` on this page, `\0` in `printf`).

```abnf
stream       = *EOL *( frame *EOL )
frame        = command EOL *( header EOL ) EOL body NUL
header       = header-name ":" header-value
header-name  = 1*hchar
header-value = *hchar
hchar        = <any UTF-8 character except NUL, CR, LF and ":">
               ; "\" starts an escape
body         = *OCTET
EOL          = [ CR ] LF
NUL          = %x00
```

- Command and header names are **case-sensitive**.
- Spaces are data. `id: 7` has the value ` 7`, with its space. Nothing is trimmed.
- The command and header lines must be UTF-8. The body may be any bytes.
- If a header appears more than once, **the first one counts** and the others are dropped.
- Only `SEND`, `MESSAGE` and `ERROR` may have a body.

### Header escaping

A header name or value cannot hold a CR, LF or colon as itself, so these are written as two characters:

| On the wire | Means |
|---|---|
| `\r` | carriage return |
| `\n` | line feed |
| `\c` | `:` |
| `\\` | `\` |

Any other character after `\`, or a `\` at the end of a name or value, makes the frame malformed. The server decodes escapes when it reads and encodes them when it writes.

**`CONNECT`, `STOMP` and `CONNECTED` are the exception**, for compatibility with STOMP 1.0: they use no escapes. A backslash in them is an ordinary character, and a header line is split at the **first** colon, so a value may contain colons.

In every other frame a second colon in a header line is malformed *(our choice; the grammar forbids it)*.

```text
C: SEND
C: destination:/queue/a
C: note:one\ctwo\nthree
C:
C: hi^@
```

The header `note` has the value `one:two`, LF, `three`.

### Framing

**Lines** end at LF. A CR just before it belongs to the ending. A CR anywhere else in a command or header line is malformed. The server ends its own lines with LF alone *(our choice)*.

**The body** ends in one of two ways:

- With a `content-length: N` header, the body is **exactly N bytes**, whatever they are, NULs included, and one NUL must follow. Any other byte there makes the frame malformed.
- Without it, the body ends at the **first NUL**.

`content-length` is digits only. Anything else is malformed.

**Between frames** there may be any number of EOLs; they are ignored (they are also the [heart-beat](#heart-beats)). `courier` sends no EOL after a frame's NUL, so every LF it sends between frames is a heart-beat *(our choice)*.

**Limits.** A command or header line, with its ending, is at most `max_header_line` bytes. A frame has at most `max_headers` header lines. A body is at most `max_body` bytes. A frame over a limit is refused with `frame too large` as soon as the server can tell: a line at `max_header_line` bytes without an LF; the header line after the last one allowed; a `content-length` above `max_body`; or byte `max_body` + 1 of a body with no NUL.

A frame may arrive in any number of reads, and one read may hold several frames. A client that closes in the middle of a frame gets no reply, and that frame has no effect.

### Commands and replies

| Client frame | Required headers | Optional headers | Body |
|---|---|---|---|
| `CONNECT`, `STOMP` | `accept-version`, `host` | `login`, `passcode`, `heart-beat` | no |
| `SEND` | `destination` | `transaction`, `content-length`, `content-type`, any others | yes |
| `SUBSCRIBE` | `destination`, `id` | `ack` | no |
| `UNSUBSCRIBE` | `id` | | no |
| `ACK`, `NACK` | `id` | `transaction` | no |
| `BEGIN`, `COMMIT`, `ABORT` | `transaction` | | no |
| `DISCONNECT` | | | no |

| Server frame | Headers | Body |
|---|---|---|
| `CONNECTED` | `version`, `heart-beat`, `session`, `server` | no |
| `MESSAGE` | `destination`, `message-id`, `subscription`, `content-length`, sometimes `ack`, `redelivered`, `original-destination`, and the sender's headers | yes |
| `RECEIPT` | `receipt-id` | no |
| `ERROR` | `message`, `content-type`, `content-length`, sometimes `receipt-id` or `version` | yes |

The order of headers in a frame does not matter. Every client frame except `CONNECT` and `STOMP` may also carry a `receipt` header. Headers that a command does not use are ignored, except on `SEND`, where they are part of the message.

The values of `id`, `transaction` and `receipt` are chosen by the client. `id` and `transaction` must not be empty.

#### `CONNECT`, `STOMP` and `CONNECTED`

The two client commands mean the same. The checks are made in this order:

1. `accept-version` is a comma-separated list of versions. If it is missing (which means a 1.0 client) or `1.2` is not in it, the server sends `ERROR` with the headers `message:unsupported version` and `version:1.2`.
2. `host` is present (`missing header`).
3. `heart-beat`, if present, is [well formed](#heart-beats) (`invalid header`).
4. If the server has a login and passcode, both `login` and `passcode` are present and equal to them (`authentication failed`). A server without them ignores these headers.

```text
C: CONNECT
C: accept-version:1.0,1.1,1.2
C: host:localhost
C:
C: ^@
S: CONNECTED
S: version:1.2
S: heart-beat:10000,10000
S: session:1
S: server:courier/0.1.0
S:
S: ^@
```

`session` is different for every connection; its form is yours. `server` is `courier/` and your version. A `receipt` header on `CONNECT` is ignored.

#### `RECEIPT`

A client frame with `receipt:X` is answered `receipt-id:X` **after the server has processed the frame**. The `RECEIPT` is written before any `MESSAGE` that the same frame causes to be sent on this connection *(our choice)*.

```text
C: SEND
C: destination:/topic/news
C: receipt:r1
C:
C: nobody is listening^@
S: RECEIPT
S: receipt-id:r1
S:
S: ^@
```

#### Destinations

A destination is `/queue/<name>` or `/topic/<name>`, where `<name>` is not empty and the whole string (after decoding escapes) is at most 256 bytes. `/queue/a/b` is a queue named `a/b`. Anything else is `invalid destination` *(our choice)*. There is no command to create one: a destination exists when it is used.

| | **Queue** | **Topic** |
|---|---|---|
| Who receives a message | exactly **one** subscriber | **every** subscriber at the time of the `SEND` |
| With no subscriber | kept until one arrives | thrown away |
| Unacknowledged when the subscription ends | goes back to the queue | thrown away |

#### `SEND` and `MESSAGE`

The server gives each accepted message the next number from one counter, starting at `1`: its `message-id`. All copies of a topic message share it. A message sent in a transaction gets its number when the transaction commits.

A `MESSAGE` has:

| Header | Value |
|---|---|
| `destination` | from the `SEND` |
| `message-id` | the number above |
| `subscription` | the `id` of the subscription receiving it |
| `content-length` | the body's length, **always**, even 0 |
| `ack` | only for `client` and `client-individual` subscriptions; see [Acknowledging](#acknowledging-ack-and-nack) |
| `redelivered` | `true`, only if this message has been delivered before |
| `original-destination` | only on [dead letters](#dead-letters) |

Then come **all other headers of the `SEND`**, `content-type` among them, escaped again as needed. These headers of the `SEND` are *not* copied: `receipt`, `transaction`, `content-length`, and any `message-id`, `subscription`, `ack`, `redelivered` or `original-destination` the sender wrote, which the server alone may set *(our choice)*. The body is copied byte for byte.

```text
C: SUBSCRIBE
C: id:sub-0
C: destination:/topic/news
C:
C: ^@
C: SEND
C: destination:/topic/news
C: content-type:text/plain
C: priority:high
C:
C: rain at noon^@
S: MESSAGE
S: destination:/topic/news
S: message-id:1
S: subscription:sub-0
S: content-length:12
S: content-type:text/plain
S: priority:high
S:
S: rain at noon^@
```

#### `SUBSCRIBE`

`ack` is `auto` (the default), `client` or `client-individual`; anything else is `invalid header`. An `id` already used by a subscription of this connection is `duplicate subscription`. A subscription beyond `max_subscriptions` is `too many subscriptions`. Two connections may use the same `id`, and one connection may subscribe to the same destination twice.

Subscribing to a queue that holds messages delivers them at once, oldest first.

```text
C: SEND
C: destination:/queue/jobs
C:
C: first^@
C: SEND
C: destination:/queue/jobs
C:
C: second^@
C: SUBSCRIBE
C: id:w
C: destination:/queue/jobs
C:
C: ^@
S: MESSAGE
S: destination:/queue/jobs
S: message-id:1
S: subscription:w
S: content-length:5
S:
S: first^@
S: MESSAGE
S: destination:/queue/jobs
S: message-id:2
S: subscription:w
S: content-length:6
S:
S: second^@
```

#### Sharing a queue

A queue hands its messages out in turn. Its subscriptions stand in a line: a new one joins at the back. The **oldest waiting message** (lowest `message-id`) goes to the first subscription in the line that has [room](#prefetch), and that subscription moves to the back. If nobody has room, the message waits.

With subscriptions A then B and four messages sent afterwards, A receives 1 and 3, and B receives 2 and 4.

#### `UNSUBSCRIBE`

Ends the subscription with that `id` on this connection (`unknown subscription` if there is none). Messages it had not acknowledged go back to their queue. No `MESSAGE` for it follows the `RECEIPT`.

```text
C: UNSUBSCRIBE
C: id:sub-0
C: receipt:gone
C:
C: ^@
S: RECEIPT
S: receipt-id:gone
S:
S: ^@
```

#### Acknowledging: `ACK` and `NACK`

A subscription's `ack` mode says when a message counts as consumed:

| Mode | Consumed | `ACK`/`NACK` covers |
|---|---|---|
| `auto` | when the server sends it. It can be lost | nothing; there is no `ack` header |
| `client` | when acknowledged | that message **and every earlier unacknowledged one of the same subscription** |
| `client-individual` | when acknowledged | that message only |

"Earlier" means delivered earlier, not a lower number.

The `ack` header of a `MESSAGE` names that **delivery**. It comes from a second counter, starting at `1`, which goes up for every `MESSAGE` sent to a `client` or `client-individual` subscription *(our choice; a client must treat it as an opaque string)*. A message delivered again has the same `message-id` and a new `ack`.

`ACK` and `NACK` name it in their `id` header. An `id` that is not an unacknowledged delivery of **this connection** is `unknown ack id`: never sent, already acknowledged, another connection's, or its subscription has ended.

- `ACK` consumes the message: the server forgets it.
- `NACK` of a **queue** message puts it back in its queue, where its number decides its place, so it is normally next to be delivered. It will carry `redelivered:true`.
- `NACK` of a **topic** message forgets it.

```text
C: SUBSCRIBE
C: id:w
C: destination:/queue/jobs
C: ack:client-individual
C:
C: ^@
C: SEND
C: destination:/queue/jobs
C:
C: resize^@
S: MESSAGE
S: destination:/queue/jobs
S: message-id:1
S: subscription:w
S: ack:1
S: content-length:6
S:
S: resize^@
C: NACK
C: id:1
C:
C: ^@
S: MESSAGE
S: destination:/queue/jobs
S: message-id:1
S: subscription:w
S: ack:2
S: redelivered:true
S: content-length:6
S:
S: resize^@
C: ACK
C: id:2
C: receipt:done
C:
C: ^@
S: RECEIPT
S: receipt-id:done
S:
S: ^@
```

When a subscription ends, for any reason, including a lost connection, its unacknowledged **queue** messages go back to their queue and are delivered to others, with `redelivered:true`. This is how a job survives a crashed worker.

#### Dead letters

A message that nobody can process must not go round forever. The server counts the `NACK`s each queue message receives. When the count becomes **greater than** `max_redeliveries`, the message moves to the queue `/queue/dead-letter` instead *(our choice)*:

- `destination` becomes `/queue/dead-letter`,
- `original-destination` says where it was,
- `message-id` and `redelivered:true` stay,
- the count starts again from 0.

A message that passes the limit **in `/queue/dead-letter` itself** is thrown away. Only `NACK` counts; a lost connection does not. A `NACK` in `client` mode counts once for each message it covers.

#### Prefetch

A subscription has at most `prefetch` messages **in flight** *(our choice)*:

- in `client` and `client-individual` mode: delivered and not yet acknowledged;
- in `auto` mode: queued for this connection and not yet written to it.

A queue keeps a message until some subscription has room. A topic cannot wait: a subscription with no room **misses** that topic message, and the others still get it.

#### Transactions: `BEGIN`, `COMMIT`, `ABORT`

`BEGIN` opens a transaction named by the client, for this connection only. A `SEND`, `ACK` or `NACK` with that name in its `transaction` header is **held back**. `COMMIT` carries out everything held, in order, as **one step**: no other client sees part of it. `ABORT` throws it all away. Either one ends the transaction, and the name can be used again.

- `BEGIN` with a name already open is `duplicate transaction`. More than 10 open transactions on a connection is `invalid header` *(our choice)*.
- A name that is not open, in `SEND`, `ACK`, `NACK`, `COMMIT` or `ABORT`, is `unknown transaction`.
- A held frame is checked **when it arrives**: its destination, or its `ack` id. A held `ACK` leaves the message unacknowledged (and in flight) until the commit. If at commit time an id is no longer unacknowledged, it is skipped.
- A connection's open transactions hold at most 1000 frames, and held messages of at most 8388608 bytes in total [size](#memory) (`transaction too large`) *(our choice)*.
- Closing the connection, or `DISCONNECT`, aborts all open transactions.

```text
C: BEGIN
C: transaction:t1
C:
C: ^@
C: SEND
C: destination:/queue/a
C: transaction:t1
C: receipt:held
C:
C: one^@
S: RECEIPT
S: receipt-id:held
S:
S: ^@
C: COMMIT
C: transaction:t1
C: receipt:done
C:
C: ^@
S: RECEIPT
S: receipt-id:done
S:
S: ^@
```

The `RECEIPT` of a held frame means only that it was accepted.

#### `DISCONNECT`

The polite ending. The server ends the connection's subscriptions and transactions, sends the `RECEIPT` if one was asked for, and closes. A client should send `DISCONNECT` with a `receipt` and wait for it: then it knows everything before it was processed. Anything sent after `DISCONNECT` is ignored.

```text
C: DISCONNECT
C: receipt:bye
C:
C: ^@
S: RECEIPT
S: receipt-id:bye
S:
S: ^@
(the server closes)
```

#### `ERROR`

```text
S: ERROR
S: message:unknown subscription
S: content-type:text/plain
S: content-length:0
S:
S: ^@
(the server closes)
```

`message` is one of the values in [Errors](#errors), exactly. `content-type` is `text/plain`. The body is free text for a human and may be empty. If the frame that caused the error had a readable `receipt` header, the `ERROR` has the matching `receipt-id`.

To close, the server stops writing (a TCP half-close), then reads and throws away whatever still arrives until the client closes, for at most 2 seconds. Closing at once while input is unread can destroy the `ERROR` before the client reads it.

### Memory

The **size** of a message is

```text
length of destination + length of body + lengths of the names and values of the copied headers + 64
```

measured after decoding escapes, where 64 stands for bookkeeping *(our choice)*. The server holds at most `max_queued_bytes` of **queue** messages, counting those waiting and those delivered but not acknowledged. A message is released when it is acknowledged, thrown away, or delivered to an `auto` subscription. A `SEND` to a queue that does not fit is `queue full`, even if a consumer is waiting. A `COMMIT` checks all its queue messages together, before doing anything: if they do not fit into the room free at that moment, it is `queue full` and nothing happens. Topic messages are not counted.

While many replies of its own are waiting to be written to a client, the server stops reading from that client. A client that reads nothing therefore cannot make the server hold an unlimited number of replies.

### Heart-beats

A quiet connection and a dead one look the same. A **heart-beat** is a single EOL sent to show that the sender is still there.

Each side says in `heart-beat:<cx>,<cy>` (client) and `heart-beat:<sx>,<sy>` (server) two numbers of milliseconds: what it **can send** at least this often, and what it **would like to receive**. 0 means "cannot" or "do not want". Each number is digits only, at most 3600000; there is exactly one comma. A missing header means `0,0`. The server's `sx` is `heartbeat_send` and its `sy` is `heartbeat_recv`, whatever the client said.

| Direction | Heart-beats happen if | Interval |
|---|---|---|
| server to client | `sx` and `cy` are not 0 | the larger of `sx` and `cy` |
| client to server | `cx` and `sy` are not 0 | the larger of `cx` and `sy` |

- When the server has sent nothing for one interval, it sends one LF. A heart-beat never appears inside a frame.
- If the client is expected to send and **no byte at all** arrives for **twice** the interval *(our choice of margin)*, the server sends `ERROR` with `heart-beat timeout` and closes. The subscriptions end, so unacknowledged jobs go to someone else.

```text
C: CONNECT
C: accept-version:1.2
C: host:localhost
C: heart-beat:0,5000
C:
C: ^@
S: CONNECTED
S: version:1.2
S: heart-beat:10000,10000
S: session:2
S: server:courier/0.1.0
S:
S: ^@
S: \n                      (10 seconds later, and every 10 seconds)
```

The client cannot send, so the server expects nothing. The client would like a beat every 5000 ms, but the server only promises 10000.

### States

| State | Frame received | Result |
|---|---|---|
| **new** | `CONNECT` or `STOMP`, accepted | `CONNECTED`, then **connected** |
| | any other frame | `ERROR` (`not connected`, or `unknown command`) |
| **connected** | `CONNECT` or `STOMP` | `ERROR` (`already connected`) |
| | `DISCONNECT` | `RECEIPT` if asked, **closing** |
| | any other client command | carried out |
| | anything else | `ERROR` (`unknown command`) |
| **closing** | anything | ignored |

### Timing

- **First frame.** A connection has `connect_timeout` seconds to deliver a complete first frame, or gets `ERROR` `connect timeout`.
- **Unfinished frame.** Once connected, a frame must be complete within `timeout` seconds of its first byte, or the server sends `frame timeout`. Sending a byte now and then does not extend the time.
- **Idle.** Between frames a connected client may stay silent for ever, unless [heart-beats](#heart-beats) were agreed.
- **Slow reader.** If a write makes no progress for `timeout` seconds, the server closes.
- **Connection limit.** Past `max_connections`, a new connection is sent `ERROR` `too many connections` and closed.
- One slow client never delays another.
- Frames from one connection are processed in the order sent. Messages sent to one queue by one connection are delivered oldest first.

### Errors

| `message` | When |
|---|---|
| `malformed frame` | a header line without `:` or with an empty name, a second `:`, a bad escape, a stray CR, bytes that are not UTF-8 or are NUL in a command or header line, a bad `content-length`, no NUL after the announced body, a body where none is allowed |
| `unknown command` | a command line that is not a client command (the empty line is not one: it is skipped) |
| `frame too large` | a [framing limit](#framing) |
| `not connected` | a client command before `CONNECT` |
| `already connected` | a second `CONNECT` or `STOMP` |
| `unsupported version` | `1.2` not offered |
| `authentication failed` | wrong or missing login or passcode |
| `missing header` | a required header is absent |
| `invalid header` | a bad `ack` or `heart-beat` value, an empty `id` or `transaction`, too many transactions |
| `invalid destination` | see [Destinations](#destinations) |
| `duplicate subscription` | the `id` is in use |
| `unknown subscription` | `UNSUBSCRIBE` of a missing `id` |
| `too many subscriptions` | over `max_subscriptions` |
| `unknown ack id` | see [Acknowledging](#acknowledging-ack-and-nack) |
| `duplicate transaction`, `unknown transaction`, `transaction too large` | see [Transactions](#transactions-begin-commit-abort) |
| `queue full` | see [Memory](#memory) |
| `connect timeout`, `frame timeout`, `heart-beat timeout` | see [Timing](#timing) and [Heart-beats](#heart-beats) |
| `too many connections` | the connection limit |
| `server shutting down` | Ctrl-C |

Every `ERROR` closes the connection. A frame that causes an `ERROR` changes nothing.

The server reads a whole frame before judging it, except for the framing limits and faults it can see earlier. Then it checks: the command is known, the state allows it, required headers are present, their values are valid, and last the things that depend on what the server holds.

### Example session

A complete session against a freshly started server, from connect to close. Every `C:`/`S:` line ends with LF; `^@` is NUL.

```text
(connect)
C: CONNECT
C: accept-version:1.2
C: host:localhost
C:
C: ^@
S: CONNECTED
S: version:1.2
S: heart-beat:10000,10000
S: session:1
S: server:courier/0.1.0
S:
S: ^@
C: SUBSCRIBE
C: id:0
C: destination:/queue/orders
C: ack:client
C: receipt:s
C:
C: ^@
S: RECEIPT
S: receipt-id:s
S:
S: ^@
C: SEND
C: destination:/queue/orders
C: content-type:text/plain
C:
C: two teas^@
S: MESSAGE
S: destination:/queue/orders
S: message-id:1
S: subscription:0
S: ack:1
S: content-length:8
S: content-type:text/plain
S:
S: two teas^@
C: ACK
C: id:1
C:
C: ^@
C: DISCONNECT
C: receipt:bye
C:
C: ^@
S: RECEIPT
S: receipt-id:bye
S:
S: ^@
(the server closes)
```

### A frame byte by byte

A `SEND` with CR LF line endings and a binary body of 4 bytes: `a`, NUL, LF, `0xFF`.

```text
offset  bytes                                            meaning
00      53 45 4e 44 0d 0a                                "SEND" CR LF
06      64 65 73 74 69 6e 61 74 69 6f 6e 3a 2f 71 75     "destination:/queue/a" CR LF
        65 75 65 2f 61 0d 0a
1c      63 6f 6e 74 65 6e 74 2d 6c 65 6e 67 74 68 3a     "content-length:4" CR LF
        34 0d 0a
2e      0d 0a                                            empty line: end of headers
30      61 00 0a ff                                      body, 4 bytes, the NUL is data
34      00                                               end of frame
```

The same message as `courier` delivers it to subscription `0`, as the first message:

```text
offset  bytes                                            meaning
00      4d 45 53 53 41 47 45 0a                          "MESSAGE" LF
08      64 65 73 74 69 6e 61 74 69 6f 6e 3a 2f 71 75     "destination:/queue/a" LF
        65 75 65 2f 61 0a
1d      6d 65 73 73 61 67 65 2d 69 64 3a 31 0a           "message-id:1" LF
2a      73 75 62 73 63 72 69 70 74 69 6f 6e 3a 30 0a     "subscription:0" LF
39      63 6f 6e 74 65 6e 74 2d 6c 65 6e 67 74 68 3a     "content-length:4" LF
        34 0a
4a      0a                                               empty line
4b      61 00 0a ff                                      body
4f      00                                               end of frame
```

### Error and edge-case examples

A command before `CONNECT`:

```text
C: SEND
C: destination:/queue/a
C: receipt:x
C:
C: hi^@
S: ERROR
S: message:not connected
S: receipt-id:x
S: content-type:text/plain
S: content-length:0
S:
S: ^@
(the server closes)
```

A version the server does not have:

```text
C: CONNECT
C: accept-version:1.0,1.1
C: host:localhost
C:
C: ^@
S: ERROR
S: message:unsupported version
S: version:1.2
S: content-type:text/plain
S: content-length:0
S:
S: ^@
(the server closes)
```

The other faults have the same shape, with their `message`. For example, each of these frames, sent after `CONNECT`. Here `\n` stands for a line feed and `^@` for NUL; the backslash in `a\tb` is sent as it is, followed by a `t`:

```text
C: HELLO\n\n^@                                                   unknown command
C: SEND\ndestination:/queue/a\nbad line\n\n^@                    malformed frame
C: SEND\ndestination:/queue/a\nk:a\tb\n\n^@                      malformed frame
C: SEND\n\n^@                                                    missing header
C: SEND\ndestination:/elsewhere\n\n^@                            invalid destination
C: SEND\ndestination:/queue/a\ncontent-length:2\n\nabc^@         malformed frame
C: SEND\ndestination:/queue/a\ncontent-length:99999999\n\n       frame too large
C: ACK\nid:7\n\n^@                                               unknown ack id
C: COMMIT\ntransaction:t9\n\n^@                                  unknown transaction
```

**Truncated.** A client that sends `SEND\ndestination:/queue/a\n\nhal` and closes gets nothing back, and no message exists. If it stays connected instead, it gets `frame timeout`.

**Split delivery.** These four pieces, sent with pauses between them, are one frame:

```text
C: SE
C: ND\ndestination:/queue/a\nrece
C: ipt:r\n\nhel
C: lo^@
S: RECEIPT\nreceipt-id:r\n\n^@
```

**Several frames in one read**, with stray EOLs between them:

```text
C: SEND\ndestination:/topic/t\nreceipt:1\n\n^@\r\n\nSEND\ndestination:/topic/t\nreceipt:2\n\n^@
S: RECEIPT\nreceipt-id:1\n\n^@RECEIPT\nreceipt-id:2\n\n^@
```

## Behavior

- **R1.** `--help` and `--version` work and exit with status 0.
- **R2.** Once listening, `courier` logs `listening on HOST:PORT` with the address it bound. A port it cannot bind is reported with the address, and the exit status is 1.
- **R3.** `CONNECT` and `STOMP` are answered as in [`CONNECT`](#connect-stomp-and-connected), including version negotiation.
- **R4.** Frames are read as in [Message format](#message-format) and [Framing](#framing): both line endings, both ways of ending a body, split and combined delivery.
- **R5.** Headers are escaped and unescaped as in [Header escaping](#header-escaping).
- **R6.** Receipts, `DISCONNECT` and `ERROR` behave as described, and every error closes the connection.
- **R7.** A topic delivers each message to every subscriber, at the same time as other clients are served.
- **R8.** `SUBSCRIBE` and `UNSUBSCRIBE` behave as described.
- **R9.** A queue keeps messages until consumed, delivers oldest first, and shares them in turn.
- **R10.** `MESSAGE` carries the headers and body as in [`SEND` and `MESSAGE`](#send-and-message).
- **R11.** `client-individual` acknowledgment and redelivery behave as described.
- **R12.** `client` mode is cumulative, and `NACK` returns or discards messages.
- **R13.** [Dead letters](#dead-letters) work as described.
- **R14.** [Prefetch](#prefetch) limits messages in flight.
- **R15.** Transactions behave as in [Transactions](#transactions-begin-commit-abort).
- **R16.** The framing limits, the [memory](#memory) limit, the subscription limit and the connection limit are enforced.
- **R17.** [Heart-beats](#heart-beats) are negotiated, sent and checked.
- **R18.** The [timeouts](#timing) apply, and a slow consumer delays nobody else.
- **R19.** Login and passcode are checked when configured.
- **R20.** Settings follow the precedence and validation in [Configuration](#configuration).
- **R21.** On Ctrl-C (SIGINT) `courier` stops accepting, finishes the frames it has already read, writes what is queued for each client, sends `ERROR` `server shutting down`, and exits with status 0. A client that does not read cannot hold up the exit for longer than `timeout`.

## Limits and timeouts

| Limit | Value |
|---|---|
| Command or header line, with its ending | `max_header_line`, default 8192 bytes |
| Header lines per frame | `max_headers`, default 64 |
| Body | `max_body`, default 1 MiB |
| Destination | 256 bytes |
| Queue messages held | `max_queued_bytes`, default 64 MiB |
| In flight per subscription | `prefetch`, default 1000 |
| Subscriptions per connection | `max_subscriptions`, default 100 |
| Open transactions, held frames, held bytes per connection | 10, 1000, 8 MiB |
| Client connections | `max_connections`, default 1024 |
| First frame | `connect_timeout`, default 10 s |
| Unfinished frame, stalled write | `timeout`, default 10 s |
| Lingering after the last frame | 2 s |

## Errors and exit codes

| Status | Meaning | Examples |
|---|---|---|
| 0 | Success | stopped on Ctrl-C |
| 1 | The system refused | cannot bind the address |
| 2 | Something is wrong with what you gave the program | unknown flag, value out of range, bad configuration |

Error messages go to standard error, say what was being attempted, and never include a Rust panic.

## Acceptance criteria

- `cargo run -p draugr-harness -- 38 --bin <path to courier>` passes every stage.
- The sessions on this page, typed with `printf` into `nc`, get the replies shown.
- Unit tests cover frame parsing and writing, escaping, and every delivery rule of the broker (turns, acknowledgment, redelivery, dead letters, prefetch, transactions, size), without any sockets or sleeping.
- Integration tests run the server on a port chosen by the system.
- No network write happens while the broker's state is locked.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
- No `unwrap`, `expect` or panic is reachable from input or I/O.
