# 17. Chat server: specification

## Scope

You build one program, `chatr`, that is both a chat server and a terminal client for it. Everyone connected to a server is in one room. What one person says, everyone else sees, and people can also write to each other privately.

There is no RFC here. The protocol on the wire is **this tutorial's own**, and this document is its whole definition. It is a text protocol of one line per message, so you can also join a room with `nc`.

**Implemented:** joining under a nickname; messages to the room; private messages; changing your nickname; listing who is there; join, leave and rename notices; a keepalive; limits on lines, clients, queued output and silence; dropping a client that cannot keep up; a shutdown that tells everyone; an interactive client.

**Left out:**

- **Encryption and accounts.** Messages cross the network in clear text, and a nickname belongs to whoever takes it first. Keep the server on `127.0.0.1`, or on a network where you trust everyone.
- **Several rooms**, operators, kicking and banning. IRC has all of these, in tutorial 30.
- **History.** A newcomer sees only what is said after joining.
- **Rate limits.** A client may talk as fast as the network allows; see [Slow clients](#slow-clients) for what that does to the others.

## Command line

```text
chatr serve [--host <HOST>] [--port <PORT>] [--max-clients <N>] [--queue <N>]
            [--join-timeout <SECS>] [--idle-timeout <SECS>] [--motd <TEXT>]
            [--config <FILE>]
chatr join <NICK> [--host <HOST>] [--port <PORT>] [--timeout <SECS>]
            [--keepalive <SECS>] [--config <FILE>]
chatr --help | --version
```

| Command | Effect |
|---|---|
| `serve` | Run a chat server until Ctrl-C |
| `join` | Join a server's room as `NICK` and talk |

### Flags

| Flag | Commands | Environment variable | Default | Allowed |
|---|---|---|---|---|
| `--host` | both | `CHATR_HOST` | `127.0.0.1` | IP address or host name |
| `--port` | both | `CHATR_PORT` | `7878` | `serve`: 0 to 65535, where 0 lets the system choose. `join`: 1 to 65535 |
| `--max-clients` | `serve` | `CHATR_MAX_CLIENTS` | `64` | 1 to 1024 |
| `--queue` | `serve` | `CHATR_QUEUE` | `256` | 16 to 65536 |
| `--join-timeout` | `serve` | `CHATR_JOIN_TIMEOUT` | `30` | seconds, 1 to 3600 |
| `--idle-timeout` | `serve` | `CHATR_IDLE_TIMEOUT` | `600` | seconds, 1 to 86400 |
| `--motd` | `serve` | `CHATR_MOTD` | none | 1 to 512 characters, no control characters |
| `--timeout` | `join` | `CHATR_TIMEOUT` | `10` | seconds, 1 to 3600 |
| `--keepalive` | `join` | `CHATR_KEEPALIVE` | `60` | seconds, 0 (off) to 3600 |
| `--config` | both | `CHATR_CONFIG` | none | path to a TOML file |

`NICK` is checked against the [nickname rules](#nicknames) before connecting.

`serve` writes nothing to stdout. Logs and error messages go to stderr. `RUST_LOG` controls logging; without it, the level is `info` for `serve` and `warn` for `join`.

## Configuration

`--config` (or `CHATR_CONFIG`) names a TOML file. No file is read unless one is named. A named file that cannot be read is an error.

```toml
# chatr.toml
[server]
host = "127.0.0.1"
port = 7878
max_clients = 64
queue = 256
join_timeout = 30
idle_timeout = 600
motd = "Be kind."

[client]
host = "127.0.0.1"
port = 7878
timeout = 10
keepalive = 60
```

`serve` uses `[server]` and `join` uses `[client]`. Both tables and every key are optional. An unknown table or key, a value of the wrong type, or a value outside the allowed range is an error.

For each setting, the first of these that is present wins: **flag, environment variable, configuration file, default**.

## Protocol

### Overview

There are two roles. The **server** listens on TCP port **7878**, which does not need administrator rights. Each **client** holds one connection open for as long as its user is in the room.

1. The client opens a connection.
2. The **server speaks first**: `HELLO chatr 1`. The `1` is the protocol version.
3. The client sends `JOIN` with a nickname. The server answers `OK`.
4. From then on **both sides send whenever they like**. The client sends commands. The server sends replies to them, and also lines about what other people do, at any moment.
5. The session ends with `QUIT` from the client, or with `BYE` from the server.

Step 4 is what is new compared with earlier tutorials. A client cannot assume that the next line it reads answers the last line it wrote, so **every line from the server starts with a word that says what it is**.

### Message format

In [ABNF](https://www.rfc-editor.org/rfc/rfc5234):

```abnf
client-line = command [ SP rest ] line-end
line-end    = [CR] LF
command     = "JOIN" / "SAY" / "MSG" / "NICK" / "WHO" / "PING" / "QUIT"

server-line = keyword [ SP rest ] CRLF
keyword     = "HELLO" / "OK" / "ERR" / "NOTICE" / "JOINED" / "LEFT"
            / "RENAMED" / "FROM" / "PRIVATE" / "USERS" / "USER" / "PONG" / "BYE"

nick        = ALPHA *15( ALPHA / DIGIT / "-" / "_" )
text        = 1*<any character except controls; HTAB is allowed>
```

- Lines are UTF-8. Controls are U+0000 to U+001F and U+007F to U+009F.
- **Command words and keywords are upper case** and case matters: `say` is not a command.
- Words are separated by **exactly one space**. Where a command takes a `text`, it is everything after that one space, further spaces included, to the end of the line. So `SAY  hi` (two spaces) says ` hi`.

### Framing

- **A line ends at LF.** A CR just before the LF belongs to the line ending, so a bare LF also works. A CR anywhere else is a control character. The server always ends its lines with CRLF.
- A line may arrive in any number of reads, and one read may hold many lines. **No byte that is not yet processed may be thrown away.**
- **A client line is at most 1024 bytes, including its ending.** A longer one is answered `ERR toolong line too long`, its remaining bytes are discarded up to and including the next LF, and the session continues. The server must not store the whole of a long line.
- A line the client has not finished when the connection ends is discarded.
- **A server line is at most 1100 bytes**, CRLF included: a 1024-byte `SAY` grows by the sender's nickname.

### Nicknames

A nickname is 1 to 16 characters: an ASCII letter, then ASCII letters, digits, `-` or `_`.

Nicknames are **unique without regard to case**: while `Alice` is in the room, nobody can be `alice`. The server keeps and shows the spelling the owner chose. A nickname is free again as soon as its owner has left.

### Commands and replies

"Everyone else" means every joined client except the sender. **The sender of `SAY` and `MSG` gets no reply** when it works.

| Command | Allowed | Sender receives | Others receive |
|---|---|---|---|
| `JOIN nick` | before joining | `OK JOIN nick` (then `NOTICE`) | `JOINED nick` |
| `SAY text` | joined | nothing | `FROM sender text` |
| `MSG nick text` | joined | nothing | `nick` alone gets `PRIVATE sender text` |
| `NICK nick` | joined | `OK NICK nick` | `RENAMED old nick` |
| `WHO` | joined | `USERS n` and `n` `USER` lines | nothing |
| `PING` | always | `PONG` | nothing |
| `QUIT [text]` | always | `BYE quit`, then the server closes | `LEFT nick quit` |

#### `JOIN nick`

```text
C: JOIN alice\r\n
S: OK JOIN alice\r\n
```

and everyone already in the room gets `JOINED alice\r\n`. If the server has a `motd`, the newcomer gets it directly after the `OK`:

```text
S: OK JOIN alice\r\n
S: NOTICE Be kind.\r\n
```

#### `SAY text`

```text
C: SAY hello, everyone\r\n            (from alice)
S: FROM alice hello, everyone\r\n     (to bob and carol)
```

#### `MSG nick text`

`nick` is matched without regard to case. You may send a message to yourself.

```text
C: MSG bob lunch?\r\n                 (from alice)
S: PRIVATE alice lunch?\r\n           (to bob only)
```

#### `NICK nick`

```text
C: NICK alicia\r\n                    (from alice)
S: OK NICK alicia\r\n                 (to alicia)
S: RENAMED alice alicia\r\n           (to everyone else)
```

Changing only the case of your own nickname (`alice` to `Alice`) is allowed and announced like any rename. "Changing" to exactly the name you have is answered `OK NICK` and nobody else hears of it.

#### `WHO`

The reply lists everyone in the room, the sender included, **ordered by nickname in lower case**. No other line appears inside it.

```text
C: WHO\r\n
S: USERS 2\r\n
S: USER alice\r\n
S: USER Bob\r\n
```

#### `PING`

```text
C: PING\r\n
S: PONG\r\n
```

#### `QUIT [text]`

```text
C: QUIT\r\n                           (from alice)
S: BYE quit\r\n                       (to alice; the server closes)
S: LEFT alice quit\r\n                (to everyone else)
```

With a reason, the others get `LEFT alice quit: <text>`. The sender still gets `BYE quit`. Nothing the client sends after `QUIT` is processed. A client that has not joined gets `BYE quit` and nobody else hears of it.

`QUIT ` (with a space and nothing after it) is a `QUIT` without a reason.

### Errors

An `ERR` line is `ERR`, a code, and a fixed message. It goes to the sender only, and **the session continues**, except after `ERR full`.

| Line | When |
|---|---|
| `ERR toolong line too long` | A line over 1024 bytes |
| `ERR utf8 not valid UTF-8` | The line is not UTF-8 |
| `ERR unknown unknown command` | The first word is no command |
| `ERR notjoined join first` | `SAY`, `MSG`, `NICK` or `WHO` before joining |
| `ERR joined already joined` | `JOIN` after joining (use `NICK`) |
| `ERR syntax bad parameters` | Missing or surplus parameters, or an empty `text` |
| `ERR badnick invalid nickname` | `JOIN` or `NICK` with a name that breaks the rules |
| `ERR badtext text holds a control character` | A `text` with a control character other than TAB |
| `ERR nickinuse nickname is taken` | `JOIN` or `NICK` with a name someone else has |
| `ERR nouser no such user` | `MSG` to a name nobody has |
| `ERR full server is full` | Sent instead of `HELLO`; then the server closes |

A line is checked in the order of the table's first eight rows: length, encoding, command, state, parameters, then the nickname or text. The first failure is the only reply.

An **empty line** is ignored without a reply.

The parameters of each command:

| Command | Parameters that are not a syntax error |
|---|---|
| `WHO`, `PING` | none: the line is the command word alone |
| `SAY` | one space, then a non-empty `text` |
| `MSG` | one space, a non-empty word, one space, a non-empty `text` |
| `JOIN`, `NICK` | one space, then one non-empty word holding no space |
| `QUIT` | nothing, or one space and a `text` that may be empty |

A name after `MSG` that breaks the nickname rules simply names nobody: `ERR nouser`.

### Leaving

Every way out of the room is announced to everyone else with `LEFT nick reason`:

| What happened | `reason` | What the leaver gets |
|---|---|---|
| `QUIT` | `quit`, or `quit: text` | `BYE quit` |
| The connection closed or failed | `connection lost` | nothing |
| No complete line for `idle_timeout` | `idle` | `BYE idle` |
| Its output queue filled up, or a write timed out | `too slow` | nothing: there is no room to say anything |

A client that never joined leaves silently. A client that takes longer than `join_timeout` to join gets `BYE join timeout`. When the server shuts down it sends `BYE server shutting down` to every connection, joined or not, and **no** `LEFT` lines.

After a `BYE`, the server **shuts down its sending side**, then reads and discards until the client closes or 2 seconds pass, and only then closes. Closing a socket with unread bytes in it makes the system send a reset, and the client may never see the `BYE`.

### States

| State | Event | Action | Next state |
|---|---|---|---|
| Accepted, room full | (at once) | Send `ERR full server is full` | Draining |
| Accepted | (at once) | Send `HELLO chatr 1` | Connected |
| Connected | `JOIN`, name free | `OK JOIN`, announce | Joined |
| Connected | `PING` or a refused line | Reply | Connected |
| Connected | `join_timeout` since accepted | `BYE join timeout` | Draining |
| Joined | A command other than `QUIT` | As above | Joined |
| Joined | `idle_timeout` without a complete line | `BYE idle`, announce | Draining |
| Joined | Queue full, or write timed out | Announce | Closed |
| Connected, Joined | `QUIT` | `BYE quit`, announce if joined | Draining |
| Connected, Joined | EOF or error | Announce if joined | Closed |
| Connected, Joined | Server shutting down | `BYE server shutting down` | Draining |
| Draining | EOF, error, or 2 seconds | Close | Closed |

A connection counts towards `max_clients` from the moment it is accepted until it is closed.

### Ordering

- Each connection's lines are processed in the order sent, and replies come in that order.
- **Everyone sees room events in the same order.** If Carol sees `FROM alice 1` before `FROM bob 2`, so does everyone else who sees both.
- A nickname is in the room from the moment its `OK JOIN` is queued. No line about an event reaches a newcomer before its `OK`.
- There is no order between a `PONG` sent to you and what another person was saying at that moment.

### Slow clients

The server never makes one client wait for another. Each connection has its own **queue** of output waiting to be written, holding at most `queue` entries. One room event or one reply is one entry; a whole `WHO` reply is one entry.

If an entry has to go into a queue that is full, that client is **removed**: its connection is closed, what was queued may be lost, and the others are told `LEFT nick too slow`. The same happens if writing to it blocks for 10 seconds.

A client becomes slow by not reading. It can also become slow if the room talks faster than its network can carry, which is the price of not letting anyone hold up the room.

### Timing

- `join_timeout` runs from the moment the connection is accepted, whatever the client sends meanwhile.
- `idle_timeout` runs from the last complete line the client sent (from `JOIN` at first). Bytes that never complete a line do not restart it.
- A client that only listens must send `PING` now and then. `chatr join` does this after sending nothing for `keepalive` seconds.
- Writes time out after 10 seconds.
- TCP handles delivery and retransmission; the protocol adds none.

### Example session

`C:` is sent by the client, `S:` by the server. Invisible bytes are written out. Bob is already in the room. This is Alice's connection, from connect to close:

```text
(alice connects)
S: HELLO chatr 1\r\n
C: JOIN alice\r\n
S: OK JOIN alice\r\n
C: WHO\r\n
S: USERS 2\r\n
S: USER alice\r\n
S: USER bob\r\n
C: SAY hi bob\r\n
S: FROM bob hi!\r\n
C: MSG bob psst\r\n
S: PRIVATE bob yes?\r\n
C: NICK al\r\n
S: OK NICK al\r\n
C: PING\r\n
S: PONG\r\n
C: QUIT back soon\r\n
S: BYE quit\r\n
(server closes)
```

What Bob's connection carries over the same time, after his own `OK JOIN bob`:

```text
S: JOINED alice\r\n
S: FROM alice hi bob\r\n
C: SAY hi!\r\n
S: PRIVATE alice psst\r\n
C: MSG alice yes?\r\n
S: RENAMED alice al\r\n
S: LEFT al quit: back soon\r\n
```

A line with a character beyond ASCII, as bytes:

```text
00000000: 5341 5920 6f6c c3a9 0d0a                 SAY ol....
```

`53 41 59` is `SAY`, `20` the one space, `6f 6c c3 a9` is `olé` in UTF-8 (the `é` is two bytes), and `0d 0a` is CRLF.

### Error and edge-case examples

**Refusals.** The session goes on after each:

```text
C: hello\r\n                     ERR unknown unknown command
C: say hi\r\n                    ERR unknown unknown command
C: SAY hi\r\n                    ERR notjoined join first          (before JOIN)
C: JOIN\r\n                      ERR syntax bad parameters
C: JOIN a b\r\n                  ERR syntax bad parameters
C: JOIN 9lives\r\n               ERR badnick invalid nickname
C: JOIN Bob\r\n                  ERR nickinuse nickname is taken   (bob is there)
C: JOIN bob\r\n                  ERR joined already joined         (after JOIN)
C: SAY\r\n                       ERR syntax bad parameters
C: SAY \r\n                      ERR syntax bad parameters
C: SAY \x1b[2J\r\n               ERR badtext text holds a control character
C: SAY \xff\r\n                  ERR utf8 not valid UTF-8
C: MSG nobody hi\r\n             ERR nouser no such user
C: MSG bob\r\n                   ERR syntax bad parameters
```

**Too long.** `SAY ` followed by 1018 bytes and CRLF is exactly 1024 bytes and is delivered. With 1019 bytes it is 1025, and the only reply is `ERR toolong line too long`.

**Split delivery.** This is one command:

```text
C: SA
   (pause)
C: Y hel
   (pause)
C: lo\r
   (pause)
C: \n
```

**Pipelining.** One write, three replies, in order:

```text
C: PING\r\nJOIN carol\r\nPING\r\n
S: PONG\r\n
S: OK JOIN carol\r\n
S: PONG\r\n
```

**Truncated.** A client that closes in the middle of a line:

```text
C: SAY hi\r\nSAY by
(client closes)
```

The others get `FROM carol hi` and then `LEFT carol connection lost`. The half line is never delivered.

**The room is full:**

```text
S: ERR full server is full\r\n
(server closes)
```

## The client

### Joining

`chatr join NICK` connects, waits for `HELLO chatr 1`, sends `JOIN NICK`, and waits for the answer. `--timeout` is the limit for each connection attempt and then, as one deadline, for receiving both `HELLO` and the answer to `JOIN`.

- `OK JOIN`: the session begins.
- `ERR nickinuse`, `ERR full` or any other `ERR`: print the message to stderr and exit with status 3.
- Anything else, including a first line that is not `HELLO chatr 1`: exit with status 1.

Only after `OK JOIN` does the client start reading standard input.

### What you type

Each line of standard input (LF or CRLF) becomes at most one line to the server:

| You type | Sent |
|---|---|
| `hello` | `SAY hello` |
| `//shrug` | `SAY /shrug` |
| `/msg bob lunch?` | `MSG bob lunch?` |
| `/nick alicia` | `NICK alicia` |
| `/who` | `WHO` |
| `/quit` or `/quit gone home` | `QUIT` or `QUIT gone home` |
| (an empty line) | nothing |

The client refuses these itself, prints a line to stdout and sends nothing:

| Input | Printed |
|---|---|
| Another word starting with `/`, such as `/dance now` | `! unknown command: /dance` |
| `/msg` without a nickname and a text | `! usage: /msg NICK TEXT` |
| `/nick` without exactly one word | `! usage: /nick NICK` |
| `/who` with anything after it | `! usage: /who` |
| A command line that would be over 1024 bytes with CRLF | `! line too long` |
| A line with a control character other than TAB | `! control characters are not allowed` |
| A line that is not UTF-8 | `! not valid UTF-8` |

At the **end of standard input** the client sends `QUIT` and keeps printing until the server says `BYE`.

### What you see

The client prints one line to stdout, ending in LF, for each event, as soon as it arrives:

| From the server | Printed |
|---|---|
| `OK JOIN alice` | `* joined as alice` |
| `OK NICK al` | `* you are now al` |
| `NOTICE text` | `* text` |
| `JOINED bob` | `* bob joined` |
| `LEFT bob reason` | `* bob left (reason)` |
| `RENAMED bob rob` | `* bob is now rob` |
| `FROM bob text` | `<bob> text` |
| `PRIVATE bob text` | `*bob* text` |
| `USERS 2`, `USER alice`, `USER bob` | `* 2 users: alice, bob` |
| `ERR code message` | `! message` |
| `PONG` | nothing |
| `BYE reason` | `* disconnected: reason` |

A line with an unknown keyword is ignored (and logged at `debug`). Text from the server goes to your terminal, so in every value printed, each control character other than TAB becomes `?`, and so does each invalid UTF-8 sequence.

### How it ends

| Event | Exit status |
|---|---|
| `BYE quit` or `BYE server shutting down` | 0 |
| Any other `BYE` | 1 |
| The connection closes or fails without a `BYE` | 1, with a message containing `connection closed` |
| A server line over 1100 bytes | 1, with a message containing `too long` |

The client exits as soon as the session ends, **even while it is still waiting for you to type**.

## Behavior

### Server

- **R1.** `--help` and `--version` work and exit with status 0.
- **R2.** Once listening, `serve` logs `listening on HOST:PORT` to stderr, with the address it actually bound. A port that cannot be bound is exit status 1.
- **R3.** A new connection gets `HELLO chatr 1`.
- **R4.** `PING` and `QUIT` are answered as described; unknown commands get `ERR unknown`.
- **R5.** Lines are framed as in [Framing](#framing), whether split across reads or sent several at once.
- **R6.** A waiting client does not delay any other.
- **R7.** `JOIN` enforces the [nickname rules](#nicknames) and uniqueness, and the joined and not-joined states.
- **R8.** `WHO` lists the room, in order.
- **R9.** `SAY` reaches everyone else who has joined, and only them.
- **R10.** Joining, quitting and lost connections are announced, and a nickname is freed.
- **R11.** `MSG` reaches only its target.
- **R12.** `NICK` renames and announces.
- **R13.** Long lines, bad UTF-8, control characters and bad parameters are refused as in [Errors](#errors), and the session continues.
- **R14.** Everyone sees room events in the same [order](#ordering).
- **R15.** A client that does not read is removed with `too slow`, and nobody else is delayed.
- **R16.** While `max_clients` connections are open, a new one gets `ERR full`. A finished connection frees its place.
- **R17.** `join_timeout` and `idle_timeout` are enforced.
- **R18.** A `BYE` reaches the client even if it is still sending.
- **R19.** On Ctrl-C (SIGINT), the server stops accepting, sends `BYE server shutting down` to every connection after what was already queued for it, and exits with status 0 within a few seconds, however many clients are not reading.
- **R20.** An error on one connection is logged and does not stop the server.
- **R21.** Connecting, joining and leaving are logged at `info` with the client's address. Text from clients is never logged raw.

### Client

- **R22.** `join` performs [Joining](#joining).
- **R23.** A bad `NICK` is a usage error, and nothing is sent.
- **R24.** A refused join exits with status 3 and the server's message on stderr.
- **R25.** Server lines are printed as in [What you see](#what-you-see), while you type or not.
- **R26.** Input is translated as in [What you type](#what-you-type), and the end of input quits.
- **R27.** Sessions end as in [How it ends](#how-it-ends).
- **R28.** Text from the server is made safe before printing.
- **R29.** A connection failure is reported with the address, such as `127.0.0.1:7878`. A server that does not answer within `timeout` gives a message containing `timed out`.
- **R30.** The client sends `PING` after `keepalive` seconds without sending anything.
- **R31.** A server line split across packets, or several in one packet, are printed correctly.

### Both

- **R32.** Settings follow the precedence and validation in [Configuration](#configuration).
- **R33.** The `motd`, if set, follows each `OK JOIN`.

## Limits and timeouts

| Limit | Value |
|---|---|
| Client line, including ending | 1024 bytes |
| Server line, including CRLF | 1100 bytes |
| Nickname | 16 characters |
| `motd` | 512 characters |
| Open connections | `max_clients`, default 64 |
| Output queue per connection | `queue`, default 256 entries |
| Time to join | `join_timeout`, default 30 s |
| Silence before removal | `idle_timeout`, default 600 s |
| Each write | 10 s |
| Draining after `BYE` | 2 s |
| Client: connection attempt, and joining | `timeout`, default 10 s |
| Client: keepalive | `keepalive`, default 60 s |

## Errors and exit codes

| Status | Meaning | Examples |
|---|---|---|
| 0 | Success | you quit, the server shut down, the server stopped on Ctrl-C |
| 1 | Something went wrong with the network or the server | cannot connect or bind, timeout, connection lost, removed for being idle |
| 2 | Something is wrong with what you gave the program | unknown flag, bad nickname, value out of range, bad configuration |
| 3 | The server would not let you in | nickname taken, server full |

Error messages go to stderr, say what was being attempted, and never include a Rust panic.

## Acceptance criteria

- `cargo run -p draugr-harness -- 17 --bin <path to chatr>` passes every stage.
- Two `chatr join` sessions and one `nc` session can talk to each other through `chatr serve`.
- Unit tests cover line framing (fed one byte at a time, and over-long lines), command parsing, nickname rules, input translation and output formatting.
- Integration tests start the server on a loopback port chosen by the system, join several clients, and check that all see the same order.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
- No `unwrap`, `expect` or panic is reachable from input or I/O.
