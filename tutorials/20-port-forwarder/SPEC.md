# 20. TCP port forwarder: specification

## Scope

You build one program, `portfwd`, that listens on one or more TCP ports and, for every connection it accepts, opens a connection to a **target** and copies bytes between the two until they are done. A program that connects to the forwarder behaves as if it had connected to the target.

**Implemented:** one or several forwarding rules, from the command line or a configuration file; relaying in both directions at once, byte for byte; passing on a half-close; connect and idle timeouts; limits on connections, per rule and in total; a log line with byte counts for every connection; a shutdown that lets open connections finish.

**Left out:**

- **UDP** and other transports.
- **Understanding what passes through.** No HTTP routing, no rewriting, no content logging. Tutorial 34 builds a proxy that reads HTTP, and tutorial 33 one where the client chooses the target.
- **Encryption and access control.** Whoever can reach the listening port can reach the target. Listen on `127.0.0.1` unless you mean to publish the target.
- **Telling the target the client's address.** The target sees a connection from the forwarder.
- **Passing on a reset.** When one side aborts with `RST`, the forwarder closes the other side normally or however the system does it. Sending a chosen `RST` needs a socket option that `std` does not offer on stable Rust.
- **Load balancing** between several targets, and reloading the configuration while running. Tutorial 51 covers the first.

> **Only forward to hosts that are yours, or that you have permission to use.** A forwarder can expose a service that was reachable only locally, or hide where a connection really comes from.

There is no port forwarding protocol and no RFC for one. The command line, configuration, log messages and limits here are this tutorial's own. The rules on the wire are those of TCP, [RFC 9293](https://www.rfc-editor.org/rfc/rfc9293), mainly [section 3.6](https://www.rfc-editor.org/rfc/rfc9293#section-3.6) on closing and [section 3.6.1](https://www.rfc-editor.org/rfc/rfc9293#section-3.6.1) on half-closed connections. Its verified [errata](https://www.rfc-editor.org/errata/rfc9293) do not change either section.

## Command line

```text
portfwd run   [OPTIONS]
portfwd check [OPTIONS]
portfwd --help | --version
```

| Command | Effect |
|---|---|
| `run` | Forward connections until Ctrl-C |
| `check` | Print the settings `run` would use, and exit. It opens no socket and looks up no name |

Both commands take the same options:

| Flag | Environment variable | Default | Allowed |
|---|---|---|---|
| `-f`, `--forward <LISTEN=TARGET>` | `PORTFWD_FORWARD` | none | a [forward](#forward-syntax); may be repeated |
| `--max-connections <N>` | `PORTFWD_MAX_CONNECTIONS` | `64` | 1 to 1024 |
| `--connect-timeout <SECS>` | `PORTFWD_CONNECT_TIMEOUT` | `10` | 1 to 600 |
| `--idle-timeout <SECS>` | `PORTFWD_IDLE_TIMEOUT` | `600` | 0 (off) to 86400 |
| `--grace <SECS>` | `PORTFWD_GRACE` | `10` | 0 to 600 |
| `--config <FILE>` | `PORTFWD_CONFIG` | none | path to a TOML file |

`PORTFWD_FORWARD` holds one forward, or several separated by commas. A comma also separates several forwards inside one `--forward` value.

There must be **at least one** forward, from a flag, the variable or the file, and at most 64.

### Forward syntax

In [ABNF](https://www.rfc-editor.org/rfc/rfc5234):

```abnf
forward = listen "=" target
listen  = port / host ":" port          ; port 0 to 65535
target  = host ":" port                 ; port 1 to 65535
host    = name / IPv4address / "[" IPv6address "]"
name    = 1*( ALPHA / DIGIT / "-" / "." / "_" )
port    = 1*5DIGIT
```

- A `listen` that is only a port means `127.0.0.1` and that port.
- A `listen` port of 0 lets the system choose a free port.
- An IPv6 address is always written in square brackets.

| Forward | Meaning |
|---|---|
| `8080=127.0.0.1:8000` | Connections to `127.0.0.1:8080` go to `127.0.0.1:8000` |
| `127.0.0.1:2222=devbox:22` | To port 22 of the host `devbox` |
| `[::1]:8080=[::1]:80` | Over IPv6 |
| `8080`, `8080=devbox`, `8080=devbox:0`, `=devbox:22`, `::1:80=devbox:80` | errors |

### Forwarding to yourself

A forwarder whose target is its own listening port would connect to itself, again and again, until it ran out of connections. It is an error when a forward's target has the same non-zero port as some forward's `listen` address **and** the target host is:

- the same IP address as that listen host, or
- a loopback address, when that listen host is `0.0.0.0` or `::`.

The name `localhost` counts as both `127.0.0.1` and `::1` here. Other names are not looked up, so this catches mistakes, not every loop.

## `check` output

`check` writes this to standard output, each line ending in `\n`: the four settings in this order, then one line per forward in the order given. Addresses appear as `host:port`, with the default host filled in and IPv6 in brackets.

```console
$ portfwd check -f 8080=127.0.0.1:8000 -f '[::1]:9000=devbox:22'
max_connections 64
connect_timeout 10
idle_timeout 600
grace 10
forward 1 127.0.0.1:8080 -> 127.0.0.1:8000
forward 2 [::1]:9000 -> devbox:22
```

The word after `forward` is the rule's name. A forward from a flag or the environment is named by its position, `1`, `2` and so on. A forward with its own limit ends with `max_connections N`:

```text
forward db 127.0.0.1:5000 -> db.internal:5432 max_connections 4
```

## Configuration

`--config` (or `PORTFWD_CONFIG`) names a TOML file. No file is read unless one is named. A named file that cannot be read is an error.

```toml
# portfwd.toml
max_connections = 64
connect_timeout = 10
idle_timeout = 600
grace = 10

[[forward]]
name = "web"
listen = "8080"
target = "127.0.0.1:8000"

[[forward]]
name = "db"
listen = "127.0.0.1:5000"
target = "db.internal:5432"
max_connections = 4
```

| Key in `[[forward]]` | Required | Value |
|---|---|---|
| `listen` | yes | a string, as `listen` above |
| `target` | yes | a string, as `target` above |
| `name` | no | 1 to 32 ASCII letters, digits, `-` or `_`; defaults to the position, counting from 1 |
| `max_connections` | no | 1 to 1024; a limit for this forward alone |

Two forwards may not have the same name, or the same `listen` address unless its port is 0.

An unknown key, a value of the wrong type or a value outside the allowed range is an error, even when a flag would override it.

For each setting, the first of these that is present wins: **flag, environment variable, configuration file, default**. Forwards are one setting: if any `--forward` flag or `PORTFWD_FORWARD` is given, **the file's forwards are all ignored**, and the flag replaces the variable.

## Protocol

### Overview

There are three parties:

| Party | Role |
|---|---|
| **Client** | Connects to the forwarder |
| **Forwarder** | Your program: a TCP server towards the client, a TCP client towards the target |
| **Target** | A TCP server that knows nothing about any of this |

The transport is TCP. A forwarder has no standard port: you choose both ports, and the examples here use 8080 for listening and 8000 for the target, neither of which needs administrator rights.

Nothing says who speaks first. It may be the client (HTTP) or the target (SMTP, SSH), so the forwarder **must read from both sides from the start**.

One **session** is a pair of TCP connections:

1. The forwarder accepts a connection from a client.
2. It connects to the target.
3. It copies bytes: client to target (**up**) and target to client (**down**), both at once.
4. Each direction ends on its own. When both have ended, the forwarder closes both connections.

### Message format

There are no messages. Each direction is a sequence of 8-bit bytes with no structure:

```text
stream = *OCTET          ; zero or more bytes, each 0x00 to 0xFF
```

The forwarder adds, removes and changes **nothing**. There are no message types, so there is no field table, and no command or reply codes.

### Framing

There is none. TCP keeps bytes in order but not the boundaries between writes: one write can arrive as several reads, and several writes as one. The forwarder sends on whatever each read returns, **at once**. It never waits for a newline or a full buffer. There is no maximum size for a stream.

The only boundary is the end of a stream, the `FIN`: `read` returns 0.

### What TCP tells you

| Event on one side | Meaning | What your program sees | What the forwarder does |
|---|---|---|---|
| Data | Bytes to pass on | `read` returns 1 or more | Writes them all to the other side |
| `FIN` | "I will send no more, but I can still receive" | `read` returns 0 | [Half-closes](#half-close) the other side |
| `RST` | "This connection is broken" | `read` or `write` fails | Ends the session |

### Half-close

A TCP connection has two directions that close separately ([RFC 9293 section 3.6.1](https://www.rfc-editor.org/rfc/rfc9293#section-3.6.1)). A program may send its request, shut down its sending side and then wait for the answer. A forwarder that closed both connections on the first `FIN` would lose that answer.

So when `read` returns 0 on one side, the forwarder has already written everything before it to the other side. It then **shuts down the sending side of the other connection only**, which sends a `FIN` onwards, and goes on copying the opposite direction.

The session ends when both directions have ended this way.

### States

Each session is in one of these states:

| State | Event | Action | Next state |
|---|---|---|---|
| Accepted | A limit is reached | Close at once, send nothing | Closed |
| Accepted | Otherwise | Connect to the target | Connecting |
| Connecting | Connected | Start copying both ways | Open |
| Connecting | Every address failed or timed out | Close the client connection | Closed |
| Open | `FIN` from the client | Shut down sending towards the target | Half-closed |
| Open | `FIN` from the target | Shut down sending towards the client | Half-closed |
| Half-closed | `FIN` from the other side | Shut down sending the other way, close both | Closed |
| Open, Half-closed | A read or write fails | Shut down and close both | Closed |
| Open, Half-closed | Idle too long | Shut down and close both | Closed |
| Open, Half-closed | Grace period after Ctrl-C is over | Shut down and close both | Closed |

While connecting, the forwarder does not need to read from the client. Whatever the client sends waits in the system's buffers and **must reach the target** once connected.

### Connecting to the target

The target name is looked up **for each session**, when it starts. A name may give several addresses (`localhost` often gives `::1` and `127.0.0.1`): they are tried in the order given until one connects, each for at most `connect_timeout` seconds. If none does, the client connection is closed. The client is told nothing else, because the forwarder does not know its protocol.

A client that had already sent bytes may then see a reset in place of a normal end of stream.

### Timing

- **Connect timeout:** `connect_timeout` seconds per address.
- **Idle timeout:** a session in which no byte is read from or written to either side for `idle_timeout` seconds is closed. The timer starts when the target connection is made and restarts with every successful read or write on **either** side: a long download with a silent client is not idle, and neither is a slow reader that is still taking data. A write that makes no progress for `idle_timeout` seconds also ends the session. `0` turns both off.
- **Grace:** after Ctrl-C, open sessions have `grace` seconds to finish.
- There are no keepalives, retransmissions or message ordering beyond what TCP does. Order within each direction is preserved; there is no order between the two directions.

### Backpressure

If one side reads slowly, writing to it blocks. While it blocks, the forwarder must **stop reading** the other side, so that TCP's flow control slows the sender down. The forwarder therefore holds at most a small, fixed amount of data per direction (64 KiB is plenty), however much is in transit, and loses none of it.

### Limits on connections

A session counts from the moment its client is accepted, **including while connecting**, until both its connections are closed. When `max_connections` sessions exist in total, or a forward's own `max_connections` for that forward, a new client is accepted and **closed at once**, with nothing sent and the target not contacted. Its place is not counted. A finished session frees its place immediately.

### Example sessions

`C:` is what the client sends or receives, `T:` the target. The forwarder sits between, at `127.0.0.1:8080`, forwarding to `127.0.0.1:8000`.

**The client speaks first, then waits.** A complete session, from connect to close:

```text
C: (connects to 8080)
                                   (forwarder connects to 8000; T accepts)
C: GET / HTTP/1.0\r\n\r\n      →   T: GET / HTTP/1.0\r\n\r\n
C: (FIN)                       →   T: (FIN)
C: HTTP/1.0 200 OK\r\n...      ←   T: HTTP/1.0 200 OK\r\n...
C: (FIN)                       ←   T: (FIN)
                                   (forwarder closes both)
```

and the forwarder logs, for this session:

```text
closed 1 127.0.0.1:52744: 18 bytes up, 19 bytes down, done
```

**The target speaks first**, as a mail server does:

```text
C: (connects)
C: 220 mail ready\r\n          ←   T: 220 mail ready\r\n
C: QUIT\r\n                    →   T: QUIT\r\n
C: 221 bye\r\n                 ←   T: 221 bye\r\n
C: (FIN)                       ←   T: (FIN)
C: (FIN)                       →   T: (FIN)
```

**Binary data** passes unchanged. The client sends these eight bytes:

```text
00000000: 00ff 0d0a 8000 1a7f                      ........
```

and the target receives exactly `00 ff 0d 0a 80 00 1a 7f`: a zero byte, `0xFF`, CR and LF, two high bytes and two control characters, none of them special.

### Error and edge-case examples

**Split and joined delivery.** What matters is the bytes, not how they were sent:

```text
C: hel          T may read:  "hel", then "lo\n"
C: lo\n                  or:  "hello\n" in one read
```

**Nothing listens at the target:**

```text
C: (connects)
C: (end of stream)                 (log: connect to 127.0.0.1:8000 failed: ...)
```

The forwarder keeps serving. If something listens on 8000 a moment later, the next client gets through.

**The forward is full** (`max_connections` 1, one session open):

```text
C2: (connects)
C2: (end of stream)                (log: refused 127.0.0.1:52750: limit of 1 connections)
```

**A half-closed session keeps working:**

```text
T: bye\n                       →   C: bye\n
T: (FIN)                       →   C: (end of stream)
C: thanks\n                    →   T: thanks\n        (T has only shut down its sending side)
C: (FIN)                       →   T: (end of stream)
```

**A client that vanishes** with a reset: the forwarder shuts down the target connection, and the target sees end of stream or a reset.

**A truncated stream** looks like any other. The forwarder passes on the bytes it got and then the `FIN`; only the two ends know whether something is missing.

## Behavior

- **R1.** `--help` and `--version` work and exit with status 0.
- **R2.** `check` prints the settings as in [`check` output](#check-output) and exits with status 0, without opening sockets.
- **R3.** Forwards are read as in [Forward syntax](#forward-syntax). A bad forward or value, no forward at all, or a [forward to itself](#forwarding-to-yourself), is exit status 2.
- **R4.** `run` binds every forward's listen address before serving any. For each it logs `listening on ADDRESS -> TARGET` to stderr, with the address actually bound. If any cannot be bound, it exits with status 1.
- **R5.** For each client, the target is looked up and its addresses are tried as in [Connecting to the target](#connecting-to-the-target).
- **R6.** Bytes are relayed unchanged, at once, in both directions at the same time, and either side may speak first.
- **R7.** A half-close is passed on, and the other direction keeps working.
- **R8.** When both directions have ended, both connections are closed.
- **R9.** When a read or write fails, both connections are shut down and the session ends.
- **R10.** A target that refuses or does not answer closes the client connection, logs `connect to TARGET failed`, and does not stop the forwarder.
- **R11.** No session delays another, neither while connecting nor while relaying.
- **R12.** A slow reader causes [backpressure](#backpressure): no data is lost, and memory use stays bounded.
- **R13.** The total `max_connections` is enforced as in [Limits on connections](#limits-on-connections), with a log line containing `refused`.
- **R14.** A forward's own `max_connections` is enforced the same way.
- **R15.** `idle_timeout` is enforced as in [Timing](#timing).
- **R16.** When a session that reached the target ends, one line is logged: `closed NAME PEER: U bytes up, D bytes down, REASON`. `NAME` is the forward's name, `PEER` the client's address, `U` and `D` the bytes successfully written to the target and to the client, and `REASON` one of `done` (both sides finished), `error`, `idle` or `shutdown`: whichever ended the session first.
- **R17.** Several forwards run at once, each with its own target.
- **R18.** On Ctrl-C (SIGINT), `run` logs `shutting down`, stops listening, lets open sessions continue for up to `grace` seconds, closes those that remain, and exits with status 0 as soon as none is left.
- **R19.** Settings follow the precedence and validation in [Configuration](#configuration).
- **R20.** `run` writes nothing to stdout. Logs go to stderr, at level `info` unless `RUST_LOG` says otherwise (`check`: `warn`). Relayed bytes are never logged.

## Limits and timeouts

| Limit | Value |
|---|---|
| Sessions in total | `max_connections`, default 64 |
| Sessions per forward | the forward's `max_connections`, if set |
| Forwards | 64 |
| Buffered data per direction | at most 64 KiB |
| Connecting, per address | `connect_timeout`, default 10 s |
| Silence before a session is closed | `idle_timeout`, default 600 s |
| Finishing after Ctrl-C | `grace`, default 10 s |

Each session uses two sockets, and your system limits how many a process may have open (`ulimit -n`; 256 by default on macOS). With a high `max_connections` you may need to raise it. Running out must not stop the forwarder.

## Errors and exit codes

| Status | Meaning | Examples |
|---|---|---|
| 0 | Success | `check` passed, `run` stopped on Ctrl-C |
| 1 | Something went wrong with the network or system | a port cannot be bound |
| 2 | Something is wrong with what you gave the program | unknown flag, bad forward, value out of range, bad configuration |

A failure in one session is logged and never ends the program. Error messages go to stderr, say what was being attempted, and never include a Rust panic.

## Acceptance criteria

- `cargo run -p draugr-harness -- 20 --bin <path to portfwd>` passes every stage.
- A real client and server work through it: for example `curl` against a local web server.
- Unit tests cover forward parsing, the self-forward rule, precedence, and the copy loop (with reads and writes that are short or interrupted).
- Integration tests run the forwarder against a target on loopback ports chosen by the system, and check half-close and large transfers.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
- No `unwrap`, `expect` or panic is reachable from input or I/O.
