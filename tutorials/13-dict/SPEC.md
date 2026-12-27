# 13. DICT: specification

## Scope

You build one program, `dictr`, that is both a DICT server and its client, following [RFC 2229](https://www.rfc-editor.org/rfc/rfc2229). DICT answers two questions about a collection of dictionaries: "what does this word mean?" and "which words look like this one?". (The name `dictr` keeps it from hiding a `dict` command you may already have.)

**Implemented:** the greeting; `DEFINE`, `MATCH`, `SHOW DB`, `SHOW STRAT`, `SHOW INFO`, `SHOW SERVER`, `CLIENT`, `STATUS`, `HELP`, `QUIT` and `OPTION MIME`; the special databases `*` and `!`; quoted command words; command pipelining; the strategies `exact`, `prefix`, `substring` and `lev`; a client for defining, matching and listing.

**Left out:**

- **Authentication** (`AUTH`, `SASLAUTH`, `SASLRESP`, RFC 2229 sections 3.11 and 3.12). These are optional. The server answers `502`.
- **`dict://` URLs** (section 5).
- **Virtual databases** other than `*` and `!` (section 3.4).
- **Unicode normalization** and language-aware word comparison.
- The **dictd** file formats. `dictr` reads dictionaries in a TOML format of its own.

RFC 2229 fixes the commands, the status codes and the framing. The command line, the dictionary files, the client's output, the configuration file, the limits, and the text after each status code (where the RFC does not require parameters) are this tutorial's own rules.

[Erratum 1753](https://www.rfc-editor.org/errata/eid1753) (verified) corrects the grammar of single-quoted strings. This specification includes the correction. The other verified errata fix typing errors.

## Command line

```text
dictr define <WORD> [-d|--database <DB>] [client flags]
dictr match <WORD> [-d|--database <DB>] [-s|--strategy <STRAT>] [client flags]
dictr show db|strat|server [client flags]
dictr show info <DB> [client flags]
dictr serve [--dicts <DIR>] [--host <HOST>] [--port <PORT>] [--info <TEXT>]
            [--timeout <SECS>] [--max-connections <N>] [--config <FILE>]
dictr check [--dicts <DIR>] [--config <FILE>]
dictr --help | --version

client flags: [--host <HOST>] [--port <PORT>] [--timeout <SECS>]
              [--max-size <BYTES>] [--config <FILE>]
```

| Command | Effect |
|---|---|
| `define` | Print the definitions of a word |
| `match` | Print the words that match |
| `show` | Print a list of databases or strategies, or information about a database or the server |
| `serve` | Answer DICT clients from a directory of dictionaries |
| `check` | Load the dictionaries, report how many there are, and exit |

### Flags

| Flag | Commands | Environment variable | Default | Allowed |
|---|---|---|---|---|
| `-d`, `--database` | `define`, `match` | none | `!` | an atom |
| `-s`, `--strategy` | `match` | none | `.` | an atom |
| `--host` | client, `serve` | `DICTR_HOST` | `127.0.0.1` | IP address or host name |
| `--port` | client, `serve` | `DICTR_PORT` | `2628` | `serve`: 0 to 65535, where 0 lets the system choose. Client: 1 to 65535 |
| `--timeout` | client | `DICTR_TIMEOUT` | `10` | seconds, 1 to 3600 |
| `--timeout` | `serve` | `DICTR_TIMEOUT` | `60` | seconds, 1 to 3600 |
| `--max-size` | client | `DICTR_MAX_SIZE` | `1048576` | bytes, 1 to 1073741824 |
| `--dicts` | `serve`, `check` | `DICTR_DICTS` | none (required) | path to a directory |
| `--info` | `serve` | `DICTR_INFO` | `dictr dictionary server` | text without control characters other than TAB and LF, each line at most 1021 characters |
| `--max-connections` | `serve` | `DICTR_MAX_CONNECTIONS` | `64` | 1 to 1024 |
| `--config` | all | `DICTR_CONFIG` | none | path to a TOML file |

`WORD`, `DB` and `STRAT` are checked before anything is sent:

- `WORD` must not be empty or hold a control character (this includes TAB, CR and LF).
- `DB` and `STRAT` must be **atoms**: not empty, with no space, control character, `"`, `'` or `\`.
- The command line that results (see [What the client sends](#what-the-client-sends)) must be at most 1024 characters, including CRLF.

Breaking any of these is a usage error. Only answers go to stdout. `serve` writes nothing to stdout. Logs and error messages go to stderr. `RUST_LOG` controls logging; without it, the level is `info` for `serve` and `warn` otherwise.

## Configuration

`--config` (or `DICTR_CONFIG`) names a TOML file. No file is read unless one is named. A named file that cannot be read is an error.

```toml
# dictr.toml
[server]
dicts = "dicts"
host = "127.0.0.1"
port = 2628
info = "dictr dictionary server"
timeout = 60
max_connections = 64

[client]
host = "127.0.0.1"
port = 2628
timeout = 10
max_size = 1048576
```

`serve` and `check` use `[server]`; `define`, `match` and `show` use `[client]`. Both tables and every key are optional. An unknown table or key, a value of the wrong type, or a value outside the allowed range is an error. A relative `dicts` path is relative to the directory you run `dictr` in.

For each setting, the first of these that is present wins: **flag, environment variable, configuration file, default**.

## Dictionaries

```text
dicts/
  animals.toml
  plants.toml
```

A **database** is a regular file in the dictionary directory whose name is `NAME.toml`, where `NAME` is 1 to 32 of `a` to `z`, `0` to `9`, `-` and `_`. `NAME` is the database name used in the protocol. (A symbolic link to a regular file counts.) Everything else in the directory is ignored; a `.toml` file whose name breaks the rule is ignored with a warning.

```toml
description = "Animals"                 # required
info = "Written for this tutorial."     # optional

[[entry]]
word = "penguin"
text = """
penguin
  A bird that swims instead of flying.
"""

[[entry]]
word = "emu"
text = "emu\n  A large bird that runs."
```

| Key | Rule |
|---|---|
| `description` | required; 1 to 200 characters; no control characters |
| `info` | optional; if absent, the description is used |
| `entry` | zero or more |
| `entry.word` | 1 to 128 characters; no control characters; no white space at either end; its [key](#word-keys) is not empty |
| `entry.text` | required; not empty |

`info` and `text` are **texts**: they are split into lines at LF, one CR at the end of a line is removed, and a final LF does not add an empty line. A line may hold TAB and any character that is not a control character, and at most 1021 characters.

An unknown key, a broken rule, a file over 4 MiB (4194304 bytes), or more than 64 databases makes loading fail, with the path of the file in the message.

Several entries may have the same word, in one database or in several.

`serve` loads every database **once, when it starts**. It does not start if the directory cannot be read or a database is invalid.

Databases are ordered by name, byte by byte. This is **database order**.

## Protocol

### Overview

There are two roles. The **server** listens on TCP port **2628**, which does not need administrator rights. The **client** connects to it.

1. The client opens a connection.
2. The **server speaks first**: a greeting with status `220`.
3. The client sends commands, one per line. The server answers each one, in order.
4. The client sends `QUIT`; the server says `221` and closes.

Unlike the protocols in earlier tutorials, one connection carries as many commands as the client likes, and every answer starts with a three-digit **status code** that says what happened and what follows.

### Message format

In [ABNF](https://www.rfc-editor.org/rfc/rfc5234):

```abnf
command   = [WSP] word *(1*WSP word) [WSP] line-end
line-end  = [CR] LF
word      = 1*( atom / dqstring / sqstring / pair )
atom      = 1*<any character except SP, HTAB, controls, DQUOTE, "'", "\">
dqstring  = DQUOTE *( <any character except DQUOTE, "\", controls> / pair ) DQUOTE
sqstring  = "'"    *( <any character except "'",    "\", controls> / pair ) "'"
pair      = "\" <any character except controls>

status    = 3DIGIT [ SP text ] CRLF
text-body = *text-line "." CRLF
text-line = *<any character except CR, LF> CRLF     ; a leading "." is doubled
```

Characters are Unicode, encoded as UTF-8. Controls are U+0000 to U+001F, U+007F to U+009F.

**Words.** A word is made of pieces written next to each other: `ab"c d"ef` is the single word `abc def`. Inside and outside quotes, `\` makes the next character ordinary: `\"` is a quote and `\\` is a backslash. `""` is an empty word. A quote with no partner, a `\` at the very end of the line, a control character (other than a TAB between words), or bytes that are not UTF-8 make the line **illegal**.

**Status lines.** The first digit tells you how it went:

| First digit | Meaning |
|---|---|
| `1` | More is coming: a text body follows |
| `2` | Done, successfully |
| `4` | Failed for now; try again later |
| `5` | Failed; the same command will fail again |

Some status lines carry **parameters**, separated by single spaces, before any free text. A parameter is an atom or a quoted string, read by the same word rules as a command.

### Framing

- **A command** ends at LF. A CR before it belongs to the line ending, so a bare LF also works. A command may arrive in any number of reads, and one read may hold many commands. **The server must not discard bytes it has not yet processed.**
- **A command may be at most 1024 characters, including the line ending.** A longer line is answered `500 line too long`, and the session continues with the next line. If **6144 bytes** arrive without an LF, the server answers `500 line too long` and closes.
- **A status line** is one line ending in CRLF.
- **A text body** follows a `1yz` status (and `151`). It is lines ending in CRLF, then a line holding only `.`. So that no line of the text looks like the end, the sender puts an extra `.` in front of **every line that starts with `.`** (*dot-stuffing*), and the receiver removes one.
- A text line is at most 1024 characters, including the extra period and CRLF.

### The greeting

As soon as it accepts a connection, the server sends:

```text
S: 220 dictr server ready <mime> <7.4821@dictr>\r\n
```

The last two items are the **capabilities** (`<mime>`: this server supports `OPTION MIME`) and the **message identifier**, `<SERIAL.PID@dictr>`, where `SERIAL` counts connections from 1 and `PID` is the server's process ID. It only has to be different for every connection; a server that offers authentication would use it there.

A server that cannot serve the connection sends one of these instead and closes:

```text
S: 420 server temporarily unavailable\r\n
```

### Word keys

Words are compared by their **key**, made from a word in these steps:

1. Keep letters and digits, in lowercase.
2. Turn every run of white space into one space.
3. Drop every other character.
4. Remove spaces at both ends.

| Word | Key |
|---|---|
| `Penguin` | `penguin` |
| `ice  cream` | `ice cream` |
| `Ice-Cream` | `icecream` |
| `C++` | `c` |
| `É` | `é` |
| `?!` | (empty) |

A query whose key is empty matches nothing.

### Commands and replies

Command words and the parameters `DB`, `DATABASES`, `STRAT`, `STRATEGIES`, `INFO`, `SERVER` and `MIME` are **not case sensitive**. Database names, strategy names, `*`, `!` and `.` are written as shown.

Checks are made in this order: is the command known (`500`), does it have the right number of parameters (`501`), is the database valid (`550`), is the strategy valid (`551`).

| Reply | Meaning |
|---|---|
| `500 unknown command` | the first word is no command, or the line is empty |
| `501 illegal parameters` | wrong number of parameters, or an illegal line |
| `502 command not implemented` | `AUTH`, `SASLAUTH` or `SASLRESP`, with any parameters |
| `503 parameter not implemented` | unknown `SHOW` or `OPTION` parameter |

An illegal line is answered `501` whatever its command.

#### `CLIENT text...`

The client names itself. One or more words; the server logs them.

```text
C: CLIENT dictr\r\n
S: 250 ok\r\n
```

`CLIENT` alone is `501`.

#### `STATUS`

```text
C: STATUS\r\n
S: 210 ok\r\n
```

#### `HELP`

The body is exactly these eleven lines:

```text
C: HELP\r\n
S: 113 help text follows\r\n
S: DEFINE database word\r\n
S: MATCH database strategy word\r\n
S: SHOW DB\r\n
S: SHOW STRAT\r\n
S: SHOW INFO database\r\n
S: SHOW SERVER\r\n
S: CLIENT text\r\n
S: STATUS\r\n
S: HELP\r\n
S: QUIT\r\n
S: OPTION MIME\r\n
S: .\r\n
S: 250 ok\r\n
```

#### `QUIT`

```text
C: QUIT\r\n
S: 221 closing connection\r\n
(server closes)
```

Commands after `QUIT` are ignored.

#### `SHOW DB` (or `SHOW DATABASES`)

One line per database, in database order: the name, a space, and the description as a quoted string. The server always uses double quotes and writes `"` as `\"` and `\` as `\\`.

```text
C: SHOW DB\r\n
S: 110 2 databases present\r\n
S: animals "Animals"\r\n
S: plants "Plants and \"trees\""\r\n
S: .\r\n
S: 250 ok\r\n
```

With no databases the only reply is `554 no databases present`.

#### `SHOW STRAT` (or `SHOW STRATEGIES`)

```text
C: SHOW STRAT\r\n
S: 111 4 strategies available\r\n
S: exact "Match words exactly"\r\n
S: prefix "Match word prefixes"\r\n
S: substring "Match anywhere in the word"\r\n
S: lev "Match words one edit away"\r\n
S: .\r\n
S: 250 ok\r\n
```

| Strategy | A headword matches when its key... |
|---|---|
| `exact` | equals the query's key |
| `prefix` | starts with the query's key |
| `substring` | contains the query's key |
| `lev` | is at most one **edit** from the query's key: one character inserted, deleted or replaced |

`.` means the server's default strategy, which is `lev`. An edit is counted in characters, not bytes. Swapping two neighbouring letters takes two edits.

#### `SHOW INFO database`

```text
C: SHOW INFO animals\r\n
S: 112 database information follows\r\n
S: Written for this tutorial.\r\n
S: .\r\n
S: 250 ok\r\n
```

An unknown database, `*` or `!` is `550 invalid database`.

#### `SHOW SERVER`

The body is the server's `info` text.

```text
C: SHOW SERVER\r\n
S: 114 server information follows\r\n
S: dictr dictionary server\r\n
S: .\r\n
S: 250 ok\r\n
```

#### `DEFINE database word`

`database` is a database name, `*` (all databases) or `!` (databases in order, stopping at the first that has the word). Exactly two parameters.

A definition is found where the headword's key equals the query's key. Definitions come in database order, then in the order of the file.

```text
C: DEFINE * penguin\r\n
S: 150 2 definitions retrieved\r\n
S: 151 "penguin" animals "Animals"\r\n
S: penguin\r\n
S:   A bird that swims instead of flying.\r\n
S: .\r\n
S: 151 "Penguin" plants "Plants and \"trees\""\r\n
S: Penguin\r\n
S: ..is also a variety of fig.\r\n
S: .\r\n
S: 250 ok\r\n
```

The `151` parameters are the headword **as stored** (quoted), the database name, and its description (quoted). The last line of the second definition is `.is also a variety of fig.` in the file.

```text
C: DEFINE ! dodo\r\n
S: 552 no match\r\n

C: DEFINE minerals penguin\r\n
S: 550 invalid database\r\n
```

#### `MATCH database strategy word`

Exactly three parameters. One line per match: the database name and the headword as a quoted string. A headword spelled the same way twice in one database is listed once. Matches come in database order, then in the order of the file. `*` and `!` work as for `DEFINE`.

```text
C: MATCH * prefix pen\r\n
S: 152 2 matches found\r\n
S: animals "penguin"\r\n
S: plants "Penguin"\r\n
S: .\r\n
S: 250 ok\r\n

C: MATCH * soundex pen\r\n
S: 551 invalid strategy\r\n

C: MATCH ! exact dodo\r\n
S: 552 no match\r\n
```

#### `OPTION MIME`

```text
C: OPTION MIME\r\n
S: 250 ok\r\n
```

From now on, on this connection, **every text body** (`110`, `111`, `112`, `113`, `114`, `151`, `152`) begins with a MIME header. `dictr` sends an empty header, which means UTF-8 plain text, so the body simply starts with one empty line:

```text
C: SHOW SERVER\r\n
S: 114 server information follows\r\n
S: \r\n
S: dictr dictionary server\r\n
S: .\r\n
S: 250 ok\r\n
```

`OPTION` with no parameter is `501`; `OPTION COMPRESS` is `503`.

### States

| State | Event | Action | Next state |
|---|---|---|---|
| Accepted, at the connection limit | (immediately) | Send `420`, close | Closed |
| Accepted | (immediately) | Send `220` | Ready |
| Ready | A command other than `QUIT` | Reply | Ready |
| Ready | `OPTION MIME` | `250` | Ready, with MIME on |
| Ready | `QUIT` | `221` | Draining |
| Ready | 6144 bytes without LF | `500 line too long` | Draining |
| Ready | `timeout` seconds pass without a complete line | Close without a reply | Closed |
| Ready | EOF | Discard any partial line, close | Closed |
| Ready | The server is shutting down | `421 server shutting down` | Draining |
| Draining | Client sends bytes | Discard them | Draining |
| Draining | EOF, an error, or 2 seconds have passed | Close | Closed |

When draining, the server has already shut down its sending side.

### Timing

- The server's `timeout` is for **each command**: the time from when the server is ready for a line until its LF arrives. A command already waiting in the buffer needs no time at all.
- The client's `timeout` is **one deadline** for the whole session, from the moment the connection is established. The same value limits each connection attempt.
- There are no retransmissions or keepalives. TCP handles delivery and ordering.

### What the client sends

The client waits for the greeting. Then it sends three commands **in one write**, without waiting between them (this is **pipelining**, RFC 2229 [section 4](https://www.rfc-editor.org/rfc/rfc2229#section-4)):

```text
CLIENT dictr
<the command>
QUIT
```

| `dictr` command | Line sent |
|---|---|
| `define WORD -d DB` | `DEFINE DB "WORD"` |
| `match WORD -d DB -s STRAT` | `MATCH DB STRAT "WORD"` |
| `show db` | `SHOW DB` |
| `show strat` | `SHOW STRAT` |
| `show server` | `SHOW SERVER` |
| `show info DB` | `SHOW INFO DB` |

The word is **always** in double quotes, with `"` written as `\"` and `\` as `\\`. Every line ends in CRLF.

### What the client prints

The client reads the reply to `CLIENT` (whatever it says, unless it is `420` or `421`), then the reply to its command. It reads each text body to its `.` line, removes the stuffed periods, and prints **only after the final `250` has arrived**.

| Command | Output |
|---|---|
| `define` | For each definition: the line `From DESCRIPTION (DB):`, then the text. One empty line between definitions |
| `match` | One line per match: `DB: WORD` |
| `show db`, `show strat` | One line per item: `NAME: DESCRIPTION` |
| `show info`, `show server` | The text |

Every output line ends in LF. Text from the server goes to your terminal, so in every value printed, each control character other than TAB becomes `?`, and so does each invalid UTF-8 sequence. (The protocol is UTF-8, so other non-ASCII text is kept.)

### Example sessions

`C:` is sent by the client, `S:` by the server. Invisible bytes are written out.

A complete session, from connect to close, as `dictr define penguin` produces it:

```text
(client connects)
S: 220 dictr server ready <mime> <1.4821@dictr>\r\n
C: CLIENT dictr\r\nDEFINE ! "penguin"\r\nQUIT\r\n
S: 250 ok\r\n
S: 150 1 definitions retrieved\r\n
S: 151 "penguin" animals "Animals"\r\n
S: penguin\r\n
S:   A bird that swims instead of flying.\r\n
S: .\r\n
S: 250 ok\r\n
S: 221 closing connection\r\n
(server closes)
```

A dot-stuffed line, as bytes:

```text
00000000: 2e2e 6973 2061 6c73 6f0d 0a2e 0d0a       ..is also.....
```

`2e 2e` is the stuffed period and the real one, `69 73 20 61 6c 73 6f` is `is also`, `0d 0a` is CRLF, and `2e 0d 0a` is the line that ends the body.

### Error and edge-case examples

**Quoting and case.** These all mean the same:

```text
C: DEFINE animals penguin\r\n
C: define  animals\t"Penguin"  \n
C: DeFiNe animals 'pen'gu\in\r\n
```

**Illegal lines.** Each is answered `501 illegal parameters`, and the session goes on:

```text
C: DEFINE ! "penguin\r\n          (no closing quote)
C: DEFINE ! penguin\\r\n          (a backslash with nothing after it)
C: DEFINE ! pen\x01guin\r\n       (a control byte)
C: DEFINE ! \xff\r\n              (not UTF-8)
C: DEFINE penguin\r\n             (too few parameters)
```

**Too long.** A line of 1025 characters including CRLF:

```text
C: CLIENT aaaa...\r\n
S: 500 line too long\r\n
(the session goes on)
```

A line of exactly 1024 characters is processed normally. 6144 bytes with no LF get the same reply and the connection closes.

**Split delivery.** This is one command:

```text
C: DEF
   (pause)
C: INE ! peng
   (pause)
C: uin\r
   (pause)
C: \n
```

**Pipelining.** One write, three replies, in order:

```text
C: STATUS\r\nCLIENT x\r\nQUIT\r\n
S: 210 ok\r\n
S: 250 ok\r\n
S: 221 closing connection\r\n
```

**Truncated.** A client that closes in the middle of a line gets nothing for it:

```text
C: STATUS\r\nSTAT
(client shuts down)
S: 210 ok\r\n
(server closes)
```

**Out of state.** Every command is allowed at any time after the greeting. After `QUIT` there is no state left to be in.

## Behavior

### Server

- **R1.** Once listening, `serve` logs `listening on HOST:PORT` to stderr, with the address it actually bound.
- **R2.** A new connection gets the [greeting](#the-greeting).
- **R3.** `QUIT` is answered `221` and the connection is closed.
- **R4.** `CLIENT`, `STATUS` and `HELP` are answered as described.
- **R5.** Unknown, unimplemented and badly formed commands get `500`, `501`, `502` or `503` as described, and the session continues.
- **R6.** Commands are framed and limited as in [Framing](#framing), whether split across reads or sent several at once.
- **R7.** Command words are parsed as in [Message format](#message-format).
- **R8.** `check` prints two lines, `databases: N` and `entries: M`.
- **R9.** Invalid dictionaries are refused, with the path, by `check` and by `serve` before it listens.
- **R10.** `SHOW DB` and `SHOW INFO` report the databases.
- **R11.** `DEFINE` finds words by their [key](#word-keys) and replies as described.
- **R12.** Text bodies are dot-stuffed.
- **R13.** `*` searches all databases and `!` stops at the first with a result.
- **R14.** `MATCH` supports `exact`, `prefix` and `substring`; `SHOW STRAT` lists the strategies.
- **R15.** `MATCH` supports `lev` and `.`.
- **R16.** `OPTION MIME` puts an empty header before every text body of that connection.
- **R17.** `SHOW SERVER` sends the `info` text.
- **R18.** A connection waiting for a command does not delay other clients.
- **R19.** While `max_connections` connections are open, a new one gets `420` and is closed. A finished connection frees its place.
- **R20.** A connection that does not complete a command within `timeout` is closed.
- **R21.** An error on one connection is logged and does not stop the server.
- **R22.** Each command is logged with the client's address, at `info`, with control characters escaped.
- **R23.** On Ctrl-C (SIGINT), `serve` stops accepting, sends `421` to every open session once its current command is answered, and exits with status 0 within a few seconds.

### Client

- **R24.** `define` waits for the greeting, then sends the three lines of [What the client sends](#what-the-client-sends) and prints the definitions.
- **R25.** A bad `WORD`, `DB` or `STRAT` is a usage error, and nothing is sent.
- **R26.** Text bodies are un-stuffed, and control characters are replaced, as in [What the client prints](#what-the-client-prints).
- **R27.** `match` and `show` work as described.
- **R28.** `552`, `554` and `555` exit with status 3, with `no match`, `no databases` or `no strategies` in the message, and nothing on stdout.
- **R29.** Any other unexpected status is an error whose message includes the status line, made safe.
- **R30.** A connection failure is reported with the address, such as `127.0.0.1:2628`.
- **R31.** EOF before the reply is complete is an error whose message contains `connection closed`, and nothing is printed.
- **R32.** If the reply is not complete within `timeout`, the client fails with a message containing `timed out`.
- **R33.** If the server sends more than `max_size` bytes in all, the client fails with a message containing `too large`.
- **R34.** A reply split across several packets is printed the same as one sent whole.

### All commands

- **R35.** Settings follow the precedence and validation in [Configuration](#configuration).
- **R36.** `--help` and `--version` work and exit with status 0.

## Limits and timeouts

| Limit | Value |
|---|---|
| Command line, including ending | 1024 characters |
| Bytes without LF before the server gives up | 6144 |
| Text line of a dictionary | 1021 characters |
| Dictionary file | 4 MiB |
| Databases | 64 |
| Server: time to complete a command | `timeout`, default 60 s |
| Server: each write | `timeout` |
| Drain before closing | 2 s |
| Open connections | `max_connections`, default 64 |
| Client: whole session, and each connection attempt | `timeout`, default 10 s |
| Client: bytes accepted from the server | `max_size`, default 1 MiB |

## Errors and exit codes

| Status | Meaning | Examples |
|---|---|---|
| 0 | Success | definitions printed, dictionaries valid, server stopped by Ctrl-C |
| 1 | Something went wrong with the network or the server | cannot connect, cannot bind, timeout, truncated or oversized reply, unexpected status |
| 2 | Something is wrong with what you gave the program | unknown flag, bad word, value out of range, bad configuration, bad dictionary |
| 3 | The server had nothing to give | `552`, `554`, `555` |

Error messages go to stderr, say what was being attempted, and never include a Rust panic.

## Acceptance criteria

- `cargo run -p draugr-harness -- 13 --bin <path to dictr>` passes every stage.
- `curl dict://127.0.0.1:2628/d:penguin` against your server prints the definition.
- Unit tests cover the word splitter, word keys, the edit-distance rule, dot-stuffing and status-line parsing.
- Integration tests start the server on a loopback port chosen by the system and query it.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
- No `unwrap`, `expect` or panic is reachable from input or I/O.
