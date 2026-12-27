# 64. Cluster membership agent: specification

## Scope

You build one program, `murmur`, that keeps a list of the machines in a cluster, the same list on every one of them, with no server and no leader:

- `murmur agent` joins the cluster, watches the other members and reports who joins, leaves and dies,
- `murmur members` asks a running agent for its list.

The design is **SWIM**: A. Das, I. Gupta and A. Motivala, ["SWIM: Scalable Weakly-consistent Infection-style Process Group Membership Protocol"](https://www.cs.cornell.edu/projects/Quicksilver/public_pdfs/SWIM.pdf), DSN 2002. The paper describes the algorithm but **no wire format**, so this document defines one. Everything you need is here; section numbers below refer to the paper.

**Implemented:** random-target failure detection with indirect probes (section 3.1), dissemination by piggybacking (4.1), suspicion with incarnation numbers (4.2), round-robin target selection (4.3), joining through known members (3.2), voluntary leaving.

**Where `murmur` differs from the paper:**

- **A failed member can come back.** In the paper a `Confirm` overrides every `Alive` and `Suspect`. Here it overrides only those of the same or an older [incarnation](#incarnations), so a restarted member can rejoin.
- **Leaving has its own state**, so that "it said goodbye" and "it vanished" are reported differently.
- **A suspect or failed member is told so** whenever you send it anything, which is how it gets the chance to answer.
- The base of the logarithm, which the paper leaves open, is 2. A message carries up to 8 updates rather than 6.
- One queue of updates, not the paper's two buffers for joined and failed members.
- **Only the accused can clear a suspicion.** Section 4.2 says a member that reaches a suspect spreads `Alive`, but its own ordering rules only let a *newer* incarnation beat `Suspect`, and only the member itself may create one.

**Left out:** IPv6; multicast or broadcast discovery (tutorials 21 and 54); encryption and authentication; custom metadata on members; full-state anti-entropy between random members; adapting timeouts to measured round-trip times.

> **There is no authentication.** Anyone who can send a datagram to an agent can add members, declare others dead, or ask for the list, and a 13-byte question can draw a much larger answer. Run it on `127.0.0.1`, or on a network that is yours and closed to others.

## Command line

```text
murmur agent   [--bind <IP:PORT>] [--join <IP:PORT>]... [options]
murmur members [--agent <IP:PORT>] [--timeout-ms <MS>]
murmur --help | --version
```

Both commands also take `--config <FILE>`.

### `agent`

| Flag | Environment variable | Default | Allowed |
|---|---|---|---|
| `--bind` | `MURMUR_BIND` | `127.0.0.1:7946` | a member address |
| `--join` (repeatable) | `MURMUR_JOIN` (comma-separated) | none | member addresses |
| `--period-ms` | `MURMUR_PERIOD_MS` | `1000` | 100 to 60000 |
| `--timeout-ms` | `MURMUR_TIMEOUT_MS` | `200` | 10 to 20000, and at most a third of the period |
| `--indirect` | `MURMUR_INDIRECT` | `3` | 0 to 8 |
| `--suspect-mult` | `MURMUR_SUSPECT_MULT` | `3` | 1 to 20 |
| `--retransmit-mult` | `MURMUR_RETRANSMIT_MULT` | `3` | 1 to 20 |
| `--max-members` | `MURMUR_MAX_MEMBERS` | `128` | 1 to 1024 other members |
| `--forget-ms` | `MURMUR_FORGET_MS` | `60000` | 0 to 3600000 |

A **member address** is an IPv4 address and a port from 1 to 65535. The IP address may not be `0.0.0.0`, `255.255.255.255` or a multicast address. The address you bind to is your name in the cluster: it has to be one the others can send to.

### `members`

| Flag | Environment variable | Default | Allowed |
|---|---|---|---|
| `--agent` | `MURMUR_AGENT` | `127.0.0.1:7946` | a member address |
| `--timeout-ms` | `MURMUR_QUERY_TIMEOUT_MS` | `1000` | 10 to 60000 |

It prints one line per member the agent knows, itself included, sorted by IP address (as a number) and then port: the address, the state (`alive`, `suspect`, `failed` or `left`) and the incarnation, separated by single spaces.

```text
127.0.0.1:7946 alive 0
127.0.0.1:7947 suspect 2
127.0.0.1:7948 left 0
```

## Configuration

`--config` (or `MURMUR_CONFIG`) names a TOML file. No file is read unless one is named.

```toml
# murmur.toml
bind = "127.0.0.1:7946"
join = ["127.0.0.1:7947", "127.0.0.1:7948"]
period_ms = 1000
timeout_ms = 200
indirect = 3
suspect_mult = 3
retransmit_mult = 3
max_members = 128
forget_ms = 60000
agent = "127.0.0.1:7946"
query_timeout_ms = 1000
```

Every key is optional, and each command ignores the ones it does not use. An unknown key, a wrong type or a value outside the allowed range is an error.

For each setting, the first present wins: **flag, environment variable, configuration file, default**. A `--join` flag replaces the list from the environment or the file; it does not add to it. The rule about `timeout_ms` and the period applies to the final values.

## Protocol

### Overview

Every agent is an equal **member**. Agents talk over **UDP**; the default port is **7946**. One datagram is one message, and each member uses the one socket it bound for everything it sends, so **the source address of a datagram says who sent it**.

A new member sends `JOIN` to one or more members it has been told about, its **seeds**, and gets back the list. From then on, time is cut into **protocol periods**. In each period a member sends a `PING` to one other member and expects an `ACK`. If none comes it asks a few others to try (`PING-REQ`). What a member learns about others it does not broadcast: it tucks it into the pings and acks it was sending anyway, and the news spreads like a rumour.

`QUERY` and `STATUS` are a side door for `murmur members`, which is not a member.

### Member states

| Code | State | Meaning |
|---|---|---|
| 1 | alive | answering, as far as anyone knows |
| 2 | suspect | missed a probe; still a member, and still probed |
| 3 | failed | the suspicion ran out: gone |
| 4 | left | said goodbye |

### Incarnations

Every member has an **incarnation number**, which starts at 0 each time its process starts. **Only the member itself may increase it**, and it does so to prove that a rumour about it is out of date. Every statement about a member is a triple of state, address and incarnation, called an **update**: "127.0.0.1:7947 is suspect at incarnation 2".

### Which update wins

Each agent holds one **record** per member: the newest update it accepted. A new update replaces the record only if it is **newer**:

- it has a higher incarnation than the record, or
- it has the same incarnation and a higher state code.

Otherwise it is ignored. So, at incarnation `i`:

| Update | Replaces `alive` at `j` | `suspect` at `j` | `failed` at `j` | `left` at `j` |
|---|---|---|---|---|
| `alive i` | if i > j | if i > j | if i > j | if i > j |
| `suspect i` | if i ≥ j | if i > j | if i > j | if i > j |
| `failed i` | if i ≥ j | if i ≥ j | if i > j | if i > j |
| `left i` | if i ≥ j | if i ≥ j | if i ≥ j | if i > j |

An update about a member you have no record of is always accepted.

### Events

An agent writes one line to **standard output** when its view of another member changes state:

| Record before | Record after | Lines |
|---|---|---|
| none | alive | `join ADDR` |
| none | suspect | `join ADDR`, then `suspect ADDR` |
| none | failed or left | nothing |
| alive | suspect | `suspect ADDR` |
| suspect | alive | `alive ADDR` |
| alive or suspect | failed | `failed ADDR` |
| alive, suspect or failed | left | `left ADDR` |
| failed or left | alive | `join ADDR` |
| failed or left | suspect | `join ADDR`, then `suspect ADDR` |

A change of incarnation alone prints nothing. Nothing is printed about yourself. Each line is flushed at once.

### Message format

All numbers are unsigned and big-endian. Every message starts with a 12-byte header:

```text
 0      2      3      4             8             12
 +------+------+------+-------------+-------------+
 |magic | ver  | type |     seq     | incarnation |
 +------+------+------+-------------+-------------+
 | body (ACK, PING-REQ, STATUS only) | count | count × 11-byte update |
 +-----------------------------------+-------+------------------------+
```

| Offset | Size | Field | Value |
|---|---|---|---|
| 0 | 2 | magic | `53 57` (`SW`) |
| 2 | 1 | version | 1 |
| 3 | 1 | type | see below |
| 4 | 4 | seq | matches a reply to its request |
| 8 | 4 | incarnation | the **sender's** current incarnation; 0 in `QUERY` |

| Type | Name | Body after the header | `count` at offset | Length |
|---|---|---|---|---|
| 1 | `PING` | none | 12 | 13 + 11 × count |
| 2 | `ACK` | target (6) | 18 | 19 + 11 × count |
| 3 | `PING-REQ` | target (6) | 18 | 19 + 11 × count |
| 4 | `JOIN` | none | 12 | 13 + 11 × count |
| 5 | `WELCOME` | none | 12 | 13 + 11 × count |
| 6 | `QUERY` | none | 12 | 13 + 11 × count |
| 7 | `STATUS` | total (2) | 14 | 15 + 11 × count |

A **target** is a member address: four bytes of IPv4 address, then two of port.

An **update** is 11 bytes:

| Offset | Size | Field | Value |
|---|---|---|---|
| 0 | 1 | state | 1 alive, 2 suspect, 3 failed, 4 left |
| 1 | 4 | IPv4 address | the member's |
| 5 | 2 | port | the member's |
| 7 | 4 | incarnation | |

So 127.0.0.1:7947, failed at incarnation 2, is `03 7f 00 00 01 1f 0b 00 00 00 02`.

`PING`, `ACK` and `PING-REQ` carry at most 8 updates. `WELCOME` and `STATUS` carry at most 100 each. `JOIN` and `QUERY` carry none when you send them.

### Framing

One datagram is one message; there is nothing to reassemble and nothing may follow the last update. A receiver **drops the whole datagram**, without replying and without using any part of it, if:

- it is shorter than 13 bytes,
- the magic, version or type is not one of those above,
- its length is not exactly what its type and `count` imply,
- `count` is more than 100,
- an update's state is not 1 to 4,
- an update's address, or the target, is not a valid member address.

### What every message tells you

A `PING`, `ACK`, `PING-REQ` or `JOIN` proves its sender is running. Treat it first as the update *alive, source address, header incarnation*, and then apply the updates it carries, in order. Then act on the message itself. This is how a member you have never heard of gets into your list. Because an `alive` update only wins with a higher incarnation, hearing from a member you hold as `suspect` does **not** by itself change the record.

`QUERY` and `STATUS` are not membership messages: they never add a member.

### Messages

#### JOIN and WELCOME

An agent with seeds sends `JOIN` to each of them when it starts, and again at the start of every protocol period, until it receives a `WELCOME` from any seed. Its own address among the seeds is skipped.

The receiver of a `JOIN` adds the sender and replies with `WELCOME`, echoing `seq`, holding **every record it has**, failed and left ones included, plus one update for itself (`alive`, its incarnation). More than 100 updates are split over several `WELCOME` datagrams with the same `seq`, each holding 100 except the last, which holds the rest. The order of the updates is free.

A `WELCOME` is accepted only from one of your seeds; its updates are applied like any others. From anyone else, ignore it entirely.

```text
C: 53 57 01 04  00 00 00 01  00 00 00 00  00                         JOIN, seq 1
S: 53 57 01 05  00 00 00 01  00 00 00 00  02                         WELCOME, seq 1, 2 updates
   01 7f 00 00 01 1f 0a 00 00 00 00                                  alive 127.0.0.1:7946 inc 0
   01 7f 00 00 01 1f 0b 00 00 00 00                                  alive 127.0.0.1:7947 inc 0
```

#### PING and ACK

A `PING` is answered at once with an `ACK` that has the same `seq`, and **your own address as the target**: the ack says "this member is alive". Every ping is answered, whoever sends it. The examples here and below show agents with nothing to gossip; in a running cluster the same messages usually carry updates.

```text
A: 53 57 01 01  00 00 00 07  00 00 00 00  00                         PING, seq 7
B: 53 57 01 02  00 00 00 07  00 00 00 00  7f 00 00 01 1f 0b  00      ACK, seq 7, target 127.0.0.1:7947
```

#### PING-REQ

"Ping the target for me." The receiver sends its own `PING` to the target, with a `seq` of its own choosing. When an `ACK` comes back with that `seq` and that target, it sends the requester an `ACK` carrying the **requester's** `seq` and the target. Nothing else is sent in reply: if the target is silent, so are you. You need not know the target beforehand. If the target is you, answer with an `ACK` straight away.

A relay forgets an unanswered request after one of its own protocol periods, and holds at most 256 of them; further requests are ignored until there is room.

```text
A → B: 53 57 01 03  00 00 00 08  00 00 00 00  7f 00 00 01 1f 0c  00   PING-REQ, seq 8, target :7948
B → C: 53 57 01 01  00 00 00 21  00 00 00 00  00                      PING, B's seq 33
C → B: 53 57 01 02  00 00 00 21  00 00 00 00  7f 00 00 01 1f 0c  00   ACK, seq 33, target :7948
B → A: 53 57 01 02  00 00 00 08  00 00 00 00  7f 00 00 01 1f 0c  00   ACK, A's seq 8, target :7948
```

#### QUERY and STATUS

A `QUERY` is answered with `STATUS` datagrams echoing `seq`. `total` is the number of records plus one for the agent itself, the same in each datagram; the updates are all of those, split 100 to a datagram with the rest in the last. The asker collects datagrams from that address with that `seq` until it has `total` different members. It does not retransmit: if they have not all arrived within its timeout, it fails.

```text
C: 53 57 01 06  00 00 00 2a  00 00 00 00  00                          QUERY, seq 42
S: 53 57 01 07  00 00 00 2a  00 00 00 00  00 02  02                   STATUS, total 2, 2 updates
   01 7f 00 00 01 1f 0a 00 00 00 00                                   alive 127.0.0.1:7946 inc 0
   02 7f 00 00 01 1f 0b 00 00 00 00                                   suspect 127.0.0.1:7947 inc 0
```

A `QUERY` with a non-zero `count` is valid; its updates are ignored.

`STATUS` sent to an agent, and `QUERY` answers from anyone but the agent asked, are ignored.

### The failure detector

The first protocol period begins one period after the agent starts. At the start of each:

1. **Judge the last probe.** If you sent one and no acknowledgement of it arrived, and you hold that member as `alive`, apply *suspect* at the record's incarnation.
2. **Choose the next target** from the members held as `alive` or `suspect`, as described below. With none, do nothing this period.
3. Send it a `PING` with a new `seq`.

If `--timeout-ms` passes with no acknowledgement, send a `PING-REQ` carrying the same `seq` and the target to `--indirect` members chosen at random among those held as `alive`, other than the target (all of them if there are fewer).

An acknowledgement of the current probe is an `ACK` whose `seq` is the probe's and whose target is the member probed. It may come from the target or from a relay. One that arrives in a later period no longer counts for that probe.

**Target selection** (section 4.3) is round-robin, not independent random choice. Keep an ordered list of the other members and walk it. A new member (or one that returns) is inserted at a random position. Members that are no longer `alive` or `suspect` are skipped. At the end of the list, shuffle it and start again. Every member is then probed within a bounded number of periods.

### Suspicion

When a record becomes `suspect`, or a `suspect` record is replaced by one with a higher incarnation, start a timer of

```text
suspect_mult × ⌈log2(n + 1)⌉ × period
```

where `n` is the number of members you hold as `alive` or `suspect`, yourself included, at that moment. With two members and the default multiplier that is 3 × 2 = 6 periods. If the record is still that suspicion when the timer ends, apply *failed* at its incarnation.

Other members run their own timers, and the `failed` update from whichever ends first spreads to all.

### Refuting

If an update says **you** are `suspect`, `failed` or `left`, with an incarnation equal to or above yours, set your incarnation to that number plus one and queue the update *alive, you, new incarnation* for dissemination. An incarnation already at its maximum (4294967295) stays there. Updates about you with a lower incarnation, and `alive` updates about you, are ignored. An agent that is leaving does not refute.

A member that restarts begins again at incarnation 0. The others still hold it as `failed` or `left`; they say so (next section), and it refutes its way back in.

### Dissemination

Whenever a record is created or replaced, by any route, **queue** that update, replacing any queued update about the same member. Your own refutation is queued too.

Each `PING`, `ACK` and `PING-REQ` you send takes updates from the queue:

- at most 8 in all,
- those **sent the fewest times** first (ties in any order),
- an update is removed once it has been put into `retransmit_mult × ⌈log2(n + 1)⌉` messages, with `n` as above, computed at the time of sending.

It does not matter whom the message is for.

**Tell the accused.** If the destination of a `PING`, `ACK` or `PING-REQ` is a member you hold as `suspect`, `failed` or `left`, put its record **first**, whether or not it is queued, and never twice. It is one of the 8 and does not count against the queue's limit.

`WELCOME` and `STATUS` are state transfers: they take nothing from the queue.

### Leaving

On Ctrl-C (SIGINT) or SIGTERM an agent sends a `PING` to **every** member it holds as `alive` or `suspect`, whose first update is *left, itself, its incarnation*, and exits without waiting for the acks.

### Forgetting

A `failed` or `left` record is deleted `--forget-ms` after it entered that state. Until then it stops stale news from reviving the member. `--max-members` limits the number of records, those included. When a new member does not fit, delete the `failed` or `left` record that has been in that state longest; if there is none, ignore the newcomer: no record, no event, and no `WELCOME` for its `JOIN`. Its pings are still acknowledged.

### Timing

| What | When |
|---|---|
| Protocol period | `--period-ms` |
| Direct probe timeout, then `PING-REQ` | `--timeout-ms` into the period |
| Suspicion | `suspect_mult × ⌈log2(n+1)⌉` periods |
| `JOIN` repeated | every period until welcomed |
| Relay memory | one period |
| Tombstones | `--forget-ms` |

UDP may lose, duplicate or reorder datagrams. Nothing is retransmitted except as described: the protocol is built to stand this.

### Example session

Three members on one machine: **A** `:7946`, **B** `:7947` (seed A), **C** `:7948` (seed A).

```text
B → A   JOIN                                           A prints: join 127.0.0.1:7947
A → B   WELCOME  [alive A 0, alive B 0]                B prints: join 127.0.0.1:7946
C → A   JOIN                                           A prints: join 127.0.0.1:7948
A → C   WELCOME  [alive A 0, alive B 0, alive C 0]     C prints: join of A and B
A → B   PING seq=1 [alive C 0]                         B prints: join 127.0.0.1:7948
B → A   ACK  seq=1 target=B

        C is killed

A → C   PING seq=2                                     no answer within timeout
A → B   PING-REQ seq=2 target=C
B → C   PING seq=9                                     no answer
        next period                                    A prints: suspect 127.0.0.1:7948
A → B   PING seq=3 [suspect C 0]                       B prints: suspect 127.0.0.1:7948
B → A   ACK  seq=3 target=B
        suspicion timer ends on A                      A prints: failed 127.0.0.1:7948
A → B   PING seq=5 [failed C 0]                        B prints: failed 127.0.0.1:7948
B → A   ACK  seq=5 target=B

        B presses Ctrl-C
B → A   PING [left B 0]                                A prints: left 127.0.0.1:7947
A → B   ACK                                            (B has gone)
```

### Annotated dumps

A `PING` from a member at incarnation 3 carrying one rumour:

```text
53 57        magic "SW"
01           version 1
01           type PING
00 00 00 0c  seq 12
00 00 00 03  sender's incarnation 3
01           count 1
02           update: suspect
7f 00 00 01  127.0.0.1
1f 0c        port 7948
00 00 00 00  incarnation 0
```

A `PING-REQ` with none:

```text
53 57        magic
01           version
03           type PING-REQ
00 00 00 08  seq 8
00 00 00 00  incarnation 0
7f 00 00 01  target 127.0.0.1
1f 0c        target port 7948
00           count 0
```

The `JOIN`, `WELCOME`, `ACK`, `QUERY` and `STATUS` bytes above decode the same way.

### Error and edge-case examples

| Received | Result |
|---|---|
| `53 57 01` (3 bytes) | dropped |
| `53 58 01 01 ...` (bad magic), version 2, type 0 or 8 | dropped |
| `53 57 01 01 00 00 00 01 00 00 00 00 00 ff` (one byte too many) | dropped |
| `PING` with `count` 1 and no update | dropped |
| an update with state 5, or port 0 | the whole datagram is dropped |
| `WELCOME` from an address that is not a seed | ignored |
| `ACK` with an unknown `seq` | only its sender and updates are used |
| `ACK` with the right `seq` and the wrong target | does not acknowledge the probe |
| `failed` about you at your incarnation | you refute |
| `PING` from a member you hold as `failed` at its incarnation | acked, with its `failed` record first; your record does not change |

A datagram is never split or joined by the network the way a TCP stream is, so there is no partial-read case. A truncated datagram fails the length check.

## Behavior

- **R1** `--help` lists `agent` and `members`; `--version` prints `murmur` and a version.
- **R2** Invalid usage or settings exit with status 2, with the reason on stderr.
- **R3** `agent` binds its address and logs `listening on IP:PORT` to stderr. If it cannot bind, it exits 1.
- **R4** A `PING` is answered with an `ACK` as above.
- **R5** Invalid datagrams are dropped and the agent carries on.
- **R6** A sender of `PING`, `ACK`, `PING-REQ` or `JOIN` becomes a member.
- **R7** `JOIN` is answered with the whole list.
- **R8** Membership changes are printed as [events](#events).
- **R9** `QUERY` is answered with `STATUS`.
- **R10** `members` prints the list as described.
- **R11** `members` exits 1 if the answer does not arrive in time.
- **R12** An agent with seeds sends `JOIN` until welcomed, and accepts `WELCOME` only from a seed.
- **R13** A target is pinged each period, round-robin, and an acknowledged member stays `alive`.
- **R14** An unanswered probe makes the member `suspect`; suspects are still probed.
- **R15** An expired suspicion makes the member `failed`.
- **R16** An unanswered direct ping leads to `PING-REQ`, and a relayed `ACK` counts.
- **R17** A `PING-REQ` is served.
- **R18** Updates are applied according to [which update wins](#which-update-wins).
- **R19** An agent refutes rumours about itself.
- **R20** Updates are piggybacked with the limits in [Dissemination](#dissemination).
- **R21** A suspect, failed or left member is told so first.
- **R22** On Ctrl-C the agent says it has left and exits 0; `left` is reported by others.
- **R23** `--max-members` and `--forget-ms` are enforced.
- **R24** Settings come from flags, environment, file and defaults in that order.

## Limits and timeouts

| Limit | Value |
|---|---|
| Updates in `PING`, `ACK`, `PING-REQ` | 8 |
| Updates in one `WELCOME` or `STATUS` | 100 |
| Largest datagram you send | 1115 bytes |
| Receive buffer | at least 2048 bytes |
| Member records | `--max-members` |
| Relayed requests remembered | 256 |

No input, however hostile, may make the agent panic, block, or grow its memory without bound.

## Errors and exit codes

| Status | Meaning |
|---|---|
| 0 | success, including an agent stopped by SIGINT or SIGTERM |
| 1 | a runtime failure: cannot bind, or no answer to `members` |
| 2 | invalid usage, configuration or environment value |

A datagram that cannot be sent (an unreachable address, say) is logged and otherwise ignored. On some systems a UDP socket reports an earlier "port unreachable" as an error from a later receive; that is not a reason to stop.

## Acceptance criteria

- Three agents on one machine agree on the list within a few periods.
- Killing one makes the others report `suspect` and then `failed`.
- Restarting it brings it back.
- Stopping one with Ctrl-C makes the others report `left`, not `failed`.
- A member that cannot be reached directly but can be reached through a third is never suspected.
- The harness passes: `cargo run -p draugr-harness -- 64 --bin <path>`.
