# 55. CoAP server and client: specification

## Scope

`mote` speaks the Constrained Application Protocol (CoAP), [RFC 7252](https://www.rfc-editor.org/rfc/rfc7252), over UDP. CoAP is the protocol of small devices: sensors, lamps, meters. It offers GET, PUT, POST and DELETE on resources, like HTTP, but each message is one datagram of a few dozen bytes, and reliability is built in the protocol itself instead of borrowed from TCP.

`mote` is:

- a **server** that keeps a small in-memory store of resources,
- a **client** for that server, or any CoAP server,
- a **decoder** that prints a CoAP message given as hex.

| Part | Source |
|---|---|
| Message format | [RFC 7252 section 3](https://www.rfc-editor.org/rfc/rfc7252#section-3) |
| Reliability, deduplication | [section 4](https://www.rfc-editor.org/rfc/rfc7252#section-4) |
| Requests, responses, options | [section 5](https://www.rfc-editor.org/rfc/rfc7252#section-5) |
| URIs | [section 6](https://www.rfc-editor.org/rfc/rfc7252#section-6) |
| Resource discovery | [section 7.2](https://www.rfc-editor.org/rfc/rfc7252#section-7.2), [RFC 6690](https://www.rfc-editor.org/rfc/rfc6690) |

**Left out:** DTLS and `coaps:` (section 9), multicast (section 8), proxies and caching (sections 5.6, 5.7 and 10), block-wise transfer ([RFC 7959](https://www.rfc-editor.org/rfc/rfc7959)), observing a resource ([RFC 7641](https://www.rfc-editor.org/rfc/rfc7641)), CoAP over TCP ([RFC 8323](https://www.rfc-editor.org/rfc/rfc8323)), longer tokens ([RFC 8974](https://www.rfc-editor.org/rfc/rfc8974)), the `Echo` and `Request-Tag` options ([RFC 9175](https://www.rfc-editor.org/rfc/rfc9175)), filtering of the discovery list (RFC 6690 section 4.1), and the NSTART and PROBING_RATE limits of section 4.7.

## Command line

```text
mote [--config FILE] <COMMAND>

mote decode                  read one message as hex on standard input and print it
mote serve                   run the server
mote get      <URI>          GET a resource
mote put      <URI>          create or replace a resource
mote post     <URI>          create a resource under this one
mote delete   <URI>          delete a resource
mote discover <URI>          list the resources of the server at URI
mote ping     <URI>          check that a CoAP endpoint answers
```

`--help` and `--version` work everywhere. `--config` is accepted before or after the command.

| Flag | Commands | Default | Meaning |
|---|---|---|---|
| `--listen ADDR` | `serve` | `127.0.0.1:5683` | Address to receive on |
| `--resource PATH=TEXT` | `serve`, repeatable | none | A resource to start with, `text/plain` |
| `--max-resources N` | `serve` | 128 | Most resources the store holds (1 to 1024) |
| `--max-pending N` | `serve` | 32 | Most delayed responses in progress (1 to 1024) |
| `--ack-timeout MS` | all that send | 2000 | ACK_TIMEOUT (10 to 60000) |
| `--max-retransmit N` | all that send | 4 | MAX_RETRANSMIT (0 to 8) |
| `--timeout MS` | client commands | 30000 | How long to wait for a response once no retransmission is pending (100 to 600000) |
| `--non` | `get`, `put`, `post`, `delete` | off | Send a Non-confirmable request |
| `--payload TEXT` | `put`, `post` | empty | Request payload; `-` reads standard input |
| `--content-format N` | `put`, `post` | none | Content-Format of the payload (0 to 65535) |
| `--accept N` | `get` | none | Content-Format you want back |
| `--etag HEX` | `get`, repeatable | none | Ask the server to validate this copy |
| `--if-match HEX` | `put`, `delete` | none | Only if the current ETag is this; `""` means "if it exists" |
| `--if-none-match` | `put` | off | Only if the resource does not exist |

An ACK_TIMEOUT under 1 second breaks the congestion rules of section 4.8.1. Use short values only against your own machine, as the tests do.

## Configuration

A TOML file named by `--config` or the `MOTE_CONFIG` environment variable. Without either, no file is read. Unknown keys are an error.

```toml
listen = "127.0.0.1:5683"
ack_timeout_ms = 2000
max_retransmit = 4
timeout_ms = 30000
max_resources = 128
max_pending = 32

[[resource]]
path = "sensors/temp"
content = "22.5"
content_format = 0          # optional, default 0
rt = "temperature-c"        # optional resource type, listed in discovery
```

Precedence, highest first: **flags, environment, file, defaults**. The environment variables are `MOTE_CONFIG`, `MOTE_LISTEN`, `MOTE_ACK_TIMEOUT_MS`, `MOTE_MAX_RETRANSMIT` and `MOTE_TIMEOUT_MS`. Resources from the file are created first, in file order, then those from `--resource`, in order. A flag with the path of a file resource replaces it, as a PUT would: the resource is created and then replaced, so the version counter goes up twice.

A resource path is written `a/b` or `/a/b`. Each segment is 1 to 255 bytes and is not `.` or `..`; the first segment is not `.well-known` or `delay`; content is at most 1024 bytes; `rt` is printable ASCII without `"` or `\`. A value out of range, an unknown key, a bad path or an unreadable file stops the program with exit code 2.

## Protocol

### Overview

There are two roles. A **client** sends requests; a **server** owns resources and answers. Both are **endpoints**, identified by IP address and port. The transport is UDP, the standard port is **5683**, and the client speaks first. There is no connection, so there is no session to open or close: an *exchange* is a request, its response, and whatever acknowledgements are needed.

CoAP has two layers in one header:

- The **message layer** moves datagrams reliably when asked to. It uses the **message type** and the **Message ID**.
- The **request/response layer** says what is asked and answered. It uses the **code**, the **token** and the **options**.

Keep them apart in your head and in your program: a Message ID matches an acknowledgement to a message; a token matches a response to a request.

### Message format

```text
 0                   1                   2                   3
 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|Ver| T |  TKL  |      Code     |          Message ID           |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|   Token (if any, TKL bytes) ...
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|   Options (if any) ...
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|1 1 1 1 1 1 1 1|    Payload (if any) ...
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
```

| Offset | Size | Field | Values |
|---|---|---|---|
| 0, bits 0-1 | 2 bits | Version | Must be 1 |
| 0, bits 2-3 | 2 bits | Type | 0 CON, 1 NON, 2 ACK, 3 RST |
| 0, bits 4-7 | 4 bits | Token length (TKL) | 0 to 8; 9 to 15 are a format error |
| 1 | 1 byte | Code | Class in the top 3 bits, detail in the low 5; written `c.dd` |
| 2 | 2 bytes | Message ID (MID) | Unsigned, big-endian |
| 4 | TKL bytes | Token | Chosen by the client, opaque |
| 4 + TKL | variable | Options | See below, in order of option number |
| after options | 1 byte | Payload marker | `ff`, only if a payload follows |
| after marker | the rest | Payload | To the end of the datagram |

So the first byte of a CON with a 4-byte token is `0x44`: version `01`, type `00`, TKL `0100`. NON is `0x54`, ACK `0x64`, RST `0x70` (with no token).

#### Options

Each option is encoded relative to the one before it. It starts with one byte:

```text
  0   1   2   3   4   5   6   7
+---------------+---------------+
| Option Delta  | Option Length |     1 byte
+---------------+---------------+
|   Delta, extended: 0-2 bytes  |
+-------------------------------+
|   Length, extended: 0-2 bytes |
+-------------------------------+
|   Value: Length bytes         |
+-------------------------------+
```

The **delta** is this option's number minus the previous option's number (minus zero for the first). A repeated option has delta 0. Delta and length use the same scheme:

| Nibble | Extra bytes | Value |
|---|---|---|
| 0 to 12 | none | the nibble |
| 13 | 1 | 13 + that byte |
| 14 | 2 | 269 + those two bytes, big-endian |
| 15 | | Reserved: a format error, unless the whole byte is `ff`, the payload marker |

When both are extended, the delta bytes come first. The scan for `ff` must follow the options one by one: `0xff` inside an option value is just data.

#### Value formats

| Format | Encoding |
|---|---|
| empty | No bytes |
| opaque | Any bytes |
| uint | Big-endian with no leading zeros, so 0 is the empty value. A receiver accepts leading zeros |
| string | UTF-8 |

#### Format errors

A message is **malformed** if any of these holds:

- it is shorter than 4 bytes,
- TKL is more than 8, or more than the bytes that follow the header,
- an option's extended bytes or value run past the end,
- a delta or length nibble is 15 (other than the payload marker),
- there is a payload marker with nothing after it,
- the code is 0.00 (**Empty**) and anything at all follows the Message ID, or TKL is not 0.

An option number can grow past 65535 through repeated deltas; treat that as malformed too.

### Framing

One datagram carries exactly one message. There is no length field, no delimiter and no escaping: the payload ends where the datagram ends. So there is no "message split across reads" in CoAP, and two messages are never found in one read. A sender keeps a message under 1152 bytes and its payload under 1024 (section 4.6); `mote` never sends a payload longer than 1024 bytes.

### Codes

Requests are class 0:

| Code | Byte | Method |
|---|---|---|
| 0.01 | `01` | GET: fetch the representation. Safe and idempotent |
| 0.02 | `02` | POST: the server decides; here, create a child. Not idempotent |
| 0.03 | `03` | PUT: create or replace. Idempotent |
| 0.04 | `04` | DELETE: remove. Idempotent |

Responses are class 2 (success), 4 (client error) and 5 (server error):

| Code | Byte | Name | `mote serve` sends it when |
|---|---|---|---|
| 2.01 | `41` | Created | PUT or POST made a new resource |
| 2.02 | `42` | Deleted | DELETE, whether or not it existed |
| 2.03 | `43` | Valid | GET with an ETag that is still current |
| 2.04 | `44` | Changed | PUT replaced a resource |
| 2.05 | `45` | Content | GET succeeded |
| 4.00 | `80` | Bad Request | A `Uri-Path` is `.` or `..` |
| 4.01 | `81` | Unauthorized | never |
| 4.02 | `82` | Bad Option | A critical option it cannot process |
| 4.03 | `83` | Forbidden | never |
| 4.04 | `84` | Not Found | No such resource |
| 4.05 | `85` | Method Not Allowed | Unknown method, or one the resource does not take |
| 4.06 | `86` | Not Acceptable | `Accept` does not match |
| 4.12 | `8c` | Precondition Failed | `If-Match` or `If-None-Match` not met |
| 4.13 | `8d` | Request Entity Too Large | Payload over 1024 bytes |
| 4.15 | `8f` | Unsupported Content-Format | never |
| 5.00 | `a0` | Internal Server Error | The discovery list does not fit in 1024 bytes |
| 5.01 | `a1` | Not Implemented | never |
| 5.02 | `a2` | Bad Gateway | never |
| 5.03 | `a3` | Service Unavailable | The store is full, or too many delayed responses |
| 5.04 | `a4` | Gateway Timeout | never |
| 5.05 | `a5` | Proxying Not Supported | The request has `Proxy-Uri` or `Proxy-Scheme` |

The byte is `class * 32 + detail`. An error response from `mote serve` has no options and no payload, except that 4.13 carries `Size1` and 4.02 may carry a short UTF-8 **diagnostic payload** naming the option (section 5.5.2).

### Options used

| No. | Name | Format | Length | Repeatable | In |
|---|---|---|---|---|---|
| 1 | If-Match | opaque | 0-8 | yes | requests |
| 3 | Uri-Host | string | 1-255 | no | requests |
| 4 | ETag | opaque | 1-8 | in requests | both |
| 5 | If-None-Match | empty | 0 | no | requests |
| 7 | Uri-Port | uint | 0-2 | no | requests |
| 8 | Location-Path | string | 0-255 | yes | responses |
| 11 | Uri-Path | string | 0-255 | yes | requests |
| 12 | Content-Format | uint | 0-2 | no | both |
| 14 | Max-Age | uint | 0-4 | no | responses |
| 15 | Uri-Query | string | 0-255 | yes | requests |
| 17 | Accept | uint | 0-2 | no | requests |
| 20 | Location-Query | string | 0-255 | yes | responses |
| 35 | Proxy-Uri | string | 1-1034 | no | requests |
| 39 | Proxy-Scheme | string | 1-255 | no | requests |
| 60 | Size1 | uint | 0-4 | no | both |

An **odd** number marks a **critical** option, an even one an **elective** option (section 5.4.6). An endpoint ignores an elective option it does not recognize. It must not ignore a critical one. An option counts as **unrecognized** when its number is not in the table above for that direction, when its length is out of range, or when it is a second copy of an option that is not repeatable (the first copy stands).

Content-Format numbers you will meet: 0 `text/plain;charset=utf-8`, 40 `application/link-format`, 41 `application/xml`, 42 `application/octet-stream`, 50 `application/json`.

### Message layer

#### Types

| Type | Meaning | May carry |
|---|---|---|
| CON | Confirmable: the receiver must answer with ACK or RST | A request, a response, or nothing (a ping) |
| NON | Non-confirmable: fire and forget | A request or a response |
| ACK | Acknowledges the CON with the same MID | A response, or nothing |
| RST | Rejects the message with the same MID | Nothing |

An ACK or RST is matched to a message by **MID and peer address**. Nothing is ever sent in answer to an ACK or an RST.

#### Retransmission

The sender of a CON picks a first timeout at random between ACK_TIMEOUT and ACK_TIMEOUT × 1.5. If it passes with no ACK or RST, the sender sends **the same bytes** again and doubles the timeout. After MAX_RETRANSMIT retransmissions, when the last timeout passes, it gives up. With the defaults the gaps are roughly 2, 4, 8 and 16 seconds, then a last wait of 32.

#### Deduplication

The network may deliver a datagram twice, and a sender repeats a CON whose ACK was lost. A receiver recognizes a duplicate by **source address and MID**. `mote serve`:

- answers a duplicate CON with exactly the bytes it sent the first time (or nothing, if it has not answered yet), and does **not** act again;
- silently ignores a duplicate NON;
- remembers a message for 247 seconds (EXCHANGE_LIFETIME), and at most 1024 messages, forgetting the oldest.

#### Message IDs

Each endpoint numbers its own CON and NON messages from a counter that starts at a random value and wraps. An ACK or RST copies the MID it answers.

### Requests and responses

#### Tokens

The client chooses the token; the server copies it unchanged into the response. `mote` clients use **4 random bytes**, fresh for each request, which also makes it hard to forge a response (section 5.3.1). The server accepts any length from 0 to 8.

#### Three ways to answer

**Piggybacked:** the response travels in the ACK. Same MID, same token.

```text
C: CON  GET  mid=0x7d34 token=a1b2c3d4
S: ACK  2.05 mid=0x7d34 token=a1b2c3d4  "22.5"
```

**Separate:** the server cannot answer quickly, so it acknowledges with an Empty ACK, and later sends the response as a CON of its own, with a new MID and the same token. The client acknowledges that.

```text
C: CON  GET  mid=0x7d34 token=a1b2c3d4
S: ACK  0.00 mid=0x7d34                     (empty)
          ... time passes ...
S: CON  2.05 mid=0x1234 token=a1b2c3d4  "done"
C: ACK  0.00 mid=0x1234                     (empty)
```

**Non-confirmable:** a NON request gets a NON response with a new MID and the same token.

```text
C: NON  GET  mid=0x7d34 token=a1b2c3d4
S: NON  2.05 mid=0x1234 token=a1b2c3d4  "22.5"
```

A client must accept any of the three for a CON request: the separate response may even arrive **before** the Empty ACK, or instead of it, and it may be NON.

### Server rules

For each datagram, in this order:

| Input | Action |
|---|---|
| Shorter than 4 bytes, or version not 1 | Ignore |
| Malformed | CON: send RST. Otherwise ignore |
| ACK or RST | Match it to a CON you sent; otherwise ignore. Never reply, whatever it carries |
| Duplicate (same source and MID) | As under Deduplication |
| Empty CON (a ping) | RST |
| Empty NON | Ignore |
| Code class 1 to 7 (a response or reserved class) | CON: RST. NON: ignore |
| Otherwise, a request | Process it, as below |

Processing a request, the first rule that applies wins:

1. **Unrecognized critical option:** CON: 4.02. NON: ignore the message.
2. **Proxy-Uri or Proxy-Scheme:** 5.05.
3. **Unknown method** (0.05 to 0.31): 4.05.
4. A **Uri-Path** that is `.` or `..`: 4.00.
5. Payload over 1024 bytes: 4.13 with `Size1` = 1024.
6. A **reserved path** (`.well-known/core`, `delay/N`): only GET is allowed, else 4.05. Preconditions and `Accept` do not apply.
7. **No Uri-Path at all** (the root): GET: 4.04. Other methods: 4.05.
8. **Preconditions** (below): 4.12.
9. The method.

A request is for the resource whose path segments equal the values of its `Uri-Path` options, byte for byte. A trailing empty segment is a different path. `Uri-Host`, `Uri-Port`, `Uri-Query` and `Size1` are accepted and have no effect.

#### Versions and ETags

The store keeps a counter, starting at 0. Every time a resource is created or replaced, including at start-up, the counter goes up by one and the resource takes its value. A resource's **ETag** is that value as exactly **4 bytes**, big-endian. Clients treat it as opaque.

#### Preconditions

- **If-Match** present: fulfilled if any of its values equals the ETag of the target, or is empty and the target exists. Otherwise 4.12.
- **If-None-Match** present: fulfilled only if the target does not exist. Otherwise 4.12.

For POST the target is the path named in the request, not the child to be created.

#### GET

- No resource: 4.04.
- An `Accept` option whose value is not the resource's Content-Format (or the resource has none): 4.06.
- An `ETag` option equal to the current ETag: 2.03, with the `ETag` option only, and no payload.
- Otherwise: 2.05 with `ETag`, then `Content-Format` if the resource has one, then the content as payload.

```text
C: 44 01 7d 34 a1 b2 c3 d4 b7 73 65 6e 73 6f 72 73 04 74 65 6d 70
S: 64 45 7d 34 a1 b2 c3 d4 44 00 00 00 01 80 ff 32 32 2e 35
```

#### PUT

Store the payload under the path, with the request's Content-Format or none. 2.01 if the resource was new, 2.04 if replaced; no options, no payload. If the resource is new and the store already holds `max_resources`: 5.03.

```text
C: 44 03 7d 35 0b 0c 0d 0e b7 73 65 6e 73 6f 72 73 04 74 65 6d 70 10 ff 32 33 2e 30
S: 64 44 7d 35 0b 0c 0d 0e
```

(The request ends with `Content-Format: 0`, the byte `10`, then the payload `23.0`.)

#### POST

Create a **child** of the path. The server keeps a child counter, starting at 1. The new path is the request path plus one segment, the counter in decimal; if that path is taken, try the next number. The counter does not go back when a child is deleted. Respond 2.01 with one `Location-Path` option per segment of the new path. If the store is full: 5.03.

```text
C: 44 02 7d 36 0b 0c 0d 0f b3 6c 6f 67 ff 62 6f 6f 74
S: 64 41 7d 36 0b 0c 0d 0f 83 6c 6f 67 01 31
```

#### DELETE

Remove the resource if present. Always 2.02.

```text
C: 44 04 7d 37 0b 0c 0d 10 b3 6c 6f 67 01 31
S: 64 42 7d 37 0b 0c 0d 10
```

#### Discovery: `/.well-known/core`

GET returns the CoRE Link Format list of the stored resources, with `Content-Format: 40` and no `ETag`. The reserved paths are not listed. One link per resource, sorted by path (segments joined with `/`, compared as bytes), joined with commas:

```text
</log/1>;ct=0,</sensors/temp>;ct=0;rt="temperature-c"
```

- The target is `/` and the segments joined with `/`. In each segment, every byte other than `A-Z a-z 0-9 - . _ ~` is percent-encoded with upper-case hex.
- `;ct=N` if the resource has a Content-Format.
- `;rt="..."` if it has a resource type.

With no resources the response is 2.05 with `Content-Format: 40` and no payload. If the list is longer than 1024 bytes: 5.00. Query options are ignored.

```text
C: 44 01 00 09 01 02 03 04 bb 2e 77 65 6c 6c 2d 6b 6e 6f 77 6e 04 63 6f 72 65
S: 64 45 00 09 01 02 03 04 c1 28 ff 3c 2f 61 3e 3b 63 74 3d 30
```

(With one resource, `a`: the payload is `</a>;ct=0`.)

#### Delayed responses: `/delay/N`

A stand-in for a slow sensor. `N` is decimal milliseconds, 0 to 10000; anything else is 4.04, as is `delay` alone. GET answers 2.05 with `Content-Format: 0` and the payload `done`, no `ETag`, **N milliseconds after the request arrives**.

For a **CON** request:

- `N` ≤ 500: wait, then answer piggybacked.
- `N` > 500: send an Empty ACK no later than 500 ms after the request, then, at `N`, a separate **CON** response. Retransmit it as under Retransmission. An ACK with its MID finishes the exchange; an RST cancels it; after the last timeout, give up and log it.

For a **NON** request: send a NON response at `N`.

Two kinds of request are answered later: a CON with `N` > 500, and any NON to `/delay/N`. Each is **pending** from its arrival until its response has been acknowledged, reset or given up on (for NON, until it is sent). When `max_pending` requests are pending, a further request of either kind is answered 5.03 at once. A CON with `N` ≤ 500 is never counted or refused. A pending exchange never delays other requests.

```text
C: 44 01 00 0a 01 02 03 04 b5 64 65 6c 61 79 04 31 32 30 30
S: 60 00 00 0a
   (about 1.2 s after the request)
S: 44 45 xx xx 01 02 03 04 c0 ff 64 6f 6e 65
C: 60 00 xx xx
```

`xx xx` is the server's own Message ID. `c0` is `Content-Format: 0`.

#### Shutdown

On Ctrl-C (SIGINT) or SIGTERM the server stops accepting requests, ignoring new ones, but goes on handling ACKs and RSTs and sending pending responses. It exits with code 0 when nothing is pending, or after 3 seconds.

### Client rules

#### URIs

`coap://host[:port][/path][?query]`. The host is an IPv4 address, an IPv6 address in brackets, or a name to resolve. The port defaults to 5683. `coaps:`, a fragment (`#`) or anything else is a usage error.

Following section 6.4:

- If the host is a name, not an address, send it as `Uri-Host`. Never send `Uri-Port`.
- Resolve a name once and use one address: the first IPv4 address if there is one, else the first IPv6 address. (`localhost` often lists `::1` first, where an IPv4 server does not listen.)
- An empty path or `/` gives no `Uri-Path`. Otherwise each segment after the first `/` gives one `Uri-Path`, **including empty ones**: `/a/` has two.
- Each `&`-separated part of the query gives one `Uri-Query`.
- Percent-decode each segment and part **after** splitting. A segment or part that decodes to more than 255 bytes, or a segment that is `.` or `..`, is a usage error.

#### Sending

A request is a CON (or NON with `--non`) with a random starting MID, a 4-byte random token, and its options in number order. `--content-format` sends `Content-Format`; without it none is sent.

A CON request is retransmitted as described above until one of: an ACK with its MID, an RST with its MID, a response with its token, or no retransmissions left.

- **ACK with a response:** it is the answer only if both MID and token match.
- **Empty ACK:** stop retransmitting; wait up to `--timeout` for a separate response.
- **RST with its MID:** fail: "reset by peer", exit 3.
- **Retransmissions exhausted:** fail, exit 3.

A NON request is sent once; wait up to `--timeout`. If the response does not arrive, exit 3. An RST with the request's MID also fails with exit 3.

#### Matching a response

Only datagrams from the **destination address** count. A CON or NON carrying a response matches if its **token** matches. Then:

- CON with a matching token: send an Empty ACK with its MID, then use the response.
- CON with another token, or an Empty CON: send RST and keep waiting.
- NON with another token, or a malformed NON or ACK: ignore.
- A malformed CON: send RST and keep waiting.
- A matching response with an **unrecognized critical option**: if it is a CON send RST; in every case report the failure and exit 1.

#### Output

For a **2.xx** response the payload goes to standard output exactly, with nothing added. Standard error gets the status line, `2.05 Content`; then `etag <hex>` if there is an `ETag`; then `location /a/b` if there are `Location-Path` options (and `?q&r` for `Location-Query`).

For a **4.xx** or **5.xx** response, standard error gets `4.04 Not Found`, followed by `: diagnostic` when the response has a payload, and the exit code is 4. Nothing goes to standard output. An unknown code prints as `4.30 Unknown`.

```console
$ mote get coap://127.0.0.1:5683/sensors/temp
22.52.05 Content
etag 00000001
```

(The payload has no newline, so the status line follows it on a terminal.)

#### `discover`

GET `/.well-known/core` at the URI's host and port; the URI's path and query are ignored. Print each link of the payload on its own line, on standard output. Commas inside `<...>` or inside a quoted string do not separate links. Errors are as for `get`.

#### `ping`

Send an Empty CON, with the usual retransmissions. An RST with its MID is success: print `pong` on standard output and exit 0. If nothing comes back, exit 3. The path is ignored.

```text
C: 40 00 30 39
S: 70 00 30 39
```

### `decode`

Reads hex from standard input: pairs of hex digits, with any amount of whitespace between pairs, at most 65535 bytes. It applies only the [format errors](#format-errors) and the version check, not the server rules. It prints:

```text
<TYPE> <c.dd> <NAME> mid=<decimal> token=<hex, or ->
option <number> <Name> <value>          (one line per option, in order)
payload <hex>                           (only if there is one)
```

- `TYPE` is `CON`, `NON`, `ACK` or `RST`. `NAME` is `Empty`, the method, the response name from the table, or `Unknown`.
- `Name` is from the options table, or `Unknown`.
- The value depends on the number. **String** options print in double quotes, with printable ASCII as is, `"` and `\` preceded by `\`, and every other byte as `\x` and two hex digits. **uint** options of at most 4 bytes print in decimal. Everything else, including longer uints and unknown options, prints as lower-case hex, or `-` if empty.

```text
CON 0.01 GET mid=32052 token=a1b2c3d4
option 11 Uri-Path "sensors"
option 11 Uri-Path "temp"
```

An invalid input prints nothing on standard output and `mote: invalid message: <why>` on standard error, and exits 1.

### States

The server keeps state only per exchange:

```text
                 request (CON, fast)                      duplicate: resend reply
  (new) ───────────────────────────────▶ ANSWERED ◀───────────────┐
    │                                        └────────────────────┘
    │ request (CON, delay > 500)   send empty ACK
    └──────────────▶ WAITING ──── delay over, send CON ───▶ UNACKED ── ACK, RST or give up ──▶ done
                                                             │  ▲
                                                             └──┘ timeout: retransmit, double
```

A client has one exchange: **SENT** (retransmitting), then **ACKED** (empty ACK; waiting), then done.

| Client state | Response | Empty ACK | RST | Timeout |
|---|---|---|---|---|
| SENT | done | ACKED | fail | retransmit or fail |
| ACKED | done | ignore | fail | fail (`--timeout`) |

A CON that arrives when nothing is expected of it (a response with an unknown token, a request sent to a client) gets RST.

### Timing

| Name | Value |
|---|---|
| ACK_TIMEOUT | 2000 ms (`--ack-timeout`) |
| ACK_RANDOM_FACTOR | 1.5 |
| MAX_RETRANSMIT | 4 (`--max-retransmit`) |
| Piggyback window | 500 ms |
| EXCHANGE_LIFETIME | 247 s |
| Client response wait | 30 s (`--timeout`) |
| Shutdown grace | 3 s |

Messages can arrive in any order. CoAP has no keepalives; the ping is on demand.

### Example sessions

A client discovers, reads and updates a resource. The server was started with `--resource sensors/temp=22.5`. Bytes are hex; `"..."` annotations are the text of the payload.

```text
C→S  44 01 00 01 11 11 11 11 bb 2e 77 65 6c 6c 2d 6b 6e 6f 77 6e 04 63 6f 72 65
S→C  64 45 00 01 11 11 11 11 c1 28 ff 3c 2f 73 65 6e 73 6f 72 73 2f 74 65 6d 70 3e 3b 63 74 3d 30
                                          "</sensors/temp>;ct=0"
C→S  44 01 00 02 22 22 22 22 b7 73 65 6e 73 6f 72 73 04 74 65 6d 70
S→C  64 45 00 02 22 22 22 22 44 00 00 00 01 80 ff 32 32 2e 35                      "22.5"
C→S  44 03 00 03 33 33 33 33 b7 73 65 6e 73 6f 72 73 04 74 65 6d 70 10 ff 32 33 2e 30
S→C  64 44 00 03 33 33 33 33
C→S  44 01 00 04 44 44 44 44 44 00 00 00 01 77 73 65 6e 73 6f 72 73 04 74 65 6d 70
S→C  64 45 00 04 44 44 44 44 44 00 00 00 02 80 ff 32 33 2e 30                      "23.0"
C→S  44 01 00 05 55 55 55 55 44 00 00 00 02 77 73 65 6e 73 6f 72 73 04 74 65 6d 70
S→C  64 43 00 05 55 55 55 55 44 00 00 00 02                                  (2.03 Valid)
```

In the fourth request the client asks about its old copy (`ETag` 1), so it gets the new content; then about the new one, so it gets only 2.03.

### Annotated hex dumps

A request, `GET /sensors/temp`:

| Bytes | Field |
|---|---|
| `44` | version 1, type CON, TKL 4 |
| `01` | code 0.01 GET |
| `00 02` | Message ID 2 |
| `22 22 22 22` | token |
| `b7` | delta 11 (Uri-Path), length 7 |
| `73 65 6e 73 6f 72 73` | `sensors` |
| `04` | delta 0 (Uri-Path again), length 4 |
| `74 65 6d 70` | `temp` |

A response with options and payload:

| Bytes | Field |
|---|---|
| `64` | version 1, type ACK, TKL 4 |
| `45` | code 2.05 Content |
| `00 02` | the request's Message ID |
| `22 22 22 22` | the request's token |
| `44` | delta 4 (ETag), length 4 |
| `00 00 00 01` | ETag |
| `80` | delta 8 (4 + 8 = 12, Content-Format), length 0: value 0, text |
| `ff` | payload marker |
| `32 32 2e 35` | `22.5` |

An Empty ACK and an RST are just the header: `60 00 00 02` and `70 00 00 02`.

An extended delta: the 4.13 response carries `Size1`, number 60.

| Bytes | Field |
|---|---|
| `64 8d 00 07` | ACK, 4.13, Message ID 7 |
| `01 02 03 04` | token |
| `d2 2f` | delta 13 + 47 = 60, length 2 |
| `04 00` | 1024 |

### Error and edge-case examples

All against `mote serve --resource a=1`. Tokens are 4 bytes unless noted.

| Case | Client sends | Server does |
|---|---|---|
| Ping | `40 00 00 01` | `70 00 00 01` |
| Truncated header | `44 01 00` | nothing |
| Wrong version | `84 01 00 01 01 02 03 04` | nothing |
| TKL 9 in a CON | `49 01 00 02 01 02 03 04 05 06 07 08 09` | `70 00 00 02` |
| Marker, no payload | `44 03 00 03 01 02 03 04 b1 61 ff` | `70 00 00 03`; `a` is unchanged |
| Same error in a NON | `54 03 00 04 01 02 03 04 b1 61 ff` | nothing |
| Response sent to a server | `44 45 00 05 01 02 03 04` | `70 00 00 05` |
| ACK nobody waits for | `60 00 00 06` | nothing |
| Unknown method 0.09 | `44 09 00 07 01 02 03 04 b1 61` | `64 85 00 07 01 02 03 04` |
| Unknown critical option 9 | `44 01 00 08 01 02 03 04 90 21 61` | `64 82 00 08 01 02 03 04` (maybe a diagnostic) |
| Same in a NON | `54 01 00 09 01 02 03 04 90 21 61` | nothing |
| Unknown elective option 2 | `44 01 00 0a 01 02 03 04 20 91 61` | 2.05 as usual |
| `Uri-Path ".."` | `44 01 00 0b 01 02 03 04 b2 2e 2e` | `64 80 00 0b 01 02 03 04` |
| Proxy-Scheme | `44 01 00 0c 01 02 03 04 d4 1a 63 6f 61 70` | `64 a5 00 0c 01 02 03 04` |
| Accept 50 on a text resource | `44 01 00 0d 01 02 03 04 b1 61 61 32` | `64 86 00 0d 01 02 03 04` |
| Duplicate POST | the same datagram twice | the same response twice, one resource |

**Split and pipelined delivery:** a datagram is delivered whole or not at all, so nothing is split. Several requests may arrive before any response is read; each is answered on its own, and their responses carry their own MIDs and tokens.

## Behavior

Decoding:

- **R1** `decode` prints the header line: type, code, name, MID and token.
- **R2** `decode` prints options with their numbers, names and values, including extended deltas and lengths, and the payload.
- **R3** Every malformed input, and any version but 1, is rejected: message on stderr, nothing on stdout, exit 1.

Message layer:

- **R4** `serve` logs a line containing `listening on HOST:PORT`, the address it got, to standard error.
- **R5** An Empty CON is answered with RST; an Empty NON, ACK or RST is ignored.
- **R6** A short or wrong-version datagram is ignored; a malformed or unexpected CON is rejected with RST; a malformed NON or ACK is ignored. None of these stops the server.

Requests:

- **R7** GET answers 2.05 with ETag, Content-Format and payload, piggybacked with the request's MID and token; a missing resource is 4.04.
- **R8** An unknown method is 4.05; a `Uri-Path` of `.` or `..` is 4.00.
- **R9** PUT creates (2.01) or replaces (2.04); a full store is 5.03.
- **R10** POST creates a numbered child and returns `Location-Path`.
- **R11** DELETE answers 2.02, with or without the resource.
- **R12** Unrecognized critical options give 4.02 to a CON and nothing to a NON; elective ones are ignored; a bad length or a repeat counts as unrecognized.
- **R13** `Accept` mismatch is 4.06; an oversized payload is 4.13 with `Size1`; a proxy option is 5.05.
- **R14** A NON request gets a NON response with the server's own MID and the request's token.
- **R15** Duplicates are answered with the same bytes and not acted on again; a duplicate NON is ignored.
- **R16** `ETag` validation gives 2.03; `If-Match` and `If-None-Match` give 4.12 when not met.
- **R17** `/.well-known/core` lists the resources in link format.

Delayed responses:

- **R18** `/delay/N` answers piggybacked for `N` ≤ 500 and with an Empty ACK followed by a CON response otherwise; NON gets NON.
- **R19** A separate response is retransmitted with exponential back-off until ACK, RST or MAX_RETRANSMIT.
- **R20** Pending responses do not delay other requests; over `max_pending` gives 5.03.
- **R21** On SIGINT or SIGTERM, pending responses are delivered and the server exits 0.

Client:

- **R22** `get` builds the request from the URI as specified, and prints a piggybacked response as described, exit 0 or 4.
- **R23** A CON request is retransmitted unchanged with back-off; no answer, or RST, is exit 3.
- **R24** Separate and NON responses are accepted and acknowledged as specified; `--non` sends NON.
- **R25** Unrelated datagrams are rejected or ignored as specified and do not end the request.
- **R26** `put`, `post`, `delete` and their flags send the right options.
- **R27** `discover` prints one link per line; `ping` prints `pong`.

Configuration:

- **R28** The configuration file sets resources and parameters; flags override environment, which overrides the file.
- **R29** Invalid configuration or usage is exit 2, with a message on stderr.

## Limits and timeouts

| Limit | Value |
|---|---|
| Request and response payload | 1024 bytes |
| Token | 8 bytes |
| Stored resources | `max_resources` (128) |
| Pending delayed responses | `max_pending` (32) |
| Remembered messages | 1024, for 247 s |
| `decode` input | 65535 bytes |

A server on an open network is an **amplifier**: a small forged request can send a larger response to a victim (section 11.3). Listen on `127.0.0.1` while you learn.

## Errors and exit codes

| Code | Meaning |
|---|---|
| 0 | Success (2.xx) |
| 1 | Local failure: cannot bind, resolve or send; invalid input to `decode`; a response that had to be rejected |
| 2 | Usage or configuration error |
| 3 | No response, or reset by the peer |
| 4 | The server answered 4.xx or 5.xx |

Messages for errors go to standard error and start with `mote: `, except the response status lines.

## Acceptance criteria

- [ ] All stages of `draugr-harness 55` pass.
- [ ] `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
- [ ] No input makes the program panic.
- [ ] The codec has unit tests, and the server has a test over loopback.
