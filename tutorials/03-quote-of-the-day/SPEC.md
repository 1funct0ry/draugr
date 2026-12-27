# 03. Quote of the day: specification

## Scope

You build one program, `qotd`, that is both a Quote of the Day server and its client, following [RFC 865](https://www.rfc-editor.org/rfc/rfc865). The RFC is one page long.

**Implemented:** the TCP service, the RFC's recommendations on quote characters and length, a quote file, a configuration file, several clients at once, and clean shutdown.

**Left out:** the UDP service that RFC 865 also defines (UDP arrives in tutorial 04), and running on the standard port by default.

The RFC defines only what goes over the network. The command line, the quote file, the configuration file and the limits below are this tutorial's own rules.

[Erratum 6713](https://www.rfc-editor.org/errata/eid6713) corrects two section headings that say "Character Generator" where they mean "Quote of the Day". It changes no behavior.

## Command line

```text
qotd get   [--host <HOST>] [--port <PORT>] [--timeout <SECS>] [--config <FILE>]
qotd serve [--host <HOST>] [--port <PORT>] [--quotes <FILE>]
           [--linger <SECS>] [--max-connections <N>] [--config <FILE>]
qotd check [--quotes <FILE>] [--config <FILE>]
qotd --help | --version
```

| Command | Effect |
|---|---|
| `get` | Fetch one quote and print it |
| `serve` | Send a quote to everyone who connects |
| `check` | Read the quote file, report how many quotes it holds, and exit |

| Flag | Environment variable | Default | Allowed |
|---|---|---|---|
| `--host` | `QOTD_HOST` | `127.0.0.1` | IP address or host name |
| `--port` | `QOTD_PORT` | `1717` | `serve`: 0 to 65535, where 0 lets the system choose. `get`: 1 to 65535 |
| `--quotes` | `QOTD_QUOTES` | none (required by `serve` and `check`) | path to a quote file |
| `--timeout` | `QOTD_TIMEOUT` | `10` | seconds, 1 to 3600 |
| `--linger` | `QOTD_LINGER` | `2` | seconds, 1 to 60 |
| `--max-connections` | `QOTD_MAX_CONNECTIONS` | `64` | 1 to 1024 |
| `--config` | `QOTD_CONFIG` | none | path to a TOML file |

`get` writes only the quote to stdout. `check` writes only the line `quotes: N`. `serve` writes nothing to stdout. All logs and error messages go to stderr. The environment variable `RUST_LOG` controls logging; without it, the level is `info`.

## Configuration

`--config` (or `QOTD_CONFIG`) names a TOML file. No file is read unless one is named. A named file that cannot be read is an error.

```toml
# qotd.toml
[server]
host = "127.0.0.1"
port = 1717
quotes = "quotes.txt"
linger = 2
max_connections = 64

[client]
host = "127.0.0.1"
port = 1717
timeout = 10
```

`serve` and `check` use `[server]`; `get` uses `[client]`. Both tables and every key are optional. An unknown table or key, a value of the wrong type, or a value outside the allowed range is an error. A relative `quotes` path is relative to the directory you run `qotd` in.

For each setting, the first of these that is present wins: **flag, environment variable, configuration file, default**.

## Quote file

The file holds one or more quotes. A line consisting of exactly `%` separates two quotes (the format used by the old Unix `fortune` program).

```text
Read the error message twice.
%
A socket is a file that talks back.
Do not trust it to say everything at once.
%
100% of timeouts are longer than you expect.
```

This file holds three quotes. The `%` in the last one is ordinary text, because it is not alone on its line.

- Lines may end in LF or CRLF. The last line need not end in either.
- A line may contain only printable ASCII and space: bytes `0x20` to `0x7E`. Tabs, other control characters and non-ASCII text are errors.
- Empty lines at the start or end of a quote are removed. Empty lines inside a quote are kept.
- A block with nothing left in it is ignored, so a `%` at the start or end of the file is harmless.
- A file with no quotes is an error.
- A quote may take at most **511 bytes on the wire**, counting the CR and LF after each line.
- The file may be at most 1 MiB (1048576 bytes).

## Protocol

### Overview

There are two roles. The **server** listens on a TCP port. The **client** connects to it. The standard port is 17, which needs administrator rights on most systems, so `qotd` uses **1717** by default.

The server speaks first, and only the server says anything meaningful:

1. The client opens a connection.
2. The server sends one quote.
3. The server closes the connection.

There is no request. The connection itself is the request. RFC 865 says that anything the client sends is thrown away.

### Message format

There is one message: the quote, sent by the server. In [ABNF](https://www.rfc-editor.org/rfc/rfc5234), for a server that follows this specification:

```abnf
reply = 1*line              ; at most 511 bytes in all
line  = *qchar CRLF
qchar = %x20-7E             ; space and printable ASCII
CRLF  = %x0D %x0A
```

The RFC only recommends this character set and says a quote "should be less than 512 characters". This tutorial makes both firm for the server.

### Framing

**The reply ends when the server closes its side of the connection.** There is no length prefix and no terminator line. A client reads until end of file (EOF), however many reads that takes.

A newline does not end the reply, because a quote may have several lines.

A client cannot tell a complete reply from one cut short by a server that died halfway. That is a property of the protocol, not something your client can fix.

### Commands and replies

The protocol has no commands, opcodes, status codes or flags. There is nothing for a client to choose and no way for a server to report an error in-band. A server that will not serve a client simply closes the connection without sending anything.

| Event | Who | Meaning |
|---|---|---|
| Connect | client | "Send me a quote" |
| Quote, then close | server | The answer |
| Close with no bytes | server | No quote for you (for `qotd`: too many connections) |
| Any bytes | client | No meaning; discarded |

### States

What the server does with one connection:

| State | Event | Action | Next state |
|---|---|---|---|
| Accepted, under the connection limit | (immediately) | Send the quote, then shut down the sending side | Draining |
| Accepted, at the connection limit | (immediately) | Close without sending | Closed |
| Draining | Client sends bytes | Discard them | Draining |
| Draining | Client closes its side | Close | Closed |
| Draining | `linger` seconds have passed since the quote was sent | Close | Closed |

**Why drain at all?** If a program closes a TCP socket while data it has not read is waiting, or data arrives after the close, the operating system typically answers with a reset (RST) instead of a normal close. A reset can make the client throw away the quote it had not yet read. So the server first **shuts down** its sending side (the client sees EOF at once), then reads and discards until the client closes too.

The client has one state: it reads until EOF. It never sends anything.

### Timing

- The server sends the quote as soon as it accepts the connection, without waiting for the client.
- The server allows at most `linger` seconds after sending the quote before closing. This is a limit on the **whole** drain, not on each read: a client that keeps sending small pieces must not keep the connection open.
- The client's `timeout` is likewise one deadline for receiving the **whole** reply, counted from when the connection is established. The same value also limits each connection attempt.
- There are no retransmissions or keepalives. TCP handles delivery and ordering.

### Example sessions

`C:` is sent by the client, `S:` by the server. Invisible bytes are written out.

**One quote:**

```text
(client connects)
S: Read the error message twice.\r\n
(server shuts down its sending side)
(client reads EOF and closes)
```

The same reply as bytes (31 of them):

```text
00000000: 5265 6164 2074 6865 2065 7272 6f72 206d  Read the error m
00000010: 6573 7361 6765 2074 7769 6365 2e0d 0a    essage twice...
```

The first 29 bytes are the text (`52` is `R`, `20` is a space, `2e` is the final full stop). `0d 0a` is CRLF. Then comes FIN, TCP's "I have nothing more to send", which your program sees as a read of zero bytes.

**A quote with two lines** (the next connection, with the sample file above):

```text
(client connects)
S: A socket is a file that talks back.\r\n
S: Do not trust it to say everything at once.\r\n
(server shuts down its sending side)
(client reads EOF and closes)
```

**Order.** With the three-quote sample file, connections receive quote 1, 2, 3, 1, 2, and so on, in the order the server accepts them.

### Error and edge-case examples

**The client talks anyway.** The input is discarded and the reply is unchanged.

```text
(client connects)
C: GET /quote HTTP/1.1\r\n\r\n
S: Read the error message twice.\r\n
(server shuts down its sending side; reads and discards until EOF)
```

**The client never closes.** It still gets the quote and EOF. The server closes the connection `linger` seconds after sending, and keeps serving others in the meantime.

**The server is full** (`max_connections` connections are open):

```text
(client connects)
(server closes; the client reads EOF with no bytes)
```

`qotd get` reports this as an error. A turned-away connection does not use up a quote.

**The reply arrives in pieces.** TCP may deliver a reply in any number of reads. The client prints the same thing either way.

```text
S: Read the er
   (pause)
S: ror message twice.\r\n
(EOF)

stdout: Read the error message twice.
```

**Several messages in one read** cannot occur: there is one message per connection, and one read may contain all of it.

**A truncated reply** (the server closes in the middle of a line) is printed as received, with a newline added. See [Framing](#framing).

**A reply that is too large.** `qotd get` accepts up to 4096 bytes, more than the RFC asks a server to send. A longer reply is an error, and nothing is printed to stdout.

**A reply with unexpected bytes.** The client must not pass them to the terminal, where they could move the cursor or change settings:

```text
S: \x1b[2JA\r\n        (bytes 1b 5b 32 4a 41 0d 0a)
stdout: ?[2JA
```

## Behavior

### Client

- **R1.** `get` connects to the server and reads until EOF. It sends nothing.
- **R2.** It prints the reply to stdout after these changes: every CR is removed; LF and bytes `0x20` to `0x7E` are kept; every other byte becomes `?`. If the result does not end in a newline, one is added.
- **R3.** A reply split across several packets is printed the same as one sent whole.
- **R4.** A connection failure is reported on stderr with the address, such as `127.0.0.1:1717`.
- **R5.** EOF before any byte is an error whose message contains `no quote`.
- **R6.** If the whole reply has not arrived within `timeout`, the client fails with a message containing `timed out`.
- **R7.** A reply longer than 4096 bytes is an error whose message contains `too large`. A reply of exactly 4096 bytes is accepted.

### Quote file

- **R8.** `check` prints `quotes: N`, where N is the number of quotes, and follows the rules in [Quote file](#quote-file).
- **R9.** A file that cannot be read is reported with its path.
- **R10.** A forbidden byte is reported with its line number, counting from 1, as `line 3`.
- **R11.** A quote over 511 wire bytes is reported with its number, counting from 1 and skipping ignored blocks, as `quote 2`.
- **R12.** A file with no quotes is reported with a message containing `no quotes`.

### Server

- **R13.** `serve` loads and validates the quote file before it listens. A bad file means it never listens.
- **R14.** Once listening, it logs `listening on HOST:PORT` to stderr, with the address it actually bound.
- **R15.** Each connection receives the next quote, in file order, starting over after the last. Every line ends in CRLF. The server then shuts down its sending side.
- **R16.** Data from the client is discarded and never stops the client from receiving the quote and EOF.
- **R17.** The server closes a connection when the client closes, or `linger` seconds after sending the quote, whichever comes first.
- **R18.** A client that does not close must not delay other clients.
- **R19.** While `max_connections` connections are open, a new one is closed without any data and without using up a quote. A closed connection frees its place.
- **R20.** An error on one connection is logged and does not stop the server.

### All commands

- **R21.** Settings follow the precedence and validation in [Configuration](#configuration).
- **R22.** On Ctrl-C (SIGINT), `serve` stops accepting, lets open connections finish (at most `linger` seconds), and exits with status 0.
- **R23.** `--help` and `--version` work and exit with status 0.

## Limits and timeouts

| Limit | Value |
|---|---|
| Quote on the wire | 511 bytes |
| Quote file | 1 MiB |
| Reply the client accepts | 4096 bytes |
| Client deadline and connect timeout | `timeout`, default 10 s |
| Drain after sending | `linger`, default 2 s |
| Sending the quote | `linger` |
| Open connections | `max_connections`, default 64 |

## Errors and exit codes

| Status | Meaning | Examples |
|---|---|---|
| 0 | Success | quote printed, file valid, server stopped by Ctrl-C |
| 1 | Something went wrong on the network | cannot connect, cannot bind, timeout, empty or oversized reply |
| 2 | Something is wrong with what you gave the program | unknown flag, value out of range, bad configuration or quote file |

Error messages go to stderr, say what was being attempted, and never include a Rust panic.

## Acceptance criteria

- `cargo run -p draugr-harness -- 3 --bin <path to qotd>` passes every stage.
- `nc 127.0.0.1 1717` against your server prints a quote and returns.
- Unit tests cover quote file parsing, including the 511-byte boundary and the 1 MiB limit.
- Integration tests start the server on a loopback port chosen by the system and fetch quotes from it.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
- No `unwrap`, `expect` or panic is reachable from input or I/O.
