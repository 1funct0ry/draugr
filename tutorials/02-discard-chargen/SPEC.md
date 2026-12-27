# 02. Discard and chargen: specification

The program is called `firehose`. It serves and uses two of the oldest testing services on the Internet: **discard**, which swallows everything you send it, and **chargen** (character generator), which sends you text until you hang up. Together they measure how fast a TCP connection can move bytes in each direction.

## Scope

Implemented:

- Discard over TCP ([RFC 863](https://www.rfc-editor.org/rfc/rfc863.html), "TCP Based Discard Service"): server and client
- Character generator over TCP ([RFC 864](https://www.rfc-editor.org/rfc/rfc864.html), "TCP Based Character Generator Service"): server and client

Left out:

- The UDP variants of both services. UDP arrives in tutorial 04.
- Serving several connections at once. Each server handles one connection at a time; tutorial 03 changes that.
- IPv6-specific handling. Whatever `--host` resolves to is used.

## Command line

```text
firehose serve <discard|chargen> [--host HOST] [--port PORT] [--buffer-size BYTES] [--timeout SECS]
firehose send [--host HOST] [--port PORT] [--buffer-size BYTES] [--timeout SECS] [--bytes N]
firehose recv [--host HOST] [--port PORT] [--buffer-size BYTES] [--timeout SECS] [--bytes N] [--null]
```

| Flag | `serve` default | `send` default | `recv` default | Meaning |
|------|-----------------|----------------|----------------|---------|
| `--host` | `127.0.0.1` | `127.0.0.1` | `127.0.0.1` | IP address or host name to listen on, or to connect to |
| `--port` | 9009 (discard), 9019 (chargen) | 9009 | 9019 | TCP port. `serve` accepts 0 to 65535, where 0 lets the system choose. Clients accept 1 to 65535 |
| `--buffer-size` | 65536 | 65536 | 65536 | Size of the block read or written in one call, 1 to 1048576 |
| `--timeout` | 60 | 10 | 10 | Seconds, at least 1. See [Timing](#timing) |

`send` also takes `--bytes N`: send `N` zero bytes (`0x00`) instead of standard input. `N` may be 0.

`recv` also takes `--bytes N`, the number of bytes to receive (at least 1, default 740, which is ten lines), and `--null`, which prints a throughput summary instead of the data.

`--help` works on the program and on every command, and the top-level `--help` lists all three. `--version` prints the program name and version.

## Configuration

Each shared flag can also be set with an environment variable. There is no configuration file in this tutorial.

| Variable | Flag |
|----------|------|
| `FIREHOSE_HOST` | `--host` |
| `FIREHOSE_PORT` | `--port` |
| `FIREHOSE_BUFFER_SIZE` | `--buffer-size` |
| `FIREHOSE_TIMEOUT` | `--timeout` |

Precedence: **flag, then environment variable, then default**. A value from the environment is validated like a flag. `FIREHOSE_PORT` sets the port for whichever command is running.

Logging is controlled by `RUST_LOG`. When it is unset, the level is `info`.

## Protocol

### Overview

Both services run directly over TCP. There are no requests, replies, headers or commands: opening the connection *is* the request.

| Service | Standard port | `firehose` default | Who sends data |
|---------|---------------|--------------------|----------------|
| discard | 9             | 9009               | the client     |
| chargen | 19            | 9019               | the server     |

Ports below 1024 need extra privileges on most systems, so the defaults are higher. The client always opens the connection.

- A **discard** session: the client connects, sends any bytes it likes, and closes. The server reads them and throws them away. It never sends anything.
- A **chargen** session: the client connects and the server immediately starts sending. It continues until the client closes or aborts the connection.

### Message format

Discard has no format: every byte value from `0x00` to `0xFF` is accepted.

RFC 864 allows chargen to send anything and recommends a recognisable pattern. `firehose` uses the RFC's "72 character lines" pattern, and it is **required** here:

- The **ring** is the 95 printable ASCII characters in code order, from space (`0x20`) to `~` (`0x7E`). After `~` comes space again.
- Line `n`, counting from 0, is 72 consecutive characters of the ring, followed by CR LF (`0x0D 0x0A`).
- Line 0 starts at `!` (`0x21`), and each line starts one character later in the ring than the line before. So line `n` starts at byte value `0x20 + ((n + 1) mod 95)`.

The RFC's prose numbers the characters from 0 and its printed example starts line 0 at `!`, not at space. This specification follows the example.

```text
line  0: !"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\]^_`abcdefgh
line  1: "#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\]^_`abcdefghi
line  2: #$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\]^_`abcdefghij
  ...
line 94:  !"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\]^_`abcdefg
line 95: (same as line 0)
```

Line 94 begins with a space. Every line is 74 bytes on the wire, and the whole pattern repeats every 95 lines, or 7030 bytes.

### Framing

There is none. TCP is a stream of bytes, and neither service has messages. The CR LF pairs are part of the data; a receiver does not have to find them.

This matters in both directions:

- One `write` on one side may arrive as many `read`s on the other, and several `write`s may arrive as one `read`. A chargen line can be split anywhere, even between CR and LF.
- A `write` may accept only part of your block. The pattern must continue from the first byte that was *not* accepted: no byte may be repeated or skipped.

### Commands and replies

None. Neither service defines commands, status codes or error replies. A server signals a problem only by closing the connection.

Input sent to a chargen server is read and thrown away. It does not change what the server sends.

### States

| State | discard server | chargen server |
|-------|----------------|----------------|
| Waiting | accept a connection | accept a connection |
| Open | read and drop bytes | write the pattern; read and drop any input |
| Client half-closed (server reads end of file) | close the connection | **keep sending** |
| Client gone (reset, broken pipe) | close the connection | close the connection |
| Idle for `--timeout` | close the connection | close the connection |
| After closing | back to Waiting | back to Waiting |

A *half-close* means one side has finished sending but can still receive. For discard, nothing more can happen, so the session is over. For chargen, a client that has nothing to say may still be listening.

### Timing

- **Idle timeout**, discard server: no byte received for `--timeout` seconds.
- **Idle timeout**, chargen server: not a single byte could be written for `--timeout` seconds, because the client has stopped reading. Input from the client does not count as progress.
- **Idle timeout**, clients: `send` cannot write, or the server does not close; `recv` receives nothing. Time spent waiting for standard input does not count.
- **Connect**: clients give up connecting to each address after `--timeout` seconds.
- TCP's own flow control paces the sender. Neither side adds delays or acknowledgements.

### Example sessions

`C:` is sent by the client, `S:` by the server. `\r\n` marks the two bytes CR LF.

**Discard.** The client sends two blocks and closes its sending side. The server answers with nothing but its own close.

```text
C: (connects to port 9009)
C: hello\r\n
C: more bytes, any bytes
C: (closes its sending side)
S: (closes)
```

**Chargen.** The server starts first. The client ends the session whenever it has had enough.

```text
C: (connects to port 9019)
S: !"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\]^_`abcdefgh\r\n
S: "#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\]^_`abcdefghi\r\n
S: #$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\]^_`abcdefghij\r\n
S: ... (continues)
C: (closes)
```

These are not binary message types, but a hex dump shows where one line ends and the next begins. Bytes 64 to 81 of a chargen stream:

```text
00000040: 6162 6364 6566 6768 0d0a 2223 2425 2627  abcdefgh.."#$%&'
00000050: 2829                                     ()
```

| Offset | Bytes | Meaning |
|--------|-------|---------|
| `0x40`-`0x47` | `61`...`68` | last eight characters of line 0, `a` to `h` |
| `0x48`-`0x49` | `0d 0a` | CR LF |
| `0x4a` | `22` | first character of line 1, `"` |

### Error and edge-case examples

**Client sends data to chargen.** It is ignored.

```text
C: (connects to port 9019)
C: STOP\r\n
S: !"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\]^_`abcdefgh\r\n
S: ... (the pattern, unchanged)
```

**Client half-closes chargen.** The server keeps sending.

```text
C: (connects to port 9019)
C: (closes its sending side)
S: !"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\]^_`abcdefgh\r\n
S: ... (continues)
```

**Client aborts.** The server's next write or read fails with "connection reset" or "broken pipe". This is a normal end of a session, not a server failure.

**Client stops reading.** The buffers on both machines fill, the server's writes stall, and after `--timeout` seconds the server closes the connection and serves the next one.

**Data split across reads.** A discard server that receives `hel` and then `lo` has received 5 bytes, exactly as if they came together. A `recv --bytes 100` client keeps reading until it has 100 bytes, however they arrive.

**More data than asked for.** A `recv --bytes 100` client writes exactly 100 bytes and ignores the rest, even if one read returned more.

**Server closes early.** A `recv --bytes 100` client that gets 10 bytes and then end of file writes those 10 bytes, reports `server closed after 10 of 100 bytes` on standard error, and exits with status 1.

## Behavior

### Command line

- **R1** `--help` and `--version` print to standard output and exit 0. `--help` lists `serve`, `send` and `recv`.
- **R2** A missing or unknown command or service, an unknown flag, or a value out of range (from a flag or a variable) is a usage error.
- **R3** Flags override environment variables, which override defaults.

### Servers

- **R4** `serve` listens on the configured host and port and logs `listening on <address>:<port>`, with the actual port, to standard error. It writes nothing to standard output. If it cannot listen, it exits with status 1 and an error naming the address.
- **R5** A server handles one connection at a time and returns to accepting when it ends. Nothing that happens on one connection stops the server.
- **R6** The discard server reads until end of file, sends no data, then closes.
- **R7** When a discard connection ends, the server logs the peer address and `received <N> bytes in <S>s (<R> MiB/s)`.
- **R8** The chargen server sends the pattern defined above.
- **R9** Every chargen connection starts at line 0. The stream is unbroken whatever the buffer size and however many bytes each write accepts.
- **R10** The chargen server throws away input. End of file on its input does not end the session.
- **R11** The chargen server treats a reset or broken pipe as the normal end of a session, and logs the peer address and `sent <N> bytes in <S>s (<R> MiB/s)`.
- **R12** Each server closes a connection that is idle as defined under [Timing](#timing).
- **R13** On Ctrl-C (SIGINT) a server stops within two seconds, even in the middle of a connection, logs that connection's summary, and exits with status 0.

### Clients

- **R14** `send` transmits standard input, or `--bytes` zero bytes, exactly and in order.
- **R15** After its last byte, `send` closes its sending side, then reads and ignores data until the server closes. Only then does it print `sent <N> bytes in <S>s (<R> MiB/s)` on standard output.
- **R16** `recv` writes exactly `--bytes` bytes of received data to standard output, and nothing else there.
- **R17** With `--null`, `recv` writes no data; it prints `received <N> bytes in <S>s (<R> MiB/s)` on standard output.
- **R18** If the server closes before `recv` has all its bytes, `recv` exits with status 1 and reports `server closed after <X> of <N> bytes`.
- **R19** If standard output is closed by the program reading it (for example `head`), `recv` exits quietly with status 0.
- **R20** A client that is idle as defined under [Timing](#timing) exits with status 1.
- **R21** A client that cannot connect exits with status 1 and an error naming the address.

`<S>` has three decimal places and `<R>` two. `<R>` is bytes divided by 1048576, divided by the elapsed seconds; it must never be infinite or "not a number".

## Limits and timeouts

| Item | Limit |
|------|-------|
| Memory per connection | one buffer of `--buffer-size` bytes, plus a constant amount, however much data flows |
| `--buffer-size` | 1 to 1048576 bytes |
| `--timeout` | at least 1 second |
| Connections served at once | 1; others wait in the operating system's queue |

## Errors and exit codes

| Status | Meaning |
|--------|---------|
| 0 | Success, including a server stopped with Ctrl-C |
| 1 | Runtime failure: cannot listen or connect, connection lost by a client, early close, idle client |
| 2 | Usage error |

Errors and logs go to standard error. Standard output carries only received data (`recv`) and client summaries.

## Acceptance criteria

- Every stage passes: `cargo run -p draugr-harness -- 2 --bin <path>`.
- `send --bytes 1073741824` against your discard server finishes and reports a rate, while memory use stays flat.
- `recv --bytes 1000000` produces 1000000 bytes that follow the pattern.
- A chargen server survives any number of clients that disconnect abruptly.
- No input, from the network or from settings, causes a panic.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
