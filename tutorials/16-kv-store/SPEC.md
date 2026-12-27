# 16. Key-value store: specification

## Scope

You build one program, `stash`: a server that keeps keys and values in memory for many clients at once, and the client that talks to it. There is no RFC: it speaks **STASH/1**, a protocol defined entirely on this page.

**Implemented:** storing, reading and deleting values; adding only if absent; counting and appending in place; renaming; checking several keys at once; listing keys; limits on sizes, keys, connections and time; a configuration file and a clean shutdown.

**Left out:** saving to disk (a restart forgets everything), expiry times, eviction (a full store refuses new keys), compare-and-swap, transactions of your own choosing, authentication and encryption. Persistence, expiry and eviction come in tutorials 36 and 37. Anyone who can connect can read and change everything, so keep the server on `127.0.0.1`.

The protocol, the command line and the limits are this tutorial's own rules.

## Command line

```text
stash serve   [--host <HOST>] [--port <PORT>] [--max-keys <N>] [--max-value <BYTES>]
              [--max-connections <N>] [--timeout <SECS>] [--idle-timeout <SECS>] [--config <FILE>]

stash ping
stash get <KEY>
stash set <KEY> <VALUE>
stash add <KEY> <VALUE>
stash del <KEY>
stash incr <KEY> [DELTA]
stash append <KEY> <VALUE>
stash rename <OLD> <NEW>
stash exists <KEY>...
stash keys [PREFIX]
stash size
stash shell
stash --help | --version
```

Every client command also takes `[--host <HOST>] [--port <PORT>] [--timeout <SECS>] [--config <FILE>]`.

| Flag | Used by | Environment variable | Default | Allowed |
|---|---|---|---|---|
| `--host` | all | `STASH_HOST` | `127.0.0.1` | IP address or host name |
| `--port` | all | `STASH_PORT` | `7700` | 1 to 65535; `serve` also allows 0, which lets the system choose |
| `--timeout` | all | `STASH_TIMEOUT` | `10` | seconds, 1 to 3600 |
| `--idle-timeout` | `serve` | `STASH_IDLE_TIMEOUT` | `300` | seconds, 1 to 86400 |
| `--max-keys` | `serve` | `STASH_MAX_KEYS` | `100000` | 1 to 10000000 |
| `--max-value` | `serve` | `STASH_MAX_VALUE` | `4096` | bytes, 1 to 1048576 |
| `--max-connections` | `serve` | `STASH_MAX_CONNECTIONS` | `64` | 1 to 1024 |
| `--config` | all | `STASH_CONFIG` | none | path to a TOML file |

A `VALUE` or `DELTA` may begin with `-`: `stash incr hits -5` subtracts.

### Client output

Data goes to standard output, each line ending in `\n`. Logs and error messages go to standard error. `RUST_LOG` controls logging; without it, the level is `info` for `serve` and `warn` for the client commands.

| Command | Standard output on success |
|---|---|
| `ping` | `PONG` |
| `get` | the value, byte for byte, then `\n` |
| `set`, `add`, `del`, `rename` | nothing |
| `incr` | the new number |
| `append` | the new length in bytes |
| `exists` | how many of the given keys exist (also when that is `0`) |
| `keys` | one key per line, sorted |
| `size` | the number of keys |
| `shell` | every reply line as the server sent it |

## Configuration

`--config` (or `STASH_CONFIG`) names a TOML file. No file is read unless one is named. A named file that cannot be read is an error.

```toml
# stash.toml
[server]
host = "127.0.0.1"
port = 7700
max_keys = 100000
max_value = 4096
max_connections = 64
timeout = 10
idle_timeout = 300

[client]
host = "127.0.0.1"
port = 7700
timeout = 10
```

`serve` uses `[server]`; the other commands use `[client]`. Both tables and every key are optional. An unknown table or key, a value of the wrong type, or a value outside the allowed range is an error.

For each setting, the first of these that is present wins: **flag, environment variable, configuration file, default**.

## Protocol

### Overview

There are two roles. The **server** holds the store and listens on TCP, by default on port 7700. STASH has no registered port. The **client** connects and **speaks first**.

The client sends one **command** per line. The server answers each with one **reply**, in the order the commands arrived. The connection stays open for the next command until the client sends `QUIT` or closes, or the server has a reason to close it. A client may send many commands without waiting for replies (**pipelining**).

All connections share **one store**. A change made through one is seen by every other.

### Message format

```abnf
command   = name *( SP argument ) eol      ; see each command
reply     = 1*( reply-line CRLF )          ; one line, except for KEYS
eol       = CRLF / LF

name      = 1*ALPHA                        ; any case: get, GET and Get are the same
key       = 1*256VCHAR                     ; visible ASCII, bytes 0x21 to 0x7E
value     = *OCTET                         ; any byte except NUL, CR and LF
number    = ["-"] 1*DIGIT                  ; fits in a signed 64-bit integer
```

- Words are separated by **exactly one space**. Two spaces in a row, or a space at the end, make an empty word, which is an error.
- **A value is the rest of the line** after the single space that follows the key. It may hold spaces, begin with one, or be empty (`SET k ` with a space at the end). It is bytes, not text: it need not be UTF-8, and the server never changes it.
- A **key is case-sensitive**: `Name` and `name` are two keys.

### Framing

A line ends at LF. A CR just before that LF belongs to the line ending, so `\n` alone is accepted, which is convenient with `nc`. A CR anywhere else is part of the line, and no argument may hold one. The server's replies always end in CRLF.

A line, **including its ending**, is at most the larger of **8192** and **`max_value` + 512** bytes. As soon as that many bytes have arrived without an LF, the server replies `ERR line too long` and closes.

A line may arrive in any number of reads, and one read may hold several lines, or the end of one and the start of the next. A client that closes in the middle of a line gets no reply to it, and the half line has no effect.

Nothing is escaped. The framing works because a value cannot hold CR or LF.

### Commands and replies

`<n>` below is a decimal number. Each reply line shown is followed by CRLF.

| Command | Effect | Replies |
|---|---|---|
| `PING` | none | `PONG` |
| `GET key` | read | `VALUE <value>`, `NOT_FOUND` |
| `SET key value` | store, replacing any old value | `OK`, `ERR value too long`, `ERR store full` |
| `ADD key value` | store only if the key is absent | `OK`, `EXISTS`, `ERR value too long`, `ERR store full` |
| `DEL key` | remove | `OK`, `NOT_FOUND` |
| `INCR key [delta]` | add `delta` (default 1) to a number | `VALUE <n>`, `ERR not an integer`, `ERR overflow`, `ERR store full`, `ERR value too long` |
| `APPEND key value` | add bytes to the end of a value | `LENGTH <n>`, `ERR value too long`, `ERR store full` |
| `RENAME old new` | move a value to another key | `OK`, `NOT_FOUND` |
| `EXISTS key [key ...]` | how many of 1 to 16 keys exist | `COUNT <n>` |
| `SIZE` | the number of keys | `COUNT <n>` |
| `KEYS [prefix]` | list keys | `KEY <key>` lines, then `END` |
| `QUIT` | close | `BYE`, then the server closes |

**`ADD`** answers `EXISTS` for a present key even when the store is full.

**`INCR`** treats a missing key as `0`. The stored value must be a `number` as in the grammar: no `+`, no spaces. The result is stored in canonical decimal form (`007` plus 1 is stored as `8`). If the result does not fit in a signed 64-bit integer, the answer is `ERR overflow`; if its text is longer than `max_value`, `ERR value too long`. A failed `INCR` changes nothing. `delta` follows the same grammar, and anything else is `ERR not an integer`.

**`APPEND`** treats a missing key as an empty value. If the result would be longer than `max_value`, nothing changes. `LENGTH` counts bytes.

**`RENAME`** removes `old` and stores its value at `new`, replacing what was there. If `old` is missing, nothing changes and the answer is `NOT_FOUND`. Renaming a key to itself is `OK` if it exists. It never fails for a full store.

**`EXISTS`** counts each argument, so naming one present key twice gives `2`.

**`KEYS`** lists, in ascending byte order, every key that starts with `prefix` (all keys without one). The prefix follows the rules of a key. With no match, the reply is just `END`.

**A full store** holds `max_keys` keys. A command that would create another is answered `ERR store full`. Commands on existing keys work as usual.

### Errors

| Reply | Cause | Connection |
|---|---|---|
| `ERR unknown command` | the first word is not a command, or the line is empty | stays open |
| `ERR wrong arguments` | too few or too many words, or an empty word | stays open |
| `ERR bad key` | a key or prefix that is not a valid `key` | stays open |
| `ERR bad value` | a value holding NUL or CR | stays open |
| `ERR value too long` | a value, or the result of a change, over `max_value` | stays open |
| `ERR not an integer` | a delta, or a stored value given to `INCR`, is not a `number` | stays open |
| `ERR overflow` | `INCR` left the 64-bit range | stays open |
| `ERR store full` | no room for a new key | stays open |
| `ERR line too long` | see [Framing](#framing) | closed |
| `ERR timeout` | a line did not arrive in time | closed |
| `ERR busy` | too many connections; sent at once, before any command | closed |

A command that is answered with an error changes nothing.

When several things are wrong with one line, the **first** of these decides:

1. the command name (`ERR unknown command`);
2. the number and shape of the words (`ERR wrong arguments`);
3. every key, from left to right (`ERR bad key`);
4. the value: `ERR bad value`, then `ERR value too long`; or the delta: `ERR not an integer`;
5. the store: `NOT_FOUND`, `EXISTS`, `ERR store full`, `ERR not an integer`, `ERR overflow`, `ERR value too long`.

### Consistency

Each command is **atomic**: it happens completely, at one instant, and no other client ever sees it half done. In particular:

- Two clients that each send `INCR` 1000 times raise the number by exactly 2000.
- `ADD` of one key by many clients succeeds for exactly one of them.
- During a `RENAME`, `EXISTS old new` never sees neither key, or both.
- `EXISTS` and `KEYS` answer from a single instant of the store.

Commands on **one** connection take effect in the order sent. Commands on different connections have no order except the one the server picks.

A client that is slow to send its commands, or to read its replies, **must not delay other clients**.

### States

| State | Event | Action | Next state |
|---|---|---|---|
| Accepted, over the connection limit | (at once) | Send `ERR busy` | Closed |
| Idle | a byte arrives | Start the line deadline | Reading |
| Idle | `idle_timeout` passes, EOF, or shutdown | Close without sending | Closed |
| Reading | line complete | Run the command, send the reply | Idle, or Draining after `QUIT` |
| Reading | line too long | Send `ERR line too long` | Draining |
| Reading | line deadline passes | Send `ERR timeout` | Draining |
| Reading | EOF or shutdown | Close without sending | Closed |
| Draining | EOF, error, or 2 seconds | Close | Closed |

**Draining** means: shut down the sending side, then read and discard what arrives. Closing a socket with unread bytes in it makes the system send a reset, which can destroy the last reply before the client reads it.

### Timing

- A connection with **nothing** of its next line for `idle_timeout` seconds is closed silently.
- From the first byte of a line, the whole line must arrive within `timeout` seconds, however steadily the bytes trickle in. A pipelined line whose first bytes are already waiting is counted from when the server starts on it.
- Each write of a reply times out after `timeout` seconds, and the connection is closed.
- There are no keepalives and no retransmissions: TCP delivers in order or fails.

### Example session

`C:` is sent by the client, `S:` by the server. Invisible bytes are written out. The store starts empty.

```text
(client connects)
C: PING\r\n
S: PONG\r\n
C: SET greeting hello world\r\n
S: OK\r\n
C: GET greeting\r\n
S: VALUE hello world\r\n
C: ADD greeting bye\r\n
S: EXISTS\r\n
C: APPEND greeting !\r\n
S: LENGTH 12\r\n
C: INCR hits\r\n
S: VALUE 1\r\n
C: INCR hits 10\r\n
S: VALUE 11\r\n
C: INCR greeting\r\n
S: ERR not an integer\r\n
C: RENAME hits visits\r\n
S: OK\r\n
C: EXISTS hits visits greeting\r\n
S: COUNT 2\r\n
C: SIZE\r\n
S: COUNT 2\r\n
C: KEYS\r\n
S: KEY greeting\r\n
S: KEY visits\r\n
S: END\r\n
C: DEL greeting\r\n
S: OK\r\n
C: GET greeting\r\n
S: NOT_FOUND\r\n
C: QUIT\r\n
S: BYE\r\n
(server closes)
```

### Error and edge-case examples

The connection stays open unless stated otherwise. The requests below are sent in order, to a store that starts with two keys: `n` holds `9223372036854775807` and `w` holds `word`.

```text
C: FETCH k\r\n                 S: ERR unknown command\r\n
C: \r\n                        S: ERR unknown command\r\n
C: GET\r\n                     S: ERR wrong arguments\r\n
C: GET a b\r\n                 S: ERR wrong arguments\r\n
C: GET  a\r\n                  S: ERR wrong arguments\r\n     (two spaces)
C: SET k\r\n                   S: ERR wrong arguments\r\n     (no value)
C: SET k \r\n                  S: OK\r\n                      (empty value)
C: GET k\r\n                   S: VALUE \r\n                  (one space, then nothing)
C: SET k  two\r\n              S: OK\r\n                      (value begins with a space)
C: GET k\r\n                   S: VALUE  two\r\n
C: GET a\tb\r\n                S: ERR bad key\r\n
C: SET k a\rb\r\n              S: ERR bad value\r\n
C: SET k a\x00b\r\n            S: ERR bad value\r\n
C: INCR w\r\n                  S: ERR not an integer\r\n
C: INCR n\r\n                  S: ERR overflow\r\n
C: INCR n +1\r\n               S: ERR not an integer\r\n
C: DEL nothing\r\n             S: NOT_FOUND\r\n
C: RENAME nothing w\r\n        S: NOT_FOUND\r\n               (w keeps its value)
C: KEYS zz\r\n                 S: END\r\n
```

With `--max-value 4`, `SET k 12345` is `ERR value too long`. With `--max-keys 2` and a store that holds just `n` and `w`, `SET new 1` is `ERR store full` and `SET w again` is `OK`.

**Oversized line** (closed):

```text
C: SET k aaaa…   (8192 bytes and no LF)
S: ERR line too long\r\n
(server closes)
```

**Truncated.** The client sends `SET k hal` and closes: nothing is stored and nothing is sent. The client sends `SET k hal` and goes silent: `ERR timeout` after `timeout` seconds, then the server closes.

**Split delivery.** This is one command:

```text
C: SE
   (pause)
C: T k hello\r
   (pause)
C: \n
S: OK\r\n
```

**Pipelining.** Several commands in one write get their replies in order:

```text
C: SET a 1\r\nINCR a\r\nGET a\r\n
S: OK\r\nVALUE 2\r\nVALUE 2\r\n
```

**The server is full:** the client receives `ERR busy\r\n` and then end of stream.

## The client

A client command opens one connection, sends one protocol command, reads the reply, prints what the [output table](#client-output) says, and closes.

**Arguments are checked before connecting.** A key or prefix that is not a valid `key`, a value holding NUL, CR or LF, or a delta that is not a `number` is an error with exit status 2, and nothing is sent. Without this check, an argument holding a line break would smuggle a second command to the server.

`exists` takes 1 to 16 keys.

`shell` reads standard input line by line. For each line that is not empty it sends the line, ending in CRLF, then reads the whole reply (all lines through `END` for a `KEYS` listing) and prints it, before reading the next line. It stops, with status 0, after a `BYE` reply or at the end of input. An `ERR` reply is printed like any other and does not stop it.

The client applies `--timeout` to connecting and to each read and write. It accepts reply lines of up to 1049088 bytes (1 MiB + 512); a longer one is a failure.

## Behavior

### Starting and stopping

- **R1.** `--help` and `--version` work and exit with status 0.
- **R2.** Once listening, `stash serve` logs `listening on HOST:PORT` with the address it bound.
- **R3.** Settings follow the precedence and validation in [Configuration](#configuration) and [Command line](#command-line).
- **R4.** On Ctrl-C (SIGINT), the server stops accepting, closes every connection and exits with status 0, within `timeout` seconds at the latest.

### Protocol

- **R5.** Lines are framed as in [Framing](#framing), however they are split or joined.
- **R6.** `PING` and `QUIT` are answered as described. Command names are accepted in any case.
- **R7.** Errors are reported as in [Errors](#errors), in the stated order, and change nothing.
- **R8.** `GET`, `SET` and `DEL` behave as described, with values kept byte for byte.
- **R9.** `ADD`, `APPEND` and `INCR` behave as described.
- **R10.** `RENAME`, `EXISTS`, `SIZE` and `KEYS` behave as described.

### Sharing

- **R11.** All connections share one store, which lasts as long as the server.
- **R12.** Every command is atomic, as in [Consistency](#consistency).
- **R13.** A slow or idle client, on either sending or receiving, does not delay others.
- **R14.** Commands that only read the store can run at the same time as each other.

### Limits

- **R15.** `max_value`, `max_keys` and the line limit are enforced.
- **R16.** While `max_connections` connections are open, a new one gets `ERR busy`. A finished connection frees its place.
- **R17.** Idle connections are closed and slow lines get `ERR timeout`, as in [Timing](#timing).
- **R18.** An error on one connection is logged and does not stop the server. Values are never logged at `info` or above.

### Client

- **R19.** Each client command sends its command and prints the result as described.
- **R20.** The client refuses arguments that the protocol cannot carry.
- **R21.** `stash shell` behaves as described in [The client](#the-client).

## Limits and timeouts

| Limit | Value |
|---|---|
| Key | 256 bytes |
| Value | `max_value`, default 4096 bytes |
| Line | the larger of 8192 and `max_value` + 512 bytes |
| Keys in the store | `max_keys`, default 100000 |
| Keys in one `EXISTS` | 16 |
| Open connections | `max_connections`, default 64 |
| Idle connection | `idle_timeout`, default 300 s |
| Whole line; each write | `timeout`, default 10 s |
| Draining before close | 2 s |

The store holds at most `max_keys` times (`max_value` + 256) bytes of data: about 415 MiB with the defaults.

## Errors and exit codes

| Status | Meaning | Examples |
|---|---|---|
| 0 | Success | the command worked; the server stopped on Ctrl-C |
| 1 | The answer is "no" | `get`, `del` or `rename` found no key (`not found`); `add` found one (`already exists`) |
| 2 | Something is wrong with what you gave the program | unknown flag, bad key, value out of range, bad configuration |
| 3 | The operation failed | cannot bind or connect, timeout, connection lost, the server replied `ERR` |

For status 1, standard error says `not found` or `already exists`. When the server replies `ERR <text>` to a client command, standard error includes `<text>`. Error messages say what was being attempted and never include a Rust panic.

## Acceptance criteria

- `cargo run -p draugr-harness -- 16 --bin <path to stash>` passes every stage.
- With the server running, four shells that each increment one key 10000 times leave it at exactly 40000.
- `nc 127.0.0.1 7700` can use every command by hand.
- Unit tests cover command parsing (every error and its order) and every store operation, with no sockets involved.
- Integration tests start the server on a loopback port chosen by the system, and use several connections at once.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
- No `unwrap`, `expect` or panic is reachable from input or I/O.
