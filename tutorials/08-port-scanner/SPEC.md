# 08. Port scanner: specification

## Scope

You build one program, `pscan`, that finds out which TCP ports on a host accept connections. There is no port scanning protocol and no RFC for one. A scanner only asks the operating system to open ordinary TCP connections and reads meaning into what comes back, so the rules that matter are those of TCP itself ([RFC 9293](https://www.rfc-editor.org/rfc/rfc9293)).

**Implemented:** a TCP "connect" scan of one host over IPv4 or IPv6, a list of ports and ranges, a pool of worker threads, a timeout, reading the greeting ("banner") an open service sends, a configuration file and a clean stop on Ctrl-C.

**Left out:** UDP scanning, half-open ("SYN") scanning and everything else that needs raw sockets, several hosts or address blocks in one run, operating system or version detection, sending probes to make a service talk, and any attempt to avoid being noticed.

> **Only scan machines that are yours, or that you have written permission to test.** Scanning other people's hosts can break the law and your provider's rules. Every example here scans `127.0.0.1`.

The command line, the configuration file, the output format, the three state names and the limits below are this tutorial's own rules.

## Command line

```text
pscan scan <HOST> [--ports <LIST>] [--timeout-ms <MS>] [--workers <N>] [--all]
                  [--banner] [--banner-timeout-ms <MS>] [--config <FILE>]
pscan --help | --version
```

`<HOST>` is an IP address or a host name. It is required and has no default, so that nothing is ever scanned by accident.

| Flag | Environment variable | Default | Allowed |
|---|---|---|---|
| `-p`, `--ports` | `PSCAN_PORTS` | `1-1024` | a [port list](#port-list) |
| `--timeout-ms` | `PSCAN_TIMEOUT_MS` | `1000` | 1 to 60000 |
| `--workers` | `PSCAN_WORKERS` | `64` | 1 to 1024 |
| `--all` | none | off | print closed and filtered ports too |
| `--banner` | none | off | read what open ports say |
| `--banner-timeout-ms` | `PSCAN_BANNER_TIMEOUT_MS` | `2000` | 1 to 60000 |
| `--config` | `PSCAN_CONFIG` | none | path to a TOML file |

Stdout carries only results. All logs and error messages go to stderr. The environment variable `RUST_LOG` controls logging; without it, the level is `info`.

### Port list

In [ABNF](https://www.rfc-editor.org/rfc/rfc5234):

```abnf
list = item *("," item)
item = port / port "-" port        ; a single port, or a range
port = 1*5DIGIT                    ; value 1 to 65535
```

- A range includes both ends. The first number must not be greater than the second.
- No spaces, signs or empty items.
- The list may be in any order and may name a port twice. Each port is scanned **once**, and results are in ascending order.

| List | Ports |
|---|---|
| `80` | 80 |
| `22,80,443` | 22, 80, 443 |
| `8000-8002` | 8000, 8001, 8002 |
| `443,80,79-81` | 79, 80, 81, 443 |
| `0`, `65536`, `+80`, `20-10`, `1,,2`, `1-2-3` | errors |

## Configuration

`--config` (or `PSCAN_CONFIG`) names a TOML file. No file is read unless one is named.

```toml
# pscan.toml
[scan]
ports = "1-1024"
timeout_ms = 1000
workers = 64
all = false
banner = false
banner_timeout_ms = 2000
```

The table and every key are optional. A file that cannot be read, an unknown table or key, a value of the wrong type, or a value outside the allowed range is an error. A bad value is an error even when a flag overrides it.

For each setting, the first of these that is present wins: **flag, environment variable, configuration file, default**. `--all` and `--banner` can only turn their setting on; with no flag, the file decides.

## Protocol

### Overview

There are two roles. The **scanner** (the client) opens a connection to each port. The **target** (the server) is whatever is, or is not, on that port. There is no standard port and no application protocol of the scanner's own: the transport is TCP, the scanner speaks first (the `SYN` below), and it never sends a byte of data.

For each port:

1. The scanner asks its operating system to connect.
2. The system sends a segment with the `SYN` flag.
3. The answer, or the lack of one, decides the **state** of the port.
4. If a connection was made, the scanner optionally reads a banner, then closes it.

| State | Meaning | What the scanner saw |
|---|---|---|
| `open` | something accepts connections | the handshake completed |
| `closed` | the host answered, and nothing listens there | a reset (`RST`) |
| `filtered` | no way to tell | no answer in time, or a report that the host or network cannot be reached |

`filtered` usually means a firewall dropped the `SYN`. A host that is switched off looks the same.

### Message format

The messages are TCP segments. Your program never builds or reads them (the kernel does), but they are what you are measuring. The header ([RFC 9293 section 3.1](https://www.rfc-editor.org/rfc/rfc9293#section-3.1)):

```text
 0                   1                   2                   3
 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1
+-------------------------------+-------------------------------+
|          Source Port          |       Destination Port        |
+-------------------------------+-------------------------------+
|                        Sequence Number                        |
+---------------------------------------------------------------+
|                    Acknowledgment Number                      |
+-------+-------+-+-+-+-+-+-+-+-+-------------------------------+
| Data  |       |C|E|U|A|P|R|S|F|                               |
| Offset| Rsrvd |W|C|R|C|S|S|Y|I|            Window             |
|       |       |R|E|G|K|H|T|N|N|                               |
+-------+-------+-+-+-+-+-+-+-+-+-------------------------------+
|           Checksum            |         Urgent Pointer        |
+-------------------------------+-------------------------------+
|                    Options (0 or more words)                  |
+---------------------------------------------------------------+
```

All numbers are unsigned and big-endian.

| Offset | Size | Field | Allowed values |
|---|---|---|---|
| 0 | 2 bytes | source port | 0 to 65535; for a connect, chosen by the system |
| 2 | 2 bytes | destination port | the port being scanned |
| 4 | 4 bytes | sequence number | any |
| 8 | 4 bytes | acknowledgment number | meaningful when `ACK` is set |
| 12 | 4 bits | data offset | header length in 4-byte words, 5 to 15 |
| 12 | 4 bits | reserved | 0 |
| 13 | 1 byte | flags | `CWR` 0x80, `ECE` 0x40, `URG` 0x20, `ACK` 0x10, `PSH` 0x08, `RST` 0x04, `SYN` 0x02, `FIN` 0x01 |
| 14 | 2 bytes | window | any |
| 16 | 2 bytes | checksum | covers the header, data and IP addresses |
| 18 | 2 bytes | urgent pointer | meaningful when `URG` is set |
| 20 | 0 to 40 bytes | options | such as the maximum segment size |

### Framing

The header's data offset says where a segment's data starts, and the IP layer says where the segment ends. None of this reaches your program, which sees a connection as a stream of bytes.

The one place where you must find a boundary yourself is the **banner**: what the target sends first. It ends at the first of:

- a line feed (`LF`, byte `0x0A`),
- 256 bytes,
- the target closing or resetting the connection,
- `banner_timeout_ms` since the connection was made.

### Commands and replies

The "vocabulary" of a connect scan:

| Segment | Sent by | Meaning | Possible answers | State |
|---|---|---|---|---|
| `SYN` | scanner | open a connection | `SYN,ACK`, `RST,ACK`, ICMP error, nothing | |
| `SYN,ACK` | target | accepted | scanner sends `ACK` | `open` |
| `RST,ACK` | target | no one is listening | none | `closed` |
| ICMP destination unreachable | a router or the target | cannot deliver | depends on the scanner's system | usually `filtered` |
| (nothing) | | lost or dropped | the system resends `SYN` | `filtered` |
| `ACK` | scanner | handshake done | the target may send data | |
| `FIN,ACK` | either | no more data from me | `ACK` | |

When a `SYN` arrives for a port with no listener, TCP requires a reset ([section 3.5.2](https://www.rfc-editor.org/rfc/rfc9293#section-3.5.2)). The reset has sequence number 0, and acknowledges the `SYN`'s sequence number plus one. Section 3.9.2.2 covers [ICMP messages](https://www.rfc-editor.org/rfc/rfc9293#section-3.9.2.2).

Your program sees these as the result of one connect call:

| Result of connect | State |
|---|---|
| success | `open` (but see [connecting to yourself](#connecting-to-yourself)) |
| connection refused, or reset | `closed` |
| timed out, host unreachable, network unreachable, or permission denied | `filtered` |
| **any other error** | the scan fails; see [Errors and exit codes](#errors-and-exit-codes) |

The last row matters. "Too many open files" or "cannot assign requested address" are problems on **your** machine. Reporting them as `closed` would be a wrong answer that looks right.

### States

One port in the scanner:

| State | Event | Action | Next state |
|---|---|---|---|
| Waiting | a worker takes the port | connect | Connecting |
| Connecting | success | read the banner if asked | Reading or Done (`open`) |
| Connecting | refused or reset | | Done (`closed`) |
| Connecting | timeout or unreachable | | Done (`filtered`) |
| Connecting | other error | stop the scan | Failed |
| Reading | a banner boundary is reached | close | Done (`open`) |

Data that arrives after the banner boundary is ignored. A read error while reading the banner does not change the state: the port was open.

### Connecting to yourself

When you scan your own machine, the system may choose as source port the very port you are connecting to. Nothing listens there, yet the connection succeeds: the `SYN` arrives back at the same socket, which TCP treats as a [simultaneous open](https://www.rfc-editor.org/rfc/rfc9293#section-3.5). It happens on Linux, for ports in the range it uses for source ports. A connection whose local address and port equal its remote address and port is reported as `closed`.

Source ports come from the upper part of the port space; [RFC 6335 section 6](https://www.rfc-editor.org/rfc/rfc6335#section-6) calls 49152 to 65535 the dynamic ports, but each system picks its own range.

### Timing

- A system that gets no answer to a `SYN` resends it. TCP requires it to keep trying for [at least three minutes](https://www.rfc-editor.org/rfc/rfc9293#section-3.8.3), though systems often give up sooner. A scanner cannot wait that long, so it sets its own limit, `timeout_ms`, on each connect.
- A port is attempted **once**. The scanner does not retry.
- With `w` workers, `n` silent ports take about `n / w` (rounded up) times `timeout_ms`.
- The side that closes first keeps the connection in [TIME-WAIT](https://www.rfc-editor.org/rfc/rfc9293#section-3.6.1) for a while. For a scanner that is usually its own side, and each entry holds on to a source port.

### Example sessions

`C:` is sent by the scanner, `S:` by the target. Flags are shown in brackets; bytes of data are quoted, with `\r\n` standing for CRLF.

**An open port with a banner**, from connect to close:

```text
C: [SYN]       54321 -> 2525
S: [SYN,ACK]   2525 -> 54321
C: [ACK]
S: "220 mail.example ESMTP ready\r\n"
C: [ACK]
C: [FIN,ACK]
S: [ACK]
S: [FIN,ACK]        (when the server notices and closes)
C: [ACK]
```

```text
stdout: 2525 open 220 mail.example ESMTP ready
```

**An open port without `--banner`** is the same, without the data.

**A closed port:**

```text
C: [SYN]       54321 -> 9
S: [RST,ACK]   9 -> 54321
```

**A filtered port:**

```text
C: [SYN]       54321 -> 8080
   ... nothing ...
C: [SYN]       (resent by the system)
   ... timeout_ms passes; the scanner gives up
```

**Annotated bytes.** A minimal `SYN` from `127.0.0.1:54321` to port 9, without options (a real `SYN` carries several, so its data offset is larger):

```text
00000000: d431 0009 1a2b 3c4d 0000 0000 5002 ffff
00000010: 872d 0000
```

| Offset | Bytes | Field | Value |
|---|---|---|---|
| 0 | `d4 31` | source port | 54321 |
| 2 | `00 09` | destination port | 9 |
| 4 | `1a 2b 3c 4d` | sequence number | 439041101 |
| 8 | `00 00 00 00` | acknowledgment number | none yet |
| 12 | `50` | data offset, reserved | 5 words (20 bytes) |
| 13 | `02` | flags | `SYN` |
| 14 | `ff ff` | window | 65535 |
| 16 | `87 2d` | checksum | |
| 18 | `00 00` | urgent pointer | unused |

The `RST,ACK` that answers it:

```text
00000000: 0009 d431 0000 0000 1a2b 3c4e 5014 0000
00000010: 871a 0000
```

| Offset | Bytes | Field | Value |
|---|---|---|---|
| 0 | `00 09` | source port | 9 |
| 2 | `d4 31` | destination port | 54321 |
| 4 | `00 00 00 00` | sequence number | 0 |
| 8 | `1a 2b 3c 4e` | acknowledgment number | the `SYN`'s sequence number + 1 |
| 12 | `50` | data offset, reserved | 5 words |
| 13 | `14` | flags | `ACK` (0x10) and `RST` (0x04) |
| 14 | `00 00` | window | 0 |
| 16 | `87 1a` | checksum | |
| 18 | `00 00` | urgent pointer | unused |

A `SYN,ACK` has the same layout with flags `12`.

### Error and edge-case examples

**A banner in pieces** is put together:

```text
S: "SSH-2."
   (pause)
S: "0-x\r"
   (pause)
S: "\nmore\n"

stdout: 2222 open SSH-2.0-x
```

**Several lines at once:** only the first is reported.

```text
S: "220-first\r\n220 second\r\n"

stdout: 2525 open 220-first
```

**No line feed before the close**, or before the deadline: what arrived is the banner.

```text
S: "220 ready"
   (server keeps the connection open, saying nothing)

stdout: 2525 open 220 ready          (after banner_timeout_ms)
```

**A service that waits for the client to speak**, such as a web server, sends nothing: the line is just `80 open`, after `banner_timeout_ms`.

**Unprintable bytes** must not reach your terminal:

```text
S: \x1b[2JA\t\x00\xff~  \r\n      (bytes 1b 5b 32 4a 41 09 00 ff 7e 20 20 0d 0a)

stdout: 2222 open ?[2JA???~
```

**A very long line** is cut at 256 bytes. That is not an error.

**A reset during the banner** leaves the port `open`, with whatever had arrived.

**An unknown host** is not three hundred closed ports. The scan fails before it starts:

```text
$ pscan scan no-such-host.invalid
stderr: error: cannot resolve no-such-host.invalid: ...
(exit 1)
```

## Behavior

### Command line and settings

- **R1.** `--help` and `--version` work and exit with status 0. A missing command or host is a usage error (status 2).
- **R2.** The port list follows [Port list](#port-list). A bad list is a usage error.
- **R3.** Each port is scanned once, and output is in ascending port order, whatever order scans finish in.
- **R4.** Settings follow the precedence and validation in [Configuration](#configuration).
- **R5.** Numbers outside the ranges in [Command line](#command-line) are usage errors.

### Resolving

- **R6.** The host is resolved **once**, before scanning. The scanner uses the first IPv4 address it gets, or the first address if there is no IPv4 one.
- **R7.** A host that cannot be resolved is an error (status 1) whose message names the host.

### Scanning

- **R8.** Each port is attempted once, with `timeout_ms` as the limit for connecting.
- **R9.** The result of the attempt gives the state, as in [Commands and replies](#commands-and-replies).
- **R10.** A connection from an address and port to the same address and port is `closed`.
- **R11.** Any other connect error ends the scan with status 1 and a message naming the address and port. No results are printed.
- **R12.** Up to `workers` ports are scanned at the same time. No more than `workers` threads scan, and no more than there are ports.
- **R13.** The scanner never sends data.

### Output

- **R14.** One line per reported port: the port, a space, the state, and, if there is one, a space and the banner. Each line ends with LF.

  ```abnf
  line   = port SP state [SP banner] LF
  state  = "open" / "closed" / "filtered"
  banner = 1*VCHAR *(*SP 1*VCHAR)          ; printable ASCII, no trailing space
  ```

  `banner` may also start with spaces.
- **R15.** Without `--all`, only `open` ports are printed. A scan that finds none prints nothing and succeeds.
- **R16.** With `--all`, every scanned port is printed.
- **R17.** Results are printed when the scan ends.
- **R18.** Before the first connect, the scanner logs `scanning HOST (ADDRESS): N ports` to stderr. After the last, it logs `scan finished: O open, C closed, F filtered`, counting every scanned port.

### Banner

- **R19.** With `--banner`, after connecting, the scanner reads until a boundary in [Framing](#framing). The deadline covers the whole banner, not each read.
- **R20.** The banner is the bytes before the first LF (at most 256), with every CR removed, every byte outside `0x20` to `0x7E` replaced by `?`, and trailing spaces removed. If nothing is left, the line has no banner.
- **R21.** Without `--banner`, nothing is read.

### Stopping

- **R22.** On Ctrl-C (SIGINT), no new port is started. Attempts already running finish, within their timeouts. The results so far are printed as usual, `interrupted: D of N ports scanned` is logged, and the program exits with status 130. This holds even if every port had already been started, so D can equal N. The handler is in place before the `scanning` line is logged.

## Limits and timeouts

| Limit | Value |
|---|---|
| Time to connect, per port | `timeout_ms`, default 1000 |
| Time to read a banner | `banner_timeout_ms`, default 2000 |
| Banner length | 256 bytes |
| Threads scanning | `workers`, default 64, at most 1024 |

Each scan in progress holds one open file. Many systems allow a program only 256 or 1024 of them (`ulimit -n`), so a large `--workers` can fail (**R11**).

## Errors and exit codes

| Status | Meaning | Examples |
|---|---|---|
| 0 | The scan finished | whatever was found, even nothing |
| 1 | The scan could not be done | unknown host, too many open files |
| 2 | Something is wrong with what you gave the program | unknown flag, bad port list, bad configuration |
| 130 | Stopped by Ctrl-C | |

Error messages go to stderr, say what was being attempted, and never include a Rust panic. A closed stdout (as in `pscan ... | head -1`) must not cause one either.

## Acceptance criteria

- `cargo run -p draugr-harness -- 8 --bin <path to pscan>` passes every stage.
- A scan of `127.0.0.1` shows a server you started with `nc -l`, and not one you stopped.
- Unit tests cover the port list (including every error above), the mapping from connect errors to states, banner cleaning and the self-connection rule.
- Integration tests scan listeners on loopback ports chosen by the system.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
- No `unwrap`, `expect` or panic is reachable from input or I/O.
