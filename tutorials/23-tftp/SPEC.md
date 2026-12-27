# 23. TFTP client and server: specification

## Scope

You build one program, `tote`, that is both client and server for the **Trivial File Transfer Protocol** (TFTP), version 2. A client reads a file from a server or writes one to it. TFTP runs over UDP, so the program itself must notice lost, repeated and misdirected packets.

TFTP is defined by [RFC 1350](https://www.rfc-editor.org/rfc/rfc1350). [RFC 1123, section 4.2](https://www.rfc-editor.org/rfc/rfc1123#section-4.2) adds rules that every implementation must follow, and this spec includes them.

**Implemented:** read and write requests, the `octet` and `netascii` modes, lock-step transfer with retransmission and exponential backoff, transfer identifiers, error packets, concurrent transfers, access control, a configuration file and a clean shutdown.

**Left out:**

- **The `mail` mode.** It is obsolete, and RFC 1123 section 4.2.2.1 says not to support it.
- **Option negotiation** ([RFC 2347](https://www.rfc-editor.org/rfc/rfc2347)) and with it larger blocks ([RFC 2348](https://www.rfc-editor.org/rfc/rfc2348)), negotiated timeouts and transfer sizes ([RFC 2349](https://www.rfc-editor.org/rfc/rfc2349)), and windows ([RFC 7440](https://www.rfc-editor.org/rfc/rfc7440)). The server ignores options, which RFC 2347 allows: a client that sends them carries on with plain TFTP.
- **A round-trip time estimate.** RFC 1123 section 4.2.3.2 requires an adaptive timeout and names exponential backoff as the least it can be. `tote` does exactly that.
- **Ignoring broadcast requests** (RFC 1123 section 4.2.3.5). `std` does not tell you which address a datagram was sent to. Listen on a unicast address.
- Running on the standard port by default.

One erratum changes a number you might otherwise copy: in RFC 1350 section 6, "Datagram length < 516" means the TFTP packet, header and data. The last block is the one with **fewer than 512 bytes of data** ([errata 4971 and 7167](https://www.rfc-editor.org/errata/rfc1350)).

The RFCs define what goes over the network. The command line, the output, the configuration file, the defaults, the limits, the error message texts and the access rules below are this tutorial's own rules.

## Command line

```text
tote serve [--host <HOST>] [--port <PORT>] [--root <DIR>] [--writable] [--overwrite]
           [--timeout-ms <MS>] [--retries <N>] [--max-transfers <N>]
           [--max-size <BYTES>] [--config <FILE>]
tote get <REMOTE> [<LOCAL>] [--host <HOST>] [--port <PORT>] [--mode <MODE>]
           [--timeout-ms <MS>] [--retries <N>] [--config <FILE>]
tote put <LOCAL> [<REMOTE>] [--host <HOST>] [--port <PORT>] [--mode <MODE>]
           [--timeout-ms <MS>] [--retries <N>] [--config <FILE>]
tote --help | --version
```

| Command | Effect |
|---|---|
| `serve` | Serve the files under one directory |
| `get` | Copy the server's file `REMOTE` to `LOCAL` |
| `put` | Copy `LOCAL` to the server's file `REMOTE` |

| Flag | Commands | Environment variable | Default | Allowed |
|---|---|---|---|---|
| `--host` | all | `TOTE_HOST` | `127.0.0.1` | IP address or host name |
| `--port` | `get`, `put` | `TOTE_PORT` | `6969` | 1 to 65535 |
| `--port` | `serve` | `TOTE_PORT` | `6969` | 0 to 65535, where 0 lets the system choose |
| `--root` | `serve` | `TOTE_ROOT` | `.` | an existing directory |
| `--writable` | `serve` | none | off | |
| `--overwrite` | `serve` | none | off | |
| `--timeout-ms` | all | `TOTE_TIMEOUT_MS` | `500` | 50 to 10000, the first wait for an answer |
| `--retries` | all | `TOTE_RETRIES` | `5` | 0 to 10 |
| `--max-transfers` | `serve` | `TOTE_MAX_TRANSFERS` | `16` | 1 to 64 |
| `--max-size` | `serve` | `TOTE_MAX_SIZE` | `67108864` (64 MiB) | 0 to 1073741824 bytes, the largest file accepted |
| `--mode` | `get`, `put` | `TOTE_MODE` | `octet` | `octet` or `netascii` |
| `--config` | all | `TOTE_CONFIG` | none | path to a TOML file |

### Client arguments

- `get` without `LOCAL` uses the last component of `REMOTE`: `get boot/menu.txt` writes `menu.txt`. `put` without `REMOTE` uses the last component of `LOCAL`.
- `get REMOTE -` writes the file to standard output. `put - REMOTE` reads it from standard input, and then `REMOTE` is required.
- `REMOTE` must not be empty, and the request packet that carries it must not exceed 512 bytes.

### Output

| Command | Standard output on success |
|---|---|
| `get` to a file | `received N bytes` |
| `get` to `-` | the file and nothing else |
| `put` | `sent N bytes` |
| `serve` | nothing |

`N` is the number of bytes in the **local** file. In `netascii` mode this differs from the number of bytes on the wire.

All logs and error messages go to stderr. The environment variable `RUST_LOG` controls logging; without it, the level is `info`.

## Configuration

`--config` (or `TOTE_CONFIG`) names a TOML file. No file is read unless one is named. A named file that cannot be read is an error.

```toml
# tote.toml
[server]
host = "127.0.0.1"
port = 6969
root = "."
writable = false
overwrite = false
timeout_ms = 500
retries = 5
max_transfers = 16
max_size = 67108864

[client]
host = "127.0.0.1"
port = 6969
mode = "octet"
timeout_ms = 500
retries = 5
```

`serve` uses `[server]`; `get` and `put` use `[client]`. Both tables and every key are optional. An unknown table or key, a value of the wrong type, or a value outside the allowed range is an error.

For each setting, the first of these that is present wins: **flag, environment variable, configuration file, default**. `writable` and `overwrite` are on if either the flag is given or the file says `true`. A relative `root` is relative to the current directory.

## Protocol

### Overview

There are two roles. The **server** waits on one UDP port. The **client** starts every transfer by sending a **request**: a read request (RRQ) to fetch a file, or a write request (WRQ) to send one.

The standard port is **69**, which needs administrator rights to listen on; `tote` uses **6969** by default.

After the request, the file moves in **blocks** of 512 bytes. One side sends DATA packets, the other answers each with an ACK. The sender waits for the ACK before it sends the next block. This is called **lock step**, or stop-and-wait: at any moment at most one packet is on its way, so there is never anything to reorder. The transfer ends with the first block that holds fewer than 512 bytes. There is no closing handshake.

#### Transfer identifiers

Each side of a transfer is identified by a **transfer ID** (TID), which is simply its UDP port number ([section 4](https://www.rfc-editor.org/rfc/rfc1350#section-4)).

1. The client opens a socket on a port the system chooses. That port is its TID. It sends the request to the server's well-known port.
2. The server opens a **new socket** on another port chosen by the system, and answers from it. That port is the server's TID.
3. From then on both sides use these two ports, and the server's well-known port plays no further part.

```text
client:50001  -- RRQ -->  server:6969
client:50001  <- DATA 1 - server:50002
client:50001  -- ACK 1 -> server:50002
```

A packet that arrives from any other address or port does not belong to the transfer. Its sender is told so with error 5, and the transfer carries on undisturbed.

### Message format

Every packet starts with a two byte **opcode**. All numbers are unsigned and **big-endian** (network byte order). A *string* is a sequence of bytes followed by one zero byte.

| Opcode | Packet |
|---|---|
| 1 | RRQ, read request |
| 2 | WRQ, write request |
| 3 | DATA |
| 4 | ACK |
| 5 | ERROR |

```text
RRQ, WRQ   | opcode (2) | filename | 0 | mode | 0 |

DATA       | opcode (2) | block (2) | data (0 to 512) |

ACK        | opcode (2) | block (2) |

ERROR      | opcode (2) | code (2)  | message | 0 |
```

| Packet | Offset | Size | Field | Type | Allowed values |
|---|---|---|---|---|---|
| all | 0 | 2 | Opcode | unsigned | 1 to 5 |
| RRQ, WRQ | 2 | n + 1 | Filename | string | not empty |
| RRQ, WRQ | n + 3 | m + 1 | Mode | string | `octet` or `netascii`, in any mix of upper and lower case |
| DATA | 2 | 2 | Block number | unsigned | the first block is 1 |
| DATA | 4 | 0 to 512 | Data | bytes | |
| ACK | 2 | 2 | Block number | unsigned | the block acknowledged; 0 acknowledges a WRQ |
| ERROR | 2 | 2 | Error code | unsigned | see [ERROR](#error) |
| ERROR | 4 | m + 1 | Message | string | text for a person to read |

### Framing

One datagram is one packet. A datagram arrives whole or not at all, and two are never joined, so no packet carries its own length.

- The length of the data in a DATA packet is the datagram length minus 4.
- A request is at most **512 bytes** long.
- A DATA packet is at most **516 bytes** long. A longer one is illegal. Receive into a buffer larger than that, or you cannot tell.
- A packet shorter than its fixed fields (4 bytes for DATA and ACK), or with an opcode outside 1 to 5, is illegal.
- Bytes after the zero byte that ends the mode are **options** from a later extension. They are ignored.
- Bytes after the fourth in an ACK are ignored.

### Commands and replies

#### RRQ: read request

Sent by the client to the server's port. The server answers with DATA block 1, or with ERROR.

```text
C: 00 01 68 65 6c 6c 6f 2e 74 78 74 00 6f 63 74 65 74 00
```

| Offset | Bytes | Field | Value |
|---|---|---|---|
| 0 | `00 01` | Opcode | 1, RRQ |
| 2 | `68 65 6c 6c 6f 2e 74 78 74 00` | Filename | `hello.txt` |
| 12 | `6f 63 74 65 74 00` | Mode | `octet` |

#### WRQ: write request

Sent by the client to the server's port. The server answers with ACK block **0**, or with ERROR.

```text
C: 00 02 75 70 2e 74 78 74 00 6f 63 74 65 74 00
```

| Offset | Bytes | Field | Value |
|---|---|---|---|
| 0 | `00 02` | Opcode | 2, WRQ |
| 2 | `75 70 2e 74 78 74 00` | Filename | `up.txt` |
| 9 | `6f 63 74 65 74 00` | Mode | `octet` |

#### DATA

Sent by whichever side has the file. The answer is an ACK with the same block number, or ERROR.

```text
S: 00 03 00 01 48 65 6c 6c 6f 2c 20 54 46 54 50 21 0a
```

| Offset | Bytes | Field | Value |
|---|---|---|---|
| 0 | `00 03` | Opcode | 3, DATA |
| 2 | `00 01` | Block number | 1 |
| 4 | `48 65 6c 6c 6f 2c 20 54 46 54 50 21 0a` | Data | `Hello, TFTP!` and a newline, 13 bytes: the last block |

**Block numbers** start at 1 and go up by one. After block 65535 comes block **0**, then 1 again. RFC 1350 does not say what happens there; wrapping to 0 is the common choice.

**The last block** has fewer than 512 bytes of data. A file whose length is a multiple of 512 therefore ends with an **empty** DATA packet, and an empty file is one empty DATA packet:

```text
S: 00 03 00 03          (block 3 of a 1024 byte file: no data)
```

#### ACK

Sent by the receiver of the file. The answer is the next DATA packet, or nothing if the block acknowledged was the last.

```text
C: 00 04 00 01
```

| Offset | Bytes | Field | Value |
|---|---|---|---|
| 0 | `00 04` | Opcode | 4, ACK |
| 2 | `00 01` | Block number | 1 |

#### ERROR

Sent by either side. It is **not acknowledged and not retransmitted**. Except for code 5, it ends the transfer.

```text
S: 00 05 00 01 46 69 6c 65 20 6e 6f 74 20 66 6f 75 6e 64 00
```

| Offset | Bytes | Field | Value |
|---|---|---|---|
| 0 | `00 05` | Opcode | 5, ERROR |
| 2 | `00 01` | Error code | 1 |
| 4 | `46 69 6c 65 20 6e 6f 74 20 66 6f 75 6e 64 00` | Message | `File not found` |

`tote` sends these messages, exactly:

| Code | Message | Sent when |
|---|---|---|
| 0 | `Server busy` | `--max-transfers` transfers are already running |
| 0 | `Server shutting down` | the server is stopped during a transfer |
| 0 | `Transfer interrupted` | the client is stopped during a transfer |
| 0 | `Timed out` | a side gives up after its last retransmission |
| 1 | `File not found` | no such file, or no such directory to write into |
| 2 | `Access violation` | a name or a file that is not allowed, see [Access rules](#access-rules) |
| 3 | `Disk full or allocation exceeded` | the file exceeds `--max-size`, or cannot be written |
| 4 | `Illegal TFTP operation` | a malformed or unexpected packet, or an unsupported mode |
| 5 | `Unknown transfer ID` | a packet from a port that is not part of the transfer |
| 6 | `File already exists` | a write to an existing file without `--overwrite` |

Code 7, `No such user`, belongs to the mail mode. `tote` never sends it. A client reports whatever code and message it receives, from any server.

### Transfer modes

**`octet`** moves the bytes of the file unchanged.

**`netascii`** is for text. On the wire, text uses the conventions of Telnet ([RFC 764](https://www.rfc-editor.org/rfc/rfc764)): a line ends with CR LF, and a CR that does not end a line is followed by a zero byte. `tote` treats a local text file as Unix does, with lines ending in LF.

| Local file | On the wire |
|---|---|
| LF (`0a`) | CR LF (`0d 0a`) |
| CR (`0d`) | CR NUL (`0d 00`) |
| any other byte | the same byte |

The sender translates from left to right in this table, the receiver from right to left.

- The translation happens to the **whole stream**, before it is cut into blocks. Blocks of 512 bytes are blocks of *translated* bytes, so the two bytes of a pair can end up in two different blocks. The receiver must still recognize the pair.
- A receiver that sees a CR followed by neither LF nor NUL, or a CR as the very last byte, keeps the CR as it is. A LF that no CR precedes is also kept.
- `--max-size` counts local bytes, after translation.

Example: the local bytes `61 0a 62 0d 63` (`a`, LF, `b`, CR, `c`) travel as `61 0d 0a 62 0d 00 63`.

### Access rules

A server must limit what its clients can reach (RFC 1123 section 4.2.3.4). TFTP has no passwords, so these rules are all there is. A filename is a path relative to `--root`, with `/` between components.

A request is refused with **error 2** if:

- the name is absolute, or has a `..` component, or contains a control character or bytes that are not UTF-8;
- following symbolic links, it leads outside the root;
- it names something that is not a regular file, such as a directory;
- the system denies permission;
- it is a write request and `--writable` is off.

Otherwise:

- a read of a file that does not exist gets **error 1**;
- a write into a directory that does not exist gets **error 1**: `tote` creates no directories;
- a write to a file that exists, without `--overwrite`, gets **error 6**.

**Writes are all or nothing.** The data goes into a temporary file in the same directory, which takes the requested name only when the last block has arrived. A transfer that fails leaves no temporary file and does not touch an existing file. The client does the same for `get`.

### States

Each transfer is a small state machine. The **sender** holds the file; it is the server after an RRQ and the client during `put`.

| State | Event | Action |
|---|---|---|
| Waiting for ACK `n` | ACK `n`, more data | Send DATA `n + 1`, wait for ACK `n + 1` |
| Waiting for ACK `n` | ACK `n`, block `n` was the last | Done |
| Waiting for ACK `n` | ACK with any other number | **Ignore** |
| Waiting for ACK `n` | Timeout | Send DATA `n` again |
| Waiting for ACK `n` | ERROR | Give up, send nothing |
| Waiting for ACK `n` | Anything else from the peer | Send error 4, give up |

The **receiver** wants block `n + 1`, and the last thing it sent is ACK `n` (or, for a `get` that has no answer yet, the RRQ, with `n` = 0).

| State | Event | Action |
|---|---|---|
| Waiting for DATA `n + 1` | DATA `n + 1`, 512 bytes | Store it, send ACK `n + 1` |
| Waiting for DATA `n + 1` | DATA `n + 1`, fewer bytes | Store it, finish the file, send ACK `n + 1`, dally |
| Waiting for DATA `n + 1` | DATA `n` again | Send ACK `n` again, store nothing |
| Waiting for DATA `n + 1` | DATA with any other number | Ignore |
| Waiting for DATA `n + 1` | Timeout | Send ACK `n` (or the RRQ) again |
| Waiting for DATA `n + 1` | ERROR | Give up, send nothing |
| Waiting for DATA `n + 1` | Anything else from the peer, or DATA over 512 bytes | Send error 4, give up |
| Dallying | The last DATA again | Send the last ACK again |

The client's `put` begins as a sender in the state "waiting for ACK 0", and on timeout sends the WRQ again.

In every state, a datagram from another address or port is answered with error 5 and changes nothing. Before the client has heard from the server it does not yet know the server's TID: the first datagram from the server's **address**, whatever its port, sets it. A datagram from any other address is answered with error 5.

#### The Sorcerer's Apprentice

Look again at the sender's third row. It is the most important rule in this document (RFC 1123 section 4.2.3.1).

Suppose a sender answered a repeated ACK by sending the current block again. One ACK is delayed, the sender times out and repeats DATA `n`, the receiver acknowledges it twice, and now two copies of ACK `n` are on their way. Each produces a DATA `n + 1`, each of those an ACK, and from then on **every packet of the transfer is sent twice**. In a long transfer the duplicates multiply further. The cure: only a **timeout** makes a sender send DATA again.

### Timing

- **Retransmission.** After sending a packet that expects an answer, wait `timeout-ms`. If the answer has not come, send the same packet again and wait **twice** as long, and so on, up to a wait of 30 seconds.
- **Giving up.** After `retries` retransmissions and one more wait, the transfer fails. The side that gives up sends error 0 `Timed out`, if it knows the peer's TID. With the defaults the waits are 0.5, 1, 2, 4, 8 and 16 s.
- **Progress resets.** A packet that advances the transfer sets the wait back to `timeout-ms` and the count of retransmissions to zero.
- **Noise does not.** Ignored, repeated or foreign datagrams never restart the current wait.
- **Dallying** ([section 6](https://www.rfc-editor.org/rfc/rfc1350#section-6)). If the final ACK is lost, the sender repeats the last block. The receiver therefore listens for **twice `timeout-ms`** after its final ACK and acknowledges a repeat, which starts that wait again, at most `retries` times. The file is already in place under its final name before the final ACK is sent.
- A `get` returns when dallying ends. A `put` returns as soon as the final ACK arrives.

### Example sessions

`C:` is the client and `S:` the server. Ports are shown once they matter.

**Reading a small file.**

```text
C:50001 -> S:6969    00 01 "hello.txt" 00 "octet" 00
S:50002 -> C:50001   00 03 00 01 "Hello, TFTP!\n"       13 bytes: last
C:50001 -> S:50002   00 04 00 01
```

**Reading 1024 bytes.** The third block is empty.

```text
C: 00 01 "two.bin" 00 "octet" 00
S: 00 03 00 01  <512 bytes>
C: 00 04 00 01
S: 00 03 00 02  <512 bytes>
C: 00 04 00 02
S: 00 03 00 03
C: 00 04 00 03
```

**Writing a file.**

```text
C:50003 -> S:6969    00 02 "up.txt" 00 "octet" 00
S:50004 -> C:50003   00 04 00 00
C:50003 -> S:50004   00 03 00 01 "new\n"
S:50004 -> C:50003   00 04 00 01            the file now exists; S dallies
```

**A request with options.** Many clients, `curl` among them, ask for extensions. The server answers as if they had not.

```text
C: 00 01 "hello.txt" 00 "octet" 00 "blksize" 00 "1024" 00
S: 00 03 00 01 "Hello, TFTP!\n"
C: 00 04 00 01
```

**A refused request.**

```text
C: 00 01 "nope.txt" 00 "octet" 00
S: 00 05 00 01 "File not found" 00
```

### Error and edge-case examples

**A lost DATA packet.**

```text
S: DATA 1          (lost)
   ... 500 ms ...
S: DATA 1
C: ACK 1
```

**A repeated ACK.** The sender stays quiet.

```text
C: ACK 1
S: DATA 2
C: ACK 1           no answer
C: ACK 2
S: DATA 3
```

**A repeated DATA packet.** The receiver acknowledges it and stores it once.

```text
C: DATA 1
S: ACK 1
C: DATA 1
S: ACK 1
C: DATA 2
```

**A lost final ACK.**

```text
C: DATA 2 (short)
S: ACK 2           (lost)
   ... C times out ...
C: DATA 2
S: ACK 2           S is still dallying
```

**The wrong TID.** A third party sends to the server's transfer port.

```text
S:50002 -> C:50001   DATA 1
X:50009 -> S:50002   ACK 1
S:50002 -> X:50009   00 05 00 05 "Unknown transfer ID" 00
C:50001 -> S:50002   ACK 1                     the transfer carries on
```

**A duplicated request.** The second copy of an RRQ or WRQ from the same address and port, while its transfer is running, is ignored. Otherwise the client would be answered from two TIDs.

```text
C: RRQ "hello.txt"
C: RRQ "hello.txt"     (same source port)
S: DATA 1              once
```

**Malformed requests.** Each of these, sent to the server's port, gets `00 05 00 04`:

| Bytes | What is wrong |
|---|---|
| `00 09 00 00` | unknown opcode |
| `00 04 00 01` | an ACK where only a request belongs |
| `00 01 61 00` | no mode |
| `00 01 61 00 6f 63 74 65 74` | the mode has no zero byte |
| `00 01 00 6f 63 74 65 74 00` | empty filename |
| `00 01 "a" 00 "mail" 00` | unsupported mode |
| a request of 513 bytes | too long |

A datagram of fewer than 2 bytes, and an ERROR packet, sent to the server's port get **no** answer. Answering errors with errors could go on for ever.

**Delivery.** UDP cannot split a packet across reads or deliver two in one read, so those cases do not arise. Loss, duplication, reordering and strangers do, and the rules above cover them.

## Behavior

### Command line and server

- **R1.** `--help` and `--version` work and exit with status 0. A missing command, an unknown flag or a value out of range is a usage error with status 2.
- **R2.** `serve` logs `listening on HOST:PORT` to stderr, with the address it actually bound. If it cannot bind, it exits with status 1 and names the address. A `--root` that is not a directory is status 2.
- **R3.** An RRQ for an allowed file is answered with DATA block 1 from a **new port**, and every later packet of the transfer comes from that port.
- **R4.** The file is sent in blocks of 512 bytes, numbered from 1, each after the ACK of the one before. The last block is shorter than 512 bytes, empty if need be.
- **R5.** Requests follow [Message format](#message-format). The mode is not case sensitive, and bytes after it are ignored.
- **R6.** A request that cannot be served gets the ERROR packet of [Access rules](#access-rules); the `mail` mode and unknown modes get error 4.
- **R7.** On its listening port the server answers a malformed packet, or one that is not a request, with error 4. It ignores ERROR packets and datagrams under 2 bytes. No datagram stops the server.
- **R8.** An unanswered packet is retransmitted as in [Timing](#timing), with exponential backoff, at most `retries` times.
- **R9.** A repeated or old ACK never causes a retransmission, and does not restart the wait.
- **R10.** Transfers run at the same time, each on its own socket.
- **R11.** A datagram from another address or port is answered with error 5 and does not affect the transfer.
- **R12.** A request from the address and port of a running transfer is ignored.
- **R13.** With `--max-transfers` transfers running, a new request gets error 0 `Server busy`.
- **R14.** An illegal packet from the peer during a transfer is answered with error 4 and ends it. An ERROR from the peer ends it with no answer.

### Writing

- **R15.** Without `--writable`, a WRQ gets error 2.
- **R16.** An accepted WRQ is answered with ACK 0, and each DATA block with its ACK. The file holds exactly the bytes sent. It appears under its name only when complete, and before the final ACK is sent. A failed transfer leaves nothing behind.
- **R17.** Existing files, missing directories and files over `--max-size` are refused as in [Access rules](#access-rules) and the [error table](#error).
- **R18.** A receiver dallies after its final ACK and acknowledges the last block again if it is repeated.
- **R19.** A repeat of the block already acknowledged is acknowledged again and stored once.

### Client

- **R20.** `get` sends an RRQ with `REMOTE` and the mode, stores the file as in [Client arguments](#client-arguments) and prints as in [Output](#output).
- **R21.** The client takes the server's TID from the first reply, and answers any other sender with error 5.
- **R22.** An ERROR from the server is reported on stderr as `server error CODE: MESSAGE`, with control characters replaced by `?`, and the exit status is 1. An existing local file is left as it was.
- **R23.** An unanswered request is retransmitted from the same port, with backoff. When the client gives up it reports `timed out` and the server's address, and exits with status 1.
- **R24.** `put` sends a WRQ, waits for ACK 0, sends the file and prints as in [Output](#output). If `LOCAL` cannot be opened, it fails without sending anything.

### Modes, settings and stopping

- **R25.** A sender in `netascii` mode translates as in [Transfer modes](#transfer-modes), across block boundaries.
- **R26.** A receiver in `netascii` mode translates back, including pairs split between two blocks.
- **R27.** Block 65535 is followed by block 0, so files of more than 32 MiB transfer correctly.
- **R28.** Settings follow the precedence and validation in [Configuration](#configuration).
- **R29.** On Ctrl-C (SIGINT), `serve` sends error 0 `Server shutting down` to every running transfer, removes temporary files and exits with status 0.
- **R30.** On Ctrl-C during `get` or `put`, the client sends error 0 `Transfer interrupted` if it knows the server's TID, removes any temporary file and exits with status 1.

## Limits and timeouts

| Limit | Value |
|---|---|
| Data per block | 512 bytes |
| Request length | 512 bytes |
| First wait for an answer | `timeout-ms`, default 500 ms |
| Longest wait | 30 s |
| Retransmissions per packet | `retries`, default 5 |
| Dallying | 2 × `timeout-ms` |
| Concurrent transfers | `max-transfers`, default 16 |
| Accepted file size | `max-size`, default 64 MiB |

A UDP source address can be forged. A forged RRQ makes a server send data to someone who never asked, and repeat it several times. TFTP has no way to prevent this, so listen on `127.0.0.1` unless you have a reason not to, and serve only files that anyone may read.

## Errors and exit codes

| Status | Meaning | Examples |
|---|---|---|
| 0 | Success | file transferred, server stopped by Ctrl-C |
| 1 | The transfer or the system failed | timeout, server error, local file problem, cannot bind, client interrupted |
| 2 | Something is wrong with what you gave the program | unknown flag, value out of range, bad configuration, root is not a directory |

Error messages go to stderr, say what was being attempted, and never include a Rust panic.

## Acceptance criteria

- `cargo run -p draugr-harness -- 23 --bin <path to tote>` passes every stage.
- `curl` can read from and write to `tote serve`.
- A file of several megabytes survives `put` then `get` unchanged.
- Unit tests cover packet encoding and parsing, netascii translation with pairs split across blocks, the block number wrap, the backoff schedule and the filename rules.
- Integration tests run the server on a loopback port chosen by the system and transfer files with your own client.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
- No `unwrap`, `expect` or panic is reachable from input or I/O.
