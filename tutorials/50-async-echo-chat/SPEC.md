# 50. Async echo and chat: specification

## Scope

You build one program, `hubbub`, on the [tokio](https://tokio.rs) runtime. It is:

- a server with two services on two ports: **echo**, which sends back every byte, and **chat**, a room of named users;
- a client for each service; and
- a small **load tool** that opens many echo connections at once.

The echo service follows the idea of [RFC 862](https://www.rfc-editor.org/rfc/rfc862) over TCP. The chat protocol is **this tutorial's own**, and this document is its whole definition. It is one line per message, so you can also join with `nc`.

**Implemented:** concurrent echo and chat; joining under a nickname; messages to the room and private messages; listing who is there; delayed messages that can be cancelled; a keepalive; limits on lines, connections, queued output and silence; dropping a client that cannot keep up; a shutdown that tells everyone; three clients.

**Left out:**

- **RFC 862 over UDP**, and port 7, which needs administrator rights.
- **Encryption and accounts.** Everything crosses the network in clear text, and a nickname belongs to whoever takes it first. Keep the server on `127.0.0.1`, or on a network where you trust everyone.
- **Several rooms**, operators, renaming, history.
- **Rate limits.** See [Slow clients](#slow-clients) for what a very talkative client does.

## Command line

```text
hubbub serve [--host <HOST>] [--echo-port <PORT>] [--chat-port <PORT>]
             [--max-connections <N>] [--queue <N>] [--join-timeout <SECS>]
             [--idle-timeout <SECS>] [--write-timeout <SECS>] [--config <FILE>]
hubbub chat <NICK> [--host <HOST>] [--port <PORT>] [--timeout <SECS>]
             [--keepalive <SECS>] [--config <FILE>]
hubbub echo [--host <HOST>] [--port <PORT>] [--timeout <SECS>] [--config <FILE>]
hubbub load [--host <HOST>] [--port <PORT>] [--connections <N>]
             [--concurrency <N>] [--size <BYTES>] [--timeout <SECS>] [--config <FILE>]
hubbub --help | --version
```

| Command | Effect |
|---|---|
| `serve` | Run both services until Ctrl-C |
| `chat` | Join the chat room as `NICK` and talk |
| `echo` | Send standard input to an echo service and print what comes back |
| `load` | Test an echo service with many connections at once |

> Point `load` only at a server you run yourself, or one you have permission to test.

### Flags

| Flag | Commands | Environment variable | Default | Allowed |
|---|---|---|---|---|
| `--host` | all | `HUBBUB_HOST` | `127.0.0.1` | IP address or host name |
| `--echo-port` | `serve` | `HUBBUB_ECHO_PORT` | `7007` | 0 to 65535; 0 lets the system choose |
| `--chat-port` | `serve` | `HUBBUB_CHAT_PORT` | `7879` | 0 to 65535; 0 lets the system choose |
| `--port` | `chat` | `HUBBUB_CHAT_PORT` | `7879` | 1 to 65535 |
| `--port` | `echo`, `load` | `HUBBUB_ECHO_PORT` | `7007` | 1 to 65535 |
| `--max-connections` | `serve` | `HUBBUB_MAX_CONNECTIONS` | `256` | 1 to 10000 |
| `--queue` | `serve` | `HUBBUB_QUEUE` | `256` | 16 to 65536 |
| `--join-timeout` | `serve` | `HUBBUB_JOIN_TIMEOUT` | `30` | seconds, 1 to 3600 |
| `--idle-timeout` | `serve` | `HUBBUB_IDLE_TIMEOUT` | `600` | seconds, 1 to 86400 |
| `--write-timeout` | `serve` | `HUBBUB_WRITE_TIMEOUT` | `10` | seconds, 1 to 3600 |
| `--timeout` | `chat`, `echo`, `load` | `HUBBUB_TIMEOUT` | `10` | seconds, 1 to 3600 |
| `--keepalive` | `chat` | `HUBBUB_KEEPALIVE` | `60` | seconds, 0 (off) to 3600 |
| `--connections` | `load` | `HUBBUB_CONNECTIONS` | `100` | 1 to 10000 |
| `--concurrency` | `load` | `HUBBUB_CONCURRENCY` | `50` | 1 to 1000 |
| `--size` | `load` | `HUBBUB_SIZE` | `1024` | bytes, 1 to 1048576 |
| `--config` | all | `HUBBUB_CONFIG` | none | path to a TOML file |

`NICK` is checked against the [nickname rules](#nicknames) before connecting.

`serve` writes nothing to stdout. Logs and error messages go to stderr. `RUST_LOG` controls logging; without it, the level is `info` for `serve` and `warn` for the others.

## Configuration

`--config` (or `HUBBUB_CONFIG`) names a TOML file. No file is read unless one is named. A named file that cannot be read is an error.

```toml
# hubbub.toml
[server]
host = "127.0.0.1"
echo_port = 7007
chat_port = 7879
max_connections = 256
queue = 256
join_timeout = 30
idle_timeout = 600
write_timeout = 10

[client]
host = "127.0.0.1"
echo_port = 7007
chat_port = 7879
timeout = 10
keepalive = 60
connections = 100
concurrency = 50
size = 1024
```

`serve` uses `[server]`; the other commands use `[client]`. Both tables and every key are optional. An unknown table or key, a value of the wrong type, or a value outside the allowed range is an error. A client command that reads port 0 from a file is also an error.

For each setting, the first of these that is present wins: **flag, environment variable, configuration file, default**.

## Protocol

### Overview

There are two roles, and two TCP services. The default ports do not need administrator rights.

| Service | Port | Who speaks first | Messages |
|---|---|---|---|
| Echo | 7007 | the client | a plain stream of bytes |
| Chat | 7879 | the server | lines |

A **client** holds one connection for as long as it wants the service.

## The echo service

There is no message format and no framing: the service is a stream of bytes, and **any** byte value is allowed. The server writes back what it reads, unchanged and in order, as soon as it reads it. It does not wait for a line ending or a full buffer.

- The server sends no greeting.
- When the client **half-closes** (shuts down its sending side), the server sends what is still to be sent and then closes.
- If no byte arrives for `idle_timeout`, the server closes.
- If a write cannot make progress for `write_timeout`, the server closes. A client that sends a lot and never reads ends this way.

A session, with invisible bytes written out:

```text
(connect)
C: hello\r\n
S: hello\r\n
C: \x00\xff          (no line ending)
S: \x00\xff
(client half-closes)
(server closes)
```

As a dump, both directions carry the same bytes:

```text
00000000: 6865 6c6c 6f0d 0a00 ff                   hello....
```

`68 65 6c 6c 6f` is `hello`, `0d 0a` is CRLF, `00` and `ff` are two bytes that are not text.

**Delivery.** Sending `hel`, pausing, then `lo` gets `hel` back first and `lo` later. TCP may join or split the pieces; only the order of the bytes is promised.

## The chat service

The sequence of a session:

1. The client opens a connection.
2. The **server speaks first**: `HELLO hubbub 1`. The `1` is the protocol version.
3. The client sends `JOIN` with a nickname. The server answers `OK JOIN`.
4. From then on **both sides send whenever they like**. The client sends commands. The server sends replies, and also lines about what other people do, at any moment.
5. The session ends with `QUIT` from the client, or `BYE` from the server.

Because of step 4, a client cannot assume that the next line it reads answers the last line it wrote. **Every line from the server starts with a word that says what it is.**

### Message format

In [ABNF](https://www.rfc-editor.org/rfc/rfc5234):

```abnf
client-line = command [ SP rest ] line-end
line-end    = [CR] LF
command     = "JOIN" / "SAY" / "MSG" / "LATER" / "CANCEL" / "WHO" / "PING" / "QUIT"

server-line = keyword [ SP rest ] CRLF
keyword     = "HELLO" / "OK" / "ERR" / "JOINED" / "LEFT" / "FROM" / "PRIVATE"
            / "SENT" / "USERS" / "USER" / "PONG" / "BYE"

nick        = ALPHA *15( ALPHA / DIGIT / "-" / "_" )
text        = 1*<any character except controls; HTAB is allowed>
seconds     = 1*4DIGIT     ; 1 to 3600
id          = 1*10DIGIT    ; 1 to 4294967295
```

- Lines are UTF-8. Controls are U+0000 to U+001F and U+007F to U+009F.
- **Command words and keywords are upper case** and case matters: `say` is not a command.
- Words are separated by **exactly one space**. Where a command takes a `text`, it is everything after that one space, further spaces included, to the end of the line. So `SAY  hi` (two spaces) says ` hi`.

### Framing

- **A line ends at LF.** A CR just before the LF belongs to the line ending, so a bare LF also works. A CR anywhere else is a control character. The server ends every line with CRLF.
- A line may arrive in any number of reads, and one read may hold many lines. **No byte that is not yet processed may be thrown away**, whatever else the server is doing meanwhile.
- **A client line is at most 512 bytes, including its ending.** A longer one is answered `ERR toolong line too long`, its remaining bytes are discarded up to and including the next LF, and the session continues. The server must not store the whole of a long line.
- A line the client has not finished when the connection ends is discarded.
- **A server line is at most 600 bytes**, CRLF included: a 512-byte `SAY` grows by the sender's nickname.

### Nicknames

A nickname is 1 to 16 characters: an ASCII letter, then ASCII letters, digits, `-` or `_`.

Nicknames are **unique without regard to case**: while `Alice` is in the room, nobody can be `alice`. The server keeps and shows the spelling the owner chose. A nickname is free again as soon as its owner has left.

### Commands and replies

"Everyone else" means every joined client except the sender. **The sender of `SAY` and `MSG` gets no reply** when it works.

| Command | Allowed | Sender receives | Others receive |
|---|---|---|---|
| `JOIN nick` | before joining | `OK JOIN nick` | `JOINED nick` |
| `SAY text` | joined | nothing | `FROM sender text` |
| `MSG nick text` | joined | nothing | `nick` alone gets `PRIVATE sender text` |
| `LATER seconds text` | joined | `OK LATER id`, and later `SENT id` | later, `FROM sender text` |
| `CANCEL id` | joined | `OK CANCEL id` | nothing |
| `WHO` | joined | `USERS n` and `n` `USER` lines | nothing |
| `PING` | always | `PONG` | nothing |
| `QUIT` | always | `BYE quit`, then the server closes | `LEFT nick quit` |

#### `JOIN nick`

```text
C: JOIN alice\r\n
S: OK JOIN alice\r\n
```

and everyone already in the room gets `JOINED alice\r\n`.

#### `SAY text`

```text
C: SAY hello, everyone\r\n            (from alice)
S: FROM alice hello, everyone\r\n     (to bob and carol)
```

#### `MSG nick text`

`nick` is matched without regard to case. You may send a message to yourself. A name that breaks the nickname rules simply names nobody.

```text
C: MSG bob lunch?\r\n                 (from alice)
S: PRIVATE alice lunch?\r\n           (to bob only)
```

#### `LATER seconds text`

The server says `text` to the room after `seconds`, as if the sender had typed `SAY` then. The `id` counts 1, 2, 3, and so on, **per connection**, and is never reused on that connection.

```text
C: LATER 60 tea is ready\r\n          (from alice)
S: OK LATER 1\r\n                     (to alice, at once)
   ... 60 seconds ...
S: SENT 1\r\n                         (to alice)
S: FROM alice tea is ready\r\n        (to everyone else)
```

At most **8** messages may be waiting per connection; a ninth is answered `ERR busy too many pending messages` and uses no `id`. When its author leaves the room for any reason, a waiting message is **cancelled**: it is never said.

#### `CANCEL id`

Cancels one of your own waiting messages.

```text
C: CANCEL 1\r\n
S: OK CANCEL 1\r\n
C: CANCEL 1\r\n
S: ERR nolater no such pending message\r\n
```

An `id` that was never given, was already sent, or was already cancelled gets `ERR nolater`.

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

#### `QUIT`

```text
C: QUIT\r\n                           (from alice)
S: BYE quit\r\n                       (to alice; the server closes)
S: LEFT alice quit\r\n                (to everyone else)
```

Nothing the client sends after `QUIT` is processed. A client that has not joined gets `BYE quit` and nobody else hears of it.

### Errors

An `ERR` line is `ERR`, a code, and a fixed message. It goes to the sender only, and **the session continues**, except after `ERR full`.

| Line | When |
|---|---|
| `ERR toolong line too long` | A line over 512 bytes |
| `ERR utf8 not valid UTF-8` | The line is not UTF-8 |
| `ERR unknown unknown command` | The first word is no command |
| `ERR notjoined join first` | `SAY`, `MSG`, `LATER`, `CANCEL` or `WHO` before joining |
| `ERR joined already joined` | `JOIN` after joining |
| `ERR syntax bad parameters` | Missing or surplus parameters, an empty `text`, or a `seconds` or `id` that is not a number in range |
| `ERR badnick invalid nickname` | `JOIN` with a name that breaks the rules |
| `ERR badtext text holds a control character` | A `text` with a control character other than TAB |
| `ERR nickinuse nickname is taken` | `JOIN` with a name someone else has |
| `ERR nouser no such user` | `MSG` to a name nobody has |
| `ERR busy too many pending messages` | A ninth waiting `LATER` |
| `ERR nolater no such pending message` | `CANCEL` of an `id` that is not waiting |
| `ERR full server is full` | Sent instead of `HELLO`; then the server closes |

A line is checked in the order of the table: length, encoding, command, state, parameters, then the nickname or text, then anything that depends on the room. The first failure is the only reply.

An **empty line** is ignored without a reply.

| Command | Parameters that are not a syntax error |
|---|---|
| `WHO`, `PING`, `QUIT` | none: the line is the command word alone |
| `SAY` | one space, then a non-empty `text` |
| `MSG` | one space, a non-empty word, one space, a non-empty `text` |
| `LATER` | one space, `seconds`, one space, a non-empty `text` |
| `CANCEL` | one space, then `id` |
| `JOIN` | one space, then one non-empty word holding no space |

### Leaving

Every way out of the room is announced to everyone else with `LEFT nick reason`:

| What happened | `reason` | What the leaver gets |
|---|---|---|
| `QUIT` | `quit` | `BYE quit` |
| The connection closed or failed | `lost` | nothing |
| No complete line for `idle_timeout` | `idle` | `BYE idle` |
| Its queue filled up, or a write timed out | `slow` | nothing: there is no room to say anything |

A client that never joined leaves silently. One that takes longer than `join_timeout` to join gets `BYE join-timeout`. When the server shuts down it sends `BYE shutdown` to every chat connection, joined or not, and **no** `LEFT` lines.

After a `BYE`, the server **shuts down its sending side**, then reads and discards until the client closes or 2 seconds pass, and only then closes. Closing a socket with unread bytes in it makes the system send a reset, and the client may never see the `BYE`.

### States

| State | Event | Action | Next state |
|---|---|---|---|
| Accepted, server full | (at once) | Send `ERR full server is full` | Draining |
| Accepted | (at once) | Send `HELLO hubbub 1` | Connected |
| Connected | `JOIN`, name free | `OK JOIN`, announce | Joined |
| Connected | `PING` or a refused line | Reply | Connected |
| Connected | `join_timeout` since accepted | `BYE join-timeout` | Draining |
| Joined | A command other than `QUIT` | As above | Joined |
| Joined | A `LATER` falls due | `SENT`, say it to the room | Joined |
| Joined | `idle_timeout` without a complete line | `BYE idle`, announce | Draining |
| Joined | Queue full, or write timed out | Announce | Closed |
| Connected, Joined | `QUIT` | `BYE quit`, announce if joined | Draining |
| Connected, Joined | EOF or error | Announce if joined | Closed |
| Connected, Joined | Server shutting down | `BYE shutdown` | Draining |
| Draining | EOF, error, or 2 seconds | Close | Closed |

A connection to **either** service counts towards `max_connections` from the moment it is accepted until it is closed. Over the limit, a chat connection gets `ERR full server is full`; an echo connection is closed at once with nothing sent.

### Ordering

- Each connection's lines are processed in the order sent, and replies come in that order.
- **Everyone sees room events in the same order.** If Carol sees `FROM alice 1` before `FROM bob 2`, so does everyone else who sees both.
- No line about a room event reaches a newcomer before its `OK JOIN`.
- There is no order between a reply sent to you and a line that reaches you through your [queue](#slow-clients): a room event or a `PRIVATE`, even one you sent to yourself.
- Lines still in your queue when you send `QUIT` may be dropped.

### Slow clients

The server never makes one client wait for another. Each chat connection has its own **queue** of room events and private messages waiting to be written, holding at most `queue` of them. Replies to your own commands do not use the queue.

If a line has to go into a queue that is full, that client is **removed**: its connection is closed at once, even in the middle of a write, what was queued is lost, and the others are told `LEFT nick slow`. The same happens if one write cannot finish within `write_timeout`.

A client becomes slow by not reading. It can also become slow if the room talks faster than its network can carry, which is the price of not letting anyone hold up the room.

### Timing

- `join_timeout` runs from the moment the connection is accepted, whatever the client sends meanwhile.
- `idle_timeout` on the chat port runs from the last complete line the client sent. Bytes that never complete a line do not restart it, and neither does anything the server sends.
- A client that only listens must send `PING` now and then. `hubbub chat` does this after sending nothing for `keepalive` seconds.
- TCP handles delivery and retransmission; the protocol adds none.

### Example session

`C:` is sent by the client, `S:` by the server. Bob is already in the room. This is Alice's connection, from connect to close:

```text
(alice connects)
S: HELLO hubbub 1\r\n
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
C: LATER 1 one second later\r\n
S: OK LATER 1\r\n
S: SENT 1\r\n
C: PING\r\n
S: PONG\r\n
C: QUIT\r\n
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
S: FROM alice one second later\r\n
S: LEFT alice quit\r\n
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
C: JOIN BOB\r\n                  ERR nickinuse nickname is taken   (bob is there)
C: JOIN bob\r\n                  ERR joined already joined         (after JOIN)
C: SAY \r\n                      ERR syntax bad parameters
C: SAY \x1b[2J\r\n               ERR badtext text holds a control character
C: SAY \xff\r\n                  ERR utf8 not valid UTF-8
C: MSG nobody hi\r\n             ERR nouser no such user
C: LATER 0 x\r\n                 ERR syntax bad parameters
C: LATER 3601 x\r\n              ERR syntax bad parameters
C: CANCEL one\r\n                ERR syntax bad parameters
C: CANCEL 7\r\n                  ERR nolater no such pending message
C: PING now\r\n                  ERR syntax bad parameters
```

**Too long.** `SAY ` followed by 506 bytes and CRLF is exactly 512 bytes and is delivered. With 507 bytes it is 513, and the only reply is `ERR toolong line too long`.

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

It stays one command even if other people's lines reach this client during the pauses.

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

The others get `FROM carol hi` and then `LEFT carol lost`. The half line is never delivered.

**The server is full:**

```text
S: ERR full server is full\r\n
(server closes)
```

## The chat client

### Joining

`hubbub chat NICK` connects, waits for `HELLO hubbub 1`, sends `JOIN NICK`, and waits for the answer. `--timeout` is the limit for connecting and then, as one deadline, for receiving both `HELLO` and the answer to `JOIN`.

- `OK JOIN`: the session begins.
- Any `ERR`: print its message to stderr and exit with status 3.
- Anything else, including a first line that is not `HELLO hubbub 1`: exit with status 1.

Only after `OK JOIN` does the client start reading standard input.

### What you type

Each line of standard input (LF or CRLF) becomes at most one line to the server:

| You type | Sent |
|---|---|
| `hello` | `SAY hello` |
| `//shrug` | `SAY /shrug` |
| `/msg bob lunch?` | `MSG bob lunch?` |
| `/later 60 tea` | `LATER 60 tea` |
| `/cancel 1` | `CANCEL 1` |
| `/who` | `WHO` |
| `/quit` | `QUIT` |
| (an empty line) | nothing |

The client refuses these itself, prints a line to stdout and sends nothing:

| Input | Printed |
|---|---|
| Another word starting with `/`, such as `/dance now` | `! unknown command: /dance` |
| `/msg` without a nickname and a text | `! usage: /msg NICK TEXT` |
| `/later` without a number from 1 to 3600 and a text | `! usage: /later SECONDS TEXT` |
| `/cancel` without exactly one number | `! usage: /cancel ID` |
| `/who` or `/quit` with anything after it | `! usage: /who` or `! usage: /quit` |
| A line that would be over 512 bytes with CRLF once translated | `! line too long` |
| A line with a control character other than TAB | `! control characters are not allowed` |
| A line that is not UTF-8 | `! not valid UTF-8` |

At the **end of standard input** the client sends `QUIT` and keeps printing until the server says `BYE`.

### What you see

The client prints one line to stdout, ending in LF, for each event, as soon as it arrives:

| From the server | Printed |
|---|---|
| `OK JOIN alice` | `* joined as alice` |
| `OK LATER 1` | `* message 1 scheduled` |
| `SENT 1` | `* message 1 sent` |
| `OK CANCEL 1` | `* message 1 cancelled` |
| `JOINED bob` | `* bob joined` |
| `LEFT bob reason` | `* bob left (reason)` |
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
| `BYE quit` or `BYE shutdown` | 0 |
| Any other `BYE` | 1 |
| The connection closes or fails without a `BYE` | 1, with a message containing `connection closed` |
| A server line over 600 bytes | 1, with a message containing `too long` |

The client exits as soon as the session ends, **even while it is still waiting for you to type**.

## The echo client

`hubbub echo` connects (within `--timeout`), then does two things **at the same time**: it sends standard input to the server, and it writes what the server sends to standard output, byte for byte.

- At the end of standard input it half-closes, and keeps printing until the server closes: status 0.
- If the server closes **before** the end of standard input, the client exits with status 1 and a message containing `connection closed`, even while standard input is still open.
- After the end of standard input, if nothing arrives for `--timeout`, it exits with status 1 and a message containing `timed out`.

## The load tool

`hubbub load` runs `connections` echo exchanges, at most `concurrency` of them at a time. Each one:

1. connects;
2. sends `size` bytes: the alphabet `abcdefghijklmnopqrstuvwxyz`, repeated and cut to length;
3. reads `size` bytes back and compares them, **while still sending** if necessary;
4. closes.

`--timeout` is the limit for each connection's whole exchange. A connection that cannot be made, fails, closes early, sends back a different byte or runs out of time is **failed**.

At the end, one line goes to stdout:

```text
ok=100 failed=0 unfinished=0 bytes=102400 elapsed_ms=57
```

`ok` and `failed` count exchanges, `bytes` is `ok` times `size`, and `unfinished` is how many of the `connections` were neither (only after an interruption). The status is 0 if every exchange was `ok`, otherwise 1.

On **Ctrl-C** (SIGINT) the tool starts nothing new, abandons what is running, prints the line, writes `interrupted` to stderr and exits with status 1.

## Behavior

### Server

- **R1.** `--help` and `--version` work and exit with status 0.
- **R2.** Once listening, `serve` logs `listening on HOST:PORT (echo)` and `listening on HOST:PORT (chat)` to stderr, with the addresses it actually bound. A port that cannot be bound is exit status 1.
- **R3.** The echo service returns every byte unchanged and in order, and closes after the client half-closes.
- **R4.** A waiting or idle client on either service does not delay any other.
- **R5.** A new chat connection gets `HELLO hubbub 1`.
- **R6.** `PING` and `QUIT` are answered as described; unknown commands get `ERR unknown`.
- **R7.** Lines are framed as in [Framing](#framing), whether split across reads or sent several at once.
- **R8.** `JOIN` enforces the [nickname rules](#nicknames) and uniqueness, and the joined and not-joined states.
- **R9.** `WHO` lists the room, in order.
- **R10.** `SAY` reaches everyone else who has joined, and only them.
- **R11.** Joining, quitting and lost connections are announced, and a nickname is freed.
- **R12.** `MSG` reaches only its target.
- **R13.** Long lines, bad UTF-8, control characters and bad parameters are refused as in [Errors](#errors), and the session continues.
- **R14.** Everyone sees room events in the same [order](#ordering), and a line half received is not lost when an event arrives.
- **R15.** `LATER` says its text after the delay, and `CANCEL` stops it.
- **R16.** A leaver's waiting messages are cancelled.
- **R17.** `join_timeout` and `idle_timeout` are enforced, on both services where they apply.
- **R18.** A chat client that does not read is removed with `slow`, and nobody else is delayed.
- **R19.** An echo client that does not read is closed after `write_timeout`.
- **R20.** While `max_connections` connections are open, a new one is refused. A finished connection frees its place.
- **R21.** A `BYE` reaches the client even if it is still sending.
- **R22.** On Ctrl-C (SIGINT), the server stops accepting, sends `BYE shutdown` to every chat connection after what was already queued for it, closes echo connections, and exits with status 0 within 5 seconds, however many clients are not reading.
- **R23.** An error on one connection is logged and does not stop the server.
- **R24.** Connecting, joining and leaving are logged at `info` with the client's address. Text from clients is never logged raw.

### Clients

- **R25.** `echo` behaves as in [The echo client](#the-echo-client).
- **R26.** `chat` performs [Joining](#joining).
- **R27.** A bad `NICK` is a usage error, and nothing is sent.
- **R28.** A refused join exits with status 3 and the server's message on stderr.
- **R29.** Server lines are printed as in [What you see](#what-you-see), while you type or not, safe for a terminal, however they arrive.
- **R30.** Input is translated as in [What you type](#what-you-type), and the end of input quits.
- **R31.** Sessions end as in [How it ends](#how-it-ends).
- **R32.** A connection failure is reported with the address, such as `127.0.0.1:7879`. A server that does not answer within `timeout` gives a message containing `timed out`.
- **R33.** The chat client sends `PING` after `keepalive` seconds without sending anything.
- **R34.** `load` behaves as in [The load tool](#the-load-tool), with at most `concurrency` connections open.
- **R35.** Ctrl-C during `load` stops it, with the summary.

### All commands

- **R36.** Settings follow the precedence and validation in [Configuration](#configuration).

## Limits and timeouts

| Limit | Value |
|---|---|
| Client line, including ending | 512 bytes |
| Server line, including CRLF | 600 bytes |
| Nickname | 16 characters |
| Waiting `LATER` messages per connection | 8 |
| Open connections, both services together | `max_connections`, default 256 |
| Output queue per chat connection | `queue`, default 256 lines |
| Time to join | `join_timeout`, default 30 s |
| Silence before removal | `idle_timeout`, default 600 s |
| Each write by the server | `write_timeout`, default 10 s |
| Draining after `BYE` | 2 s |
| Waiting for connections to finish on shutdown | under 5 s |
| Client: connecting, joining, one load exchange | `timeout`, default 10 s |
| Client: keepalive | `keepalive`, default 60 s |

## Errors and exit codes

| Status | Meaning | Examples |
|---|---|---|
| 0 | Success | you quit, the server shut down, every load exchange passed |
| 1 | Something went wrong with the network or the server | cannot connect or bind, timeout, connection lost, a failed load exchange |
| 2 | Something is wrong with what you gave the program | unknown flag, bad nickname, value out of range, bad configuration |
| 3 | The chat server would not let you in | nickname taken, server full |

Error messages go to stderr, say what was being attempted, and never include a Rust panic.

## Acceptance criteria

- `cargo run -p draugr-harness -- 50 --bin <path to hubbub>` passes every stage.
- Two `hubbub chat` sessions and one `nc` session can talk to each other through `hubbub serve`.
- `hubbub load --connections 1000 --concurrency 200` against your own server reports no failures.
- Unit tests cover line framing (fed one byte at a time, over-long lines, and a read that is cancelled and resumed), command parsing, nickname rules, input translation and output formatting.
- Integration tests start the server on loopback ports chosen by the system, join several clients, and check that all see the same order. At least one test of a timeout runs on tokio's paused clock.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
- No `unwrap`, `expect` or panic is reachable from input or I/O.
