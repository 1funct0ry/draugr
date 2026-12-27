# 19. SNTP client and server: specification

## Scope

You build one program, `skew`, that is both client and server for the **Simple Network Time Protocol** (SNTP), the small subset of NTP version 4. The client measures how far your clock is from a server's clock. The server answers such questions.

NTP is defined by [RFC 5905](https://www.rfc-editor.org/rfc/rfc5905). SNTP is not a separate protocol: it is the same 48-byte packet, used without NTP's clock selection and clock discipline algorithms ([section 14](https://www.rfc-editor.org/rfc/rfc5905#section-14)). RFC 5905 replaced [RFC 4330](https://www.rfc-editor.org/rfc/rfc4330), the older SNTP document, but RFC 4330 still gives the clearest rules for a small client and server, and this spec follows several of them.

**Implemented:** client/server mode (unicast), the 48-byte header, offset and delay measurement, several samples, retries, the Kiss-o'-Death packet, rate limiting in the server, a configuration file and a clean shutdown.

**Left out:**

- **Setting your clock.** `skew` only reports. Changing the clock needs administrator rights and care.
- **Authentication** (the MAC of RFC 5905 section 7.3, [RFC 8573](https://www.rfc-editor.org/rfc/rfc8573), and Network Time Security) and **extension fields** ([section 7.5](https://www.rfc-editor.org/rfc/rfc5905#section-7.5), [RFC 7822](https://www.rfc-editor.org/rfc/rfc7822)). Extra bytes after the header are ignored, where a full server would reject a bad MAC.
- **Broadcast, multicast and symmetric modes**, and the interleaved modes of [RFC 9769](https://www.rfc-editor.org/rfc/rfc9769). The server does answer a symmetric active request, as RFC 4330 asks.
- **The NTP algorithms** (RFC 5905 sections 9 to 13), apart from a much simplified clock filter: of several samples, the one with the shortest delay wins.
- **Root delay and root dispersion** are sent as zero and ignored on receipt. **Precision** is a constant.
- Running on the standard port by default.

Three errata matter here. [Erratum 3007](https://www.rfc-editor.org/errata/eid3007): a client told `RATE` must *increase* its polling interval, not reduce it. [Erratum 4504](https://www.rfc-editor.org/errata/eid4504): the leap indicator warns of a leap second at the end of the current *day*. [Erratum 3126](https://www.rfc-editor.org/errata/eid3126) (held for document update): the packet mode values in Figure 1 are swapped. A client sends mode 3 and a server answers with mode 4.

The RFCs define what goes over the network. The command line, the output format, the configuration file, the defaults and the limits below are this tutorial's own rules.

## Command line

```text
skew query [--host <HOST>] [--port <PORT>] [--timeout <SECS>] [--retries <N>]
           [--samples <N>] [--interval <MS>] [--config <FILE>]
skew serve [--host <HOST>] [--port <PORT>] [--refid <ID>] [--offset <SECS>]
           [--clock <UNIX_SECS>] [--unsynchronized] [--min-interval <SECS>]
           [--config <FILE>]
skew --help | --version
```

| Command | Effect |
|---|---|
| `query` | Ask a server and print how far your clock is from it |
| `serve` | Answer SNTP requests |

| Flag | Commands | Environment variable | Default | Allowed |
|---|---|---|---|---|
| `--host` | both | `SKEW_HOST` | `127.0.0.1` | IP address or host name |
| `--port` | `query` | `SKEW_PORT` | `1123` | 1 to 65535 |
| `--port` | `serve` | `SKEW_PORT` | `1123` | 0 to 65535, where 0 lets the system choose |
| `--timeout` | `query` | `SKEW_TIMEOUT` | `2` | seconds, 1 to 60; the wait for each attempt |
| `--retries` | `query` | `SKEW_RETRIES` | `2` | 0 to 10 |
| `--samples` | `query` | `SKEW_SAMPLES` | `1` | 1 to 8 |
| `--interval` | `query` | `SKEW_INTERVAL` | `2000` | milliseconds between samples, 0 to 60000 |
| `--refid` | `serve` | `SKEW_REFID` | `LOCL` | 1 to 4 printable ASCII characters (`0x21` to `0x7E`) |
| `--offset` | `serve` | `SKEW_OFFSET` | `0` | whole seconds, -1000000000 to 1000000000 |
| `--clock` | `serve` | `SKEW_CLOCK` | none (use the system clock) | -61505152 to 4233462143 |
| `--unsynchronized` | `serve` | none | off | |
| `--min-interval` | `serve` | `SKEW_MIN_INTERVAL` | `0` (no limit) | seconds, 0 to 3600 |
| `--config` | both | `SKEW_CONFIG` | none | path to a TOML file |

`--offset` makes the server lie by a fixed amount, so that you can see your client measure it. `--clock` stops the served clock at one instant, given in seconds since 1970-01-01T00:00:00Z, which makes replies predictable for tests. Negative values are written `--offset=-5`. A fixed clock and a non-zero offset cannot both be in effect.

### Output of `query`

On success, stdout holds these lines in this order, and nothing else:

```text
server: 127.0.0.1:1123
stratum: 1
refid: LOCL
offset: +2.500000 s
delay: 0.500000 s
time: 2026-12-25T09:00:03.125000Z
```

| Line | Meaning |
|---|---|
| `server` | The address that answered, as `IP:PORT` (IPv6 as `[IP]:PORT`) |
| `stratum` | The reply's stratum |
| `refid` | The reply's reference ID, see [Reference ID](#reference-id) |
| `offset` | How far the server's clock is **ahead of** yours, in seconds, with a sign and six decimals |
| `delay` | The round trip time on the network, in seconds, six decimals |
| `time` | The server's time at the moment the reply arrived, in UTC with six decimals: your clock then, plus the offset |

With `--samples` above 1, one more line follows: `samples: K of N`, where `K` samples of `N` requested were successful.

`serve` writes nothing to stdout. All logs and error messages go to stderr. The environment variable `RUST_LOG` controls logging; without it, the level is `info`.

## Configuration

`--config` (or `SKEW_CONFIG`) names a TOML file. No file is read unless one is named. A named file that cannot be read is an error.

```toml
# skew.toml
[client]
host = "127.0.0.1"
port = 1123
timeout = 2
retries = 2
samples = 4
interval_ms = 2000

[server]
host = "127.0.0.1"
port = 1123
refid = "LOCL"
offset = 0
# clock = 1798189200
unsynchronized = false
min_interval = 0
```

`query` uses `[client]`; `serve` uses `[server]`. Both tables and every key are optional. An unknown table or key, a value of the wrong type, or a value outside the allowed range is an error.

For each setting, the first of these that is present wins: **flag, environment variable, configuration file, default**. `unsynchronized` is on if either the flag is given or the file says `true`.

## Protocol

### Overview

There are two roles. The **server** waits on a UDP port. The **client** sends one request datagram and the server sends one reply datagram. That exchange is the whole session: there is no connection, no greeting and no goodbye. The server keeps nothing about the client, apart from what rate limiting needs.

The standard port is **123**, which needs administrator rights to listen on; `skew` uses **1123** by default. A client sends from a port the system chooses ([RFC 9109](https://www.rfc-editor.org/rfc/rfc9109) asks for this), and the server replies to whatever address and port the request came from.

### Message format

Request and reply have the same layout: a header of **48 bytes**. All numbers are **big-endian** (network byte order).

```text
 byte    0        1        2        3
      +--------+--------+--------+--------+
   0  |LI VN Md|Stratum |  Poll  |Precisn |
      +--------+--------+--------+--------+
   4  |            Root Delay             |
      +-----------------------------------+
   8  |          Root Dispersion          |
      +-----------------------------------+
  12  |           Reference ID            |
      +-----------------------------------+
  16  |        Reference Timestamp        |
      |                                   |
      +-----------------------------------+
  24  |         Origin Timestamp          |
      |                                   |
      +-----------------------------------+
  32  |         Receive Timestamp         |
      |                                   |
      +-----------------------------------+
  40  |        Transmit Timestamp         |
      |                                   |
      +-----------------------------------+
```

The first byte packs three fields. Bit 7 is the most significant:

```text
 bit    7   6     5   4   3     2   1   0
      +-------+ +-----------+ +-----------+
      |  LI   | |    VN     | |   Mode    |
      +-------+ +-----------+ +-----------+
```

| Offset | Size | Field | Type | Meaning and allowed values |
|---|---|---|---|---|
| 0 | 2 bits | LI, leap indicator | unsigned | 0 no warning; 1 the last minute of today has 61 seconds; 2 it has 59; 3 the clock is not synchronized |
| 0 | 3 bits | VN, version | unsigned | 4 for NTPv4; 1 to 4 are accepted |
| 0 | 3 bits | Mode | unsigned | 1 symmetric active, 2 symmetric passive, 3 client, 4 server, 5 broadcast, 6 control, 7 private; 0 reserved |
| 1 | 1 | Stratum | unsigned | Distance from a reference clock: 1 is attached to one, 2 to 15 are further away. 0 means unspecified (see [Kiss-o'-Death](#kiss-o-death)); 16 and above mean unsynchronized or reserved |
| 2 | 1 | Poll | signed | log2 of the client's polling interval in seconds |
| 3 | 1 | Precision | signed | log2 of the clock's precision in seconds; -20 (`ec`) is about a microsecond |
| 4 | 4 | Root Delay | short format | Delay to the reference clock. `skew` sends 0 |
| 8 | 4 | Root Dispersion | short format | Error estimate. `skew` sends 0 |
| 12 | 4 | Reference ID | 4 bytes | See [Reference ID](#reference-id) |
| 16 | 8 | Reference Timestamp | timestamp | When the server's clock was last set |
| 24 | 8 | Origin Timestamp | timestamp | T1: the request's transmit timestamp, handed back |
| 32 | 8 | Receive Timestamp | timestamp | T2: when the request reached the server |
| 40 | 8 | Transmit Timestamp | timestamp | T3 in a reply: when it left. In a request, T1 |

The *short format* is 16 bits of seconds and 16 bits of fraction.

#### Timestamp format

An NTP timestamp is 64 bits: a 32-bit unsigned count of **seconds since 1900-01-01T00:00:00Z**, then a 32-bit **binary fraction** of a second.

```text
|<------------ 4 bytes ------------>|<------------ 4 bytes ------------>|
|              seconds              |             fraction              |
```

- The fraction is in units of 2⁻³² second, not nanoseconds or microseconds. `80 00 00 00` is half a second and `40 00 00 00` a quarter.
- Unix time starts 2,208,988,800 seconds later, so `NTP seconds = Unix seconds + 2208988800`.
- The seconds field holds that sum modulo 2³². It wraps to zero on 2036-02-07T06:28:16Z, when **era 1** begins.
- A timestamp of all zeros means "no time", not 1900.
- Converting from nanoseconds may round either way; an error of a nanosecond is far below anything you can measure here.

| Bytes | Instant |
|---|---|
| `83 aa 7e 80 00 00 00 00` | 1970-01-01T00:00:00Z |
| `ee d8 af 10 00 00 00 00` | 2026-12-25T09:00:00Z |
| `ee d8 af 10 80 00 00 00` | 2026-12-25T09:00:00.5Z |
| `ff ff ff ff 00 00 00 00` | 2036-02-07T06:28:15Z |
| `00 00 00 00 40 00 00 00` | 2036-02-07T06:28:16.25Z (era 1) |

#### Reference ID

Four bytes whose meaning depends on the stratum ([section 7.3](https://www.rfc-editor.org/rfc/rfc5905#section-7.3)):

| Stratum | Meaning | How `skew query` prints it |
|---|---|---|
| 0 | A kiss code in ASCII | (only in the error message) |
| 1 | The kind of reference clock in ASCII, left justified, padded with zeros: `GPS`, `PPS`, `LOCL` (an uncalibrated local clock) | The text, without trailing zeros; any byte outside `0x20` to `0x7E` as `?` |
| 2 to 15 | The server this server gets its time from: its IPv4 address, or a hash of its IPv6 address | Dotted decimal, such as `192.0.2.7` |

The `skew` server is always stratum 1 (or 0 with `--unsynchronized`) and sends `--refid`, padded with zeros. Its default, `LOCL`, says honestly that the clock has no reference.

### Framing

One datagram is one message. A datagram arrives whole or not at all, and two are never joined, so there are no delimiters and no length field.

- A datagram of fewer than **48 bytes** is not an SNTP message and is ignored.
- A longer datagram carries extension fields or a MAC. `skew` reads the first 48 bytes and ignores the rest, both as server and as client.

### Commands and replies

SNTP has no commands. The **mode** says what a packet is, and the **stratum** and **leap indicator** say whether a reply can be trusted.

#### Client request (mode 3)

| Field | Value |
|---|---|
| LI, VN, Mode | 0, 4, 3: the byte `23` |
| Transmit Timestamp | T1, the client's clock as the request is sent |
| Everything else | zero |

```text
00000000: 2300 0000 0000 0000 0000 0000 0000 0000  #...............
00000010: 0000 0000 0000 0000 0000 0000 0000 0000  ................
00000020: 0000 0000 0000 0000 eed8 af10 0000 0000  ................
```

The client's clock need not be right: T1 comes back untouched and is only compared with the client's own T4.

#### Server reply (mode 4)

| Field | Value set by a `skew` server |
|---|---|
| LI | 0, or 3 when unsynchronized |
| VN | copied from the request |
| Mode | 4 (2 if the request was mode 1) |
| Stratum | 1, or 0 when unsynchronized |
| Poll | copied from the request |
| Precision | -20 (`ec`) |
| Root Delay, Root Dispersion | 0 |
| Reference ID | the `--refid` text |
| Reference Timestamp | the served clock when the server started |
| Origin Timestamp | the request's Transmit Timestamp, **copied bit for bit** |
| Receive Timestamp | the served clock when the request arrived |
| Transmit Timestamp | the served clock as the reply is sent |

A server started with `--clock 1798189200` answers the request above with:

```text
00000000: 2401 00ec 0000 0000 0000 0000 4c4f 434c  $...........LOCL
00000010: eed8 af10 0000 0000 eed8 af10 0000 0000  ................
00000020: eed8 af10 0000 0000 eed8 af10 0000 0000  ................
```

| Offset | Bytes | Field | Value |
|---|---|---|---|
| 0 | `24` | LI, VN, Mode | `00 100 100`: 0, 4, 4 |
| 1 | `01` | Stratum | 1 |
| 2 | `00` | Poll | 0 |
| 3 | `ec` | Precision | -20 |
| 4 | `00 00 00 00` | Root Delay | 0 |
| 8 | `00 00 00 00` | Root Dispersion | 0 |
| 12 | `4c 4f 43 4c` | Reference ID | `LOCL` |
| 16 | `ee d8 af 10 00 00 00 00` | Reference Timestamp | 2026-12-25T09:00:00Z |
| 24 | `ee d8 af 10 00 00 00 00` | Origin Timestamp | the request's T1 |
| 32 | `ee d8 af 10 00 00 00 00` | Receive Timestamp | T2 |
| 40 | `ee d8 af 10 00 00 00 00` | Transmit Timestamp | T3 |

#### Symmetric active and passive (modes 1 and 2)

Some older clients send mode 1. A server answers it exactly like mode 3, but with mode 2 (first byte `22`).

```text
request:  first byte 21   (LI 0, VN 4, mode 1)
reply:    first byte 22   (LI 0, VN 4, mode 2)
```

#### Unsynchronized reply

A server that does not know the time still answers, so that the client learns that it is reachable:

```text
00000000: e400 00ec 0000 0000 0000 0000 494e 4954  ............INIT
00000010: 0000 0000 0000 0000 eed8 af10 0000 0000  ................
00000020: 0000 0000 0000 0000 0000 0000 0000 0000  ................
```

`e4` is LI 3, VN 4, mode 4. The stratum is 0, the reference ID is `INIT`, the origin timestamp is copied as always, and the other three timestamps are zero.

#### Kiss-o'-Death

A reply with **stratum 0** is a *Kiss-o'-Death* (KoD) packet ([section 7.4](https://www.rfc-editor.org/rfc/rfc5905#section-7.4)). It carries no time. The reference ID is a four-letter code that says why.

| Code | Meaning | What a client must do |
|---|---|---|
| `DENY` | Access denied | Stop sending to this server |
| `RSTR` | Access restricted by policy | Stop sending to this server |
| `RATE` | You are asking too often | Ask less often |
| `INIT` | Not yet synchronized | Do not use the reply |
| others | Status reports | Do not use the reply |

`skew query` treats every code the same way: it sends no more requests in this run, which satisfies each rule above.

A rate-limited reply from `skew serve`:

```text
00000000: e400 00ec 0000 0000 0000 0000 5241 5445  ............RATE
00000010: 0000 0000 0000 0000 eed8 af10 0000 0000  ................
00000020: 0000 0000 0000 0000 0000 0000 0000 0000  ................
```

It is the unsynchronized reply with `RATE` in place of `INIT`.

### States

**Server.** Each datagram is handled on its own:

| Condition, checked in order | Action |
|---|---|
| Shorter than 48 bytes | Ignore |
| Version 0, 5, 6 or 7 | Ignore |
| Mode not 1 or 3 | Ignore |
| Rate limit: this address had an answer less than `min-interval` ago | Send a `RATE` KoD |
| `--unsynchronized` | Send the unsynchronized reply |
| Otherwise | Send the time |

Ignoring mode 4 matters: if servers answered replies, two of them could be made to answer each other for ever.

**Client**, for one request:

| Datagram received while waiting | Action |
|---|---|
| Shorter than 48 bytes | Ignore, keep waiting |
| Mode not 4, or version not 1 to 4 | Ignore, keep waiting |
| Origin Timestamp differs from the T1 of **this** request | Ignore, keep waiting |
| Stratum 0 | Fail: Kiss-o'-Death |
| LI 3, or stratum 16 or more | Fail: unsynchronized |
| Receive or Transmit Timestamp all zeros | Fail: invalid timestamp |
| Otherwise | Success |

The origin check is what ties a reply to your question. It rejects late replies to earlier attempts, duplicates, and forgeries from someone who cannot see your packets. Until it passes, nothing in a datagram can be believed, which is why the first three rows ignore and do not fail.

### Timing

- The server replies as soon as a request arrives, and never resends.
- **Waiting.** The client waits `timeout` seconds for each attempt. Ignored datagrams do not extend the wait.
- **Retries.** After a timeout the client sends a **new** request, with a new T1, up to `retries` more times. With the defaults it gives up on a sample after 6 seconds.
- **Samples.** The client waits `interval` milliseconds after one sample before starting the next.
- **Manners.** Public servers are shared. Do not ask one more than you need to: the defaults send one request, and 2 seconds apart is the closest spacing to use with `--samples` against a server that is not yours. RFC 4330 asks automatic clients to poll no more than once a minute.

### Offset and delay

Four timestamps describe one exchange ([section 8](https://www.rfc-editor.org/rfc/rfc5905#section-8)):

```text
 client clock     T1                                T4
                   \                                /
                    \ request                      / reply
                     \                            /
 server clock        T2 ------------------------ T3
```

T1 is read by the client as it sends, T2 and T3 by the server, and T4 by the client as the reply arrives. T4 is not in any packet.

```text
offset = ((T2 - T1) + (T3 - T4)) / 2
delay  = (T4 - T1) - (T3 - T2)
```

The offset is how far the server is ahead of the client. It assumes that the request and the reply spent the same time on the network; if they did not, the error is at most half the delay. The delay can come out slightly negative when the two clocks run at different speeds, and is then taken as zero.

Each bracket is a difference of two 64-bit timestamps, taken modulo 2⁶⁴ and read as a **signed** number. This gives the right answer across the 2036 wrap, as long as the clocks are less than 68 years apart. The sum of two differences can need one bit more than 64.

`time` is computed as the client's clock at T4 plus the offset, so it needs no guess about the era.

### Example sessions

`C:` is sent by the client and `S:` by the server. In this exchange the server's clock is 2.5 seconds ahead, each direction takes 0.25 seconds, and the server spends 0.125 seconds on the request.

```text
C: 2300 0000 0000 0000 0000 0000 0000 0000
   0000 0000 0000 0000 0000 0000 0000 0000
   0000 0000 0000 0000 eed8 af10 0000 0000     T1 = 09:00:00.000 (client)

S: 2401 00ec 0000 0000 0000 0000 4c4f 434c
   eed8 af00 0000 0000 eed8 af10 0000 0000     origin = T1
   eed8 af12 c000 0000 eed8 af12 e000 0000     T2 = 09:00:02.750, T3 = 09:00:02.875 (server)

C: (receives it at T4 = 09:00:00.625 by its own clock)
```

| Quantity | Calculation | Result |
|---|---|---|
| T2 - T1 | 02.750 - 00.000 | 2.750 |
| T3 - T4 | 02.875 - 00.625 | 2.250 |
| offset | (2.750 + 2.250) / 2 | **+2.500000 s** |
| delay | (00.625 - 00.000) - (02.875 - 02.750) | **0.500000 s** |
| time | 00.625 + 2.500 | **09:00:03.125000** |

**Several samples.** Each is a complete exchange of its own:

```text
C: request (T1 = a)          S: reply (origin = a)     delay 0.300 s
   ... interval ...
C: request (T1 = b)          S: reply (origin = b)     delay 0.001 s   <- shortest, printed
```

A short round trip leaves the least room for the two directions to differ, so that sample is the most trustworthy.

### Error and edge-case examples

**Too short.** A request of 47 bytes, or a reply of 47 bytes, is ignored.

**Extra bytes.** A request of 68 bytes (a header and a 20-byte MAC) is answered with exactly 48 bytes.

**Wrong mode.** A datagram with first byte `24` (mode 4) or `25` (mode 5) sent to the server gets no reply.

**Wrong version.** First byte `03` (version 0) or `2b` (version 5) gets no reply. `1b` (version 3, mode 3) is answered with `1c`.

**A bogus reply first.** The client ignores it and takes the real one:

```text
C: request, T1 = a
S: reply, origin = 01 02 03 04 05 06 07 08     ignored
S: reply, origin = a                           accepted
```

**A lost datagram.**

```text
C: request, T1 = a
   ... timeout ...
C: request, T1 = b
S: reply, origin = a     (late: ignored)
S: reply, origin = b     accepted
```

**Kiss-o'-Death.**

```text
C: request
S: e4 00 ... 44 45 4e 59 ...     (stratum 0, DENY)

stderr contains: kiss-o'-death DENY
exit status 1
```

**Nothing is listening.** The system usually receives an ICMP "port unreachable" message and reports it on the client's next receive; if it does not, the client times out.

**Delivery.** UDP cannot split a message across reads or deliver two in one read, so those cases do not arise. Loss, duplication and reordering do, and the origin check and retries cover them.

## Behavior

### Client

- **R1.** A request is 48 bytes as in [Client request](#client-request-mode-3): first byte `23`, bytes 1 to 39 zero, and the client's current clock in bytes 40 to 47.
- **R2.** On success, `query` prints `server`, `stratum` and `refid` lines as in [Output of query](#output-of-query).
- **R3.** The reference ID is printed as in [Reference ID](#reference-id).
- **R4.** Datagrams shorter than 48 bytes, with a mode other than 4, a version outside 1 to 4, or an origin timestamp other than this request's T1 are ignored. So are datagrams from any address but the server's. Bytes after the 48th are ignored.
- **R5.** A reply with stratum 0 is an error whose message contains `kiss-o'-death` and the code, with non-printable bytes replaced by `?`.
- **R6.** A reply with LI 3 or a stratum of 16 or more is an error containing `unsynchronized`. A reply whose receive or transmit timestamp is zero is an error containing `invalid timestamp`.
- **R7.** The `offset` line follows [Offset and delay](#offset-and-delay), with a sign.
- **R8.** The `delay` line follows [Offset and delay](#offset-and-delay), and is never negative.
- **R9.** The `time` line is the client's clock at T4 plus the offset.
- **R10.** An attempt with no acceptable reply within `timeout` ends with `timed out`. Ignored datagrams do not extend it.
- **R11.** After a timeout the client sends a new request with a new T1, at most `retries` times. A reply to an earlier attempt is then ignored.
- **R12.** With `--samples N`, the client makes N exchanges, `interval` apart, prints the one with the shortest delay and adds `samples: K of N`. A sample that fails is logged. The command fails only if none succeeds.
- **R13.** A Kiss-o'-Death is never retried, and ends sampling. If a sample had already succeeded, the result is printed and the exit status is 0.
- **R14.** A failure to resolve, send or receive is reported on stderr with the address, such as `127.0.0.1:1123`.

### Server

- **R15.** `serve` logs `listening on HOST:PORT` to stderr, with the address it actually bound. If it cannot bind, it fails with the address.
- **R16.** A mode 3 request receives exactly one 48-byte reply to its source address, with the fields in [Server reply](#server-reply-mode-4).
- **R17.** The served clock is the system clock plus `--offset`, or the instant given by `--clock`.
- **R18.** A mode 1 request receives a reply with mode 2. Other modes get no reply.
- **R19.** Datagrams shorter than 48 bytes, or with version 0 or above 4, get no reply. Bytes after the 48th are ignored.
- **R20.** With `--unsynchronized`, every reply is as in [Unsynchronized reply](#unsynchronized-reply).
- **R21.** With `--min-interval` above 0, a request from an IP address that was sent the time (or the unsynchronized reply) less than that many seconds ago receives a `RATE` KoD instead. The interval is measured on a monotonic clock, from the last reply that was not a KoD.
- **R22.** The server remembers at most 1024 addresses. Expired entries are dropped; if all are current, the oldest is replaced.
- **R23.** An error on one datagram is logged and does not stop the server.

### Both commands

- **R24.** Settings follow the precedence and validation in [Configuration](#configuration).
- **R25.** On Ctrl-C (SIGINT), `serve` stops and exits with status 0.
- **R26.** `--help` and `--version` work and exit with status 0.

## Limits and timeouts

| Limit | Value |
|---|---|
| Header length | 48 bytes |
| Reply sent by the server | 48 bytes, never more than the request |
| Wait per attempt | `timeout`, default 2 s |
| Attempts per sample | `retries` + 1, default 3 |
| Samples | 1 to 8 |
| Addresses remembered for rate limiting | 1024 |

A UDP source address can be forged, so a server can be made to send its replies to a third party. NTP's old control commands, whose replies were hundreds of times larger than the request, were used for very large attacks in this way. A `skew` reply is never larger than its request. Listen on `127.0.0.1` unless you have a reason not to.

Plain NTP is not authenticated: someone on the path can tell your client any time they like.

## Errors and exit codes

| Status | Meaning | Examples |
|---|---|---|
| 0 | Success | result printed, server stopped by Ctrl-C |
| 1 | Something went wrong on the network | timeout, kiss-o'-death, unsynchronized server, cannot bind |
| 2 | Something is wrong with what you gave the program | unknown flag, value out of range, bad configuration, `--clock` with `--offset` |

Error messages go to stderr, say what was being attempted, and never include a Rust panic.

## Acceptance criteria

- `cargo run -p draugr-harness -- 19 --bin <path to skew>` passes every stage.
- `skew query` against `skew serve --offset 100` reports an offset within a few milliseconds of +100 s.
- `skew query` gets an answer from a public NTP server, such as `--host pool.ntp.org --port 123`, if your network allows it.
- Unit tests cover timestamp conversion including the values in [Timestamp format](#timestamp-format), the offset and delay example above, a difference across the 2036 wrap, packet encoding and parsing, and the rate limiter's 1024 bound.
- Integration tests run the server on a loopback port chosen by the system and query it.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
- No `unwrap`, `expect` or panic is reachable from input or I/O.
