# 49. Event-loop echo server: specification

You will build one program, `gyre`, with two subcommands: a server that echoes thousands of connections from a single thread, and a load client that opens many connections at once and checks every byte that comes back.

## Scope

**Implemented:**

- The TCP service of [RFC 862](https://www.rfc-editor.org/rfc/rfc862) (Echo Protocol), served by one thread with non-blocking sockets.
- A concurrent client that drives the server the same way, also from one thread.

**Left out:**

- The UDP echo service of RFC 862 (tutorial 05 covers it).
- TLS, authentication and IPv6-specific options.
- Spreading connections over several event loops or threads.
- Windows. The signal handling used here is for Unix-like systems (Linux, macOS).

There is no RFC for the load client. Everything it sends and expects is defined below.

## Command line

```text
gyre serve [--host HOST] [--port PORT] [--idle-timeout SECS] [--max-conns N]
           [--buffer BYTES] [--config FILE]
gyre swarm [--host HOST] [--port PORT] [--connections N] [--rounds N]
           [--size BYTES] [--timeout SECS] [--config FILE]
gyre --help | --version
```

| Command | Effect |
|---|---|
| `serve` | Run the echo server until Ctrl-C |
| `swarm` | Open many connections to an echo server, verify the echoes, print a summary |

| Flag | Commands | Default | Allowed | Meaning |
|---|---|---|---|---|
| `--host` | both | `127.0.0.1` | IP address or host name | Address to listen on, or to connect to |
| `--port` | both | `7007` | `serve`: 0 to 65535 (0 lets the system choose). `swarm`: 1 to 65535 | TCP port |
| `--idle-timeout` | `serve` | `60` | 1 to 86400 | Seconds without progress before a connection is closed |
| `--max-conns` | `serve` | `1024` | 1 to 100000 | Most connections open at once |
| `--buffer` | `serve` | `16384` | 64 to 1048576 | Most bytes waiting to be echoed, per connection |
| `--connections` | `swarm` | `10` | 1 to 10000 | Connections opened at once |
| `--rounds` | `swarm` | `10` | 1 to 1000000 | Messages each connection sends, one after another |
| `--size` | `swarm` | `64` | 1 to 33554432 | Bytes in each message |
| `--timeout` | `swarm` | `10` | 1 to 3600 | Seconds without progress before a connection counts as failed |
| `--config` | both | none | path to a TOML file | See [Configuration](#configuration) |

A host name is resolved once, at startup, and the first address is used.

`--help` and `--version` are available, and `--help` lists both subcommands.

`serve` writes nothing to standard output. Logs and error messages go to standard error. `RUST_LOG` controls logging; without it the level is `info` for `serve` and `warn` for `swarm`.

## Configuration

Each flag can also be set with an environment variable: `GYRE_HOST`, `GYRE_PORT`, `GYRE_IDLE_TIMEOUT`, `GYRE_MAX_CONNS`, `GYRE_BUFFER`, `GYRE_CONNECTIONS`, `GYRE_ROUNDS`, `GYRE_SIZE`, `GYRE_TIMEOUT` and `GYRE_CONFIG`.

`--config` (or `GYRE_CONFIG`) names a TOML file. No file is read unless one is named.

```toml
# gyre.toml
[server]
host = "127.0.0.1"
port = 7007
idle_timeout = 60
max_conns = 1024
buffer = 16384

[swarm]
host = "127.0.0.1"
port = 7007
connections = 10
rounds = 10
size = 64
timeout = 10
```

Both tables and every key are optional. `serve` reads `[server]` and `swarm` reads `[swarm]`. Unknown tables and keys are errors, and so are values outside the ranges above. A named file that cannot be read or parsed is an error.

For each setting, the first of these that is present wins: **flag, environment variable, configuration file, default**.

## Protocol

### Overview

There are two roles. The **server** listens on a TCP port. The **client** connects to it. The standard echo port is 7; ports below 1024 usually need special privileges, so `gyre` uses **7007**.

The client speaks first. The server sends no greeting and no goodbye. A session is:

1. The client opens a TCP connection.
2. The client sends bytes, and the server sends the same bytes back, as often as the client likes.
3. The client finishes sending and closes its sending half (a **half-close**, a TCP `FIN`), while it keeps reading.
4. The server reads end of file (EOF), sends what is still waiting, and closes.

### Message format

There are no messages. The data is a sequence of bytes with no structure:

```text
stream = *OCTET          ; zero or more bytes, each 0x00 to 0xFF
```

The server interprets none of them.

### Framing

There is none. TCP is a byte stream: one write can arrive as several reads, and several writes as one read. The server echoes whatever each read returns, without waiting for more. There is no maximum total size.

The client knows how many bytes it sent, so it knows how many to expect back.

### Commands and replies

There are no commands, opcodes or reply codes. The only reply to data is the same data.

### The load client's data

So that a fake or faulty server can be caught, `swarm` sends a known pattern. Number connections `c` from 0 and rounds `r` from 0. Byte `k` of that message (from 0) is the lowercase letter at position `(c + r + k) mod 26`, where `a` is position 0.

| Connection | Round | `--size` | Message |
|---|---|---|---|
| 0 | 0 | 5 | `abcde` |
| 0 | 1 | 5 | `bcdef` |
| 1 | 0 | 5 | `bcdef` |
| 0 | 0 | 30 | `abcdefghijklmnopqrstuvwxyzabcd` |

One connection does this:

1. Connect.
2. For each round: send the message, and read until as many bytes have come back. Reading does not wait for the sending to finish.
3. After the last round, close the sending half and read to EOF. Any further byte is an error.

A round is **completed** when all its bytes have come back and match.

### States

A connection in the server:

| State | Event | Action | Next state |
|---|---|---|---|
| Open | Bytes arrive and there is room | Read them, try to send them back | Open |
| Open | `--buffer` bytes are waiting to be sent | Stop reading from this connection | Full |
| Full | Some waiting bytes are sent | Read again | Open |
| Open, Full | EOF read, bytes still waiting | Keep sending | Draining |
| Open | EOF read, nothing waiting | Close | Closed |
| Draining | Last byte sent | Close | Closed |
| Open, Full, Draining | No byte read or written for `--idle-timeout` seconds | Log `idle timeout`, close | Closed |
| Open, Full, Draining | Read or write error | Log it, close | Closed |

No input is invalid, so there is no "bad message" case.

### Timing

Bytes come back in the order they were sent. The server adds no delay and never collects data until a line ends or a buffer fills. There are no keepalives or retransmissions of its own.

### Example sessions

`C:` marks bytes the client sends and `S:` bytes the server sends. Invisible bytes are written as `\n` and `\r`.

One line, from connect to close:

```text
   (client connects)
C: hello\n
S: hello\n
C: (FIN)
S: (FIN)
```

Two clients at once. Neither waits for the other:

```text
A: (connects)
B: (connects)
B: two\n
S→B: two\n
A: one\n
S→A: one\n
```

`swarm --connections 1 --rounds 2 --size 4`:

```text
   (client connects)
C: abcd
S: abcd
C: bcde
S: bcde
C: (FIN)
S: (FIN)
```

Bytes that are not text:

```text
00000000: 00ff fe0d 0a80                           ......
```

| Offset | Byte | Note |
|---|---|---|
| 0 | `00` | NUL, not a terminator |
| 1 to 2 | `ff fe` | never valid in UTF-8 |
| 3 to 4 | `0d 0a` | `\r\n`, passed through |
| 5 | `80` | a UTF-8 continuation byte on its own |

### Error and edge-case examples

One message split across reads is echoed part by part:

```text
C: hel
S: hel
C: lo\n
S: lo\n
```

Several lines in one read are just bytes:

```text
C: a\nb\nc\n
S: a\nb\nc\n
```

A client that sends a great deal and reads nothing. The server holds at most `--buffer` bytes for it and stops reading. TCP then slows the client down. This is **backpressure**:

```text
C: (writes continuously, reads nothing)
   (kernel buffers fill in both directions; the client's writes block)
   (other clients are served as usual)
C: (starts reading)
S: every byte, in order
```

Half-close with data still waiting. Everything comes back before the server closes:

```text
C: (much data)
C: (FIN)
S: (all of it)
S: (FIN)
```

A third client when `--max-conns 2` is reached is accepted and closed at once:

```text
   (A and B connected)
C: (connects)
S: (FIN)
```

A client that resets its connection affects only that connection.

## Behavior

### Command line

- **R1.** `--help` and `--version` print to standard output and exit 0. A missing or unknown subcommand, an unknown flag, or a value out of range is a usage error (exit 2).

### Server

- **R2.** Once listening, the server logs a line containing `listening on <address>:<port>` with the actual port. It keeps running until interrupted. An accepted connection that sends nothing receives nothing.
- **R3.** If it cannot listen on the address, it exits 1 and the error names the address.
- **R4.** Every byte received is sent back unchanged, in order and as soon as it is read.
- **R5.** Any number of connections up to `--max-conns` are served at the same time. A silent or slow connection does not delay another.
- **R6.** When a client closes its sending half, the server sends all remaining data and then closes.
- **R7.** An error on one connection, including a reset, is logged and closes only that connection.
- **R8.** A write that the socket accepts only partly, or not at all, loses, repeats or reorders nothing.
- **R9.** The server holds at most `--buffer` bytes waiting per connection and stops reading from a connection that is full. It resumes when there is room. A connection that sends continuously does not stop the others from being served.
- **R10.** When `--max-conns` connections are open, a further one is closed immediately and a line containing `connection limit` is logged. A slot is free as soon as a connection closes.
- **R11.** An error from accepting a connection (such as running out of file descriptors) is logged, retried after a pause of about 100 ms, and never ends the server or makes it spin.
- **R12.** A connection with no byte read or written for `--idle-timeout` seconds is closed, and a line containing `idle timeout` is logged. The timer restarts whenever a byte moves.
- **R13.** The server uses one thread for all connections, and uses no processor time while nothing happens.

### Load client

- **R14.** `swarm` opens its connections without blocking, so that they are all in progress at the same time.
- **R15.** Each connection sends the [pattern](#the-load-clients-data), verifies the echo, and then half-closes and reads to EOF. It reads while it is still sending, so any `--size` works.
- **R16.** A connection fails if it cannot connect, gets a wrong or extra byte, gets EOF early, has an I/O error, or makes no progress (connecting, reading or writing) for `--timeout` seconds. A failure is logged as `connection <c>: <reason>`, with the server address in the reason for a failure to connect. The other connections continue.
- **R17.** When every connection has finished, `swarm` prints exactly these three lines to standard output, where `bytes` counts `--size` for every completed round and `elapsed` is the whole run in milliseconds:

  ```text
  connections: 10 ok, 0 failed
  bytes: 6400 echoed
  elapsed: 12 ms
  ```

  It exits 0 if no connection failed, otherwise 1.

### Configuration and shutdown

- **R18.** Settings come from flags, environment, the configuration file and defaults, as described under [Configuration](#configuration). A bad configuration is a usage error (exit 2) that names the file.
- **R19.** On `SIGINT` or `SIGTERM` the server closes its sockets and exits 0 within 2 seconds, even if a client is not reading. Its last log line contains `served <N> connections, echoed <B> bytes`: `N` counts connections accepted and served (not those refused), `B` the bytes sent back. Bytes still waiting for a client may be discarded.
- **R20.** On `SIGINT` or `SIGTERM`, `swarm` stops, counts unfinished connections as failed, prints the summary and exits 1.

## Limits and timeouts

| Limit | Value |
|---|---|
| Connections served at once | `--max-conns`, default 1024 |
| Bytes waiting per connection | `--buffer`, default 16 KiB |
| Total data per connection | No limit |
| Server idle timeout | `--idle-timeout`, default 60 s |
| Client progress timeout | `--timeout`, default 10 s |
| Pause after a failed accept | about 100 ms |

The operating system also limits the number of open files per process (`ulimit -n`, often 256 on macOS). Each connection uses one.

## Errors and exit codes

| Code | Meaning | Examples |
|---|---|---|
| 0 | Success | All echoes verified; `--help`; server stopped with Ctrl-C |
| 1 | Failure while running | Address in use, a failed `swarm` connection, interrupted `swarm` |
| 2 | Usage error | Unknown flag, `--port 70000`, bad configuration file |

Errors go to standard error with enough context to act on: what was being done, to which address, and why it failed. The program never panics on bad input or a network failure.

## Acceptance criteria

1. `cargo run -p draugr-harness -- 49 --bin <your binary>` passes every stage.
2. `nc 127.0.0.1 7007` returns each line you type, while `gyre swarm --connections 200` runs against the same server.
3. `gyre swarm` also works against another echo server, such as `socat TCP-LISTEN:7007,bind=127.0.0.1,reuseaddr,fork EXEC:cat`.
4. While 200 idle connections are open, the server has one thread and uses close to 0% CPU.
5. While one client floods the server, another is answered without noticeable delay.
6. Under `ulimit -n 32`, more clients than fit do not crash the server or make it use a whole processor.
7. Unit and integration tests pass, and `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
