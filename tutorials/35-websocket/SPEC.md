# 35. WebSocket server and client: specification

## Scope

You build one program, `tether`, that is a WebSocket server and a command line WebSocket client. The server echoes each message, or passes it to every other client. The client sends the lines you type and prints what comes back.

The protocol is [RFC 6455](https://www.rfc-editor.org/rfc/rfc6455), as updated by [RFC 7936](https://www.rfc-editor.org/rfc/rfc7936), [RFC 8307](https://www.rfc-editor.org/rfc/rfc8307) and [RFC 8441](https://www.rfc-editor.org/rfc/rfc8441), with [errata](https://www.rfc-editor.org/errata/rfc6455) 3150, 3433 and 3473. This document says everything you need. Where it is stricter than the RFC, or makes a choice the RFC leaves open, it says so.

**Implemented:** the opening handshake on both sides; subprotocol negotiation; an `Origin` allow list; text and binary messages of any length up to a limit; all three length encodings; masking; fragmentation; UTF-8 checking; ping and pong; the closing handshake; timeouts; many clients at once; broadcast; a shutdown that says goodbye.

**Left out:**

- **TLS** (`wss://`). Traffic is in clear text. Put a TLS proxy in front if you need it; tutorial 52 builds one.
- **Extensions**, including [`permessage-deflate`](https://www.rfc-editor.org/rfc/rfc7692) compression. The server ignores what a client offers, so no extension is ever agreed.
- **WebSocket over HTTP/2** (RFC 8441) and HTTP/3.
- **HTTP features in the handshake**: authentication, cookies, redirects, proxies, and routing by path. Every path is accepted.
- **Sending fragmented messages.** `tether` sends each message as one frame. It must still *receive* fragments.

## Command line

```text
tether serve [--host <HOST>] [--port <PORT>] [--broadcast] [--max-clients <N>]
             [--max-message <BYTES>] [--queue <N>] [--timeout <SECS>]
             [--ping-interval <SECS>] [--origin <ORIGIN>]...
             [--subprotocol <NAME>]... [--config <FILE>]
tether connect <URL> [--origin <ORIGIN>] [--subprotocol <NAME>]...
             [--max-message <BYTES>] [--timeout <SECS>] [--config <FILE>]
tether --help | --version
```

| Command | Effect |
|---|---|
| `serve` | Run a WebSocket server until Ctrl-C |
| `connect` | Connect to `URL`, send standard input line by line, print the messages that arrive |

### URL

```text
ws://HOST[:PORT][/PATH][?QUERY]
```

`HOST` is a name, an IPv4 address, or an IPv6 address in brackets. The port defaults to **80**, the path to `/`. The scheme is matched without regard to case. Another scheme (including `wss`), a missing host, a port outside 1 to 65535, a `#fragment`, a `@`, a space or a control character is a usage error.

### Flags

| Flag | Commands | Environment variable | Default | Allowed |
|---|---|---|---|---|
| `--host` | `serve` | `TETHER_HOST` | `127.0.0.1` | IP address or host name |
| `--port` | `serve` | `TETHER_PORT` | `9001` | 0 to 65535; 0 lets the system choose |
| `--broadcast` | `serve` | `TETHER_BROADCAST` (`true` or `false`) | off | |
| `--max-clients` | `serve` | `TETHER_MAX_CLIENTS` | `64` | 1 to 1024 |
| `--queue` | `serve` | `TETHER_QUEUE` | `64` | messages, 1 to 4096 |
| `--ping-interval` | `serve` | `TETHER_PING_INTERVAL` | `30` | seconds, 0 (off) to 3600 |
| `--max-message` | both | `TETHER_MAX_MESSAGE` | `1048576` | bytes, 1 to 16777216 |
| `--timeout` | both | `TETHER_TIMEOUT` | `10` | seconds, 1 to 3600 |
| `--origin` | both | `TETHER_ORIGIN` | none | visible ASCII, no spaces or commas |
| `--subprotocol` | both | `TETHER_SUBPROTOCOL` | none | a [token](#tokens) |
| `--config` | both | `TETHER_CONFIG` | none | path to a TOML file |

On `serve`, `--origin` may be repeated and lists the origins that are allowed. On `connect` it is given once and sets the `Origin` header. `--subprotocol` may be repeated on both. In an environment variable, several values are separated by commas.

`serve` writes nothing to stdout. Logs and error messages go to stderr. `RUST_LOG` controls logging; without it, the level is `info` for `serve` and `warn` for `connect`.

## Configuration

`--config` (or `TETHER_CONFIG`) names a TOML file. No file is read unless one is named. A named file that cannot be read is an error.

```toml
# tether.toml
[server]
host = "127.0.0.1"
port = 9001
broadcast = false
max_clients = 64
queue = 64
ping_interval = 30
max_message = 1048576
timeout = 10
origins = ["http://127.0.0.1:8000"]
subprotocols = ["echo.v1"]

[client]
origin = "http://127.0.0.1:8000"
subprotocols = ["echo.v1"]
max_message = 1048576
timeout = 10
```

`serve` uses `[server]` and `connect` uses `[client]`. Both tables and every key are optional. An unknown table or key, a value of the wrong type, or a value outside the allowed range is an error.

For each setting, the first of these that is present wins: **flag, environment variable, configuration file, default**. A list is taken whole from one source; lists are never joined.

## Protocol

### Overview

WebSocket turns one TCP connection that began as HTTP into a two-way message channel.

1. The **client** opens a TCP connection. The server listens on port 80 by convention; `tether` uses **9001** so that no administrator rights are needed.
2. The client speaks first, with an HTTP/1.1 `GET` request that asks to upgrade ([RFC 6455 section 4.1](https://www.rfc-editor.org/rfc/rfc6455#section-4.1)).
3. The server answers `101 Switching Protocols`. **From the byte after that response, nothing is HTTP any more** ([section 4.2.2](https://www.rfc-editor.org/rfc/rfc6455#section-4.2.2)).
4. Both sides send **frames** whenever they like.
5. Either side sends a **Close** frame, the other answers with one, and the server closes the TCP connection ([section 7](https://www.rfc-editor.org/rfc/rfc6455#section-7)).

A **message** is what the application sends. A **frame** is how it travels: one message is one frame, or several. A **control frame** (Close, Ping, Pong) manages the connection and is not part of any message.

### The opening handshake

#### Request

`tether connect` sends exactly these lines, in this order:

```text
GET /chat HTTP/1.1\r\n
Host: 127.0.0.1:9001\r\n
Upgrade: websocket\r\n
Connection: Upgrade\r\n
Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n
Sec-WebSocket-Version: 13\r\n
Origin: http://127.0.0.1:8000\r\n
Sec-WebSocket-Protocol: chat.v2, chat.v1\r\n
\r\n
```

- The request target is the URL's path and query.
- `Host` is the host and port exactly as written in the URL; if the URL has no port, neither has `Host`.
- `Sec-WebSocket-Key` is **16 random bytes in base64** (24 characters, ending `==`). Choose new ones for every connection, from the system's random source.
- `Origin` is sent only with `--origin`.
- `Sec-WebSocket-Protocol` is sent only with `--subprotocol`: the names in order of preference, joined by `, `.

A server must accept far more than this: see below.

#### Grammar of a head

```abnf
request      = request-line *( field CRLF ) CRLF
response     = status-line  *( field CRLF ) CRLF
request-line = method SP target SP HTTP-version CRLF
status-line  = HTTP-version SP 3DIGIT SP [ reason ] CRLF
field        = name ":" OWS value OWS
name         = token
OWS          = *( SP / HTAB )
```

<a id="tokens"></a>A **token** is one or more of the letters, digits and ``!#$%&'*+-.^_`|~``.

- **Field names are case-insensitive.** Unknown fields are ignored.
- A value may be a list separated by commas, and a field may appear several times, which means the same as one list. `Connection: keep-alive, Upgrade` contains the token `Upgrade`.
- `websocket` in `Upgrade` and `upgrade` in `Connection` are matched without regard to case.

#### How the server handles a request

The server reads until the empty line, then applies these checks **in order**. The first that fails decides the answer.

| # | Check | Answer if it fails |
|---|---|---|
| 1 | The head, with its empty line, is at most 8192 bytes | `431` |
| 2 | Every line ends in CRLF; the request line has three parts separated by single spaces; the target starts with `/`; every field line has a token, then `:`, with no space before it; no line starts with a space or tab | `400` |
| 3 | The method is `GET` | `405` |
| 4 | The version is `HTTP/1.1` | `400` |
| 5 | There is exactly one `Host` | `400` |
| 6 | `Upgrade` contains `websocket` and `Connection` contains `upgrade` | `426` |
| 7 | There is exactly one `Sec-WebSocket-Version`, and it is `13` | `426` |
| 8 | There is exactly one `Sec-WebSocket-Key`, and it is valid base64 for exactly 16 bytes | `400` |
| 9 | If `--origin` was given and the request has an `Origin`, it equals one of the listed origins, ignoring ASCII case | `403` |

A request without `Origin` passes check 9. Browsers always send it, so this list stops other people's web pages from using your server through a visitor's browser ([section 10.2](https://www.rfc-editor.org/rfc/rfc6455#section-10.2)). It does not stop other programs, which can send any `Origin` they like.

#### Refusals

A refusal is exactly these bytes. The server then closes the connection (see [Closing after a failure](#closing-after-a-failure)).

```text
HTTP/1.1 400 Bad Request\r\n
Content-Length: 0\r\n
Connection: close\r\n
\r\n
```

`403 Forbidden` and `431 Request Header Fields Too Large` have the same two fields. `405` adds `Allow`:

```text
HTTP/1.1 405 Method Not Allowed\r\n
Allow: GET\r\n
Content-Length: 0\r\n
Connection: close\r\n
\r\n
```

`426` says which protocol and version it wants ([section 4.4](https://www.rfc-editor.org/rfc/rfc6455#section-4.4)):

```text
HTTP/1.1 426 Upgrade Required\r\n
Upgrade: websocket\r\n
Sec-WebSocket-Version: 13\r\n
Content-Length: 0\r\n
Connection: Upgrade, close\r\n
\r\n
```

#### Response

The accepting answer is exactly:

```text
HTTP/1.1 101 Switching Protocols\r\n
Upgrade: websocket\r\n
Connection: Upgrade\r\n
Sec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\n
Sec-WebSocket-Protocol: chat.v1\r\n
\r\n
```

The `Sec-WebSocket-Protocol` line is there only if a subprotocol was chosen. The server never sends `Sec-WebSocket-Extensions`.

**`Sec-WebSocket-Accept`** proves that the server understood the request:

1. Take the value of `Sec-WebSocket-Key` as text, without surrounding spaces. Do not decode it.
2. Append the fixed string `258EAFA5-E914-47DA-95CA-C5AB0DC85B11`.
3. Take the SHA-1 digest of the result (20 bytes).
4. Encode the digest in base64.

For the key `dGhlIHNhbXBsZSBub25jZQ==` the answer is `s3pPLMBiTxaQ9kYGzzhZRbK+xOo=` ([section 1.3](https://www.rfc-editor.org/rfc/rfc6455#section-1.3)). This is not security: anyone can compute it.

**Subprotocols** name the application protocol inside the messages. The server walks the client's list in order and chooses the first name that it was also given with `--subprotocol`. Names are compared byte for byte. If none matches, the response has no `Sec-WebSocket-Protocol` and the connection is still accepted.

#### How the client checks the response

The client reads until the empty line (at most 8192 bytes) and fails unless:

- the status line starts `HTTP/1.1 101`, followed by a space;
- `Upgrade` contains `websocket` and `Connection` contains `upgrade`;
- there is exactly one `Sec-WebSocket-Accept`, equal to the value computed from its own key;
- there is no `Sec-WebSocket-Extensions`;
- `Sec-WebSocket-Protocol` is absent, or appears once and names one of the offered subprotocols.

On failure it reports why, including the status line, closes the connection, sends no frame, and exits with status 1.

**Bytes after the empty line are frames.** They often arrive in the same read as the head, on either side. Do not lose them.

### Message format

Every frame has this layout ([section 5.2](https://www.rfc-editor.org/rfc/rfc6455#section-5.2)). All numbers are big-endian.

```text
 0                   1                   2                   3
 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1
+-+-+-+-+-------+-+-------------+-------------------------------+
|F|R|R|R| opcode|M| Payload len |    Extended payload length    |
|I|S|S|S|  (4)  |A|     (7)     |          (16 or 64)           |
|N|V|V|V|       |S|             |   if payload len==126 or 127  |
| |1|2|3|       |K|             |                               |
+-+-+-+-+-------+-+-------------+ - - - - - - - - - - - - - - - +
|     Extended payload length continued, if payload len == 127  |
+ - - - - - - - - - - - - - - - +-------------------------------+
|                               | Masking key, if MASK set to 1 |
+-------------------------------+-------------------------------+
| Masking key (continued)       |          Payload Data         |
+-------------------------------- - - - - - - - - - - - - - - - +
:                     Payload Data continued ...                :
+---------------------------------------------------------------+
```

| Offset | Field | Size | Values |
|---|---|---|---|
| byte 0, bit 7 (`0x80`) | FIN | 1 bit | 1 on the last frame of a message |
| byte 0, bits 6 to 4 | RSV1 to RSV3 | 3 bits | always 0 |
| byte 0, bits 3 to 0 | opcode | 4 bits | see [Opcodes](#opcodes) |
| byte 1, bit 7 (`0x80`) | MASK | 1 bit | 1 from client to server, 0 from server to client |
| byte 1, bits 6 to 0 | payload len | 7 bits | 0 to 125: the length. 126: the next 2 bytes are the length. 127: the next 8 bytes are |
| byte 2 | extended length | 0, 2 or 8 bytes | unsigned; in the 8-byte form the top bit is 0 |
| after the length | masking key | 0 or 4 bytes | present exactly when MASK is 1 |
| after the key | payload | length bytes | masked when MASK is 1 |

The length counts the payload only, not the key.

**The shortest length form must be used.** 0 to 125 go in the 7 bits, 126 to 65535 in the 16-bit form, larger values in the 64-bit form. `tether` rejects a longer form than needed.

#### Masking

A client hides the payload of every frame with a 4-byte key ([section 5.3](https://www.rfc-editor.org/rfc/rfc6455#section-5.3)). Byte `i` of the masked payload is byte `i` of the original XOR byte `i mod 4` of the key. Applying the same operation again removes the mask. `i` starts at 0 in each frame.

- The client chooses a **new, random key for every frame**, from the system's random source. A predictable key lets a hostile web page choose the bytes that appear on the wire and confuse proxies ([section 10.3](https://www.rfc-editor.org/rfc/rfc6455#section-10.3)).
- A server **rejects an unmasked frame**, and never masks what it sends.
- A client **rejects a masked frame** ([section 5.1](https://www.rfc-editor.org/rfc/rfc6455#section-5.1)).

### Framing

A frame ends where its length says. There is no delimiter. So:

- One frame may arrive in any number of reads, split anywhere, even inside the length or the key.
- One read may hold many frames, or the handshake head followed by frames.
- **A frame header is judged as soon as it has arrived.** A frame that will be rejected (wrong bits, bad length, too large) is rejected without waiting for its payload.

The largest **message** is `--max-message` bytes: the sum of the payloads of its frames. A frame that would take a message past the limit is a failure with code 1009. Never allocate memory for a length you have only been told and have not checked. Control frames do not count towards a message.

### Opcodes

| Opcode | Name | Kind | Payload |
|---|---|---|---|
| `0x0` | continuation | data | more of the message in progress |
| `0x1` | text | data | UTF-8 |
| `0x2` | binary | data | any bytes |
| `0x3` to `0x7` | reserved | data | a failure |
| `0x8` | close | control | empty, or a 2-byte code and a UTF-8 reason |
| `0x9` | ping | control | 0 to 125 bytes |
| `0xA` | pong | control | 0 to 125 bytes |
| `0xB` to `0xF` | reserved | control | a failure |

A **control frame** has a payload of at most 125 bytes and FIN set ([section 5.5](https://www.rfc-editor.org/rfc/rfc6455#section-5.5)).

#### Text (`0x1`) and binary (`0x2`)

```text
C: 81 85 37 fa 21 3d 7f 9f 4d 51 58      text "Hello", masked
S: 81 05 48 65 6c 6c 6f                  the echo, unmasked
C: 82 83 37 fa 21 3d 37 05 23            binary 00 ff 02
S: 82 03 00 ff 02
```

The payload of a text message must be valid UTF-8 ([section 5.6](https://www.rfc-editor.org/rfc/rfc6455#section-5.6)). It is the **whole message** that must be valid: a frame may end in the middle of a character. A server must check a message no later than when it is complete, and may fail earlier, as soon as the bytes can no longer become valid. The failure code is **1007**.

#### Fragments and continuation (`0x0`)

A message of several frames is ([section 5.4](https://www.rfc-editor.org/rfc/rfc6455#section-5.4)):

1. one frame with FIN 0 and opcode text or binary;
2. any number of frames with FIN 0 and opcode continuation;
3. one frame with FIN 1 and opcode continuation.

The first frame sets the type. Any fragment may be empty. **Control frames may come between the fragments**, and are handled at once. A new text or binary frame while a message is in progress is a failure, as is a continuation frame when none is.

```text
C: 01 83 37 fa 21 3d 7f 9f 4d            text, FIN 0: "Hel"
C: 89 80 37 fa 21 3d                     ping in between
S: 8a 00                                 pong, at once
C: 80 82 37 fa 21 3d 5b 95               continuation, FIN 1: "lo"
S: 81 05 48 65 6c 6c 6f                  "Hello", as one frame
```

#### Ping (`0x9`) and pong (`0xA`)

Whoever receives a ping sends back a pong **with the same payload**, as soon as it can ([sections 5.5.2 and 5.5.3](https://www.rfc-editor.org/rfc/rfc6455#section-5.5.2)). A pong that nobody asked for is allowed and ignored. No pings are sent or answered after a Close frame has been sent.

```text
C: 89 85 37 fa 21 3d 7f 9f 4d 51 58      ping "Hello"
S: 8a 05 48 65 6c 6c 6f                  pong "Hello"
```

#### Close (`0x8`)

The payload is empty, or a **status code** as a 2-byte number followed by a reason in UTF-8 ([section 5.5.1](https://www.rfc-editor.org/rfc/rfc6455#section-5.5.1)). A payload of 1 byte is a failure (1002). A reason that is not UTF-8 is a failure (1007).

| Code | Meaning | May arrive in a frame |
|---|---|---|
| 1000 | normal end | yes |
| 1001 | going away: shutting down, or giving up on a silent peer | yes |
| 1002 | protocol error | yes |
| 1003 | a type of data that cannot be accepted | yes |
| 1004 | reserved | no |
| 1005 | stands for "the Close had no code" | no, never sent |
| 1006 | stands for "there was no Close" | no, never sent |
| 1007 | data does not match its type, such as bad UTF-8 | yes |
| 1008 | policy violation | yes |
| 1009 | message too big | yes |
| 1010 | client: the server did not agree a needed extension | yes |
| 1011 | unexpected condition | yes |
| 1012 to 1014 | service restart, try again later, bad gateway ([registry](https://www.iana.org/assignments/websocket/websocket.xhtml)) | yes |
| 1015 | stands for "TLS failed" | no, never sent |
| 3000 to 4999 | libraries, frameworks and private use | yes |
| all others | | no |

A code that may not arrive in a frame is a failure (1002).

**Answering a Close.** An endpoint that receives a Close and has not sent one answers with a Close holding the same code and no reason, or an empty one if it received an empty one.

```text
C: 88 82 37 fa 21 3d 34 12               close 1000
S: 88 02 03 e8                           close 1000, then the server closes TCP
```

**Starting a Close.** After sending a Close, an endpoint sends no more data. It discards data that still arrives, waits for the answering Close, and then ends the connection. The server closes TCP first ([section 7.1.1](https://www.rfc-editor.org/rfc/rfc6455#section-7.1.1)); the client waits for that.

A partly received message is discarded when a Close arrives.

### Failing a connection

When a peer breaks the rules, send a Close with the code below and **no reason**, then drop the connection ([section 7.1.7](https://www.rfc-editor.org/rfc/rfc6455#section-7.1.7)). Process nothing that follows.

| Violation | Code |
|---|---|
| RSV bit set | 1002 |
| Reserved opcode | 1002 |
| Wrong masking for the direction | 1002 |
| Control frame with FIN 0, or longer than 125 | 1002 |
| Length not in its shortest form, or top bit of the 64-bit length set | 1002 |
| Continuation with no message in progress, or a new data frame inside one | 1002 |
| Close payload of 1 byte, or a code that may not be sent | 1002 |
| Text message or close reason that is not UTF-8 | 1007 |
| Message over `--max-message` | 1009 |

If one frame header breaks several rules, any 1002 rule wins over 1009. A server's failure frame is, for example, `88 02 03 ea` (1002), `88 02 03 ef` (1007), `88 02 03 f1` (1009).

#### Closing after a failure

If you close a socket while bytes you have not read are waiting, the system resets the connection, and the peer may never see your Close or your HTTP refusal. So: send it, shut down your **sending** half, read and discard until the peer closes or **2 seconds** pass, then close.

### States

| State | Accepts | Moves to |
|---|---|---|
| Connecting | the handshake head | Open, on `101`; Closed, on refusal or timeout |
| Open | data, ping, pong, close | Closing, on sending a Close; Closed, on receiving one (after answering) |
| Closing | close (data is discarded, pings unanswered) | Closed, on the answering Close, EOF, or 2 seconds |
| Closed | nothing | |

An end of stream in the Open state, without a Close, ends the connection. It is not answered with anything.

A server connection is also in one of two message states, **idle** or **inside a message** (of type text or binary), which decides what a continuation or a new data frame means.

### Timing

- **Handshake.** The server gives a connection `--timeout` seconds, from accepting it, to send its whole head. Then it closes without a response. The client uses `--timeout` for connecting and for receiving the response head.
- **Writes** that cannot make progress for `--timeout` seconds end the connection.
- **Keepalive.** If nothing at all arrives for `--ping-interval` seconds, the server sends a ping with an empty payload (`89 00`). If still nothing arrives for another interval, it sends a Close with code 1001 and ends the connection. Any bytes received restart the wait. There is no other idle limit once a connection is open.
- **The client** sends no pings, and waits for messages as long as the connection lives. It only answers.
- **Order.** Frames on one connection are processed in the order they arrive, and messages are delivered in that order.

### Broadcast

With `--broadcast`, a complete data message from one client is sent to **every other open client**, with the same type, as one frame. The sender receives nothing. Without it, the message goes back to the sender only. Control frames are never passed on.

Each client has a queue of at most `--queue` messages waiting to be written. In broadcast mode, a client whose queue is full when a message arrives for it is **disconnected** (the TCP connection is closed, with no Close frame), so that one slow reader cannot hold up the others. In echo mode, the server simply stops reading from a client until its queue has room.

### The client

`tether connect URL`, once the handshake succeeds:

- Each line of standard input becomes one **text** message, without its LF or CR LF. An empty line is an empty message. A last line without LF is sent too.
- Each text message that arrives is written to stdout followed by LF. A binary message is written as its bytes, with nothing added. Output is flushed after every message.
- Lines are sent as they are typed, and messages printed as they arrive, at the same time.
- At the **end of standard input**, or on **Ctrl-C**, the client sends a Close with code 1000 (Ctrl-C: 1001), keeps printing data messages that arrive before the server's Close, waits for the server to close TCP (at most 2 seconds after its Close), and exits with status 0. If no Close arrives within `--timeout` seconds, the status is 1.
- When the **server** closes, the client answers, waits as above, and exits: status 0 if the code was 1000, 1001 or absent, otherwise status 1 with the code and reason on stderr.
- If the connection ends without a Close, or the server breaks a rule, the status is 1. A rule broken by the server is answered with a masked Close as in [Failing a connection](#failing-a-connection).
- A line that is not UTF-8, or longer than `--max-message`, is not sent: the client reports it, closes with code 1000, and exits with status 1.

### Example sessions

A complete session against `tether serve`. `C:` is the client, `S:` the server. Text lines show the handshake; hex shows frames.

```text
C: GET /chat HTTP/1.1\r\n
C: Host: 127.0.0.1:9001\r\n
C: Upgrade: websocket\r\n
C: Connection: Upgrade\r\n
C: Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n
C: Sec-WebSocket-Version: 13\r\n
C: \r\n
S: HTTP/1.1 101 Switching Protocols\r\n
S: Upgrade: websocket\r\n
S: Connection: Upgrade\r\n
S: Sec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\n
S: \r\n
C: 81 85 37 fa 21 3d 7f 9f 4d 51 58
S: 81 05 48 65 6c 6c 6f
C: 89 80 5a 5a 5a 5a
S: 8a 00
C: 88 82 37 fa 21 3d 34 12
S: 88 02 03 e8
(the server closes the connection)
```

Byte by byte, the client's text frame:

| Bytes | Field | Meaning |
|---|---|---|
| `81` | FIN, RSV, opcode | FIN 1, RSV 0, opcode 1: a whole text message |
| `85` | MASK, length | MASK 1, length 5 |
| `37 fa 21 3d` | masking key | |
| `7f 9f 4d 51 58` | payload | `7f^37`=`H`, `9f^fa`=`e`, `4d^21`=`l`, `51^3d`=`l`, `58^37`=`o` |

The server's text frame: `81` (as above), `05` (MASK 0, length 5), `48 65 6c 6c 6f` (`Hello`).

The ping: `89` (FIN 1, opcode 9), `80` (MASK 1, length 0), `5a 5a 5a 5a` (key, with nothing to hide). The pong: `8a` (FIN 1, opcode 10), `00`.

The client's close: `88` (FIN 1, opcode 8), `82` (MASK 1, length 2), the key, then `34 12`, which is `03 e8` (1000) masked. The server's: `88 02 03 e8`.

The fragments from [above](#fragments-and-continuation-0x0): `01` is FIN 0, opcode 1; `83` is MASK 1, length 3. `80` is FIN 1, opcode 0; `82` is MASK 1, length 2.

#### The longer length forms

A binary message of 256 bytes from the server:

```text
S: 82 7e 01 00 ...256 bytes
```

`82` binary with FIN; `7e` is 126, so two bytes of length follow; `01 00` is 256.

A binary message of 65536 bytes from a client:

```text
C: 82 ff 00 00 00 00 00 01 00 00 37 fa 21 3d ...65536 masked bytes
```

`ff` is MASK 1 and 127, so eight bytes of length follow (`0x10000`), then the key.

### Error and edge-case examples

Handshake:

```text
C: GET / HTTP/1.1\r\nHost: x\r\n\r\n                       426  (a plain web request)
C: POST / HTTP/1.1\r\nHost: x\r\n\r\n                      405
C: GET / HTTP/1.0\r\nHost: x\r\n\r\n                       400
C: GET / HTTP/1.1\r\n\r\n                                  400  (no Host)
C: (a valid request with Sec-WebSocket-Version: 8)         426
C: (a valid request with Sec-WebSocket-Key: abc)           400
C: (9000 bytes of header)                                  431
```

Frames, after a successful handshake:

```text
C: 81 05 48 65 6c 6c 6f               unmasked          S: 88 02 03 ea
C: c1 80 00 00 00 00                  RSV1 set          S: 88 02 03 ea
C: 83 80 00 00 00 00                  opcode 3          S: 88 02 03 ea
C: 09 80 00 00 00 00                  ping with FIN 0   S: 88 02 03 ea
C: 89 fe 00 7e ...                    ping of 126       S: 88 02 03 ea
C: 81 fe 00 05 ...                    5 as 16 bits      S: 88 02 03 ea
C: 80 80 00 00 00 00                  lone continuation S: 88 02 03 ea
C: 81 81 00 00 00 00 ff               bad UTF-8         S: 88 02 03 ef
C: 88 81 00 00 00 00 03               1-byte close      S: 88 02 03 ea
C: 88 82 00 00 00 00 03 ed            close 1005        S: 88 02 03 ea
C: 82 ff 00 00 00 00 7f ff ff ff ...  too big           S: 88 02 03 f1   (at once)
```

**Truncated:** a client sends `81 85 37 fa` and closes. The server sends nothing.

**Split delivery.** This is the single frame "Hello":

```text
C: 81
   (pause)
C: 85 37 fa
   (pause)
C: 21 3d 7f 9f
   (pause)
C: 4d 51 58
S: 81 05 48 65 6c 6c 6f
```

**Several in one read.** A client may send its head and two frames in one write. It receives the `101` response and then two echoes, in order.

**Out of state.** After the server receives a Close, it answers it and processes nothing more, even a frame already in its buffer.

## Behavior

- **R1.** `--help` and `--version` work and exit with status 0. The help of `tether`, `serve` and `connect` lists their flags.
- **R2.** Once listening, `serve` logs `listening on HOST:PORT` with the address it bound. A port it cannot bind is reported with the address, and the exit status is 1.
- **R3.** Requests are checked and refused as in [How the server handles a request](#how-the-server-handles-a-request) and [Refusals](#refusals).
- **R4.** A valid request is answered as in [Response](#response).
- **R5.** Subprotocols are chosen and origins checked as described.
- **R6.** Text and binary messages in one frame are echoed with the same type.
- **R7.** All three length forms are read and written, frames may arrive split or together, and `--max-message` is enforced.
- **R8.** Broken frames fail the connection with 1002, as in [Failing a connection](#failing-a-connection).
- **R9.** Fragmented messages are reassembled, with control frames between the fragments.
- **R10.** Invalid UTF-8 in a text message or close reason fails with 1007.
- **R11.** The closing handshake and status codes are as in [Close](#close-0x8).
- **R12.** Pings are answered with their payload; unsolicited pongs are ignored.
- **R13.** The handshake deadline and the keepalive are as in [Timing](#timing).
- **R14.** Connections are served at the same time. Over `--max-clients` (counting connections from the moment they are accepted), a new one is closed without any data. A connection that ends frees its place.
- **R15.** `--broadcast` works as in [Broadcast](#broadcast), including the queue limit.
- **R16.** On Ctrl-C (SIGINT) the server stops accepting, closes connections still in the handshake, sends every open one a Close with code 1001, waits at most 2 seconds for the answers, and exits with status 0.
- **R17.** `connect` performs the handshake as described, with a new key each time, and checks the response.
- **R18.** `connect` sends and receives messages and closes as in [The client](#the-client), masking every frame with a new key.
- **R19.** `connect` handles the server's Close, pings, fragments and broken rules as described, and its exit status says how the session ended.
- **R20.** Settings follow the precedence and validation in [Configuration](#configuration).
- **R21.** The server logs, at `info`, each connection opened and closed with the peer's address, and at `warn` each refusal and failure with its reason. No error on one connection stops the server.

## Limits and timeouts

| Limit | Value |
|---|---|
| Handshake head, either side | 8192 bytes |
| Control frame payload | 125 bytes |
| Message | `--max-message`, default 1 MiB |
| Clients | `--max-clients`, default 64 |
| Messages queued per client | `--queue`, default 64 |
| Handshake, connect, blocked write | `--timeout`, default 10 s |
| Keepalive | `--ping-interval`, default 30 s |
| Waiting for the answering Close, or draining | 2 s |

Memory per connection must be bounded by a small multiple of `--max-message` times `--queue`, whatever the peer sends. Fragments that are empty must not make it grow.

## Errors and exit codes

| Status | Meaning | Examples |
|---|---|---|
| 0 | Success | server stopped on Ctrl-C; client closed normally |
| 1 | The network or the peer | cannot bind or connect; refused handshake; connection lost; abnormal close |
| 2 | Something is wrong with what you gave the program | unknown flag, bad URL, value out of range, bad configuration |

Error messages go to standard error, say what was being attempted, and never include a Rust panic.

## Acceptance criteria

- `cargo run -p draugr-harness -- 35 --bin <path to tether>` passes every stage.
- A browser's `new WebSocket("ws://127.0.0.1:9001/")` can send and receive with your server.
- `tether connect` can talk to `tether serve`, and to another WebSocket echo server.
- Unit tests cover the handshake checks, the accept value, frame parsing and writing at each length boundary, masking, reassembly and close codes.
- Integration tests run server and client over loopback ports chosen by the system.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
- No `unwrap`, `expect` or panic is reachable from input or I/O.
