# 31. DNS resolver and server: specification

## Scope

You build one program, `signpost`, that speaks the **Domain Name System** (DNS) from three sides:

- an **authoritative server** that answers for zones it loads from files,
- a **recursive resolver** that finds other names by asking servers from the root downwards, and remembers what it learned,
- a **client** that asks one question and prints the reply, like a small `dig`.

DNS is defined by [RFC 1034](https://www.rfc-editor.org/rfc/rfc1034) (ideas) and [RFC 1035](https://www.rfc-editor.org/rfc/rfc1035) (wire format). This spec also uses parts of [RFC 2181](https://www.rfc-editor.org/rfc/rfc2181) (clarifications), [RFC 2308](https://www.rfc-editor.org/rfc/rfc2308) (negative answers), [RFC 3597](https://www.rfc-editor.org/rfc/rfc3597) (unknown types), [RFC 5452](https://www.rfc-editor.org/rfc/rfc5452) (forged replies), [RFC 6891](https://www.rfc-editor.org/rfc/rfc6891) (EDNS), [RFC 7766](https://www.rfc-editor.org/rfc/rfc7766) (TCP) and [RFC 9619](https://www.rfc-editor.org/rfc/rfc9619) (one question per query). You do not need to open them to do the tutorial.

**Implemented:** the message format with name compression, the types A, NS, CNAME, SOA, PTR, MX, TXT and AAAA, pass-through of unknown types, zone files (a subset), delegations, negative answers, UDP with truncation, TCP, a minimal EDNS, iterative resolution and a cache.

**Left out:**

- **DNSSEC** (signatures and validation). The DO, AD and CD bits are ignored and sent as zero.
- **Zone transfers, dynamic update and NOTIFY.**
- **Wildcard records** ([RFC 4592](https://www.rfc-editor.org/rfc/rfc4592)).
- **Most of the master file format:** parentheses, `$INCLUDE`, escapes in names, and a blank owner meaning "the previous one".
- **IPv6 as a transport.** AAAA records are served and resolved, but packets travel over IPv4.
- **Forwarding mode, DNS cookies, query name minimisation and 0x20 case randomisation.**

The RFCs define what goes over the network. The command line, output, zone file subset, configuration, limits, error texts and several choices about what to include in a reply are this tutorial's own rules. Where an RFC allows several behaviors, this spec picks one so that replies can be compared byte for byte.

## Command line

```text
signpost serve [--host <IP>] [--port <PORT>] [--zone <FILE>]... [--root <ADDR>]...
               [--upstream-port <PORT>] [--timeout-ms <MS>] [--retries <N>]
               [--max-inflight <N>] [--cache-size <N>] [--max-ttl <SECONDS>]
               [--max-tcp <N>] [--idle-timeout-ms <MS>] [--config <FILE>]
signpost query [-x] [--tcp] [--no-recurse] [--host <HOST>] [--port <PORT>]
               [--timeout-ms <MS>] [--retries <N>] [--config <FILE>] <NAME> [<TYPE>]
signpost --help | --version
```

| Flag | Commands | Environment variable | Default | Allowed |
|---|---|---|---|---|
| `--host` | both | `SIGNPOST_HOST` | `127.0.0.1` | `serve`: an IPv4 address. `query`: an IPv4 address or host name |
| `--port` | both | `SIGNPOST_PORT` | `5300` | 1 to 65535 |
| `--timeout-ms` | both | `SIGNPOST_TIMEOUT_MS` | `1000` | 50 to 10000, the wait for one reply |
| `--retries` | `serve` / `query` | `SIGNPOST_RETRIES` | `1` / `2` | 0 to 5 |
| `--config` | both | `SIGNPOST_CONFIG` | none | path to a TOML file |
| `--zone` | `serve` | none | none | a zone file; repeat for more |
| `--root` | `serve` | none | none | `IP` or `IP:PORT`, IPv4; repeat for more. The port defaults to 53 |
| `--upstream-port` | `serve` | none | `53` | 1 to 65535, the port of every server learned from a referral |
| `--max-inflight` | `serve` | none | `64` | 1 to 1024 resolutions at once |
| `--cache-size` | `serve` | none | `10000` | 0 to 100000 entries; 0 turns the cache off |
| `--max-ttl` | `serve` | none | `86400` | 0 to 604800 seconds |
| `--max-tcp` | `serve` | none | `32` | 1 to 256 open TCP connections |
| `--idle-timeout-ms` | `serve` | none | `10000` | 100 to 120000 |

Port 5300 is this program's default. The standard DNS port, 53, needs administrator rights, and 5353 belongs to multicast DNS.

### Arguments of `query`

- `NAME` is a domain name, with or without the final dot. `.` is the root. Labels are 1 to 63 bytes and the encoded name at most 255 bytes.
- `TYPE` is `A` (default), `NS`, `CNAME`, `SOA`, `PTR`, `MX`, `TXT`, `AAAA`, `ANY`, or `TYPE<n>` with `n` from 0 to 65535. Case does not matter.
- With `-x`, `NAME` is an IPv4 or IPv6 address and the question is its reverse name with type `PTR`; a `TYPE` is not allowed. `192.0.2.10` becomes `10.2.0.192.in-addr.arpa.`. An IPv6 address becomes its 32 hexadecimal digits in reverse order, one per label, under `ip6.arpa.`.

### Output of `query`

Standard output holds the reply and nothing else:

```text
;; status: NOERROR, flags: qr aa rd ra
;; ANSWER
alias.example.com. 300 IN CNAME www.example.com.
www.example.com. 300 IN A 192.0.2.10
;; AUTHORITY
;; ADDITIONAL
```

(A section heading appears only when the section has a record to print.)

- **status** is `NOERROR`, `FORMERR`, `SERVFAIL`, `NXDOMAIN`, `NOTIMP`, `REFUSED`, or `RCODE<n>` for any other value.
- **flags** lists those that are set, in the order `qr aa tc rd ra`.
- One record per line, in the order received: `name ttl class type rdata`, separated by single spaces. The class is `IN` or `CLASS<n>`. OPT records are not printed.
- Names end with a dot and keep the case received. Inside a label, `.` prints as `\.` and `\` as `\\`, and any byte outside `0x21` to `0x7E` as `\DDD`, three decimal digits. A server must not be able to send escape sequences to your terminal.

| Type | rdata |
|---|---|
| A | `192.0.2.10` |
| AAAA | the usual compressed form, `2001:db8::10` |
| NS, CNAME, PTR | a name |
| MX | `10 mail.example.com.` |
| SOA | `mname rname serial refresh retry expire minimum` |
| TXT | each string in double quotes, separated by spaces. `"` and `\` are escaped with `\`, bytes outside `0x20` to `0x7E` as `\DDD` |
| any other | `\# <length> <hex>`, lower case, no spaces in the hex; an empty one is `\# 0` |

Unknown types are written `TYPE<n>`, as RFC 3597 section 5 does.

`serve` writes nothing to standard output. All logs and errors go to stderr. `RUST_LOG` controls logging; without it, the level is `info`. When both sockets are bound and all zones are loaded, the server logs `listening on <address>:<port>` at `info`.

## Configuration

`--config` (or `SIGNPOST_CONFIG`) names a TOML file. No file is read unless one is named.

```toml
# signpost.toml
[server]
host = "127.0.0.1"
port = 5300
zones = ["example.zone"]
roots = []
upstream_port = 53
timeout_ms = 1000
retries = 1
max_inflight = 64
cache_size = 10000
max_ttl = 86400
max_tcp = 32
idle_timeout_ms = 10000

[client]
host = "127.0.0.1"
port = 5300
timeout_ms = 1000
retries = 2
```

`serve` uses `[server]` and `query` uses `[client]`. Both tables and every key are optional. An unknown table or key, a wrong type or a value outside the allowed range is an error that names the key.

For each setting, the first present wins: **flag, environment variable, configuration file, default**. If any `--zone` is given, the file's `zones` are ignored; likewise `--root` and `roots`. Relative paths are relative to the current directory.

## Zone files

A zone is the part of the name tree one server answers for, starting at its **apex**. `signpost` reads a small part of the RFC 1035 section 5 master file format.

```text
; example.zone
$ORIGIN example.com.
$TTL 300
@       IN SOA  ns1 admin 2026122601 7200 900 1209600 60
@       IN NS   ns1
@       IN MX   10 mail
ns1     IN A    192.0.2.53
www     IN A    192.0.2.10
www     IN A    192.0.2.11
www     IN AAAA 2001:db8::10
alias   IN CNAME www
mail    IN A    192.0.2.25
mail    IN AAAA 2001:db8::25
txt  60 IN TXT  "hello world; not a comment" "say \"hi\""
sub     IN NS   ns.sub            ; a delegation
ns.sub  IN A    192.0.2.99        ; glue
```

- One entry per line. Fields are separated by spaces or tabs. `;` starts a comment, except inside quotes. Blank lines are ignored.
- `$ORIGIN <name.>` (ending in a dot) sets the suffix for relative names. `$TTL <seconds>` sets the default TTL.
- A record is `owner [ttl] [IN] TYPE rdata`. The owner starts in the first column. `@` means the origin. A name without a final dot is relative to the origin, in the owner and in rdata.
- A TTL is 0 to 2147483647. Without one and without `$TTL`, it is an error. A relative name before `$ORIGIN` is an error.
- Name labels use letters, digits, `-` and `_`.
- rdata: an IPv4 address (A), an IPv6 address (AAAA), a name (NS, CNAME, PTR), `preference name` (MX, 0 to 65535), seven fields on one line (SOA: mname, rname, serial, refresh, retry, expire, minimum), or one or more strings (TXT). A TXT string is a word, or `"..."` with the escapes `\"` and `\\`, at most 255 bytes.
- A zone file is at most 1 MiB.

A loaded zone must obey these rules:

- The first record is an SOA; its owner is the apex, and there is no other SOA.
- Every owner is the apex or below it.
- A name with a CNAME has no other record.
- Records with the same owner and type (an **RRset**) have the same TTL.
- No two files have the same apex.

A broken file stops the server from starting, with a message of the form `<file>:<line>: <what is wrong>`.

## Protocol

### Overview

A **client** sends a **query** to a **server**, which sends back one **response** with the same identifier. There is no greeting and no session. The transport is UDP by default: one datagram each way. TCP carries the same messages for answers that do not fit in a datagram. The standard port is 53 for both.

Two kinds of server matter here:

- An **authoritative** server holds zones and answers only from them. Asked about a part of its zone that it has handed to others, it replies with a **referral**: "ask those servers".
- A **recursive resolver** is given a question and does the legwork. It asks a **root** server, follows referrals downwards until a server answers, and returns the result.

`signpost serve` is authoritative for the zones it loads. If it has at least one `--root`, it also resolves other names for clients that ask for recursion.

### Message format

Every message, query or response, has the same shape. All numbers are unsigned and **big-endian**.

```text
+----------------------+
| Header      12 bytes |
| Question             |  QDCOUNT entries
| Answer               |  ANCOUNT records
| Authority            |  NSCOUNT records
| Additional           |  ARCOUNT records
+----------------------+
```

#### Header

```text
 0  1  2  3  4  5  6  7  8  9 10 11 12 13 14 15
+-----------------------------------------------+
|                      ID                       |
|QR|   Opcode  |AA|TC|RD|RA| Z|AD|CD|   RCODE   |
|                    QDCOUNT                    |
|                    ANCOUNT                    |
|                    NSCOUNT                    |
|                    ARCOUNT                    |
+-----------------------------------------------+
```

| Offset | Size | Field | Meaning |
|---|---|---|---|
| 0 | 2 | ID | Chosen by the asker, copied into the response |
| 2 | 2 | Flags | Below |
| 4 | 2 | QDCOUNT | Entries in the question section |
| 6 | 2 | ANCOUNT | Records in the answer section |
| 8 | 2 | NSCOUNT | Records in the authority section |
| 10 | 2 | ARCOUNT | Records in the additional section |

| Flag bits (mask) | Name | Meaning |
|---|---|---|
| `0x8000` | QR | 0 query, 1 response |
| `0x7800` | Opcode | 0 standard query. Others are not implemented |
| `0x0400` | AA | The responder is authoritative for the name |
| `0x0200` | TC | Truncated: the reply did not fit |
| `0x0100` | RD | Recursion desired, set by the asker, copied into the response |
| `0x0080` | RA | Recursion available, set by the server |
| `0x0070` | Z, AD, CD | Sent as 0, ignored on receipt |
| `0x000F` | RCODE | 0 NOERROR, 1 FORMERR (bad message), 2 SERVFAIL (could not find out), 3 NXDOMAIN (no such name), 4 NOTIMP (not implemented), 5 REFUSED (will not) |

#### Names

A name is a sequence of **labels**, each a length byte followed by that many bytes, ending with a zero byte (the root label).

```text
03 77 77 77  07 65 78 61 6d 70 6c 65  03 63 6f 6d  00        www.example.com.
```

- A label holds 1 to 63 bytes. The whole encoded name, length bytes and final zero included, is at most **255 bytes**.
- Comparing names ignores the case of ASCII letters. Other bytes compare exactly.
- The two high bits of a length byte say what it is: `00` a label, `11` a **compression pointer**. `01` and `10` are reserved and make the message malformed.

A **pointer** is two bytes: the bits `11`, then a 14-bit offset from the start of the message (the first byte of the ID). It means "the rest of the name is written over there", and ends the name at this place.

```text
c0 0c      the name starting at offset 12, usually the question name
03 77 77 77 c0 12      "www", then the name at offset 18
```

A pointer must point **backwards**: its target must be lower than the place where the name being read started, and each further pointer must have a target lower than the previous one. Anything else is malformed. This rule makes loops impossible.

#### Question

| Field | Size | Meaning |
|---|---|---|
| QNAME | variable | The name asked about |
| QTYPE | 2 | A type, or 251 (IXFR), 252 (AXFR), 255 (ANY) |
| QCLASS | 2 | 1 is IN (Internet). `signpost` serves only that |

#### Resource records

The answer, authority and additional sections hold records in one format.

| Field | Size | Meaning |
|---|---|---|
| NAME | variable | The owner |
| TYPE | 2 | See below |
| CLASS | 2 | 1, IN |
| TTL | 4 | Seconds the record may be cached. A value with the top bit set counts as 0 (RFC 2181 section 8) |
| RDLENGTH | 2 | Length of RDATA in bytes |
| RDATA | RDLENGTH | Depends on TYPE |

| Type | Number | RDATA |
|---|---|---|
| A | 1 | 4 bytes, an IPv4 address |
| NS | 2 | A name: a server for this zone |
| CNAME | 5 | A name: the owner is an alias for it |
| SOA | 6 | MNAME, RNAME (names), then SERIAL, REFRESH, RETRY, EXPIRE, MINIMUM (4 bytes each) |
| PTR | 12 | A name, used for reverse lookups |
| MX | 15 | PREFERENCE (2 bytes), EXCHANGE (a name) |
| TXT | 16 | One or more strings, each a length byte and that many bytes |
| AAAA | 28 | 16 bytes, an IPv6 address |
| OPT | 41 | Not a real record; see [EDNS](#edns) |

For A, AAAA and the types with names, RDLENGTH must match what the content needs, or the message is malformed.

#### Writing compressed names

A reader must accept compression anywhere a name may appear. For a writer, `signpost` uses exactly one rule, so that its output is predictable:

> When writing a name, find the **longest suffix** of it (whole labels) that was already written earlier in this message, comparing without regard to case. Write the labels before that suffix, then a pointer to the **earliest** place the suffix was written. If no suffix was written before, write the whole name.

- This applies to the question name, every owner name, and the names inside NS, CNAME, PTR, MX and SOA records. RFC 3597 section 4 forbids compressing names inside other types' RDATA.
- The root name is always the single byte `00`.
- A pointer can only reach offsets below 16384.
- Labels are written as spelled in the source: the question as the client spelled it, records as the zone file or upstream spelled them. So an answer's owner that matches the question becomes `c0 0c`, whatever its case.

### Framing

**UDP:** one datagram is one message. Without EDNS a UDP message is at most **512 bytes**.

**TCP:** each message is preceded by its length in **two bytes**, not counted in the length. One connection carries any number of messages. Send the length and the message in one write. A reader must not assume that one read returns one message.

```text
| length (2) | message (length bytes) | length (2) | message | ...
```

### Queries to the server

The server handles a message in this order. The first rule that applies decides.

| # | Condition | Response |
|---|---|---|
| 1 | Shorter than 12 bytes | none |
| 2 | QR is 1 | none (answering responses can loop for ever) |
| 3 | Opcode is not 0 | NOTIMP, header only |
| 4 | QDCOUNT is not 1 | FORMERR, header only |
| 5 | ANCOUNT or NSCOUNT is not 0; the question or an additional record cannot be parsed; more than one OPT, or an OPT whose owner is not the root | FORMERR, header only |
| 6 | An OPT with a version other than 0 | BADVERS, see [EDNS](#edns) |
| 7 | QCLASS is not 1 | REFUSED |
| 8 | QTYPE is 251 or 252 | NOTIMP |
| 9 | The name is in a loaded zone | [Authoritative answer](#authoritative-answers) |
| 10 | RD is set and a root is configured | [Resolve](#resolution); QTYPE 255 gets NOTIMP instead |
| 11 | anything else | REFUSED |

**Header only** means the ID, QR=1, the opcode and RD copied, RA as below, the RCODE, and four zero counts.

All other responses carry the ID, the opcode and RD of the query, QR=1, and the question with the name spelled as received. **RA** is 1 in every response if a root is configured, otherwise 0. **AA** is 1 only in authoritative answers (not referrals, and not resolved or refused ones). Bytes after the last record counted in the header are ignored.

### Authoritative answers

A name is **in** a zone if it is the apex or below it. If several zones qualify, the one with the longest apex wins. Then:

1. **Delegation.** If the name, or a name between it and the apex, has NS records and is not the apex, the zone has handed that subtree away. The reply is a **referral**: NOERROR, AA=0, no answer, the NS records of the highest such name in the authority section, and their addresses in the additional section.
2. **Existence.** A name **exists** if it owns a record or any name below it does. If it does not exist: NXDOMAIN, with the zone's SOA in authority.
3. **CNAME.** If the name has a CNAME and QTYPE is not CNAME or ANY, put the CNAME in the answer and repeat these steps for its target, if the target is in the same zone. If it is not, stop there with NOERROR. Stop also when the target was already visited. The RCODE, and any SOA or referral, describe the **last** name; AA stays 1.
4. **Records.** Put the records of type QTYPE (all of them for ANY) in the answer, in zone file order.
5. **No data.** If there are none: NOERROR, with the SOA in authority.

In NXDOMAIN and no-data replies the SOA's TTL is the **smaller** of its own TTL and its MINIMUM field (RFC 2308 section 3).

**Authority** is empty in a positive answer. **Additional** holds addresses the client will probably ask for next: for each NS and MX record in the answer and then the authority section, in order, the A records and then the AAAA records of the target that the zone holds, in zone file order. Each target is added once. Other types add nothing.

### EDNS

EDNS ([RFC 6891](https://www.rfc-editor.org/rfc/rfc6891)) extends DNS with a pseudo-record in the additional section, type **OPT**. It reuses the record fields:

| Field | Meaning |
|---|---|
| NAME | the root, `00` |
| TYPE | 41 |
| CLASS | the largest UDP message the sender can receive |
| TTL | byte 0: upper 8 bits of an extended RCODE; byte 1: version; bytes 2 and 3: flags |
| RDATA | options, each a 2-byte code, a 2-byte length and data |

If a query has an OPT, the response has one as its **last** record: size **1232**, version 0, no flags, no options. These 11 bytes are:

```text
00  00 29  04 d0  00 00 00 00  00 00
```

The options and flags in a query are ignored. A size below 512 counts as 512.

**BADVERS** is extended RCODE 16: the header RCODE is 0 and the first TTL byte of the OPT is `01`. The response holds the question and the OPT.

`signpost` never sends an OPT on its own, neither as client nor as resolver.

### Truncation

Over UDP, the size limit is 512 bytes, or with an OPT the smaller of its size and 1232, but not under 512. When a response is larger:

1. If it is not a referral, drop all additional records except the OPT. If it now fits, send it **without** TC: the dropped records were optional.
2. Otherwise set TC and send the header, the question and the OPT if any: **no** answer, authority or additional records. AA and RCODE stay.

Over TCP nothing is truncated.

### TCP connections

- Messages on one connection are answered one at a time, in order.
- A message that would get no reply over UDP (shorter than 12 bytes, or QR=1), and a length of zero, close the connection.
- A connection is closed when no complete message arrives within `--idle-timeout-ms` of its acceptance or of the last response. Dripping single bytes does not reset the clock.
- When `--max-tcp` connections are open, a new one is closed at once.
- A client that closes its sending side after its queries still receives the replies.

### Resolution

This applies to a recursive query for a name outside the loaded zones. The resolver is **iterative**: it asks one server at a time and each points further.

#### Upstream queries

An upstream query is a header with a random ID, **all flags zero** (no RD), QDCOUNT 1, and the question: the name, the type, class IN. Each is sent from a new socket, so that its source port is random too.

#### Which servers

The resolver always has a **server list** and the **zone** that list serves. It starts with the roots (zone `.`), or with the nearest delegation above the name that is in the cache.

It tries the servers in order, each for `--timeout-ms`, and after the last goes round again `--retries` times. A server is given up immediately for this round if it returns SERVFAIL, REFUSED, NOTIMP, FORMERR or a malformed reply. When nothing is left, the client gets SERVFAIL.

#### Accepting a reply

A reply is used only if it comes from the address and port asked, has the same ID, QR=1, opcode 0, QDCOUNT 1 and the same question (name without regard to case, type and class). Anything else is **ignored**, and the wait goes on (RFC 5452 section 9.1).

#### Understanding a reply

Apply the first that fits:

1. **TC is set:** send the same query to the same server over TCP.
2. **RCODE is not 0 or 3:** next server.
3. **The answer section has records for the name.** Follow it: take records of the wanted type for the current name; if there is a CNAME for it instead, take it and continue with its target. Only records whose owner is **at or below the zone** of the server asked are believed (this is the **bailiwick** rule). If the chain leaves that zone, or ends in a name the reply says nothing about, start again for that name from the best delegation known.
4. **RCODE 3:** the name does not exist.
5. **Referral:** AA is 0, and the authority section has NS records whose owner is the name or above it, and **strictly below** the current zone. The server list becomes their addresses and the zone becomes their owner.
6. **No data:** AA is 1, or the authority section holds an SOA. The name exists without this type.
7. Anything else is a **lame** server: next server.

A chain can end without data for its last name: a CNAME followed by an SOA. Rules 4 and 6 apply to that name.

#### Addresses of name servers

A referral's addresses are the A records in its additional section (**glue**) whose owner is one of the NS targets and at or below the zone of the server that sent them. Each is used with `--upstream-port`. Without usable glue, the resolver first resolves the A records of the NS targets, one target after another until one gives an address. A target already being looked up for this client query is not looked up again. AAAA records are not used to reach servers.

#### Limits

One client query may cause at most **16** upstream queries, follow at most **8** CNAMEs, and nest name server lookups **3** deep. A CNAME that leads to a name already seen is a loop. Exceeding any of these, or finding a loop, gives SERVFAIL.

#### The response to the client

QR=1, AA=0, RA=1, the question as received. The answer holds the CNAME chain, then the final records. NXDOMAIN and no-data replies carry the upstream SOA in authority, if there was one. The additional section is empty apart from an OPT. Names are compressed by the rule above; the RDATA of unknown types is copied untouched. A SERVFAIL holds no records.

### Cache

The resolver keeps what it learned and answers from it, without asking again, until it expires.

| Entry | Key | Lifetime |
|---|---|---|
| Records (an RRset or a CNAME) | name and type | the TTL |
| NXDOMAIN | name, for every type | the smallest of the SOA TTL, its MINIMUM and 3600 |
| No data | name and type | the same |
| Delegation (server addresses) | zone name | the smallest TTL of its NS records |

- Keys ignore case.
- Every lifetime is capped at `--max-ttl`, and so is every TTL sent to a client, even the first time.
- A TTL of 0, or with the top bit set, is passed on as 0 and not stored.
- The TTL sent from the cache is the stored TTL minus the **whole seconds** since it was stored.
- A negative reply without an SOA is not stored. In a negative reply the SOA carries the remaining negative lifetime.
- At most `--cache-size` entries. To make room, the entry that expires soonest is dropped.
- Only records that pass the bailiwick rule are stored. Glue is used to reach servers and is never given to a client as an answer.

### Timing

- Upstream: `--timeout-ms` per attempt, as above. A TCP attempt, connection included, gets the same time.
- Client: `query` sends, waits `--timeout-ms`, and sends again, `--retries` more times. Then it fails with `no answer`.
- TCP server: `--idle-timeout-ms`.
- Resolutions run concurrently: a slow one delays neither cached answers, authoritative answers nor other resolutions. When `--max-inflight` are running, a query that would need another gets SERVFAIL at once.
- UDP responses may leave in any order; the ID tells them apart.

### The query client

`query` sends one query: a random ID, RD set unless `--no-recurse`, one question, no other records. It accepts a reply only by the rules of [Accepting a reply](#accepting-a-reply). If the reply has TC set, or with `--tcp`, it uses TCP and prints what arrives there. A reply that passes those rules but cannot be parsed is an error.

## Example sessions

Bytes are hexadecimal. `C:` is sent by the client, `S:` by the server. The zone is the one under [Zone files](#zone-files).

### One query and response, byte by byte

The question `alias.example.com.` A, with RD and with EDNS, as `dig` would send it.

```text
C: 1a 2b 01 00 00 01 00 00 00 00 00 01 05 61 6c 69 61 73 07 65 78 61 6d 70 6c 65 03 63 6f 6d
   00 00 01 00 01 00 00 29 04 d0 00 00 00 00 00 00
S: 1a 2b 85 00 00 01 00 03 00 00 00 01 05 61 6c 69 61 73 07 65 78 61 6d 70 6c 65 03 63 6f 6d
   00 00 01 00 01 c0 0c 00 05 00 01 00 00 01 2c 00 06 03 77 77 77 c0 12 c0 2f 00 01 00 01 00
   00 01 2c 00 04 c0 00 02 0a c0 2f 00 01 00 01 00 00 01 2c 00 04 c0 00 02 0b 00 00 29 04 d0
   00 00 00 00 00 00
```

| Offset | Bytes | Meaning |
|---|---|---|
| 0 | `1a 2b` | ID, the same as the query |
| 2 | `85 00` | QR, AA, RD; RCODE 0 |
| 4 | `00 01 00 03 00 00 00 01` | 1 question, 3 answers, 0 authority, 1 additional |
| 12 | `05 61 6c 69 61 73 07 65 78 61 6d 70 6c 65 03 63 6f 6d 00` | QNAME `alias.example.com.`; `example.com.` starts at offset 18 (`0x12`) |
| 31 | `00 01 00 01` | QTYPE A, QCLASS IN |
| 35 | `c0 0c` | owner: pointer to offset 12 |
| 37 | `00 05 00 01` | CNAME, IN |
| 41 | `00 00 01 2c` | TTL 300 |
| 45 | `00 06` | RDLENGTH 6 |
| 47 | `03 77 77 77 c0 12` | `www`, then the name at offset 18. It starts at offset 47 (`0x2f`) |
| 53 | `c0 2f` | owner of the second record: the CNAME target |
| 55 | `00 01 00 01 00 00 01 2c 00 04` | A, IN, TTL 300, length 4 |
| 65 | `c0 00 02 0a` | 192.0.2.10 |
| 69 | `c0 2f 00 01 00 01 00 00 01 2c 00 04 c0 00 02 0b` | the same owner and fields, 192.0.2.11 |
| 85 | `00 00 29 04 d0 00 00 00 00 00 00` | OPT: size 1232 |

### MX, with additional records

```text
S: 00 02 84 00 00 01 00 01 00 00 00 02 07 65 78 61 6d 70 6c 65 03 63 6f 6d 00 00 0f 00 01
   c0 0c 00 0f 00 01 00 00 01 2c 00 09 00 0a 04 6d 61 69 6c c0 0c
   c0 2b 00 01 00 01 00 00 01 2c 00 04 c0 00 02 19
   c0 2b 00 1c 00 01 00 00 01 2c 00 10 20 01 0d b8 00 00 00 00 00 00 00 00 00 00 00 25
```

The MX RDATA is preference `00 0a` (10) and the name `04 mail c0 0c`, at offset 43 (`0x2b`). The owners of both additional records point there.

### NXDOMAIN

```text
S: 00 03 84 03 00 01 00 00 00 01 00 00 02 6e 6f 07 65 78 61 6d 70 6c 65 03 63 6f 6d 00 00 01 00 01
   c0 0f 00 06 00 01 00 00 00 3c 00 22 03 6e 73 31 c0 0f 05 61 64 6d 69 6e c0 0f
   78 c4 2d 69 00 00 1c 20 00 00 03 84 00 12 75 00 00 00 00 3c
```

Flags `84 03`: QR, AA, RCODE 3. One authority record, owned by `example.com.` (pointer to offset 15), type SOA, TTL 60 although the zone says 300. RDATA: `ns1.example.com.`, `admin.example.com.`, serial 2026122601, refresh 7200, retry 900, expire 1209600, minimum 60.

### A referral

```text
S: 00 04 80 00 00 01 00 00 00 01 00 01 04 68 6f 73 74 03 73 75 62 07 65 78 61 6d 70 6c 65 03 63 6f 6d 00
   00 01 00 01 c0 11 00 02 00 01 00 00 01 2c 00 05 02 6e 73 c0 11
   c0 32 00 01 00 01 00 00 01 2c 00 04 c0 00 02 63
```

The query was `host.sub.example.com.` A. AA is clear. Authority: `sub.example.com.` (offset 17) NS `ns.sub.example.com.`. Additional: its address, 192.0.2.99.

### A resolution

`www.example.org.` is not in any loaded zone. `R` is a root server, `A` the server for `example.org.`.

```text
C -> signpost : www.example.org. A, RD
signpost -> R : www.example.org. A, flags 0000
R -> signpost : QR, authority example.org. NS ns.example.org., additional ns.example.org. A 127.0.0.1
signpost -> A : www.example.org. A, flags 0000
A -> signpost : QR AA, answer www.example.org. 300 A 192.0.2.80
signpost -> C : QR RD RA, answer www.example.org. 300 A 192.0.2.80
```

The upstream query on the wire:

```text
5c 5c 00 00 00 01 00 00 00 00 00 00 03 77 77 77 07 65 78 61 6d 70 6c 65 03 6f 72 67 00 00 01 00 01
```

Asked again a minute later, `signpost` answers with TTL 240 and contacts nobody. Asked for `mail.example.org.`, it goes straight to `A`.

### Over TCP

A query of 33 bytes and two of them in one write:

```text
C: 00 21 5c 5c 00 00 ... 00 01 00 01  00 21 5c 5d 00 00 ... 00 01 00 01
S: (two responses, each after its own two-byte length, in the same order)
```

## Error and edge-case examples

| Sent | Reply |
|---|---|
| `12 34 00 00 00` (5 bytes) | none |
| `12 36 10 00` + four zero counts (opcode 2) | `12 36 90 04` + four zero counts |
| `01 01 01 00` + four zero counts (no question) | `01 01 81 01` + four zero counts |
| question name `c0 0c` (points at itself) | header only, FORMERR |
| question name `c0 40` (points forwards) | header only, FORMERR |
| a label length of `41` or `81` | header only, FORMERR |
| datagram ends inside the question | header only, FORMERR |
| name of 256 bytes | header only, FORMERR |
| two OPT records | header only, FORMERR |
| OPT version 1 | BADVERS |
| `big.example.com. TXT` (600 bytes of strings), no EDNS | TC, question only |

**Split delivery over TCP.** The bytes `00`, then `21 5c 5c 00 00 00`, then the rest, arriving 50 ms apart, are one query and get one reply.

**Stalled TCP sender.** One byte `00` and then silence: the connection closes after the idle timeout.

## Behavior

**Messages**

- **R1** A datagram shorter than 12 bytes gets no reply.
- **R2** A message with QR set gets no reply.
- **R3** An opcode other than 0 gets NOTIMP, header only.
- **R4** A question count other than 1 gets FORMERR, header only.
- **R5** A name outside every zone is REFUSED when it cannot be resolved, with the question echoed as received.
- **R6** A question that cannot be parsed gets FORMERR: truncated, a reserved label type, or a name over 255 bytes.
- **R7** A compression pointer that does not go backwards gets FORMERR.

**Zones**

- **R8** Records are served from the zone files, with AA set.
- **R9** `@`, relative and absolute names and per-record TTLs work.
- **R10** Names match without regard to case; the reply keeps the question's spelling.
- **R11** AAAA and TXT records are served.
- **R12** ANY returns every record of the name, in file order.
- **R13** The longest matching apex wins.
- **R14** NS, MX, SOA and PTR records are written with names compressed by [the rule](#writing-compressed-names).
- **R15** NS and MX targets' addresses are added.
- **R16** A name that does not exist gets NXDOMAIN and the SOA.
- **R17** A name without the type, or with only names below it, gets NOERROR and the SOA.
- **R18** The negative SOA TTL is the smaller of TTL and MINIMUM.
- **R19** A class other than IN is REFUSED; AXFR and IXFR are NOTIMP.
- **R20** CNAMEs are followed within the zone, and the RCODE describes the last name.
- **R21** A CNAME loop ends.
- **R22** Delegated names get a referral.

**EDNS, size and TCP**

- **R23** A query with OPT gets an OPT; its options are ignored.
- **R24** An EDNS version above 0 gets BADVERS.
- **R25** More than one OPT gets FORMERR.
- **R26** Large UDP responses are reduced or truncated as described under [Truncation](#truncation).
- **R27** TCP messages carry a two-byte length, and a connection serves many.
- **R28** Messages split or joined by TCP are handled, in order.
- **R29** TCP responses are not truncated.
- **R30** A message that cannot be answered closes the connection.
- **R31** An idle or stalled connection is closed.
- **R32** Connections beyond `--max-tcp` are closed.

**Client**

- **R33** `query` sends one question as specified.
- **R34** It prints status, flags and records in the specified format.
- **R35** Names and strings are escaped.
- **R36** A status other than NOERROR gives exit status 3.
- **R37** `-x` asks for the reverse name.
- **R38** Replies that do not match are ignored.
- **R39** It retransmits, then fails.
- **R40** A malformed reply is an error.
- **R41** It uses TCP after TC, or with `--tcp`.

**Resolver**

- **R42** Only recursive queries are resolved, and ANY is not.
- **R43** Upstream queries have no flags set.
- **R44** Referrals are followed using glue.
- **R45** Upstream replies that do not match are ignored.
- **R46** A silent, failing or lame server is passed over; with none left, SERVFAIL.
- **R47** NXDOMAIN and no data are passed on with the SOA.
- **R48** Names are decompressed and recompressed; unknown RDATA is untouched.
- **R49** Answers are cached, ignoring case.
- **R50** Cached TTLs count down.
- **R51** Expired entries, and TTLs of zero or with the top bit set, are not reused.
- **R52** `--max-ttl` caps TTLs.
- **R53** Negative answers are cached as described.
- **R54** Delegations are cached.
- **R55** The cache is bounded and can be turned off.
- **R56** A CNAME leaving the zone is resolved from the best known delegation.
- **R57** Out-of-bailiwick records are not believed.
- **R58** Name servers without glue are looked up.
- **R59** Loops and limits give SERVFAIL.
- **R60** A truncated upstream reply is fetched over TCP.
- **R61** A slow resolution does not block other queries.
- **R62** Beyond `--max-inflight`, SERVFAIL.
- **R63** Resolution also works for TCP clients.

**Program**

- **R64** Configuration and precedence work as described.
- **R65** Usage and configuration errors are reported with the right status.
- **R66** A zone syntax error names the file and line.
- **R67** A zone that breaks the zone rules is refused.
- **R68** Ctrl-C stops the server with status 0 within 2 seconds, abandoning resolutions.

## Limits and timeouts

| Limit | Value |
|---|---|
| Label, name | 63 bytes, 255 bytes |
| UDP message without EDNS | 512 bytes |
| Largest UDP message sent | 1232 bytes |
| TCP message | 65535 bytes |
| Zone file | 1 MiB |
| Upstream queries per client query | 16 |
| CNAMEs followed | 8 |
| Name server lookups nested | 3 |
| Negative cache lifetime | 3600 s |

Receive UDP into a buffer larger than 512 bytes: queries may be longer when they carry options. 4096 is plenty; longer datagrams may be cut, and then fail to parse.

## Errors and exit codes

| Code | Meaning |
|---|---|
| 0 | `query` got a NOERROR reply; `serve` stopped on request |
| 1 | Runtime failure: no answer, malformed reply, bad configuration or zone file, port in use |
| 2 | Usage error: unknown flag, value out of range, bad name, type or address |
| 3 | `query` got a reply with another status (it is printed) |

A problem with one client or one packet never stops the server.

## Acceptance criteria

1. All stages of the harness pass: `cargo run -p draugr-harness -- 31 --bin <path>`.
2. `dig` gets correct answers from `signpost serve`, over UDP and with `+tcp`, without warnings about the message.
3. With a real root address, `signpost` resolves a public name, and `signpost query` can ask any public resolver.
4. The message decoder is unit tested, including pointer loops, and does not panic on random bytes.
5. `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` pass.
