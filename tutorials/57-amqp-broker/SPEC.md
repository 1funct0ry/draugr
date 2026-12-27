# 57. AMQP broker: specification

## Scope

You build `warren`, a **message broker** that speaks [AMQP 0-9-1](https://www.rabbitmq.com/resources/specs/amqp0-9-1.pdf), the protocol RabbitMQ made popular. Programs that produce messages hand them to an **exchange**, the exchange **routes** copies into **queues** according to **bindings**, and programs that consume messages take them from the queues. Existing AMQP client libraries can talk to `warren` unchanged.

This page teaches everything you need. The official references are the [specification PDF](https://www.rabbitmq.com/resources/specs/amqp0-9-1.pdf) (section numbers below, such as §4.2.3, are its own), the [method definitions in XML](https://www.rabbitmq.com/resources/specs/amqp0-9-1.xml) and RabbitMQ's [errata](https://www.rabbitmq.com/amqp-0-9-1-errata). Real brokers and libraries follow the errata where it disagrees with the PDF, and so does `warren`.

**Implemented:**

| Class | Methods |
|---|---|
| connection (10) | start, start-ok, tune, tune-ok, open, open-ok, close, close-ok |
| channel (20) | open, open-ok, close, close-ok |
| exchange (40) | declare, delete, and their `-ok` replies |
| queue (50) | declare, bind, unbind, purge, delete, and their `-ok` replies |
| basic (60) | qos, consume, cancel, publish, return, deliver, get, get-ok, get-empty, ack, reject, recover, and their `-ok` replies |

Exchange types `direct`, `fanout` and `topic`; heart-beats; `PLAIN` login; one virtual host, `/`.

**Left out:**

- The `headers` exchange type (§3.1.3.4).
- Transactions (the `tx` class), `channel.flow`, `connection.secure`, `basic.recover-async`.
- RabbitMQ extensions: `basic.nack`, publisher confirms, exchange-to-exchange bindings, dead-letter exchanges, expiry, priorities.
- **Saving anything to disk.** `durable` and `delivery-mode` are accepted, and everything is lost when `warren` stops.
- TLS.

A client that uses a method that is left out gets `NOT_IMPLEMENTED`. Where `warren` chooses something the specification leaves open, or differs from it, the rule is marked *(our choice)*.

> The `PLAIN` mechanism sends the password in clear text, and the default account is `guest`/`guest`, which every client library tries first. Keep `warren` on `127.0.0.1`.

## Command line

```text
warren [--host <HOST>] [--port <PORT>] [--config <FILE>]
       [--max-connections <N>] [--channel-max <N>] [--frame-max <BYTES>]
       [--heartbeat <SECS>] [--max-body <BYTES>] [--max-queued-bytes <BYTES>]
       [--max-queues <N>] [--max-exchanges <N>] [--max-bindings <N>]
       [--max-consumers <N>] [--handshake-timeout <SECS>] [--timeout <SECS>]
warren --help | --version
```

| Flag | Meaning | Environment variable | Default | Allowed |
|---|---|---|---|---|
| `--host` | Address to listen on | `WARREN_HOST` | `127.0.0.1` | IP address or host name |
| `--port` | Port to listen on | `WARREN_PORT` | `5672` | 0 to 65535; 0 lets the system choose |
| `--max-connections` | Clients served at once | `WARREN_MAX_CONNECTIONS` | `1024` | 1 to 4096 |
| `--channel-max` | Highest channel number offered | `WARREN_CHANNEL_MAX` | `2047` | 1 to 65535 |
| `--frame-max` | Largest frame offered, in bytes | `WARREN_FRAME_MAX` | `131072` | 4096 to 1048576 |
| `--heartbeat` | Heart-beat interval offered, in seconds | `WARREN_HEARTBEAT` | `60` | 0 to 3600; 0 offers none |
| `--max-body` | Longest message body | `WARREN_MAX_BODY` | `16777216` | 0 to 134217728 |
| `--max-queued-bytes` | Most bytes of [messages held](#memory) | `WARREN_MAX_QUEUED_BYTES` | `268435456` | 1024 to 1099511627776 |
| `--max-queues` | Queues that may exist | `WARREN_MAX_QUEUES` | `1024` | 1 to 100000 |
| `--max-exchanges` | Exchanges that may exist, the four built-in ones included | `WARREN_MAX_EXCHANGES` | `1024` | 4 to 100000 |
| `--max-bindings` | Bindings that may exist | `WARREN_MAX_BINDINGS` | `8192` | 1 to 1000000 |
| `--max-consumers` | Consumers per connection | `WARREN_MAX_CONSUMERS` | `1024` | 1 to 100000 |
| `--handshake-timeout` | Seconds from connecting to `connection.open-ok` | `WARREN_HANDSHAKE_TIMEOUT` | `10` | 1 to 3600 |
| `--timeout` | Seconds for a started frame to arrive in full, and for each write | `WARREN_TIMEOUT` | `10` | 1 to 3600 |
| `--config` | A TOML file | `WARREN_CONFIG` | none | a path |

**The user name and password** have no flags, because other users of the machine can read your command line. They come from `WARREN_USER` and `WARREN_PASSWORD`, or from the configuration file, and default to `guest` and `guest`. Neither may be empty. If `warren` listens on an address that is not a loopback address while the password is still `guest`, it logs a warning.

`warren` writes nothing to standard output (except for `--help` and `--version`). Logs and errors go to standard error. `RUST_LOG` controls logging; without it, the level is `info`. A password is never logged.

## Configuration

`--config` (or `WARREN_CONFIG`) names a TOML file. No file is read unless one is named. A named file that cannot be read is an error.

```toml
# warren.toml
[server]
host = "127.0.0.1"
port = 5672
max_connections = 1024
handshake_timeout = 10
timeout = 10

[protocol]
channel_max = 2047
frame_max = 131072
heartbeat = 60

[broker]
max_body = 16777216
max_queued_bytes = 268435456
max_queues = 1024
max_exchanges = 1024
max_bindings = 8192
max_consumers = 1024

[auth]
user = "worker"
password = "sesame"
```

All tables and keys are optional. An unknown table or key, a value of the wrong type, or a value outside the allowed range is an error.

For each setting, the first of these that is present wins: **flag, environment variable, configuration file, default**.

## Protocol

### Overview

There are two roles. The **server** (the broker) listens on TCP; 5672 is the [assigned port](https://www.iana.org/assignments/service-names-port-numbers/service-names-port-numbers.xhtml?search=amqp) and needs no special rights. A **client** connects and **speaks first**, with an 8-byte protocol header. Everything after it, in both directions, is **frames**.

One TCP connection carries many independent **channels**, numbered from 1. A channel is a lightweight session: it has its own consumers, delivery tags and errors. Channel 0 is the connection itself. A client typically uses one channel per thread of work.

A session goes like this:

```text
client                                      server
  | --- "AMQP" 0 0 9 1 ----------------------> |
  | <------------------------ connection.start |
  | connection.start-ok ---------------------> |
  | <------------------------- connection.tune |
  | connection.tune-ok ----------------------> |
  | connection.open -------------------------> |
  | <---------------------- connection.open-ok |
  | channel.open (channel 1) ----------------> |
  | <------------------------- channel.open-ok |
  |        ... declare, publish, consume ...   |
  | connection.close ------------------------> |
  | <--------------------- connection.close-ok |
  |                (TCP closes)                |
```

### The protocol header

The client's first 8 bytes are `"AMQP"`, a zero, and the version 0, 9, 1:

```text
41 4d 51 50 00 00 09 01
```

If the first 8 bytes are anything else, the server **writes this same header** (the version it does speak) and closes. No frame is sent (§4.2.2).

### Frames

Every frame has a 7-byte header, a payload and one end byte (§4.2.3). All integers on this page are unsigned and **big-endian** unless a field type says otherwise.

```text
 0      1         3               7                    7+size
+------+---------+---------------+-------------------+------+
| type | channel |     size      |      payload      | 0xCE |
+------+---------+---------------+-------------------+------+
```

| Offset | Size | Field | Values |
|---|---|---|---|
| 0 | 1 | type | 1 method, 2 content header, 3 content body, 8 heart-beat |
| 1 | 2 | channel | 0 for the connection and heart-beats, else 1 to the negotiated `channel-max` |
| 3 | 4 | size | length of the payload, **not** counting the header or the end byte |
| 7 | size | payload | depends on the type |
| 7+size | 1 | frame end | always `0xCE` |

(The PDF's text says type 4 for heart-beats. Its grammar, the XML and every implementation use **8**.)

### Framing

`size` says where the frame ends. The end byte is a check: if it is not `0xCE`, or if the type is not 1, 2, 3 or 8, the two sides no longer agree on where frames are. The server **closes the connection without sending anything** (§4.2.3).

The **total** frame, `size + 8`, may not exceed `frame-max`. Before `connection.tune-ok`, the limit is 4096 (`frame-min-size`); after it, the negotiated value. A larger one is `FRAME_ERROR`, sent as soon as the 7-byte header has been read, without reading the payload *(see [Closing after an error](#closing-after-an-error))*.

A frame may arrive in any number of reads, and one read may hold several frames. A client that closes the socket in the middle of a frame gets no reply, and that frame has no effect.

### Field types

Method arguments use these types:

| Name | On the wire |
|---|---|
| octet | 1 byte |
| short | 2 bytes |
| long | 4 bytes |
| longlong | 8 bytes |
| shortstr | 1-byte length, then that many bytes. In `warren`, names, keys and tags must be valid UTF-8 |
| longstr | 4-byte length, then that many bytes, any values |
| table | 4-byte length, then that many bytes of name/value pairs |
| bit | consecutive bit arguments share one octet, **first argument in the lowest bit** (§4.2.5.2) |

A **table** is a list of pairs: a shortstr name, a one-byte type tag, and a value. The 4-byte length counts bytes, not pairs. These are the tags that real clients send (errata 3 and 4; they differ from the PDF's grammar):

| Tag | Value | Bytes after the tag |
|---|---|---|
| `t` | boolean | 1 |
| `b`, `B` | signed, unsigned 8-bit | 1 |
| `s`, `u` | signed, unsigned 16-bit | 2 |
| `I`, `i` | signed, unsigned 32-bit | 4 |
| `l` | signed 64-bit | 8 |
| `f`, `d` | 32-bit, 64-bit float | 4, 8 |
| `D` | decimal: 1 byte of scale, then a 4-byte integer | 5 |
| `T` | timestamp | 8 |
| `S`, `x` | long string, byte array | 4-byte length, then the bytes |
| `A` | array: 4-byte length in bytes, then values, each with its tag | 4 + length |
| `F` | nested table | as above |
| `V` | no value | 0 |

`warren` reads the tables it receives (`client-properties`, `arguments`) to check that they are well formed, and then ignores their contents. A table is malformed if it has an unknown tag, a length that runs past its container, or tables and arrays nested more than **16** deep.

### Method frames

The payload of a method frame is a 2-byte class id, a 2-byte method id, and the arguments in order, with no padding and nothing after the last. Too few or too many bytes for the arguments is `SYNTAX_ERROR`.

This is `queue.declare` on channel 1 for a queue called `jobs`, with `durable` set:

```text
01                     type: method
00 01                  channel 1
00 00 00 10            payload size: 16
  00 32                class 50 (queue)
  00 0a                method 10 (declare)
  00 00                reserved, short
  04 6a 6f 62 73       queue: shortstr, 4 bytes "jobs"
  02                   bits: passive=0 durable=1 exclusive=0 auto-delete=0 no-wait=0
  00 00 00 00          arguments: an empty table
ce                     frame end
```

### Content: messages

`basic.publish`, `basic.return`, `basic.deliver` and `basic.get-ok` are followed **on the same channel** by the message: one **content header** frame, then as many **body** frames as needed (§4.2.6).

The header frame's payload:

| Offset | Size | Field | Values |
|---|---|---|---|
| 0 | 2 | class id | 60 |
| 2 | 2 | weight | 0 |
| 4 | 8 | body size | total bytes of all body frames |
| 12 | 2 | property flags | which properties follow |
| 14 | | property values | in flag order |

The flags are read from the high bit down. Bit 15 is `content-type` (shortstr), 14 `content-encoding` (shortstr), 13 `headers` (table), 12 `delivery-mode` (octet), 11 `priority` (octet), 10 `correlation-id`, 9 `reply-to`, 8 `expiration`, 7 `message-id` (all shortstr), 6 `timestamp` (timestamp), 5 `type`, 4 `user-id`, 3 `app-id`, 2 `reserved` (shortstr). Bit 0 would mean that another flags word follows; `warren` does not check for it.

`warren` does **not** interpret properties. It keeps everything from offset 12 to the end of the payload as bytes and sends exactly those bytes with the message later.

A header frame for the 5-byte body `hello` with `content-type: text/plain`, then the body:

```text
header frame
  02 00 01 00 00 00 19 00 3c 00 00 00 00 00 00 00
  00 00 05 80 00 0a 74 65 78 74 2f 70 6c 61 69 6e
  ce
body frame
  03 00 01 00 00 00 05 68 65 6c 6c 6f ce
```

A body of size 0 has **no** body frames: the message is complete with the header. A longer body is split into several frames. The server splits bodies so that no frame it sends is larger than the **receiving** connection's `frame-max`: each body frame holds at most `frame-max − 8` bytes, filling each frame but the last. Header and method frames are never split.

While a message is being received on a channel, the only frames allowed **on that channel** are its header, then its body. Frames on **other** channels may be mixed in; keeping them apart is what channels are for.

Content errors are connection errors:

| What arrives | Reply |
|---|---|
| a method frame, or a header frame where a body is due, or a body frame where a header is due, on a channel with a message in progress | `UNEXPECTED_FRAME` |
| a header or body frame on a channel with no `basic.publish` before it | `UNEXPECTED_FRAME` |
| a header frame whose class is not 60, or whose weight is not 0 | `FRAME_ERROR` |
| a header frame shorter than 14 bytes | `SYNTAX_ERROR` |
| body frames holding more than the announced size | `UNEXPECTED_FRAME` |
| a content frame on channel 0 | `CHANNEL_ERROR` |

A header announcing a body larger than `max-body` is a **channel** error, `CONTENT_TOO_LARGE` (60, 40).

### Errors: closing a channel or the connection

AMQP has no "error" reply. The server says why, and closes the thing that failed (§4.8).

- A **channel error** closes one channel: the server sends `channel.close` on it. The connection and the other channels carry on.
- A **connection error** closes everything: the server sends `connection.close` on channel 0.

Both carry `reply-code` (short), `reply-text` (shortstr), then the `class-id` and `method-id` (shorts) of the method that caused the error, or 0 and 0 when no method did (frame errors, a shutdown, content errors). `reply-text` is exactly the name below *(our choice)*; put the details in your log.

| Code | `reply-text` | Kind |
|---|---|---|
| 311 | `CONTENT_TOO_LARGE` | channel |
| 320 | `CONNECTION_FORCED` | connection |
| 402 | `INVALID_PATH` | connection |
| 403 | `ACCESS_REFUSED` | channel (connection during login) |
| 404 | `NOT_FOUND` | channel |
| 405 | `RESOURCE_LOCKED` | channel |
| 406 | `PRECONDITION_FAILED` | channel |
| 501 | `FRAME_ERROR` | connection |
| 502 | `SYNTAX_ERROR` | connection |
| 503 | `COMMAND_INVALID` | connection |
| 504 | `CHANNEL_ERROR` | connection |
| 505 | `UNEXPECTED_FRAME` | connection |
| 506 | `RESOURCE_ERROR` | connection |
| 530 | `NOT_ALLOWED` | connection |
| 540 | `NOT_IMPLEMENTED` | connection |

`312 NO_ROUTE` appears only in `basic.return`. Success is `200`, used by clients when they close normally.

A method that causes an error changes nothing. No `-ok` reply is sent for it, even if `no-wait` was set, in which case the error is still reported.

#### Closing after an error

After sending `channel.close`, the server **discards every frame on that channel** except `channel.close-ok`, which frees the number, and `channel.close`, which it answers with `channel.close-ok` (also freeing it). After sending `connection.close` it discards everything except `connection.close-ok` (then closes the socket) and `connection.close` (answers `close-ok`, then closes). If neither arrives within `timeout` seconds, it closes anyway.

After a `FRAME_ERROR` for an oversized frame, the stream cannot be followed. The server sends `connection.close`, reads and throws away whatever arrives for up to 2 seconds, and closes.

A client that did not read what you sent can lose it if you close a socket with unread input. Close your sending side first, then read for a moment.

#### Which check comes first

For each frame: the frame itself (end byte, type, size), then the channel (is it open, closing, or not open), then content (is one in progress), then the method (known class and method, arguments that decode), then whether it is allowed in this state, then what it asks for.

### The connection class (10)

All on channel 0. A connection method on another channel is `COMMAND_INVALID`; a method of another class on channel 0 is `CHANNEL_ERROR`.

#### connection.start (10,10), server

`version-major` octet (0), `version-minor` octet (9), `server-properties` table, `mechanisms` longstr, `locales` longstr. `warren` always sends exactly two server properties, both long strings, in this order: `product` = `warren` and `version` = `0.1.0`; mechanisms `PLAIN`, locales `en_US`:

```text
01 00 00 00 00 00 41 00 0a 00 0a 00 09 00 00 00
25 07 70 72 6f 64 75 63 74 53 00 00 00 06 77 61
72 72 65 6e 07 76 65 72 73 69 6f 6e 53 00 00 00
05 30 2e 31 2e 30 00 00 00 05 50 4c 41 49 4e 00
00 00 05 65 6e 5f 55 53 ce
```

#### connection.start-ok (10,11), client

`client-properties` table, `mechanism` shortstr, `response` longstr, `locale` shortstr. The only mechanism is `PLAIN` ([RFC 4616](https://www.rfc-editor.org/rfc/rfc4616)): `response` is a NUL byte, the user name, a NUL byte and the password. A part before the first NUL (an authorisation identity) must be empty. `locale` is ignored.

A different mechanism, a badly shaped response or a wrong user or password is the connection error `ACCESS_REFUSED` (10, 11), after waiting **one second** to slow down guessing *(our choice)*. `guest`/`guest`, with empty client properties:

```text
01 00 00 00 00 00 24 00 0a 00 0b 00 00 00 00 05
50 4c 41 49 4e 00 00 00 0c 00 67 75 65 73 74 00
67 75 65 73 74 05 65 6e 5f 55 53 ce
```

#### connection.tune (10,30), server, and tune-ok (10,31), client

Both are `channel-max` short, `frame-max` long, `heartbeat` short. The server offers its settings; the client answers with what it wants to use:

- `channel-max` and `frame-max`: 0 means "keep the server's value". A value **above** the server's, or a non-zero `frame-max` below 4096, is answered by closing the socket, with nothing sent (the XML requires this).
- `heartbeat`: the client's value is used, whatever it is. 0 turns heart-beats off.

The server's offer, with the defaults, then a client asking for no heart-beats:

```text
01 00 00 00 00 00 0c 00 0a 00 1e 07 ff 00 02 00
00 00 3c ce
```

```text
01 00 00 00 00 00 0c 00 0a 00 1f 07 ff 00 02 00
00 00 00 ce
```

#### connection.open (10,40), client, and open-ok (10,41), server

`open` is `virtual-host` shortstr, a reserved shortstr and a reserved bit. The only virtual host is `/`; another is `INVALID_PATH` (10, 40). `open-ok` is one reserved, empty shortstr.

```text
01 00 00 00 00 00 08 00 0a 00 28 01 2f 00 00 ce
```

```text
01 00 00 00 00 00 05 00 0a 00 29 00 ce
```

#### connection.close (10,50) and close-ok (10,51), either side

`close` is `reply-code` short, `reply-text` shortstr, `class-id` short, `method-id` short. The receiver releases everything that belongs to the connection (see [Cleaning up](#cleaning-up)), sends `close-ok`, and closes. A client's normal close and the reply:

```text
01 00 00 00 00 00 0d 00 0a 00 32 00 c8 02 4f 4b
00 00 00 00 ce
```

```text
01 00 00 00 00 00 04 00 0a 00 33 ce
```

When the server closes because of an error, the layout is the same. This one says that `connection.open` (10, 40) arrived when it was not allowed. ([channel.close](#channelclose-2040-and-close-ok-2041) has the same arguments, in class 20.)

```text
01 00 00 00 00 00 1a 00 0a 00 32 01 f7 0f 43 4f
4d 4d 41 4e 44 5f 49 4e 56 41 4c 49 44 00 0a 00
28 ce
```

#### Connection states

| State | Allowed frames | Anything else |
|---|---|---|
| start | the 8-byte header | header reply, close |
| wait-start-ok | `start-ok` | `COMMAND_INVALID` |
| wait-tune-ok | `tune-ok` | `COMMAND_INVALID` |
| wait-open | `open` | `COMMAND_INVALID` |
| open | every method in this page's table that a client sends | see each method |
| closing | `close-ok`, `close` | discarded |

`close` is also accepted in the three waiting states: answer `close-ok` and close. Heart-beat frames are accepted and ignored in every state after the header. So a `channel.open` sent before `connection.open-ok` is `COMMAND_INVALID` (20, 10).

A second `start-ok`, `tune-ok` or `open` once open is `COMMAND_INVALID`.

### The channel class (20)

A channel number is **closed**, **open** or **closing**.

| State | On `channel.open` | On other frames for that number |
|---|---|---|
| closed | becomes open, reply `open-ok` | `CHANNEL_ERROR` |
| open | `CHANNEL_ERROR` | handled |
| closing (server sent `channel.close`) | discarded | discarded, except `close-ok` and `close`, which make it closed |

A number above the negotiated `channel-max` is `CHANNEL_ERROR`.

#### channel.open (20,10) and open-ok (20,11)

`open` is a reserved shortstr; `open-ok` a reserved longstr. On channel 1:

```text
01 00 01 00 00 00 05 00 14 00 0a 00 ce
```

```text
01 00 01 00 00 00 08 00 14 00 0b 00 00 00 00 ce
```

#### channel.close (20,40) and close-ok (20,41)

Same arguments as `connection.close`, on the channel. When the client closes, the server releases the channel's consumers and unacknowledged messages, sends `close-ok`, and the number can be opened again. A client closing channel 1 and the reply:

```text
01 00 01 00 00 00 0d 00 14 00 28 00 c8 02 4f 4b
00 00 00 00 ce
```

```text
01 00 01 00 00 00 04 00 14 00 29 ce
```

The server refusing a `basic.consume` (60, 20) of a queue that does not exist:

```text
01 00 01 00 00 00 14 00 14 00 28 01 94 09 4e 4f
54 5f 46 4f 55 4e 44 00 3c 00 14 ce
```

### Names, exchanges and queues

Exchange and queue names are any UTF-8 of up to 255 bytes. Names that begin with `amq.` are reserved: declaring one that does not already exist is `ACCESS_REFUSED` (passive declares of a missing one are `NOT_FOUND` as usual).

These exchanges always exist, are durable, and cannot be deleted:

| Name | Type |
|---|---|
| `` (empty, the **default exchange**) | direct |
| `amq.direct` | direct |
| `amq.fanout` | fanout |
| `amq.topic` | topic |

The **default exchange** delivers a message to the queue whose name equals the routing key. Nobody can declare, delete, bind to or unbind from it: any of these naming it is `ACCESS_REFUSED` (errata 14). It can only be published to.

#### Routing

A message published to an exchange goes to each queue that has a binding which matches. A queue gets **one copy**, however many of its bindings match.

- **direct**: the binding key equals the routing key.
- **fanout**: every binding matches; the key is ignored.
- **topic**: both keys are split into words at each `.`; an empty string has **no** words. In the binding key, `*` matches exactly one word and `#` matches zero or more. A word that merely contains `*` or `#`, such as `a*`, is an ordinary word.

| Binding key | Matches | Does not match |
|---|---|---|
| `stock.*` | `stock.eur`, `stock.` (second word empty) | `stock`, `stock.eur.db` |
| `stock.#` | `stock`, `stock.eur`, `stock.eur.db` | `stocks.eur` |
| `*.stock.#` | `usd.stock`, `eur.stock.db` | `stock.nasdaq` |
| `#` | every key, the empty one too | |
| `a.#.b` | `a.b`, `a.x.y.b` | `a.b.c` |
| `*` | `a` | the empty key, `a.b` |

Matching must take time in proportion to (words in the binding × words in the key) at worst. A naive recursive search over `#.#.#.#.#…` takes exponential time.

### The exchange class (40)

#### exchange.declare (40,10) and declare-ok (40,11)

`reserved-1` short, `exchange` shortstr, `type` shortstr, then bits `passive`, `durable`, two reserved bits, `no-wait`, then `arguments` table. `declare-ok` has no arguments. The two reserved bits are ignored.

- `passive`: only ask whether it exists. `declare-ok` if so, else `NOT_FOUND`. Type and other bits are ignored.
- Otherwise create it. If it exists with the same type and `durable`, `declare-ok`; with a different one, `PRECONDITION_FAILED`.
- An unknown type is `COMMAND_INVALID`.
- With `no-wait`, no `declare-ok` is sent.
- The default exchange (empty name) is `ACCESS_REFUSED`.

```text
01 00 01 00 00 00 16 00 28 00 0a 00 00 04 6c 6f
67 73 05 74 6f 70 69 63 00 00 00 00 00 ce
```

```text
01 00 01 00 00 00 04 00 28 00 0b ce
```

#### exchange.delete (40,20) and delete-ok (40,21)

`reserved-1` short, `exchange` shortstr, bits `if-unused`, `no-wait`. Deleting removes the exchange and its bindings. The default exchange and `amq.*` exchanges: `ACCESS_REFUSED`. A missing exchange: `NOT_FOUND`. With `if-unused`, an exchange that has bindings: `PRECONDITION_FAILED`.

```text
01 00 01 00 00 00 0c 00 28 00 14 00 00 04 6c 6f
67 73 00 ce
```

```text
01 00 01 00 00 00 04 00 28 00 15 ce
```

### The queue class (50)

A queue holds messages in the order they were published and has any number of consumers.

- A queue declared **exclusive** belongs to the connection that declared it. Any other connection that declares (also passively), binds, unbinds, purges, deletes, consumes from or gets from it gets `RESOURCE_LOCKED`. This check comes before the others (errata 7, 8). The queue is deleted when that connection ends. Publishing to it is allowed.
- A queue declared **auto-delete** is deleted when its last consumer goes (cancel, channel close or connection close). A queue that never had a consumer is not deleted.

**The last declared queue.** In `queue.bind`, `queue.unbind`, `queue.purge`, `queue.delete`, `basic.consume` and `basic.get`, an empty queue name means "the queue most recently declared on this channel". If there was none, it is `SYNTAX_ERROR` (errata 18). In `bind` and `unbind`, if the queue name **and** the routing key are both empty, the routing key is that queue's name too.

#### queue.declare (50,10) and declare-ok (50,11)

`reserved-1` short, `queue` shortstr, bits `passive`, `durable`, `exclusive`, `auto-delete`, `no-wait`, then `arguments` table. `declare-ok` is `queue` shortstr, `message-count` long (messages ready for delivery, not counting unacknowledged ones) and `consumer-count` long.

- `passive`: `declare-ok` if it exists, else `NOT_FOUND`. The other bits are ignored.
- Otherwise, if it exists, `durable`, `exclusive` and `auto-delete` must equal what it was created with, else `PRECONDITION_FAILED`.
- An **empty** name (not passive) creates a queue with a new name `amq.gen-1`, `amq.gen-2`, and so on, counted across the whole server *(our choice)*.
- With `no-wait`, no `declare-ok` is sent.
- A new queue is bound to the default exchange under its own name.

```text
01 00 01 00 00 00 10 00 32 00 0a 00 00 04 6a 6f
62 73 02 00 00 00 00 ce
```

```text
01 00 01 00 00 00 11 00 32 00 0b 04 6a 6f 62 73
00 00 00 00 00 00 00 00 ce
```

#### queue.bind (50,20) and bind-ok (50,21)

`reserved-1` short, `queue` shortstr, `exchange` shortstr, `routing-key` shortstr, bit `no-wait`, `arguments` table. A missing queue or exchange is `NOT_FOUND`. A binding that already exists (same queue, exchange and key) is not added again, and is not an error.

```text
01 00 01 00 00 00 1c 00 32 00 14 00 00 04 6a 6f
62 73 04 6c 6f 67 73 06 64 69 73 6b 2e 23 00 00
00 00 00 ce
```

```text
01 00 01 00 00 00 04 00 32 00 15 ce
```

#### queue.unbind (50,50) and unbind-ok (50,51)

`reserved-1` short, `queue`, `exchange`, `routing-key` shortstr, `arguments` table. There is **no** `no-wait`. A missing queue or exchange is `NOT_FOUND`. Removing a binding that does not exist is not an error *(our choice)*.

```text
01 00 01 00 00 00 1b 00 32 00 32 00 00 04 6a 6f
62 73 04 6c 6f 67 73 06 64 69 73 6b 2e 23 00 00
00 00 ce
```

```text
01 00 01 00 00 00 04 00 32 00 33 ce
```

#### queue.purge (50,30) and purge-ok (50,31)

`reserved-1` short, `queue` shortstr, bit `no-wait`. Drops the **ready** messages; unacknowledged ones are untouched. `purge-ok` is `message-count` long, the number dropped. A missing queue is `NOT_FOUND`.

```text
01 00 01 00 00 00 0c 00 32 00 1e 00 00 04 6a 6f
62 73 00 ce
```

```text
01 00 01 00 00 00 08 00 32 00 1f 00 00 00 03 ce
```

#### queue.delete (50,40) and delete-ok (50,41)

`reserved-1` short, `queue` shortstr, bits `if-unused`, `if-empty`, `no-wait`. With `if-unused`, a queue with consumers is `PRECONDITION_FAILED`; with `if-empty`, a queue with ready messages is too. A missing queue is `NOT_FOUND`. Deleting removes the queue, its bindings, its messages and its consumers; the consumers are not told. `delete-ok` is `message-count` long, the ready messages dropped.

```text
01 00 01 00 00 00 0c 00 32 00 28 00 00 04 6a 6f
62 73 00 ce
```

```text
01 00 01 00 00 00 08 00 32 00 29 00 00 00 00 ce
```

### The basic class (60)

#### basic.publish (60,40), client

`reserved-1` short, `exchange` shortstr, `routing-key` shortstr, bits `mandatory`, `immediate`; followed by content. There is **no** reply on success.

- `immediate` set is `NOT_IMPLEMENTED` (as in RabbitMQ).
- Everything else is judged **after the whole message has arrived**: if the exchange does not exist, `NOT_FOUND` (60, 40).
- If no queue matches: with `mandatory`, the message comes back as [`basic.return`](#basicreturn-6050-server); without it, it is silently dropped.

`hello` to the default exchange, for the queue `jobs`:

```text
01 00 01 00 00 00 0d 00 3c 00 28 00 00 00 04 6a
6f 62 73 00 ce 02 00 01 00 00 00 0e 00 3c 00 00
00 00 00 00 00 00 00 05 00 00 ce 03 00 01 00 00
00 05 68 65 6c 6c 6f ce
```

#### basic.return (60,50), server

`reply-code` short (312), `reply-text` shortstr (`NO_ROUTE`), `exchange`, `routing-key` shortstr, followed by the content as it was published.

```text
01 00 01 00 00 00 21 00 3c 00 32 01 38 08 4e 4f
5f 52 4f 55 54 45 0a 61 6d 71 2e 64 69 72 65 63
74 06 6e 6f 62 6f 64 79 ce 02 00 01 00 00 00 0e
00 3c 00 00 00 00 00 00 00 00 00 02 00 00 ce 03
00 01 00 00 00 02 68 69 ce
```

#### basic.consume (60,20) and consume-ok (60,21)

`reserved-1` short, `queue` shortstr, `consumer-tag` shortstr, bits `no-local`, `no-ack`, `exclusive`, `no-wait`, `arguments` table. `consume-ok` is the `consumer-tag`.

- A missing queue is `NOT_FOUND`.
- An empty tag gets a new one, `amq.ctag-1`, `amq.ctag-2`, and so on, counted across the server *(our choice)*.
- A tag already used by a consumer **on this channel** is the connection error `NOT_ALLOWED`.
- `exclusive`: the only consumer. If the queue already has consumers, or has an exclusive one, `ACCESS_REFUSED`.
- `no-ack`: each message is finished with as soon as it is sent; nothing to acknowledge.
- `no-local` is ignored.
- More than `max-consumers` on a connection is `RESOURCE_ERROR`.

`consume-ok` is sent before the first `basic.deliver` of that consumer.

```text
01 00 01 00 00 00 17 00 3c 00 14 00 00 04 6a 6f
62 73 06 77 6f 72 6b 65 72 00 00 00 00 00 ce
```

```text
01 00 01 00 00 00 0b 00 3c 00 15 06 77 6f 72 6b
65 72 ce
```

#### basic.cancel (60,30) and cancel-ok (60,31)

`consumer-tag` shortstr, bit `no-wait`. `cancel-ok` is the tag. After `cancel-ok` there are no more deliveries for it; messages already delivered stay unacknowledged and can still be acknowledged. An unknown tag is not an error.

```text
01 00 01 00 00 00 0c 00 3c 00 1e 06 77 6f 72 6b
65 72 00 ce
```

```text
01 00 01 00 00 00 0b 00 3c 00 1f 06 77 6f 72 6b
65 72 ce
```

#### basic.deliver (60,60), server

`consumer-tag` shortstr, `delivery-tag` longlong, bit `redelivered`, `exchange`, `routing-key` shortstr (as published), followed by content.

```text
01 00 01 00 00 00 1a 00 3c 00 3c 06 77 6f 72 6b
65 72 00 00 00 00 00 00 00 01 00 00 04 6a 6f 62
73 ce 02 00 01 00 00 00 0e 00 3c 00 00 00 00 00
00 00 00 00 05 00 00 ce 03 00 01 00 00 00 05 68
65 6c 6c 6f ce
```

**Delivery tags** count 1, 2, 3 … **per channel**, across all its consumers and `basic.get`. The first delivery on a channel is 1, whether or not it needs acknowledging.

**Who gets a message.** A queue gives each message to **one** consumer. The consumers take turns, in the order they started; one that cannot take a message right now (at its [prefetch](#basicqos-6010-and-qos-ok-6011) limit, or its connection has too much unsent data) is skipped. When none can, the message waits in the queue.

#### basic.get (60,70), get-ok (60,71) and get-empty (60,72)

`get` is `reserved-1` short, `queue` shortstr, bit `no-ack`. A missing queue is `NOT_FOUND`. If a message is ready: `get-ok` (`delivery-tag` longlong, bit `redelivered`, `exchange`, `routing-key` shortstr, `message-count` long = messages still ready), followed by content. Otherwise `get-empty` (one reserved, empty shortstr). `get` ignores prefetch limits and exclusive consumers.

```text
01 00 01 00 00 00 0c 00 3c 00 46 00 00 04 6a 6f
62 73 00 ce
```

```text
01 00 01 00 00 00 17 00 3c 00 47 00 00 00 00 00
00 00 01 00 00 04 6a 6f 62 73 00 00 00 00 ce 02
00 01 00 00 00 0e 00 3c 00 00 00 00 00 00 00 00
00 05 00 00 ce 03 00 01 00 00 00 05 68 65 6c 6c
6f ce
```

```text
01 00 01 00 00 00 05 00 3c 00 48 00 ce
```

#### basic.ack (60,80), client

`delivery-tag` longlong, bit `multiple`. There is no reply. It settles the message with this tag; with `multiple`, every unacknowledged message on this channel up to and including it. Tag 0 with `multiple` means all of them.

The tag (other than 0 with `multiple`) must name a message **currently unacknowledged** on this channel, else `PRECONDITION_FAILED` *(our choice to require it with `multiple` too)*. Acknowledging the same tag twice is therefore an error.

```text
01 00 01 00 00 00 0d 00 3c 00 50 00 00 00 00 00
00 00 01 00 ce
```

#### basic.reject (60,90), client

`delivery-tag` longlong, bit `requeue`. With `requeue`, the message returns to its queue; without, it is thrown away. An unknown tag is `PRECONDITION_FAILED` (errata 21). There is no reply.

```text
01 00 01 00 00 00 0d 00 3c 00 5a 00 00 00 00 00
00 00 01 01 ce
```

#### basic.recover (60,110) and recover-ok (60,111)

Bit `requeue`. With `requeue` set, every unacknowledged message on the channel returns to its queue; the reply `recover-ok` is sent **before** any of them is delivered again. `requeue` = 0 is `NOT_IMPLEMENTED` *(our choice, as RabbitMQ)*.

```text
01 00 01 00 00 00 05 00 3c 00 6e 01 ce
```

```text
01 00 01 00 00 00 04 00 3c 00 6f ce
```

#### basic.qos (60,10) and qos-ok (60,11)

`prefetch-size` long, `prefetch-count` short, bit `global`. It limits the unacknowledged messages a consumer may hold. `prefetch-count` 0 means no limit. As in RabbitMQ, the limit applies **to each consumer started on this channel afterwards**, not to the channel as a whole. `no-ack` consumers are not limited, and `basic.get` does not count. A non-zero `prefetch-size`, or `global` set, is `NOT_IMPLEMENTED`.

```text
01 00 01 00 00 00 0b 00 3c 00 0a 00 00 00 00 00
01 00 ce
```

```text
01 00 01 00 00 00 04 00 3c 00 0b ce
```

### Requeued messages

A message returns to its queue after `reject` with `requeue`, `recover`, or when the channel or connection that held it closes. It returns **to its original place** (ahead of every message published after it), and its next delivery has `redelivered` set.

### Cleaning up

When a channel closes (either side, or with its connection): its consumers are cancelled, its unacknowledged messages are requeued, and auto-delete queues left without consumers are deleted. A half-received message is dropped. When a connection ends for **any** reason, this happens to all its channels, then its exclusive queues are deleted. All of it is done **before** `close-ok` is sent.

A `no-ack` delivery counts as done when the server decides to send it; if the connection dies first, it is lost.

### Heart-beats

If the negotiated `heartbeat` H is not 0:

- The server sends a heart-beat whenever it has sent nothing for H/2 seconds.
- If the server receives **no bytes at all** for 2H seconds, it closes the socket without `connection.close` (§4.2.7).

A heart-beat frame is 8 bytes:

```text
08 00 00 00 00 00 00 ce
```

A heart-beat on a channel other than 0, or with a payload, is `FRAME_ERROR`. Clients should send one every H/2 seconds when they have nothing else to say.

### Timing

- **Handshake.** `connection.open-ok` must be reached within `handshake-timeout` seconds of connecting, or the server closes.
- **Unfinished frame.** A frame must be complete within `timeout` seconds of its first byte, or the server closes. Sending a byte now and then does not extend the time.
- **Slow reader.** If a write makes no progress for `timeout` seconds, the server closes.
- **Ordering.** Frames from one connection are processed in the order sent. A reply is sent before anything that the method caused on that channel (§4.6). Messages published on one channel to one queue keep their order.
- **Isolation.** A slow or silent client never delays another.

### Memory

Each message held, whether ready or unacknowledged, counts as **body length + property bytes + 100** bytes, once for every queue that holds a copy. A publish that would take the total above `max-queued-bytes` is the connection error `RESOURCE_ERROR` (60, 40), and no queue gets a copy. Creating more than `max-queues` queues, `max-exchanges` exchanges or `max-bindings` bindings is `RESOURCE_ERROR`.

A consumer that does not read must not make the server buffer without limit: each connection has a bounded queue of outgoing data, and when it is full, its consumers are skipped and the messages stay in their queues.

### Example session

A complete session against a freshly started server. `C:`/`S:` mark direction; `[n]` is the channel. `\0` is a NUL byte.

```text
(connect)
C: "AMQP" 0 0 9 1
S: [0] connection.start      version 0-9, {product: warren, version: 0.1.0}, PLAIN, en_US
C: [0] connection.start-ok   {}, PLAIN, \0guest\0guest, en_US
S: [0] connection.tune       channel-max 2047, frame-max 131072, heartbeat 60
C: [0] connection.tune-ok    2047, 131072, 0
C: [0] connection.open       /
S: [0] connection.open-ok
C: [1] channel.open
S: [1] channel.open-ok
C: [1] queue.declare         jobs
S: [1] queue.declare-ok      jobs, 0 messages, 0 consumers
C: [1] basic.publish         exchange "", key jobs
C: [1] content header        body size 5, content-type text/plain
C: [1] body                  hello
C: [1] basic.consume         jobs, tag worker
S: [1] basic.consume-ok      worker
S: [1] basic.deliver         worker, tag 1, redelivered 0, exchange "", key jobs
S: [1] content header        body size 5, content-type text/plain
S: [1] body                  hello
C: [1] basic.ack             tag 1
C: [0] connection.close      200 OK
S: [0] connection.close-ok
(the server closes)
```

The bytes of the same session, frame by frame:

```text
C: 41 4d 51 50 00 00 09 01
S: 01 00 00 00 00 00 41 00 0a 00 0a 00 09 00 00 00 25 07 70 72
   6f 64 75 63 74 53 00 00 00 06 77 61 72 72 65 6e 07 76 65 72
   73 69 6f 6e 53 00 00 00 05 30 2e 31 2e 30 00 00 00 05 50 4c
   41 49 4e 00 00 00 05 65 6e 5f 55 53 ce
C: 01 00 00 00 00 00 24 00 0a 00 0b 00 00 00 00 05 50 4c 41 49
   4e 00 00 00 0c 00 67 75 65 73 74 00 67 75 65 73 74 05 65 6e
   5f 55 53 ce
S: 01 00 00 00 00 00 0c 00 0a 00 1e 07 ff 00 02 00 00 00 3c ce
C: 01 00 00 00 00 00 0c 00 0a 00 1f 07 ff 00 02 00 00 00 00 ce
C: 01 00 00 00 00 00 08 00 0a 00 28 01 2f 00 00 ce
S: 01 00 00 00 00 00 05 00 0a 00 29 00 ce
C: 01 00 01 00 00 00 05 00 14 00 0a 00 ce
S: 01 00 01 00 00 00 08 00 14 00 0b 00 00 00 00 ce
C: 01 00 01 00 00 00 10 00 32 00 0a 00 00 04 6a 6f 62 73 00 00
   00 00 00 ce
S: 01 00 01 00 00 00 11 00 32 00 0b 04 6a 6f 62 73 00 00 00 00
   00 00 00 00 ce
C: 01 00 01 00 00 00 0d 00 3c 00 28 00 00 00 04 6a 6f 62 73 00
   ce
C: 02 00 01 00 00 00 19 00 3c 00 00 00 00 00 00 00 00 00 05 80
   00 0a 74 65 78 74 2f 70 6c 61 69 6e ce
C: 03 00 01 00 00 00 05 68 65 6c 6c 6f ce
C: 01 00 01 00 00 00 17 00 3c 00 14 00 00 04 6a 6f 62 73 06 77
   6f 72 6b 65 72 00 00 00 00 00 ce
S: 01 00 01 00 00 00 0b 00 3c 00 15 06 77 6f 72 6b 65 72 ce
S: 01 00 01 00 00 00 1a 00 3c 00 3c 06 77 6f 72 6b 65 72 00 00
   00 00 00 00 00 01 00 00 04 6a 6f 62 73 ce
S: 02 00 01 00 00 00 19 00 3c 00 00 00 00 00 00 00 00 00 05 80
   00 0a 74 65 78 74 2f 70 6c 61 69 6e ce
S: 03 00 01 00 00 00 05 68 65 6c 6c 6f ce
C: 01 00 01 00 00 00 0d 00 3c 00 50 00 00 00 00 00 00 00 01 00
   ce
C: 01 00 00 00 00 00 0d 00 0a 00 32 00 c8 02 4f 4b 00 00 00 00
   ce
S: 01 00 00 00 00 00 04 00 0a 00 33 ce
```

### Error and edge-case examples

**Wrong header.** `HTTP/1.1` is answered with `41 4d 51 50 00 00 09 01` and a close.

**Wrong end byte.** A heart-beat ending in `00`, `08 00 00 00 00 00 00 00`, gets no reply; the server closes.

**Oversized.** A frame header announcing 200 000 bytes after `tune-ok` with `frame-max` 131072, `01 00 01 00 03 0d 40`, is answered without waiting for the payload:

```text
01 00 00 00 00 00 16 00 0a 00 32 01 f5 0b 46 52
41 4d 45 5f 45 52 52 4f 52 00 00 00 00 ce
```

**Out of state.** `queue.declare` on channel 1 before `channel.open`: `connection.close` 504 `CHANNEL_ERROR` (50, 10).

**Unsupported.** `tx.select` (90, 10) on an open channel: `connection.close` 540 `NOT_IMPLEMENTED` (90, 10).

**Truncated arguments.** A `queue.declare` whose queue name says 9 bytes but has 4: `connection.close` 502 `SYNTAX_ERROR` (50, 10).

**Truncated frame.** A client that sends half a frame and closes gets nothing, and nothing happens. If it stays connected, the server closes after `timeout`.

**Split delivery.** One `queue.declare` frame written in pieces of 1 byte, 5 bytes and the rest, with pauses, is one method and one reply.

**Several frames in one write.** `channel.open`, `queue.declare`, `basic.publish`, header, body and `basic.get` sent with a single write are handled one by one, in order.

**Interleaved channels.** Publishing on channels 1 and 2 at once, with their frames mixed as `publish(1), publish(2), header(1), header(2), body(2), body(1)`, gives two complete messages: channel 2's is routed first, since it completed first.

## Behavior

- **R1.** `--help` and `--version` work and exit with status 0.
- **R2.** Once listening, `warren` logs `listening on HOST:PORT` with the address it bound. A port it cannot bind is reported with the address, and the exit status is 1.
- **R3.** The [protocol header](#the-protocol-header) is checked and answered as described.
- **R4.** [Frames](#frames) are read and written as described, with split and combined delivery; a bad end byte, type or size is handled as in [Framing](#framing).
- **R5.** The handshake: `start`, `start-ok` with `PLAIN`, `tune`, `tune-ok` with its limits, `open` and the virtual host.
- **R6.** Closing: client and server initiated, `close-ok`, discarding while closing.
- **R7.** [Field tables](#field-types) are validated, and malformed method arguments are refused.
- **R8.** Channels open, close and are [checked](#the-channel-class-20); channel errors leave the connection working.
- **R9.** Unsupported methods get `NOT_IMPLEMENTED`; methods out of state get the error in the state tables.
- **R10.** `queue.declare`, passive, naming, equivalence and `message-count` behave as described.
- **R11.** `basic.publish` and `basic.get` work through the default exchange, and message properties are passed on unchanged.
- **R12.** Content framing: empty and large bodies, splitting to `frame-max`, interleaved channels, content errors.
- **R13.** `basic.consume`, `deliver`, `cancel` and turn-taking behave as described.
- **R14.** `ack`, `reject` and `recover` behave as described, and requeued messages return to their place.
- **R15.** Prefetch limits unacknowledged messages per consumer.
- **R16.** [Cleaning up](#cleaning-up) requeues messages, and removes exclusive and auto-delete queues.
- **R17.** `queue.purge` and `queue.delete` behave as described.
- **R18.** Exchanges are declared and deleted, and `direct` and `fanout` route as described.
- **R19.** `topic` routing, `unbind`, and `basic.return` behave as described.
- **R20.** [Heart-beats](#heart-beats) are sent and missing ones end the connection.
- **R21.** The [timeouts](#timing) apply, and a slow consumer delays nobody else.
- **R22.** The [memory](#memory) limit, `max-body`, the object limits and the connection limit are enforced.
- **R23.** Settings follow the precedence and validation in [Configuration](#configuration).
- **R24.** On Ctrl-C (SIGINT) `warren` stops accepting, sends `connection.close` `CONNECTION_FORCED` (0, 0) on every open connection after what is already queued for it, waits up to 2 seconds for `close-ok`, and exits with status 0. A client that does not read cannot hold up the exit for longer than `timeout`.

## Limits and timeouts

| Limit | Value |
|---|---|
| Frame, header and end byte included | 4096 before `tune-ok`, then the negotiated `frame-max` (default 131072) |
| Channel number | `channel-max`, default 2047 |
| Table nesting | 16 |
| Body | `max-body`, default 16 MiB |
| Messages held | `max-queued-bytes`, default 256 MiB |
| Queues, exchanges, bindings | 1024, 1024, 8192 |
| Consumers per connection | 1024 |
| Client connections | `max-connections`, default 1024; one more is closed at once, with nothing sent |
| Handshake | `handshake-timeout`, default 10 s |
| Unfinished frame, stalled write, waiting for `close-ok` | `timeout`, default 10 s |

## Errors and exit codes

| Status | Meaning | Examples |
|---|---|---|
| 0 | Success | stopped on Ctrl-C |
| 1 | The system refused | cannot bind the address |
| 2 | Something is wrong with what you gave the program | unknown flag, value out of range, bad configuration |

Error messages go to standard error, say what was being attempted, and never include a Rust panic.

## Acceptance criteria

- `cargo run -p draugr-harness -- 57 --bin <path to warren>` passes every stage.
- A client library (for example [`pika`](https://pika.readthedocs.io), in Python) can declare, bind, publish, consume and acknowledge against `warren`.
- Unit tests cover the codec (every method written and read back, tables, truncated input), topic matching, and every delivery rule of the broker (turns, prefetch, acknowledgment, requeue order, cleaning up), without sockets or sleeping.
- Integration tests run the server on a port chosen by the system.
- No task waits on a network write while it holds, or is, the broker's state.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
- No `unwrap`, `expect` or panic is reachable from input or I/O.
