# 60. HTTP/2 server: specification

## Scope

You build `weft`, a web server that speaks HTTP/2. It serves the files of one directory and echoes the bodies posted to `/echo`, over cleartext TCP or TLS. Many requests travel over one connection at the same time.

HTTP/2 is [RFC 9113](https://www.rfc-editor.org/rfc/rfc9113). Its header compression, HPACK, is [RFC 7541](https://www.rfc-editor.org/rfc/rfc7541). What methods, status codes and fields mean is [RFC 9110](https://www.rfc-editor.org/rfc/rfc9110). You do not need to open them: this document says everything you have to implement, and links them for further reading.

**Implemented:** all frame layouts; the connection preface and settings; HPACK decoding in full, with Huffman codes and the dynamic table; a simple HPACK encoder; stream states; flow control in both directions; `GET`, `HEAD` and `POST /echo`; request trailers; connection and stream errors; limits against abusive clients; TLS with ALPN `h2`; graceful shutdown.

**Left out:**

- **The HTTP/1.1 upgrade** to `h2c`. RFC 9113 [section 3.1](https://www.rfc-editor.org/rfc/rfc9113#section-3.1) deprecates it. Cleartext clients must use *prior knowledge*.
- **Server push** (`PUSH_PROMISE`). Browsers have dropped it.
- **Priorities.** RFC 9113 [section 5.3](https://www.rfc-editor.org/rfc/rfc9113#section-5.3) deprecates the old scheme. `PRIORITY` frames are checked and ignored.
- **`CONNECT`**, interim `1xx` responses, `Expect: 100-continue`, ranges, conditional requests and compression of bodies.
- **Dynamic indexing and Huffman codes in responses.** A server may encode as simply as it likes.
- **Host and `:authority` comparison.** RFC 9113 asks a server to treat a disagreement as malformed; `weft` ignores both.
- **Waiting for `SETTINGS` acknowledgements**, and detecting a client that overruns the windows `weft` gave it.
- **The two-step `GOAWAY`** that RFC 9113 [section 6.8](https://www.rfc-editor.org/rfc/rfc9113#section-6.8) recommends for shutdown. `weft` sends one.
- **The TLS 1.2 cipher suite rules** beyond what `rustls` already does.

The command line, the limits, the wording of responses and the exact bytes of response headers are this tutorial's own rules. So are choices where the RFC allows several behaviors; they are marked *(our choice)*.

## Command line

```text
weft serve --root <DIR> [--listen <ADDR>] [--max-streams <N>] [--max-header-list <BYTES>]
           [--max-body <BYTES>] [--max-connections <N>] [--idle-timeout <SECS>]
           [--preface-timeout <SECS>] [--grace <SECS>] [--no-date]
           [--tls-cert <FILE> --tls-key <FILE>] [--config <FILE>]
weft decode [--table-size <N>] <HEX>...
weft frames <FILE>
weft --help | --version
```

| Flag of `serve` | Meaning | Environment | Default | Allowed |
|---|---|---|---|---|
| `--root` | Directory to publish | `WEFT_ROOT` | none (required) | a directory |
| `--listen` | Address and port | `WEFT_LISTEN` | `127.0.0.1:8080` | `ip:port`; port 0 lets the system choose |
| `--max-streams` | Streams open at once on a connection | `WEFT_MAX_STREAMS` | `100` | 1 to 1000 |
| `--max-header-list` | Largest decoded request header list | `WEFT_MAX_HEADER_LIST` | `16384` | 64 to 1048576 |
| `--max-body` | Largest request body | `WEFT_MAX_BODY` | `1048576` | 0 to 1073741824 |
| `--max-connections` | Connections served at once | `WEFT_MAX_CONNECTIONS` | `128` | 1 to 10000 |
| `--idle-timeout` | Seconds without progress before closing | `WEFT_IDLE_TIMEOUT` | `60` | 1 to 3600 |
| `--preface-timeout` | Seconds for a new connection to introduce itself | `WEFT_PREFACE_TIMEOUT` | `10` | 1 to 3600 |
| `--grace` | Seconds to finish responses after Ctrl-C | `WEFT_GRACE` | `5` | 0 to 3600 |
| `--no-date` | Leave the `date` field out of responses | `WEFT_NO_DATE` | off | `true` or `false` |
| `--tls-cert` | PEM certificate chain | `WEFT_TLS_CERT` | none | a path |
| `--tls-key` | PEM private key | `WEFT_TLS_KEY` | none | a path |
| `--config` | TOML file | `WEFT_CONFIG` | none | a path |

`--tls-cert` and `--tls-key` come together: one without the other is an error. With both, `weft` speaks TLS only; without them, cleartext only.

`serve` writes nothing to standard output. It logs to standard error, at level `info` unless `RUST_LOG` says otherwise. Once it is listening, one log line contains `listening on ` followed by the address.

## Configuration

`--config` names a TOML file. No file is read unless one is named.

```toml
# weft.toml
[server]
root = "public"
listen = "127.0.0.1:8080"
max_streams = 100
max_header_list = 16384
max_body = 1048576
max_connections = 128
idle_timeout = 60
preface_timeout = 10
grace = 5
date = true          # false is the same as --no-date

[tls]                # optional
cert = "certs/server.pem"
key = "certs/server.key"
```

For each setting the first that is present wins: **flag, environment variable, configuration file, default**. An unknown table or key, a wrong type or a value out of range is an error. Relative paths are relative to the directory `weft` runs in.

## The `frames` subcommand

`weft frames FILE` prints one line for each HTTP/2 frame in a file of captured bytes. If the file starts with the 24-byte [client preface](#the-connection-preface), the first line is `preface` and frames follow it.

```text
<TYPE> stream=<id> length=<n> flags=<flags><details>
```

- `TYPE` is the name from the [frame types](#frame-types) table, or `UNKNOWN(0x..)` with two hex digits.
- `flags` lists the set flags that are defined for this type, lowest bit first, joined by `|`, or `-` if there are none. Undefined bits are not shown; an unknown type always has `-`.
- `details` depend on the type, each part preceded by a space:

| Type | Details |
|---|---|
| `SETTINGS` | `NAME=value` for each setting, in order; an unknown identifier is `0x<hex>=value` |
| `WINDOW_UPDATE` | `increment=<n>` |
| `RST_STREAM` | `error=<name>` |
| `GOAWAY` | `last_stream=<id> error=<name>` |
| `PING` | `data=<16 hex digits>` |

An error code without a name prints as `0x<hex>` (lowercase, no padding). A payload of the wrong size for its type gets no details.

If the file ends inside a frame, the complete frames are printed, then `weft` reports an error containing `truncated` and exits 1. Nothing else about the frames is checked.

## The `decode` subcommand

`weft decode HEX...` decodes HPACK header blocks. Each argument is one block, written as hex digits (white space between pairs is allowed). The blocks are decoded **in order with one dynamic table**, as on a connection.

For each block it prints every field as `name: value`, then a line with the state of the dynamic table:

```console
$ weft decode 828684410f7777772e6578616d706c652e636f6d
:method: GET
:scheme: http
:path: /
:authority: www.example.com
table: 57 octets, 1 entries
```

In names and values, a byte outside `0x20` to `0x7E`, and the backslash, print as `\x` and two lowercase hex digits.

`--table-size N` (default 4096, 0 to 65536) is the largest size the table may have, and its size at the start.

A block that cannot be decoded ends the program with exit code 1 and a message containing `decoding error`. Fields of earlier blocks have already been printed. An argument that is not hex is a usage error (exit 2).

## Protocol

### Overview

There are two roles. The **server** listens on TCP. The standard ports are 80 (cleartext) and 443 (TLS), which need administrator rights on most systems, so `weft` uses **8080**. The **client** connects and speaks first.

A connection carries many **streams**. A stream is one request and its response, identified by a number. Everything is sent in **frames**, and frames of different streams may be interleaved, which is how many responses travel at once.

```text
client                                              server
  |  24-byte preface, SETTINGS  ------------------->  |
  |  <-------------------  SETTINGS, SETTINGS (ACK)   |
  |  SETTINGS (ACK)  ------------------------------>  |
  |  HEADERS stream 1 (a request)  ---------------->  |
  |  HEADERS stream 3 (another one)  -------------->  |
  |  <------------------------  HEADERS, DATA  (3)    |
  |  <------------------------  HEADERS, DATA  (1)    |
  |  GOAWAY  -------------------------------------->  |
  |  <-------------------------------------  GOAWAY   |
```

Either side ends a connection by sending `GOAWAY` and closing TCP.

### The connection preface

A client that already knows the server speaks HTTP/2 (**prior knowledge**, or ALPN over TLS) starts with these 24 bytes, then a `SETTINGS` frame:

```text
"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n"
50 52 49 20 2a 20 48 54 54 50 2f 32 2e 30 0d 0a 0d 0a 53 4d 0d 0a 0d 0a
```

It looks like an HTTP/1.1 request on purpose, so that an old server rejects it instead of misreading what follows.

- `weft` reads the preface first and sends nothing until all 24 bytes have matched. At the **first byte that differs** it closes, without sending anything *(our choice)*.
- Then it sends its own preface, which is a `SETTINGS` frame, **without waiting** for the client's `SETTINGS`.
- The client's first frame must be a `SETTINGS` frame without the `ACK` flag. Anything else is a connection error `PROTOCOL_ERROR`.

The server's preface is always these two settings, in this order:

```text
00 00 0c 04 00 00 00 00 00   SETTINGS, 12 bytes, stream 0
00 03 00 00 00 64            MAX_CONCURRENT_STREAMS = --max-streams (100)
00 06 00 00 40 00            MAX_HEADER_LIST_SIZE = --max-header-list (16384)
```

### Frame layout

Every frame is a 9-byte header followed by `length` bytes of payload. All numbers are big-endian.

```text
 0                   1                   2                   3
 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1
+-----------------------------------------------+---------------+
|                 Length (24)                   |   Type (8)    |
+---------------+-------------------------------+---------------+
|   Flags (8)   |R|          Stream Identifier (31)             |
+---------------+-+---------------------------------------------+
|                 Stream Identifier, continued  |  Payload ...  |
+-----------------------------------------------+---------------+
```

| Offset | Size | Field | Meaning |
|---|---|---|---|
| 0 | 3 | Length | Bytes of payload, not counting these 9 |
| 3 | 1 | Type | See below |
| 4 | 1 | Flags | Bits whose meaning depends on the type. Undefined bits are ignored on receipt and sent as 0 |
| 5 | 4 | R + Stream Identifier | The top bit is reserved: ignore it on receipt, send 0. Stream 0 means the whole connection |

**Framing.** A frame ends `9 + length` bytes after it began. One read may bring part of a header, or several frames. `weft` accepts payloads of up to **16384** bytes, the protocol's default maximum. A header announcing more is a connection error `FRAME_SIZE_ERROR`, raised **without waiting for the payload**. `weft` also never sends a frame with more than 16384 bytes of payload.

### Frame types

| Type | Name | Flags | Stream | Payload |
|---|---|---|---|---|
| `0x00` | `DATA` | `END_STREAM` `0x1`, `PADDED` `0x8` | not 0 | body bytes |
| `0x01` | `HEADERS` | `END_STREAM` `0x1`, `END_HEADERS` `0x4`, `PADDED` `0x8`, `PRIORITY` `0x20` | not 0 | header block fragment |
| `0x02` | `PRIORITY` | none | not 0 | 5 bytes |
| `0x03` | `RST_STREAM` | none | not 0 | error code (4) |
| `0x04` | `SETTINGS` | `ACK` `0x1` | 0 | entries of 6 bytes |
| `0x05` | `PUSH_PROMISE` | `END_HEADERS` `0x4`, `PADDED` `0x8` | not 0 | only a server may send it |
| `0x06` | `PING` | `ACK` `0x1` | 0 | 8 bytes |
| `0x07` | `GOAWAY` | none | 0 | last stream (4), error code (4), debug data |
| `0x08` | `WINDOW_UPDATE` | none | any | increment (4) |
| `0x09` | `CONTINUATION` | `END_HEADERS` `0x4` | not 0 | header block fragment |

A frame of **any other type is ignored** (except inside a [header block](#header-blocks)). A frame of a known type on the wrong kind of stream (stream 0 where it says "not 0", or the reverse) is a connection error `PROTOCOL_ERROR`.

### Errors

A **connection error** ends the connection. `weft` sends `GOAWAY`, then closes. A **stream error** ends one stream: `weft` sends `RST_STREAM` for it, and the connection goes on.

| Code | Name | Used for |
|---|---|---|
| `0x00` | `NO_ERROR` | orderly close, idle timeout, ending an unneeded request body |
| `0x01` | `PROTOCOL_ERROR` | most violations, malformed requests |
| `0x02` | `INTERNAL_ERROR` | the server's own failure |
| `0x03` | `FLOW_CONTROL_ERROR` | a window grown past its limit |
| `0x04` | `SETTINGS_TIMEOUT` | (not used by `weft`) |
| `0x05` | `STREAM_CLOSED` | a frame for a finished stream |
| `0x06` | `FRAME_SIZE_ERROR` | a frame of an impossible size |
| `0x07` | `REFUSED_STREAM` | too many streams; the client may retry |
| `0x08` | `CANCEL` | the sender no longer wants the stream |
| `0x09` | `COMPRESSION_ERROR` | a header block that cannot be decoded |
| `0x0a` | `CONNECT_ERROR` | (not used) |
| `0x0b` | `ENHANCE_YOUR_CALM` | the peer is behaving abusively |
| `0x0c` | `INADEQUATE_SECURITY` | (not used) |
| `0x0d` | `HTTP_1_1_REQUIRED` | (not used) |

Unknown codes received from a client have no special effect.

`weft`'s `GOAWAY` is always 17 bytes: no debug data *(our choice)*.

```text
00 00 08 07 00 00 00 00 00   GOAWAY, 8 bytes, stream 0
00 00 00 01                  last stream: the highest stream weft accepted
00 00 00 01                  error code: PROTOCOL_ERROR
```

The **last stream** is the highest stream identifier for which `weft` has accepted a request, meaning its header block was decoded and it was not refused. It is 0 before any. It tells the client which requests are safe to retry.

After sending `GOAWAY` for an error, close the sending side first, then keep reading and discarding for a moment (at most one second) before dropping the socket. Closing a socket with unread data makes TCP send a reset, which can destroy the `GOAWAY` before the client reads it.

### SETTINGS

The payload is any number of entries: a 2-byte identifier and a 4-byte value.

```text
00 00 0c 04 00 00 00 00 00   SETTINGS, 12 bytes, stream 0
00 04 00 00 00 05            INITIAL_WINDOW_SIZE = 5
00 05 00 00 40 00            MAX_FRAME_SIZE = 16384
```

| Id | Name | Initial | Valid values | Effect on `weft` |
|---|---|---|---|---|
| 1 | `HEADER_TABLE_SIZE` | 4096 | any | Limit on the table `weft`'s **encoder** may use. See [response headers](#response-headers) |
| 2 | `ENABLE_PUSH` | 1 | 0 or 1, else `PROTOCOL_ERROR` | None |
| 3 | `MAX_CONCURRENT_STREAMS` | unlimited | any | None (`weft` opens no streams) |
| 4 | `INITIAL_WINDOW_SIZE` | 65535 | at most 2^31-1, else `FLOW_CONTROL_ERROR` | Send window of every stream. See [flow control](#flow-control) |
| 5 | `MAX_FRAME_SIZE` | 16384 | 16384 to 16777215, else `PROTOCOL_ERROR` | None, as `weft` never exceeds 16384 |
| 6 | `MAX_HEADER_LIST_SIZE` | unlimited | any | None |

Unknown identifiers are ignored. Entries apply in order, so a repeated one ends at its last value.

On receiving `SETTINGS` without `ACK`, apply every entry, then answer with an empty acknowledgement:

```text
00 00 00 04 01 00 00 00 00   SETTINGS, ACK
```

The acknowledgement is sent **before** anything the new values allow, such as more `DATA`. A `SETTINGS` with `ACK` needs no answer, expected or not.

Connection errors: a stream other than 0 (`PROTOCOL_ERROR`); `ACK` with a payload, or a length that is not a multiple of 6 (`FRAME_SIZE_ERROR`).

### PING

Eight bytes of anything. Answer a `PING` without `ACK` at once with the same bytes and `ACK`. Ignore a `PING` with `ACK`.

```text
C: 00 00 08 06 00 00 00 00 00  01 02 03 04 05 06 07 08
S: 00 00 08 06 01 00 00 00 00  01 02 03 04 05 06 07 08
```

Errors: a stream other than 0 (`PROTOCOL_ERROR`), a length other than 8 (`FRAME_SIZE_ERROR`).

### GOAWAY from the client

The client will open no more streams. `weft` finishes the responses in progress; when none is left it sends its own `GOAWAY` with `NO_ERROR` and closes. A stream other than 0 is `PROTOCOL_ERROR`; a length under 8 is `FRAME_SIZE_ERROR`.

```text
C: 00 00 08 07 00 00 00 00 00  00 00 00 00  00 00 00 00
S: 00 00 08 07 00 00 00 00 00  00 00 00 00  00 00 00 00   then EOF
```

### Header blocks

A header list is compressed with [HPACK](#hpack) into a **header block**. The block travels as a `HEADERS` frame, followed by as many `CONTINUATION` frames as needed. The last of them has `END_HEADERS`.

Nothing may come between those frames: not another stream's frame, not a `PING`, not even an unknown type. Anything but a `CONTINUATION` **for the same stream** is a connection error `PROTOCOL_ERROR`. So is a `CONTINUATION` at any other time.

`HEADERS` payload, in this order:

| Field | Size | Present |
|---|---|---|
| Pad Length | 1 | only with `PADDED` |
| Exclusive bit + Stream Dependency | 4 | only with `PRIORITY` (ignore) |
| Weight | 1 | only with `PRIORITY` (ignore) |
| Fragment | the rest | always (may be empty) |
| Padding | Pad Length | only with `PADDED` (ignore) |

```text
00 00 0c 01 2d 00 00 00 01   HEADERS, 12 bytes, stream 1, END_STREAM|END_HEADERS|PADDED|PRIORITY
03                           Pad Length 3
00 00 00 00 0f               depends on stream 0, weight 15
82 86 84                     :method GET, :scheme http, :path /
00 00 00                     padding
```

`END_STREAM` belongs to the `HEADERS` frame, even when `CONTINUATION` frames follow. A frame too short for its Pad Length or priority fields is `FRAME_SIZE_ERROR`; a Pad Length larger than what is left after those fields is `PROTOCOL_ERROR`. Both are connection errors.

The same request split in two:

```text
00 00 02 01 01 00 00 00 01   HEADERS, stream 1, END_STREAM only
82 86
00 00 01 09 04 00 00 00 01   CONTINUATION, stream 1, END_HEADERS
84
```

**Every header block must be decoded**, even one whose request will be refused or ignored. The blocks share a dynamic table: skip one and every later block is misread.

Limits *(our choice)*:

- more than **16** `CONTINUATION` frames in one block, or a block of more than **65536** bytes: connection error `ENHANCE_YOUR_CALM`;
- a decoded list larger than `--max-header-list`, counting `name + value + 32` bytes per field: answer [`431`](#responses). The connection stays, and the rest of the block is still decoded. Do not keep the fields that are over the limit.

### HPACK

A header block is a sequence of **representations**. Each is one field, or an instruction about the table. The first bits say which:

| First byte | Representation | Integer prefix | Followed by |
|---|---|---|---|
| `1xxxxxxx` | indexed field | 7 bits: index | nothing |
| `01xxxxxx` | literal, **add to the table** | 6 bits: name index | name string (if index 0), value string |
| `001xxxxx` | table size update | 5 bits: new size | nothing |
| `0001xxxx` | literal, never indexed | 4 bits: name index | name string (if index 0), value string |
| `0000xxxx` | literal, not added | 4 bits: name index | name string (if index 0), value string |

The last two differ only in what a proxy may do when forwarding. `weft` treats them alike.

#### Integers

An integer starts in the low `N` bits of a byte, the **prefix**. If it is less than `2^N - 1`, it is stored there. Otherwise all prefix bits are 1, and the remainder, `value - (2^N - 1)`, follows in bytes of 7 bits each, **least significant group first**. The top bit of each says whether another byte follows.

| Value | Prefix | Bytes | Why |
|---|---|---|---|
| 10 | 5 bits | `0a` | 10 < 31 |
| 31 | 5 bits | `1f 00` | 31 = 31 + 0 |
| 1337 | 5 bits | `1f 9a 0a` | 1337 - 31 = 1306 = 26 + 10 × 128 |

`weft` rejects a value above 2^32 - 1, and an integer with more than **5** continuation bytes, as decoding errors. An integer cut off by the end of the block is one too.

#### Strings

One bit `H`, then the length as an integer with a 7-bit prefix, then that many bytes. With `H = 1` the bytes are [Huffman coded](#huffman-code) and the length counts the coded bytes.

```text
0a 63 75 73 74 6f 6d 2d 6b 65 79    H=0, length 10: "custom-key"
88 25 a8 49 e9 5b a9 7d 7f          H=1, length 8: "custom-key"
```

A string that runs past the end of the block is a decoding error. Strings are bytes; they need not be UTF-8.

#### Huffman code

Each byte value, and one extra symbol **EOS** (256), has a bit string of 5 to 30 bits. Common characters are short. A coded string is the codes joined together, most significant bit first, padded to a whole byte.

The code is **canonical**, so it can be written down as a list of lengths. Take the symbols in order of code length, and by number within one length. The first code is `00000` (5 bits, the symbol 48). Each next code is the previous one **plus 1**, and then shifted left by the difference if its length is longer.

For example, symbols 48, 49, 50 get `00000`, `00001`, `00010`. The last 5-bit symbol, 116, gets `01001`; the first 6-bit symbol, 32, then gets `(01001 + 1) << 1 = 010100`.

The complete table. Ranges are inclusive, and the numbers are byte values in decimal:

| Bits | Count | First code | Symbols, in code order |
|---|---|---|---|
| 5 | 10 | `0x0` | `48-50 97 99 101 105 111 115 116` |
| 6 | 26 | `0x14` | `32 37 45-47 51-57 61 65 95 98 100 102-104 108-110 112 114 117` |
| 7 | 32 | `0x5c` | `58 66-87 89 106 107 113 118-122` |
| 8 | 6 | `0xf8` | `38 42 44 59 88 90` |
| 10 | 5 | `0x3f8` | `33 34 40 41 63` |
| 11 | 3 | `0x7fa` | `39 43 124` |
| 12 | 2 | `0xffa` | `35 62` |
| 13 | 6 | `0x1ff8` | `0 36 64 91 93 126` |
| 14 | 2 | `0x3ffc` | `94 125` |
| 15 | 3 | `0x7ffc` | `60 96 123` |
| 19 | 3 | `0x7fff0` | `92 195 208` |
| 20 | 8 | `0xfffe6` | `128 130 131 162 184 194 224 226` |
| 21 | 13 | `0x1fffdc` | `153 161 167 172 176 177 179 209 216 217 227 229 230` |
| 22 | 26 | `0x3fffd2` | `129 132-134 136 146 154 156 160 163 164 169 170 173 178 181 185-187 189 190 196 198 228 232 233` |
| 23 | 29 | `0x7fffd8` | `1 135 137-141 143 147 149-152 155 157 158 165 166 168 174 175 180 182 183 188 191 197 231 239` |
| 24 | 12 | `0xffffea` | `9 142 144 145 148 159 171 206 215 225 236 237` |
| 25 | 4 | `0x1ffffec` | `199 207 234 235` |
| 26 | 15 | `0x3ffffe0` | `192 193 200-202 205 210 213 218 219 238 240 242 243 255` |
| 27 | 19 | `0x7ffffde` | `203 204 211 212 214 221-223 241 244-248 250-254` |
| 28 | 29 | `0xfffffe2` | `2-8 11 12 14-21 23-31 127 220 249` |
| 30 | 4 | `0x3ffffffc` | `10 13 22 256` |

Padding: after the last symbol, fill the last byte with `1` bits (these are the start of the EOS code, which is thirty 1s). Three decoding errors:

- padding of **8 bits or more**;
- padding that is **not all 1s**;
- the **EOS symbol** appearing in the string.

Example: `a` has the code `00011`. The string `"a"` is `00011` + `111` = `0x1f`.

#### The static table

Indices 1 to 61 name these fields. An index of 0 is a decoding error.

| # | Field | # | Field | # | Field |
|---|---|---|---|---|---|
| 1 | `:authority` | 22 | `allow` | 43 | `if-unmodified-since` |
| 2 | `:method` `GET` | 23 | `authorization` | 44 | `last-modified` |
| 3 | `:method` `POST` | 24 | `cache-control` | 45 | `link` |
| 4 | `:path` `/` | 25 | `content-disposition` | 46 | `location` |
| 5 | `:path` `/index.html` | 26 | `content-encoding` | 47 | `max-forwards` |
| 6 | `:scheme` `http` | 27 | `content-language` | 48 | `proxy-authenticate` |
| 7 | `:scheme` `https` | 28 | `content-length` | 49 | `proxy-authorization` |
| 8 | `:status` `200` | 29 | `content-location` | 50 | `range` |
| 9 | `:status` `204` | 30 | `content-range` | 51 | `referer` |
| 10 | `:status` `206` | 31 | `content-type` | 52 | `refresh` |
| 11 | `:status` `304` | 32 | `cookie` | 53 | `retry-after` |
| 12 | `:status` `400` | 33 | `date` | 54 | `server` |
| 13 | `:status` `404` | 34 | `etag` | 55 | `set-cookie` |
| 14 | `:status` `500` | 35 | `expect` | 56 | `strict-transport-security` |
| 15 | `accept-charset` | 36 | `expires` | 57 | `transfer-encoding` |
| 16 | `accept-encoding` `gzip, deflate` | 37 | `from` | 58 | `user-agent` |
| 17 | `accept-language` | 38 | `host` | 59 | `vary` |
| 18 | `accept-ranges` | 39 | `if-match` | 60 | `via` |
| 19 | `accept` | 40 | `if-modified-since` | 61 | `www-authenticate` |
| 20 | `access-control-allow-origin` | 41 | `if-none-match` | | |
| 21 | `age` | 42 | `if-range` | | |

Entries without a value shown have the empty value. A literal that takes its **name** from an index ignores that entry's value.

#### The dynamic table

The second part of the index space is a table the **sender** fills, one for each direction. Index 62 is the **newest** entry, 63 the one before, and so on. An index past the last entry is a decoding error.

- An entry's **size** is `name length + value length + 32`, of the decoded bytes. The table's size is the sum.
- **Adding** (a literal with `01`): first drop the oldest entries until the new one fits under the maximum. An entry larger than the whole maximum empties the table and is not stored; this is not an error. If the name was taken from an entry, it may be that very entry that gets dropped.
- A **size update** (`001`) changes the maximum, dropping the oldest entries until the table fits. It is only allowed **at the start of a block**, before the first field (there may be two). A new maximum above the protocol's limit is a decoding error.

The protocol's limit for a request is the `HEADER_TABLE_SIZE` the server announced. `weft serve` announces none, so it is 4096.

Worked example, three requests on one connection:

```text
block 1   82 86 84 41 0f "www.example.com"
          GET http / authority=www.example.com; adds it. Table: 57 bytes (10 + 15 + 32)
block 2   82 86 84 be 58 08 "no-cache"
          0xbe = index 62 = that authority; adds cache-control (name index 24). Table: 110
block 3   82 87 85 bf 40 0a "custom-key" 0c "custom-value"
          0xbf = index 63 = the authority again; adds custom-key. Table: 164
```

A decoding error on a connection is a connection error `COMPRESSION_ERROR`.

### Requests

A request is a header block, then optionally `DATA` frames, then optionally a second header block of **trailers**. The last frame of the three parts carries `END_STREAM`.

The header list starts with **pseudo-header fields**, whose names begin with `:`, followed by ordinary fields.

| Pseudo-header | Rule |
|---|---|
| `:method` | exactly once |
| `:scheme` | exactly once |
| `:path` | exactly once, not empty |
| `:authority` | at most once |

A request is **malformed** if (RFC 9113 [sections 8.1 to 8.3](https://www.rfc-editor.org/rfc/rfc9113#section-8.1)):

- a required pseudo-header is missing, one appears twice, or an unknown one (including `:status`) appears;
- a pseudo-header follows an ordinary field;
- a field name is empty, or has a byte in `0x00`-`0x20`, `A`-`Z`, `0x7f`-`0xff`, or a `:` anywhere but at the start of a pseudo-header;
- a value has NUL, CR or LF, or starts or ends with a space or tab;
- it has `connection`, `proxy-connection`, `keep-alive`, `transfer-encoding` or `upgrade`;
- it has `te` with a value other than `trailers`;
- `content-length` is not a string of digits that fits in 64 bits, or appears with different values, or does not equal the total length of the `DATA` payloads (without padding);
- trailers lack `END_STREAM`, or contain a pseudo-header.

A malformed request gets `RST_STREAM` with `PROTOCOL_ERROR` as soon as the fault is known, and no response *(our choice; the RFC also allows a `400`)*. A `CONNECT` request has no `:scheme` or `:path`, so it is malformed here. Trailers are otherwise checked and discarded.

### Responses

`weft` answers when the request has ended (`END_STREAM`), except for `413` and `431`, which it sends as soon as it knows.

The rules, in order; the first that applies decides:

| Condition | Status | Body | Extra field |
|---|---|---|---|
| Header list over `--max-header-list` | 431 | `431 request header fields too large\n` | |
| `content-length` or the body received is over `--max-body` | 413 | `413 content too large\n` | |
| Path is `/echo`, method is `POST` | 200 | the request body | |
| Path is `/echo`, any other method | 405 | `405 method not allowed\n` | `allow: POST` |
| Method is not `GET` or `HEAD` | 405 | `405 method not allowed\n` | `allow: GET, HEAD` |
| `:path` has a bad `%` escape, or does not start with `/` | 400 | `400 bad request\n` | |
| No file for the path | 404 | `404 not found\n` | |
| Otherwise | 200 | the file | |

A `HEAD` request gets the same status and fields, including the `content-length`, and **no body** (this holds for every status).

**From path to file.** Cut `:path` at the first `?`. It must start with `/`. Split at `/`; percent-decode each segment (`%` and two hex digits). There is no file (404) if a decoded segment starts with `.`, or contains `/`, `\` or NUL. A path ending in `/` means `index.html` in that directory. A directory asked for without the final `/` is 404. The file, after following symbolic links, must be inside `--root`.

**Content types**, by extension (ignoring case): `html` `text/html; charset=utf-8`; `txt` `text/plain; charset=utf-8`; `css` `text/css; charset=utf-8`; `js` `text/javascript; charset=utf-8`; `json` `application/json`; `png` `image/png`; `svg` `image/svg+xml`; anything else `application/octet-stream`. Error bodies are `text/plain; charset=utf-8`. An echo is `application/octet-stream`.

An **early response** (413 or 431 before the request has ended) is followed, after its last frame, by `RST_STREAM` with `NO_ERROR`, telling the client to stop sending.

A file that turns out shorter than the announced length while being sent is a stream error `INTERNAL_ERROR`. A file must not be read into memory whole.

#### Response headers

So that two servers send identical bytes, encode response headers like this *(our choice)*:

- the fields, in this order: `:status`, `allow` (if any), `content-type`, `content-length`, `date`;
- if name **and** value are in the static table: an indexed field (for `:status` 200, 400, 404, 500);
- otherwise a **literal without indexing** (`0000`) with the name taken from the first static entry of that name (`:status` is 8, `allow` 22, `content-length` 28, `content-type` 31, `date` 33);
- strings without Huffman coding.

`date` is the time now, as in `Sat, 26 Dec 2026 09:00:05 GMT` (RFC 9110 [section 5.6.7](https://www.rfc-editor.org/rfc/rfc9110#section-5.6.7)); it is always 29 bytes. `--no-date` leaves it out.

The frames: one `HEADERS` with `END_HEADERS`, then `DATA` frames. The last frame of the response has `END_STREAM`; with no body (`HEAD`, or length 0) that is the `HEADERS` frame. Never send an empty `DATA` frame.

A client that sends `HEADER_TABLE_SIZE` **smaller** than your encoder's current maximum (which starts at 4096) requires the next header block you send to begin with a size update to the new value (the smallest, if it changed several times). `weft` uses no dynamic entries, so that is the only duty. For 0 it is the single byte `20`.

A response with status 405 and no date:

```text
00 00 32 01 04 00 00 00 01      HEADERS, 50 bytes, stream 1, END_HEADERS
08 03 34 30 35                  literal, name 8 (:status), "405"
0f 07 09 "GET, HEAD"            literal, name 22 (allow): 4-bit prefix 15, then 7
0f 10 19 "text/plain; charset=utf-8"    name 31 (content-type)
0f 0d 02 "23"                   name 28 (content-length)
```

### Streams

Clients open streams with **odd** identifiers, each higher than the last. A stream moves through these states, seen from the server:

```text
            HEADERS                 END_STREAM received
  idle  ----------->  open  ----------------------------->  half-closed (remote)
                        |                                           |
                        |  RST_STREAM either way        response's END_STREAM sent,
                        v                                or RST_STREAM either way
                      closed  <--------------------------------------
```

A `HEADERS` with `END_STREAM` goes straight to half-closed (remote). When `weft` sends an early response it is also briefly **half-closed (local)**: it has finished, and the client has not.

A **new** `HEADERS` (not trailers) must have an odd identifier higher than every one before it. Otherwise it is a connection error `PROTOCOL_ERROR`. An identifier that was skipped counts as closed.

`weft` must remember the streams it has itself reset (at least the last 100): frames from the client may already be on the way.

| Frame for a stream that is | `DATA` | `HEADERS` | `WINDOW_UPDATE` | `RST_STREAM` |
|---|---|---|---|---|
| **idle** | connection `PROTOCOL_ERROR` | opens it | connection `PROTOCOL_ERROR` | connection `PROTOCOL_ERROR` |
| **open** | body | trailers | window | closes it |
| **half-closed (remote)** | stream `STREAM_CLOSED` | stream `STREAM_CLOSED` | window | closes it |
| **closed, reset by `weft`** | ignored | decoded, ignored | ignored | ignored |
| **closed otherwise** | stream `STREAM_CLOSED` | connection `PROTOCOL_ERROR` | ignored | ignored |

`PRIORITY` is valid in every state and does nothing. Its length must be 5: otherwise stream error `FRAME_SIZE_ERROR`, or a connection error with that code if the stream is idle.

`RST_STREAM` must have length 4 (connection `FRAME_SIZE_ERROR`). After one arrives, send nothing more for that stream, and never answer a reset with a reset. `PUSH_PROMISE` from a client is a connection error `PROTOCOL_ERROR`.

**Concurrency.** Streams that are open or half-closed count against `--max-streams`. A `HEADERS` that would exceed it gets `RST_STREAM` with `REFUSED_STREAM`. Its block is still decoded.

**Rapid reset.** A client can open a stream and cancel it at once, over and over, making the server work for nothing while never exceeding the concurrency limit ([CVE-2023-44487](https://nvd.nist.gov/vuln/detail/CVE-2023-44487)). Keep a counter for each connection: add 1 when a client's `RST_STREAM` cancels a stream whose response was not finished; subtract 1 (not below 0) when a response is completed. When it exceeds **100**: connection error `ENHANCE_YOUR_CALM` *(our choice)*.

```text
C: 00 00 04 03 00 00 00 00 01  00 00 00 08      RST_STREAM stream 1, CANCEL
```

### Flow control

Only `DATA` frames are flow controlled. There is a **window**, a number of bytes the sender may still send, for **each stream** and one for the **whole connection**, in each direction. All start at 65535. The entire `DATA` payload counts, padding and Pad Length included.

`WINDOW_UPDATE` adds to a window. Its payload is a reserved bit and a 31-bit increment; on stream 0 it means the connection.

```text
00 00 04 08 00 00 00 00 01  00 00 03 e8      stream 1 may send 1000 bytes more
```

| Fault | Error |
|---|---|
| length not 4 | connection `FRAME_SIZE_ERROR` |
| increment 0 on stream 0 | connection `PROTOCOL_ERROR` |
| increment 0 on a stream | stream `PROTOCOL_ERROR` |
| connection window would exceed 2^31-1 | connection `FLOW_CONTROL_ERROR` |
| stream window would exceed 2^31-1 | stream `FLOW_CONTROL_ERROR` |

#### Sending

Each `DATA` frame carries as many bytes as the smallest of: what is left of the body, the stream window, the connection window, and 16384. Send as soon as that is more than 0; when it is 0, wait. With several responses waiting, give each in turn one frame, so that none starves the others. A response blocked by its own window must not delay other streams.

The client's `INITIAL_WINDOW_SIZE` sets the window of streams opened from then on, and **adjusts the window of every open stream by the difference** between the new and the old value. A window can become **negative** this way; nothing is sent on that stream until updates bring it above 0. The connection window is not affected. A stream window pushed above 2^31-1 by this is a connection `FLOW_CONTROL_ERROR`.

While waiting for a window, keep reading: the update, a cancellation or a `PING` must be handled.

#### Receiving

`weft` gives back each byte as soon as it has taken it *(our choice)*. For every `DATA` frame whose payload length `n` is more than 0, it sends:

1. `WINDOW_UPDATE` for stream 0, increment `n`, even if the frame is being ignored or is a stream error;
2. then `WINDOW_UPDATE` for the stream, increment `n`, if the stream is still receiving afterwards (no `END_STREAM`, not reset, not being answered early).

These are sent before any other consequence of the frame. A `PADDED` `DATA` frame has a Pad Length byte first; a pad length as large as the payload or larger is a connection `PROTOCOL_ERROR`, and a padded frame with no payload at all is `FRAME_SIZE_ERROR`.

```text
C: 00 00 0b 00 09 00 00 00 01  05 "hello" 00 00 00 00 00     DATA, END_STREAM|PADDED, 5 bytes of padding
S: 00 00 04 08 00 00 00 00 00  00 00 00 0b                   WINDOW_UPDATE, connection, 11
```

### TLS

With `--tls-cert` and `--tls-key`, the same protocol runs inside TLS 1.2 or later.

- The server offers exactly one protocol in **ALPN** (the TLS extension that agrees on the protocol during the handshake): `h2`. A client offering only others fails the handshake with a `no_application_protocol` alert.
- A client that offers no ALPN at all completes the handshake; `weft` then closes with `close_notify` and sends no HTTP/2 data.
- Inside TLS the client still sends the 24-byte preface. `:scheme` is then `https`, but `weft` does not check it.
- When closing, send `close_notify`.

### Timing

- **Preface timeout:** a new connection must deliver the preface and its first `SETTINGS` within `--preface-timeout`, TLS handshake included. Otherwise it is closed without `GOAWAY`.
- **Idle timeout:** if for `--idle-timeout` seconds no complete frame arrives and no `DATA` frame can be sent, send `GOAWAY` with `NO_ERROR` and close. This also ends a client that never opens its window.
- **Writing:** a write that makes no progress for `--idle-timeout` closes the connection.
- **Connection limit:** a connection beyond `--max-connections` is closed as soon as it is accepted.
- **Shutdown:** on Ctrl-C, stop accepting. On each connection send `GOAWAY` with `NO_ERROR`, naming the last stream. Streams up to it are finished; a `HEADERS` for a higher stream is decoded and ignored, and so is its `DATA` (but give back the connection window). Close each connection when it has no streams left. After `--grace` seconds close what remains. Exit with code 0.

Order: frames on a connection are processed in the order received, and `weft`'s answers to them are sent in that order. Responses on different streams may be finished in any order.

## Examples

### A complete session

`weft serve --root public --no-date`, where `public/hello.txt` holds `hello\n`. Each line starting `C:` or `S:` begins a frame; bytes are hex, and quoted text stands for its ASCII bytes.

```text
C: "PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n"
C: 00 00 00 04 00 00 00 00 00                  SETTINGS (empty)
S: 00 00 0c 04 00 00 00 00 00                  SETTINGS
   00 03 00 00 00 64  00 06 00 00 40 00
S: 00 00 00 04 01 00 00 00 00                  SETTINGS ACK
C: 00 00 00 04 01 00 00 00 00                  SETTINGS ACK
C: 00 00 19 01 05 00 00 00 01                  HEADERS stream 1, END_STREAM|END_HEADERS
   82                                          :method: GET          (index 2)
   86                                          :scheme: http         (index 6)
   04 0a "/hello.txt"                          :path (name index 4), literal
   01 09 "localhost"                           :authority (name index 1), literal
S: 00 00 21 01 04 00 00 00 01                  HEADERS stream 1, END_HEADERS
   88                                          :status: 200          (index 8)
   0f 10 19 "text/plain; charset=utf-8"        content-type
   0f 0d 01 "6"                                content-length
S: 00 00 06 00 01 00 00 00 01  "hello\n"       DATA stream 1, END_STREAM
C: 00 00 08 07 00 00 00 00 00                  GOAWAY
   00 00 00 00  00 00 00 00
S: 00 00 08 07 00 00 00 00 00                  GOAWAY
   00 00 00 01  00 00 00 00                    last stream 1, NO_ERROR
```

Then both close.

### A request with a body

```text
C: 00 00 09 01 04 00 00 00 01                  HEADERS stream 1, END_HEADERS
   83                                          :method: POST         (index 3)
   86                                          :scheme: http
   04 05 "/echo"
C: 00 00 05 00 00 00 00 00 01  "hello"         DATA, not the end
S: 00 00 04 08 00 00 00 00 00  00 00 00 05     WINDOW_UPDATE connection +5
S: 00 00 04 08 00 00 00 00 01  00 00 00 05     WINDOW_UPDATE stream 1 +5
C: 00 00 06 00 01 00 00 00 01  " world"        DATA, END_STREAM
S: 00 00 04 08 00 00 00 00 00  00 00 00 06     WINDOW_UPDATE connection +6
S: 00 00 21 01 04 00 00 00 01                  HEADERS
   88
   0f 10 18 "application/octet-stream"
   0f 0d 02 "11"
S: 00 00 0b 00 01 00 00 00 01  "hello world"   DATA, END_STREAM
```

### Edge cases

| Input | Result |
|---|---|
| `GET / HTTP/1.1\r\n\r\n` | closed, nothing sent |
| the preface in three writes, then a frame header one byte at a time | works |
| preface, `SETTINGS`, `PING` in one write | `SETTINGS`, `ACK`, `PING` `ACK` |
| first frame after the preface is a `PING` | `GOAWAY` last 0, `PROTOCOL_ERROR` |
| header `ff ff ff 00 00 00 00 00 01`, no payload | `GOAWAY` `FRAME_SIZE_ERROR` |
| `00 00 00 fa ff 00 00 00 07` (unknown type) | ignored |
| `HEADERS` with block `80` (index 0) | `GOAWAY` `COMPRESSION_ERROR` |
| `HEADERS` on stream 2 | `GOAWAY` `PROTOCOL_ERROR` |
| `DATA` on stream 1 before any `HEADERS` | `GOAWAY` `PROTOCOL_ERROR` |
| a request with a field `Accept: */*` (capital A) on stream 1 | `RST_STREAM` 1 `PROTOCOL_ERROR` |
| client closes in the middle of a frame | the server closes, no `GOAWAY` needed |

## Behavior

1. **R1** `weft frames` prints frames as described, and reports truncation.
2. **R2** `decode` handles integers, the static table and literals without Huffman coding.
3. **R3** `decode` handles Huffman-coded strings and rejects bad padding and EOS.
4. **R4** `decode` keeps the dynamic table: adding, eviction, size updates and their errors.
5. **R5** The preface and settings exchange, with split and combined delivery.
6. **R6** `PING`, unknown frame types and the client's `GOAWAY`.
7. **R7** Frame-level faults are connection errors with the right code and last stream.
8. **R8** `GET` and `HEAD` serve files with the exact response encoding.
9. **R9** Status codes for methods and paths, and no escape from the root.
10. **R10** Header blocks with `CONTINUATION`, padding and priority fields; the dynamic table persists across streams; `HEADER_TABLE_SIZE` is honored.
11. **R11** Limits on header lists, block size and `CONTINUATION` count.
12. **R12** Malformed requests reset their stream only.
13. **R13** The stream state table.
14. **R14** The concurrency limit.
15. **R15** Rapid reset protection.
16. **R16** Send windows, including changes by `SETTINGS`, and `WINDOW_UPDATE` faults.
17. **R17** Multiplexing: a blocked or cancelled stream does not stop others.
18. **R18** `/echo` and receive window updates.
19. **R19** `content-length` checks and trailers.
20. **R20** `--max-body` and early responses.
21. **R21** TLS with ALPN.
22. **R22** Preface and idle timeouts.
23. **R23** The connection limit.
24. **R24** Graceful shutdown.
25. **R25** Command line, configuration precedence, exit codes and the listening log.

## Limits and timeouts

| Limit | Value |
|---|---|
| Frame payload, received and sent | 16384 |
| Header block, compressed | 65536 bytes, 16 `CONTINUATION` frames |
| Header list, decoded | `--max-header-list` |
| Request body | `--max-body` |
| Streams per connection | `--max-streams` |
| Rapid reset counter | 100 |
| Connections | `--max-connections` |

Every queue and buffer is bounded. The most memory one connection can hold in request bodies is `--max-streams` × `--max-body`.

## Errors and exit codes

| Code | When |
|---|---|
| 0 | success; `serve` after Ctrl-C |
| 1 | a runtime failure: cannot listen, truncated file, decoding error |
| 2 | wrong usage or configuration, including unreadable certificate or key files and a `--root` that is not a directory |

Errors go to standard error. A fault of one connection is logged and never stops the server. No input may cause a panic.

## Acceptance criteria

- The harness passes: `cargo run -p draugr-harness -- 60 --bin <path>`.
- `curl --http2-prior-knowledge http://127.0.0.1:8080/hello.txt` prints the file.
- With TLS, `curl --http2 --cacert ca.pem https://localhost:8443/hello.txt` reports `HTTP/2 200`.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
