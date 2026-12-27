# 07. File transfer: specification

## Scope

You build one program, `ferry`, that serves the files of one folder and lists, downloads and uploads them. There is no RFC: it speaks **FERRY/1**, a protocol defined entirely on this page.

**Implemented:** listing, download, upload, integrity checking with CRC-32, safe file naming, atomic publication, size and connection limits, timeouts, a configuration file and a clean shutdown.

**Left out:** authentication and encryption (anyone who can connect can read and add files), folders, deleting and renaming, resuming a broken transfer, compression, file times and permissions, and several requests on one connection.

A checksum finds **accidental** damage. It does not stop someone who changes the data on purpose, because they can recompute it.

## Command line

```text
ferry sum <FILE>
ferry list              [--host <HOST>] [--port <PORT>] [--timeout <SECS>] [--config <FILE>]
ferry get <NAME>        [-o, --output <PATH>] [--force]  [the options of list]
ferry put <FILE>        [--name <NAME>]                  [the options of list]
ferry serve             [--dir <DIR>] [--host <HOST>] [--port <PORT>] [--max-size <BYTES>]
                        [--max-connections <N>] [--timeout <SECS>] [--config <FILE>]
ferry --help | --version
```

| Command | Effect | Standard output |
|---|---|---|
| `sum` | Compute the checksum of a local file. No network | `CRC SIZE NAME`, where `NAME` is the last component of `FILE` |
| `list` | List the server's files | one `SIZE NAME` line per file |
| `get` | Download `NAME` into `PATH`, or `./NAME` | `CRC SIZE NAME` |
| `put` | Upload `FILE` as `NAME`, or as its own file name | `CRC SIZE NAME`, with the name used on the server |
| `serve` | Serve a folder | nothing |

`CRC` is exactly eight lower-case hexadecimal digits, `SIZE` is a decimal number of bytes, and the three are separated by single spaces. Lines end in `\n`. All logs and error messages go to stderr. `RUST_LOG` controls logging; without it, the level is `info`.

| Flag | Commands | Environment variable | Default | Allowed |
|---|---|---|---|---|
| `--host` | all but `sum` | `FERRY_HOST` | `127.0.0.1` | IP address or host name |
| `--port` | all but `sum` | `FERRY_PORT` | `4747` | 1 to 65535; `serve` also allows 0, which lets the system choose |
| `--timeout` | all but `sum` | `FERRY_TIMEOUT` | `10` | seconds, 1 to 3600 |
| `--dir` | `serve` | `FERRY_DIR` | `.` | an existing folder |
| `--max-size` | `serve` | `FERRY_MAX_SIZE` | `1073741824` (1 GiB) | 0 or more bytes |
| `--max-connections` | `serve` | `FERRY_MAX_CONNECTIONS` | `32` | 1 to 1024 |
| `--config` | all but `sum` | `FERRY_CONFIG` | none | path to a TOML file |

## Configuration

`--config` (or `FERRY_CONFIG`) names a TOML file. No file is read unless one is named. A named file that cannot be read is an error.

```toml
# ferry.toml
[server]
host = "127.0.0.1"
port = 4747
dir = "shared"
max_size = 1073741824
max_connections = 32
timeout = 10

[client]
host = "127.0.0.1"
port = 4747
timeout = 10
```

`serve` uses `[server]`; `list`, `get` and `put` use `[client]`. Both tables and every key are optional. An unknown table or key, a value of the wrong type, or a value outside the allowed range is an error. A relative `dir` is taken from the current folder, not from the folder of the configuration file.

For each setting, the first of these that is present wins: **flag, environment variable, configuration file, default**.

## Protocol

### Overview

There are two roles. The **server** holds a folder and waits on a TCP port, by default 4747. FERRY has no registered port. The **client** connects and speaks first.

One connection carries **one request**:

1. The client sends the 4-byte **preamble**, then one request frame: `LIST`, `GET` or `PUT`.
2. The two sides exchange the frames that request calls for.
3. The server ends with its last frame and closes. A server that cannot continue sends `ERROR` and closes.

A client sends nothing after the frames listed here. A server ignores anything more.

### Message format

#### Preamble

The first four bytes of every connection, from the client:

```text
 46 52 59 01
  F  R  Y  |
           version 1
```

| Offset | Size | Field | Type | Allowed values |
|---|---|---|---|---|
| 0 | 3 | magic | bytes | `46 52 59` (`FRY`) |
| 3 | 1 | version | unsigned integer | `01` |

It lets the server turn away a program that connected to the wrong port, and leaves room for a version 2.

#### Frames

Everything else, in both directions, is a sequence of **frames**. A frame is a 5-byte header followed by a payload.

```text
 0        1        2        3        4        5
+--------+--------+--------+--------+--------+---------------------+
|  type  |       length (big-endian)         |  payload ...        |
+--------+--------+--------+--------+--------+---------------------+
```

| Offset | Size | Field | Type | Byte order | Allowed values |
|---|---|---|---|---|---|
| 0 | 1 | type | unsigned integer | | a type from the table below |
| 1 | 4 | length | unsigned integer | big-endian | 0 to 65536 |
| 5 | `length` | payload | bytes | | depends on the type |

`length` counts the payload only, not the header.

| Type | Name | Sent by | Payload | Payload length |
|---|---|---|---|---|
| `0x01` | `LIST` | client | empty | 0 |
| `0x02` | `GET` | client | name | 1 to 255 |
| `0x03` | `PUT` | client | size (8 bytes), then name | 9 to 263 |
| `0x10` | `DATA` | either | file contents | 1 to 65536 |
| `0x11` | `END` | either | CRC-32 (4 bytes) | 4 |
| `0x20` | `READY` | server | empty | 0 |
| `0x21` | `INFO` | server | size (8 bytes) | 8 |
| `0x22` | `DONE` | server | empty | 0 |
| `0x23` | `ENTRY` | server | size (8 bytes), then name | 9 to 263 |
| `0x7F` | `ERROR` | server | code (1 byte), then message | 1 to 256 |

A **size** is an unsigned 64-bit integer and a **CRC-32** an unsigned 32-bit integer, both big-endian. A **name** and a **message** are UTF-8 text with no terminator: they fill the rest of the payload.

### Framing

The length field says exactly where each frame ends, so a payload may hold any bytes at all, including zeros and newlines. Nothing is escaped.

A receiver must not assume anything about how TCP delivers the bytes: a header or a payload may arrive in pieces, and one read may return several frames or a frame and part of the next.

A length above 65536 is rejected **from the header alone**, without waiting for, or making room for, the payload. The same goes for an unknown type.

A sender splits a file into `DATA` payloads of **exactly 65536 bytes**, except the last, which holds the remainder. An empty file has no `DATA` frame. A receiver accepts any `DATA` length from 1 to 65536.

### File names

A name is valid if it is UTF-8 of 1 to 255 **bytes**, does not start with `.`, and contains no `/`, no `\` and no control character (`U+0000` to `U+001F`, `U+007F` to `U+009F`). Spaces and non-ASCII letters are fine.

This one rule keeps every request inside the served folder: it excludes `..`, absolute paths and hidden files. It also leaves every name that starts with `.` free for the server's temporary files.

### CRC-32

The checksum is the CRC-32 used by gzip, zip and Ethernet, catalogued as [CRC-32/ISO-HDLC](https://reveng.sourceforge.io/crc-catalogue/17plus.htm#crc.cat.crc-32-iso-hdlc). It is computed over the whole file, in order.

A CRC treats the data as one very long binary number and keeps the remainder of dividing it by a fixed 33-bit number, the **polynomial**, using arithmetic without carries: subtraction is XOR.

| Parameter | Value | Meaning |
|---|---|---|
| width | 32 | the remainder has 32 bits |
| polynomial | `0x04C11DB7` | written with the highest power first, without the leading 1 |
| reflected | yes | each input byte is processed **least significant bit first**, and the remainder is kept mirrored. In that form the polynomial reads `0xEDB88320` and the remainder shifts **right** |
| initial value | `0xFFFFFFFF` | what the remainder holds before the first byte |
| final XOR | `0xFFFFFFFF` | applied to the remainder after the last byte |
| check value | `0xCBF43926` | the CRC of the nine ASCII bytes `123456789` |

[RFC 1952 section 8](https://www.rfc-editor.org/rfc/rfc1952#section-8) describes the same function (it includes sample C code, which you may prefer not to read before writing your own).

| Data | CRC-32 |
|---|---|
| empty | `00000000` |
| `123456789` | `cbf43926` |
| `hello\n` | `363a3020` |
| the two bytes `00 ff` | `6cdbfd72` |

### Commands and replies

#### `LIST`

The server answers with one `ENTRY` for each file, then `DONE`. A **file** here is a regular file (not a folder, not a symbolic link) directly in the served folder, with a valid name. Entries are sorted by the bytes of the name. An empty folder gives `DONE` alone.

```text
C: 46 52 59 01 | 01 00 00 00 00
S: ENTRY 6 "hello.txt" | ENTRY 0 "zero" | DONE
```

#### `GET name`

If the name is a file, the server answers `INFO` with its size, the contents as `DATA` frames, and `END` with their CRC-32. Otherwise it answers `ERROR`. If reading fails part way, `ERROR` takes the place of the next `DATA` or `END`.

```text
C: 46 52 59 01 | GET "hello.txt"
S: INFO 6 | DATA "hello\n" | END 363a3020
```

#### `PUT size name`

```text
C: 46 52 59 01 | PUT 6 "hello.txt"
S: READY
C: DATA "hello\n" | END 363a3020
S: DONE
```

The server checks the request before any data moves, in this order: the name (`bad name`), the size against its limit (`too large`), whether the name is taken (`already exists`, by a file or anything else). It then sends `READY`, or `ERROR`. **The client sends no `DATA` before `READY`.**

The server answers `DONE` only after the file is complete, verified and visible under its name.

#### `DATA` and `END`

`DATA` carries the next piece of the file. `END` says that the file is complete and gives its checksum. The receiver checks that the `DATA` lengths add up to the size announced in `INFO` or `PUT`, **then** that the CRC-32 matches.

#### `ERROR`

| Code | Message | Meaning |
|---|---|---|
| 1 | `protocol error` | wrong preamble, unknown type, wrong length, or a frame that is not allowed now |
| 2 | `bad name` | the name is not valid |
| 3 | `not found` | no file of that name |
| 4 | `already exists` | the name is taken |
| 5 | `too large` | over the server's size limit |
| 6 | `checksum mismatch` | the data does not match the CRC-32 |
| 7 | `size mismatch` | more or fewer bytes than announced |
| 8 | `server error` | the server could not read or write |

A server sends exactly the message shown, so that replies are predictable. A client accepts any code and message, and shows the message.

A server that sends `ERROR` then shuts down its sending side and discards input until the client closes, or for 1 second. It does the same after `DONE` and `END`. Closing with unread input would reset the connection, and the reset can destroy the reply.

### States

**Server, one connection:**

| State | Receives | Action | Next state |
|---|---|---|---|
| Preamble | `FRY` 1 | | Request |
| Preamble | anything else | `ERROR 1` | Closing |
| Request | `LIST` | `ENTRY`..., `DONE` | Closing |
| Request | `GET` | `INFO`, `DATA`..., `END`, or `ERROR` | Closing |
| Request | `PUT`, accepted | `READY` | Receiving |
| Request | `PUT`, refused | `ERROR 2`, `4` or `5` | Closing |
| Request | any other frame | `ERROR 1` | Closing |
| Receiving | `DATA`, total within the size | append | Receiving |
| Receiving | `DATA`, total beyond the size | `ERROR 7` | Closing |
| Receiving | `END`, size and CRC right | publish, `DONE` | Closing |
| Receiving | `END`, wrong size or CRC | `ERROR 7` or `6` | Closing |
| Receiving | any other frame | `ERROR 1` | Closing |
| Any | end of stream, I/O error or timeout | close, send nothing | Closed |

**Client:**

| Request | Expects, in order |
|---|---|
| `LIST` | zero or more `ENTRY`, then `DONE` |
| `GET` | `INFO`, zero or more `DATA`, then `END` |
| `PUT` | `READY`, then (after sending the file) `DONE` |

`ERROR` is accepted at any of these points and ends the request. Any other frame is a protocol error. The request has succeeded only when its last expected frame has arrived: a stream that ends earlier is a failure.

### Timing

- **Client:** `timeout` limits each connection attempt, and then **each wait**: one read or write that makes no progress for that long fails. A transfer that keeps moving may take any length of time.
- **Server:** the preamble and the request frame must **both arrive within `timeout`** of the connection being accepted, as one deadline. After that, `timeout` limits each wait, as for the client.
- There are no retransmissions or keepalives: TCP delivers in order or fails.

### Example sessions

`C:` is sent by the client, `S:` by the server. The served folder holds `hello.txt` (the 6 bytes `hello\n`) and `zero` (empty).

**Listing**

```text
(client connects)
C: 46 52 59 01  01 00 00 00 00
S: 23 00 00 00 11  00 00 00 00 00 00 00 06  68 65 6c 6c 6f 2e 74 78 74
S: 23 00 00 00 0c  00 00 00 00 00 00 00 00  7a 65 72 6f
S: 22 00 00 00 00
(server closes)
```

The first `ENTRY`:

| Offset | Bytes | Field | Value |
|---|---|---|---|
| 0 | `23` | type | `ENTRY` |
| 1 | `00 00 00 11` | length | 17 |
| 5 | `00 00 00 00 00 00 00 06` | size | 6 |
| 13 | `68 65 6c 6c 6f 2e 74 78 74` | name | `hello.txt` |

**Download**

```text
(client connects)
C: 46 52 59 01
C: 02 00 00 00 09  68 65 6c 6c 6f 2e 74 78 74
S: 21 00 00 00 08  00 00 00 00 00 00 00 06
S: 10 00 00 00 06  68 65 6c 6c 6f 0a
S: 11 00 00 00 04  36 3a 30 20
(server closes)
```

| Frame | Offset | Bytes | Field | Value |
|---|---|---|---|---|
| `GET` | 0 | `02` | type | `GET` |
| | 1 | `00 00 00 09` | length | 9 |
| | 5 | `68 65 ... 78 74` | name | `hello.txt` |
| `INFO` | 0 | `21` | type | `INFO` |
| | 1 | `00 00 00 08` | length | 8 |
| | 5 | `00 00 00 00 00 00 00 06` | size | 6 |
| `DATA` | 0 | `10` | type | `DATA` |
| | 1 | `00 00 00 06` | length | 6 |
| | 5 | `68 65 6c 6c 6f 0a` | contents | `hello\n` |
| `END` | 0 | `11` | type | `END` |
| | 1 | `00 00 00 04` | length | 4 |
| | 5 | `36 3a 30 20` | CRC-32 | `0x363a3020` |

**Upload** of the two bytes `00 ff` as `b.bin`

```text
(client connects)
C: 46 52 59 01
C: 03 00 00 00 0d  00 00 00 00 00 00 00 02  62 2e 62 69 6e
S: 20 00 00 00 00
C: 10 00 00 00 02  00 ff
C: 11 00 00 00 04  6c db fd 72
S: 22 00 00 00 00
(server closes)
```

| Frame | Offset | Bytes | Field | Value |
|---|---|---|---|---|
| `PUT` | 0 | `03` | type | `PUT` |
| | 1 | `00 00 00 0d` | length | 13 |
| | 5 | `00 00 00 00 00 00 00 02` | size | 2 |
| | 13 | `62 2e 62 69 6e` | name | `b.bin` |
| `READY` | 0 | `20` | type | `READY` |
| | 1 | `00 00 00 00` | length | 0 |
| `DONE` | 0 | `22` | type | `DONE` |
| | 1 | `00 00 00 00` | length | 0 |

**Empty file**: `INFO 0`, then directly `END` with `00 00 00 00`.

```text
S: 21 00 00 00 08  00 00 00 00 00 00 00 00
S: 11 00 00 00 04  00 00 00 00
```

### Error and edge-case examples

**An `ERROR` frame**: code 3, `not found`.

```text
S: 7f 00 00 00 0a  03  6e 6f 74 20 66 6f 75 6e 64
```

| Offset | Bytes | Field | Value |
|---|---|---|---|
| 0 | `7f` | type | `ERROR` |
| 1 | `00 00 00 0a` | length | 10 |
| 5 | `03` | code | 3 |
| 6 | `6e 6f ... 6e 64` | message | `not found` |

**A wrong preamble**, such as a web browser:

```text
C: 47 45 54 20 2f 20 ...             "GET / ..."
S: 7f 00 00 00 0f 01 "protocol error"
```

**An oversized frame**, rejected from its header:

```text
C: 46 52 59 01  02 00 01 00 01       length 65537
S: ERROR 1
```

**A name that tries to leave the folder:**

```text
C: ... GET "../etc/passwd"
S: ERROR 2 "bad name"
```

**Out of state:** `DATA` as the first frame is `ERROR 1`. So is a `GET` sent after `READY`.

**A truncated frame**: the client sends `02 00 00 00 09 68 65` and closes. The server closes without a reply.

**A truncated upload**: the connection ends after `READY`, before `END`. Nothing is published and the temporary file is removed.

**A truncated download**: the server closes after `INFO` and some `DATA`, before `END`. The client fails with `connection closed` and leaves no file.

**A frame split across reads** gives the same result as one sent whole:

```text
C: 46 52        (pause)
C: 59 01 01     (pause)
C: 00 00 00 00
```

**Several frames in one read**: after `READY`, a client may send every `DATA` frame and `END` in a single write.

## Behavior

### Checksum

- **R1.** `sum` prints the CRC-32 and size of the file's contents, as [Command line](#command-line) shows.
- **R2.** `sum` reads the file in pieces: its memory use does not grow with the file's size.
- **R3.** `sum` of something that cannot be read, or is not a regular file, is an error (status 1) naming the path.

### Client

- **R4.** `list`, `get` and `put` connect, send the preamble, then the request frame.
- **R5.** Frames are decoded correctly however they are divided among reads.
- **R6.** An `ERROR` frame makes the client fail with the server's message on stderr.
- **R7.** A stream that ends before the last expected frame is an error containing `connection closed`.
- **R8.** A wait longer than `timeout` is an error containing `timed out`. A failure to connect names the address, such as `127.0.0.1:4747`.
- **R9.** A frame that is not allowed, has a wrong length or an unknown type is an error. One whose length is above 65536 is an error containing `too large`, reported without reading the payload.
- **R10.** `list` prints `SIZE NAME` for each entry, in the order received. Every control character in a name is printed as `?`, and so is every byte sequence that is not valid UTF-8.
- **R11.** `get` and `put --name` refuse an invalid name as a usage error (status 2), before connecting. So does `put` when the file's own name is invalid and `--name` is not given.
- **R12.** `get` writes the file to `PATH`, or `./NAME`, and prints its line. The name in the path and in the output is the one the user gave, never one the server sent.
- **R13.** `get` fails with `size mismatch` or `checksum mismatch` when the data does not match.
- **R14.** If `get` fails, it leaves no new file behind, and an existing file is unchanged. The data goes to a temporary file whose name starts with `.ferry-`, in the folder of the destination, which is moved into place only after it has been verified.
- **R15.** If the destination exists, `get` fails with `already exists` before connecting, unless `--force` is given.
- **R16.** `put` sends `PUT` with the file's size, waits for `READY`, sends the contents and `END`, and waits for `DONE`. It never holds the whole file in memory.
- **R17.** `put` of something that cannot be read, or is not a regular file, fails before connecting.

### Server

- **R18.** `serve` fails with status 2 if `dir` is not an existing folder, and with status 1, naming the address, if it cannot listen. Once listening, it logs `listening on HOST:PORT` to stderr with the address actually bound.
- **R19.** A wrong preamble, or any frame that the [state table](#states) does not allow, receives `ERROR 1`.
- **R20.** After its last frame, the server shuts down its sending side and discards input until the client closes or 1 second has passed. Unread input never destroys the reply.
- **R21.** `LIST` is answered as in [`LIST`](#list).
- **R22.** `GET` sends the file as in [`GET`](#get-name). A missing file, a folder or a symbolic link is `not found`.
- **R23.** An invalid name in `GET` or `PUT` is `bad name`. No request reads or writes outside `dir`.
- **R24.** `PUT` is checked in the order: name, size limit, existence. A refusal is sent instead of `READY`.
- **R25.** An accepted upload is written to a temporary file in `dir` whose name starts with `.ferry-`. It becomes visible under its name only after size and CRC-32 are verified, and before `DONE` is sent.
- **R26.** A failed upload (mismatch, protocol error, timeout, lost connection) leaves nothing behind in `dir`.
- **R27.** An existing file is never replaced. Of two uploads of the same name, the second to finish receives `already exists`.
- **R28.** Each connection is served independently: a slow or idle client does not delay others.
- **R29.** While `max-connections` connections are open, a new one is closed without any data.
- **R30.** A client that has not sent the preamble and request within `timeout`, or that later stops moving for `timeout`, is disconnected.
- **R31.** An error on one connection is logged and does not stop the server.

### All commands

- **R32.** Settings follow the precedence and validation in [Configuration](#configuration).
- **R33.** On Ctrl-C (SIGINT), `serve` stops accepting, lets open connections finish, and exits with status 0.
- **R34.** `--help` and `--version` work and exit with status 0.

## Limits and timeouts

| Limit | Value |
|---|---|
| Frame payload | 65536 bytes |
| Name | 255 bytes |
| Uploaded file | `max-size`, default 1 GiB |
| Open connections on the server | `max-connections`, default 32 |
| Preamble and request, on the server | `timeout`, default 10 s, in total |
| Any later wait | `timeout` |
| Server drain after its last frame | 1 s |

## Errors and exit codes

| Status | Meaning | Examples |
|---|---|---|
| 0 | Success | file transferred, server stopped by Ctrl-C |
| 1 | The operation failed | cannot connect, `not found`, checksum mismatch, local file unreadable or already there |
| 2 | Something is wrong with what you gave the program | unknown flag, invalid name, value out of range, bad configuration |

Error messages go to stderr, say what was being attempted, and never include a Rust panic.

## Acceptance criteria

- `cargo run -p draugr-harness -- 7 --bin <path to ferry>` passes every stage.
- A file of several hundred megabytes goes up and comes back byte for byte (`cmp`), while the memory of both processes stays small.
- Unit tests cover the CRC-32 (every row of the table in [CRC-32](#crc-32), and the same data fed in pieces), frame decoding from a reader that returns one byte at a time, and name validation.
- Integration tests start the server on a port chosen by the system and upload, list and download over loopback.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
- No `unwrap`, `expect` or panic is reachable from input or I/O.
