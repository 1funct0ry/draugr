# 48. BGP speaker: specification

## Scope

`marcher` is a BGP-4 speaker. It opens sessions with configured neighbours, learns IPv4 routes from them, chooses the best route to each destination, tells the neighbours about its choices, and prints every change.

It is a **control plane only**. It never touches the routing table of your machine and forwards no packets.

The base protocol is [RFC 4271](https://www.rfc-editor.org/rfc/rfc4271) (with its [errata](https://errata.rfc-editor.org/search/?rfc_number=4271)), updated by:

| Document | What it changes here |
|---|---|
| [RFC 5492](https://www.rfc-editor.org/rfc/rfc5492) | Capabilities in the `OPEN` message |
| [RFC 6793](https://www.rfc-editor.org/rfc/rfc6793) | Four-octet AS numbers |
| [RFC 7606](https://www.rfc-editor.org/rfc/rfc7606) | Most bad `UPDATE` messages no longer end the session |
| [RFC 8212](https://www.rfc-editor.org/rfc/rfc8212) | No routes in or out of an external session without a policy |
| [RFC 6286](https://www.rfc-editor.org/rfc/rfc6286) | What a valid BGP Identifier is |
| [RFC 6608](https://www.rfc-editor.org/rfc/rfc6608) | Subcodes for state machine errors |
| [RFC 4486](https://www.rfc-editor.org/rfc/rfc4486), [RFC 9003](https://www.rfc-editor.org/rfc/rfc9003) | Subcodes for `Cease`, and a message saying why |
| [RFC 7607](https://www.rfc-editor.org/rfc/rfc7607) | AS number 0 is never valid |
| [RFC 9774](https://www.rfc-editor.org/rfc/rfc9774) | `AS_SET` is deprecated |
| [RFC 4724](https://www.rfc-editor.org/rfc/rfc4724) | The End-of-RIB marker (only the marker) |

**Left out:** IPv6 and every other address family (RFC 4760), peers without four-octet AS numbers (RFC 6793's compatibility rules), route refresh, graceful restart, add-path, route reflection, confederations, aggregation, extended messages (RFC 8654), extended optional parameters (RFC 9072), TCP authentication, route flap and peer oscillation damping, the minimum advertisement interval, and resolving next hops against a real routing table. Communities are not interpreted; they pass through like any other attribute the speaker does not know.

**Run it only against your own machine, or routers you are authorized to configure.** A speaker that announces routes to a real router can redirect other people's traffic.

Words used below:

- **AS** (autonomous system): a network under one administration, named by a number.
- **Prefix**: a block of addresses, written `203.0.113.0/24`: the first 24 bits are fixed.
- **eBGP** / **iBGP**: a session with a neighbour in another AS (external), or in your own (internal).
- **Peer**: a neighbour you have configured.

## Command line

```text
marcher run --config <FILE> [--asn <N>] [--router-id <IP>] [--host <IP>] [--port <PORT>]
            [--hold-time <SECS>] [--connect-retry <SECS>] [--open-timeout <SECS>]
            [--shutdown-message <TEXT>]
marcher check --config <FILE> [any flag of run]
marcher --help | --version
```

### `marcher run`

| Flag | Meaning | Environment variable | Default | Allowed |
|---|---|---|---|---|
| `--config` | The TOML file | `MARCHER_CONFIG` | required | a path |
| `--asn` | Your AS number | `MARCHER_ASN` | required | 1 to 4294967295, not 23456 |
| `--router-id` | Your BGP Identifier | `MARCHER_ROUTER_ID` | required | an IPv4 address, not `0.0.0.0` |
| `--host` | Address to listen on | `MARCHER_HOST` | `127.0.0.1` | an IPv4 address |
| `--port` | Port to listen on | `MARCHER_PORT` | `1179` | 0 to 65535; 0 lets the system choose |
| `--hold-time` | Hold time you propose, seconds | `MARCHER_HOLD_TIME` | `90` | 0, or 3 to 65535 |
| `--connect-retry` | Seconds between attempts to connect | `MARCHER_CONNECT_RETRY` | `5` | 1 to 3600 |
| `--open-timeout` | Seconds to wait for a peer's `OPEN` | `MARCHER_OPEN_TIMEOUT` | `240` | 1 to 3600 |
| `--shutdown-message` | Text sent to peers when you stop | `MARCHER_SHUTDOWN_MESSAGE` | none | 1 to 128 bytes of UTF-8 |

"Required" means it must come from a flag, the variable or the file.

BGP's registered port is 179, which needs special rights on many systems. `marcher` listens on 1179 by default.

### `marcher check`

Takes the same flags and environment variables as `run`, reads and validates the configuration exactly as `run` would, opens no socket, prints one line to standard output and exits 0:

```text
configuration ok: 2 peers, 1 network
```

Say `1 peer`, `0 peers`, `1 network`, `2 networks`.

### Standard input

`run` reads commands from standard input, one per line, ended by `LF` (a `CR` before it is ignored).

| Command | Effect |
|---|---|
| `announce <prefix>` | Start originating the prefix |
| `withdraw <prefix>` | Stop originating it |
| `show routes` | Print the best route to every prefix, then a line `end` |
| `show peers` | Print each peer's state, then a line `end` |

An unknown command, a bad prefix, a line over 200 bytes, `announce` of a prefix already originated and `withdraw` of one that is not are reported on standard error and otherwise ignored. When standard input ends, `marcher` keeps running.

### Standard output

One line per event, each flushed at once. Logs and errors go to standard error. `RUST_LOG` controls logging; without it, the level is `info`.

| Line | When |
|---|---|
| `peer <name> up` | The session reaches Established |
| `peer <name> down` | An established session ends |
| `best <prefix> via <next-hop> from <name> path <path> origin <origin> med <med> pref <pref>` | The best route to a prefix is new or different |
| `gone <prefix>` | There is no longer any usable route to a prefix |
| `peer <name> <state>` | Answer to `show peers`, one per peer in configuration order |

- `<path>` is the AS numbers of the route's `AS_PATH`, left to right, joined by commas, or `-` if it is empty.
- `<origin>` is `igp`, `egp` or `incomplete`.
- `<med>` is the `MULTI_EXIT_DISC` value, or `-` if the route has none.
- `<pref>` is the route's degree of preference (see [Choosing the best route](#choosing-the-best-route)).
- A route you originate has `via self`, `from local`, `path -`, `origin igp`, `med -`, `pref 100`.
- `<state>` is `idle`, `connect`, `active`, `opensent`, `openconfirm` or `established`.

```text
peer alpha up
best 203.0.113.0/24 via 192.0.2.1 from alpha path 65001 origin igp med - pref 100
peer alpha down
gone 203.0.113.0/24
```

## Configuration

```toml
# marcher.toml
[speaker]
asn = 65000
router_id = "10.0.0.1"
host = "127.0.0.1"
port = 1179
hold_time = 90
connect_retry = 5
open_timeout = 240
# shutdown_message = "maintenance until 02:00"

[[peer]]
name = "alpha"
asn = 65001
address = "127.0.0.1"
port = 1180
passive = false
import = ["0.0.0.0/0"]
export = ["203.0.113.0/24"]
local_pref = 100
max_prefixes = 10000

[[network]]
prefix = "203.0.113.0/24"
```

### `[speaker]`

The keys are the settings of the table above, with `_` for `-`. For each, the first of these that is present wins: **flag, environment variable, configuration file, default**.

### `[[peer]]`, up to 64 of them

| Key | Meaning | Default |
|---|---|---|
| `name` | Name used in output; 1 to 32 of `A-Z a-z 0-9 - _`, unique, not `local` | required |
| `asn` | The peer's AS number, 1 to 4294967295, not 23456 | required |
| `address` | The peer's IPv4 address | required |
| `port` | The port to connect to | `179` |
| `passive` | `true`: never connect, only accept | `false` |
| `import` | Prefixes accepted from this peer | see below |
| `export` | Prefixes advertised to this peer | see below |
| `local_pref` | Preference of routes from an eBGP peer | `100` |
| `max_prefixes` | Most prefixes this peer may have announced at once, 1 to 1000000 | `10000` |

No two peers may have both the same `address` and the same `asn`. A peer with your own `asn` is an iBGP peer.

`import` and `export` are **prefix lists**. A route is permitted if its prefix lies inside one of the listed ones: it is at least as long, and its first bits are theirs. So `["10.0.0.0/8"]` permits `10.0.0.0/8` and `10.1.2.0/24` but not `8.0.0.0/6`, and `["0.0.0.0/0"]` permits everything. An empty list permits nothing. When the key is absent, an eBGP peer's list is **empty** (RFC 8212) and an iBGP peer's permits everything.

### `[[network]]`, up to 10000 of them

`prefix` is a prefix you originate from the start. A prefix, here and in `import`, `export` and commands, is `a.b.c.d/len` with `len` 0 to 32 and **no bit set beyond the length**: `10.1.2.3/8` is an error.

All tables and keys except those marked required are optional. An unknown table or key, a value of the wrong type or outside its range, a duplicate peer name or network, and a file that cannot be read are errors.

## Protocol

### Overview

Two BGP speakers that are configured as neighbours hold one TCP connection between them. Either may open it. Each side, as soon as the connection is up, sends an `OPEN` message describing itself. Each side that accepts the other's `OPEN` answers with a `KEEPALIVE`. When a speaker receives that `KEEPALIVE`, the session is **Established**: now each sends `UPDATE` messages announcing and withdrawing routes, once for everything it has, then only for changes. `KEEPALIVE` messages show that a quiet peer is still alive. Any side ends the session by sending a `NOTIFICATION` and closing; all routes learned over it are then forgotten.

The transport is TCP, port 179 (here 1179 by default).

### Message format

All integers are unsigned and big-endian. Every message starts with a 19-octet header:

```text
 0                   1                   2                   3
 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1
+---------------------------------------------------------------+
|                                                               |
|                      Marker (16 octets)                       |
|                                                               |
|                                                               |
+-------------------------------+---------------+---------------+
|            Length             |     Type      |  body...
+-------------------------------+---------------+
```

| Offset | Size | Field | Value |
|---|---|---|---|
| 0 | 16 | Marker | every octet `ff` |
| 16 | 2 | Length | of the whole message, header included: 19 to 4096 |
| 18 | 1 | Type | 1 `OPEN`, 2 `UPDATE`, 3 `NOTIFICATION`, 4 `KEEPALIVE` |

### Framing

`Length` alone says where a message ends and the next begins. Messages follow one another with nothing between them. TCP may deliver part of a message, or several at once.

Check the header **as soon as its 19 octets have arrived**, without waiting for the body, in this order:

| Check | Notification (code/subcode) | Data |
|---|---|---|
| Marker is 16 octets of `ff` | 1/1 Connection Not Synchronized | none |
| Length is 19 to 4096 | 1/2 Bad Message Length | the 2 length octets |
| Type is 1 to 4 | 1/3 Bad Message Type | the type octet |
| `OPEN` at least 29, `UPDATE` at least 23, `NOTIFICATION` at least 21, `KEEPALIVE` exactly 19 | 1/2 | the 2 length octets |

A connection that closes in the middle of a message is simply closed.

### `OPEN`

| Offset | Size | Field | Meaning |
|---|---|---|---|
| 19 | 1 | Version | 4 |
| 20 | 2 | My AS | the sender's AS, or 23456 (`AS_TRANS`) if it does not fit in 2 octets |
| 22 | 2 | Hold Time | proposed, seconds |
| 24 | 4 | BGP Identifier | names the speaker; written like an IPv4 address |
| 28 | 1 | Opt Parm Len | octets of optional parameters that follow |
| 29 | n | Optional Parameters | each: type (1), length (1), value |

Parameter type 2 is **Capabilities**. Its value is a list of capabilities, each: code (1), length (1), value. There may be several type 2 parameters, and several capabilities in each.

The one capability `marcher` needs is **code 65, four-octet AS numbers**, length 4: the sender's AS number.

**What `marcher` sends** is always exactly 37 octets: its hold time, its identifier, and one Capabilities parameter holding only capability 65. For AS 65000, hold time 90, identifier 10.0.0.1:

```text
ff ff ff ff ff ff ff ff ff ff ff ff ff ff ff ff    marker
00 25                                              length 37
01                                                 OPEN
04                                                 version 4
fd e8                                              My AS 65000
00 5a                                              hold time 90
0a 00 00 01                                        identifier 10.0.0.1
08                                                 8 octets of parameters
02 06                                              parameter 2 (capabilities), 6 octets
41 04 00 00 fd e8                                  capability 65, 4 octets: AS 65000
```

**Checking a received `OPEN`.** Apply these in order; the first failure ends the session.

| Problem | Code/subcode | Data |
|---|---|---|
| Version is not 4 (look no further into the message) | 2/1 Unsupported Version Number | `00 04` |
| Opt Parm Len does not equal Length − 29, a parameter or capability runs past its container, or capability 65 is not 4 octets long | 2/0 | none |
| A parameter type other than 2 | 2/4 Unsupported Optional Parameter | none |
| No capability 65 | 2/7 Unsupported Capability | the capability you require: `41 04` and **your own** AS in 4 octets |
| The peer's AS is not the configured one (or is 0) | 2/2 Bad Peer AS | none |
| Identifier is `0.0.0.0`, or the peer is iBGP and its identifier equals yours | 2/3 Bad BGP Identifier | none |
| Hold time is 1 or 2 | 2/6 Unacceptable Hold Time | none |

The peer's AS number is the one in **capability 65**; ignore "My AS". Unknown capabilities are ignored.

The **hold time of the session** is the smaller of the two proposals. Zero means no hold timer and no keepalives.

### `KEEPALIVE`

A header alone, 19 octets:

```text
ff ff ff ff ff ff ff ff ff ff ff ff ff ff ff ff 00 13 04
```

### `NOTIFICATION`

| Offset | Size | Field |
|---|---|---|
| 19 | 1 | Error code |
| 20 | 1 | Error subcode (0 if none applies) |
| 21 | n | Data |

| Code | Meaning | Subcodes used here |
|---|---|---|
| 1 | Message Header Error | 1, 2, 3 (above) |
| 2 | OPEN Message Error | 0, 1, 2, 3, 4, 6, 7 (above) |
| 3 | UPDATE Message Error | 1 Malformed Attribute List, 2 Unrecognized Well-known Attribute, 10 Invalid Network Field |
| 4 | Hold Timer Expired | 0 |
| 5 | Finite State Machine Error | 1 unexpected message in OpenSent, 2 in OpenConfirm, 3 in Established; data is the type octet of that message |
| 6 | Cease | 1 Maximum Number of Prefixes Reached, 2 Administrative Shutdown, 5 Connection Rejected, 7 Connection Collision Resolution, 8 Out of Resources |

After sending a `NOTIFICATION`, close the connection. After receiving one, log it and close; never answer it. Do not treat a `NOTIFICATION` you cannot make sense of as an error.

So that the `NOTIFICATION` is not lost, close gently: send it, shut down your sending side, then read and discard what the peer sends for at most a second before closing. Closing with unread data can reset the connection and destroy your last message.

A `Cease` with subcode 2 may carry a **shutdown communication**: one length octet, then that many octets of UTF-8. `marcher` sends it when `shutdown_message` is set, and sends no data otherwise. When it receives one, it logs it, with control characters escaped; invalid UTF-8 is reported as invalid and not shown.

```text
ff ff ff ff ff ff ff ff ff ff ff ff ff ff ff ff    marker
00 1a                                              length 26
03                                                 NOTIFICATION
06 02                                              Cease, Administrative Shutdown
04 62 79 65 21                                     4 octets: "bye!"
```

### `UPDATE`

```text
+--------------------------------------+
| Withdrawn Routes Length   (2)        |
| Withdrawn Routes          (variable) |
| Total Path Attribute Length (2)      |
| Path Attributes           (variable) |
| NLRI                      (the rest) |
+--------------------------------------+
```

**Withdrawn Routes** and **NLRI** (Network Layer Reachability Information, the announced prefixes) are lists of prefixes, each a length in bits (1 octet) followed by just enough octets to hold that many bits: `(length + 7) / 8` of them.

| Prefix | Encoded |
|---|---|
| `0.0.0.0/0` | `00` |
| `10.0.0.0/8` | `08 0a` |
| `172.16.0.0/12` | `0c ac 10` |
| `203.0.113.0/24` | `18 cb 00 71` |
| `198.51.100.128/25` | `19 c6 33 64 80` |

Bits of the last octet beyond the length mean nothing: clear them, so that `0c ac 1f` is also `172.16.0.0/12`.

The NLRI has no length field. It is whatever remains: `Length − 23 − withdrawn length − attribute length` octets. All the path attributes apply to all the NLRI prefixes. An `UPDATE` may withdraw, announce, or both; withdraw first, so a prefix in both ends up announced.

#### Path attributes

Each is: flags (1), type code (1), length (1 octet, or 2 if the Extended Length flag is set), value.

| Flag bit | Name | Meaning |
|---|---|---|
| `80` | Optional | 0: well-known, every speaker must understand it |
| `40` | Transitive | pass it on; always 1 for well-known |
| `20` | Partial | some speaker on the way did not understand it |
| `10` | Extended Length | the length is 2 octets |
| `0f` | unused | send as 0, ignore on receipt |

| Code | Attribute | Flags | Value |
|---|---|---|---|
| 1 | `ORIGIN` | `40` | 1 octet: 0 IGP, 1 EGP, 2 INCOMPLETE |
| 2 | `AS_PATH` | `40` | segments, or empty. Each segment: type (1, **2 = AS_SEQUENCE**), count of AS numbers (1), then each AS in 4 octets |
| 3 | `NEXT_HOP` | `40` | 4 octets: the address to send packets to |
| 4 | `MULTI_EXIT_DISC` (MED) | `80` | 4 octets; lower is preferred |
| 5 | `LOCAL_PREF` | `40` | 4 octets; higher is preferred; iBGP only |
| 6 | `ATOMIC_AGGREGATE` | `40` | empty |
| 7 | `AGGREGATOR` | `c0` | AS (4), identifier (4) |

The Optional and Transitive bits of these seven must be exactly as shown; the Partial and unused bits are not checked. `ORIGIN`, `AS_PATH` and `NEXT_HOP` are **mandatory** in an `UPDATE` that has NLRI.

A complete `UPDATE` from AS 65001 announcing `203.0.113.0/24` and `198.51.100.0/24`:

```text
ff ff ff ff ff ff ff ff ff ff ff ff ff ff ff ff    marker
00 33                                              length 51
02                                                 UPDATE
00 00                                              no withdrawn routes
00 14                                              20 octets of attributes
40 01 01 00                                        ORIGIN: IGP
40 02 06 02 01 00 00 fd e9                         AS_PATH: a sequence of 1: 65001
40 03 04 c0 00 02 01                               NEXT_HOP: 192.0.2.1
18 cb 00 71                                        NLRI: 203.0.113.0/24
18 c6 33 64                                        NLRI: 198.51.100.0/24
```

And one withdrawing the first of them:

```text
ff ff ff ff ff ff ff ff ff ff ff ff ff ff ff ff    marker
00 1b                                              length 27
02                                                 UPDATE
00 04                                              4 octets of withdrawn routes
18 cb 00 71                                        203.0.113.0/24
00 00                                              no attributes
```

An `UPDATE` with nothing in it is the **End-of-RIB marker** (RFC 4724): "that was everything I had". It is valid and changes nothing.

```text
ff ff ff ff ff ff ff ff ff ff ff ff ff ff ff ff 00 17 02 00 00 00 00
```

#### Errors in an `UPDATE`

RFC 4271 ends the session for any bad `UPDATE`, which makes one bad route take down thousands of good ones. RFC 7606 replaces most of that with milder actions:

- **Session reset:** send the `NOTIFICATION` and close.
- **Treat-as-withdraw:** keep the session, and handle every prefix in this `UPDATE`, NLRI and withdrawn alike, as withdrawn.
- **Attribute discard:** ignore that one attribute and carry on as if it had not been sent.

Log each, saying which peer and why. When a message has several errors, the strongest action applies (reset, then withdraw, then discard).

| Problem | Action |
|---|---|
| Withdrawn length + attribute length + 23 is more than the message length | reset, 3/1 |
| A prefix in Withdrawn or NLRI longer than 32 bits, or running past its field | reset, 3/10 |
| A well-known attribute (Optional bit 0) of an unknown code | reset, 3/2; data is the whole attribute |
| Fewer octets left in the attributes than a header needs, or an attribute running past the attribute length | withdraw; the NLRI still starts where the attribute length says |
| Attribute 1 to 7 with wrong Optional or Transitive bits | withdraw (6 and 7: discard) |
| A mandatory attribute missing from an `UPDATE` with NLRI | withdraw |
| `ORIGIN` not 1 octet, or above 2 | withdraw |
| `AS_PATH`: a segment type other than 2 (`AS_SET`, type 1, included), an empty segment, a segment running past the attribute, or one octet left over | withdraw |
| `AS_PATH` containing AS 0 | withdraw |
| eBGP: `AS_PATH` empty, or not beginning with the peer's AS | withdraw |
| `NEXT_HOP` or MED not 4 octets | withdraw |
| `LOCAL_PREF` from an eBGP peer, whatever it holds | discard |
| `LOCAL_PREF` from an iBGP peer not 4 octets | withdraw |
| `ATOMIC_AGGREGATE` not 0 octets, or `AGGREGATOR` not 8 | discard |
| Codes 17 (`AS4_PATH`) and 18 (`AS4_AGGREGATOR`) | discard |
| The same code twice | ignore all but the first |

One exception (RFC 7606 section 5.2): if the `UPDATE` has attributes but **no NLRI**, and an error calls for treat-as-withdraw, `marcher` cannot be sure it found the routes, so it resets with 3/1.

`LOCAL_PREF` missing from an iBGP `UPDATE` counts as 100 *(our choice)*.

An `UPDATE` that is correct but describes a route you cannot use is **not** an error; see the next section.

### Routes

`marcher` remembers, for each peer, every prefix the peer has announced and not withdrawn, with its attributes (the **Adj-RIB-In**). A new announcement of a prefix replaces that peer's old one. All of it is forgotten when the session ends.

A stored route is **usable** unless:

- the peer's `import` list does not permit the prefix;
- its `AS_PATH` contains **your** AS number (a loop);
- its `NEXT_HOP` is `0.0.0.0`, a multicast or reserved address (first octet 224 or more), or your own address on that connection. A loopback address (`127.0.0.0/8`) is exempt from the last rule, so that two speakers on one machine can exchange routes *(our choice)*;
- the prefix itself is multicast (inside `224.0.0.0/4`).

An unusable route is still stored and counted, and still replaces that peer's previous route to the prefix.

If a peer has more stored prefixes than its `max_prefixes`, send `Cease` 6/1 with data `00 01 01` (IPv4, unicast) followed by the limit in 4 octets, and close. The prefixes of that `UPDATE` are never chosen.

### Choosing the best route

For each prefix, gather the usable routes of all peers. A route you originate beats every learned one. Otherwise keep removing candidates until one is left, in this order (RFC 4271 section 9.1):

1. Keep only the highest **preference**: for an iBGP route its `LOCAL_PREF`, for an eBGP route the peer's `local_pref`.
2. Keep only the shortest `AS_PATH`.
3. Keep only the lowest `ORIGIN`.
4. **MED:** remove every route for which another route still in the running, from the **same neighbouring AS**, has a lower MED. A missing MED counts as 0. The neighbouring AS is the first AS of the path (your own if the path is empty). Routes from different neighbouring ASes are never compared by MED.
5. If any candidate is from an eBGP peer, remove the iBGP ones.
6. (RFC 4271 compares the interior cost to the next hop here; `marcher` has none.)
7. Keep only the lowest peer BGP Identifier.
8. Keep the lowest peer address, then the lowest peer AS *(the second is our choice, for several peers on one address)*.

The result must not depend on the order in which routes arrived.

### Advertising routes

After any change, work out for each established peer what it **should** have for each prefix, and send the difference from what you last sent it (its **Adj-RIB-Out**).

A peer should have the best route to a prefix, except that it gets nothing if:

- its `export` list does not permit the prefix;
- the best route was learned from that same peer *(our choice)*;
- the best route was learned from an iBGP peer and this peer is iBGP too.

If the peer has an advertisement and should now have nothing, send a withdrawal. If what it should have differs, octet for octet, from what was sent, send the new one. Otherwise send nothing.

Attributes are built like this, **in ascending order of type code**:

| Attribute | To an eBGP peer | To an iBGP peer |
|---|---|---|
| `ORIGIN` | as received; IGP if originated | the same |
| `AS_PATH` | your AS put in front of the first segment (a new segment if the path is empty or the segment holds 255) | unchanged; empty if originated |
| `NEXT_HOP` | your address on this connection | unchanged; your address if originated |
| `MULTI_EXIT_DISC` | **not sent** | as received |
| `LOCAL_PREF` | **not sent** | the route's preference (100 if originated) |
| `ATOMIC_AGGREGATE`, `AGGREGATOR` | as received | the same |
| Unknown, optional and transitive | passed on, with the Partial bit set | the same |
| Unknown, optional, not transitive | not sent | not sent |

Send flags exactly as the attribute table shows, with Extended Length only when the value is over 255 octets, and the unused bits zero. If a route does not fit in 4096 octets, do not send it, withdraw any earlier version, and log it.

Each `UPDATE` sent carries **exactly one prefix**, announced or withdrawn *(our choice)*. When one event changes several prefixes, send them, and print their lines, in ascending order of address and then length. One received `UPDATE` is one event.

When a session is established, send everything the peer should have, then **always** the End-of-RIB marker.

### States

One state per peer:

| State | Meaning |
|---|---|
| `idle` | A session ended or was refused; waiting `connect_retry` before connecting again |
| `connect` | A TCP connection attempt of yours is in progress |
| `active` | No connection; waiting for the peer (passive, or your last attempt failed) |
| `opensent` | `OPEN` sent, waiting for the peer's |
| `openconfirm` | `OPEN` accepted and `KEEPALIVE` sent, waiting for the peer's |
| `established` | Exchanging routes |

```text
             connect fails
   connect ----------------> active
      |                        |
      | TCP up: send OPEN      | peer connects: send OPEN
      v                        v
   opensent <------------------+
      | good OPEN: send KEEPALIVE
      v
   openconfirm
      | KEEPALIVE
      v
   established

   any error, NOTIFICATION or lost connection -> idle
```

| State | `OPEN` | `KEEPALIVE` | `UPDATE` | `NOTIFICATION` |
|---|---|---|---|---|
| `opensent` | check it | 5/1 | 5/1 | close |
| `openconfirm` | 5/2 | to `established` | 5/2 | close |
| `established` | 5/3 | restart hold timer | process, restart hold timer | close |

An incoming connection whose `OPEN` has not arrived belongs to no peer yet, and changes no peer's state.

A passive peer is never connected to: after a session with one ends, it is `active`. A peer that connects to you is welcome even while you are `idle`; `idle` only delays your own attempts *(our choice; RFC 4271 refuses connections there)*.

### Incoming connections

1. If no peer has the connection's source address, send `Cease` 6/5 and close, without an `OPEN`.
2. A connection is **unidentified** until the peer's `OPEN` says which AS it is. Hold at most as many unidentified incoming connections from one address as there are peers with that address; close further ones with `Cease` 6/8, without an `OPEN`.
3. Otherwise send your `OPEN` at once. When the peer's arrives, the peer is the one with that source address and that AS. If there is none, that is 2/2 Bad Peer AS.

### Connection collision

Both sides may connect at once, leaving two connections to one peer. Only one may survive (RFC 4271 section 6.8). Decide when a valid `OPEN` arrives on a connection:

- If another connection to this peer is **established**, close the new one with `Cease` 6/7.
- If another connection to this peer is in **openconfirm**, compare the two BGP Identifiers as 32-bit numbers. Keep the connection that **was opened by the speaker with the higher identifier** and close the other with `Cease` 6/7. If the identifiers are equal (RFC 6286), the higher AS number plays that role.
- Another connection still in `opensent` is left alone until its `OPEN` arrives.

While a peer has a connection established or in handshake, make no new attempt to connect to it.

One race remains, and it is part of the protocol. One side can reach established on a connection while the other, still in `openconfirm` on it, decides to close it for the second one. Each then closes a different connection, and both are lost. The side that was established prints `up` then `down`, and the peers meet at the next attempt, `connect_retry` seconds later.

### Timing

- **Open timeout.** If the peer's `OPEN` has not fully arrived `open_timeout` seconds after you sent yours, send 4/0 and close.
- **Hold timer.** Once the `OPEN` is accepted, if no complete `KEEPALIVE` or `UPDATE` arrives for the session's hold time, send 4/0 and close. Part of a message does not restart it.
- **Keepalives.** Send one every third of the hold time (rounded down to whole seconds, so 1 s for a hold time of 3 to 5). Sending an `UPDATE` may also restart this interval.
- **Retry.** After a failed or lost session, wait `connect_retry` seconds before connecting again. A connection attempt itself is abandoned after `connect_retry` seconds. The first attempt is made at start-up without waiting.
- **Writes.** If the peer accepts no data for the session's hold time (240 s when there is none), or 65536 messages are waiting to be sent to it, drop the connection. A peer that stops reading must not delay the others.

RFC 4271 section 10 suggests adding random jitter to timers. It is optional here.

### Example session

`C` is a peer, AS 65001, connecting to `marcher`, AS 65000, which originates `198.51.100.0/24` and exports it to this peer. `marcher`'s identifier is 10.0.0.1, the peer's 10.0.0.2. `M` stands for the 16 marker octets.

```text
S: M 00 25 01 04 fd e8 00 5a 0a 00 00 01 08 02 06 41 04 00 00 fd e8      OPEN
C: M 00 25 01 04 fd e9 00 5a 0a 00 00 02 08 02 06 41 04 00 00 fd e9      OPEN
S: M 00 13 04                                                            KEEPALIVE
C: M 00 13 04                                                            KEEPALIVE; established
S: M 00 2f 02 00 00 00 14 40 01 01 00 40 02 06 02 01 00 00 fd e8
     40 03 04 7f 00 00 01 18 c6 33 64                                    UPDATE 198.51.100.0/24
S: M 00 17 02 00 00 00 00                                                End-of-RIB
C: M 00 2f 02 00 00 00 14 40 01 01 00 40 02 06 02 01 00 00 fd e9
     40 03 04 c0 00 02 01 18 cb 00 71                                    UPDATE 203.0.113.0/24
C: M 00 13 04                                                            KEEPALIVE
S: M 00 13 04                                                            KEEPALIVE (30 s later)
S: M 00 15 03 06 02                                                      Cease: stopping
(both close)
```

`marcher` prints:

```text
best 198.51.100.0/24 via self from local path - origin igp med - pref 100
peer alpha up
best 203.0.113.0/24 via 192.0.2.1 from alpha path 65001 origin igp med - pref 100
```

### Error and edge-case examples

| Peer sends | `marcher` answers (after the marker) |
|---|---|
| A marker with one octet not `ff` | `00 15 03 01 01`, close |
| Header with length 18 | `00 17 03 01 02 00 12`, close |
| Header with length 4097 | `00 17 03 01 02 10 01`, close |
| Header with type 5 | `00 16 03 01 03 05`, close |
| `OPEN` with version 3 | `00 17 03 02 01 00 04`, close |
| `OPEN` without capability 65, to AS 65000 | `00 1b 03 02 07 41 04 00 00 fd e8`, close |
| `KEEPALIVE` instead of `OPEN` | `00 16 03 05 01 04`, close |
| Nothing, for the hold time | `00 15 03 04 00`, close |
| `UPDATE` with `ORIGIN` value 3 | nothing; its routes are withdrawn |
| `UPDATE` with an NLRI length of 33 | `00 15 03 03 0a`, close |

**Delivery.** An `OPEN` sent in three pieces (part of the marker, up to the middle of the body, the rest) is handled exactly as if it had arrived at once. An `OPEN` and a `KEEPALIVE` written in one TCP segment are two messages, handled in order: `marcher` answers with its `KEEPALIVE` and the session is established.

## Behavior

**Starting and connecting**

- **R1** `run` listens on `host:port` and logs `listening on <address>` once it can accept.
- **R2** A connection from an address no peer has is refused with 6/5; too many unidentified ones with 6/8.
- **R3** On every accepted connection, `marcher` sends exactly the 37-octet `OPEN` above, at once.
- **R4** Headers are checked as in [Framing](#framing), from the first 19 octets.
- **R5** A received `OPEN` is checked as in [`OPEN`](#open), with the listed codes and data, and a good one is answered with a `KEEPALIVE`.
- **R6** Messages split over several reads, or several in one, are handled the same.
- **R7** The peer's `KEEPALIVE` establishes the session: `peer <name> up`, then the advertisements and the End-of-RIB marker.
- **R8** Unexpected messages get the state machine errors of [States](#states).
- **R9** A `NOTIFICATION` or a lost connection ends the session, prints `peer <name> down` if it was established, and leaves `marcher` ready for a new one.
- **R10** Keepalives, the hold timer and the open timeout work as in [Timing](#timing).
- **R11** On Ctrl-C or SIGTERM, every connection on which an `OPEN` was sent gets 6/2, with the shutdown communication if set; then `marcher` exits 0.
- **R12** A peer that is not passive is connected to at start-up, and again after failures.
- **R13** Collisions are resolved as in [Connection collision](#connection-collision).

**Routes**

- **R14** `UPDATE` messages are parsed as in [`UPDATE`](#update); changes of best route are printed; withdrawals and the end of a session remove routes.
- **R15** Errors that reset the session use the listed codes.
- **R16** Errors that are treat-as-withdraw or attribute discard keep the session.
- **R17** Unusable routes (import policy, loop, next hop, multicast) are not chosen, and `max_prefixes` is enforced.
- **R18** Originated prefixes are advertised to established peers whose `export` permits them, with the attributes of [Advertising routes](#advertising-routes).
- **R19** Learned routes are passed to other peers, with attributes changed as listed, and withdrawn when they are lost.
- **R20** Among several routes, the best is chosen as in [Choosing the best route](#choosing-the-best-route).
- **R21** iBGP peers are handled as described: preference, attributes and no onward advertisement to iBGP.

**Operating**

- **R22** The commands of [Standard input](#standard-input) work.
- **R23** Settings follow flag, environment, file, default; bad configuration is rejected before anything is opened.

## Limits and timeouts

| Limit | Value |
|---|---|
| Message | 4096 octets |
| Peers | 64 |
| Originated prefixes | 10000 |
| Prefixes stored per peer | `max_prefixes`, default 10000 |
| Unidentified incoming connections per address | number of peers at that address |
| Messages waiting to be sent, per connection | 65536 |
| Command line on standard input | 200 bytes |
| Waiting for `OPEN` | `open_timeout`, default 240 s |

## Errors and exit codes

| Status | Meaning | Examples |
|---|---|---|
| 0 | Success | stopped by Ctrl-C or SIGTERM; `check` passed |
| 1 | The system refused | cannot bind the listening port |
| 2 | Something is wrong with what you gave the program | unknown flag, value out of range, missing or bad configuration |

Error messages go to standard error, say what was being attempted and with which file or address, and never include a Rust panic. Nothing a peer sends may end the program.

## Acceptance criteria

- `cargo run -p draugr-harness -- 48 --bin <path to marcher>` passes every stage.
- A session with [BIRD](https://bird.network.cz/) or [FRRouting](https://frrouting.org/) reaches Established and routes pass both ways.
- Unit tests cover message parsing, attribute errors, prefix lists and best-route choice, without sockets.
- Integration tests run the speaker on a port chosen by the system.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
- No `unwrap`, `expect` or panic is reachable from input or I/O.
