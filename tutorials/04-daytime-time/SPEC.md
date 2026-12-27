# 04. Daytime and Time: specification

## Scope

You build one program, `tod` ("time of day"), that is both client and server for two small protocols:

- **Daytime** ([RFC 867](https://www.rfc-editor.org/rfc/rfc867)): the date and time as a line of text for people to read.
- **Time** ([RFC 868](https://www.rfc-editor.org/rfc/rfc868)): the date and time as a 32-bit number for programs to read.

Each RFC is two pages and defines its service over both TCP and UDP.

**Implemented:** both protocols over both transports, client and server, a configuration file and a clean shutdown.

**Left out:** time zones (everything is UTC), setting your system clock, correcting for network delay (that is what SNTP does, in tutorial 19), and running on the standard ports by default.

The RFCs define only what goes over the network. The command line, the configuration file, the fixed daytime format, the reading of values after 2036 and the limits below are this tutorial's own rules.

Two errata apply, neither of which changes behavior. [Erratum 2528](https://www.rfc-editor.org/errata/eid2528) notes that the Time value is unsigned, so the RFC's negative example cannot be sent. [Erratum 8551](https://www.rfc-editor.org/errata/eid8551) corrects the weekday in the Daytime example.

## Command line

```text
tod daytime [--host <HOST>] [--port <PORT>] [--udp] [--timeout <SECS>] [--retries <N>] [--config <FILE>]
tod time    [--host <HOST>] [--port <PORT>] [--udp] [--timeout <SECS>] [--retries <N>] [--config <FILE>]
tod serve   [--host <HOST>] [--daytime-port <PORT>] [--time-port <PORT>]
            [--clock <UNIX_SECS>] [--config <FILE>]
tod --help | --version
```

| Command | Effect |
|---|---|
| `daytime` | Ask a Daytime server and print its answer |
| `time` | Ask a Time server and print the time it sent |
| `serve` | Run both services, over TCP and UDP |

| Flag | Commands | Environment variable | Default | Allowed |
|---|---|---|---|---|
| `--host` | all | `TOD_HOST` | `127.0.0.1` | IP address or host name |
| `--port` | `daytime`, `time` | `TOD_PORT` | `1313` for `daytime`, `3737` for `time` | 1 to 65535 |
| `--udp` | `daytime`, `time` | none | off | |
| `--timeout` | `daytime`, `time` | `TOD_TIMEOUT` | `3` | seconds, 1 to 3600 |
| `--retries` | `daytime`, `time` | `TOD_RETRIES` | `2` | 0 to 10; used only with `--udp` |
| `--daytime-port` | `serve` | `TOD_DAYTIME_PORT` | `1313` | 0 to 65535, where 0 lets the system choose |
| `--time-port` | `serve` | `TOD_TIME_PORT` | `3737` | 0 to 65535, where 0 lets the system choose |
| `--clock` | `serve` | `TOD_CLOCK` | none (use the system clock) | -61505152 to 4233462143 |
| `--config` | all | `TOD_CONFIG` | none | path to a TOML file |

`--clock` stops the clock: the server reports that one instant, given in seconds since 1970-01-01T00:00:00Z, for as long as it runs. It makes the server's output predictable, which tests need. A negative value is written `--clock=-5`.

`daytime` and `time` write only the answer to stdout. `serve` writes nothing to stdout. All logs and error messages go to stderr. The environment variable `RUST_LOG` controls logging; without it, the level is `info`.

## Configuration

`--config` (or `TOD_CONFIG`) names a TOML file. No file is read unless one is named. A named file that cannot be read is an error.

```toml
# tod.toml
[server]
host = "127.0.0.1"
daytime_port = 1313
time_port = 3737
# clock = 1798189200

[client]
host = "127.0.0.1"
daytime_port = 1313
time_port = 3737
timeout = 3
retries = 2
```

`serve` uses `[server]`; `daytime` and `time` use `[client]`. Both tables and every key are optional. An unknown table or key, a value of the wrong type, or a value outside the allowed range is an error. `daytime` uses `daytime_port` and `time` uses `time_port`; `--port` and `TOD_PORT` override whichever applies.

For each setting, the first of these that is present wins: **flag, environment variable, configuration file, default**.

`serve` refuses the same non-zero number for the daytime and time ports.

## Protocol

### Overview

There are two roles. The **server** waits on a port. The **client** asks.

| Service | Standard port | `tod` default | Reply |
|---|---|---|---|
| Daytime | 13, TCP and UDP | 1313 | a line of text |
| Time | 37, TCP and UDP | 3737 | 4 bytes |

The standard ports need administrator rights on most systems.

Neither protocol has a request in any meaningful sense. Over **TCP**, opening the connection is the request: the server sends its answer and closes. Over **UDP** there is no connection, so the client must send a datagram to give the server an address to answer. RFC 868 says that datagram is empty; RFC 867 says its contents are ignored. A `tod` client sends an empty one for both, and a `tod` server accepts any contents for both.

### Message format

#### Daytime reply

RFC 867 sets no syntax. It recommends printable ASCII, space, CR and LF, on one line. A `tod` server uses the first of the RFC's two popular forms, always in UTC. In [ABNF](https://www.rfc-editor.org/rfc/rfc5234):

```abnf
reply    = weekday "," SP month SP day "," SP year SP time "-UTC" CRLF
weekday  = "Monday" / "Tuesday" / "Wednesday" / "Thursday"
         / "Friday" / "Saturday" / "Sunday"
month    = "January" / "February" / "March" / "April" / "May" / "June"
         / "July" / "August" / "September" / "October" / "November" / "December"
day      = 1*2DIGIT                    ; no leading zero
year     = 4DIGIT
time     = 2DIGIT ":" 2DIGIT ":" 2DIGIT ; 24-hour clock
```

A `tod` client accepts **any** bytes, because other servers use other formats.

#### Time reply

Exactly four bytes: an unsigned 32-bit integer in **network byte order** (big-endian, most significant byte first).

```text
 byte 0    byte 1    byte 2    byte 3
+---------+---------+---------+---------+
|        seconds since 1900-01-01       |
+---------+---------+---------+---------+
 most significant       least significant
```

| Offset | Size | Field | Type | Byte order | Allowed values |
|---|---|---|---|---|---|
| 0 | 4 | seconds | unsigned integer | big-endian | any |

The number counts seconds since 1900-01-01T00:00:00Z, ignoring leap seconds. Unix time counts from 1970, and there are **2,208,988,800** seconds between the two, so:

- `seconds since 1900 = unix seconds + 2208988800`

#### The year 2036

A 32-bit count from 1900 runs out at 2036-02-07T06:28:16Z, when it returns to zero. The server therefore sends the low 32 bits of the count (the count modulo 2³²).

The client has to guess which lap it is on. `tod` uses the rule that [RFC 4330 section 3](https://www.rfc-editor.org/rfc/rfc4330#section-3) suggests for the same problem in NTP:

| Highest bit of the value | Value | Meaning |
|---|---|---|
| set | 2147483648 to 4294967295 | seconds since 1900: 1968-01-20 to 2036-02-07 |
| clear | 0 to 2147483647 | seconds since 1900, **plus 4294967296**: 2036-02-07 to 2104-02-26 |

This is why `--clock` only accepts instants from 1968-01-20T03:14:08Z to 2104-02-26T09:42:23Z: outside that range the client would read a different date from the one the server meant.

### Framing

- **Daytime over TCP:** the reply ends when the server closes its side. A newline does not end it.
- **Time over TCP:** the reply is the first four bytes. The client does not wait for the close, and ignores anything after them. Fewer than four bytes before the close is an error.
- **UDP:** one datagram is one whole message. A datagram arrives complete or not at all, and two are never joined. A Time datagram that is not exactly four bytes long is an error.

A datagram larger than the buffer you receive it into is cut short, usually without an error. A client must be able to tell "too long" from "just right".

The client accepts a Daytime reply of at most **1024 bytes**.

### Commands and replies

The protocols have no commands, opcodes, status codes or flags, and no way to report an error in-band.

| Event | Transport | Who | Meaning |
|---|---|---|---|
| Connect | TCP | client | "Tell me the time" |
| Reply, then close | TCP | server | The answer |
| Close with no bytes | TCP | server | No answer (cannot tell the time, or too busy) |
| Any bytes | TCP | client | No meaning; discarded |
| Any datagram | UDP | client | "Tell me the time" |
| One datagram | UDP | server | The answer |
| Silence | UDP | server | No answer (cannot tell the time, or ignored you) |

### States

**Server, one TCP connection:**

| State | Event | Action | Next state |
|---|---|---|---|
| Accepted, under the connection limit | (immediately) | Send the reply, shut down the sending side | Draining |
| Accepted, at the limit | (immediately) | Close without sending | Closed |
| Draining | Client sends bytes | Discard them | Draining |
| Draining | Client closes, or 1 second has passed | Close | Closed |

As in tutorial 03, draining before closing avoids a TCP reset that could destroy a reply the client has not yet read.

**Server, UDP:** there is no state. Each datagram is handled alone: if its source port is 1024 or higher, send one reply to its source address; otherwise drop it.

**Client over UDP:**

| State | Event | Action | Next state |
|---|---|---|---|
| Start | | Send an empty datagram | Waiting (attempt 1) |
| Waiting | A datagram from the server | Print it, or report it as invalid | Done |
| Waiting | `timeout` passes, attempts left | Send again | Waiting (next attempt) |
| Waiting | `timeout` passes, no attempts left | Report "timed out" | Failed |
| Waiting | The system reports the port unreachable | Report it | Failed |

### Timing

- The server answers as soon as a connection or datagram arrives.
- **TCP client:** `timeout` limits each connection attempt, and is then one deadline for the **whole** reply.
- **UDP client:** UDP does not resend anything, so the client must. It waits `timeout` for a reply, then sends again, `retries` more times. With the defaults it gives up after 9 seconds.
- The server never resends.
- A late reply to an earlier attempt is as good as any other.

### Example sessions

`C:` is sent by the client, `S:` by the server. The server here runs with `--clock 1798189200`, which is 2026-12-25T09:00:00Z.

**Daytime over TCP**

```text
(client connects to port 1313)
S: Friday, December 25, 2026 09:00:00-UTC\r\n
(server shuts down its sending side)
(client reads EOF and closes)
```

The reply is 40 bytes:

```text
00000000: 4672 6964 6179 2c20 4465 6365 6d62 6572  Friday, December
00000010: 2032 352c 2032 3032 3620 3039 3a30 303a   25, 2026 09:00:
00000020: 3030 2d55 5443 0d0a                      00-UTC..
```

`2c` is the comma, `20` a space, `2d` the hyphen before `UTC`, and `0d 0a` is CRLF.

**Daytime over UDP**

```text
C: (a datagram of 0 bytes, to port 1313)
S: Friday, December 25, 2026 09:00:00-UTC\r\n     (one datagram of 40 bytes)
```

**Time over TCP**

```text
(client connects to port 3737)
S: ee d8 af 10
(server shuts down its sending side)
(client has its 4 bytes and closes)
```

| Offset | Bytes | Field | Value |
|---|---|---|---|
| 0 | `ee d8 af 10` | seconds | `0xeed8af10` = 4007178000 |

The highest bit is set, so this is seconds since 1900. Subtract 2208988800 to get the Unix time 1798189200, which is 2026-12-25T09:00:00Z.

**Time over UDP**

```text
C: (a datagram of 0 bytes, to port 3737)
S: ee d8 af 10     (one datagram of 4 bytes)
```

**Values worth testing**

| Bytes | Number | Instant |
|---|---|---|
| `83 aa 7e 80` | 2208988800 | 1970-01-01T00:00:00Z (Unix time 0) |
| `8e f3 05 00` | 2398291200 | 1976-01-01T00:00:00Z (from the RFC) |
| `ff ff ff ff` | 4294967295 | 2036-02-07T06:28:15Z |
| `00 00 00 00` | 0, read as 4294967296 | 2036-02-07T06:28:16Z |
| `80 00 00 00` | 2147483648 | 1968-01-20T03:14:08Z |
| `7f ff ff ff` | 2147483647, read as 6442450943 | 2104-02-26T09:42:23Z |

### Error and edge-case examples

**A TCP reply in pieces.** The client prints the same thing either way.

```text
S: ee d8
   (pause)
S: af 10

stdout: 2026-12-25T09:00:00Z
```

**A truncated Time reply.**

```text
S: ee d8
(server closes)

stderr contains: expected 4 bytes
```

**A Time reply with extra bytes** over TCP: the first four are used. Over UDP, a datagram of 3 or 5 bytes is an error (`expected 4 bytes`).

**An empty Daytime reply** (TCP close with no bytes, or an empty datagram) is an error containing `no daytime`.

**Several messages in one read** cannot occur: TCP carries one reply per connection, and UDP keeps datagrams apart.

**The client talks first** over TCP. Its bytes are discarded and the reply is unchanged.

```text
(client connects)
C: GET / HTTP/1.1\r\n\r\n
S: Friday, December 25, 2026 09:00:00-UTC\r\n
```

**A UDP request with contents** is answered like an empty one, even if it is large.

```text
C: hello\r\n
S: ee d8 af 10
```

**A lost datagram.**

```text
C: (0 bytes)          attempt 1
   ... timeout ...
C: (0 bytes)          attempt 2
S: ee d8 af 10
```

**Nothing is listening.** TCP refuses the connection. For UDP the system usually receives an ICMP "port unreachable" message and reports it on the client's next receive; if it does not, the client times out. Either way the error names the address.

**A reply with unexpected bytes.** A Daytime reply is printed to a terminal, so it is cleaned first:

```text
S: \x1b[2JA\r\n        (bytes 1b 5b 32 4a 41 0d 0a)
stdout: ?[2JA
```

## Behavior

### Client

- **R1.** Over TCP, `daytime` connects, sends nothing, and reads until EOF.
- **R2.** `daytime` prints the reply after these changes: every CR is removed; LF and bytes `0x20` to `0x7E` are kept; every other byte becomes `?`. If the result does not end in a newline, one is added.
- **R3.** A TCP reply split across several packets is treated the same as one sent whole.
- **R4.** A failure to connect, send or receive is reported on stderr with the address, such as `127.0.0.1:1313`.
- **R5.** An empty Daytime reply is an error whose message contains `no daytime`.
- **R6.** If no complete reply arrives in time (see [Timing](#timing)), the client fails with a message containing `timed out`.
- **R7.** A Daytime reply longer than 1024 bytes is an error whose message contains `too large`. One of exactly 1024 bytes is accepted.
- **R8.** `time` reads four bytes and prints the instant as `YYYY-MM-DDTHH:MM:SSZ`, following [The year 2036](#the-year-2036).
- **R9.** A Time reply of fewer than four bytes (over UDP: any length but four) is an error whose message contains `expected 4 bytes`.
- **R10.** With `--udp`, the client sends one empty datagram and takes the first datagram that comes back as the reply.
- **R11.** With `--udp`, the client resends after each `timeout`, at most `retries` times.
- **R12.** With `--udp`, datagrams from any address but the server's are ignored.

### Server

- **R13.** `serve` binds all four sockets (TCP and UDP for each service) before it answers on any of them. If one cannot be bound, it fails with the address.
- **R14.** Once bound, it logs `daytime listening on HOST:PORT` and `time listening on HOST:PORT` to stderr, with the addresses it actually bound. With port 0, the UDP socket takes the number the system gave the TCP listener.
- **R15.** A TCP connection to the daytime port receives the [Daytime reply](#daytime-reply), one to the time port the [Time reply](#time-reply). The server then shuts down its sending side.
- **R16.** With `--clock`, every reply reports that instant. Without it, every reply reports the system clock at the moment of the request.
- **R17.** Each UDP datagram receives exactly one datagram in reply, whatever its contents.
- **R18.** A datagram from a source port below 1024 gets no reply. This stops two services that answer everything from answering each other for ever.
- **R19.** Data from a TCP client is discarded and never stops the client from receiving the reply and EOF.
- **R20.** The server closes a TCP connection when the client closes, or 1 second after sending, whichever comes first.
- **R21.** A TCP client that does not close must not delay any other request.
- **R22.** While 64 TCP connections are open (both services together), a new one is closed without data.
- **R23.** An error on one connection or datagram is logged and does not stop the server.

### All commands

- **R24.** Settings follow the precedence and validation in [Configuration](#configuration).
- **R25.** On Ctrl-C (SIGINT), `serve` stops accepting and answering, lets open connections finish, and exits with status 0.
- **R26.** `--help` and `--version` work and exit with status 0.

## Limits and timeouts

| Limit | Value |
|---|---|
| Daytime reply the client accepts | 1024 bytes |
| Time reply | 4 bytes |
| Client deadline, or wait per UDP attempt | `timeout`, default 3 s |
| UDP attempts | `retries` + 1, default 3 |
| Server drain after sending | 1 s |
| Server send over TCP | 1 s |
| Open TCP connections on the server | 64 |

A UDP reply is larger than the empty request that causes it, and the request's source address can be forged. Public Daytime and Time servers have been abused this way, which is one reason to listen on `127.0.0.1` unless you have a reason not to.

## Errors and exit codes

| Status | Meaning | Examples |
|---|---|---|
| 0 | Success | time printed, server stopped by Ctrl-C |
| 1 | Something went wrong on the network | cannot connect, cannot bind, timeout, bad reply |
| 2 | Something is wrong with what you gave the program | unknown flag, value out of range, bad configuration |

Error messages go to stderr, say what was being attempted, and never include a Rust panic.

## Acceptance criteria

- `cargo run -p draugr-harness -- 4 --bin <path to tod>` passes every stage.
- `nc 127.0.0.1 1313` against your server prints a date and returns, and `nc -u` gets one too.
- Unit tests cover the Time encoding and decoding, including both sides of 2036 and the values in the table above, and the source port rule (R18).
- Integration tests start the server on loopback ports chosen by the system and query it over TCP and UDP.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
- No `unwrap`, `expect` or panic is reachable from input or I/O.
