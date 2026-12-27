# 05. UDP ping: specification

## Scope

You build one program, `udping`, with two subcommands: a server that echoes every UDP datagram it receives, and a client that sends numbered probes to it and reports what came back, what was lost and how long each round trip took.

**Implemented:** the UDP service of [RFC 862](https://www.rfc-editor.org/rfc/rfc862) (Echo Protocol), and a client that measures with it. RFC 862 is a few paragraphs: a server listens on a UDP port, and the data of each datagram it receives is sent back in an answering datagram.

**Left out:** the TCP service of RFC 862 (that was tutorial 01), ICMP echo (what the system's `ping` uses; it needs raw sockets and usually special rights), payloads longer than 8192 bytes, and running on the standard port by default.

RFC 862 defines only the echo. **The probe format, the command line, the statistics and the limits below are this tutorial's own rules.** RFC 862 has no errata.

## Command line

```text
udping serve [--host <HOST>] [--port <PORT>] [--drop-every <N>] [--config <FILE>]
udping ping  [--host <HOST>] [--port <PORT>] [--count <N>] [--interval <MS>]
             [--timeout <MS>] [--size <BYTES>] [--config <FILE>]
udping --help | --version
```

| Command | Effect |
|---|---|
| `serve` | Echo every datagram back to its sender |
| `ping` | Send probes to an echo server and report the replies |

| Flag | Commands | Environment variable | Default | Allowed |
|---|---|---|---|---|
| `--host` | both | `UDPING_HOST` | `127.0.0.1` | IP address or host name |
| `--port` | `serve` | `UDPING_PORT` | `7007` | 0 to 65535, where 0 lets the system choose |
| `--port` | `ping` | `UDPING_PORT` | `7007` | 1 to 65535 |
| `--drop-every` | `serve` | `UDPING_DROP_EVERY` | `0` (drop nothing) | 0 to 4294967295 |
| `--count` | `ping` | `UDPING_COUNT` | `4` | 0 to 4294967295, where 0 means until Ctrl-C |
| `--interval` | `ping` | `UDPING_INTERVAL` | `1000` | milliseconds, 10 to 60000 |
| `--timeout` | `ping` | `UDPING_TIMEOUT` | `2000` | milliseconds, 1 to 60000 |
| `--size` | `ping` | `UDPING_SIZE` | `56` | bytes of UDP payload, 12 to 8192 |
| `--config` | both | `UDPING_CONFIG` | none | path to a TOML file |

`--drop-every N` makes the server ignore every Nth datagram on purpose, so that you can watch your client deal with loss on a network that never loses anything.

`ping` writes its results to stdout. `serve` writes nothing to stdout. All logs and error messages go to stderr. The environment variable `RUST_LOG` controls logging; without it, the level is `info`.

## Configuration

`--config` (or `UDPING_CONFIG`) names a TOML file. No file is read unless one is named. A named file that cannot be read is an error.

```toml
# udping.toml
[server]
host = "127.0.0.1"
port = 7007
drop_every = 0

[client]
host = "127.0.0.1"
port = 7007
count = 4
interval = 1000
timeout = 2000
size = 56
```

`serve` uses `[server]` and `ping` uses `[client]`. Both tables and every key are optional. An unknown table or key, a value of the wrong type, or a value outside the allowed range is an error.

For each setting, the first of these that is present wins: **flag, environment variable, configuration file, default**.

## Protocol

### Overview

| Role | Does |
|---|---|
| **Server** | Waits on a UDP port and returns each datagram to the address it came from |
| **Client** | Sends a probe, waits for the same bytes to return, and measures the time between |

The standard port for Echo is 7. It needs administrator rights on most systems, so `udping` uses 7007.

There is no connection, so there is no session start or end on the wire. The client speaks first; the server never sends anything it was not asked for.

UDP promises nothing about delivery. A datagram may be **lost**, **delayed**, **duplicated** or **reordered**, and nobody tells you. It does arrive whole or not at all, and two datagrams are never joined.

### Message format

The server does not look inside a datagram. The format below is what a `udping` **client** puts in one, so that it can tell its replies apart.

```text
 0               4               8              12                    size
+---------------+---------------+---------------+---------------------+
|     magic     |    session    |   sequence    |       padding       |
+---------------+---------------+---------------+---------------------+
```

| Offset | Size | Field | Type | Byte order | Allowed values |
|---|---|---|---|---|---|
| 0 | 4 | magic | bytes | as written | `44 52 47 50`, the ASCII letters `DRGP` |
| 4 | 4 | session | unsigned integer | big-endian | any; chosen once per run |
| 8 | 4 | sequence | unsigned integer | big-endian | 1 for the first probe, then one more for each |
| 12 | size − 12 | padding | bytes | | the byte at offset *i* is *i* mod 256 |

- **session** tells replies to this run apart from replies to an earlier run that arrive late. Choose it so that two runs are very unlikely to share one.
- **padding** makes the probe `--size` bytes long. With `--size 12` there is none.

The probe carries no time. The client remembers when it sent each sequence number, so nothing it measures depends on bytes from the network.

### Framing

One datagram is one message. Its length is given by UDP, so there are no delimiters or length fields.

| Limit | Server | Client |
|---|---|---|
| Longest datagram | echoes up to **8192** bytes | sends at most 8192 |
| Longer than that | no reply at all, never a shortened one | ignored |

A datagram larger than the buffer you receive it into is cut short, usually without an error. Both sides must be able to tell "too long" from "just right".

8192 bytes is this tutorial's limit, chosen to fit within the default largest datagram of common systems. On a real network, datagrams much above about 1400 bytes are split into IP fragments, and losing any fragment loses the whole datagram.

### Commands and replies

There are no commands, status codes or flags, and no way to report an error in-band.

| Message | Who | Meaning | Reply |
|---|---|---|---|
| Any datagram, 0 to 8192 bytes | to the server | "Send this back" | the same bytes, to the sender |
| A datagram longer than 8192 bytes | to the server | not allowed | none |
| Any datagram from source port below 1024 | to the server | not trusted | none |
| A datagram identical to a probe | to the client | the reply to that probe | none |
| Anything else | to the client | noise | none |

The source port rule stops two services that answer everything from answering each other for ever, when somebody forges the source address of one datagram.

### States

The **server** keeps no state per client. (`--drop-every` keeps one counter.)

The **client** keeps one record per probe:

| State | Event | Action | Next state |
|---|---|---|---|
| | Time to send | Send the probe, note the time | Pending |
| Pending | Its reply arrives before the timeout | Print the reply line | Answered |
| Pending | `timeout` passes | Print `seq=N timeout` | Lost |
| Answered | Its reply arrives again | Print the line marked `(duplicate)` | Answered |
| Lost | Its reply arrives | Ignore it (it is **late**) | Lost |

A client remembers at least the last 8192 probes, and ignores a reply to an older one. It never needs more: with the limits above, at most 6001 can be pending at once.

### Timing

- The server answers as soon as a datagram arrives.
- The client sends probe *n* at about *(n − 1) × interval* after the first. It does **not** wait for the previous reply.
- A probe is lost when `timeout` passes after it was sent without a reply.
- The client never resends. A probe that is lost stays lost; counting it is the point.
- The run ends when all `count` probes have been sent and none is pending.

[RFC 8085 section 3.1](https://www.rfc-editor.org/rfc/rfc8085#section-3.1) asks UDP applications to limit how fast they send, so that they do not congest a network. Short intervals are for your own machine and your own networks.

### Output

`ping` prints one header, one line per event and a summary.

```text
PING <address>: <size> bytes
<size> bytes from <address>: seq=<n> time=<t> ms
<size> bytes from <address>: seq=<n> time=<t> ms (out of order)
<size> bytes from <address>: seq=<n> time=<t> ms (duplicate)
seq=<n> timeout
--- <address> ping statistics ---
sent=<n> received=<n> lost=<n> duplicates=<n> loss=<p>%
rtt min=<t> avg=<t> max=<t> stddev=<t> ms
```

| Item | Meaning |
|---|---|
| `<address>` | The server's IP address and port, such as `127.0.0.1:7007` or `[::1]:7007` |
| `<t>` | Milliseconds with three digits after the point |
| `sent` | Probes sent |
| `received` | Probes answered in time. Duplicates are not counted again |
| `lost` | `sent − received` |
| `loss` | `lost` as a percentage of `sent`, with one digit after the point |
| `min`, `avg`, `max` | Smallest, mean and largest round-trip time of the `received` replies |
| `stddev` | Their population standard deviation: the square root of the mean squared difference from `avg` |

A reply is **out of order** when its sequence number is lower than that of an earlier first reply. Duplicates play no part in this, or in the `rtt` line. With `received=0` there is no `rtt` line.

### Example sessions

`C:` is sent by the client, `S:` by the server.

**A probe and its reply**, with `--size 20` and session `0x1a2b3c4d`:

```text
C: 44 52 47 50 1a 2b 3c 4d 00 00 00 01 0c 0d 0e 0f 10 11 12 13
S: 44 52 47 50 1a 2b 3c 4d 00 00 00 01 0c 0d 0e 0f 10 11 12 13
```

| Offset | Bytes | Field | Value |
|---|---|---|---|
| 0 | `44 52 47 50` | magic | `DRGP` |
| 4 | `1a 2b 3c 4d` | session | 439041101 |
| 8 | `00 00 00 01` | sequence | 1 |
| 12 | `0c 0d … 13` | padding | offsets 12 to 19 |

The reply is byte for byte the probe.

**A run with loss.** The server runs with `--drop-every 3`:

```text
C: probe seq=1        S: probe seq=1
C: probe seq=2        S: probe seq=2
C: probe seq=3        (nothing)
C: probe seq=4        S: probe seq=4
```

```text
PING 127.0.0.1:7007: 56 bytes
56 bytes from 127.0.0.1:7007: seq=1 time=0.142 ms
56 bytes from 127.0.0.1:7007: seq=2 time=0.125 ms
56 bytes from 127.0.0.1:7007: seq=4 time=0.105 ms
seq=3 timeout
--- 127.0.0.1:7007 ping statistics ---
sent=4 received=3 lost=1 duplicates=0 loss=25.0%
rtt min=0.105 avg=0.124 max=0.142 stddev=0.015 ms
```

`seq=3 timeout` appears after `seq=4`, because 3 was not known to be lost until its timeout passed, 2 seconds after it was sent.

**Echoing arbitrary bytes.** The server does not care what a datagram holds:

```text
C: 68 65 6c 6c 6f 0d 0a        ("hello" CR LF)
S: 68 65 6c 6c 6f 0d 0a
C: (a datagram of 0 bytes)
S: (a datagram of 0 bytes)
```

### Error and edge-case examples

**Not a reply to this run.** Each of these is ignored, and the probe stays pending:

| Received, in answer to the 20-byte probe above | Why |
|---|---|
| `45 52 47 50 …` | wrong magic |
| `… 00 00 00 00 …` at offset 4 | another session |
| `… 00 00 00 63 …` at offset 8 | a sequence number not sent |
| the probe with its last byte changed | altered on the way |
| only the first 12 bytes | cut short |
| the probe with one byte added | too long |

**Reordered replies.** Probes 1, 2, 3 are sent; the replies arrive 3, 1, 2:

```text
56 bytes from 127.0.0.1:7007: seq=3 time=1.020 ms
56 bytes from 127.0.0.1:7007: seq=1 time=201.512 ms (out of order)
56 bytes from 127.0.0.1:7007: seq=2 time=101.377 ms (out of order)
```

**A duplicated reply** prints a second line ending in `(duplicate)` and raises `duplicates`.

**A late reply**, after its `seq=N timeout` line, prints nothing and changes no number.

**Nothing is listening.** The system usually receives an ICMP "port unreachable" message and reports it as an error on a later send or receive. The client logs it to stderr and carries on; the probe counts as sent and times out. The run ends with `received=0` and exit status 1.

**Several datagrams waiting at once** are read one at a time, each as a whole message. **A message split across reads** cannot happen with UDP.

**A datagram of 8193 bytes** sent to the server gets no reply. The next, shorter one is answered as usual.

## Behavior

### Server

- **R1.** `serve` sends each datagram it receives back to its sender, byte for byte.
- **R2.** An empty datagram is answered with an empty datagram.
- **R3.** Datagrams from different senders are each returned to their own sender.
- **R4.** A datagram of up to 8192 bytes is echoed. A longer one gets no reply.
- **R5.** A datagram from a source port below 1024 gets no reply.
- **R6.** With `--drop-every N` and N above 0, the Nth, 2Nth, 3Nth … datagram that would otherwise be answered gets no reply. Datagrams refused by R4 or R5 are not counted.
- **R7.** If the address cannot be bound, `serve` fails with a message naming it.
- **R8.** Once bound, it logs `listening on HOST:PORT` to stderr, with the address it actually bound.
- **R9.** An error receiving or sending one datagram is logged and does not stop the server.

### Client

- **R10.** `ping` uses the first IPv4 address the host name resolves to, or the first address if there is none, and prints the header line before the first probe.
- **R11.** Probes have the [format](#message-format) above, with one session per run and sequence numbers from 1.
- **R12.** `ping` sends `count` probes, one every `interval`, without waiting for replies.
- **R13.** A datagram is a reply only if it is identical to a probe the client has sent. Anything else is ignored.
- **R14.** Each reply prints a reply line with the time since its probe was sent.
- **R15.** A probe not answered within `timeout` prints `seq=N timeout`. A reply after that is ignored.
- **R16.** A repeated reply is marked `(duplicate)` and counted in `duplicates`.
- **R17.** A first reply with a lower sequence number than an earlier one is marked `(out of order)`.
- **R18.** At the end `ping` prints the summary described under [Output](#output), and exits as soon as every probe is answered or lost.
- **R19.** An unreachable port does not end the run early.
- **R20.** `ping` exits with status 0 if at least one probe was answered, and 1 otherwise.

### Both commands

- **R21.** Settings follow the precedence and validation in [Configuration](#configuration).
- **R22.** On Ctrl-C (SIGINT), `ping` stops sending, counts pending probes as lost, prints the summary and exits as in R20. `serve` stops and exits with status 0.
- **R23.** `--help` and `--version` work and exit with status 0.

## Limits and timeouts

| Limit | Value |
|---|---|
| Datagram payload | 8192 bytes |
| Probes the client remembers | at least 8192, and no more than a small multiple of it |
| Wait for a reply | `timeout`, default 2 s |
| Time between probes | `interval`, default 1 s, at least 10 ms |

The client's memory must not grow with the length of a run.

An echo server sends to whatever source address a datagram claims, and source addresses can be forged. That is one reason to listen on `127.0.0.1` unless you have a reason not to.

## Errors and exit codes

| Status | Meaning | Examples |
|---|---|---|
| 0 | Success | at least one reply, server stopped by Ctrl-C |
| 1 | Something went wrong on the network | cannot resolve or bind, no reply at all |
| 2 | Something is wrong with what you gave the program | unknown flag, value out of range, bad configuration |

Error messages go to stderr, say what was being attempted, and never include a Rust panic.

## Acceptance criteria

- `cargo run -p draugr-harness -- 5 --bin <path to udping>` passes every stage.
- `echo hello | nc -u -w1 127.0.0.1 7007` against your server prints `hello`.
- Unit tests cover building and recognizing probes, each transition of the probe states, the statistics, and the source port rule (R5).
- Integration tests run the server on a loopback port chosen by the system and ping it.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
- No `unwrap`, `expect` or panic is reachable from input or I/O.
