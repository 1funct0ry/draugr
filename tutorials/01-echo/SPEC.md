# 01. Echo server and client: specification

You will build one program, `recho`, with two subcommands: a server that sends back every byte it receives, and a client that sends data and checks that the same data returns.

## Scope

**Implemented:** the TCP service of [RFC 862](https://www.rfc-editor.org/rfc/rfc862) (Echo Protocol), with a client for it.

**Left out:**

- The UDP echo service of RFC 862. Tutorial 05 covers it.
- Serving several clients at the same moment. This server handles one connection at a time; threads arrive in tutorial 03.
- A configuration file. It arrives in tutorial 03.

## Command line

```text
recho serve [--host HOST] [--port PORT] [--timeout DURATION]
recho send  [--host HOST] [--port PORT] [--timeout DURATION] [MESSAGE]
```

| Flag        | `serve` default | `send` default | Meaning |
|-------------|-----------------|----------------|---------|
| `--host`    | `127.0.0.1`     | `127.0.0.1`    | IP address or host name to listen on, or to connect to |
| `--port`    | `7007`          | `7007`         | TCP port. `serve` accepts 0 to 65535, where 0 lets the system choose. `send` accepts 1 to 65535 |
| `--timeout` | `60s`           | `10s`          | A [duration](#durations), at least 1 second. See [Limits and timeouts](#limits-and-timeouts) |

`MESSAGE` is optional. If you give it, the client sends it followed by one line feed (`\n`). If you leave it out, the client sends its standard input.

`--help` and `--version` are available, and `--help` lists both subcommands.

### Durations

`--timeout` and `RECHO_TIMEOUT` accept either of these:

- A whole number, which means seconds: `90`.
- A number with a unit, in the format of the [`humantime`](https://docs.rs/humantime/latest/humantime/fn.parse_duration.html) crate: `90s`, `2m`, `1h 30m`, `1500ms`. In a shell, quote a value that contains a space.

`m` means minutes and `M` means months. The result must be at least 1 second, so `0`, `0s` and `500ms` are usage errors, as are `abc` and `-1`.

`humantime` on its own rejects a number without a unit. `recho` accepts it, so the short form keeps working.

### Help output

This is what the finished program prints. The subcommands, flags, value names, defaults and environment variables are part of the interface. The descriptions are a model: you may word them differently.

The `[env: ...]` notes appear once you add the [environment variables](#configuration). If a variable is set, its value is shown after the `=`.

`recho --help`:

```text
TCP echo server and client (RFC 862)

Usage: recho <COMMAND>

Commands:
  serve  Listen for connections and send back every byte received
  send   Send data to an echo server and check that it comes back unchanged
  help   Print this message or the help of the given subcommand(s)

Options:
  -h, --help     Print help
  -V, --version  Print version
```

`recho serve --help`:

```text
Listen for connections and send back every byte received

Usage: recho serve [OPTIONS]

Options:
      --host <HOST>         IP address or host name to listen on [env: RECHO_HOST=] [default: 127.0.0.1]
      --port <PORT>         TCP port to listen on; 0 lets the system choose [env: RECHO_PORT=] [default: 7007]
      --timeout <DURATION>  Close a connection that is idle for this long, such as 90s or 2m [env: RECHO_TIMEOUT=] [default: 60s]
  -h, --help                Print help
```

`recho send --help`:

```text
Send data to an echo server and check that it comes back unchanged

Usage: recho send [OPTIONS] [MESSAGE]

Arguments:
  [MESSAGE]  Text to send, followed by a line feed [default: read standard input]

Options:
      --host <HOST>         IP address or host name to connect to [env: RECHO_HOST=] [default: 127.0.0.1]
      --port <PORT>         TCP port to connect to [env: RECHO_PORT=] [default: 7007]
      --timeout <DURATION>  Give up on connecting, reading or writing after this long [env: RECHO_TIMEOUT=] [default: 10s]
  -h, --help                Print help
```

`recho --version` prints the name and version, for example `recho 0.1.0`. `recho help`, `recho help serve` and `recho help send` print the same text as the matching `--help`. `recho` with no subcommand prints the root help to standard error and exits 2.

## Configuration

Each flag can also be set with an environment variable. There is no configuration file in this tutorial.

| Variable        | Flag        |
|-----------------|-------------|
| `RECHO_HOST`    | `--host`    |
| `RECHO_PORT`    | `--port`    |
| `RECHO_TIMEOUT` | `--timeout` |

Precedence: **flag, then environment variable, then default**. A value from the environment is validated like a flag, so `RECHO_PORT=abc` is a usage error.

Logging is controlled by `RUST_LOG`. When it is unset, the level is `info`.

## Protocol

### Overview

There are two roles. The **server** listens on a TCP port. The **client** connects to it.

The standard port is 7. On Unix-like systems, ports below 1024 are usually reserved for privileged programs, so `recho` uses 7007 by default.

The client speaks first. The server never sends anything on its own: it has no greeting and no goodbye. A session is:

1. The client opens a TCP connection.
2. The client sends bytes. The server sends the same bytes back. This repeats as often as the client likes.
3. The client finishes sending. It can close its sending half only (a **half-close**, which TCP sends as a `FIN` segment) and keep reading.
4. The server reads end of file (EOF), sends anything still pending, and closes.

RFC 862 puts it in one sentence: the server sends back what it receives until the calling user ends the connection.

### Message format

There are no messages. The data is a sequence of 8-bit bytes with no structure:

```text
stream = *OCTET          ; zero or more bytes, each 0x00 to 0xFF
```

The server must not interpret any byte. Text encodings, line endings, `NUL` bytes and invalid UTF-8 all pass through unchanged.

### Framing

There is none, and this is the most important thing to understand in this tutorial. **TCP is a byte stream, not a message stream.** It keeps bytes in order, but it does not keep the boundaries between your writes:

- One write of 10 bytes can arrive as two reads of 4 and 6.
- Two writes of 5 bytes can arrive as one read of 10.

So the server never waits for a "complete message". It echoes whatever each read returns, immediately. There is no maximum size, and the server uses a fixed-size buffer however much data passes through.

The client has one advantage: it knows how many bytes it sent, so it knows exactly how many to expect back.

### Commands and replies

There are no commands, opcodes or reply codes. The only reply to data is the same data.

### States

The server side of one connection:

| State     | Event                             | Action                        | Next state |
|-----------|-----------------------------------|-------------------------------|------------|
| Open      | Bytes arrive                      | Send them back                | Open       |
| Open      | EOF (client finished sending)     | Close                         | Closed     |
| Open      | No data for `--timeout`           | Close                         | Closed     |
| Open      | A write makes no progress for `--timeout`         | Close         | Closed     |
| Open      | Read or write error, such as a reset | Log it, close              | Closed     |

No input is invalid, so there is no "bad message" case.

### Timing

Bytes come back in the order they were sent. The server adds no delay: it must not collect data until a line ends or a buffer fills. There are no keepalives and no retransmission of its own, because TCP already provides delivery.

### Example sessions

In these transcripts `C:` marks bytes the client sends and `S:` bytes the server sends. Invisible bytes are written as `\n` and `\r`.

One line, from connect to close:

```text
   (client connects)
C: hello\n
S: hello\n
   (client closes its sending half)
   (server reads EOF and closes)
```

Several exchanges on one connection:

```text
C: one\n
S: one\n
C: two\r\n
S: two\r\n
C: no newline at all
S: no newline at all
```

Bytes that are not text. Here the client sends six bytes and receives the same six:

```text
00000000: 00ff fe0d 0a80                           ......
```

| Offset | Byte        | Note |
|--------|-------------|------|
| 0      | `00`        | NUL, not a terminator |
| 1      | `ff`        | never valid in UTF-8 |
| 2      | `fe`        | never valid in UTF-8 |
| 3 to 4 | `0d 0a`     | `\r\n`, passed through as is |
| 5      | `80`        | a UTF-8 continuation byte on its own |

### Error and edge-case examples

One message split across reads. The server echoes each part as it arrives:

```text
C: hel
S: hel
C: lo\n
S: lo\n
```

Several lines in one read. The server does not care:

```text
C: a\nb\nc\n
S: a\nb\nc\n
```

Half-close with data still on its way. Everything comes back before the server closes:

```text
C: last words\n
C: (FIN)
S: last words\n
S: (FIN)
```

An idle client is disconnected:

```text
   (client connects and sends nothing)
   (the --timeout duration passes)
S: (FIN)
```

A client that disappears, or resets the connection, affects only its own connection. The server logs the error and accepts the next one.

## Behavior

### Command line

- **R1.** `--help` and `--version` print to standard output and exit 0. A missing or unknown subcommand, an unknown flag, or a value out of range is a usage error (exit 2).

### Server

- **R2.** Every byte received is sent back unchanged and in order, whatever its value and however much data there is.
- **R3.** Data is echoed as soon as it is read, without waiting for a line ending or more data.
- **R4.** When the client closes its sending half, the server sends all remaining data and then closes.
- **R5.** After a connection ends, the server accepts the next one. It keeps running until interrupted. Further clients wait their turn.
- **R6.** An error on one connection is logged and does not stop the server.
- **R7.** A connection with no incoming data for the `--timeout` duration is closed. So is one that accepts no outgoing data for that long. The timer restarts whenever data moves.
- **R8.** If the server cannot listen on the address, it exits 1 and the error names the address, as in `127.0.0.1:7007`.
- **R9.** Once listening, the server logs a line containing `listening on <address>:<port>` to standard error, with the actual port. It writes nothing to standard output.
- **R10.** Flags override environment variables, which override defaults.

### Client

- **R11.** With `MESSAGE`, the client sends it followed by `\n`, writes the echoed bytes to standard output, and exits 0.
- **R12.** Without `MESSAGE`, the client relays standard input until EOF. It works for any binary data of any size, with bounded memory, and writes each echoed part to standard output without waiting for the input to end.
- **R13.** When its input ends, the client closes its sending half and reads until EOF. Any extra byte from the server is an error.
- **R14.** The client compares what comes back with what it sent. Different bytes, or a connection closed too early, are errors (exit 1).
- **R15.** Connecting, and each read and write on the connection, give up after the `--timeout` duration (exit 1).
- **R16.** If the client cannot connect, it exits 1 and the error names the address, as in `127.0.0.1:7007`. A host name can resolve to several addresses: the client tries each in turn.

### Shutdown

- **R17.** When the server receives `SIGINT` (Ctrl-C) while it waits for a connection or for data, it closes its sockets and exits 0 within 2 seconds.

## Limits and timeouts

| Limit | Value |
|-------|-------|
| Connections served at once | 1 (others wait in the operating system's queue) |
| Buffer per connection | Fixed size of your choice, for example 4 KiB |
| Total data per connection | No limit |
| Server idle and write timeout | `--timeout`, default 60s |
| Client connect, read and write timeout | `--timeout`, default 10s |

The client's timeout applies only to the network. Waiting for you to type on standard input never times out, but the server can close the connection while you think.

## Errors and exit codes

| Code | Meaning | Examples |
|------|---------|----------|
| 0 | Success | Echo verified; `--help`; server stopped with Ctrl-C |
| 1 | Failure while running | Address in use, connection refused, timeout, wrong echo |
| 2 | Usage error | Unknown flag, `--port 70000`, `--timeout 500ms` |

Errors go to standard error, with enough context to act on: what was being done, to which address, and why it failed. The program never panics on bad input or a network failure, including when its standard output is a pipe that has closed.

## Acceptance criteria

1. `cargo run -p draugr-harness -- 1 --bin <your binary>` passes every stage.
2. `nc 127.0.0.1 7007` returns each line you type.
3. `recho send` works against another echo server, such as `socat TCP-LISTEN:7007,bind=127.0.0.1,reuseaddr,fork EXEC:cat`.
4. A client that sends and never reads does not block the server for much longer than `--timeout`.
5. Unit and integration tests pass, and `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
6. No input or network failure causes a panic.
