# 21. LAN peer discovery: specification

## Scope

You build one program, `muster`, that lets programs on the same local network find each other without being told any address. A peer announces itself, repeats the announcement while it runs, answers anyone who asks who is there, and says goodbye when it leaves.

**Implemented:** discovery over IPv4 multicast, or over IPv4 broadcast; announcements with a lifetime, so that a peer that vanishes is forgotten; asking once who is there; several peers on one machine sharing one port; a bounded table of peers; a goodbye on Ctrl-C.

**Left out:**

- **IPv6.** It has no broadcast, and its multicast options differ.
- **Connecting to the peers you find.** An announcement carries a port number for a service; `muster` only reports it.
- **Security.** Anyone on the network can read every message, claim any name, and send a goodbye in another peer's name. Treat what you learn as a hint, not as a fact.
- **Discovery across routers.** Messages stay on the local network.
- **Service types and records.** That is mDNS and DNS-SD, in tutorial 54.
- **Delaying replies** by a random time so that a large group does not answer all at once.

`muster` speaks **MUSTER version 1**, a protocol made for this tutorial and described in full below. There is no RFC for it. The network underneath is standard: IP multicasting ([RFC 1112](https://www.rfc-editor.org/rfc/rfc1112)), the administratively scoped addresses ([RFC 2365](https://www.rfc-editor.org/rfc/rfc2365), [RFC 5771](https://www.rfc-editor.org/rfc/rfc5771)) and broadcasting ([RFC 919](https://www.rfc-editor.org/rfc/rfc919), [RFC 1122 section 3.3.6](https://www.rfc-editor.org/rfc/rfc1122#section-3.3.6)).

> **Everything here defaults to the loopback interface, so nothing leaves your machine.** Put a peer on a real network only if that network is yours or you have permission.

## Command line

```text
muster who  [OPTIONS]
muster join [OPTIONS]
muster --help | --version
```

| Command | Effect |
|---|---|
| `who` | Ask who is there, wait, print the peers that answered, and exit |
| `join` | Be a peer: announce yourself and report others, until Ctrl-C |

| Flag | Commands | Environment variable | Default | Allowed |
|---|---|---|---|---|
| `--group <IPV4>` | both | `MUSTER_GROUP` | `239.255.77.77` | a multicast address, `224.0.0.0` to `239.255.255.255` |
| `--broadcast <IPV4>` | both | `MUSTER_BROADCAST` | none | a broadcast or unicast address; not multicast, not `0.0.0.0` |
| `--port <PORT>` | both | `MUSTER_PORT` | `7021` | 1 to 65535 |
| `--interface <IPV4>` | both | `MUSTER_INTERFACE` | `127.0.0.1` | an address of this machine, or `0.0.0.0` to let the system choose |
| `--max-peers <N>` | both | `MUSTER_MAX_PEERS` | `256` | 1 to 4096 |
| `--wait <MS>` | `who` | `MUSTER_WAIT` | `1000` | milliseconds, 10 to 60000 |
| `--name <NAME>` | `join` | `MUSTER_NAME` | `peer-` and the first 4 characters of the id | a [name](#message-format) |
| `--service-port <PORT>` | `join` | `MUSTER_SERVICE_PORT` | `0` (no service) | 0 to 65535 |
| `--interval <SECS>` | `join` | `MUSTER_INTERVAL` | `5` | 1 to 600 |
| `--lifetime <SECS>` | `join` | `MUSTER_LIFETIME` | 3 × interval | 1 to 3600, and more than the interval |
| `--config <FILE>` | both | `MUSTER_CONFIG` | none | path to a TOML file |

`--group` chooses **multicast mode**, `--broadcast` chooses **broadcast mode**. Giving both is an error.

## Configuration

`--config` (or `MUSTER_CONFIG`) names a TOML file. No file is read unless one is named. A named file that cannot be read is an error.

```toml
# muster.toml
group = "239.255.77.77"     # or: broadcast = "192.168.1.255"
port = 7021
interface = "127.0.0.1"
name = "kitchen"
service_port = 8000
interval = 5
lifetime = 15
wait = 1000
max_peers = 256
```

Every key is optional. An unknown key, a value of the wrong type or a value outside the allowed range is an error, even when a flag would override it, and even when the command does not use it.

For each setting, the first of these that is present wins: **flag, environment variable, configuration file, default**.

`group` and `broadcast` together are **one setting**, the destination. The flags and environment variables are merged first, then the file. A `--group` flag or `MUSTER_GROUP` therefore replaces a `broadcast` in the file, and the other way round. Setting both in the same place (two flags or variables, or both keys in the file) is an error.

The rule that the lifetime is more than the interval is checked on the merged values.

## Protocol

### Overview

There are no clients or servers, only **peers**: equal programs that all send and all receive. An **asker** (`muster who`) is something less: it asks and listens, and never announces itself.

The transport is UDP over IPv4. There is no standard port; `muster` uses **7021**, which needs no special rights. Nothing has to be set up before the first message.

A peer's life:

1. It joins the group and sends `HERE` ("I am here") and then `WHO` ("who else is?").
2. Every peer that hears the `WHO` answers with a `HERE`, sent only to the asker.
3. While it runs, it sends `HERE` again at every **interval**.
4. When it leaves, it sends `BYE`. If it dies instead, the others forget it when the **lifetime** of its last `HERE` runs out.

### Destinations: unicast, multicast, broadcast

| Kind | Sent to | Received by |
|---|---|---|
| **Unicast** | one address | the one host that has it |
| **Multicast** | a group address, `224.0.0.0` to `239.255.255.255` | every socket that has joined the group, on hosts it reaches |
| **Broadcast** | `255.255.255.255`, or the last address of a subnet such as `192.168.1.255` | every host on that network |

`239.255.0.0/16` is the IPv4 Local Scope ([RFC 2365 section 6.1](https://www.rfc-editor.org/rfc/rfc2365#section-6.1)): addresses free for use within a site, which is why the default group is there. `224.0.0.0/24` is reserved for control traffic on one link ([RFC 5771 section 4](https://www.rfc-editor.org/rfc/rfc5771#section-4)); do not use it.

Multicast datagrams are sent with an IP time-to-live of **1**, the default ([RFC 1112 section 6.1](https://www.rfc-editor.org/rfc/rfc1112#section-6.1)), so no router passes them on. Routers do not forward `255.255.255.255` either ([RFC 919 section 7](https://www.rfc-editor.org/rfc/rfc919#section-7)).

### Two sockets

A peer uses two UDP sockets:

| Socket | Bound to | Used for |
|---|---|---|
| **Group socket** | the discovery port, shared | receiving what is sent to everybody. It never sends |
| **Own socket** | the `--interface` address, port chosen by the system | sending **every** message, and receiving what is sent to this peer alone |

The discovery port is shared between all peers on a machine, so the group socket sets the `SO_REUSEADDR` option, and `SO_REUSEPORT` where it exists, before binding. A multicast or broadcast datagram is then delivered to every one of those sockets. A **unicast** datagram to a shared port is delivered to only one of them, which one being up to the system. That is why replies go to the sender's own socket, whose port nobody shares.

| Mode | Group socket | Own socket |
|---|---|---|
| Multicast | joins the group on the `--interface` address | sends multicast out of that interface, with loopback of multicast left on, so that peers on the same machine hear it |
| Broadcast | binds `0.0.0.0`, joins nothing | has the `SO_BROADCAST` option set |

In broadcast mode the group socket accepts datagrams from every network the machine is on. `--interface` then only chooses where messages are sent from, and must be an address from which the destination can be reached: a LAN broadcast cannot be sent from `127.0.0.1`.

An asker needs only the own socket.

### Message format

One datagram holds one message: a line of ASCII, ending in one LF (`0x0A`). Fields are separated by exactly one space. In [ABNF](https://www.rfc-editor.org/rfc/rfc5234):

```abnf
datagram = message LF
message  = %s"MUSTER/1" SP (here / who / bye)

here     = %s"HERE" SP id SP lifetime SP port SP name
who      = %s"WHO" SP id
bye      = %s"BYE" SP id

id       = 16(DIGIT / %x61-66)        ; lower-case hexadecimal
lifetime = 1*5DIGIT                   ; seconds, 1 to 3600
port     = 1*5DIGIT                   ; 0 to 65535, 0 meaning no service
name     = 1*32(ALPHA / DIGIT / "-" / "_" / ".")
```

| Field | In | Meaning |
|---|---|---|
| `MUSTER/1` | all | the protocol and its version |
| `id` | all | the sender. Chosen at random when a program starts, and the same in every message it sends. Two runs should be very unlikely to share one |
| `lifetime` | `HERE` | how long a receiver may remember the sender after this message |
| `port` | `HERE` | the port of the service the sender offers |
| `name` | `HERE` | what to call the sender. Names need not be unique; ids are what tell peers apart |

The sender's IP address is **not** in the message. It is the source address of the datagram.

### Framing

The datagram is the frame. There is no length field, and a message never continues in the next datagram. UDP delivers a datagram whole or not at all, and never joins two.

The longest valid message is under 80 bytes. A datagram of more than **128 bytes** is ignored. A datagram read into a buffer that is too small is cut short, usually without an error, so receive into a buffer that can show the difference.

The final LF is required. It shows that the message is complete.

A datagram is **ignored**, without a reply, when any of these is true:

- it is longer than 128 bytes, or empty;
- it does not end in LF, or has another LF or a CR in it;
- it does not match the grammar above, including a different version, an unknown type, a missing or extra field, two spaces together, or an upper-case id;
- a number is out of its range.

### Commands and replies

| Message | Meaning | Reply | Effect on a peer's table |
|---|---|---|---|
| `HERE` | I am here | none | adds the sender or renews it |
| `WHO` | Tell me who you are | a peer sends `HERE` to the datagram's source address and port | none: a `WHO` adds nobody |
| `BYE` | I am leaving | none | removes the sender |

There are no status codes and no error messages. A message that carries the receiver's own id is ignored: every peer hears what it sends to the group. No reply is sent to a source port below 1024, so that a forged source address cannot set two services answering each other.

A peer handles a message the same way on either of its sockets.

`HERE`, sent when joining, at every interval, and as the answer to `WHO`:

```text
MUSTER/1 HERE 00000000000000b2 15 8000 bob\n
```

`WHO`, and the reply to it (sent to the asker only):

```text
A: MUSTER/1 WHO 00000000000000a1\n
B: MUSTER/1 HERE 00000000000000b2 15 8000 bob\n
```

`BYE`:

```text
MUSTER/1 BYE 00000000000000b2\n
```

### States

A peer keeps a table of the others, keyed by id. Each entry holds the name, the address, the service port and the time at which it expires.

| Entry | Event | Action | Next |
|---|---|---|---|
| Unknown | `HERE` | add; print `joined` | Known |
| Unknown | `HERE`, table full | nothing; log a warning | Unknown |
| Unknown | `BYE` or `WHO` | nothing to the table | Unknown |
| Known | `HERE`, same name, address and port | restart the lifetime | Known |
| Known | `HERE`, a different name, address or port | update, restart the lifetime; print `changed` | Known |
| Known | `BYE` | remove; print `left` | Unknown |
| Known | lifetime runs out | remove; print `expired` | Unknown |

The address is the IP address only; a different source **port** is not a change.

### Timing

- A peer sends `HERE` then `WHO` as soon as both sockets are ready, then `HERE` every `interval` seconds, and `BYE` once when it is interrupted.
- The lifetime of an entry comes from the **sender's** latest `HERE`, not from the receiver's settings. The default, three intervals, survives two lost announcements.
- Nothing is retransmitted or acknowledged. A lost `HERE` is repaired by the next one, a lost `WHO` by the other peers' announcements, and a lost `BYE` by expiry.
- An asker sends one `WHO` and listens for `wait` milliseconds. Peers whose replies are lost or late are not listed.
- Order between peers means nothing. From one peer, a `BYE` that overtakes an earlier `HERE` can bring back an entry for up to one lifetime.

### Example sessions

`A` is a peer named `alice` with id `00000000000000a1`, and `B` is `bob`, `00000000000000b2`. `→ all` is sent to the group, `→ A` to A's own socket. `\n` is the single byte LF.

```text
(A starts; nobody else is there)
A → all : MUSTER/1 HERE 00000000000000a1 15 0 alice\n
A → all : MUSTER/1 WHO 00000000000000a1\n

(B starts)
B → all : MUSTER/1 HERE 00000000000000b2 15 8000 bob\n      A prints: joined bob ...
B → all : MUSTER/1 WHO 00000000000000b2\n
A → B   : MUSTER/1 HERE 00000000000000a1 15 0 alice\n       B prints: joined alice ...

(5 seconds later, and every 5 seconds)
A → all : MUSTER/1 HERE 00000000000000a1 15 0 alice\n
B → all : MUSTER/1 HERE 00000000000000b2 15 8000 bob\n

(Ctrl-C at B)
B → all : MUSTER/1 BYE 00000000000000b2\n                   A prints: left bob ...
```

An asker's whole session:

```text
W → all : MUSTER/1 WHO 00000000000000c3\n
A → W   : MUSTER/1 HERE 00000000000000a1 15 0 alice\n
B → W   : MUSTER/1 HERE 00000000000000b2 15 8000 bob\n
(W listens until the wait is over, prints two lines and exits)
```

### Byte by byte

The `HERE` from `bob`:

```text
00000000: 4d55 5354 4552 2f31 2048 4552 4520 3030  MUSTER/1 HERE 00
00000010: 3030 3030 3030 3030 3030 3030 6232 2031  000000000000b2 1
00000020: 3520 3830 3030 2062 6f62 0a              5 8000 bob.
```

| Offset | Size | Field | Bytes |
|---|---|---|---|
| 0 | 8 | version | `4d 55 53 54 45 52 2f 31` = `MUSTER/1` |
| 8 | 1 | space | `20` |
| 9 | 4 | type | `48 45 52 45` = `HERE` |
| 13 | 1 | space | `20` |
| 14 | 16 | id | `30` … `62 32` = `00000000000000b2` |
| 30 | 1 | space | `20` |
| 31 | 2 (1 to 5) | lifetime | `31 35` = 15 |
| 33 | 1 | space | `20` |
| 34 | 4 (1 to 5) | port | `38 30 30 30` = 8000 |
| 38 | 1 | space | `20` |
| 39 | 3 (1 to 32) | name | `62 6f 62` = `bob` |
| 42 | 1 | end | `0a` = LF |

`WHO`:

```text
00000000: 4d55 5354 4552 2f31 2057 484f 2030 3030  MUSTER/1 WHO 000
00000010: 3030 3030 3030 3030 3030 3063 330a       00000000000c3.
```

| Offset | Size | Field | Bytes |
|---|---|---|---|
| 0 | 8 | version | `MUSTER/1` |
| 8 | 1 | space | `20` |
| 9 | 3 | type | `57 48 4f` = `WHO` |
| 12 | 1 | space | `20` |
| 13 | 16 | id | `00000000000000c3` |
| 29 | 1 | end | `0a` |

`BYE`:

```text
00000000: 4d55 5354 4552 2f31 2042 5945 2030 3030  MUSTER/1 BYE 000
00000010: 3030 3030 3030 3030 3030 3062 320a       00000000000b2.
```

| Offset | Size | Field | Bytes |
|---|---|---|---|
| 0 | 8 | version | `MUSTER/1` |
| 8 | 1 | space | `20` |
| 9 | 3 | type | `42 59 45` = `BYE` |
| 12 | 1 | space | `20` |
| 13 | 16 | id | `00000000000000b2` |
| 29 | 1 | end | `0a` |

### Error and edge-case examples

Every one of these datagrams is ignored: no reply, no change to the table, and at most a `debug` log line.

| Datagram | Why |
|---|---|
| `MUSTER/1 WHO 00000000000000c3` | truncated: no final LF |
| `MUSTER/1 WHO 00000000000000c3\r\n` | a CR |
| `MUSTER/2 WHO 00000000000000c3\n` | unknown version |
| `MUSTER/1 PING 00000000000000c3\n` | unknown type |
| `MUSTER/1 WHO c3\n` | id too short |
| `MUSTER/1 WHO 00000000000000C3\n` | upper-case id |
| `MUSTER/1  WHO 00000000000000c3\n` | two spaces |
| `MUSTER/1 WHO 00000000000000c3 please\n` | an extra field |
| `MUSTER/1 HERE 00000000000000b2 0 8000 bob\n` | lifetime out of range |
| `MUSTER/1 HERE 00000000000000b2 15 65536 bob\n` | port out of range |
| `MUSTER/1 HERE 00000000000000b2 15 8000 bob smith\n` | a space in the name |
| `MUSTER/1 HERE 00000000000000b2 15 8000 \x1b[2Jbob\n` | characters that would drive a terminal |
| 200 bytes of anything | too long |

**Out of place.** A `BYE` for an id that is not in the table does nothing. A peer's own `WHO`, heard from the group, gets no answer.

**Split and joined delivery.** UDP never splits a message across reads and never gives two in one read. If a message is sent in two datagrams, both are ignored: the first has no LF, the second does not match. Two messages in one datagram are ignored too, because of the LF in the middle. Two datagrams that arrive close together are read one at a time, and both count.

## Output

`who` prints one line per peer that answered, sorted by name and then by id:

```text
NAME ID ADDRESS PORT
```

```text
alice 00000000000000a1 127.0.0.1 0
bob 00000000000000b2 127.0.0.1 8000
```

`join` prints one line when the table changes:

```text
joined NAME ID ADDRESS PORT
changed NAME ID ADDRESS PORT
left NAME ID
expired NAME ID
```

`PORT` is the service port from the message. Each line ends in `\n` and is written out at once, also when stdout is a pipe.

## Behavior

- **R1.** `--help` and `--version` work and exit with status 0.
- **R2.** A missing command, an unknown flag, a value outside its range, both `--group` and `--broadcast`, or a lifetime not more than the interval is exit status 2.
- **R3.** `who` sends one `WHO`, exactly as in [Message format](#message-format), to the destination and port, from the `--interface` address.
- **R4.** `who` listens for `wait` milliseconds and then prints the peers as in [Output](#output), one line per id, using the latest `HERE` from each. It exits with status 0 even when nobody answered, and then says so on stderr and prints nothing.
- **R5.** Datagrams that are not valid messages are [ignored](#framing), by both commands, and do not stop them.
- **R6.** `join` sends `HERE` then `WHO` to the destination when it starts.
- **R7.** When its sockets are ready, before the first message, `join` logs to stderr: `joined DESTINATION:PORT on INTERFACE as NAME (ID)`.
- **R8.** `join` repeats `HERE` at every interval.
- **R9.** `join` answers a `WHO` from another id with a `HERE` sent to the datagram's source, and does not answer source ports below 1024.
- **R10.** Several peers on one machine share the discovery port, and all of them hear what is sent to the group.
- **R11.** A `HERE` from an unknown id prints `joined`; a changed name, address or port prints `changed`; an unchanged one prints nothing.
- **R12.** A peer ignores messages with its own id.
- **R13.** A `BYE` from a known id removes it and prints `left`. One from an unknown id does nothing.
- **R14.** An entry whose lifetime runs out without a new `HERE` is removed and prints `expired`. Every `HERE` restarts the lifetime.
- **R15.** The table holds at most `max_peers` entries. A new peer beyond that is ignored; known ones are still renewed. `who` keeps at most `max_peers` answers.
- **R16.** On Ctrl-C (SIGINT), `join` sends one `BYE` to the destination and exits with status 0.
- **R17.** With `--broadcast`, messages go to that address and the group socket receives on `0.0.0.0` without joining a group.
- **R18.** Settings follow the precedence and validation in [Configuration](#configuration).
- **R19.** Only peer lines go to stdout; logs and errors go to stderr, at level `info` unless `RUST_LOG` says otherwise (`who`: `warn`). If stdout is closed, the program exits without a panic.
- **R20.** If a socket cannot be set up or the first messages cannot be sent, the program says why and exits with status 1. A later failure to send or receive is logged and `join` keeps running.

## Limits and timeouts

| Limit | Value |
|---|---|
| Longest datagram accepted | 128 bytes |
| Name | 32 characters |
| Peers remembered | `max_peers`, default 256 |
| Messages waiting to be handled | a small fixed number; beyond it, the system may drop datagrams |
| Waiting for answers | `wait`, default 1000 ms |
| Time between announcements | `interval`, default 5 s |
| Time a silent peer is remembered | its `lifetime`, default 15 s |

## Errors and exit codes

| Status | Meaning | Examples |
|---|---|---|
| 0 | Success | `who` finished, `join` stopped on Ctrl-C |
| 1 | Something went wrong with the network or system | the interface address is not this machine's |
| 2 | Something is wrong with what you gave the program | unknown flag, bad group, a configuration file that is unreadable or wrong |

Error messages go to stderr, say what was being attempted, and never include a Rust panic.

## Acceptance criteria

- `cargo run -p draugr-harness -- 21 --bin <path to muster>` passes every stage.
- Two `muster join` in two terminals report each other, `muster who` lists both, and stopping one is reported by the other.
- Unit tests cover parsing and formatting of messages, the peer table with times passed in (no sleeping), and precedence.
- Integration tests run `muster` on the loopback interface with a port chosen for the test.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
- No `unwrap`, `expect` or panic is reachable from input or I/O.
