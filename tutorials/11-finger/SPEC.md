# 11. Finger: specification

## Scope

You build one program, `fingr`, that is both a Finger server and its client, following [RFC 1288](https://www.rfc-editor.org/rfc/rfc1288). Finger answers the questions "who is here?" and "who is this person?". (The name `fingr` keeps it from hiding the `finger` command your system may already have.)

**Implemented:** the whole query syntax; the user list and the single-user report; matching on login and on real names; plan and project files; refusal of forwarding; the administrator switches that the RFC recommends for what is disclosed; a client that filters what it prints.

**Left out:**

- **Carrying out forwarding** (RFC 1288 [section 2.4](https://www.rfc-editor.org/rfc/rfc1288#section-2.4)). The server refuses it, which the RFC allows and [section 3.2.1](https://www.rfc-editor.org/rfc/rfc1288#section-3.2.1) recommends as the default. It also means there is no switch to turn it on. The client can still *send* a forwarding query.
- **The system's real users and logins.** The server reads a directory of profiles that you write. Nothing about your computer's accounts is disclosed.
- **Running user programs** (sections 2.5.2 and 3.2.5) and **vending machines** (section 2.5.5).
- The client option that lets control characters through (section 3.3), on purpose.
- Running on the standard port by default.

The RFC defines the query and says very little about the answer: it is text "for people". The command line, the profile directory, the exact layout of answers, the configuration file and the limits below are this tutorial's own rules.

[Erratum 6706](https://www.rfc-editor.org/errata/eid6706) (reported, not yet verified) points out that the RFC's grammar makes `/W` compulsory before a user name, although the RFC's own text and existing programs send a bare user name. This specification follows the erratum.

## Command line

```text
fingr query [TARGET] [-l|--long] [--host <HOST>] [--port <PORT>]
            [--timeout <SECS>] [--utf8] [--config <FILE>]
fingr serve [--host <HOST>] [--port <PORT>] [--users <DIR>]
            [--list <BOOL>] [--ambiguous <BOOL>] [--plans <BOOL>] [--hide <FIELDS>]
            [--timeout <SECS>] [--max-connections <N>] [--config <FILE>]
fingr check [--users <DIR>] [--config <FILE>]
fingr --help | --version
```

| Command | Effect |
|---|---|
| `query` | Send one query and print the answer |
| `serve` | Answer queries from a directory of users |
| `check` | Read the user directory, report how many users it holds, and exit |

### TARGET

`TARGET` says what to ask and, optionally, whom to ask.

| TARGET | Connects to | Sends (without the CRLF) |
|---|---|---|
| (none) | `--host` | (empty line) |
| `alice` | `--host` | `alice` |
| `@example.org` | `example.org` | (empty line) |
| `alice@example.org` | `example.org` | `alice` |
| `alice@inner@outer` | `outer` | `alice@inner` |

- If `TARGET` contains `@`, split it at the **last** `@`. The right part is the host to connect to; it beats `--host`, the environment and the configuration file. The left part is what is sent.
- An empty right part, as in `alice@`, is a usage error.
- `TARGET` may contain only the bytes `0x21` to `0x7E` (printable ASCII, **no spaces**). Anything else is a usage error and nothing is sent.
- `-l`/`--long` puts `/W` in front: `/W` alone, or `/W alice`.
- The line to be sent, including CRLF, may be at most 256 bytes. A longer one is a usage error.

### Flags

| Flag | Commands | Environment variable | Default | Allowed |
|---|---|---|---|---|
| `--host` | `query`, `serve` | `FINGR_HOST` | `127.0.0.1` | IP address or host name |
| `--port` | `query`, `serve` | `FINGR_PORT` | `7979` | `serve`: 0 to 65535, where 0 lets the system choose. `query`: 1 to 65535 |
| `--timeout` | `query`, `serve` | `FINGR_TIMEOUT` | `10` | seconds, 1 to 3600 |
| `--utf8` | `query` | none | off | |
| `--users` | `serve`, `check` | `FINGR_USERS` | none (required) | path to a directory |
| `--list` | `serve` | `FINGR_LIST` | `true` | `true` or `false` |
| `--ambiguous` | `serve` | `FINGR_AMBIGUOUS` | `true` | `true` or `false` |
| `--plans` | `serve` | `FINGR_PLANS` | `true` | `true` or `false` |
| `--hide` | `serve` | `FINGR_HIDE` | nothing hidden | comma-separated: `office`, `office_phone`, `home_phone`, `terminal` |
| `--max-connections` | `serve` | `FINGR_MAX_CONNECTIONS` | `64` | 1 to 1024 |
| `--config` | all | `FINGR_CONFIG` | none | path to a TOML file |

`query` writes only the answer to stdout. `check` writes only the line `users: N`. `serve` writes nothing to stdout. All logs and error messages go to stderr. The environment variable `RUST_LOG` controls logging; without it, the level is `info`.

## Configuration

`--config` (or `FINGR_CONFIG`) names a TOML file. No file is read unless one is named. A named file that cannot be read is an error.

```toml
# fingr.toml
[server]
host = "127.0.0.1"
port = 7979
users = "people"
list = true
ambiguous = true
plans = true
hide = ["home_phone"]
timeout = 10
max_connections = 64

[client]
host = "127.0.0.1"
port = 7979
timeout = 10
```

`serve` and `check` use `[server]`; `query` uses `[client]`. Both tables and every key are optional. An unknown table or key, a value of the wrong type, or a value outside the allowed range is an error. A relative `users` path is relative to the directory you run `fingr` in.

For each setting, the first of these that is present wins: **flag, environment variable, configuration file, default**. For `--hide`, the winning list replaces the others; lists are not merged.

## User directory

```text
people/
  alice/
    profile.toml     required
    plan             optional
    project          optional
  bob/
    profile.toml
```

A **user** is a directory directly inside the users directory that:

1. has a name that is a valid **login**: 1 to 16 characters, `a` to `z`, `0` to `9`, `-` or `_`, starting with a letter or digit; and
2. holds a `profile.toml` that is a regular file.

Everything else in the users directory is ignored: files, names that are not logins, directories without a profile, and **symbolic links**. The same rule applies inside a user's directory: `profile.toml`, `plan` and `project` count only if they are regular files. A symbolic link, a directory or a named pipe in their place is treated as absent. (A link to a secret file, placed where a server would read it, is a classic attack on Finger.)

`profile.toml`:

```toml
name = "Alice Liddell"          # required, not empty
office = "Room 12"              # optional
office_phone = "+1 555 0100"    # optional
home_phone = "+1 555 0199"      # optional
terminal = "ttys001"            # optional
online = true                   # optional, default false
```

An unknown key, a missing or empty `name`, a wrong type, or a profile over 4096 bytes makes the profile **invalid**. `check` reports an invalid profile and fails. `serve` logs a warning and behaves as if that user did not exist.

`serve` reads the directory **each time it answers**, so that editing a plan takes effect at once. It refuses to start if the users directory cannot be read.

## Protocol

### Overview

There are two roles. The **server** listens on a TCP port. The **client** connects to it. The standard port is 79, which needs administrator rights on most systems, so `fingr` uses **7979** by default.

1. The client opens a connection.
2. The client speaks first: it sends **one line**, the query.
3. The server sends its answer, as text, and closes the connection.

One connection carries one query. There are no status codes and no greeting.

### Message format

The query, in [ABNF](https://www.rfc-editor.org/rfc/rfc5234), as a `fingr` client sends it:

```abnf
query   = list / lookup / forward
list    = [ "/W" ] CRLF
lookup  = [ "/W" SP ] user CRLF
forward = [ "/W" SP ] [ user ] 1*( "@" host ) CRLF
user    = alnum *63( alnum / "-" / "_" )
alnum   = ALPHA / DIGIT
host    = 1*( %x21-3F / %x41-7E )      ; printable, no space, no "@"
CRLF    = %x0D %x0A
```

| Part | Meaning |
|---|---|
| empty line (`list`) | Who is logged on? (RFC name: `{C}`) |
| `user` (`lookup`) | Tell me about this user (`{U}{C}`) |
| `/W` | Give more detail |
| `@host` (`forward`) | Ask that other host for me (`{Q2}`) |

RFC 1288 calls `list` and `lookup` queries `{Q1}` and forwarding queries `{Q2}`.

A `fingr` **server accepts more** than that grammar (RFC 1288 section 2.3 asks servers to be generous). These rules say what a received line means:

- A line ends at LF. A CR just before the LF belongs to the line ending, so a bare LF also works.
- Apart from that ending, any byte outside `0x20` to `0x7E` makes the query invalid, whatever else it holds.
- Spaces only separate words. Leading, trailing and repeated spaces do not matter.
- A first word of exactly `/W` asks for more detail and is not a name. A lowercase `/w` is not `/W`.

The words that remain decide the kind of query:

| Remaining words | Query |
|---|---|
| none | `list` |
| one, containing `@` | forwarding, whatever else the word holds |
| one, matching `user` | `lookup` |
| anything else | invalid |

### Framing

- **The query** ends at the first LF. It may arrive in any number of reads. It may be at most **256 bytes, including the LF**: if 256 bytes have arrived without an LF, the query is too long. Bytes after the first LF are not part of the query and are discarded.
- **The answer** ends when the server closes its side of the connection. There is no length and no terminator. A client reads until end of file (EOF).

Every line a `fingr` server sends ends in CRLF.

### Commands and replies

The protocol has no reply codes. Every answer is plain text, including refusals and errors. A `fingr` server uses these exact lines:

| Line | When |
|---|---|
| `Finger online user list denied` | a `list` query while `--list false` |
| `Finger forwarding service denied` | any forwarding query |
| `Finger ambiguous name denied` | a name matching several users while `--ambiguous false` |
| `fingr: NAME: no such user` | nobody matches; `NAME` is the queried name as sent |
| `No one is logged on.` | a `list` query and nobody is online |
| `fingr: invalid query` | the query breaks the rules above |
| `fingr: query too long` | 256 bytes without an LF |

#### The user report

The report on one user is made of these lines, in this order. A line marked "if set" is left out when the profile has no value or `--hide` names the field.

| Line | Shown |
|---|---|
| `Login: ` login | always |
| `Name: ` name | always |
| `Status: online` or `Status: offline` | always |
| `Office: ` office | if set |
| `Office phone: ` office_phone | if set |
| `Home phone: ` home_phone | if set, and only with `/W` |
| `Terminal: ` terminal | if set, and only with `/W` |
| `Project: ` first line of `project` | if plans are enabled and that line is not empty |
| `Plan:` followed by the lines of `plan`, or `No Plan.` | if plans are enabled |

`No Plan.` is used when `plan` is absent or empty. With `--plans false`, neither `project` nor `plan` is read, and none of `Project:`, `Plan:` or `No Plan.` appears.

#### `list`

Answers with a header and one line per **online** user, sorted by login in byte order. The login column is padded with spaces to 17 characters.

```text
C: \r\n
S: Login            Name\r\n
S: alice            Alice Liddell\r\n
S: carol            Carol Jones\r\n
(close)
```

With `/W`, the answer is instead the full report (as for `/W login`) of every online user, sorted the same way, with one empty line between reports.

#### `lookup`

The name is compared ignoring ASCII case:

1. If it equals a login, the answer is that user's report, and no other.
2. Otherwise every user whose `name`, split at spaces, contains it as a **whole word** matches.
3. No match gives `no such user`. One match gives that report. Several give their reports, sorted by login, with one empty line between them, or the refusal if `--ambiguous false`.

A lookup works for users who are offline.

```text
C: alice\r\n
S: Login: alice\r\n
S: Name: Alice Liddell\r\n
S: Status: online\r\n
S: Office: Room 12\r\n
S: Office phone: +1 555 0100\r\n
S: Project: Croquet rules, second edition\r\n
S: Plan:\r\n
S: Back on Monday.\r\n
S: Feed the cat.\r\n
(close)
```

The same user with `/W`:

```text
C: /W alice\r\n
S: Login: alice\r\n
S: Name: Alice Liddell\r\n
S: Status: online\r\n
S: Office: Room 12\r\n
S: Office phone: +1 555 0100\r\n
S: Home phone: +1 555 0199\r\n
S: Terminal: ttys001\r\n
S: Project: Croquet rules, second edition\r\n
S: Plan:\r\n
S: Back on Monday.\r\n
S: Feed the cat.\r\n
(close)
```

A name shared by two users (`bob` is offline and has no plan):

```text
C: liddell\r\n
S: Login: alice\r\n
S: Name: Alice Liddell\r\n
   ... the rest of alice's report ...
S: \r\n
S: Login: bob\r\n
S: Name: Bob Liddell\r\n
S: Status: offline\r\n
S: No Plan.\r\n
(close)
```

Nobody:

```text
C: dinah\r\n
S: fingr: dinah: no such user\r\n
(close)
```

#### `forward`

```text
C: alice@wonderland\r\n
S: Finger forwarding service denied\r\n
(close)
```

#### Text the server sends

Everything taken from a user's files is made safe before it is sent. Read it as UTF-8 text. Keep TAB, printable ASCII (`0x20` to `0x7E`) and non-ASCII characters that are not control characters. Send `?` instead of every other character (including ESC, CR, DEL and the control characters U+0080 to U+009F), and one `?` for each invalid UTF-8 sequence. RFC 1288 [section 2.2](https://www.rfc-editor.org/rfc/rfc1288#section-2.2) allows non-ASCII bytes as "international data".

`plan` is split into lines at LF; one CR at the end of a line is removed first, and a final LF does not add an empty line. Only the first **4096 bytes** of `plan` and of `project` are read; the rest is ignored.

### States

What the server does with one connection:

| State | Event | Action | Next state |
|---|---|---|---|
| Accepted, at the connection limit | (immediately) | Close without sending | Closed |
| Reading | LF arrives | Parse, send the answer, shut down the sending side | Draining |
| Reading | 256 bytes without LF | Send `fingr: query too long`, shut down the sending side | Draining |
| Reading | EOF before LF | Close without sending | Closed |
| Reading | `timeout` seconds since the connection was accepted | Close without sending | Closed |
| Draining | Client sends bytes | Discard them | Draining |
| Draining | EOF, an error, or 2 seconds have passed | Close | Closed |

The client: send the query, then read until EOF. It does not shut down its sending side first.

### Timing

- The server allows `timeout` seconds for the **whole** query to arrive, not per read.
- After the answer, the server drains for at most 2 seconds. Closing with unread data waiting would reset the connection and could destroy the answer.
- The client's `timeout` is one deadline for receiving the **whole** answer, counted from when the connection is established. The same value limits each connection attempt and the sending of the query.
- There are no retransmissions or keepalives. TCP handles delivery and ordering.

### Example sessions

`C:` is sent by the client, `S:` by the server. Invisible bytes are written out.

A complete session, from connect to close:

```text
(client connects)
C: /W carol\r\n
S: Login: carol\r\n
S: Name: Carol Jones\r\n
S: Status: online\r\n
S: No Plan.\r\n
(server shuts down its sending side)
(client reads EOF and closes)
```

The first bytes of the list reply, as hex:

```text
00000000: 4c6f 6769 6e20 2020 2020 2020 2020 2020  Login
00000010: 204e 616d 650d 0a                         Name..
```

`4c 6f 67 69 6e` is `Login`, twelve `20` bytes pad it to 17 columns, `4e 61 6d 65` is `Name`, and `0d 0a` is CRLF.

### Error and edge-case examples

**Bare LF, extra spaces.** Both are accepted and mean `alice`:

```text
C: alice\n
C:   alice  \r\n
```

**Invalid queries.** Each gets `fingr: invalid query\r\n` and the connection closes:

```text
C: ../etc\r\n            (not a valid user)
C: alice bob\r\n         (two names)
C: /w alice\r\n          (two pieces, since /w is not /W)
C: al\x1bice\r\n         (a control byte)
C: \tPlease\r\n          (TAB is not allowed in a query)
```

`/walice` is one piece starting with `/`, so it is invalid too.

**Too long.** 256 or more bytes with no LF among the first 256:

```text
C: aaaaaaaa...           (256 bytes, no LF)
S: fingr: query too long\r\n
```

A line of exactly 256 bytes that ends in LF is processed normally.

**Truncated.** The client closes, or goes silent, before sending LF. The server sends nothing and closes.

```text
C: ali
(client shuts down)
(server closes)
```

**Split delivery.** This is one query:

```text
C: ali
   (pause)
C: ce\r
   (pause)
C: \n
```

**Several lines at once.** Only the first is answered:

```text
C: carol\r\nalice\r\n
S: Login: carol\r\n
   ... carol's report only ...
```

**The server is full** (`max_connections` connections are open): the client reads EOF with no bytes.

**Out of state.** There is none to be: a server only ever waits for one line.

### What the client prints

The answer comes from a stranger and goes to your terminal. The client changes it first (RFC 1288 [section 3.3](https://www.rfc-editor.org/rfc/rfc1288#section-3.3)):

- **By default**, byte by byte: remove every CR; keep LF, TAB and `0x20` to `0x7E`; print `?` for every other byte. So `é`, two bytes in UTF-8, prints as `??`.
- **With `--utf8`**, character by character: remove every CR; keep LF and everything the server rule above keeps; print `?` for any other character and for each invalid UTF-8 sequence. So `é` prints as `é`, and U+009B, which some terminals obey like ESC `[`, prints as `?`.

In both modes a newline is added if the result does not end in one.

```text
S: \x1b[2JA\r\n        (bytes 1b 5b 32 4a 41 0d 0a)
stdout: ?[2JA
```

## Behavior

### Client

- **R1.** `query` connects, sends the query line ending in CRLF, and reads until EOF.
- **R2.** `TARGET` and `--long` choose the host and the line as described in [TARGET](#target).
- **R3.** A `TARGET` with a forbidden byte, an empty host, or a line over 256 bytes is a usage error, and nothing is sent.
- **R4.** The answer is filtered as in [What the client prints](#what-the-client-prints).
- **R5.** An answer split across several packets is printed the same as one sent whole.
- **R6.** A connection failure is reported on stderr with the address, such as `127.0.0.1:7979`.
- **R7.** EOF before any byte is an error whose message contains `no reply`.
- **R8.** If the whole answer has not arrived within `timeout`, the client fails with a message containing `timed out`.
- **R9.** An answer longer than 65536 bytes is an error whose message contains `too large`, and nothing is printed. Exactly 65536 bytes is accepted.

### User directory

- **R10.** `check` prints `users: N` and counts users as defined in [User directory](#user-directory).
- **R11.** `check` fails on an invalid profile, naming its path.
- **R12.** A users directory that cannot be read is reported with its path, by `check` and by `serve` before it listens.

### Server

- **R13.** Once listening, `serve` logs `listening on HOST:PORT` to stderr, with the address it actually bound.
- **R14.** A `list` query is answered as in [`list`](#list).
- **R15.** A lookup by login answers with the report in [The user report](#the-user-report). `/W` adds the fields marked for it.
- **R16.** The query is parsed as in [Message format](#message-format).
- **R17.** The query is framed and limited as in [Framing](#framing) and [States](#states).
- **R18.** Forwarding queries are refused.
- **R19.** Name matching and ambiguity follow [`lookup`](#lookup).
- **R20.** Plan and project files are read at each query and shown as described.
- **R21.** Text from user files is made safe as in [Text the server sends](#text-the-server-sends).
- **R22.** Symbolic links and other non-regular files are never read.
- **R23.** `--list`, `--ambiguous`, `--plans` and `--hide` control what is disclosed.
- **R24.** A connection that does not complete its query does not delay other clients.
- **R25.** While `max_connections` connections are open, a new one is closed without data. A finished connection frees its place.
- **R26.** An error on one connection is logged and does not stop the server.
- **R27.** Every query is logged with the client's address, at `info`, with control bytes escaped so that a client cannot forge log lines or control the reader's terminal (RFC 1288 [section 3.2.7](https://www.rfc-editor.org/rfc/rfc1288#section-3.2.7)).

### All commands

- **R28.** Settings follow the precedence and validation in [Configuration](#configuration).
- **R29.** On Ctrl-C (SIGINT), `serve` stops accepting, lets open connections finish, and exits with status 0.
- **R30.** `--help` and `--version` work and exit with status 0.

## Limits and timeouts

| Limit | Value |
|---|---|
| Query line, including LF | 256 bytes |
| `profile.toml` | 4096 bytes |
| Bytes read from `plan` and from `project` | 4096 |
| Answer the client accepts | 65536 bytes |
| Query deadline (server), answer deadline and connect timeout (client) | `timeout`, default 10 s |
| Each write by the server | `timeout` |
| Drain after answering | 2 s |
| Open connections | `max_connections`, default 64 |

## Errors and exit codes

| Status | Meaning | Examples |
|---|---|---|
| 0 | Success | an answer was printed, the directory is valid, server stopped by Ctrl-C |
| 1 | Something went wrong on the network | cannot connect, cannot bind, timeout, empty or oversized answer |
| 2 | Something is wrong with what you gave the program | unknown flag, bad TARGET, value out of range, bad configuration, bad user directory |

`no such user` and the refusals are **answers**, not errors: the protocol has no way to mark them, so `query` prints them and exits 0.

Error messages go to stderr, say what was being attempted, and never include a Rust panic.

## Acceptance criteria

- `cargo run -p draugr-harness -- 11 --bin <path to fingr>` passes every stage.
- `printf 'alice\r\n' | nc 127.0.0.1 7979` against your server prints alice's report and returns.
- Unit tests cover query parsing, TARGET parsing, both text filters and the matching rule.
- Integration tests start the server on a loopback port chosen by the system and query it.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
- No `unwrap`, `expect` or panic is reachable from input or I/O.
