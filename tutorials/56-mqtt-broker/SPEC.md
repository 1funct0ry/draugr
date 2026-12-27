# 56. MQTT broker: specification

## Scope

`herald` speaks **MQTT 3.1.1** over plain TCP, as defined by the [OASIS standard](https://docs.oasis-open.org/mqtt/mqtt/v3.1.1/os/mqtt-v3.1.1-os.html) and its [approved errata](https://docs.oasis-open.org/mqtt/mqtt/v3.1.1/errata01/os/mqtt-v3.1.1-errata01-os-complete.html). Programs do not talk to each other. They talk to a **broker**: publishers send it messages on named **topics**, and it hands each message to whoever subscribed to that topic.

`herald` is:

- a **broker** (`serve`),
- a **publisher** and a **subscriber** (`pub`, `sub`) that work with any MQTT 3.1.1 broker,
- a **monitor** of a running broker, printed once (`stats`) or as a live terminal view (`dashboard`),
- a **decoder** that prints MQTT packets given as hex (`decode`).

| Part | Section of the standard |
|---|---|
| Fixed header, strings, packet identifiers | 1.5, 2 |
| The fourteen control packets | 3 |
| Sessions, quality of service, redelivery, ordering | 4.1 to 4.6 |
| Topic names, filters and wildcards | 4.7 |
| Protocol violations | 4.8 |

**Left out:** TLS, MQTT over WebSocket (section 6), MQTT 5, shared subscriptions, bridging between brokers, saving sessions or retained messages to disk (both live in memory and are lost when the broker stops), and access control per topic. `herald` is meant to run on a network you trust.

## Command line

```text
herald [--config FILE] <COMMAND>

herald decode       read packets as hex on standard input and print them
herald serve        run the broker
herald pub          publish one message
herald sub          subscribe and print messages
herald stats        print the broker's counters once
herald dashboard    show the broker's counters live in the terminal
```

`--help` and `--version` work everywhere. `--config` is accepted before or after the command.

### `serve` flags

| Flag | Default | Range | Meaning |
|---|---|---|---|
| `--listen ADDR` | `127.0.0.1:1883` | | Address to accept connections on |
| `--sys-interval SECS` | 10 | 0 to 3600 | How often `$SYS` values are published; 0 turns that off |
| `--connect-timeout MS` | 10000 | 100 to 600000 | How long a new connection may take to send CONNECT |
| `--max-clients N` | 64 | 1 to 4096 | Most clients connected at once |
| `--max-sessions N` | 256 | 1 to 65536 | Most sessions, connected and stored |
| `--max-packet BYTES` | 65536 | 128 to 16777216 | Largest Remaining Length accepted |
| `--max-subscriptions N` | 100 | 1 to 10000 | Most subscriptions in one session |
| `--max-inflight N` | 20 | 1 to 65535 | Most unacknowledged messages sent to one client |
| `--max-queued N` | 1000 | 1 to 100000 | Most messages waiting for one session |
| `--max-retained N` | 1000 | 0 to 100000 | Most topics with a retained message |

### Client flags

`pub`, `sub`, `stats` and `dashboard` all take:

| Flag | Default | Meaning |
|---|---|---|
| `--server HOST:PORT` | `127.0.0.1:1883` | The broker |
| `-u`, `--username NAME` | none | User name |
| `-P`, `--password TEXT` | none | Password; needs a user name. Prefer the environment variable: a flag is visible to other users in the process list |
| `--timeout MS` | 10000 | Longest wait to connect and for each acknowledgement (100 to 600000) |

`pub` also takes:

| Flag | Default | Meaning |
|---|---|---|
| `-t`, `--topic TOPIC` | required | Topic name, without wildcards |
| `-m`, `--message TEXT` | | The payload. Exactly one of `-m` and `--stdin` is required |
| `--stdin` | | Read the whole of standard input as the payload |
| `-q`, `--qos N` | 0 | Quality of service: 0, 1 or 2 |
| `-r`, `--retain` | off | Ask the broker to retain the message |
| `-i`, `--id ID` | empty | Client identifier |

`sub` also takes:

| Flag | Default | Meaning |
|---|---|---|
| `-t`, `--topic FILTER` | required, repeatable | Topic filter |
| `-q`, `--qos N` | 0 | Highest quality of service asked for, for every filter |
| `-v`, `--verbose` | off | Print the topic before each payload |
| `--count N` | unlimited | Exit after N messages (1 or more) |
| `-k`, `--keepalive SECS` | 60 | Keep Alive; 0 turns it off |
| `-i`, `--id ID` | empty | Client identifier |
| `--persist` | off | Connect with CleanSession 0; needs `--id` |
| `--will-topic TOPIC` | none | Leave a will on this topic (QoS 0, not retained) |
| `--will-message TEXT` | empty | The will's payload; needs `--will-topic` |

## Configuration

A TOML file named by `--config` or the `HERALD_CONFIG` environment variable. Without either, no file is read. Unknown keys are an error. All keys are optional.

```toml
listen = "127.0.0.1:1883"      # serve
server = "127.0.0.1:1883"      # client commands
username = "ann"               # client commands
password = "correct horse"     # client commands
sys_interval = 10
connect_timeout_ms = 10000
max_clients = 64
max_sessions = 256
max_packet = 65536
max_subscriptions = 100
max_inflight = 20
max_queued = 1000
max_retained = 1000

[[user]]                       # serve: who may connect
name = "ann"
password = "correct horse"
```

Precedence, highest first: **flags, environment, file, defaults**. The environment variables are `HERALD_CONFIG`, `HERALD_LISTEN`, `HERALD_SERVER`, `HERALD_USERNAME` and `HERALD_PASSWORD`. A value out of range, an unknown key, a `[[user]]` with an empty or repeated name, or a file that cannot be read stops the program with exit code 2.

Passwords in this file are plain text. Keep the file readable by you alone, and do not reuse a password that matters: without TLS it also crosses the network in the clear.

## Protocol

### Overview

There are two roles: **clients** and one **server**, the broker. The transport is TCP; the standard port for MQTT without TLS is **1883**. A client opens the connection and speaks first, with CONNECT. The broker answers CONNACK. From then on either side may send at any time: MQTT is not request and response. A client ends the connection cleanly by sending DISCONNECT and closing.

Everything on the connection, in both directions, is a sequence of **control packets**.

### Message format

#### Fixed header

Every packet starts with 2 to 5 bytes:

```text
   bit  7   6   5   4   3   2   1   0
      +---------------+---------------+
byte 1|  packet type  |     flags     |
      +---------------+---------------+
byte 2| Remaining Length, 1 to 4 bytes|
      +-------------------------------+
```

**Remaining Length** counts the bytes that follow it. Each of its bytes holds 7 bits of the number, least significant group first; the top bit says that another byte follows. A fourth byte with the top bit set is malformed.

| Value | Bytes |
|---|---|
| 0 | `00` |
| 127 | `7f` |
| 128 | `80 01` |
| 321 | `c1 02` |
| 16383 | `ff 7f` |
| 16384 | `80 80 01` |
| 268435455 (largest) | `ff ff ff 7f` |

A longer form than needed, such as `80 00` for zero, is accepted.

| Type | Name | Direction | Flags (bits 3 to 0) | Contents after the fixed header |
|---|---|---|---|---|
| 1 | CONNECT | client to server | `0000` | See below |
| 2 | CONNACK | server to client | `0000` | 2 bytes |
| 3 | PUBLISH | both | DUP, QoS (2 bits), RETAIN | Topic, packet identifier, payload |
| 4 | PUBACK | both | `0000` | Packet identifier |
| 5 | PUBREC | both | `0000` | Packet identifier |
| 6 | PUBREL | both | `0010` | Packet identifier |
| 7 | PUBCOMP | both | `0000` | Packet identifier |
| 8 | SUBSCRIBE | client to server | `0010` | Packet identifier, filter and QoS pairs |
| 9 | SUBACK | server to client | `0000` | Packet identifier, return codes |
| 10 | UNSUBSCRIBE | client to server | `0010` | Packet identifier, filters |
| 11 | UNSUBACK | server to client | `0000` | Packet identifier |
| 12 | PINGREQ | client to server | `0000` | none |
| 13 | PINGRESP | server to client | `0000` | none |
| 14 | DISCONNECT | client to server | `0000` | none |

Types 0 and 15 are reserved. A reserved type, or flags other than those listed, make the packet malformed.

#### Strings and numbers

A two-byte integer is big-endian. A **string** is a two-byte length followed by that many bytes of UTF-8. It must be well-formed UTF-8 (so no encoded surrogates) and must not contain U+0000. **Binary data**, used for passwords and will payloads, is a two-byte length and any bytes.

A **packet identifier** is a two-byte integer that is never 0.

### Framing

A packet ends exactly Remaining Length bytes after its Remaining Length field. There are no delimiters and nothing is escaped. TCP keeps no boundaries: one read may give half a packet, or three packets and the start of a fourth.

A Remaining Length above `max_packet` is refused as soon as the header is read: the connection is closed without waiting for the body. A packet whose fields need more bytes than Remaining Length gives, or leave some over, is malformed.

### Commands and replies

Each dump below is followed by its bytes explained.

#### CONNECT

| Field | Size | Value |
|---|---|---|
| Protocol name | 6 | The string `MQTT`: `00 04 4d 51 54 54` |
| Protocol level | 1 | 4 |
| Connect flags | 1 | See below |
| Keep Alive | 2 | Seconds; 0 means none |
| Client identifier | string | Always present, may be empty |
| Will topic | string | Only with the Will flag |
| Will message | binary | Only with the Will flag |
| User name | string | Only with the User Name flag |
| Password | binary | Only with the Password flag |

| Flag bit | 7 | 6 | 5 | 4-3 | 2 | 1 | 0 |
|---|---|---|---|---|---|---|---|
| Meaning | User Name | Password | Will Retain | Will QoS | Will | CleanSession | Reserved, 0 |

The packet is malformed if the reserved bit is set; if Will QoS or Will Retain is set without the Will flag; if Will QoS is 3; if Password is set without User Name; or if the will topic is not a valid [topic name](#topics-and-filters).

The smallest useful one, client `c1`, clean session, Keep Alive 60:

```text
10 0e 00 04 4d 51 54 54 04 02 00 3c 00 02 63 31
```

| Bytes | Meaning |
|---|---|
| `10 0e` | CONNECT, 14 bytes follow |
| `00 04 4d 51 54 54` | `MQTT` |
| `04` | Level 4, which is MQTT 3.1.1 |
| `02` | CleanSession |
| `00 3c` | Keep Alive 60 s |
| `00 02 63 31` | Client identifier `c1` |

One with every field:

```text
10 27 00 04 4d 51 54 54 04 ee 00 3c 00 04 64 65 76 37 00 06 73 2f 64 65 76 37
00 04 67 6f 6e 65 00 03 61 6e 6e 00 02 70 77
```

| Bytes | Meaning |
|---|---|
| `10 27` | CONNECT, 39 bytes follow |
| `00 04 4d 51 54 54 04` | `MQTT`, level 4 |
| `ee` | `11101110`: User Name, Password, Will Retain, Will QoS 1, Will, CleanSession |
| `00 3c` | Keep Alive 60 s |
| `00 04 64 65 76 37` | Client identifier `dev7` |
| `00 06 73 2f 64 65 76 37` | Will topic `s/dev7` |
| `00 04 67 6f 6e 65` | Will message `gone` |
| `00 03 61 6e 6e` | User name `ann` |
| `00 02 70 77` | Password `pw` |

#### CONNACK

```text
20 02 00 00
```

`20 02` is CONNACK with 2 bytes. The third byte holds **Session Present** in bit 0 (the rest 0), the fourth the return code.

| Code | Meaning | `herald` sends it when |
|---|---|---|
| 0 | Accepted | |
| 1 | Unacceptable protocol level | The level is not 4 |
| 2 | Identifier rejected | The identifier is over 128 bytes, or empty with CleanSession 0 |
| 3 | Server unavailable | `max_clients` or `max_sessions` is reached |
| 4 | Bad user name or password | The user is unknown or the password wrong |
| 5 | Not authorized | Users are configured and no user name was sent |

With a code other than 0, Session Present is 0 and the broker closes the connection after sending it, ignoring anything else the client sent.

The broker checks a CONNECT in this order, and the first failure decides: well-formed and protocol name `MQTT` (else close, sending nothing); level (code 1, and the rest of the packet is not examined); client identifier (2); credentials (5 or 4); capacity (3).

#### PUBLISH

The fixed header's flags are DUP (bit 3), QoS (bits 2 and 1) and RETAIN (bit 0). Then:

| Field | Size | Present |
|---|---|---|
| Topic name | string | Always |
| Packet identifier | 2 | Only if QoS is 1 or 2 |
| Payload | the rest | Always, may be empty |

QoS 0, topic `a/b`, payload `hi`:

```text
30 07 00 03 61 2f 62 68 69
```

| Bytes | Meaning |
|---|---|
| `30 07` | PUBLISH, QoS 0, 7 bytes follow |
| `00 03 61 2f 62` | Topic `a/b` |
| `68 69` | Payload `hi` |

The same at QoS 1 with packet identifier 10 is `32 09 00 03 61 2f 62 00 0a 68 69`, at QoS 2 it starts with `34`, a redelivery of the QoS 1 one starts with `3a`, and a retained QoS 0 one starts with `31`.

QoS 3, DUP with QoS 0, packet identifier 0, and a topic name that is empty or holds `+` or `#` are all malformed.

#### PUBACK, PUBREC, PUBREL, PUBCOMP

Each is a fixed header, Remaining Length 2, and the packet identifier.

| Packet | Example for identifier 10 | Says |
|---|---|---|
| PUBACK | `40 02 00 0a` | A QoS 1 PUBLISH is accepted |
| PUBREC | `50 02 00 0a` | A QoS 2 PUBLISH is received |
| PUBREL | `62 02 00 0a` | The sender releases it: that identifier will not be resent |
| PUBCOMP | `70 02 00 0a` | The exchange is complete |

Byte by byte, `62 02 00 0a` is type 6 with the required flags `0010`, two bytes follow, identifier 10.

#### SUBSCRIBE and SUBACK

SUBSCRIBE is a packet identifier and then one or more pairs of a string (the filter) and one byte (the highest QoS wanted, 0 to 2; other bits 0). Identifier 1, `a/b` at QoS 1 and `c/#` at QoS 2:

```text
82 0e 00 01 00 03 61 2f 62 01 00 03 63 2f 23 02
```

| Bytes | Meaning |
|---|---|
| `82 0e` | SUBSCRIBE, 14 bytes follow |
| `00 01` | Packet identifier 1 |
| `00 03 61 2f 62` `01` | Filter `a/b`, QoS 1 |
| `00 03 63 2f 23` `02` | Filter `c/#`, QoS 2 |

SUBACK carries the same identifier and one return code per filter, in order: the granted QoS (0, 1 or 2), or `80` for refused.

```text
90 04 00 01 01 02
```

`herald` grants the QoS asked for. It answers `80` for a filter that would take the session over `max_subscriptions`. Subscribing to a filter the session already has replaces it, takes no new place, and sends the matching retained messages again.

No pairs, a QoS of 3, or an invalid filter are violations: the broker closes the connection.

#### UNSUBSCRIBE and UNSUBACK

A packet identifier and one or more filters. A subscription is removed when its filter is the same, character for character; wildcards are not expanded.

```text
a2 07 00 02 00 03 61 2f 62      UNSUBSCRIBE, identifier 2, filter a/b
b0 02 00 02                     UNSUBACK, identifier 2
```

The broker always answers, whether or not anything was removed. No filters is a violation.

#### PINGREQ, PINGRESP, DISCONNECT

```text
c0 00      PINGREQ
d0 00      PINGRESP, the answer to each PINGREQ
e0 00      DISCONNECT: the client is leaving on purpose
```

On DISCONNECT the broker throws the will away and closes the connection.

### Topics and filters

A **topic name** is a non-empty string such as `home/kitchen/temp`. `/` separates **levels**; a level may be empty, so `a`, `a/`, `/a` and `a//b` are all different names. Names are case sensitive and may contain spaces. They never contain `+` or `#`.

A **topic filter** is a topic name that may also use wildcards:

- `+` stands for exactly one level. It must be a whole level: `a/+/c` is valid, `a/b+` is not.
- `#` stands for the parent and everything below it. It must be a whole level and the last one: `a/#` and `#` are valid, `a#` and `a/#/c` are not.

| Filter | Matches | Does not match |
|---|---|---|
| `a/b` | `a/b` | `a/B`, `a/b/` |
| `a/+` | `a/b`, `a/` | `a`, `a/b/c` |
| `+/+` | `/x`, `a/b` | `x` |
| `a/#` | `a`, `a/b`, `a/b/c` | `ab` |
| `#` | `a`, `a/b/c` | `$SYS/x` |
| `+/x` | `a/x` | `$SYS/x` |
| `$SYS/#` | `$SYS/x` | `a` |

**A filter whose first character is a wildcard never matches a name that starts with `$`.**

Names starting with `$` belong to the broker. A PUBLISH from a client to such a name is acknowledged as its QoS requires and then discarded: not delivered, not retained, not counted.

### Delivery and quality of service

**Routing.** A published message goes to every session with at least one matching filter, including the publisher's own. A session gets one copy, even when several of its filters match. The copy's QoS is the lower of the publisher's QoS and the highest QoS granted to the matching filters. Its RETAIN and DUP flags are 0 whatever the publisher sent.

The broker sends the publisher its PUBACK or PUBREC **before** the copies, so a client subscribed to its own topic reads the acknowledgement first.

| QoS | Promise | Sender to receiver |
|---|---|---|
| 0 | At most once | PUBLISH |
| 1 | At least once | PUBLISH, then PUBACK back |
| 2 | Exactly once | PUBLISH, PUBREC back, PUBREL, PUBCOMP back |

The two halves of a message's journey, publisher to broker and broker to subscriber, are separate exchanges with separate packet identifiers.

**Receiving at QoS 2.** The broker routes the message when the PUBLISH first arrives, answers PUBREC, and remembers the identifier. Another PUBLISH with that identifier gets PUBREC again and is not routed again. PUBREL makes the broker forget the identifier and answer PUBCOMP; a PUBREL for an unknown identifier is answered with PUBCOMP too. After PUBCOMP the identifier means a new message.

**Receiving at QoS 1.** Every PUBLISH is a new message, DUP or not.

**Sending.** The broker numbers the messages of QoS 1 and 2 it sends in each session: 1, 2, 3, and so on, wrapping from 65535 to 1 and skipping identifiers still in use. An identifier is in use until PUBACK (QoS 1) or PUBCOMP (QoS 2). A PUBREC is answered with PUBREL, also when its identifier is unknown. An unknown PUBACK or PUBCOMP is ignored.

**Window and queue.** At most `max_inflight` messages of QoS 1 and 2 are in use in a session. Further ones wait in the session's queue, in order, and go out as identifiers are freed. The queue holds at most `max_queued` messages; a message that does not fit is dropped and counted. QoS 0 messages do not use the window.

**Ordering.** Messages from one publisher at one QoS reach a subscriber in the order they were published.

### Retained messages

A PUBLISH with RETAIN set is also stored as **the** retained message of its topic, with its QoS, replacing the previous one. With an empty payload it removes the stored one instead. The message is routed to current subscribers as usual (with RETAIN 0), empty payload included.

When a client subscribes, after the SUBACK it gets the retained message of each matching topic, with RETAIN **1**, at the lower of the stored and granted QoS. Filters are handled one at a time in the order given, and the topics of one filter in byte order of their names. A topic matched by two filters in one SUBSCRIBE is therefore sent twice.

At most `max_retained` topics are stored. A new topic beyond that is delivered but not stored.

### Sessions

A **session** is what the broker knows about a client identifier: its subscriptions, its queue, the messages sent and not yet fully acknowledged, the next packet identifier, and the QoS 2 identifiers received and not yet released.

| CONNECT | Stored session exists? | Effect | Session Present |
|---|---|---|---|
| CleanSession 1 | either | Any old session is discarded; the new one dies with the connection | 0 |
| CleanSession 0 | no | A new session, which outlives the connection | 0 |
| CleanSession 0 | yes | The session is resumed | 1 |

An empty client identifier (with CleanSession 1) is given a unique one by the broker.

While the client of a stored session is away, matching messages of QoS 1 and 2 are queued; QoS 0 ones are dropped.

**On resuming**, right after the CONNACK, the broker sends again, in the order they were first sent: the PUBLISH with DUP 1 and the same identifier for each message not yet acknowledged by PUBACK or PUBREC, and the PUBREL for each acknowledged by PUBREC but not PUBCOMP. Then the queue drains. This is the only time anything is sent twice: on a live connection TCP already does that work.

**Takeover.** A CONNECT whose identifier belongs to a connected client makes the broker close the older connection, as if it had failed, and then handle the CONNECT as above.

When `max_sessions` sessions exist, a CONNECT needing a new one gets CONNACK code 3.

### Will messages

A will is a message the client leaves with the broker at CONNECT. The broker publishes it, exactly like a PUBLISH from that client (QoS, RETAIN and all), when the connection ends **without** DISCONNECT: the peer closes or resets, Keep Alive expires, the client violates the protocol, or another client takes over its identifier. It is published at most once. It is not published after DISCONNECT, after a refused CONNECT, or when the broker itself is shutting down.

### `$SYS` topics

The broker reports on itself under `$SYS/broker/`. Payloads are text; numbers are decimal.

| Topic after `$SYS/broker/` | Value |
|---|---|
| `version` | `herald` and its version, such as `herald 0.1.0` |
| `uptime` | Whole seconds since start |
| `clients/connected` | Connected clients |
| `sessions/total` | Sessions, connected and stored |
| `subscriptions/count` | Subscriptions in all sessions |
| `retained/count` | Topics with a retained message |
| `messages/received` | PUBLISH packets accepted from clients (a repeated QoS 2 one counts once; `$` topics do not count) |
| `messages/sent` | PUBLISH packets sent to clients, redeliveries included, `$SYS` ones excluded |
| `messages/dropped` | Messages dropped because a queue was full |

A client that subscribes to a filter matching some of these gets their values **as they are at that moment**, after the SUBACK, with RETAIN 1 and QoS 0, in the order of the table. Every `sys_interval` seconds after the broker started, the current values are published to matching subscribers with RETAIN 0 and QoS 0, in the same order. `$SYS` messages are not part of `retained/count`.

### States

| State | Accepts from the client | Anything else |
|---|---|---|
| Waiting for CONNECT | CONNECT | Close, send nothing |
| Connected | PUBLISH, PUBACK, PUBREC, PUBREL, PUBCOMP, SUBSCRIBE, UNSUBSCRIBE, PINGREQ, DISCONNECT | A second CONNECT, or CONNACK, SUBACK, UNSUBACK, PINGRESP: close |
| Closed | nothing | |

MQTT 3.1.1 has no error reply. Whenever a client breaks a rule, the broker **closes the connection**; a stored session survives, and the will is published.

### Timing

- A connection that has not completed a CONNECT within `connect_timeout_ms` is closed.
- **Keep Alive.** If a client's value K is not 0 and nothing arrives from it for 1.5 × K seconds, the broker closes the connection. Any complete packet resets the clock. A client sends PINGREQ when it has had nothing else to send for K seconds.
- There is no retransmission timer: see [Sessions](#sessions).
- A subscriber that does not read must not delay anyone else. When the broker's buffer towards it is full, QoS 0 messages for it are dropped; if a packet that may not be dropped does not fit, the connection is closed.

### Example sessions

Each line is one packet. `C:` is the client, `S:` the broker.

A client subscribes, receives its own messages, and leaves:

```text
C: 10 0e 00 04 4d 51 54 54 04 02 00 3c 00 02 63 31     CONNECT c1
S: 20 02 00 00                                         CONNACK accepted
C: 82 08 00 01 00 03 61 2f 62 01                       SUBSCRIBE 1: a/b QoS 1
S: 90 03 00 01 01                                      SUBACK 1: granted 1
C: 30 07 00 03 61 2f 62 68 69                          PUBLISH a/b "hi" QoS 0
S: 30 07 00 03 61 2f 62 68 69                          PUBLISH a/b "hi" QoS 0
C: 32 09 00 03 61 2f 62 00 07 79 6f                    PUBLISH a/b "yo" QoS 1, id 7
S: 40 02 00 07                                         PUBACK 7
S: 32 09 00 03 61 2f 62 00 01 79 6f                    PUBLISH a/b "yo" QoS 1, id 1
C: 40 02 00 01                                         PUBACK 1
C: c0 00                                               PINGREQ
S: d0 00                                               PINGRESP
C: e0 00                                               DISCONNECT
```

QoS 2 from end to end, with publisher `P` and subscriber `Q`, both already connected and `Q` subscribed to `a/b` at QoS 2:

```text
P: 34 09 00 03 61 2f 62 00 05 68 69     PUBLISH a/b "hi" QoS 2, id 5
S->P: 50 02 00 05                       PUBREC 5
S->Q: 34 09 00 03 61 2f 62 00 01 68 69  PUBLISH a/b "hi" QoS 2, id 1
Q: 50 02 00 01                          PUBREC 1
P: 62 02 00 05                          PUBREL 5
S->P: 70 02 00 05                       PUBCOMP 5
S->Q: 62 02 00 01                       PUBREL 1
Q: 70 02 00 01                          PUBCOMP 1
```

The two exchanges are independent: the order between a line to `P` and a line to `Q` is not fixed.

A resumed session. `d1` connected with CleanSession 0, subscribed to `a` at QoS 1, received the message with identifier 1 and dropped the connection without PUBACK:

```text
C: 10 0e 00 04 4d 51 54 54 04 00 00 3c 00 02 64 31   CONNECT d1, CleanSession 0
S: 20 02 01 00                                       CONNACK, session present
S: 3a 06 00 01 61 00 01 78                           PUBLISH a "x" QoS 1, id 1, DUP
C: 40 02 00 01                                       PUBACK 1
```

### Error and edge-case examples

| Input | Result |
|---|---|
| `c0 00` as the first packet | Close |
| CONNECT with level 5 | `20 02 00 01`, close |
| CONNECT with level 3 and protocol name `MQIsdp` (MQTT 3.1) | Close, send nothing |
| CONNECT, empty identifier, CleanSession 0 | `20 02 00 02`, close |
| `10 ff ff ff ff` | Close: Remaining Length too long |
| `30 81 80 04` when `max_packet` is 65536 | Close at once: Remaining Length is 65537 |
| `36 07 ...` (QoS 3) | Close |
| `80 06 ...` (SUBSCRIBE with flags `0000`) | Close |
| PUBLISH to `a/+` | Close |
| SUBSCRIBE to `a#` | Close |
| A second CONNECT | Close |
| Half a packet, then nothing | Nothing happens until Keep Alive expires |

**Split delivery.** `30 07 00` followed, later, by `03 61 2f 62 68 69` is one PUBLISH.

**Several packets in one write.** A client may send CONNECT, SUBSCRIBE and PINGREQ together without waiting. The broker answers each, in order: CONNACK, SUBACK, any retained messages, PINGRESP.

## The client commands

All of them connect, send CONNECT with level 4, CleanSession 1 (0 with `--persist`), Keep Alive 60 (or `--keepalive`), the client identifier (empty unless `--id`), then the will, user name and password if given, and wait for CONNACK. A CONNACK code other than 0, a closed connection, a malformed or unexpected packet, or `--timeout` passing makes them print `herald: <reason>` to standard error and exit 1. For a refusal the reason is `connection refused: ` and the name from the CONNACK table above, in lower case, such as `connection refused: not authorized`.

`stats`, `dashboard` and `pub` use Keep Alive 60.

### `pub`

Sends one PUBLISH (packet identifier 1 when QoS is above 0), completes the exchange for its QoS, sends DISCONNECT and exits 0. It prints nothing.

### `sub`

Sends one SUBSCRIBE (identifier 1) with every filter, in order. An `80` in the SUBACK is an error: `herald: subscription refused: FILTER`, exit 1.

For each message it writes the payload bytes and a newline to standard output, or with `-v` the topic, a space, the payload and a newline, and flushes at once. It answers QoS 1 with PUBACK, and QoS 2 with PUBREC and later PUBCOMP, printing a QoS 2 message once even if it is sent again. Messages may arrive before the SUBACK; they are handled the same.

With `--keepalive K` it sends PINGREQ whenever it has sent nothing for K seconds, and gives up with `herald: keep alive timeout` when a PINGRESP does not come within another K seconds.

After `--count` messages, once the last one's exchange is finished (PUBACK sent, or PUBCOMP sent), or on SIGINT or SIGTERM, it sends DISCONNECT and exits 0. If the broker closes the connection first, that is `herald: connection closed by the broker`, exit 1.

### `stats`

Subscribes to `$SYS/broker/#` at QoS 0, waits until it has all nine values, prints one line each in the order of the [`$SYS` table](#sys-topics), sends DISCONNECT and exits 0. A line is the topic without `$SYS/broker/`, a space, and the value:

```text
version herald 0.1.0
uptime 12
clients/connected 1
```

The values arrive in whatever order the broker likes; the output order is fixed. Control characters in a value are printed as `?`.

### `dashboard`

Subscribes like `stats` and keeps running, showing every value and, for `messages/received` and `messages/sent`, how they change between updates. `q`, `Esc` or Ctrl-C leaves: the terminal is restored, DISCONNECT is sent and the exit code is 0. The terminal is also restored when it ends because of an error. If standard output is not a terminal it prints `herald: dashboard needs a terminal` and exits 1 without connecting.

### `decode`

Reads all of standard input (at most 1 MiB), takes it as pairs of hex digits separated by any amount of whitespace, and prints one line for each packet:

```text
CONNECT id=c1 clean=1 keepalive=60
CONNECT id=dev7 clean=1 keepalive=60 will=s/dev7 will_qos=1 will_retain=1 will_len=4 username=ann password=yes
CONNACK session_present=0 code=0
PUBLISH topic=a/b qos=1 retain=0 dup=0 id=10 len=2
PUBLISH topic=a/b qos=0 retain=0 dup=0 len=2
PUBACK id=10
PUBREC id=10
PUBREL id=10
PUBCOMP id=10
SUBSCRIBE id=1 a/b:1 c/#:2
SUBACK id=1 1,2,128
UNSUBSCRIBE id=2 a/b c
UNSUBACK id=2
PINGREQ
PINGRESP
DISCONNECT
```

An empty client identifier is printed `id=-`. `will_len` is the length of the will message in bytes, `len` that of the payload. A password is never printed. In identifiers, topics, filters and user names, control characters are printed as `?`.

At the first malformed packet (including a CONNECT whose level is not 4) it prints `herald: invalid packet: <why>` to standard error; if the input ends inside a packet, `herald: incomplete packet`. Lines for the packets before it are still printed. Exit 1. Input that is not hex is `herald: invalid packet: <why>` too. Empty input prints nothing and exits 0.

## Behavior

Decoding:

- **R1** `decode` splits packets by the fixed header, with every Remaining Length size, and names the three packets that have no body.
- **R2** `decode` prints CONNECT and CONNACK.
- **R3** `decode` prints PUBLISH, the four acknowledgements, SUBSCRIBE, SUBACK, UNSUBSCRIBE and UNSUBACK.
- **R4** Malformed or truncated input is rejected as described, exit 1.

Connections:

- **R5** `serve` logs a line containing `listening on HOST:PORT`, the address it got, to standard error.
- **R6** A CONNECT is answered with CONNACK; PINGREQ with PINGRESP; DISCONNECT closes; packets may be split or joined.
- **R7** A wrong first packet, a second CONNECT, a malformed or oversized packet closes the connection and the broker goes on.
- **R8** Level and client identifier are refused with codes 1 and 2.
- **R9** Keep Alive is enforced at 1.5 times its value.
- **R10** A connection that sends no CONNECT is closed after `connect_timeout_ms`.
- **R11** Over `max_clients`, CONNACK code 3.
- **R12** On SIGINT or SIGTERM the broker closes its connections and exits 0.

Publishing and subscribing:

- **R13** SUBSCRIBE is acknowledged and matching publications are delivered to every subscriber.
- **R14** UNSUBSCRIBE stops delivery and is always acknowledged.
- **R15** A subscriber that does not read does not stop the others.
- **R16** Wildcards match as in the table, and never a `$` name at the first level.
- **R17** One copy per session for overlapping filters.
- **R18** Invalid names and filters close the connection; over `max_subscriptions`, return code `80`.
- **R19** QoS 1 is acknowledged, delivered at the lower QoS, and numbered from 1.
- **R20** An incoming QoS 2 message is routed once, whatever is repeated before PUBREL.
- **R21** Outgoing QoS 2 follows PUBLISH, PUBREL, completion.
- **R22** Retained messages are stored, replaced, removed and sent on subscription as described.
- **R23** Wills are published exactly when described.
- **R24** A second connection with the same identifier closes the first.
- **R25** CleanSession and Session Present behave as in the table; messages are queued for an absent client.
- **R26** Resuming resends unfinished PUBLISH and PUBREL packets.
- **R27** `max_inflight` and `max_queued` are enforced.

Security and configuration:

- **R28** With users configured, CONNACK 4 and 5 as described.
- **R29** Flags override environment, which overrides the file.
- **R30** Invalid configuration or usage is exit 2.

Client and monitoring:

- **R31** `pub` sends the packets described for each QoS and flag.
- **R32** Client failures exit 1 with a message.
- **R33** `sub` subscribes, prints and acknowledges as described.
- **R34** `sub` keeps the connection alive, and `--persist` and the will flags reach the CONNECT.
- **R35** The `$SYS` topics report the values described.
- **R36** `stats` prints all nine values in order.
- **R37** `dashboard` shows the values live, and refuses to run without a terminal.

## Limits and timeouts

| Limit | Default |
|---|---|
| Remaining Length | `max_packet`, 65536 |
| Client identifier | 128 bytes |
| Clients / sessions | 64 / 256 |
| Open TCP connections | `max_clients` + 16; more are closed at once |
| Subscriptions per session | 100 |
| Unacknowledged / queued per session | 20 / 1000 |
| Retained topics | 1000 |
| CONNECT deadline | 10 s |
| `decode` input | 1 MiB |

The client commands apply `max_packet` to what they receive.

A broker on an open network lets anyone read and write every topic unless users are configured, and even then passwords cross in the clear. Listen on `127.0.0.1` while you learn.

## Errors and exit codes

| Code | Meaning |
|---|---|
| 0 | Success |
| 1 | Cannot bind or connect; refused, closed or timed out; invalid input to `decode` |
| 2 | Usage or configuration error |

## Acceptance criteria

- [ ] All stages of `draugr-harness 56` pass.
- [ ] `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
- [ ] No input makes the program panic.
- [ ] `mosquitto_pub` and `mosquitto_sub` work against `herald serve` at all three levels of QoS.
- [ ] The codec and the topic matching have unit tests, and the broker has a test over loopback.
