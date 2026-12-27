# 06. netcat clone: specification

You will build one program, `duplex`, that connects standard input and standard output to a TCP connection. It can open the connection or wait for one.

## Scope

**Implemented:** TCP, as a client (`connect`) and as a server (`listen`), with copying in both directions at once, half-close in both directions, timeouts, a configuration file and a clean stop on Ctrl-C.

**Left out:**

- UDP (`nc -u`). Tutorials 04 and 05 cover UDP.
- Port scanning (`nc -z`). That is tutorial 08.
- Running a program on the connection (`nc -e`). It gives whoever connects a shell on your machine, and it is left out on purpose.
- Proxies, Unix-domain sockets, TLS and serving several connections at the same moment.

**There is no netcat standard.** netcat is a program, first written in the 1990s, and its many versions disagree on options and on when to quit. This specification is the authority for `duplex`. The protocol underneath is TCP, defined by [RFC 9293](https://www.rfc-editor.org/rfc/rfc9293), mainly [section 3.6](https://www.rfc-editor.org/rfc/rfc9293#section-3.6) on closing a connection. No verified [erratum](https://www.rfc-editor.org/errata/rfc9293) changes that section.

## Command line

```text
duplex connect [OPTIONS] <HOST> <PORT>
duplex listen  [OPTIONS] <PORT>
duplex --help | --version
```

| Command | Effect |
|---|---|
| `connect` | Open a connection to `HOST:PORT` |
| `listen` | Wait for a connection on `PORT` |

`HOST` is an IP address or a host name. `PORT` is 1 to 65535 for `connect`. For `listen` it is 0 to 65535, where 0 lets the system choose.

Options of both commands:

| Flag | Environment variable | Default | Allowed |
|---|---|---|---|
| `--idle-timeout <SECS>` | `DUPLEX_IDLE_TIMEOUT` | none (wait for ever) | 1 to 3600 |
| `--quit-after <SECS>` | `DUPLEX_QUIT_AFTER` | none (wait for ever) | 0 to 3600 |
| `--close-on-eof` | none | off | |
| `--no-shutdown` | none | off | |
| `--crlf` | none | off | |
| `--recv-only` | none | off | |
| `--config <FILE>` | `DUPLEX_CONFIG` | none | path to a TOML file |
| `-v`, `--verbose` | none | off | may be repeated |

Only for `connect`:

| Flag | Environment variable | Default | Allowed |
|---|---|---|---|
| `--connect-timeout <SECS>` | `DUPLEX_CONNECT_TIMEOUT` | `10` | 1 to 3600 |

Only for `listen`:

| Flag | Environment variable | Default | Allowed |
|---|---|---|---|
| `--host <HOST>` | `DUPLEX_HOST` | `127.0.0.1` | IP address or host name |
| `--keep-open` | none | off | needs `--recv-only` |

**Standard output carries only the bytes received from the peer.** Logs and errors go to standard error. The log level is `warn`; `-v` makes it `info` and `-vv` `debug`. The environment variable `RUST_LOG`, when set, overrides all three.

## Configuration

`--config` (or `DUPLEX_CONFIG`) names a TOML file. No file is read unless one is named.

```toml
# duplex.toml
[connect]
connect_timeout = 10

[listen]
host = "127.0.0.1"

[transfer]
# idle_timeout = 60
# quit_after = 5
```

`[transfer]` applies to both commands. Every table and every key is optional. A named file that cannot be read, an unknown table or key, a value of the wrong type, or a value outside the allowed range is an error.

For each setting, the first of these that is present wins: **flag, environment variable, configuration file, default**.

## Protocol

### Overview

There are two roles, and they differ only in how the connection starts. The **listener** waits on a TCP port. The **connector** opens a connection to it. netcat has no standard port; the examples here use 7006.

Once connected, the two ends are equals. Either may speak first, both may speak at the same time, and either may finish first. A session is:

1. The connector opens a TCP connection.
2. Each side sends whatever bytes it likes, whenever it likes.
3. Each side, when it has nothing more to send, **half-closes**: it closes its sending direction, which TCP sends as a `FIN`.
4. When both directions are closed, the connection is over.

### Message format

There are no messages. Each direction is a sequence of 8-bit bytes with no structure:

```text
stream = *OCTET          ; zero or more bytes, each 0x00 to 0xFF
```

No byte is special, and `duplex` changes none of them, except for what you ask of it with `--crlf`. There are no message types, so there is no field table.

### Framing

There is none. TCP keeps bytes in order but does not keep the boundaries between writes: one write can arrive as several reads, and several writes as one read. `duplex` passes on whatever each read returns, at once. There is no maximum size for a stream.

The only boundary is the **end of a stream**: after the last byte, the `FIN`. On the receiving side, `read` returns 0 bytes.

### Commands and replies

There are no commands, opcodes or reply codes. What TCP itself can tell you is this:

| Event on the wire | Meaning | What your program sees |
|---|---|---|
| Data | Bytes for you | `read` returns 1 or more |
| `FIN` | "I will send no more. I can still receive." | `read` returns 0, every time from now on |
| `RST` | "This connection is broken. Drop it." | `read` or `write` fails |

A `FIN` takes up one place in the stream, after the last data byte, so it can never overtake data ([section 3.4](https://www.rfc-editor.org/rfc/rfc9293#section-3.4)).

### Half-close

RFC 9293 puts it this way: CLOSE means "I have no more data to send", and the side that closed may go on receiving until the other side closes too ([section 3.6](https://www.rfc-editor.org/rfc/rfc9293#section-3.6)). The two directions are closed separately ([section 3.6.1](https://www.rfc-editor.org/rfc/rfc9293#section-3.6.1)).

This matters whenever one side must see the end of the input before it can answer: a program that sorts lines, computes a checksum or receives a whole file. It learns that the input ended from your `FIN`, and it answers over the direction that is still open.

Closing the whole socket is different. If a socket is closed while received data is still unread, or data arrives afterwards, the system typically sends `RST`, and the `RST` can destroy data that was already on its way ([sections 3.5.2 and 3.6.1](https://www.rfc-editor.org/rfc/rfc9293#section-3.6.1)).

A receiver **cannot tell** a half-close from a full close: both send the same `FIN`. It finds out only when it sends data and gets a `RST` back.

### States

`duplex` tracks its two directions separately.

**Sending** (standard input to the connection):

| State | Event | Action | Next state |
|---|---|---|---|
| Open | Input arrives | Send it | Open |
| Open | End of input | Shut down the sending side (not with `--no-shutdown`) | Done |
| Open | Reading input or sending fails | Stop sending; remember the failure | Done (failed) |

**Receiving** (the connection to standard output):

| State | Event | Action | Next state |
|---|---|---|---|
| Open | Bytes arrive | Write them to standard output and flush | Open |
| Open | `FIN` | | Done |
| Open | The connection fails (`RST`) | **End the program**, status 1 | |
| Open | Writing to standard output fails | **End the program**, status 1 | |

**The session:**

| Event | Action |
|---|---|
| Both directions are done | Close. Status 0, or 1 if either failed |
| Receiving is done and `--close-on-eof` is set | Close without waiting for input. Status 0, or 1 if sending had failed |
| `--quit-after` seconds since sending became done | Close without waiting for the peer. Status 0, or 1 if sending had failed |
| `--idle-timeout` seconds without a byte either way | Close. Status 1 |
| Ctrl-C | Shut down the sending side, close. Status 130 (see R24) |

With `--recv-only`, standard input is never read, nothing is sent and the sending side is **not** shut down. Sending counts as done from the start, but does not start the `--quit-after` timer. The session ends when receiving ends.

### Timing

- Bytes are passed on as soon as they are read, in both directions. Nothing waits for a newline or a full buffer.
- There are no keepalives. A peer that vanishes without sending anything may leave the connection open for ever, unless you set `--idle-timeout`.
- The idle timer starts when the connection is established and restarts whenever a byte is received or sent. It does not run while waiting for a connection.
- The `--quit-after` timer starts when the input has ended and all of it has been sent.
- After a close, the side that closed first keeps the connection in `TIME-WAIT` for a while ([section 3.6.1](https://www.rfc-editor.org/rfc/rfc9293#section-3.6.1)). This is normal.

### Example sessions

`C:` marks bytes the connector sends and `L:` bytes the listener sends. Invisible bytes are written as `\n` and `\r`.

**Plain conversation**, either side speaking when it likes:

```text
   (C connects to port 7006)
L: welcome\n
C: hello\n
C: anyone there?\n
L: yes\n
C: (FIN)
L: bye\n
L: (FIN)
   (both exit with status 0)
```

**Request, then reply.** The listener sorts its input, so it can answer only after the `FIN`:

```text
C: pear\napple\n
C: (FIN)
L: apple\npear\n
L: (FIN)
```

**The listener finishes first.** The connector goes on sending:

```text
L: go ahead\n
L: (FIN)
C: line one\n
C: line two\n
C: (FIN)
```

**Binary data** passes through unchanged:

```text
00000000: 00ff fe0d 0a80                           ......
```

| Offset | Byte | Note |
|---|---|---|
| 0 | `00` | NUL, not a terminator |
| 1 to 2 | `ff fe` | never valid in UTF-8 |
| 3 to 4 | `0d 0a` | `\r\n`, passed through as is |
| 5 | `80` | a UTF-8 continuation byte on its own |

**`--crlf`** changes only what is sent. The input `a\nb\r\nc` goes out as:

```text
C: a\r\nb\r\nc
```

```text
00000000: 610d 0a62 0d0a 63                        a..b..c
```

An LF that already follows a CR gets no second one, **even if the CR and the LF came from different reads**:

```text
input read 1:  c\r         sent: c\r
input read 2:  \nd\n       sent: \nd\r\n
```

A CR on its own is sent as it is.

### Error and edge-case examples

**One message split across reads** is printed as it arrives:

```text
L: hel
   (pause)
L: lo\n

stdout: hel, then lo\n
```

**Several messages in one read** are not told apart: `L: a\nb\n` is printed as those four bytes.

**An empty stream** is valid. If both sides send `FIN` at once with no data, both exit 0 and print nothing.

**Nobody is listening.** The system answers the connection attempt with `RST`.

```text
$ duplex connect 127.0.0.1 9
stderr contains: 127.0.0.1:9
status 1
```

**The connection is reset.** The listener closes while data it has not read is waiting:

```text
C: unread\n
L: (RST)
   (the connector exits with status 1, even though its input is still open)
```

**Sending to a peer that has gone.** The peer closed completely, which looks like a half-close at first:

```text
L: (FIN)                        the connector keeps sending
C: first\n                      accepted by the system
L: (RST)                        the peer's system has no such connection
C: second\n                     the write fails: status 1
```

Note that `first\n` was **lost** although the write succeeded. TCP alone cannot tell a sender that its data was read.

**Silence** with `--idle-timeout 1`: after one second the connector sends `FIN`, closes, reports `idle` on standard error and exits with status 1.

## Behavior

### Command line

- **R1.** `--help` and `--version` print to standard output and exit 0. A missing or unknown subcommand, a missing argument, an unknown flag or a value out of range is a usage error (status 2).

### Connect and receive

- **R2.** `connect` opens a TCP connection to `HOST:PORT`. A name can resolve to several addresses: each is tried in turn. If none works, the status is 1 and the error names the host and port, as in `127.0.0.1:7006`.
- **R3.** Every byte received is written to standard output, unchanged, in order, and flushed at once.
- **R4.** When the peer's stream has ended and sending is done, the program exits.

### Send

- **R5.** Bytes from standard input are sent unchanged, as soon as they are read, while receiving continues.
- **R6.** Neither direction waits for the other, for any amount of data, with bounded memory.

### Half-close

- **R7.** At end of input, all remaining data is sent, then the sending side is shut down. Receiving continues until the peer's stream ends.
- **R8.** When the peer's stream ends first, sending continues until end of input.

### Failures

- **R9.** If receiving fails, the program exits at once with status 1, without waiting for input. The error names the peer's address.
- **R10.** If sending fails, sending stops and receiving continues to its end. The status is then 1.
- **R11.** If standard output cannot be written, for instance because a pipe was closed, the status is 1. The program does not panic.

### Listen

- **R12.** `listen` binds `--host` and `PORT`, accepts **one** connection, stops listening, and then behaves like `connect`.
- **R13.** If it cannot listen, the status is 1 and the error names the address.
- **R14.** At level `info`, the program logs `listening on <address>:<port>` with the actual port, `connection from <address>`, or `connected to <address>`.

### Timeouts

- **R15.** With `--idle-timeout`, a connection with no byte in either direction for that long is closed, with status 1 and a message containing `idle`.
- **R16.** With `--quit-after`, the program closes and exits that many seconds after sending is done, whether or not the peer has finished. Data received before then is written.
- **R17.** Each connection attempt gives up after `--connect-timeout` seconds.

### Options

- **R18.** With `--close-on-eof`, the program exits as soon as the peer's stream has ended and been written, without waiting for input.
- **R19.** With `--no-shutdown`, end of input does not shut down the sending side.
- **R20.** With `--crlf`, every LF in the input that does not follow a CR is sent as CR LF. Received data is not changed.
- **R21.** With `--recv-only`, standard input is not read, nothing is sent and the sending side is not shut down.
- **R22.** `listen --keep-open` serves connections one after another until interrupted. It needs `--recv-only`; without it, the status is 2. An error or idle timeout on one connection closes that connection, is logged, and does not stop the listener.

### Configuration and shutdown

- **R23.** Settings follow the precedence and validation in [Configuration](#configuration).
- **R24.** On Ctrl-C (SIGINT), the program shuts down the sending side of any connection and exits within 2 seconds: with status 0 for a `--keep-open` listener, and 130 otherwise.

## Limits and timeouts

| Limit | Value |
|---|---|
| Data per direction | no limit |
| Buffer per direction | fixed size of your choice, for example 8 KiB |
| Connections served at once | 1 (with `--keep-open`, others wait in the system's queue) |
| Connect | `--connect-timeout` per address, default 10 s |
| Idle | `--idle-timeout`, off by default |
| Wait for the peer after end of input | `--quit-after`, off by default |

`listen` accepts whoever arrives first and checks nothing. Anyone who can reach the port can read what you send and write to your standard output, which may be a terminal or a file. Keep `127.0.0.1` unless you mean to be reachable.

## Errors and exit codes

| Status | Meaning | Examples |
|---|---|---|
| 0 | Success | both directions ended; `--keep-open` listener stopped with Ctrl-C |
| 1 | Something went wrong while running | cannot connect or listen, reset, send failed, idle timeout |
| 2 | Something is wrong with what you gave the program | unknown flag, value out of range, bad configuration |
| 130 | Interrupted | Ctrl-C |

Error messages go to standard error, say what was being attempted, and never include a Rust panic.

## Acceptance criteria

- `cargo run -p draugr-harness -- 6 --bin <path to duplex>` passes every stage.
- `duplex` talks to `nc` and `socat` in both roles.
- A file sent through `duplex` to `duplex` arrives byte for byte.
- Unit tests cover the CR LF conversion, including pairs split between calls, and the configuration precedence.
- Integration tests transfer data both ways over loopback on a port chosen by the system.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
- No `unwrap`, `expect` or panic is reachable from input or I/O.
