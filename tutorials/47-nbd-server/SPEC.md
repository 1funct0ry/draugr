# 47. Network block device server: specification

## Scope

You build `slab`, a server for **NBD**, the Network Block Device protocol. A *block device* is something that looks like a disk: a long row of bytes that you read and write at any position. NBD lets a program on one machine use a disk that lives on another. `slab` serves ordinary files, called **disk images**, and each image it offers is an **export** with a name.

NBD is not an RFC. It is defined by one document kept by its authors, [`proto.md`](https://github.com/NetworkBlockDevice/nbd/blob/master/doc/proto.md). This page teaches the whole subset, so you do not need to read it.

**Implemented:** the *fixed newstyle* handshake; the options `NBD_OPT_EXPORT_NAME`, `NBD_OPT_ABORT`, `NBD_OPT_LIST`, `NBD_OPT_INFO` and `NBD_OPT_GO`; the commands `READ`, `WRITE`, `DISC`, `FLUSH`, `TRIM` and `WRITE_ZEROES`; simple replies; the `FUA` and `NO_HOLE` command flags; several exports, read-only exports, concurrent requests and several connections.

**Left out:**

- **TLS** (`NBD_OPT_STARTTLS`). `slab` answers "unsupported".
- **Structured and extended replies**, **metadata contexts** and `NBD_CMD_BLOCK_STATUS`.
- `NBD_CMD_CACHE` and `NBD_CMD_RESIZE`.
- The old **oldstyle** handshake and non-fixed newstyle clients.
- Real block devices such as `/dev/sdb`. Only regular files are served.
- Punching holes in the image on `TRIM`.

Where `slab` is **stricter or simpler than the protocol requires**, the rule is marked *(our choice)*.

> `slab` has no passwords and no encryption. Anyone who can connect can read and overwrite every export. Keep it on `127.0.0.1`.

## Command line

```text
slab serve [--export <NAME=PATH>]... [--read-only] [--host <HOST>] [--port <PORT>]
           [--max-connections <N>] [--max-inflight <N>] [--timeout <SECS>]
           [--idle-timeout <SECS>] [--config <FILE>]
slab create <PATH> <SIZE>
slab --help | --version
```

### `slab serve`

| Flag | Meaning | Environment variable | Default | Allowed |
|---|---|---|---|---|
| `--export` | An export; give the flag once per export | `SLAB_EXPORT` (one export only) | none | `NAME=PATH`, split at the first `=` |
| `--read-only` | Refuse all writes, on every export | `SLAB_READ_ONLY` (`true` or `false`) | off | |
| `--host` | Address to listen on | `SLAB_HOST` | `127.0.0.1` | IP address or host name |
| `--port` | Port to listen on | `SLAB_PORT` | `10809` | 0 to 65535; 0 lets the system choose |
| `--max-connections` | Clients served at once | `SLAB_MAX_CONNECTIONS` | `16` | 1 to 1024 |
| `--max-inflight` | Requests of one connection held at once | `SLAB_MAX_INFLIGHT` | `16` | 1 to 128 |
| `--timeout` | Seconds for the handshake, for a started request to arrive in full, and for each write to the client | `SLAB_TIMEOUT` | `10` | 1 to 3600 |
| `--idle-timeout` | Seconds a connection may wait between requests; 0 means for ever | `SLAB_IDLE_TIMEOUT` | `0` | 0 to 86400 |
| `--config` | A TOML file | `SLAB_CONFIG` | none | a path |

At least one export is required. An export name is 1 to 255 bytes of text without `=`, and no two exports may share a name *(our choice)*. The **first** export is the **default export**.

`--port` 10809 is the port registered for NBD. It is above 1024, so no special rights are needed.

### `slab create`

Makes an empty disk image of `SIZE` bytes, all zeros. `SIZE` is a whole number, optionally followed by `K`, `M` or `G` (1024, 1024² and 1024³ bytes; lower case works too). It must be at least 1 and at most 1 TiB. The file is created *sparse*: it has the full length but takes disk space only as data is written.

`slab create` never touches an existing file: if `PATH` exists, it fails with status 1 and changes nothing.

### Output

`slab` writes nothing to standard output (except for `--help` and `--version`). Logs and errors go to standard error. `RUST_LOG` controls logging; without it, the level is `info`.

## Configuration

`--config` (or `SLAB_CONFIG`) names a TOML file. No file is read unless one is named. A named file that cannot be read is an error.

```toml
# slab.toml
[server]
host = "127.0.0.1"
port = 10809
max_connections = 16
max_inflight = 16
timeout = 10
idle_timeout = 0

[[export]]
name = "disk"
path = "disk.img"

[[export]]
name = "golden"
path = "golden.img"
read_only = true
```

All tables and keys are optional, except that each `[[export]]` needs both `name` and `path`. An unknown table or key, a value of the wrong type, or a value outside the allowed range is an error. A relative `path` is relative to the directory `slab` runs in.

For each setting, the first of these that is present wins: **flag, environment variable, configuration file, default**. Exports are one setting: if any export comes from `--export` or `SLAB_EXPORT`, the file's `[[export]]` tables are ignored entirely. `--read-only` makes every export read-only; `SLAB_READ_ONLY=false` does not make a file's `read_only = true` export writable.

## Protocol

### Overview

There are two roles. The **server** owns the disks. The **client** (the Linux kernel, QEMU, or a tool) uses one of them. They speak over one TCP connection, default port 10809, in binary. **Every number is big-endian** (most significant byte first) and unsigned.

A connection has two phases:

1. **Handshake.** The server speaks first. Then the client sends **options**, one at a time, to ask questions and finally to choose an export.
2. **Transmission.** The client sends **requests** (read this, write that) and the server sends **replies**, until the client disconnects.

The client may send many requests without waiting. Each request carries a **cookie**, eight bytes the client chooses, and the server copies it into the reply. That is how the client knows which reply is which, and why the server may answer in any order.

### Handshake: the greeting

As soon as a connection is accepted, the server sends 18 bytes:

| Offset | Size | Field | Value |
|---|---|---|---|
| 0 | 8 | magic | `4e 42 44 4d 41 47 49 43` (the text `NBDMAGIC`) |
| 8 | 8 | magic | `49 48 41 56 45 4f 50 54` (the text `IHAVEOPT`) |
| 16 | 2 | handshake flags | `00 03` |

Handshake flag bit 0 (value 1) is `FIXED_NEWSTYLE`: the server speaks the current handshake. Bit 1 (value 2) is `NO_ZEROES`: the server can leave out some useless padding (see [`EXPORT_NAME`](#nbd_opt_export_name-1)).

The client answers with 4 bytes, its **client flags**:

| Offset | Size | Field | Value |
|---|---|---|---|
| 0 | 4 | client flags | bit 0 `FIXED_NEWSTYLE`, bit 1 `NO_ZEROES` |

`slab` requires bit 0 *(our choice; every current client sets it)*. Bit 1 is optional. Any other bit set, or bit 0 clear, closes the connection without a reply. Real clients send `00 00 00 03`.

### Handshake: options

Each option the client sends looks like this:

| Offset | Size | Field | Value |
|---|---|---|---|
| 0 | 8 | magic | `49 48 41 56 45 4f 50 54` (`IHAVEOPT`) |
| 8 | 4 | option | which option |
| 12 | 4 | length | bytes of data that follow |
| 16 | length | data | depends on the option |

And each reply the server sends to an option (except `EXPORT_NAME`) looks like this:

| Offset | Size | Field | Value |
|---|---|---|---|
| 0 | 8 | magic | `00 03 e8 89 04 55 65 a9` |
| 8 | 4 | option | the option being answered |
| 12 | 4 | reply type | see below |
| 16 | 4 | length | bytes of data that follow |
| 20 | length | data | depends on the reply type |

One option may get several replies. The last one is always `ACK` or an error, and the client waits for it before sending the next option.

| Reply type | Value | Meaning | Data |
|---|---|---|---|
| `NBD_REP_ACK` | 1 | Done | none |
| `NBD_REP_SERVER` | 2 | One export, in answer to `LIST` | name length (4), name |
| `NBD_REP_INFO` | 3 | One fact about an export | information type (2), then the fact |
| `NBD_REP_ERR_UNSUP` | `80 00 00 01` | I do not know this option | none |
| `NBD_REP_ERR_INVALID` | `80 00 00 03` | The option's data is wrong | none |
| `NBD_REP_ERR_UNKNOWN` | `80 00 00 06` | No export of that name | none |

The protocol lets an error reply carry a text for people. `slab` sends none *(our choice)*.

**Rules for every option:**

- A wrong magic closes the connection.
- A length above 65536 closes the connection, without reading the data *(our choice)*.
- Otherwise the server reads exactly `length` bytes of data before answering, whatever the option is, so that the next option is found in the right place.

### Options

| Option | Value | `slab` does |
|---|---|---|
| `NBD_OPT_EXPORT_NAME` | 1 | chooses an export and starts transmission |
| `NBD_OPT_ABORT` | 2 | says goodbye |
| `NBD_OPT_LIST` | 3 | lists the exports |
| `NBD_OPT_INFO` | 6 | describes an export |
| `NBD_OPT_GO` | 7 | describes an export and starts transmission |
| anything else | | replies `NBD_REP_ERR_UNSUP` and carries on |

"Anything else" includes `STARTTLS` (5) and `STRUCTURED_REPLY` (8), which real clients do send. They carry on happily without them.

#### `NBD_OPT_ABORT` (2)

The server replies `ACK` and closes the connection. Data sent with it is read and ignored.

```text
C: 49 48 41 56 45 4f 50 54  00 00 00 02  00 00 00 00
S: 00 03 e8 89 04 55 65 a9  00 00 00 02  00 00 00 01  00 00 00 00
(the server closes)
```

An unknown option, here `STRUCTURED_REPLY`:

```text
C: 49 48 41 56 45 4f 50 54  00 00 00 08  00 00 00 00
S: 00 03 e8 89 04 55 65 a9  00 00 00 08  80 00 00 01  00 00 00 00
```

#### `NBD_OPT_LIST` (3)

No data. The server sends one `SERVER` reply for each export, in the order they were configured, then `ACK`. If the option carries data, the only reply is `ERR_INVALID`.

With the exports `disk` and `golden`:

```text
C: 49 48 41 56 45 4f 50 54  00 00 00 03  00 00 00 00
S: 00 03 e8 89 04 55 65 a9  00 00 00 03  00 00 00 02  00 00 00 08
   00 00 00 04  64 69 73 6b                              "disk"
S: 00 03 e8 89 04 55 65 a9  00 00 00 03  00 00 00 02  00 00 00 0a
   00 00 00 06  67 6f 6c 64 65 6e                        "golden"
S: 00 03 e8 89 04 55 65 a9  00 00 00 03  00 00 00 01  00 00 00 00
```

#### `NBD_OPT_INFO` (6) and `NBD_OPT_GO` (7)

Both carry the same data:

| Offset | Size | Field |
|---|---|---|
| 0 | 4 | name length *n* |
| 4 | *n* | export name; *n* = 0 means the default export |
| 4 + *n* | 2 | number of information requests *k* |
| 6 + *n* | 2 × *k* | information types the client would like |

The lengths must add up: the option's `length` must be exactly 6 + *n* + 2*k*. If not, the reply is `ERR_INVALID`. A name that is no export gets `ERR_UNKNOWN`. Names are compared byte for byte.

Otherwise the server sends exactly these three replies, whatever was requested *(our choice; the protocol allows unrequested information)*:

1. `INFO` with the **export** information, 12 bytes:

   | Offset | Size | Field | Value |
   |---|---|---|---|
   | 0 | 2 | information type | `00 00` |
   | 2 | 8 | export size in bytes | the image's length |
   | 10 | 2 | [transmission flags](#transmission-flags) | |

2. `INFO` with the **block size** information, 14 bytes:

   | Offset | Size | Field | Value |
   |---|---|---|---|
   | 0 | 2 | information type | `00 03` |
   | 2 | 4 | minimum block size | 1: any offset and length will do |
   | 6 | 4 | preferred block size | 4096 |
   | 10 | 4 | largest payload | 33554432 (32 MiB) |

3. `ACK`.

After `INFO`, the handshake continues with the next option. After `GO`'s `ACK`, **transmission begins** at once.

`GO` for `disk`, a 1 MiB image, with no information requests:

```text
C: 49 48 41 56 45 4f 50 54  00 00 00 07  00 00 00 0a
   00 00 00 04  64 69 73 6b  00 00
S: 00 03 e8 89 04 55 65 a9  00 00 00 07  00 00 00 03  00 00 00 0c
   00 00  00 00 00 00 00 10 00 00  01 6d
S: 00 03 e8 89 04 55 65 a9  00 00 00 07  00 00 00 03  00 00 00 0e
   00 03  00 00 00 01  00 00 10 00  02 00 00 00
S: 00 03 e8 89 04 55 65 a9  00 00 00 07  00 00 00 01  00 00 00 00
```

An export that does not exist:

```text
C: 49 48 41 56 45 4f 50 54  00 00 00 06  00 00 00 0a
   00 00 00 04  6e 6f 70 65  00 00                        "nope"
S: 00 03 e8 89 04 55 65 a9  00 00 00 06  80 00 00 06  00 00 00 00
```

#### `NBD_OPT_EXPORT_NAME` (1)

The older way to choose an export. The data is just the name (empty for the default). It has **no option reply** and **no way to report an error**: if there is no such export, the server closes the connection.

On success the server sends:

| Offset | Size | Field |
|---|---|---|
| 0 | 8 | export size |
| 8 | 2 | transmission flags |
| 10 | 124 | zeros, **only if** the client did not set the `NO_ZEROES` client flag |

and transmission begins.

```text
C: 49 48 41 56 45 4f 50 54  00 00 00 01  00 00 00 04  64 69 73 6b
S: 00 00 00 00 00 10 00 00  01 6d          (then 124 zeros if NO_ZEROES was not set)
```

### Transmission flags

Sixteen bits that tell the client what the export can do.

| Bit | Value | Name | Meaning |
|---|---|---|---|
| 0 | `0x0001` | `HAS_FLAGS` | always set |
| 1 | `0x0002` | `READ_ONLY` | writes will be refused |
| 2 | `0x0004` | `SEND_FLUSH` | `FLUSH` is supported |
| 3 | `0x0008` | `SEND_FUA` | the `FUA` command flag is supported |
| 5 | `0x0020` | `SEND_TRIM` | `TRIM` is supported |
| 6 | `0x0040` | `SEND_WRITE_ZEROES` | `WRITE_ZEROES` is supported |
| 8 | `0x0100` | `CAN_MULTI_CONN` | a flush on one connection covers writes made on another |

A writable export sends `01 6d`. A read-only export sends `01 0f` (no `TRIM`, no `WRITE_ZEROES`).

### Requests and replies

A request is 28 bytes, followed by data only for `WRITE`:

| Offset | Size | Field | Value |
|---|---|---|---|
| 0 | 4 | magic | `25 60 95 13` |
| 4 | 2 | command flags | see below |
| 6 | 2 | type | the command |
| 8 | 8 | cookie | anything; copied into the reply |
| 16 | 8 | offset | first byte of the export concerned |
| 24 | 4 | length | how many bytes |
| 28 | length | data | **`WRITE` only** |

A reply is 16 bytes, followed by data only for a successful `READ`:

| Offset | Size | Field | Value |
|---|---|---|---|
| 0 | 4 | magic | `67 44 66 98` |
| 4 | 4 | error | 0 for success |
| 8 | 8 | cookie | from the request |
| 16 | length | data | **`READ` with error 0 only**, `length` bytes |

This is called a **simple reply**. It does not say how long it is: the client remembers what it asked for under that cookie. A failed `READ` therefore carries **no data**.

| Type | Command | Request data | Reply data | Effect |
|---|---|---|---|---|
| 0 | `READ` | none | `length` bytes | returns the bytes at `offset` |
| 1 | `WRITE` | `length` bytes | none | stores them at `offset` |
| 2 | `DISC` | none | **no reply** | ends the session |
| 3 | `FLUSH` | none | none | forces written data to disk |
| 4 | `TRIM` | none | none | the client no longer needs these bytes |
| 6 | `WRITE_ZEROES` | none | none | makes `length` bytes at `offset` zero |

| Command flag | Value | Allowed on | Meaning |
|---|---|---|---|
| `FUA` (force unit access) | `0x0001` | every command | do not reply until this command's data is on disk |
| `NO_HOLE` | `0x0002` | `WRITE_ZEROES` | keep the space allocated |

| Error | Value | Meaning in `slab` |
|---|---|---|
| `EPERM` | 1 | a write of any kind to a read-only export |
| `EIO` | 5 | reading, writing or flushing the image failed |
| `EINVAL` | 22 | unknown command, flag not allowed, `READ` or `TRIM` past the end, `READ` too long |
| `ENOSPC` | 28 | `WRITE` or `WRITE_ZEROES` past the end; or the file system is full |

#### Checking a request

A request is checked in this order, and the first rule that applies decides:

1. **Wrong magic:** close the connection. There is no way to know where the next request starts.
2. **`WRITE` longer than 33554432:** close the connection without reading the data *(our choice)*. A shorter `WRITE`'s data is read in full **before** anything else is checked, so that a refused write does not leave data in the stream to be mistaken for the next request.
3. **`DISC`:** handled at once; its other fields are ignored.
4. **Unknown type, or a command flag not allowed on this command:** `EINVAL`. An unknown command is taken to have no data.
5. **`WRITE`, `WRITE_ZEROES` or `TRIM` on a read-only export:** `EPERM`.
6. **Range:** the range is *past the end* when `offset + length` is greater than the export size. The sum must not overflow: an `offset` near 2⁶⁴ is simply past the end. Then `WRITE` and `WRITE_ZEROES` get `ENOSPC`; `READ` and `TRIM` get `EINVAL`. `FLUSH` has no range.
7. **`READ` longer than 33554432:** `EINVAL`.

A refused request **changes nothing**: a `WRITE` that starts inside the export and ends outside it writes no byte at all.

A `length` of 0 is allowed: the command succeeds and does nothing, provided `offset` is not greater than the size *(our choice)*. `TRIM` and `WRITE_ZEROES` carry no data, so their `length` is limited only by the export size *(our choice)*.

#### `READ`

Read 4 bytes at offset 2 of an export that begins `hello, disk`:

```text
C: 25 60 95 13  00 00  00 00  00 00 00 00 00 00 00 01  00 00 00 00 00 00 00 02  00 00 00 04
S: 67 44 66 98  00 00 00 00  00 00 00 00 00 00 00 01  6c 6c 6f 2c
```

Byte by byte: the request is magic, flags 0, type 0, cookie 1, offset 2, length 4. The reply is magic, error 0, cookie 1, and the four bytes `llo,`.

Past the end (offset 1048575 of a 1 MiB export, length 2): `EINVAL`, and no data:

```text
C: 25 60 95 13  00 00  00 00  00 00 00 00 00 00 00 02  00 00 00 00 00 0f ff ff  00 00 00 02
S: 67 44 66 98  00 00 00 16  00 00 00 00 00 00 00 02
```

#### `WRITE`

Write `abc` at offset 512:

```text
C: 25 60 95 13  00 00  00 01  00 00 00 00 00 00 00 03  00 00 00 00 00 00 02 00  00 00 00 03  61 62 63
S: 67 44 66 98  00 00 00 00  00 00 00 00 00 00 00 03
```

#### `DISC`

The server finishes the requests it has already received, sends their replies, and closes the connection. `DISC` itself gets **no reply**. Anything sent after it is ignored.

```text
C: 25 60 95 13  00 00  00 02  00 00 00 00 00 00 00 09  00 00 00 00 00 00 00 00  00 00 00 00
(the server closes)
```

#### `FLUSH` and `FUA`

A successful write reply means only that the data has reached the operating system, which may still hold it in memory. A power cut can lose it.

- When the server replies to `FLUSH` with success, **every write it replied to before it received the `FLUSH`** is on permanent storage. This covers `WRITE` and `WRITE_ZEROES` on **any** connection to that export. `offset` and `length` should be zero; `slab` ignores them.
- A `WRITE` or `WRITE_ZEROES` with `FUA` is not replied to until its own data is on permanent storage. On other commands `FUA` is accepted and may be ignored.

```text
C: 25 60 95 13  00 00  00 03  00 00 00 00 00 00 00 04  00 00 00 00 00 00 00 00  00 00 00 00
S: 67 44 66 98  00 00 00 00  00 00 00 00 00 00 00 04
```

A `WRITE` of `z` at offset 0 with `FUA`:

```text
C: 25 60 95 13  00 01  00 01  00 00 00 00 00 00 00 05  00 00 00 00 00 00 00 00  00 00 00 01  7a
S: 67 44 66 98  00 00 00 00  00 00 00 00 00 00 00 05
```

#### `WRITE_ZEROES` and `TRIM`

`WRITE_ZEROES` at offset 0, length 4096: the range then reads as zeros.

```text
C: 25 60 95 13  00 00  00 06  00 00 00 00 00 00 00 06  00 00 00 00 00 00 00 00  00 00 10 00
S: 67 44 66 98  00 00 00 00  00 00 00 00 00 00 00 06
```

`TRIM` is a hint. After it, the client may not assume anything about the bytes until it writes them again, so the protocol lets a server do nothing at all. `slab` checks the request and replies success; it may leave the data as it is.

```text
C: 25 60 95 13  00 00  00 04  00 00 00 00 00 00 00 07  00 00 00 00 00 00 00 00  00 00 10 00
S: 67 44 66 98  00 00 00 00  00 00 00 00 00 00 00 07
```

### Framing

Nothing marks the end of a message: each has a fixed header, and the header says how long the rest is. An option is 16 bytes plus `length`. A request is 28 bytes, plus `length` bytes only if the type is `WRITE`. The greeting is 18 bytes and the client flags 4. There is no escaping and no line ending; any byte value may appear anywhere in the data.

TCP delivers a stream, so **one message may arrive in many pieces and many messages in one piece**. Both must work.

### States

| State | Accepts | Leads to |
|---|---|---|
| Greeting sent | client flags | Haggling, or closed |
| Haggling | `LIST`, `INFO`, unknown options | Haggling |
| Haggling | `GO` (success), `EXPORT_NAME` (success) | Transmission |
| Haggling | `GO` (error) | Haggling |
| Haggling | `ABORT`, unknown `EXPORT_NAME`, bad magic, data over 65536 | closed |
| Transmission | requests | Transmission |
| Transmission | `DISC`, bad magic, `WRITE` over 32 MiB | closed |

A request sent during haggling, or an option sent during transmission, has the wrong magic for its state and closes the connection.

### Timing and concurrency

- **Order.** The server may work on several requests of a connection at once and reply in **any order**. It does not protect a client from itself: the outcome of overlapping requests that are in flight together is undefined. A client that needs a read to see a write waits for the write's reply first.
- **Whole replies.** The bytes of two replies are never mixed.
- **Prompt replies.** A reply is sent as soon as its request is done. The server never waits for more input before sending it.
- **Reading goes on.** The server keeps receiving requests while earlier replies are still waiting to be sent, up to `max_inflight` requests that have been received and not yet answered. At that limit it stops reading until one is answered. A client that sends a second request while a large reply is on its way, and reads afterwards, is therefore not stuck.
- **Handshake deadline.** The handshake must reach transmission within `timeout` seconds of the connection being accepted, or the server closes it.
- **Request deadline.** Once the first byte of a request has arrived, the whole request, data included, must arrive within `timeout` seconds.
- **Idle.** Between requests, a connection may stay silent for `idle_timeout` seconds. The default, 0, means for ever: an idle disk is normal.
- **Slow reader.** If writing to a client makes no progress for `timeout` seconds, the connection is closed.
- **Too many clients.** A connection beyond `max_connections` is closed at once, before the greeting.

Set `TCP_NODELAY` on every connection, so that small replies are not held back.

### Example session

A client lists nothing, asks for the default export, writes, reads it back, flushes and leaves. `C:` is the client, `S:` the server; `disk` is 1 MiB.

```text
S: 4e 42 44 4d 41 47 49 43  49 48 41 56 45 4f 50 54  00 03
C: 00 00 00 03
C: 49 48 41 56 45 4f 50 54  00 00 00 07  00 00 00 06  00 00 00 00  00 00
S: 00 03 e8 89 04 55 65 a9  00 00 00 07  00 00 00 03  00 00 00 0c  00 00 00 00 00 00 00 10 00 00 01 6d
S: 00 03 e8 89 04 55 65 a9  00 00 00 07  00 00 00 03  00 00 00 0e  00 03 00 00 00 01 00 00 10 00 02 00 00 00
S: 00 03 e8 89 04 55 65 a9  00 00 00 07  00 00 00 01  00 00 00 00
C: 25 60 95 13 00 00 00 01  00 00 00 00 00 00 00 01  00 00 00 00 00 00 00 00  00 00 00 02  68 69
S: 67 44 66 98 00 00 00 00  00 00 00 00 00 00 00 01
C: 25 60 95 13 00 00 00 00  00 00 00 00 00 00 00 02  00 00 00 00 00 00 00 00  00 00 00 02
S: 67 44 66 98 00 00 00 00  00 00 00 00 00 00 00 02  68 69
C: 25 60 95 13 00 00 00 03  00 00 00 00 00 00 00 03  00 00 00 00 00 00 00 00  00 00 00 00
S: 67 44 66 98 00 00 00 00  00 00 00 00 00 00 00 03
C: 25 60 95 13 00 00 00 02  00 00 00 00 00 00 00 04  00 00 00 00 00 00 00 00  00 00 00 00
(the server closes)
```

### Error and edge-case examples

All on a connection in transmission, with the 1 MiB export `disk`.

**Unknown command** (type 9), then the connection goes on:

```text
C: 25 60 95 13  00 00  00 09  00 00 00 00 00 00 00 0a  00 00 00 00 00 00 00 00  00 00 00 00
S: 67 44 66 98  00 00 00 16  00 00 00 00 00 00 00 0a
```

**Flag not allowed** (`NO_HOLE` on a `READ`):

```text
C: 25 60 95 13  00 02  00 00  00 00 00 00 00 00 00 0b  00 00 00 00 00 00 00 00  00 00 00 01
S: 67 44 66 98  00 00 00 16  00 00 00 00 00 00 00 0b
```

**Write past the end** (2 bytes at offset 1048575). The data is read, nothing is written:

```text
C: 25 60 95 13  00 00  00 01  00 00 00 00 00 00 00 0c  00 00 00 00 00 0f ff ff  00 00 00 02  78 79
S: 67 44 66 98  00 00 00 1c  00 00 00 00 00 00 00 0c
```

**Write to a read-only export:**

```text
C: 25 60 95 13  00 00  00 01  00 00 00 00 00 00 00 0d  00 00 00 00 00 00 00 00  00 00 00 01  78
S: 67 44 66 98  00 00 00 01  00 00 00 00 00 00 00 0d
```

**Truncated write.** The client announces 100 bytes, sends 10 and closes. The image is unchanged and there is no reply.

**Oversized write** (length `02 00 00 01`): the server closes without waiting for the data.

**Split delivery.** A request sent as its first 3 bytes, a pause, then the rest, is answered exactly as if sent at once. The same holds for option headers and write data.

**Several requests in one read.** Two requests sent with a single write get two replies, in either order.

## Behavior

- **R1.** `--help` and `--version` work and exit with status 0. Usage errors exit with status 2.
- **R2.** `slab create` makes an image of the size given, and never changes an existing file.
- **R3.** `slab serve` needs at least one export, with valid and distinct names, and images that exist, are regular files and are not empty.
- **R4.** Once listening, `slab` logs `listening on HOST:PORT` with the address it bound, and greets each client.
- **R5.** Client flags and option framing are checked as in [the handshake](#handshake-options); bad ones close the connection.
- **R6.** `ABORT` is acknowledged, and unknown options get `ERR_UNSUP` without losing the next option.
- **R7.** `LIST` behaves as in [`NBD_OPT_LIST`](#nbd_opt_list-3).
- **R8.** `INFO` and `GO` describe the export as in [`NBD_OPT_INFO` and `NBD_OPT_GO`](#nbd_opt_info-6-and-nbd_opt_go-7), including the default export.
- **R9.** Unknown names and malformed data in `INFO` and `GO` are answered with the errors given.
- **R10.** `EXPORT_NAME` behaves as in [`NBD_OPT_EXPORT_NAME`](#nbd_opt_export_name-1).
- **R11.** `READ` returns the bytes of the image, and `DISC` ends the session.
- **R12.** Requests split over several reads, and several requests in one read, work.
- **R13.** `WRITE` stores data in the image; a write that does not arrive in full changes nothing.
- **R14.** Requests are checked as in [Checking a request](#checking-a-request).
- **R15.** `FLUSH` and `FUA` put data on permanent storage before the reply.
- **R16.** `WRITE_ZEROES` and `TRIM` work.
- **R17.** Read-only exports cannot be changed and are announced as read-only.
- **R18.** Connections are served at the same time, see each other's writes, and are limited in number.
- **R19.** Requests keep being received while replies wait to be sent.
- **R20.** Every reply is whole and carries the right cookie, in whatever order.
- **R21.** Deadlines behave as in [Timing and concurrency](#timing-and-concurrency).
- **R22.** An image in use for writing cannot be served a second time: `slab` takes an advisory lock, exclusive for a writable export and shared for a read-only one.
- **R23.** Settings follow the precedence and validation in [Configuration](#configuration).
- **R24.** On Ctrl-C (SIGINT) or SIGTERM `slab` stops accepting, stops reading requests, finishes and answers those already received, forces every image to disk and exits with status 0.

## Limits and timeouts

| Limit | Value |
|---|---|
| Option data | 65536 bytes |
| Export name | 255 bytes |
| Payload of a `READ` or `WRITE` | 33554432 bytes (32 MiB) |
| Requests held per connection | `max_inflight`, default 16 |
| Connections | `max_connections`, default 16 |
| Handshake, unfinished request, stalled write | `timeout`, default 10 s |
| Idle connection | `idle_timeout`, default none |

Memory for data is bounded by about `max_connections` × `max_inflight` × 32 MiB in the worst case. `WRITE_ZEROES` must not need memory in proportion to its length.

## Errors and exit codes

| Status | Meaning | Examples |
|---|---|---|
| 0 | Success | stopped on Ctrl-C |
| 1 | The system refused | cannot bind, image missing, empty or in use, `create` target exists |
| 2 | Something is wrong with what you gave the program | unknown flag, value out of range, no export, bad configuration |

Error messages go to standard error, say what was being attempted and with which file or address, and never include a Rust panic.

## Acceptance criteria

- `cargo run -p draugr-harness -- 47 --bin <path to slab>` passes every stage.
- `qemu-img info` and `qemu-io` from [QEMU](https://www.qemu.org/) can use the server.
- Unit tests cover request parsing and the range checks, without sockets.
- Integration tests run the server on a port chosen by the system.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
- No `unwrap`, `expect` or panic is reachable from input or I/O.
