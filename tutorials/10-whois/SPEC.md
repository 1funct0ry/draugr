# 10. WHOIS: specification

## Scope

You build one program, `nicname`, that is both a WHOIS client and a WHOIS server, following [RFC 3912](https://www.rfc-editor.org/rfc/rfc3912). "Nicname" is the protocol's other name, and the one your system lists for TCP port 43. It also keeps your program from hiding the `whois` command you already have.

WHOIS is a directory lookup: you send a name, a domain or an IP address, and get back text about who is responsible for it.

**Implemented:** the protocol of RFC 3912, a client that resolves host names and follows referrals, and a server that answers from a file of records and can refer a query to another server.

**Left out:**

- [RDAP](https://www.rfc-editor.org/rfc/rfc9082), the HTTP and JSON successor to WHOIS. From 28 January 2025, ICANN made [RDAP the definitive source](https://icann.org/en/announcements/details/icann-update-launching-rdap-sunsetting-whois-27-01-2025-en) for generic top-level domain registration data, and many of their WHOIS servers have closed. IP address registries and many country domains still answer WHOIS.
- Query options of particular servers, such as `domain example.com` or `n 192.0.2.1`. You can type them; `nicname` sends them unchanged and its server treats them as part of the name.
- Character sets. RFC 3912 has none ([section 4](https://www.rfc-editor.org/rfc/rfc3912#section-4)).
- Running on the standard port by default.

RFC 3912 is one of the shortest protocol specifications there is: it defines a request line, a reply, and the close. **Everything else in this document, including referrals, is this tutorial's own rules**, modelled on what real servers do. The RFC has no errata. It replaces [RFC 954](https://www.rfc-editor.org/rfc/rfc954).

## Command line

```text
nicname query <QUERY> [--server <HOST>] [--port <PORT>] [--timeout <SECS>]
                      [--max-referrals <N>] [--config <FILE>]
nicname serve [--host <HOST>] [--port <PORT>] [--records <FILE>]
              [--timeout <SECS>] [--max-connections <N>] [--config <FILE>]
nicname check [--records <FILE>] [--config <FILE>]
nicname --help | --version
```

| Command | Effect |
|---|---|
| `query` | Ask a WHOIS server, follow its referrals, print the answers |
| `serve` | Answer queries from a records file |
| `check` | Read the records file, report how many records it holds, and exit |

| Flag | Commands | Environment variable | Default | Allowed |
|---|---|---|---|---|
| `--server` | `query` | `NICNAME_SERVER` | `whois.iana.org` | host name, IPv4 or IPv6 address (no brackets, no port) |
| `--port` | `query` | `NICNAME_PORT` | `43` | 1 to 65535 |
| `--max-referrals` | `query` | `NICNAME_MAX_REFERRALS` | `3` | 0 to 10 |
| `--host` | `serve` | `NICNAME_HOST` | `127.0.0.1` | IP address or host name |
| `--port` | `serve` | `NICNAME_PORT` | `4343` | 0 to 65535, where 0 lets the system choose |
| `--records` | `serve`, `check` | `NICNAME_RECORDS` | none (required) | path to a records file |
| `--max-connections` | `serve` | `NICNAME_MAX_CONNECTIONS` | `64` | 1 to 1024 |
| `--timeout` | `query`, `serve` | `NICNAME_TIMEOUT` | `10` | seconds, 1 to 3600 |
| `--config` | all | `NICNAME_CONFIG` | none | path to a TOML file |

`query` writes only the answers to stdout. `check` writes only the line `records: N`. `serve` writes nothing to stdout. All logs and error messages go to stderr. The environment variable `RUST_LOG` controls logging; without it, the level is `info`.

The defaults make `nicname query example.com` ask the real IANA server, and `nicname serve` listen only on your own machine. To query your own server, give `--server 127.0.0.1 --port 4343`. Public WHOIS servers limit how often you may ask and forbid bulk use; test against your own server.

## Configuration

`--config` (or `NICNAME_CONFIG`) names a TOML file. No file is read unless one is named. A named file that cannot be read is an error.

```toml
# nicname.toml
[client]
server = "whois.iana.org"
port = 43
timeout = 10
max_referrals = 3

[server]
host = "127.0.0.1"
port = 4343
records = "records.toml"
timeout = 10
max_connections = 64
```

`query` uses `[client]`; `serve` and `check` use `[server]`. Both tables and every key are optional. An unknown table or key, a value of the wrong type, or a value outside the allowed range is an error. A relative `records` path is relative to the directory you run `nicname` in.

For each setting, the first of these that is present wins: **flag, environment variable, configuration file, default**.

## Records file

The server's data is a TOML file of records.

```toml
# records.toml
[[record]]
name = "example.test"
text = """
domain:       EXAMPLE.TEST
organisation: Example Organisation
status:       ACTIVE
"""

[[record]]
name = "lab"
refer = "127.0.0.1:4344"
```

| Key | Meaning |
|---|---|
| `name` | What a query must say to find this record |
| `text` | The answer, one or more lines |
| `refer` | The server to send the asker to, written as a [referral target](#referrals) |

Rules:

- Each record has a `name` and **exactly one** of `text` or `refer`.
- `name` is 1 to 255 bytes of printable ASCII (`0x20` to `0x7E`) with no space at either end.
- Two records may not have the same name, ignoring ASCII case.
- `text` is not empty and holds no control characters except line feed and tab. Non-ASCII text is allowed.
- `refer` must be a valid [referral target](#referrals).
- An unknown key is an error. A file with no records is an error. The file may be at most 1 MiB (1048576 bytes).

### Lookup

For a query, the server takes the first of these that exists, comparing names without regard to ASCII case:

1. A record whose `name` **is** the query.
2. A `refer` record whose name is a **suffix** of the query after a dot. The longest such name wins.
3. Nothing: no match.

With records `test` (refer), `b.test` (refer) and `a.test` (text):

| Query | Result |
|---|---|
| `A.Test` | the text of `a.test` |
| `x.b.test` | the referral of `b.test` |
| `x.a.test` | the referral of `test` (a `text` record is not a suffix) |
| `test` | the referral of `test` |
| `atest` | no match (no dot before `test`) |

This is how the real system is arranged: the server for the root knows only who runs each top-level domain.

## Protocol

### Overview

There are two roles. The **server** listens on a TCP port. The **client** connects to it. The standard port is **43**, which needs administrator rights to listen on in most systems, so `nicname serve` uses **4343** by default. The client uses 43 by default.

The client speaks first:

1. The client opens a connection.
2. The client sends one line: the query.
3. The server sends text.
4. The server closes the connection.

One connection carries one query. There is no login, no greeting and no way to ask a second question.

### Message format

In [ABNF](https://www.rfc-editor.org/rfc/rfc5234), for programs that follow this specification:

```abnf
request      = query CRLF
query        = 1*255qchar            ; see the two rules below
qchar        = %x20-7E               ; space and printable ASCII
reply        = *line                 ; any number of lines
line         = *%x00-09 *%x0B-FF CRLF
CRLF         = %x0D %x0A
```

- The query has no space at its start or end.
- RFC 3912 sets no length limit and no character set. The limits here are this tutorial's.

A `nicname` server sends lines ending in CRLF. A `nicname` client accepts **any** bytes, because real servers vary: some use bare LF, and some send UTF-8 or Latin-1.

### Framing

- **The request ends at CRLF.** [RFC 3912 section 2](https://www.rfc-editor.org/rfc/rfc3912#section-2) says all requests are terminated with CR and then LF. A `nicname` server also accepts a bare LF. It must not wait for anything more.
- **The reply ends when the server closes the connection.** It has many lines, so no line ending can mark its end. There is no length and no terminator line.
- A client cannot tell a complete reply from one cut short by a server that died halfway. That is a property of the protocol.
- The longest request line is 257 bytes: 255 of query and CRLF.
- A client does not shut down its sending side after the query. Some servers treat that as giving up.

### Commands and replies

There are no commands, opcodes or status codes. The query is free text whose meaning is up to the server. A `nicname` server produces these replies:

| Reply | When | Bytes sent |
|---|---|---|
| Record | A `text` record matched | Each line of `text`, followed by CRLF |
| Referral | A `refer` record matched | `refer: <target>` CRLF, with the target exactly as written in the file |
| No match | Nothing matched | `% No match for "<query>"` CRLF |
| Empty query | The line is empty, or only spaces | `% Error: empty query` CRLF |
| Query too long | More than 255 bytes before the line ending | `% Error: query too long` CRLF |
| Invalid query | A byte outside `0x20` to `0x7E` before the line ending | `% Error: invalid query` CRLF |

The server removes spaces from both ends of the query before looking it up, and `<query>` in the no-match reply is that trimmed query, in the case the client typed it. When a line is both too long and holds invalid bytes, either error may be sent.

`%` at the start of a line is the usual way for WHOIS servers to mark a comment.

For example:

```text
C: example.test\r\n
S: domain:       EXAMPLE.TEST\r\n
S: organisation: Example Organisation\r\n
S: status:       ACTIVE\r\n
```

```text
C: host.lab\r\n
S: refer: 127.0.0.1:4344\r\n
```

```text
C: nothing.example\r\n
S: % No match for "nothing.example"\r\n
```

```text
C: \r\n
S: % Error: empty query\r\n
```

```text
C: caf\xc3\xa9\r\n
S: % Error: invalid query\r\n
```

```text
C: aaaa...aaaa            (256 bytes, then CRLF)
S: % Error: query too long\r\n
```

In every case the server then closes.

### Referrals

No single server knows everything. A **referral** is a line in a reply that names a server which knows more. RFC 3912 says nothing about referrals; real servers each write them their own way. `nicname` recognises these keys:

| Line starts with | Who writes it |
|---|---|
| `refer:` | IANA |
| `ReferralServer:` | ARIN (American IP addresses) |
| `Registrar WHOIS Server:` | domain registries such as the one for `.com` |

```abnf
referral-line = *WSP key ":" *WSP target *WSP        ; key ignores case
key           = "refer" / "ReferralServer" / "Registrar WHOIS Server"
target        = [ "whois://" ] host [ ":" port ] [ "/" ]
host          = name / "[" ipv6 "]"
name          = 1*253( ALPHA / DIGIT / "-" / "." )   ; includes IPv4 addresses
port          = 1*5DIGIT                             ; 1 to 65535
```

The port is **43** when the target names none. A line with one of these keys but a target that does not fit (such as `rwhois://...`, `http://...` or an empty value) is **not** a referral. The **first** line of a reply that is a valid referral is the one used.

Two servers are **the same** if their ports are equal and their host names are equal ignoring ASCII case and one trailing dot. The comparison is of the names as written, not of the addresses they resolve to.

A referral is text chosen by a server that makes your program open a connection somewhere. That is why the target's syntax is strict, the number of referrals is limited, and no server is asked twice.

### States

**Server, one connection:**

| State | Event | Action | Next state |
|---|---|---|---|
| Accepted, under the connection limit | | | Reading |
| Accepted, at the limit | (immediately) | Close without sending | Closed |
| Reading | Bytes, no LF yet, 257 or fewer so far | Keep them | Reading |
| Reading | A line ending | Send the reply, shut down the sending side | Draining |
| Reading | More than 257 bytes with no LF | Send `query too long`, shut down the sending side | Draining |
| Reading | Client closes, or `timeout` passes | Close without sending | Closed |
| Draining | Client sends bytes | Discard them | Draining |
| Draining | Client closes, or 1 second has passed | Close | Closed |

The server drains because closing a socket that holds unread data can send a TCP reset, which may destroy a reply the client has not yet read.

**Client, one query:**

| State | Event | Action | Next state |
|---|---|---|---|
| Resolving | Addresses found | Try each in turn | Connecting |
| Resolving | No address | Report it | Failed |
| Connecting | Connected | Send the query and CRLF | Receiving |
| Connecting | Every address failed | Report it | Failed |
| Receiving | Bytes | Keep them | Receiving |
| Receiving | EOF, at least one byte | Print; look for a referral | Done, or Resolving the next server |
| Receiving | EOF, no bytes | Report `empty reply` | Failed |
| Receiving | Too large, or `timeout` passes | Report it | Failed |

### Timing

- The server waits for the client to speak; it sends nothing first.
- **Client:** `timeout` limits each connection attempt, and is then one deadline for one server's **whole** reply, counted from when the connection is established. Each referred server gets its own.
- **Server:** `timeout` is one deadline for receiving the **whole** request line, counted from when the connection is accepted. It also limits sending the reply.
- There are no retransmissions or keepalives.

### Example sessions

`C:` is sent by the client, `S:` by the server. A referral takes two connections.

**Server A** (port 4343) has the record `lab` referring to `127.0.0.1:4344`. **Server B** (port 4344) has a `text` record for `host.lab`.

```text
(client connects to port 4343)
C: host.lab\r\n
S: refer: 127.0.0.1:4344\r\n
(server A shuts down its sending side)
(client reads EOF and closes)

(client connects to port 4344)
C: host.lab\r\n
S: domain:       HOST.LAB\r\n
S: status:       ACTIVE\r\n
(server B shuts down its sending side)
(client reads EOF and closes)
```

The client's standard output for this is:

```text
refer: 127.0.0.1:4344
% referred to 127.0.0.1:4344
domain:       HOST.LAB
status:       ACTIVE
```

The line beginning `% referred to` is written by the client, not received.

The first request and reply as bytes:

```text
00000000: 686f 7374 2e6c 6162 0d0a                 host.lab..
```

```text
00000000: 7265 6665 723a 2031 3237 2e30 2e30 2e31  refer: 127.0.0.1
00000010: 3a34 3334 340d 0a                        :4344..
```

`68 6f 73 74 2e 6c 61 62` is `host.lab`; `0d 0a` is CRLF. In the reply, `3a 20` is the colon and space after `refer`. After it comes FIN, which your program sees as a read of zero bytes.

### Error and edge-case examples

**A request split across packets** is the same request.

```text
C: host
   (pause)
C: .lab\r
   (pause)
C: \n
S: refer: 127.0.0.1:4344\r\n
```

**A bare LF** ends a request too: `example.test\n` is answered like `example.test\r\n`.

**Two queries at once.** Only the first is answered; the rest is discarded.

```text
C: a.test\r\nb.test\r\n
S: (the reply for a.test only, then EOF)
```

**The client closes early.** It sends `example` and closes: the server sends nothing.

**A silent or slow client.** After `timeout` with no complete line, the server closes without sending. Other clients are served in the meantime.

**The server is full.** With `max_connections` connections open, a new one is closed without data. `nicname query` reports `empty reply`.

**A reply split across packets** prints the same as one sent whole.

**A truncated reply** (closed in the middle of a line) is printed as received, with a newline added.

**A reply with unexpected bytes** is cleaned before it reaches your terminal:

```text
S: \x1b[2Jcaf\xc3\xa9\t\xff\r\n
stdout: ?[2Jcafé<TAB>�
```

`�` is U+FFFD, the Unicode replacement character, printed for the byte that is not UTF-8.

**A referral in a loop.** Server A refers to B and B refers back to A. The client asks A once and B once, prints both, and stops.

**A referral that fails.** The first reply is printed, then the error names the referred server, and the exit status is 1.

## Behavior

### Client

- **R1.** `query` connects to the server, sends the query followed by CRLF, and reads until EOF.
- **R2.** A query that is empty, longer than 255 bytes, begins or ends with a space, or holds a byte outside `0x20` to `0x7E` is a usage error: nothing is sent, and the message contains `invalid query`.
- **R3.** Each reply is printed to stdout after these changes: it is decoded as UTF-8, with U+FFFD for anything that is not; every CR is removed; every other control character except line feed and tab becomes `?`. If the result does not end in a newline, one is added.
- **R4.** A reply split across several packets is treated the same as one sent whole.
- **R5.** A reply of no bytes is an error whose message contains `empty reply`.
- **R6.** If a connection or a reply takes longer than allowed (see [Timing](#timing)), the client fails with a message containing `timed out`.
- **R7.** A reply longer than 262144 bytes (256 KiB) is an error whose message contains `too large`, and none of it is printed. One of exactly that size is accepted.
- **R8.** The server name is resolved to addresses, and each is tried in turn until one connects. A name that resolves to nothing is an error whose message contains `cannot resolve` and the name.
- **R9.** A failure to connect, send or receive is reported with the server as `HOST:PORT`, as you named it (an IPv6 host in brackets).

### Referrals

- **R10.** After printing a reply, the client looks for a [referral](#referrals). If there is one, it prints `% referred to HOST:PORT` and asks that server the same query.
- **R11.** A server that has already been asked is not asked again. This is not an error.
- **R12.** At most `max_referrals` referrals are followed. Reaching the limit is logged as a warning and is not an error.
- **R13.** A line that is not a valid referral is ignored.
- **R14.** If a referred server fails, what was already printed stays, and the client exits with status 1.

### Records file

- **R15.** `check` prints `records: N` for a valid file, following [Records file](#records-file).
- **R16.** A file that cannot be read is reported with its path.
- **R17.** An invalid file is reported with what is wrong. A problem in one record names that record as `record N`, counting from 1.

### Server

- **R18.** `serve` loads and validates the records before it listens. A bad file means it never listens.
- **R19.** Once listening, it logs `listening on HOST:PORT` to stderr, with the address it actually bound.
- **R20.** Each connection receives the reply for its query, as in [Lookup](#lookup) and [Commands and replies](#commands-and-replies). The server then shuts down its sending side.
- **R21.** The request is read however it is split, and ends at the first LF. One CR before it is not part of the query.
- **R22.** Bytes after the request line are discarded and never stop the client from receiving the reply and EOF.
- **R23.** The errors for empty, too long and invalid queries are sent as specified.
- **R24.** A client that closes, or stays silent for `timeout`, before finishing its line gets nothing back.
- **R25.** A slow client must not delay other clients.
- **R26.** While `max_connections` connections are open, a new one is closed without data. A closed connection frees its place.
- **R27.** An error on one connection is logged and does not stop the server.

### All commands

- **R28.** Settings follow the precedence and validation in [Configuration](#configuration).
- **R29.** On Ctrl-C (SIGINT), `serve` stops accepting, lets open connections finish, and exits with status 0.
- **R30.** `--help` and `--version` work and exit with status 0.

## Limits and timeouts

| Limit | Value |
|---|---|
| Query | 255 bytes |
| Reply the client accepts, per server | 262144 bytes |
| Referrals followed | `max_referrals`, default 3 |
| Records file | 1 MiB |
| Client deadline and connect timeout | `timeout`, default 10 s |
| Server wait for the request, and send | `timeout`, default 10 s |
| Server drain after sending | 1 s |
| Open connections | `max_connections`, default 64 |

WHOIS has no access control, integrity or confidentiality ([RFC 3912 section 5](https://www.rfc-editor.org/rfc/rfc3912#section-5)): anyone on the path can read and change both query and reply. Serve only data that is public.

## Errors and exit codes

| Status | Meaning | Examples |
|---|---|---|
| 0 | Success | reply printed (also "no match"), file valid, server stopped by Ctrl-C |
| 1 | Something went wrong on the network | cannot resolve, cannot connect, cannot bind, timeout, empty or oversized reply |
| 2 | Something is wrong with what you gave the program | unknown flag, invalid query, bad configuration or records file |

`no match` is an answer, not a failure. Error messages go to stderr, say what was being attempted, and never include a Rust panic.

## Acceptance criteria

- `cargo run -p draugr-harness -- 10 --bin <path to nicname>` passes every stage.
- `printf 'example.test\r\n' | nc 127.0.0.1 4343` against your server prints the record and returns.
- Your system's `whois -h 127.0.0.1 -p 4343 example.test` prints it too.
- Unit tests cover referral line parsing (including the port 43 default), record lookup, and query validation at 255 and 256 bytes.
- Integration tests start the server on a loopback port chosen by the system and query it.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
- No `unwrap`, `expect` or panic is reachable from input or I/O.
