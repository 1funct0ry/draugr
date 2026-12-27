# 33. SOCKS5 proxy: specification

## Scope

You build one program, `socksd`, a **SOCKS5 proxy**. A client connects to it, proves who it is if asked, names a destination, and from then on every byte passes through in both directions, as if the client had connected to the destination itself.

SOCKS version 5 is [RFC 1928](https://www.rfc-editor.org/rfc/rfc1928). Signing in with a username and password is [RFC 1929](https://www.rfc-editor.org/rfc/rfc1929). Its one verified [erratum](https://www.rfc-editor.org/errata/rfc1928) (number 3198) corrects a size in the UDP part, which you do not build. RFC 1929 has none.

**Implemented:** method selection; no authentication and username/password; the `CONNECT` command; IPv4, domain name and IPv6 destinations; every reply code a `CONNECT` can need; relaying with half-close and backpressure; rules on which destinations are allowed; time and connection limits; a shutdown that lets open connections finish.

**Left out:**

- **GSSAPI** authentication. RFC 1928 says that compliant implementations *must* support it, so `socksd` is not compliant. Few clients and servers use it.
- **`BIND`** (the proxy accepts a connection for the client) and **`UDP ASSOCIATE`** (the proxy relays datagrams). Both are answered with "command not supported".
- **SOCKS4** and SOCKS4a.
- **Encryption.** SOCKS encrypts nothing. A password crosses the network in clear text ([RFC 1929 section 3](https://www.rfc-editor.org/rfc/rfc1929#section-3)), and so does everything relayed unless the application encrypts it.
- Chaining to another proxy, and reloading the configuration while running.

> **Do not leave an open proxy on a network.** Anyone who can reach it can use your address to reach anything you can reach, including services that trust your machine. `socksd` listens on `127.0.0.1` unless told otherwise, and refuses to listen elsewhere without users. Only connect through it to hosts that are yours or that you have permission to use.

## Command line

```text
socksd serve [OPTIONS]
socksd check [OPTIONS]
socksd --help | --version
```

| Command | Effect |
|---|---|
| `serve` | Run the proxy until Ctrl-C |
| `check` | Print the settings `serve` would use, and exit. It opens no socket |

Both commands take the same options:

| Flag | Environment variable | Default | Allowed |
|---|---|---|---|
| `--listen <IP:PORT>` | `SOCKSD_LISTEN` | `127.0.0.1:1080` | an IPv4 address or bracketed IPv6 address, and a port from 0 to 65535 |
| `--user <NAME:PASSWORD>` | `SOCKSD_USER` | none | a [user](#users); the flag may be repeated |
| `--open[=BOOL]` | `SOCKSD_OPEN` | `false` | `true` or `false` |
| `--deny-private[=BOOL]` | `SOCKSD_DENY_PRIVATE` | `false` | `true` or `false` |
| `--allow-port <PORT>` | `SOCKSD_ALLOW_PORT` | any port | 1 to 65535; may be repeated, or separated by commas |
| `--max-connections <N>` | `SOCKSD_MAX_CONNECTIONS` | `128` | 1 to 4096 |
| `--handshake-timeout <SECS>` | `SOCKSD_HANDSHAKE_TIMEOUT` | `10` | 1 to 600 |
| `--connect-timeout <SECS>` | `SOCKSD_CONNECT_TIMEOUT` | `10` | 1 to 600 |
| `--idle-timeout <SECS>` | `SOCKSD_IDLE_TIMEOUT` | `300` | 0 (off) to 86400 |
| `--grace <SECS>` | `SOCKSD_GRACE` | `10` | 0 to 600 |
| `--config <FILE>` | `SOCKSD_CONFIG` | none | path to a TOML file |

A flag written without a value, as `--open`, means `true`. A value is attached with `=`, as `--open=false`.

A port of 0 in `--listen` lets the system choose a free one.

### Users

A user is written `NAME:PASSWORD` and split at the **first** colon, so a password may contain colons and a name may not.

- A name is 1 to 255 printable ASCII characters (`0x21` to `0x7E`), with no space and no `:`.
- A password is 1 to 255 bytes of UTF-8.
- There are at most 64 users, and no name appears twice.

`SOCKSD_USER` holds exactly one user. It is not split at commas, which a password may contain.

Other users of your computer can read a program's command line with `ps`. Use the configuration file or the variable for a real password.

### The open proxy rule

If the listen address is **not** a loopback address (`127.0.0.0/8` or `::1`), and there are no users, `socksd` exits with status 2 unless `open` is `true`. `0.0.0.0` and `::` are not loopback addresses. Both `check` and `serve` apply this rule.

## `check` output

`check` writes these ten lines to standard output, in this order, each ending in `\n`:

```console
$ socksd check --user bob:hunter2 --user alice:s3cret --allow-port 443 --allow-port 80
listen 127.0.0.1:1080
max_connections 128
handshake_timeout 10
connect_timeout 10
idle_timeout 300
grace 10
deny_private false
open false
allow_ports 80 443
users alice bob
```

`allow_ports` lists the ports in ascending order without repeats, or says `any`. `users` lists the names in byte order, or says `none`. Passwords are **never** printed.

## Configuration

`--config` (or `SOCKSD_CONFIG`) names a TOML file. No file is read unless one is named. A named file that cannot be read is an error.

```toml
# socksd.toml
listen = "127.0.0.1:1080"
open = false
deny_private = false
allow_ports = [80, 443]
max_connections = 128
handshake_timeout = 10
connect_timeout = 10
idle_timeout = 300
grace = 10

[users]
alice = "correct horse"
bob = "hunter2"
```

Every key is optional. An empty `allow_ports` array means any port.

For each setting, the first of these that is present wins: **flag, environment variable, configuration file, default**. All users are one setting, and so are all allowed ports: if any `--user` flag or `SOCKSD_USER` is given, the file's `[users]` table is ignored, and the flag replaces the variable. The same holds for `--allow-port`, `SOCKSD_ALLOW_PORT` and `allow_ports`.

An unknown key, a value of the wrong type or a value outside the allowed range is an error, even when a flag would override it.

## Protocol

### Overview

| Party | Role |
|---|---|
| **Client** | Connects to the proxy and asks for a destination |
| **Proxy** | `socksd`: a TCP server towards the client, a TCP client towards the destination |
| **Destination** | Any TCP server. It knows nothing about SOCKS |

The transport is TCP. The conventional port is 1080, which needs no administrator rights, so it is also the default here.

The **client speaks first**. A session has these parts, in order:

1. **Greeting.** The client lists the authentication methods it can use. The proxy picks one.
2. **Authentication**, only if the chosen method is username/password.
3. **Request.** The client names a command and a destination.
4. **Reply.** The proxy connects and reports how it went.
5. **Relay.** After a successful reply there is no more protocol: bytes pass through unchanged until both sides have finished.

Every message before the relay is binary. All multi-byte numbers are in **network byte order** (most significant byte first). Below, bytes are written in hex.

### Framing

No message has a terminator or an overall length. The receiver finds the end of each one from its fixed fields and from length bytes inside it:

| Message | How long it is |
|---|---|
| Greeting | 2 bytes, then `NMETHODS` bytes |
| Authentication request | 2 bytes, then `ULEN` bytes, then 1 byte, then `PLEN` bytes |
| Request | 4 bytes, then an address whose length follows from `ATYP`, then 2 bytes |

TCP keeps bytes in order but not the boundaries between writes. One message may arrive as several reads, and several messages in one read. The proxy **reads exactly the bytes of each message and no more**: whatever follows the request belongs to the destination.

The longest greeting is 257 bytes, the longest authentication request 513, the longest request 262.

### Greeting

```text
+-----+----------+----------+
| VER | NMETHODS | METHODS  |
+-----+----------+----------+
|  1  |    1     | 0 to 255 |
+-----+----------+----------+
```

| Field | Offset | Size | Type | Values |
|---|---|---|---|---|
| `VER` | 0 | 1 | byte | `05` |
| `NMETHODS` | 1 | 1 | unsigned | number of method bytes. The RFC requires at least 1 |
| `METHODS` | 2 | `NMETHODS` | bytes | one method each |

The proxy answers with two bytes:

| Field | Offset | Size | Values |
|---|---|---|---|
| `VER` | 0 | 1 | `05` |
| `METHOD` | 1 | 1 | the method chosen, or `FF` |

| Method | Meaning | In `socksd` |
|---|---|---|
| `00` | No authentication | Chosen when there are **no** users |
| `01` | GSSAPI | Never chosen |
| `02` | Username and password | Chosen when there **are** users |
| `FF` | None of the offered methods is acceptable | Sent when the one method `socksd` wants is not in the list |

`socksd` wants exactly one method: `02` if at least one user is configured, and `00` otherwise. It looks for it anywhere in the list and ignores all others, whatever their order. With users configured, a client that offers only `00` gets `FF`.

After sending `05 FF`, the proxy [closes](#closing-after-a-failure). A `NMETHODS` of 0 offers nothing, so it is answered the same way. If `VER` is not `05`, the peer does not speak SOCKS5: the proxy closes and sends **nothing**.

Examples:

```text
C: 05 01 00            one method: no authentication
S: 05 00               chosen

C: 05 03 00 01 02      three methods
S: 05 02               a proxy with users picks username/password

C: 05 01 00            a proxy with users
S: 05 FF               then closes

C: 04 01 1f 90 ...     SOCKS4
S: (closes, sends nothing)
```

The first one, byte by byte:

```text
05   VER       SOCKS 5
01   NMETHODS  one method follows
00   METHODS   no authentication
---
05   VER       SOCKS 5
00   METHOD    no authentication
```

### Authentication

Only after `05 02`. Note that the version here is `01`, the version of this small sub-protocol, not of SOCKS.

```text
+-----+------+----------+------+----------+
| VER | ULEN |  UNAME   | PLEN |  PASSWD  |
+-----+------+----------+------+----------+
|  1  |  1   | 1 to 255 |  1   | 1 to 255 |
+-----+------+----------+------+----------+
```

| Field | Offset | Size | Values |
|---|---|---|---|
| `VER` | 0 | 1 | `01` |
| `ULEN` | 1 | 1 | 1 to 255 |
| `UNAME` | 2 | `ULEN` | the name, as bytes |
| `PLEN` | 2 + `ULEN` | 1 | 1 to 255 |
| `PASSWD` | 3 + `ULEN` | `PLEN` | the password, as bytes |

The proxy answers with two bytes: `VER` = `01`, then `STATUS`. `00` is success. `socksd` sends `01` for failure (any non-zero value means failure), then [closes](#closing-after-a-failure).

The name and password are compared **byte for byte**: no case folding and no trimming. A `ULEN` or `PLEN` of 0 is a failure. If `VER` is not `01`, the proxy closes without a reply.

A wrong name and a wrong password get the same answer, so that the reply does not reveal which names exist.

```text
C: 01 05 61 6c 69 63 65 06 73 33 63 72 65 74
S: 01 00
```

```text
01               VER     sub-protocol version 1
05               ULEN    the name has 5 bytes
61 6c 69 63 65   UNAME   "alice"
06               PLEN    the password has 6 bytes
73 33 63 72 65 74  PASSWD  "s3cret"
---
01               VER
00               STATUS  success
```

A wrong password:

```text
C: 01 05 61 6c 69 63 65 05 77 72 6f 6e 67      alice / wrong
S: 01 01                                       then closes
```

### Request

```text
+-----+-----+-----+------+----------+----------+
| VER | CMD | RSV | ATYP | DST.ADDR | DST.PORT |
+-----+-----+-----+------+----------+----------+
|  1  |  1  |  1  |  1   | variable |    2     |
+-----+-----+-----+------+----------+----------+
```

| Field | Offset | Size | Values |
|---|---|---|---|
| `VER` | 0 | 1 | `05` |
| `CMD` | 1 | 1 | `01` `CONNECT`, `02` `BIND`, `03` `UDP ASSOCIATE` |
| `RSV` | 2 | 1 | `00` |
| `ATYP` | 3 | 1 | `01` IPv4, `03` domain name, `04` IPv6 |
| `DST.ADDR` | 4 | see below | |
| `DST.PORT` | after the address | 2 | unsigned, network byte order |

| `ATYP` | `DST.ADDR` |
|---|---|
| `01` | 4 bytes |
| `03` | 1 length byte, then that many bytes of name. No zero byte at the end |
| `04` | 16 bytes |

A client that sends a name leaves the lookup to the proxy. `socksd` accepts a name of 1 to 255 bytes made of ASCII letters, digits, `-`, `.` and `_`. An IPv4 address written as text (`127.0.0.1`) is such a name, and works.

**Only `CONNECT` is supported.** The proxy checks a request in this order and acts on the first problem:

| Check | Reply code |
|---|---|
| `VER` is not `05` | none: close without a reply |
| `RSV` is not `00` | `01` |
| `ATYP` is not `01`, `03` or `04` | `08` |
| (now read the address and the port) | |
| `CMD` is not `01` | `07` |
| The name is empty or holds a forbidden byte | `01` |
| `DST.PORT` is 0 | `01` |
| The port is not allowed by [`allow_ports`](#destination-rules) | `02` |
| The name cannot be looked up | `04` |
| Every address is forbidden by [`deny_private`](#destination-rules) | `02` |
| Connecting fails | see [Reply codes](#reply-codes) |

With an unknown `ATYP` the proxy cannot know how long the request is. It replies and closes.

Examples, one for each address type:

```text
05 01 00 01  7f 00 00 01  1f 40                 CONNECT 127.0.0.1:8000
05 01 00 03  09 6c 6f 63 61 6c 68 6f 73 74  00 50     CONNECT localhost:80
05 01 00 04  00*15 01  01 bb                    CONNECT [::1]:443     (00*15: fifteen zero bytes)
```

The second one, byte by byte:

```text
05                           VER      SOCKS 5
01                           CMD      CONNECT
00                           RSV
03                           ATYP     domain name
09                           length   9 bytes of name
6c 6f 63 61 6c 68 6f 73 74   name     "localhost"
00 50                        DST.PORT 80
```

The other two commands, which are refused:

```text
C: 05 02 00 01 7f 00 00 01 1f 40        BIND
S: 05 07 00 01 00 00 00 00 00 00

C: 05 03 00 01 00 00 00 00 00 00        UDP ASSOCIATE (all zeros: client's port unknown)
S: 05 07 00 01 00 00 00 00 00 00
```

### Reply

```text
+-----+-----+-----+------+----------+----------+
| VER | REP | RSV | ATYP | BND.ADDR | BND.PORT |
+-----+-----+-----+------+----------+----------+
|  1  |  1  |  1  |  1   | variable |    2     |
+-----+-----+-----+------+----------+----------+
```

The layout is that of the request, with `REP` in place of `CMD`. `RSV` is `00`.

**On success** (`REP` `00`), `BND.ADDR` and `BND.PORT` are the address and port of **the proxy's own end of the connection to the destination**: `ATYP` `01` and 4 bytes, or `ATYP` `04` and 16 bytes. An IPv4-mapped IPv6 address (`::ffff:a.b.c.d`) may be sent as IPv4.

```text
S: 05 00 00 01 7f 00 00 01 d4 31
```

```text
05            VER       SOCKS 5
00            REP       succeeded
00            RSV
01            ATYP      IPv4
7f 00 00 01   BND.ADDR  127.0.0.1
d4 31         BND.PORT  54321
```

**On failure**, `socksd` sends exactly ten bytes, with an all-zero IPv4 address, then [closes](#closing-after-a-failure):

```text
05 XX 00 01 00 00 00 00 00 00
```

### Reply codes

| `REP` | RFC name | When `socksd` sends it |
|---|---|---|
| `00` | succeeded | The destination is connected |
| `01` | general SOCKS server failure | A malformed request, or an error with no better code |
| `02` | connection not allowed by ruleset | A [destination rule](#destination-rules) forbids it |
| `03` | Network unreachable | The system says so |
| `04` | Host unreachable | The system says so, the name cannot be looked up, or no address answered within `connect_timeout` |
| `05` | Connection refused | The destination refused |
| `06` | TTL expired | Never |
| `07` | Command not supported | `CMD` is not `CONNECT` |
| `08` | Address type not supported | Unknown `ATYP` |

When a destination has several addresses, they are tried in the order the lookup gave, each for at most `connect_timeout` seconds, until one connects. If none does, the code describes the **last** failure.

### Destination rules

- **`allow_ports`.** If the list is not empty, only those destination ports are allowed. The check needs no name lookup.
- **`deny_private`.** If `true`, the proxy does not connect to addresses that are not on the public Internet:

| IPv4 | IPv6 |
|---|---|
| `0.0.0.0/8`, `127.0.0.0/8` | `::`, `::1` |
| `10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16` | `fc00::/7` |
| `100.64.0.0/10` | |
| `169.254.0.0/16` | `fe80::/10` |
| `224.0.0.0/4`, `255.255.255.255` | `ff00::/8` |

The rule applies to the **addresses**, after any name lookup, never to the name: anybody can make a public name point at `127.0.0.1`. An IPv4-mapped IPv6 address is judged as the IPv4 address inside it. Forbidden addresses are skipped; if none is left, the reply is `02`.

This list covers the usual cases. It is not every special range in [RFC 6890](https://www.rfc-editor.org/rfc/rfc6890).

### Closing after a failure

This applies to **answers**. Where the proxy closes without sending anything (a wrong version byte, a timeout), there is nothing to protect, and the close may reach the client as a reset.

After a failure answer (`05 FF`, `01 01` or a reply other than `00`), RFC 1928 requires the proxy to close within 10 seconds ([section 6](https://www.rfc-editor.org/rfc/rfc1928#section-6)). `socksd` must do it so that **the client receives the answer and then a normal end of stream, not a reset**:

1. Send the answer.
2. Shut down the sending side.
3. Read and discard what the client still sends, until it closes, for at most 2 seconds and at most 64 KiB.
4. Close.

Closing a socket that still has unread data in its receive buffer makes TCP send `RST`, which can destroy the answer before the client reads it.

### Relay

After `05 00`, each direction is a plain stream of bytes: client to destination (**up**) and destination to client (**down**), both at once. The proxy adds, removes and changes nothing, and sends on what each read returns at once. Either side may speak first.

- When `read` returns 0 on one side, the proxy shuts down the **sending side of the other connection only** ([half-close](https://www.rfc-editor.org/rfc/rfc9293#section-3.6.1)) and goes on copying the opposite direction. The session ends when both directions have ended.
- A read or write error ends the session, and both connections are shut down.
- **Backpressure.** While a write to a slow side is blocked, the proxy stops reading the other side, so TCP's flow control slows the sender. The proxy holds at most 64 KiB per direction.

A client may send data without waiting for the reply. Those bytes follow the request and **must reach the destination**.

### States

| State | Event | Action | Next state |
|---|---|---|---|
| Accepted | The connection limit is reached | Close at once, send nothing | Closed |
| Greeting | Acceptable method offered | Send `05 00` or `05 02` | Request or Authentication |
| Greeting | No acceptable method | Send `05 FF` | Closing |
| Authentication | Right name and password | Send `01 00` | Request |
| Authentication | Wrong | Send `01 01` | Closing |
| Request | A valid `CONNECT` | Connect | Connecting |
| Request | Anything wrong | Send the failure reply | Closing |
| Connecting | Connected | Send `05 00 ...` | Relay |
| Connecting | Failed | Send the failure reply | Closing |
| Greeting, Authentication, Request | Wrong version byte, end of stream, error or handshake timeout | Close, send nothing | Closed |
| Relay | `FIN` from one side | Half-close the other | Relay, or Closed if both have finished |
| Relay | Error, idle timeout, or end of the grace period | Close both | Closed |
| Closing | Client closes, or 2 seconds pass | Close | Closed |

Bytes that arrive early are never "out of state": they wait in the socket until the proxy reads the next message. A message that is wrong for its state is just malformed input for that state. For example, a request sent where the authentication message is expected has `05`, not `01`, as its first byte, so the proxy closes.

### Timing

- **Handshake timeout:** the greeting, the authentication and the request must **all** have arrived within `handshake_timeout` seconds of accepting the connection. It is one deadline for the whole handshake, not a limit on each read. When it passes, the proxy closes and sends nothing.
- **Connect timeout:** `connect_timeout` seconds per address.
- **Idle timeout:** during the relay, a session in which no byte is read from or written to either side for `idle_timeout` seconds is closed. `0` turns this off. A write that makes no progress for that long ends the session too.
- **Grace:** after Ctrl-C, open sessions have `grace` seconds to finish.
- SOCKS has no keepalives, retransmissions or sequence numbers of its own.

### Example sessions

`C:` is what the client sends, `S:` what it receives, `D:` the destination.

**Without authentication**, from connect to close. The client asks `127.0.0.1:8000` for a page:

```text
C: (connects to 1080)
C: 05 01 00
S: 05 00
C: 05 01 00 01 7f 00 00 01 1f 40
                                        (proxy connects to 127.0.0.1:8000)
S: 05 00 00 01 7f 00 00 01 d4 31
C: GET / HTTP/1.0\r\n\r\n           →   D: GET / HTTP/1.0\r\n\r\n
C: (FIN)                            →   D: (FIN)
S: HTTP/1.0 200 OK\r\n...           ←   D: HTTP/1.0 200 OK\r\n...
S: (FIN)                            ←   D: (FIN)
                                        (proxy closes both)
```

and the proxy logs:

```text
closed 127.0.0.1:52744 -> 127.0.0.1:8000 user -: 18 bytes up, 19 bytes down, done
```

**With authentication**, to a name:

```text
C: 05 02 00 02
S: 05 02
C: 01 05 61 6c 69 63 65 06 73 33 63 72 65 74
S: 01 00
C: 05 01 00 03 09 6c 6f 63 61 6c 68 6f 73 74 1f 40
S: 05 00 00 01 7f 00 00 01 d4 32
C: PING\n                           →   D: PING\n
S: PONG\n                           ←   D: PONG\n
```

### Error and edge-case examples

**Split delivery.** A greeting and a request may arrive a byte at a time:

```text
C: 05                 (pause)
C: 01                 (pause)
C: 00
S: 05 00
```

**Everything at once.** A client may send the greeting, the request and its first data in one write. The proxy answers each in turn and forwards the data:

```text
C: 05 01 00 | 05 01 00 01 7f 00 00 01 1f 40 | hello
S: 05 00 | 05 00 00 01 7f 00 00 01 d4 31
D: hello
```

**Truncated.** The client stops in the middle of a message:

```text
C: 05 02 00
C: (FIN)
S: (closes, sends nothing)
```

**Silent.** With `handshake_timeout` 1:

```text
C: 05 01
S: (closes after 1 second, sends nothing)
```

**Oversized.** No message can be longer than its length bytes allow. A greeting with 255 methods is valid:

```text
C: 05 FF 00*255        (NMETHODS 255: here, 255 copies of method 00)
S: 05 00
```

**Unknown address type:**

```text
C: 05 01 00 05 7f 00 00 01 1f 40
S: 05 08 00 01 00 00 00 00 00 00
S: (end of stream)
```

**Out of state.** A request where the greeting belongs: `05 01 00 01 ...` reads as "one method, `00`", so the proxy answers `05 00` and then takes `01 ...` for the start of the request, whose `VER` is wrong: it closes.

**Nothing listens at the destination:**

```text
S: 05 05 00 01 00 00 00 00 00 00
S: (end of stream)
```

**The proxy is full** (`max_connections` 1, one connection open):

```text
C2: (connects)
C2: (end of stream)
```

## Behavior

- **R1.** `--help` and `--version` work and exit with status 0.
- **R2.** `check` prints the settings as in [`check` output](#check-output), exits with status 0 and opens no socket. It never prints a password.
- **R3.** A bad option or value, a bad [user](#users), or a breach of [the open proxy rule](#the-open-proxy-rule), is exit status 2.
- **R4.** `serve` binds the listen address and logs `listening on ADDRESS` to stderr, with the address actually bound. If it cannot bind, it exits with status 1.
- **R5.** The [greeting](#greeting) is answered as specified.
- **R6.** With users configured, [authentication](#authentication) is required and checked as specified. A failure logs a line containing `authentication failed for PEER`.
- **R7.** A [request](#request) is validated in the order given, and only `CONNECT` is served.
- **R8.** Every failure answer is followed by [a clean close](#closing-after-a-failure).
- **R9.** A successful `CONNECT` is answered with `05 00` and the bound address, sent only once the destination is connected.
- **R10.** Bytes are [relayed](#relay) unchanged in both directions at once, including bytes the client sent before the reply.
- **R11.** A half-close is passed on, and the other direction keeps working.
- **R12.** IPv4, domain name and IPv6 destinations work, and every address of a name is tried.
- **R13.** A failed connection gets the right [reply code](#reply-codes).
- **R14.** The [destination rules](#destination-rules) are enforced.
- **R15.** `handshake_timeout` is enforced as one deadline.
- **R16.** `idle_timeout` is enforced during the relay.
- **R17.** At most `max_connections` client connections exist at once, counted from `accept` until closed. One more is closed at once, with a log line containing `refused`.
- **R18.** A slow reader causes backpressure: nothing is lost and memory stays bounded.
- **R19.** No session delays another, in any state.
- **R20.** Logging: a session that reached the relay ends with one line `closed PEER -> HOST:PORT user NAME: U bytes up, D bytes down, REASON`. A request that gets a failure reply logs `failed PEER -> HOST:PORT: reply NN` (two hex digits), followed by any explanation; `HOST:PORT` is `?` if the request had no readable destination. `HOST` is as the client gave it, IPv6 in brackets. `NAME` is `-` without authentication. `U` and `D` count relayed bytes only. `REASON` is `done`, `error`, `idle` or `shutdown`, whichever ended the session first. Passwords and relayed bytes are never logged. `serve` writes nothing to stdout.
- **R21.** On Ctrl-C (SIGINT), `serve` logs `shutting down`, stops listening, lets sessions that are relaying continue for up to `grace` seconds, closes those that remain, and exits with status 0 as soon as none is left. Connections still in the handshake or connecting are not waited for beyond the grace period.
- **R22.** Settings follow the precedence and validation in [Configuration](#configuration).

## Limits and timeouts

| Limit | Value |
|---|---|
| Client connections | `max_connections`, default 128 |
| Users | 64 |
| Allowed ports | 64 |
| Buffered data per direction | at most 64 KiB |
| The whole handshake | `handshake_timeout`, default 10 s |
| Connecting, per address | `connect_timeout`, default 10 s |
| Silence during the relay | `idle_timeout`, default 300 s |
| Draining after a failure answer | 2 s, 64 KiB |
| Finishing after Ctrl-C | `grace`, default 10 s |

Each session uses two sockets, and your system limits how many a process may have open (`ulimit -n`). Running out must not stop the proxy.

## Errors and exit codes

| Status | Meaning | Examples |
|---|---|---|
| 0 | Success | `check` passed, `serve` stopped on Ctrl-C |
| 1 | Something went wrong with the network or system | the port cannot be bound |
| 2 | Something is wrong with what you gave the program | unknown flag, value out of range, bad configuration, an open proxy without `--open` |

A failure in one session is logged and never ends the program. Error messages go to stderr, say what was being attempted, and never include a password or a Rust panic.

Logs go to stderr at level `info` unless `RUST_LOG` says otherwise (`check`: `warn`).

## Acceptance criteria

- `cargo run -p draugr-harness -- 33 --bin <path to socksd>` passes every stage.
- `curl` works through it with `--socks5-hostname`, with and without `--proxy-user`.
- Unit tests cover parsing the three messages (including split and truncated input), the destination rules, precedence and the connection limit.
- Integration tests run the proxy against a destination on loopback ports chosen by the system, and check authentication, half-close and large transfers.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
- No `unwrap`, `expect` or panic is reachable from input or I/O.
