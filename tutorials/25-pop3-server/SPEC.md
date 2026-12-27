# 25. POP3 server: specification

## Scope

You build one program, `maildrop`, a POP3 server that serves the mail spool written by `postbox` in [tutorial 24](https://github.com/1funct0ry/draugr/blob/main/ROADMAP.md). Clients log in, lock their mailbox, list and read messages, mark messages for deletion, and commit those deletions when they quit. It interoperates with `popr` from [tutorial 22](https://github.com/1funct0ry/draugr/blob/main/ROADMAP.md) as well as standard clients such as `curl` and Python's `poplib`.

| Document | Defines |
|---|---|
| [RFC 1939](https://www.rfc-editor.org/rfc/rfc1939) | POP3: states, greeting, commands, multi-line framing, maildrop locking, `UPDATE`, `APOP`, `TOP`, `UIDL`, message format |
| [RFC 2449](https://www.rfc-editor.org/rfc/rfc2449) | Section 4 (255-octet command line limit) and section 8.1.2 (the `[IN-USE]` response code) |
| [RFC 1321](https://www.rfc-editor.org/rfc/rfc1321) | MD5, used for `APOP` and `UIDL` |
| [RFC 5322](https://www.rfc-editor.org/rfc/rfc5322) | Message header and body layout (updates RFC 822) |
| [RFC 8314](https://www.rfc-editor.org/rfc/rfc8314) | Explains why cleartext mail access is obsolete in production |

**Implemented:** greeting with a unique `APOP` timestamp; `USER`, `PASS`, `APOP`; `STAT`, `LIST`, `RETR`, `DELE`, `NOOP`, `RSET`, `QUIT`; optional commands `TOP` and `UIDL`; `[IN-USE]` when a maildrop is locked; exclusive maildrop locking across threads and processes; snapshot isolation from concurrent SMTP delivery; bounded lines, connection limits, timeouts, and graceful shutdown.

**Left out:**

- **TLS.** `std` has none. That means no port 995 and no `STLS` ([RFC 2595](https://www.rfc-editor.org/rfc/rfc2595)). Passwords and mail travel in clear text, so bind to `127.0.0.1` and never expose `maildrop` to the Internet or use real passwords.
- **`CAPA` and other RFC 2449 capabilities.** `maildrop` adopts only the 255-byte command limit and the `[IN-USE]` response code. Unknown commands such as `CAPA`, `STLS`, and `AUTH` are answered with `-ERR unknown command`.
- **`AUTH` (SASL)** ([RFC 5034](https://www.rfc-editor.org/rfc/rfc5034)).
- **Shared-secret hashing at rest.** Because `APOP` computes `MD5(timestamp + password)`, the server must possess the plaintext password (RFC 1939 [section 7](https://www.rfc-editor.org/rfc/rfc1939#section-7)). This is one of the reasons modern deployments use TLS with salted slow password hashes instead.
- **Interpreting mail.** Headers, MIME, and character sets are not parsed beyond finding the header/body separator for `TOP`.

Where this specification is stricter than RFC 1939 requires, it is marked *(our choice)*.

## Command line

```text
maildrop serve [--host <HOST>] [--port <PORT>] [--hostname <NAME>]
               [--domain <DOMAIN>] [--spool <DIR>] [--users <FILE>]
               [--max-clients <N>] [--timeout <SECS>] [--config <FILE>]
maildrop --help | --version
```

| Command | Effect |
|---|---|
| `serve` | Serve mailboxes from the spool until Ctrl-C |

| Flag | Environment variable | Default | Allowed |
|---|---|---|---|
| `--host` | `MAILDROP_HOST` | `127.0.0.1` | IP address or host name |
| `--port` | `MAILDROP_PORT` | `1110` | 0 to 65535, where 0 lets the system choose |
| `--hostname` | `MAILDROP_HOSTNAME` | `localhost` | 1 to 255 bytes of ASCII letters, digits, `.`, `-`, `_` *(our choice)* |
| `--domain` | `MAILDROP_DOMAIN` | none | valid domain name; appended to login names without `@` |
| `--spool` | `MAILDROP_SPOOL` | `spool` | an existing directory |
| `--users` | `MAILDROP_USERS` | `users.txt` | a readable [users file](#users-file) |
| `--max-clients` | `MAILDROP_MAX_CLIENTS` | `64` | 1 to 1024 |
| `--timeout` | `MAILDROP_TIMEOUT` | `600` | 1 to 3600 seconds |
| `--config` | `MAILDROP_CONFIG` | none | a TOML configuration file |

There is no flag that accepts a password, because other users on the machine can read process command lines.

`serve` writes nothing to standard output. Diagnostics and errors go to standard error. `RUST_LOG` controls logging; when unset, the default level is `info`.

## Configuration

`--config` (or `MAILDROP_CONFIG`) names a TOML file. No file is read unless one is named. A named file that cannot be read or parsed is an error.

```toml
# maildrop.toml
host = "127.0.0.1"
port = 1110
hostname = "mail.example.com"
domain = "example.com"
spool = "spool"
users = "users.txt"
max_clients = 64
timeout = 600
```

Every key is optional. An unknown key, a value of the wrong type, or a value outside the allowed range is a usage error (exit status 2).

For each setting, the first source present wins: **flag, environment variable, configuration file, default**. Relative `spool` and `users` paths are resolved relative to the current working directory.

### Users file

`users.txt` is a UTF-8 text file with one account per line (LF or CRLF line endings):

- Blank lines (spaces and tabs only) and lines whose first non-blank character is `#` are ignored.
- Every other line has the form `<mailbox>:<password>`, split on the **first** colon so passwords may contain colons.
- `<mailbox>` is turned to lower case and validated as either `<local>` or `<local>@<domain>`:
  - `<local>`: 1 to 64 bytes of `a`-`z`, `0`-`9`, `.`, `_`, `+`, `-`; must not start or end with `.`, and must not contain `..` (matching `postbox` in tutorial 24).
  - `<domain>` (when present): 1 to 255 bytes of dot-separated labels, each starting and ending with a letter or digit and containing only letters, digits, and `-`.
- Duplicate mailbox names (after lower-casing) are an error.
- `<password>`: 1 to 248 bytes, each printable ASCII (`0x20` to `0x7E`), matching `popr` in tutorial 22. Leading and trailing spaces belong to the password.
- On Unix, if the file is readable or writable by group or others (`mode & 0o077 != 0`), log a warning on stderr and continue.
- Never print or log a password.

```text
# accounts for postbox spool
alice@example.com:secret
bob@example.com:pass:with colons 
```

## Protocol

### Overview

The **server** holds one or more **maildrops** (user mailboxes) and listens on TCP. The standard POP3 port is **110**, which requires elevated privileges on most systems, so `maildrop` defaults to **1110**.

The **server speaks first** with a single-line greeting. From then on, the client sends a command line and the server answers with one response, in strict lockstep (pipelining of commands is not required, though bytes already read into the server's buffer must never be discarded).

A session moves through three states (RFC 1939 [section 3](https://www.rfc-editor.org/rfc/rfc1939#section-3)):

1. **AUTHORIZATION**: the client authenticates.
2. **TRANSACTION**: the server has locked the maildrop and taken a snapshot of its messages. The client inspects, reads, and marks messages for deletion.
3. **UPDATE**: entered only when the client sends `QUIT` in `TRANSACTION`. The server deletes the marked message files, releases the lock, and closes the connection.

**Nothing is deleted except in `UPDATE`.** If the client disconnects, sends an EOF, times out, or the server receives Ctrl-C before `QUIT`, every marked message remains on disk (RFC 1939 [section 6](https://www.rfc-editor.org/rfc/rfc1939#section-6)).

### Message format

```abnf
command       = keyword [ SP argument ] CRLF
keyword       = 3*4ALPHA
greeting      = "+OK " text " <" msg-id ">" CRLF
single-line   = status [ SP text ] CRLF
status        = "+OK" / "-ERR"
multi-line    = single-line *data-line "." CRLF    ; only after "+OK"
data-line     = <any bytes without CRLF> CRLF      ; dot-stuffed

drop-listing  = "+OK " count " " size CRLF
scan-line     = number " " size CRLF
uid-line      = number " " unique-id CRLF
unique-id     = spool-number "." 32HEXDIG-LOWER
number        = %x31-39 *DIGIT                     ; 1 to 4294967295
count         = 1*DIGIT
size          = 1*DIGIT
```

- Command **keywords** are ASCII letters, matched case-insensitively (`quit`, `Quit`, and `QUIT` are identical).
- Response **status** tokens are always upper-case `+OK` or `-ERR`.
- Numbers in `LIST`, `UIDL`, `RETR`, `TOP`, and `DELE` must be canonical positive integers (`1` to `4294967295`, no leading zero, sign, or extra spaces). `TOP`'s line count `k` allows `0` (`0` to `4294967295`, canonical decimal).
- Message numbers count from `1` for the snapshot taken at login and never change during the session. Deleting message `1` leaves message `2` at number `2`.

### Framing

#### Command lines

Every command line ends strictly with **CRLF** (`0D 0A`). A bare LF or bare CR does **not** end a line.

- **Maximum length:** **255 bytes**, CRLF included (RFC 2449 [section 4](https://www.rfc-editor.org/rfc/rfc2449#section-4)). A longer line is drained through its terminating CRLF without buffering the excess in memory, then answered with `-ERR line too long\r\n`, and the session continues. This takes precedence over the next rule: an over-long line gets this reply whatever bytes it holds.
- **Forbidden bytes:** a command line containing a bare CR, a bare LF, or any byte outside printable ASCII (`0x20` to `0x7E`) is answered with `-ERR invalid command\r\n`. Any embedded text that resembles a command is never executed.
- **Partial and coalesced reads:** a command split across multiple TCP reads (even between CR and LF) is assembled into one command. Several commands arriving in one read are buffered and processed in order; unread bytes are never thrown away.

#### Multi-line responses

`LIST` (no argument), `UIDL` (no argument), `RETR`, and `TOP` send a `+OK` status line, zero or more data lines, and a terminating line holding only a single dot: `.\r\n`. If the command fails with `-ERR`, no data lines or terminating dot are sent.

Because a message body may contain lines beginning with `.`, the server applies **dot-stuffing** (RFC 1939 [section 3](https://www.rfc-editor.org/rfc/rfc1939#section-3)):

| Message line | Sent on the wire |
|---|---|
| `Hello\r\n` | `Hello\r\n` |
| `.one dot\r\n` | `..one dot\r\n` |
| `.\r\n` | `..\r\n` |
| (end of response) | `.\r\n` |

A line boundary inside a message occurs **only** at CRLF (and at offset 0 of the message) *(our choice, matching `popr`)*. A bare LF or bare CR inside a message is an ordinary byte and does **not** cause the following byte to be dot-stuffed.

If a non-empty message file does not end with CRLF, the server appends one CRLF before `.\r\n` so the terminator cannot merge with the last line *(our choice)*. Those 2 bytes are included in the message's reported octet size and its `UIDL` digest. An empty file (0 bytes) sends no data lines, only `.\r\n`.

### Commands and replies

Exact reply text is fixed where shown. A `-ERR` reply leaves the session in its current state unless noted otherwise.

| Command | Valid state | `+OK` reply | Multi-line |
|---|---|---|---|
| `USER <name>` | AUTHORIZATION | `+OK` | no |
| `PASS <password>` | AUTHORIZATION (after `USER`) | `+OK maildrop has <count> messages (<size> octets)` | no |
| `APOP <name> <digest>` | AUTHORIZATION | `+OK maildrop has <count> messages (<size> octets)` | no |
| `STAT` | TRANSACTION | `+OK <count> <size>` | no |
| `LIST` | TRANSACTION | `+OK <count> messages (<size> octets)` | yes |
| `LIST <n>` | TRANSACTION | `+OK <n> <size>` | no |
| `UIDL` | TRANSACTION | `+OK` | yes |
| `UIDL <n>` | TRANSACTION | `+OK <n> <uid>` | no |
| `RETR <n>` | TRANSACTION | `+OK <size> octets` | yes |
| `TOP <n> <k>` | TRANSACTION | `+OK` | yes |
| `DELE <n>` | TRANSACTION | `+OK message <n> deleted` | no |
| `NOOP` | TRANSACTION | `+OK` | no |
| `RSET` | TRANSACTION | `+OK maildrop has <count> messages (<size> octets)` | no |
| `QUIT` | AUTHORIZATION, TRANSACTION | `+OK <hostname> POP3 server signing off` | no |

| Error reply | Sent when |
|---|---|
| `-ERR unknown command` | Empty line or unrecognized keyword (including `CAPA`, `AUTH`, `STLS`) |
| `-ERR invalid command` | Bare CR/LF or non-printable byte in a command line |
| `-ERR line too long` | Command line exceeds 255 bytes including CRLF |
| `-ERR syntax error` | Wrong argument count, bad number, invalid `USER`/`PASS` length or characters, bad `APOP` digest format |
| `-ERR command not valid in this state` | Command sent in the wrong session state |
| `-ERR USER required before PASS` | `PASS` sent without an immediately preceding valid `USER` |
| `-ERR invalid credentials` | Unknown user or wrong password / `APOP` digest |
| `-ERR [IN-USE] maildrop already locked` | Credentials succeeded, but another session holds the maildrop lock |
| `-ERR no such message` | `<n>` is outside the snapshot |
| `-ERR message <n> deleted` | `<n>` is already marked deleted (`LIST`, `UIDL`, `RETR`, `TOP`) |
| `-ERR message <n> already deleted` | `<n>` is already marked deleted (`DELE`) |
| `-ERR some deleted messages not removed` | `UPDATE` failed to remove one or more marked files |
| `-ERR too many connections` | `max_clients` sessions are already open (connection closed immediately) |
| `-ERR internal error` | Unexpected I/O error reading the spool or opening the lock file |

#### Greeting

```text
S: +OK mail.example.com POP3 server ready <4821.1.1798272000@mail.example.com>\r\n
```

Every connection receives a distinct RFC 822 `msg-id` timestamp in angle brackets: `<pid>.<seq>.<unix>@<hostname>`, where `<seq>` is a monotonically increasing per-process counter starting at 1 (RFC 1939 [section 7](https://www.rfc-editor.org/rfc/rfc1939#section-7)).

#### `USER` and `PASS`

```text
C: USER alice@example.com\r\n
S: +OK\r\n
C: PASS secret\r\n
S: +OK maildrop has 2 messages (111 octets)\r\n
```

- `USER` requires one argument of 1 to 200 visible ASCII bytes (`0x21` to `0x7E`, no spaces). It always replies `+OK` for a syntactically valid name so attackers cannot probe which mailboxes exist. Sending `USER` again replaces the pending user name.
- `PASS` takes everything after the single space following `PASS`, including leading, internal, and trailing spaces. It requires 1 to 248 printable ASCII bytes (`0x20` to `0x7E`).
- Evaluating `PASS` always clears the pending `USER`, whether login succeeds or fails.
- The user name is normalized: turned to lower case, and if `--domain` is set and the name contains no `@`, `@<domain>` is appended.
- Password verification runs in **constant time**: compare the MD5 digests of the supplied and stored passwords (a dummy password when the user is absent). Digests always have the same length, so response timing does not leak existence, password length, or password bytes.
- Authentication is checked **before** acquiring the maildrop lock, so an unauthenticated caller cannot tell whether a mailbox is currently in use (RFC 2449 [section 8.1.2](https://www.rfc-editor.org/rfc/rfc2449#section-8.1.2)).

#### `APOP`

```text
C: APOP alice@example.com c4c9334bac560ecc979e58001b3e22fb\r\n
S: +OK maildrop has 1 messages (369 octets)\r\n
```

`APOP` takes exactly two space-separated arguments: `<name>` (1 to 200 visible ASCII bytes) and `<digest>` (exactly 32 **lower-case** hex digits, `0`-`9` and `a`-`f`). It clears any pending `USER`.

The server computes the MD5 digest of this connection's greeting timestamp (including `<` and `>`) concatenated directly with the user's password (RFC 1939 [section 7](https://www.rfc-editor.org/rfc/rfc1939#section-7)). Using the RFC 1939 example timestamp `<1896.697170952@dbc.mtview.ca.us>` and password `tanstaaf`:

```text
input:  <1896.697170952@dbc.mtview.ca.us>tanstaaf
digest: c4c9334bac560ecc979e58001b3e22fb
```

Upper-case hex digests are rejected with `-ERR syntax error`. Comparison is constant-time. On success, locking and snapshot work identically to `PASS`.

#### `STAT`

```text
C: STAT\r\n
S: +OK 2 111\r\n
```

Counts only messages in the snapshot that are **not** marked deleted. Takes no arguments.

#### `LIST`

```text
C: LIST\r\n
S: +OK 2 messages (111 octets)\r\n
S: 1 52\r\n
S: 2 59\r\n
S: .\r\n
C: LIST 2\r\n
S: +OK 2 59\r\n
C: LIST 9\r\n
S: -ERR no such message\r\n
```

Messages marked deleted are omitted from `LIST` and answered with `-ERR message <n> deleted` when requested individually. An empty maildrop answers `+OK 0 messages (0 octets)\r\n.\r\n`.

#### `UIDL`

```text
C: UIDL\r\n
S: +OK\r\n
S: 1 1.69d9c7c94cc304411da213648486d97b\r\n
S: 2 2.d590ff5e5acd0caa6e232d593935fff3\r\n
S: .\r\n
C: UIDL 2\r\n
S: +OK 2 2.d590ff5e5acd0caa6e232d593935fff3\r\n
```

Each unique-id has the form `<spool-number>.<md5-hex>`, where `<spool-number>` is the numeric stem of `<number>.eml` and `<md5-hex>` is the 32-character lower-case MD5 digest of the served message bytes (including any appended trailing CRLF). It is always 34 to 53 printable ASCII bytes (within RFC 1939's 70-byte limit):

- Persistent across sessions while the file stays unchanged.
- Distinct even for two identical messages stored at `1.eml` and `2.eml`.
- Changed if a mailbox is emptied and `postbox` later reuses `1.eml` for a different message.

The digest is computed by streaming the file in bounded chunks, never loading the whole message into memory.

#### `RETR`

```text
C: RETR 2\r\n
S: +OK 59 octets\r\n
S: From: bob@example.org\r\n
S: Subject: dots\r\n
S: \r\n
S: ..first\r\n
S: ..\r\n
S: second\r\n
S: .\r\n
```

Streams the message line by line with dot-stuffing. The octet count in `+OK <size> octets` is the message size **without** stuffed dots. Memory use must stay bounded regardless of message size.

#### `TOP`

```text
C: TOP 2 1\r\n
S: +OK\r\n
S: From: bob@example.org\r\n
S: Subject: dots\r\n
S: \r\n
S: ..first\r\n
S: .\r\n
```

Sends every header line up to and including the first empty line (`\r\n`), then up to `k` body lines, each dot-stuffed.

- `k = 0`: sends only the header and the empty separator line.
- `k` greater than the body length: sends the entire message.
- Message with no empty line (header only): sends all lines and terminates with `.\r\n`.
- Empty message (0 bytes): sends `+OK\r\n.\r\n`.

#### `DELE`, `NOOP`, `RSET`

```text
C: DELE 1\r\n
S: +OK message 1 deleted\r\n
C: DELE 1\r\n
S: -ERR message 1 already deleted\r\n
C: NOOP\r\n
S: +OK\r\n
C: RSET\r\n
S: +OK maildrop has 2 messages (111 octets)\r\n
```

`DELE` only marks the message in memory. `RSET` clears every deletion mark and reports the restored count and total size.

#### `QUIT`

```text
C: QUIT\r\n
S: +OK mail.example.com POP3 server signing off\r\n
```

In `AUTHORIZATION`, `QUIT` replies `+OK` and closes. In `TRANSACTION`, `QUIT` enters `UPDATE`, attempts to delete each marked file in the snapshot, releases the lock, replies `+OK` (or `-ERR some deleted messages not removed` if any removal fails), and closes. Releasing before replying means a client that has read the reply can log in again at once.

### States

| State | Reached by | `USER` | `PASS` | `APOP` | `STAT`/`LIST`/`UIDL`/`RETR`/`TOP`/`DELE`/`NOOP`/`RSET` | `QUIT` |
|---|---|---|---|---|---|---|
| AUTHORIZATION | connecting | stays (sets pending) | -> TRANSACTION if valid | -> TRANSACTION if valid | `-ERR` | -> closed |
| TRANSACTION | valid `PASS`/`APOP` | `-ERR` | `-ERR` | `-ERR` | stays | -> UPDATE -> closed |
| UPDATE | `QUIT` in TRANSACTION | - | - | - | - | - |

Any command rejected with `-ERR` leaves the session in its current state. Note that `PASS` always clears the pending `USER`, and `NOOP`/`RSET` are valid only in `TRANSACTION` (RFC 1939 [section 5](https://www.rfc-editor.org/rfc/rfc1939#section-5)).

### Spool layout, locking, and snapshots

`maildrop` reads the spool directory created by `postbox` in tutorial 24:

```text
spool/
  tmp/                        ignored (used by postbox)
  .locks/                     created by maildrop for cross-process locks
    alice@example.com.lock
  alice@example.com/
    1.eml
    2.eml
  bob@example.com/
    1.eml
```

- **Missing mailbox folder:** if a valid account exists in `users.txt` but `<spool>/<mailbox>/` does not exist yet, login succeeds with an empty maildrop (0 messages, 0 octets).
- **Selecting message files:** only regular files (not directories, not symlinks) whose names match `<number>.eml` with a canonical positive decimal integer (`1` to `u64::MAX`, no leading zeros) are included. All other files are ignored.
- **Ordering:** files are sorted numerically ascending (`2.eml` before `10.eml`), then assigned session numbers `1, 2, ...`.
- **Locking:** acquiring a maildrop lock requires both:
  1. inserting the normalized mailbox name into an in-process `HashSet<String>` (protects against threads in the same process, even on systems where OS locks are per-process), and
  2. acquiring an exclusive non-blocking OS file lock (`std::fs::File::try_lock`) on `<spool>/.locks/<mailbox>.lock` (protects across separate `maildrop` processes).
  Both are released by an RAII guard on `QUIT`, EOF, error, or timeout. Do **not** unlink the `.lock` file when unlocking, because removing it introduces an inode race between concurrent lockers.
  `postbox list` ignores `.locks/` because it does not match `<mailbox>@<domain>`.
- **Snapshot isolation:** because the file list is captured once at login, a new message delivered by `postbox` while a POP3 session is open does not appear in that session and is never touched when that session runs `UPDATE`.

### Timing

- `--timeout` (default 600 seconds, matching RFC 1939 [section 3](https://www.rfc-editor.org/rfc/rfc1939#section-3)'s 10-minute minimum) limits the total time allowed to complete a single command line in `AUTHORIZATION` or `TRANSACTION`, and the time allowed for each write.
- Receiving partial bytes that do not form a complete CRLF line does **not** reset the command deadline.
- When the timeout expires, the server closes the connection **silently** with no reply, does **not** enter `UPDATE`, discards all deletion marks, and releases the lock (RFC 1939 [section 3](https://www.rfc-editor.org/rfc/rfc1939#section-3)).

### Example sessions

A complete session from connect to close:

```text
S: +OK mail.example.com POP3 server ready <4821.1.1798272000@mail.example.com>\r\n
C: USER alice@example.com\r\n
S: +OK\r\n
C: PASS secret\r\n
S: +OK maildrop has 2 messages (111 octets)\r\n
C: STAT\r\n
S: +OK 2 111\r\n
C: LIST\r\n
S: +OK 2 messages (111 octets)\r\n
S: 1 52\r\n
S: 2 59\r\n
S: .\r\n
C: UIDL 1\r\n
S: +OK 1 1.69d9c7c94cc304411da213648486d97b\r\n
C: RETR 2\r\n
S: +OK 59 octets\r\n
S: From: bob@example.org\r\n
S: Subject: dots\r\n
S: \r\n
S: ..first\r\n
S: ..\r\n
S: second\r\n
S: .\r\n
C: DELE 1\r\n
S: +OK message 1 deleted\r\n
C: QUIT\r\n
S: +OK mail.example.com POP3 server signing off\r\n
(server deletes spool/alice@example.com/1.eml, releases lock, closes)
```

With a `postbox`-delivered message, `RETR` returns the `Return-Path:` and `Received:` trace fields followed by the message exactly as `postbox` stored it.

### Error and edge-case examples

**Invalid state and auth order:**

```text
S: +OK mail.example.com POP3 server ready <4821.2.1798272001@mail.example.com>\r\n
C: STAT\r\n
S: -ERR command not valid in this state\r\n
C: NOOP\r\n
S: -ERR command not valid in this state\r\n
C: PASS secret\r\n
S: -ERR USER required before PASS\r\n
C: USER nobody@example.com\r\n
S: +OK\r\n
C: PASS wrong\r\n
S: -ERR invalid credentials\r\n
C: PASS secret\r\n
S: -ERR USER required before PASS\r\n
```

**Bare LF/CR and unknown commands:**

```text
C: NOOP\nSTAT\r\n
S: -ERR invalid command\r\n
C: CAPA\r\n
S: -ERR unknown command\r\n
C: \r\n
S: -ERR unknown command\r\n
```

**Split delivery:** arriving across three reads produces one reply:

```text
C: QU
   (pause)
C: IT\r
   (pause)
C: \n
S: +OK mail.example.com POP3 server signing off\r\n
```

**Multiple commands in one read:**

```text
C: USER alice@example.com\r\nPASS secret\r\nSTAT\r\nQUIT\r\n
S: +OK\r\n
S: +OK maildrop has 1 messages (52 octets)\r\n
S: +OK 1 52\r\n
S: +OK mail.example.com POP3 server signing off\r\n
```

**Dropped connection after `DELE`:**

```text
C: DELE 1\r\n
S: +OK message 1 deleted\r\n
(client closes TCP without QUIT)
(server releases lock; 1.eml stays on disk)
```

## Behavior

- **R1.** `--help` and `--version` work and exit with status 0.
- **R2.** `serve` validates `--spool` (existing directory) and `--users` (readable valid users file), binds, and logs `listening on HOST:PORT` with the bound address. Startup failures exit with status 1.
- **R3.** Each connection is greeted with `+OK <hostname> POP3 server ready <timestamp>` with a unique timestamp per connection; `QUIT` in `AUTHORIZATION` replies `+OK <hostname> POP3 server signing off` and closes.
- **R4.** Sessions run concurrently; a slow client does not block others.
- **R5.** Commands are bounded CRLF lines (max 255 bytes including CRLF), verbs are case-insensitive, split or coalesced reads work without losing bytes, bare CR/LF are rejected without executing embedded commands, and over-long lines are drained and answered `-ERR line too long`.
- **R6.** Unknown verbs, empty lines, forbidden control bytes, and invalid argument counts or values return `-ERR` and leave session state unchanged.
- **R7.** The users file parses `<mailbox>:<password>`, ignores blank lines and `#` comments, splits on the first `:`, validates and lower-cases mailbox names (preventing path traversal), validates passwords (1 to 248 printable ASCII), rejects duplicates, warns on Unix if group/other accessible, and never logs passwords.
- **R8.** `USER` accepts any syntactically valid name and replies `+OK`; `PASS` requires a preceding `USER`, preserves spaces in passwords, clears the pending `USER`, compares in constant time, and returns `-ERR invalid credentials` on failure.
- **R9.** `--domain <DOMAIN>` appends `@<domain>` to login names that contain no `@`.
- **R10.** Account lookup is case-insensitive.
- **R11.** `APOP <name> <digest>` authenticates against lower-case hex `MD5(timestamp + password)` using constant-time comparison and rejects invalid digest syntax.
- **R12.** Exclusive maildrop locking runs **only after** authentication succeeds, rejects concurrent logins with `-ERR [IN-USE] maildrop already locked`, works across both threads and separate processes (via in-process set and `<spool>/.locks/<mailbox>.lock`), and releases on exit, EOF, error, or timeout.
- **R13.** The snapshot at login includes only regular `<number>.eml` files (no symlinks, canonical positive decimal stem) sorted numerically; a missing mailbox folder opens as an empty maildrop; files added outside the session are invisible to it.
- **R14.** `STAT` and `LIST` (both forms) report accurate undeleted counts and octet sizes (excluding stuffed dots, including an appended trailing CRLF when a non-empty file lacks one).
- **R15.** `UIDL` (both forms) returns `<spool-number>.<md5-hex>` computed by streaming the served message bytes; identical copies have distinct UIDs and reused file numbers with new content produce new UIDs.
- **R16.** `RETR <n>` streams the message with dot-stuffing only at offset 0 and after CRLF (never after bare CR or LF), ending with `.\r\n`, with unstuffed byte count matching `STAT`/`LIST`.
- **R17.** Empty messages (0 bytes) and non-empty messages lacking a trailing CRLF are framed cleanly without corrupting the terminator.
- **R18.** `TOP <n> <k>` returns the header, the empty separator line, and up to `k` body lines (`k >= 0`), dot-stuffed and CRLF-terminated.
- **R19.** `DELE <n>` marks in memory only (rejecting missing or already-deleted numbers); `NOOP` replies `+OK`; `RSET` clears all marks and reports the restored count and size.
- **R20.** Closing or losing the connection in `TRANSACTION` never enters `UPDATE` and leaves all files on disk untouched.
- **R21.** `QUIT` in `TRANSACTION` enters `UPDATE`, deletes only marked snapshot files (leaving unmarked and newly arrived files untouched), releases the lock, replies `+OK` if all removals succeeded or `-ERR some deleted messages not removed` on any failure, and closes.
- **R22.** State rules are enforced: `TRANSACTION` commands fail in `AUTHORIZATION`, and `USER`/`PASS`/`APOP` fail in `TRANSACTION`.
- **R23.** While `max_clients` sessions are open, new connections receive `-ERR too many connections` and are closed immediately; exiting a session frees its slot.
- **R24.** A connection that fails to complete a command within `timeout` seconds is closed silently without replying, without entering `UPDATE`, and releasing its lock.
- **R25.** On Ctrl-C (SIGINT), `maildrop` stops accepting new connections, closes active sessions without entering `UPDATE` (finishing any `UPDATE` already started), releases locks, and exits with status 0.
- **R26.** Configuration follows `flags > env > config > defaults`, rejecting unknown keys, wrong types, and out-of-range values with exit status 2.

## Limits and timeouts

| Limit | Value |
|---|---|
| Command line | 255 bytes including CRLF |
| Greeting and status lines | 512 bytes including CRLF |
| `USER` / `APOP` name | 1 to 200 visible ASCII bytes (`0x21` to `0x7E`) |
| Password | 1 to 248 printable ASCII bytes (`0x20` to `0x7E`) |
| `UIDL` unique-id | 34 to 53 visible ASCII bytes (RFC 1939 limit: 70) |
| Active sessions | `max_clients` (default 64, range 1 to 1024) |
| Command completion and write timeout | `timeout` (default 600 s, range 1 to 3600) |

Memory usage for `UIDL`, `RETR`, and `TOP` must stay bounded and must not scale with message size.

## Errors and exit codes

| Exit code | Meaning | Examples |
|---|---|---|
| 0 | Success | Normal exit or clean Ctrl-C shutdown |
| 1 | Runtime error | Missing spool, unreadable or invalid users file, port in use, cannot bind |
| 2 | Usage or config error | Unknown flag, bad port/timeout/max-clients, invalid TOML config |

Errors go to stderr with context explaining what failed. No input or I/O path may panic.

## Acceptance criteria

- `cargo run -p draugr-harness -- 25 --bin <path to maildrop>` passes every stage.
- Unit tests cover command parsing, users file parsing, mailbox validation, dot-stuffing (including bare CR/LF and missing trailing CRLF), `TOP` edge cases, and `APOP` digest verification.
- Integration tests over loopback cover `APOP` login, `UPDATE` deletion failure returning `-ERR`, concurrent locking, and interoperation with `postbox` spools and `popr` (or Python's `poplib` / `curl`).
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
- No `unwrap`, `expect`, or panic is reachable from input or I/O.
