# 09. Ident: specification

## Scope

You build one program, `whose` ("whose connection is this?"), that is both a server and a client for the Identification Protocol, [RFC 1413](https://www.rfc-editor.org/rfc/rfc1413), usually called **Ident**.

Ident answers one question. Host A has accepted a TCP connection from host B and wants to know which user on B opened it. A connects to the Ident server on B, names the connection by its two port numbers, and B replies with a user name or an error.

**Implemented:** the whole request and reply format of RFC 1413, all four error codes, several queries per connection, the idle timeout, a client, a configuration file and clean shutdown.

**Left out:**

- **Looking up real connections.** A real server asks its operating system who owns a connection, and every system does that differently. `whose` answers from a [connection table](#connection-table), a file you write. That keeps your program portable and testable, and the protocol is the same.
- Converting character sets. Text in any set other than US-ASCII is shown in hex, as RFC 1413 asks of a client that does not know the set.
- Sending extension error codes (those beginning with `X`). The client still reports them.
- Running on the standard port by default.

**Do not use Ident to decide who may do what.** The answer comes from the other machine, which can say anything it likes. [RFC 1413 section 6](https://www.rfc-editor.org/rfc/rfc1413#section-6) says it is at best an aid to auditing. It also tells strangers your user names, which is why most systems today do not run it.

The RFC defines only what goes over the network. The command line, the connection table, the configuration file and the limits below are this tutorial's own rules.

[Erratum 548](https://www.rfc-editor.org/errata/eid548) removes a repeated word. It changes no behavior.

## Command line

```text
whose query <PORT_ON_SERVER> <PORT_ON_CLIENT> [--host <HOST>] [--port <PORT>]
            [--timeout <SECS>] [--config <FILE>]
whose serve [--host <HOST>] [--port <PORT>] [--table <FILE>] [--idle-timeout <SECS>]
            [--max-connections <N>] [--hide-errors[=<BOOL>]] [--config <FILE>]
whose --help | --version
```

| Command | Effect |
|---|---|
| `query` | Ask an Ident server who owns a connection, and print the user ID |
| `serve` | Answer Ident queries from the connection table |

The two arguments of `query` are port numbers from 1 to 65535. The **first** is the port on the machine you are asking. The **second** is the port on your own side of that connection.

| Flag | Commands | Environment variable | Default | Allowed |
|---|---|---|---|---|
| `--host` | both | `WHOSE_HOST` | `127.0.0.1` | IP address or host name |
| `--port` | both | `WHOSE_PORT` | `1113` | `serve`: 0 to 65535, where 0 lets the system choose. `query`: 1 to 65535 |
| `--timeout` | `query` | `WHOSE_TIMEOUT` | `30` | seconds, 1 to 3600 |
| `--table` | `serve` | `WHOSE_TABLE` | none (an empty table) | path to a connection table |
| `--idle-timeout` | `serve` | `WHOSE_IDLE_TIMEOUT` | `60` | seconds, 1 to 600 |
| `--max-connections` | `serve` | `WHOSE_MAX_CONNECTIONS` | `64` | 1 to 1024 |
| `--hide-errors` | `serve` | `WHOSE_HIDE_ERRORS` | `false` | `true` or `false`; the flag alone means `true` |
| `--config` | both | `WHOSE_CONFIG` | none | path to a TOML file |

`query` writes only the user ID and a newline to stdout. `serve` writes nothing to stdout. All logs and error messages go to stderr. The environment variable `RUST_LOG` controls logging; without it, the level is `info`.

## Configuration

`--config` (or `WHOSE_CONFIG`) names a TOML file. No file is read unless one is named. A named file that cannot be read is an error.

```toml
# whose.toml
[server]
host = "127.0.0.1"
port = 1113
table = "connections.toml"
idle_timeout = 60
max_connections = 64
hide_errors = false

[client]
host = "127.0.0.1"
port = 1113
timeout = 30
```

`serve` uses `[server]`; `query` uses `[client]`. Both tables and every key are optional. An unknown table or key, a value of the wrong type, or a value outside the allowed range is an error. A relative `table` path is relative to the directory you run `whose` in.

For each setting, the first of these that is present wins: **flag, environment variable, configuration file, default**.

## Connection table

The table stands in for the operating system's list of open connections. It is a TOML file of `[[connection]]` entries.

```toml
# connections.toml
[[connection]]
server_port = 6193
client_port = 23
user = "stjohns"

[[connection]]
server_port = 6195
client_port = 23
user = "mallory"
hidden = true

[[connection]]
server_port = 6200
client_port = 25
remote = "192.0.2.7"
user = "Ren Ode, room 4"
os = "OTHER"

[[connection]]
server_port = 6201
client_port = 25
user = "zoë"
charset = "UTF-8"
```

| Key | Required | Default | Allowed |
|---|---|---|---|
| `server_port` | yes | | 1 to 65535 |
| `client_port` | yes | | 1 to 65535 |
| `user` | yes | | 1 to 512 **bytes**, with no NUL, CR or LF |
| `os` | no | `"UNIX"` | a name: 1 to 64 ASCII letters, digits, `-`, `_` or `.` |
| `charset` | no | none | a name, as for `os` |
| `remote` | no | any address | IP address of the host allowed to ask |
| `local` | no | any address | IP address of this host that was asked |
| `hidden` | no | `false` | `true` or `false` |

A `user` containing any byte outside `0x20` to `0x7E` needs a `charset`. An unknown key, a missing required key or a disallowed value makes the whole file an error, and the message names the key. The file may be at most 1 MiB (1048576 bytes). A file with no entries is valid.

A real connection is identified by four things: two addresses and two ports. The ports come from the query. The addresses come from the Ident connection itself ([RFC 1413 section 3](https://www.rfc-editor.org/rfc/rfc1413#section-3)): the address that is asking, and the address it asked. An entry **matches** a query when both ports are equal, and `remote` and `local`, where present, equal those addresses. The **first** matching entry wins.

Leaving out `remote` lets any host ask about that entry. A real server never allows that; it is a convenience of the table. Set `remote` whenever you listen on an address others can reach.

## Protocol

### Overview

There are two roles. The **server** listens on TCP, on the host whose users are being asked about. The **client** connects and asks. The standard port is 113, which needs administrator rights on most systems, so `whose` uses **1113** by default.

1. The client opens a connection.
2. The client sends one query line.
3. The server sends one reply line.
4. Either side may close, or the client may send another query and go back to step 3.

The server never speaks first.

Picture the situation the protocol was made for:

```text
   host A (192.0.2.1)                          host B (192.0.2.2)
   port 23   <------- a telnet connection ------- port 6191
                                                  port 113  (ident server)
   Ident client ---------- "6191,23" ------------>
                <--- "6191,23:USERID:UNIX:stjohns" ---
```

Host A sees the connection as local port 23, remote port 6191. It must ask host B about **6191, 23**: the port on the server's host first, the port on the asking host second.

### Message format

Both messages are lines of text. This grammar is RFC 1413's, rewritten in [ABNF](https://www.rfc-editor.org/rfc/rfc5234), with the space characters it permits written out:

```abnf
request     = port-pair CRLF
port-pair   = OWS integer OWS "," OWS integer OWS

reply       = (userid-reply / error-reply) CRLF
userid-reply= port-pair ":" OWS %s"USERID" OWS ":" opsys-field ":" user-id
error-reply = port-pair ":" OWS %s"ERROR" OWS ":" OWS error-type OWS

opsys-field = OWS opsys OWS [ "," OWS charset OWS ]
opsys       = token                       ; "UNIX", "OTHER", ...
charset     = token                       ; "US-ASCII", "UTF-8", ...
error-type  = %s"INVALID-PORT" / %s"NO-USER" / %s"HIDDEN-USER"
            / %s"UNKNOWN-ERROR" / error-token
error-token = %s"X" 1*63tchar

integer     = 1*5DIGIT
token       = 1*64tchar
tchar       = %x21-2B / %x2D-39 / %x3B-7E  ; printable ASCII but not "," ":" or space
user-id     = 1*512uchar
uchar       = %x01-09 / %x0B-0C / %x0E-FF  ; any byte but NUL, CR and LF
OWS         = *(SP / HTAB)                 ; optional white space
CRLF        = %x0D %x0A
```

The RFC lists the token characters one by one, and the list leaves out the digits although names such as `UTF-8` need them. The `tchar` above is this tutorial's reading.

| Part | Meaning |
|---|---|
| first integer | port on the server's host, 1 to 65535 |
| second integer | port on the client's host, 1 to 65535 |
| `opsys` | the kind of user ID. `OTHER` means "not a login name, just text" |
| `charset` | the character set of the user ID; if omitted, `US-ASCII` |
| `user-id` | **everything** after the third colon up to the CR LF, spaces included |

**White space.** The RFC says to send as little as possible and to accept it anywhere except inside a token. The one exception is the user ID: a space after the last colon is part of the name. So `UNIX: stjohns` names the user ` stjohns`, with a leading space, which is why `whose` sends none:

```text
6193,23:USERID:UNIX:stjohns
6193,23:ERROR:NO-USER
```

Colons inside a user ID are ordinary bytes. Only the first three colons of a reply are separators.

### Framing

**A message is one line, ending in CR LF.** One connection may carry many, so the end of a message is never the end of the connection.

- A `whose` server also accepts a query ending in a bare LF. A CR anywhere else in the query makes it invalid.
- A `whose` client accepts a reply ending in CR LF or a bare LF.
- A line may hold at most **1000 bytes** before its ending, in both directions. This is the point at which the RFC lets a client give up.
- Bytes after the last complete line, when the connection closes, are not a message. The server discards them. A client that has no complete line has no reply.

### Commands and replies

There is one request, the query, and two kinds of reply. Replies echo the two port numbers in decimal without leading zeros.

#### Query

Valid at any time the server is not already busy with an earlier query. (Queries sent early wait in line.)

```text
C: 6193, 23\r\n
S: 6193,23:USERID:UNIX:stjohns\r\n
```

#### `USERID` reply

The connection exists and here is its owner. The operating system name comes first, then the optional character set after a comma, then the user ID.

```text
S: 6200,25:USERID:OTHER:Ren Ode, room 4\r\n
S: 6201,25:USERID:UNIX,UTF-8:zo\xc3\xab\r\n
```

#### `ERROR` reply

| Error type | Meaning | When `whose serve` sends it |
|---|---|---|
| `INVALID-PORT` | A port is not a number from 1 to 65535 | see [Invalid queries](#invalid-queries) |
| `NO-USER` | No such connection, or it has no identifiable owner | no table entry matches |
| `HIDDEN-USER` | The owner is known but asked not to be named | the matching entry has `hidden = true` |
| `UNKNOWN-ERROR` | Anything else | the query line is too long; or `hide_errors` replaces another error |
| `X...` | A non-standard error | never |

```text
C: 6194,23\r\n
S: 6194,23:ERROR:NO-USER\r\n

C: 6195,23\r\n
S: 6195,23:ERROR:HIDDEN-USER\r\n

C: 0,23\r\n
S: 0,23:ERROR:INVALID-PORT\r\n
```

With `--hide-errors`, `NO-USER` and `HIDDEN-USER` are both sent as `UNKNOWN-ERROR`, so that a stranger cannot tell which connections exist. The RFC requires this to be off unless you ask for it.

A server may also close the connection without replying. The client must treat a close before a complete line exactly like `ERROR:UNKNOWN-ERROR`.

#### Invalid queries

A query is two integers of 1 to 5 digits, separated by one comma, with optional spaces and tabs around each. Then:

| Query line | Reply |
|---|---|
| Two such integers, both 1 to 65535 | looked up in the table |
| Two such integers, one or both 0 or above 65535 | `A,B:ERROR:INVALID-PORT`, echoing both numbers |
| Anything else: empty, no comma, letters, a sign, 6 or more digits, a space inside a number, extra text | `0,0:ERROR:INVALID-PORT` |

The `0,0` is this tutorial's choice: when there are no two numbers to echo, the reply must still have the shape of a reply.

```text
C: 70000,23\r\n          S: 70000,23:ERROR:INVALID-PORT\r\n
C: 00023,0\r\n           S: 23,0:ERROR:INVALID-PORT\r\n
C: -1,23\r\n             S: 0,0:ERROR:INVALID-PORT\r\n
C: 61 93,23\r\n          S: 0,0:ERROR:INVALID-PORT\r\n
C: USER anna\r\n         S: 0,0:ERROR:INVALID-PORT\r\n
C: \r\n                  S: 0,0:ERROR:INVALID-PORT\r\n
```

An invalid query does not end the connection.

#### A line that is too long

More than 1000 bytes without a line ending:

```text
C: 1111111111...                   (1001 bytes or more)
S: 0,0:ERROR:UNKNOWN-ERROR\r\n
   (server shuts down its sending side, discards input for up to 1 second, closes)
```

### States

One server connection:

| State | Event | Action | Next state |
|---|---|---|---|
| Accepted, under the connection limit | (immediately) | Start the idle timer | Waiting |
| Accepted, at the limit | (immediately) | Close without sending | Closed |
| Waiting | Bytes that do not complete a line | Keep them | Waiting |
| Waiting | A complete line of up to 1000 bytes | Send its reply, restart the idle timer | Waiting |
| Waiting | More than 1000 bytes and no line ending | Send `0,0:ERROR:UNKNOWN-ERROR` | Closing |
| Waiting | `idle_timeout` passes | Send nothing | Closing |
| Waiting | Client closes its side | Discard any unfinished line, close | Closed |
| Closing | (on entry) | Shut down the sending side, then discard input until EOF or for 1 second | Closed |

The client:

| State | Event | Action | Next state |
|---|---|---|---|
| Connected | (immediately) | Send the query | Waiting |
| Waiting | A complete line | Check and print it, close | Done |
| Waiting | EOF before a line ending | Report `UNKNOWN-ERROR` | Failed |
| Waiting | 1000 bytes exceeded | Report "too large" | Failed |
| Waiting | `timeout` passes | Report "timed out" | Failed |

### Timing

- The server answers each query as soon as its line is complete, in the order received.
- **Idle timeout.** The server allows `idle_timeout` seconds to receive a **whole** query line, counted from the accept or from its last reply. Bytes that trickle in do not restart it. The RFC recommends 60 to 180 seconds.
- **Client timeout.** `timeout` limits each connection attempt, and is then one deadline for the whole reply. The RFC asks a client to wait at least 30 seconds, so that is the default.
- There are no retransmissions; TCP delivers in order.

### Example sessions

`C:` is sent by the client, `S:` by the server. The server runs with the [sample table](#connection-table).

**A complete session with several queries:**

```text
(client connects to port 1113)
C: 6193,23\r\n
S: 6193,23:USERID:UNIX:stjohns\r\n
C: 6195 , 23\r\n
S: 6195,23:ERROR:HIDDEN-USER\r\n
C: 6193,24\r\n
S: 6193,24:ERROR:NO-USER\r\n
C: 6201,25\r\n
S: 6201,25:USERID:UNIX,UTF-8:zo\xc3\xab\r\n
(client closes)
(server reads EOF and closes)
```

The first query and reply as bytes:

```text
00000000: 3631 3933 2c32 330d 0a                   6193,23..

00000000: 3631 3933 2c32 333a 5553 4552 4944 3a55  6193,23:USERID:U
00000010: 4e49 583a 7374 6a6f 686e 730d 0a         NIX:stjohns..
```

`2c` is the comma, `3a` a colon, and `0d 0a` is CR LF.

**A query from a host that may not ask.** Entry 6200 has `remote = "192.0.2.7"`, and this client is `127.0.0.1`:

```text
C: 6200,25\r\n
S: 6200,25:ERROR:NO-USER\r\n
```

It is `NO-USER`, not an error saying "you may not ask": to anyone else, that connection does not exist.

### Error and edge-case examples

**A query split across reads.** One query, one reply:

```text
C: 61
   (pause)
C: 93,2
   (pause)
C: 3\r\n
S: 6193,23:USERID:UNIX:stjohns\r\n
```

**Several queries in one read.** A reply for each, in order:

```text
C: 6193,23\r\n6195,23\r\n
S: 6193,23:USERID:UNIX:stjohns\r\n
S: 6195,23:ERROR:HIDDEN-USER\r\n
```

**A query cut off by EOF** gets no reply:

```text
C: 6193,23          (no CR LF)
(client shuts down its sending side)
(server closes without sending)
```

**A liberally formatted reply.** The client accepts all of the white space here:

```text
S:   6193 ,\t23 : USERID : UNIX :stjohns\r\n

stdout: stjohns
```

**A reply with a space after the last colon.** The space belongs to the user ID:

```text
S: 6193, 23 : USERID : UNIX : stjohns\r\n

stdout:  stjohns          (one leading space)
```

**A reply in an unknown character set** is printed in hex:

```text
S: 6201,25:USERID:UNIX,UTF-8:zo\xc3\xab\r\n

stdout: 7a6fc3ab
```

**A reply with control bytes** in US-ASCII is cleaned before it reaches the terminal:

```text
S: 1,2:USERID:UNIX:a\x1b[2Jb\r\n

stdout: a?[2Jb
```

**An error reply** prints nothing to stdout:

```text
S: 6193,23:ERROR:NO-USER\r\n

stderr contains: NO-USER
```

**A truncated reply:**

```text
S: 6193,23:USERID:UNIX:stj
(server closes)

stderr contains: UNKNOWN-ERROR
```

**A reply about another connection** (`query 6193 23` answered with other ports) is an error containing `does not match`.

## Behavior

### Client

- **R1.** `query` connects and sends `A,B\r\n`, where A is `PORT_ON_SERVER` and B is `PORT_ON_CLIENT`, with no spaces and no leading zeros.
- **R2.** It reads one line, however many pieces it arrives in, and does not wait for the server to close. Anything after the line is ignored.
- **R3.** It accepts spaces and tabs wherever the [grammar](#message-format) does, and takes everything after the third colon as the user ID.
- **R4.** For `US-ASCII` (also when no charset is given) it prints the user ID with every byte outside `0x20` to `0x7E` replaced by `?`, then a newline. It logs the operating system name to stderr at `debug` level.
- **R5.** For any other charset it prints the user ID's bytes as lowercase hex, two digits each with nothing between, then a newline. It logs the operating system and charset names at `debug` level.
- **R6.** An `ERROR` reply prints nothing to stdout; the client fails with a message containing the error type.
- **R7.** A line that does not fit the grammar is an error containing `malformed`. So is an empty user ID. `USERID`, `ERROR` and the four standard error types are matched exactly, in capitals; the charset name `US-ASCII` is matched without regard to case.
- **R8.** A reply whose port numbers differ from the query's is an error containing `does not match`.
- **R9.** A connection failure is reported on stderr with the address, such as `127.0.0.1:1113`.
- **R10.** A close before a complete line is an error containing `UNKNOWN-ERROR`.
- **R11.** If no complete line arrives within `timeout`, the client fails with a message containing `timed out`.
- **R12.** A line longer than 1000 bytes before its ending is an error containing `too large`. One of exactly 1000 bytes is accepted.

### Server

- **R13.** Once listening, `serve` logs `listening on HOST:PORT` to stderr, with the address it actually bound. If it cannot listen, it fails with a message naming the address.
- **R14.** It answers each query line as in [Commands and replies](#commands-and-replies): a reply in the exact compact form, ending in CR LF.
- **R15.** Invalid queries get `INVALID-PORT` as in [Invalid queries](#invalid-queries), and the connection stays usable.
- **R16.** The table is read and checked before the server listens. A bad table means it never listens.
- **R17.** An entry matches by ports and, where given, by the addresses of the querying connection.
- **R18.** A matching entry with `hidden = true` gets `HIDDEN-USER`.
- **R19.** With `hide_errors`, `NO-USER` and `HIDDEN-USER` are sent as `UNKNOWN-ERROR`.
- **R20.** After a reply the connection stays open. Queries split across reads, or several in one read, are each answered once, in order.
- **R21.** A query line longer than 1000 bytes gets `0,0:ERROR:UNKNOWN-ERROR` and the connection is closed. One of exactly 1000 bytes is answered normally.
- **R22.** An unfinished line at EOF gets no reply.
- **R23.** A connection that completes no line within `idle_timeout` is closed, as in [States](#states).
- **R24.** A slow or idle client does not delay others.
- **R25.** While `max_connections` connections are open, a new one is closed without data. A closed connection frees its place.
- **R26.** An error on one connection is logged and does not stop the server.

### All commands

- **R27.** Settings follow the precedence and validation in [Configuration](#configuration).
- **R28.** On Ctrl-C (SIGINT), `serve` stops accepting, reads no further queries, closes open connections within 2 seconds, and exits with status 0.
- **R29.** `--help` and `--version` work and exit with status 0.

## Limits and timeouts

| Limit | Value |
|---|---|
| Line, either direction, before its ending | 1000 bytes |
| User ID in the table | 512 bytes |
| Connection table | 1 MiB |
| Client deadline and connect timeout | `timeout`, default 30 s |
| Server wait for one query line | `idle_timeout`, default 60 s |
| Server send of one reply | 5 s |
| Server drain before closing | 1 s |
| Open connections | `max_connections`, default 64 |

## Errors and exit codes

| Status | Meaning | Examples |
|---|---|---|
| 0 | Success | user ID printed, server stopped by Ctrl-C |
| 1 | The question could not be answered, or the network failed | `ERROR` reply, cannot connect, cannot bind, timeout, malformed reply |
| 2 | Something is wrong with what you gave the program | unknown flag, port out of range, bad configuration or table |

Error messages go to stderr, say what was being attempted, and never include a Rust panic.

## Acceptance criteria

- `cargo run -p draugr-harness -- 9 --bin <path to whose>` passes every stage.
- `printf '6193,23\r\n' | nc -w 2 127.0.0.1 1113` against your server prints a reply.
- Unit tests cover parsing queries and replies, table matching, and the 1000-byte boundary.
- Integration tests start the server on a loopback port chosen by the system and query it.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
- No `unwrap`, `expect` or panic is reachable from input or I/O.
