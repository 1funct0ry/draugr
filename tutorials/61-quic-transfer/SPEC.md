# 61. QUIC file transfer: specification

## Scope

You build one program, `quiver`, that serves the files of one folder over **QUIC** and lists, downloads and uploads them.

QUIC is the transport of [RFC 9000](https://www.rfc-editor.org/rfc/rfc9000), secured by TLS 1.3 as described in [RFC 9001](https://www.rfc-editor.org/rfc/rfc9001). The [`quinn`](https://docs.rs/quinn) crate implements it. You do not write packets, acknowledgements, congestion control or cryptography. You write what goes **on top**: an application protocol called **QUIVER/1** that uses QUIC's streams, and you handle what QUIC lets you handle: many streams at once, cancellation, limits, timeouts and a client that changes its address. To see what `quinn` does for you, you also decode two small pieces of QUIC by hand.

**Implemented:** variable-length integers, decoding the unprotected part of a packet header, a test certificate authority, ALPN, listing, download with resume, upload, end-to-end SHA-256, concurrent streams, stream and connection limits, timeouts, connection migration, a configuration file and a draining shutdown.

**Left out:** 0-RTT (early data can be replayed by an attacker, so it needs care this tutorial does not spend), client certificates and any other authentication of the client, unreliable datagrams ([RFC 9221](https://www.rfc-editor.org/rfc/rfc9221)), HTTP/3, folders, deleting and renaming, file times and permissions.

Anyone who can reach the port can read and add files. Listen on `127.0.0.1` unless you mean otherwise.

## Command line

```text
quiver varint encode <N>
quiver varint decode <HEX>
quiver inspect <FILE>
quiver cert   [--dir <DIR>] [--name <NAME>]... [--force]
quiver serve  [--dir <DIR>] [--listen <ADDR>] [--cert <FILE>] [--key <FILE>]
              [--max-size <BYTES>] [--max-connections <N>] [--max-streams <N>]
              [--idle-timeout <SECS>] [--timeout <SECS>] [--grace <SECS>] [--config <FILE>]
quiver list   [--server <ADDR>] [--name <NAME>] [--ca <FILE>] [--timeout <SECS>] [--config <FILE>]
quiver get    <NAME>... [-o, --output <DIR>] [--force] [--migrate-after <BYTES>] [the options of list]
quiver put    <FILE>... [the options of list]
quiver --help | --version
```

| Command | Effect | Standard output |
|---|---|---|
| `varint encode` | Encode `N` as a QUIC variable-length integer, shortest form | hex pairs separated by spaces |
| `varint decode` | Decode exactly one integer from `HEX` | the decimal value |
| `inspect` | Decode the header of the QUIC packet written as hex in `FILE` | `key: value` lines, see [Inspecting a packet](#inspecting-a-packet) |
| `cert` | Make a certificate authority and a server certificate | `wrote PATH` for each of four files |
| `serve` | Serve a folder | nothing |
| `list` | List the server's files | one `SIZE NAME` line per file |
| `get` | Download each `NAME` into the existing folder `DIR` (default `.`) | `DIGEST SIZE NAME` per file, in argument order |
| `put` | Upload each `FILE` under its own file name | `DIGEST SIZE NAME` per file, in argument order |

`DIGEST` is the SHA-256 of the whole file as 64 lower-case hexadecimal digits, `SIZE` is its size in bytes in decimal, and fields are separated by single spaces. Lines end in `\n`. Logs and errors go to stderr. `RUST_LOG` controls logging; without it the level is `info`.

| Flag | Commands | Environment variable | Default | Allowed |
|---|---|---|---|---|
| `--dir` | `serve` | `QUIVER_DIR` | `.` | an existing folder |
| `--listen` | `serve` | `QUIVER_LISTEN` | `127.0.0.1:4433` | `IP:PORT` |
| `--cert` | `serve` | `QUIVER_CERT` | `certs/server.pem` | PEM file, the certificate chain |
| `--key` | `serve` | `QUIVER_KEY` | `certs/server.key` | PEM file, the private key |
| `--max-size` | `serve` | `QUIVER_MAX_SIZE` | `1073741824` | 0 or more bytes, largest upload |
| `--max-connections` | `serve` | `QUIVER_MAX_CONNECTIONS` | `32` | 1 to 1024 |
| `--max-streams` | `serve` | `QUIVER_MAX_STREAMS` | `8` | 1 to 100, open requests per connection |
| `--idle-timeout` | `serve` | `QUIVER_IDLE_TIMEOUT` | `30` | seconds, 1 to 600 |
| `--grace` | `serve` | `QUIVER_GRACE` | `5` | seconds, 0 to 600 |
| `--server` | `list`, `get`, `put` | `QUIVER_SERVER` | `127.0.0.1:4433` | `IP:PORT` |
| `--name` | `list`, `get`, `put` | `QUIVER_NAME` | `localhost` | the name the server's certificate must carry |
| `--ca` | `list`, `get`, `put` | `QUIVER_CA` | `certs/ca.pem` | PEM file of the authority to trust |
| `--timeout` | `serve`, `list`, `get`, `put` | `QUIVER_TIMEOUT` | `10` | seconds, 1 to 3600 |
| `--config` | `serve`, `list`, `get`, `put` | `QUIVER_CONFIG` | none | path to a TOML file |

`cert --dir` defaults to `certs` and `cert --name` to the two names `localhost` and `127.0.0.1`. `--name` may be repeated there, and each use replaces the default list. `cert` writes `ca.pem`, `ca.key`, `server.pem` and `server.key` in that order, makes the key files readable by their owner only (on Unix), and refuses to overwrite any of the four without `--force`.

## Configuration

`--config` (or `QUIVER_CONFIG`) names a TOML file. No file is read unless one is named; a named file that cannot be read is an error.

```toml
# quiver.toml
[server]
dir = "shared"
listen = "127.0.0.1:4433"
cert = "certs/server.pem"
key = "certs/server.key"
max_size = 1073741824
max_connections = 32
max_streams = 8
idle_timeout = 30
timeout = 10
grace = 5

[client]
server = "127.0.0.1:4433"
name = "localhost"
ca = "certs/ca.pem"
timeout = 10
```

`serve` uses `[server]`; `list`, `get` and `put` use `[client]`. Both tables and every key are optional. An unknown table or key, a value of the wrong type or a value out of range is an error. Relative paths are taken from the current folder. For each setting the first of these that is present wins: **flag, environment variable, configuration file, default**.

## Protocol

### QUIC in brief

QUIC runs over **UDP**. One UDP socket can carry many **connections**, and each connection carries many independent, ordered, reliable byte **streams**.

**Who speaks first.** The client sends the first datagram. The handshake combines transport setup and TLS 1.3, so after one round trip both sides can send application data ([RFC 9000 §7](https://www.rfc-editor.org/rfc/rfc9000#section-7)). A datagram holding an *Initial* packet is padded to at least 1200 bytes, and before a server has proved the client's address it sends at most three times what it received ([§8.1](https://www.rfc-editor.org/rfc/rfc9000#section-8.1)). Both rules stop a QUIC server from being used to flood a forged address. `quinn` obeys them.

**ALPN.** QUIC requires the two sides to agree on an application protocol name during the handshake ([RFC 9001 §8.1](https://www.rfc-editor.org/rfc/rfc9001#section-8.1)). QUIVER's is the 8 bytes `quiver/1`. A handshake that finds no common name fails with the TLS alert `no_application_protocol` (120), carried as QUIC error `0x178`.

**Streams** ([§2](https://www.rfc-editor.org/rfc/rfc9000#section-2)). A stream is opened by sending on it; there is no separate "open" message. Its 62-bit identifier says who opened it and which way it goes:

| Low two bits | Stream type | First identifiers |
|---|---|---|
| `0x0` | client-initiated, bidirectional | 0, 4, 8, ... |
| `0x1` | server-initiated, bidirectional | 1, 5, 9, ... |
| `0x2` | client-initiated, unidirectional | 2, 6, 10, ... |
| `0x3` | server-initiated, unidirectional | 3, 7, 11, ... |

Each direction of a stream ends on its own. A sender ends it cleanly with **FIN** ("no more bytes"), or abandons it with **RESET_STREAM**, which carries an error code. A receiver that no longer wants data sends **STOP_SENDING** with a code, and the sender is then expected to reset ([§3.5](https://www.rfc-editor.org/rfc/rfc9000#section-3.5)). Bytes of different streams do not wait for each other, so one lost packet stalls only the streams whose data it held.

**Limits** ([§4](https://www.rfc-editor.org/rfc/rfc9000#section-4)). The receiver grants credit: a number of bytes per stream and per connection, and a number of streams of each type. A peer that runs out of stream credit cannot open another stream until the receiver grants more, which happens as earlier streams finish.

**Connection IDs and migration** ([§5.1](https://www.rfc-editor.org/rfc/rfc9000#section-5.1), [§9](https://www.rfc-editor.org/rfc/rfc9000#section-9)). A TCP connection is identified by two IP addresses and two ports, so it dies when your laptop moves from Wi-Fi to a phone network. A QUIC connection is identified by **connection IDs** carried in each packet. When a server receives a packet for a known connection from a new address, it accepts it, checks that the address can really receive (a `PATH_CHALLENGE` frame answered by `PATH_RESPONSE`, [§8.2](https://www.rfc-editor.org/rfc/rfc9000#section-8.2)) and carries on. Only the client may migrate, and only after the handshake is confirmed.

**Ending** ([§10](https://www.rfc-editor.org/rfc/rfc9000#section-10)). Either side may send `CONNECTION_CLOSE` with a code. A connection that hears nothing for the **idle timeout**, the smaller of the two values the sides advertised, is dropped **silently**: no close message is sent. Any packet, including a `PING` keep-alive, restarts the timer.

### Variable-length integers

QUIC writes most numbers in 1, 2, 4 or 8 bytes ([§16](https://www.rfc-editor.org/rfc/rfc9000#section-16)). The two highest bits of the first byte give the length; the other bits of all the bytes hold the value, most significant first.

| Two bits | Length | Value bits | Largest value |
|---|---|---|---|
| `00` | 1 | 6 | 63 |
| `01` | 2 | 14 | 16383 |
| `10` | 4 | 30 | 1073741823 |
| `11` | 8 | 62 | 4611686018427387903 |

Examples from [RFC 9000 Appendix A.1](https://www.rfc-editor.org/rfc/rfc9000#appendix-A.1):

| Bytes | Value |
|---|---|
| `25` | 37 |
| `40 25` | 37, a longer form that is also valid |
| `7b bd` | 15293 |
| `9d 7f 3e 7d` | 494878333 |
| `c2 19 7c 5e ff 14 e8 8c` | 151288809941952652 |

Decoders accept any form. `varint encode` always writes the shortest. QUIVER/1 uses these integers for every number it sends.

### Inspecting a packet

Every QUIC packet begins with a header. Those sent before the handshake finishes use a **long header**; the rest use a **short header** ([§17](https://www.rfc-editor.org/rfc/rfc9000#section-17)). Parts of the first byte and the packet number are encrypted ("header protected"), so `inspect` shows only what anyone watching the network can read ([RFC 8999](https://www.rfc-editor.org/rfc/rfc8999)).

`FILE` holds the packet as hex digits. Spaces, tabs and newlines between bytes are ignored.

**Long header** (first bit of the first byte is 1):

| Offset | Size | Field |
|---|---|---|
| 0 | 1 | header form (`0x80`, 1), fixed bit (`0x40`, 1), packet type (`0x30`), protected bits (`0x0f`) |
| 1 | 4 | version, big-endian |
| 5 | 1 | destination connection ID length `D`, at most 20 in version 1 |
| 6 | `D` | destination connection ID |
| 6+`D` | 1 | source connection ID length `S`, at most 20 in version 1 |
| 7+`D` | `S` | source connection ID |

What follows depends on the type, in version 1 (`0x00000001`):

| Type | `type` | Then |
|---|---|---|
| `0x0` Initial | `initial` | token length (varint), token, length (varint), then protected data |
| `0x1` 0-RTT | `0-rtt` | length (varint), then protected data |
| `0x2` Handshake | `handshake` | length (varint), then protected data |
| `0x3` Retry | `retry` | a token, then a 16-byte integrity tag that ends the packet |

A version of `0x00000000` is a **Version Negotiation** packet ([§17.2.1](https://www.rfc-editor.org/rfc/rfc9000#section-17.2.1)): after the connection IDs comes a list of 4-byte versions, one or more, to the end. Its other first-byte bits mean nothing and it has no 20-byte limit on connection IDs.

**Short header** (first bit 0): the fixed bit (`0x40`, must be 1), the spin bit (`0x20`) and protected bits. The destination connection ID follows, but its length is not on the wire: only the endpoint that chose it knows. So `inspect` reports the spin bit and how many bytes follow the first one.

Output, one `key: value` per line, in this order:

| Packet | Lines |
|---|---|
| Initial | `form: long`, `type: initial`, `version: 0x00000001`, `dcid: HEX`, `scid: HEX`, `token_length: N`, `length: N` |
| 0-RTT, Handshake | `form: long`, `type: ...`, `version: ...`, `dcid: ...`, `scid: ...`, `length: N` |
| Retry | `form: long`, `type: retry`, `version: ...`, `dcid: ...`, `scid: ...`, `token_length: N` |
| Version Negotiation | `form: long`, `type: version-negotiation`, `dcid: ...`, `scid: ...`, `versions: 0x..., 0x...` |
| Short | `form: short`, `spin: 0` or `1`, `remaining: N` |

`HEX` is the connection ID as lower-case hex without spaces, or `-` when empty. `length` is the number written in the packet; `inspect` does not require that many bytes to follow, so you can inspect a header on its own.

`inspect` fails with status 1 and a message on stderr when the input is not hex, when the packet ends before a field does (the message contains `truncated`), when the fixed bit is 0 (not for Version Negotiation), when a version 1 connection ID is longer than 20, or when the version is neither 0 nor 1 (the message contains `unsupported version`).

Annotated example, the first 18 bytes of the client's Initial packet from [RFC 9001 Appendix A.2](https://www.rfc-editor.org/rfc/rfc9001#appendix-A.2):

```text
c0                       long header, fixed bit, type 0 (Initial), protected bits 0
00 00 00 01              version 1
08                       D = 8
83 94 c8 f0 3e 51 57 08  destination connection ID
00                       S = 0, no source connection ID
00                       token length = 0
44 9e                    length = 1182 (two-byte varint: 0x449e - 0x4000)
```

```console
$ quiver inspect initial.hex
form: long
type: initial
version: 0x00000001
dcid: 8394c8f03e515708
scid: -
token_length: 0
length: 1182
```

Other forms, header only:

```text
d3 00 00 00 01 02 01 02 00 25            0-RTT: dcid 0102, no scid, length 37
e0 00 00 00 01 00 04 aa bb cc dd 40 40   Handshake: scid aabbccdd, length 64
80 00 00 00 00                           Version Negotiation: version 0, then
   04 01 02 03 04   02 0a 0b               D, dcid, S, scid
   00 00 00 01   6b 33 43 cf               two versions
61 11 22                                 short header: spin 1, 2 bytes remain
```

A Retry packet, from [Appendix A.4](https://www.rfc-editor.org/rfc/rfc9001#appendix-A.4):

```text
ff                       long header, type 3 (Retry)
00 00 00 01              version 1
00                       D = 0
08 f0 67 a5 50 2a 42 62 b5   S = 8, source connection ID
74 6f 6b 65 6e           token, the 5 bytes "token"
04 a2 65 ba 2e ff 4d 82 90 58 fb 3f 0f 24 96 ba   integrity tag (16 bytes)
```

```text
form: long
type: retry
version: 0x00000001
dcid: -
scid: f067a5502a4262b5
token_length: 5
```

### QUIVER/1 overview

Two roles, client and server, over one QUIC connection with ALPN `quiver/1`, by default on UDP port 4433 (QUIVER has no registered port; 443 is the usual port for QUIC and HTTP/3, and needs privileges).

- The client connects, verifies the server's certificate for the configured name, and opens one **bidirectional stream for each request**. It may open several before any is answered.
- The server never opens streams and allows **no unidirectional streams**.
- On a stream the client sends one request and ends its side with FIN. The server sends one response and ends its side with FIN.
- When the client has all its responses it closes the connection with application code `0x00`.

### Framing and notation

Messages are **not** length-prefixed as a whole. Fields follow each other, variable-size fields carry their own length, and the FIN of the stream marks the end of a message. A receiver must not assume that one read returns one field.

`varint` is as above. A `name` is `varint length` followed by that many bytes of UTF-8. A **valid name** is 1 to 255 bytes, contains no `/`, no `\` and no control character, does not begin with `.`, and therefore is never `.` or `..`. A `digest` is the 32 raw bytes of a SHA-256.

### Requests

| Op | Byte | Fields after it |
|---|---|---|
| `LIST` | `01` | none |
| `GET` | `02` | `name`, `offset` (varint): send the file from this byte |
| `PUT` | `03` | `name`, `size` (varint), `size` bytes of data, `digest` of the data |

The op is a varint. Each request ends with FIN, with nothing after the last field.

### Responses

A response begins with a `status` varint. If it is not `OK`, nothing follows it.

| Status | Byte | Meaning |
|---|---|---|
| `OK` | `00` | success, followed by the body below |
| `NOT_FOUND` | `01` | no such file |
| `BAD_NAME` | `02` | the name is not a valid name |
| `BAD_REQUEST` | `03` | unknown op, bytes missing before FIN, or bytes after the last field |
| `TOO_LARGE` | `04` | `size` is over the server's `--max-size` |
| `BAD_OFFSET` | `05` | `offset` is beyond the end of the file |
| `BAD_DIGEST` | `06` | the data does not match the digest |
| `INTERNAL` | `07` | the server could not read or write its files |

| Request | Body of an `OK` response |
|---|---|
| `LIST` | `count` (varint), then `count` times: `name`, `size` (varint) |
| `GET` | `size` of the whole file (varint), then bytes `offset` to the end, then `digest` of the **whole** file |
| `PUT` | `size` (varint), `digest` |

`LIST` entries are the regular files of the folder with valid names, sorted by the bytes of the name. Folders, symbolic links and hidden files are left out.

### Application error codes

QUIC gives stream resets, `STOP_SENDING` and `CONNECTION_CLOSE` a number whose meaning the application chooses.

| Code | Name | Used when |
|---|---|---|
| `0x00` | `DONE` | the client closes a connection it has finished with |
| `0x01` | `REFUSED` | `STOP_SENDING` on a request the server answers without reading it all |
| `0x02` | `TIMEOUT` | a stream made no progress for `--timeout` |
| `0x03` | `SHUTDOWN` | the server closes a connection while shutting down |
| `0x04` | `FAILED` | the sender cannot finish, for example a file that shrank while being read |

### Early answers

The server answers as soon as it can tell the outcome. For `BAD_NAME` and `TOO_LARGE` on `PUT` it must **not** read the data first: it sends the status and FIN, and sends `STOP_SENDING` with `REFUSED` for the rest. The client must still read the response when a write fails with that code.

A server that has read a `GET` request completely (up to FIN) answers it. For every request, the server checks that FIN follows the last field.

### Stream and connection states

```text
request stream, server side

  request arriving ──FIN and valid──> handling ──> response sent, FIN ──> closed
        │                                 │
        │ early refusal ─> status, FIN, STOP_SENDING
        │ no progress for --timeout ─> RESET_STREAM and STOP_SENDING (TIMEOUT)
        └ client resets ─> discard everything, no response
```

A client may cancel: `STOP_SENDING` on a response makes the server stop that stream, and `RESET_STREAM` on a half-sent `PUT` makes the server delete its partial data. Neither affects other streams or the connection.

### Timing

- **Progress timeout** (`--timeout`): the client allows this long to connect. On each stream, either side allows this long for the next read or write to move at least one byte. The server, on expiry, resets and stops the stream with `TIMEOUT`.
- **Idle timeout**: the server advertises `--idle-timeout`. The client advertises 30 seconds and sends keep-alive packets every 5 seconds, so a connection with a slow transfer or a long pause survives.
- **Shutdown**: see [R25](#behavior).

### Example session

`quiver put hello.txt` then `quiver list`, where `hello.txt` holds `alpha` and a newline (6 bytes). `C:` is the client, `S:` the server. Each line is one stream's direction.

```text
(handshake, ALPN quiver/1)
stream 0  C: 03 09 "hello.txt" 06 "alpha\n" <32-byte digest> FIN
stream 0  S: 00 06 <32-byte digest> FIN
C: CONNECTION_CLOSE 0x00

(a new handshake)
stream 0  C: 01 FIN
stream 0  S: 00 01 09 "hello.txt" 06 FIN
C: CONNECTION_CLOSE 0x00
```

The digest of `alpha\n` is `b6a98d9ce9a2d9149288fa3df42d377c3e42737afdcdaf714e33c0a100b51060`.

### Annotated dumps

**LIST** request and response for a folder holding `a.txt` (6 bytes) and `b.bin` (3000 bytes):

```text
request
01                          op LIST

response
00                          status OK
02                          count 2
05 61 2e 74 78 74           name "a.txt"
06                          size 6
05 62 2e 62 69 6e           name "b.bin"
4b b8                       size 3000 (two-byte varint: 0x4bb8 - 0x4000 = 0x0bb8)
```

**GET** of `a.txt` from offset 0:

```text
request
02                          op GET
05 61 2e 74 78 74           name "a.txt"
00                          offset 0

response
00                          status OK
06                          size 6
61 6c 70 68 61 0a           "alpha\n"
b6 a9 8d 9c e9 a2 d9 14 92 88 fa 3d f4 2d 37 7c
3e 42 73 7a fd cd af 71 4e 33 c0 a1 00 b5 10 60   digest
```

With offset 4 the request ends in `04`, and the body holds `size` 6, the 2 bytes `61 0a` and the digest of all 6.

**PUT** of `a.txt`:

```text
request
03                          op PUT
05 61 2e 74 78 74           name "a.txt"
06                          size 6
61 6c 70 68 61 0a           data
b6 a9 8d 9c e9 a2 d9 14 92 88 fa 3d f4 2d 37 7c
3e 42 73 7a fd cd af 71 4e 33 c0 a1 00 b5 10 60   digest

response
00                          status OK
06                          size 6
b6 a9 ... 10 60             digest (32 bytes)
```

**Error** responses are one byte, for example `02` then FIN for `BAD_NAME`.

### Error and edge cases

| Client sends on one stream | Server answers |
|---|---|
| `09` FIN (unknown op) | `03` FIN |
| `01 ff` FIN (bytes after `LIST`) | `03` FIN |
| `02 05 61 2e` FIN (truncated name) | `03` FIN |
| nothing but FIN | `03` FIN |
| `02 04 2e 2e 2f 78 00` FIN (name `../x`) | `02` FIN |
| `02 05 6e 6f 70 65 21 00` FIN (no such file) | `01` FIN |
| `GET a.txt` with offset 7 | `05` FIN |
| `PUT` with a wrong digest | `06` FIN, and no file appears |
| `PUT` with fewer bytes than `size` before FIN | `03` FIN, and no file appears |
| `PUT` with `size` over the limit | `04` FIN at once, then `STOP_SENDING` `0x01` |
| `PUT` then reset half way | nothing; no file appears |
| `01` with no FIN, then silence | after `--timeout`, `RESET_STREAM` `0x02` |

**Split delivery.** `02 05 61 2e` in one write, a pause, then `74 78 74 00` and FIN is one `GET a.txt`. **Several messages at once.** Two requests can never share a stream. Several streams can arrive in one datagram, and the server handles each on its own.

## Behavior

### Local commands

- **R1** `varint encode` prints the shortest encoding of `N`; a value over 4611686018427387903 is an error (status 1).
- **R2** `varint decode` accepts any valid form, with or without spaces between pairs; missing bytes, extra bytes or non-hex input are errors (status 1).
- **R3** `inspect` follows [Inspecting a packet](#inspecting-a-packet).
- **R4** `cert` creates an authority and a server certificate signed by it for the given names, and writes the four files.

### Connecting

- **R5** `serve` accepts QUIC connections that offer ALPN `quiver/1` and refuses others. When ready it logs a line containing `listening on` and the address.
- **R6** `serve` presents the certificate chain in `--cert`; a missing or unreadable certificate or key is an error before it listens (status 2).
- **R7** The client accepts the server only if the certificate chains to `--ca` and is valid for `--name`. If it cannot connect, it exits with status 3.

### Requests

- **R8** `LIST` returns the files described above, and `list` prints them as `SIZE NAME`.
- **R9** `GET` returns the file, from `offset`, with its size and whole-file digest.
- **R10** A request that is malformed, refers to no file, or has a bad name or offset gets the matching status, and the server never reads or writes outside `--dir`.
- **R11** `get` writes each file to `.NAME.part` in the output folder and renames it to `NAME` only after the digest matches. If the digest does not match, the part file is deleted and the status is 1.
- **R12** If `.NAME.part` exists, `get` resumes by asking for its length as `offset`. If the server answers `BAD_OFFSET`, it deletes the part and fails.
- **R13** `get` refuses to replace an existing `NAME` without `--force` and does not download it.
- **R14** `PUT` stores a file only when all `size` bytes have arrived and the digest matches, by renaming a hidden temporary file in `--dir`. A failed upload leaves nothing behind. It replaces an existing file of that name.
- **R15** An upload over `--max-size` is refused early, with `STOP_SENDING` `0x01`.
- **R16** `put` reads the response even when its writes fail, and reports the server's status.

### Streams

- **R17** The server handles the streams of a connection concurrently, and one stream waiting never delays another.
- **R18** `get` and `put` with several files open all their streams in argument order without waiting for earlier responses, then transfer concurrently, and print results in argument order. A failure of one file does not stop the others; the exit status is 1 if any failed, or 3 if the connection was lost.
- **R19** The server permits at most `--max-streams` open request streams per connection and no unidirectional streams.
- **R20** When its responses are complete the client closes the connection with `0x00`.

### Limits and resilience

- **R21** A stream with no progress for `--timeout` is reset and stopped with `0x02`; other streams and the connection continue.
- **R22** When `--max-connections` connections are open, the server refuses further ones with `CONNECTION_REFUSED`.
- **R23** A connection silent for `--idle-timeout` is dropped.

### Migration and shutdown

- **R24** The server accepts a client that changes its address, and logs a line containing `peer moved` with the old and new addresses within one second of hearing from the new one.
- **R25** On Ctrl-C the server stops accepting connections and streams, lets open streams finish for up to `--grace` seconds, then closes connections with `0x03`, deletes any temporary files and exits with status 0.
- **R26** With `--migrate-after BYTES`, `get` moves to a new local UDP socket once it has received at least that many bytes of file data, logs a line containing `migrated` with the old and new addresses, and continues the transfer. It moves once per run.

### Configuration

- **R27** Precedence is flag, environment variable, configuration file, default; an invalid configuration is an error with status 2.

## Limits and timeouts

| What | Limit |
|---|---|
| name | 255 bytes; a longer length is `BAD_NAME` and is not allocated |
| upload | `--max-size` |
| `LIST` entries accepted by the client | 100000 |
| memory per transfer | a fixed buffer, never the whole file |
| connections, streams | `--max-connections`, `--max-streams` |

## Errors and exit codes

| Status | Meaning | Examples |
|---|---|---|
| 0 | success | |
| 1 | the operation failed | server status other than `OK`, digest mismatch, a local file problem, `inspect` rejects input |
| 2 | usage or configuration | unknown flag, bad value, bad config, missing certificate at start-up |
| 3 | the connection failed | cannot connect, certificate not trusted, lost, timed out |

## Acceptance criteria

- `cargo run -p draugr-harness -- 61 --bin <path to quiver>` passes every stage.
- `cargo clippy --all-targets -- -D warnings` is clean, and no input makes the program panic.
- With certificates from `quiver cert`, `quiver put`, `list` and `get` work against `quiver serve` over `127.0.0.1`, and a `get --migrate-after` of a large file completes.
