# 54. mDNS service discovery: specification

## Scope

You build one program, `lantern`, that lets services on a local network be found by name, with no server and no configured addresses. It does what Bonjour and Avahi do:

- `lantern publish` announces a service and answers questions about it,
- `lantern browse` lists the services of one type, and follows them as they come and go,
- `lantern resolve` turns one service's name into a host, an address and a port.

Two specifications define this. **Multicast DNS** (mDNS, [RFC 6762](https://www.rfc-editor.org/rfc/rfc6762)) is DNS sent to a multicast group, with every host answering for its own names. **DNS-Based Service Discovery** (DNS-SD, [RFC 6763](https://www.rfc-editor.org/rfc/rfc6763)) says which records describe a service. The SRV record is from [RFC 2782](https://www.rfc-editor.org/rfc/rfc2782), and the message format is that of [RFC 1035](https://www.rfc-editor.org/rfc/rfc1035), which you built in [tutorial 31](https://github.com/1funct0ry/draugr/blob/main/tutorials/31-dns/SPEC.md). You do not need to open any of them to do this tutorial.

**Implemented:** IPv4; PTR, SRV, TXT, A and NSEC records; service type enumeration; probing, simultaneous-probe tiebreaking, renaming, announcing, goodbyes; responses to ordinary DNS tools ("legacy unicast"); known-answer suppression; the cache-flush bit; continuous querying with cache refresh and expiry.

**Left out:**

- **IPv6**, AAAA records, and reverse lookups.
- **Unicast-response ("QU") questions.** `lantern` never sets the bit, and answers such a question by multicast. RFC 6762 section 5.4 recommends unicast, but on a shared port a unicast datagram reaches only one program (section 15), and you will run several on one machine. For the same reason its probes are not QU (section 8.1 recommends it).
- **Multi-packet known-answer lists** (section 7.2), and **duplicate question and answer suppression** (sections 7.3 and 7.4).
- **Passive observation of failures** and reconfirmation (sections 10.4 and 10.5), and reaction to network changes (section 10.3).
- **Unicode normalisation.** Names are used as the bytes you type.
- **Subtypes**, several instances in one process, several interfaces, and updating TXT while running.

> **Everything defaults to the loopback interface, so nothing leaves your machine.** Use `--interface` with a real address only on a network that is yours or where you have permission.

## Command line

```text
lantern publish <INSTANCE> <TYPE> <PORT> [TXT]... [--hostname <LABEL>]
lantern browse  <TYPE> [--max-instances <N>]
lantern resolve <INSTANCE> <TYPE> [--timeout-ms <MS>]
lantern --help | --version
```

Every command also takes `--interface <IPV4>`, `--port <PORT>` and `--config <FILE>`.

| Flag | Commands | Environment variable | Default | Allowed |
|---|---|---|---|---|
| `--interface` | all | `LANTERN_INTERFACE` | `127.0.0.1` | an IPv4 address of this machine; not `0.0.0.0`, not multicast |
| `--port` | all | `LANTERN_PORT` | `5353` | 1 to 65535, the mDNS port |
| `--config` | all | `LANTERN_CONFIG` | none | path to a TOML file |
| `--hostname` | `publish` | `LANTERN_HOSTNAME` | `lantern` | a [host label](#arguments) |
| `--max-instances` | `browse` | `LANTERN_MAX_INSTANCES` | `256` | 1 to 4096 |
| `--timeout-ms` | `resolve` | `LANTERN_TIMEOUT_MS` | `3000` | 100 to 60000 |

The real mDNS port is 5353. Another `--port` gives you a private world that your operating system's own responder does not take part in, which is what the tests use.

### Arguments

- `INSTANCE` is the name people see, such as `Office printer`. 1 to 63 **bytes** of UTF-8, with no ASCII control characters (`0x00` to `0x1F`, and `0x7F`). Spaces and dots are allowed: it is one DNS label.
- `TYPE` is `_<service>._tcp` or `_<service>._udp`. The service name is 1 to 15 ASCII letters, digits and hyphens, with at least one letter, no hyphen at either end and no two in a row (RFC 6335). `browse` also accepts `_services._dns-sd._udp`, which lists the types.
- `PORT` is the service's port, 1 to 65535. `lantern` only advertises it; it does not listen on it.
- `TXT` is an attribute, `key=value` or just `key`. The key is one or more printable ASCII characters (`0x20` to `0x7E`) other than `=`. A key may be given once, ignoring case. One attribute is at most 255 bytes, and all of them with their length bytes at most 1300.
- A **host label** is 1 to 63 ASCII letters, digits and hyphens, with no hyphen at either end.

## Configuration

`--config` (or `LANTERN_CONFIG`) names a TOML file. No file is read unless one is named.

```toml
# lantern.toml
interface = "127.0.0.1"
port = 5353
hostname = "kitchen"
max_instances = 256
timeout_ms = 3000
```

Every key is optional, and each command ignores the ones it does not use. An unknown key, a wrong type or a value outside the allowed range is an error.

For each setting, the first present wins: **flag, environment variable, configuration file, default**.

## Protocol

### Overview

There is no server. Every host that wants to be found runs a **responder**, which answers for its own names. Every program that wants to find something runs a **querier**. Both use **UDP**, port **5353**, and the IPv4 multicast group **224.0.0.251**. A question is sent to the group; the answer is sent to the group too, so that everybody who cares learns it at once. Nobody greets anybody and there is no session.

`lantern` uses **one socket**: bound to `0.0.0.0` and the mDNS port with address and port reuse on, joined to the group on `--interface`, sending multicast out of that interface with an IP TTL of 255 (RFC 6762 section 11). Every message it sends comes from the mDNS port.

The **source port** of a received message says what kind of sender it is:

| Source port | Sender | A query from it is answered |
|---|---|---|
| the mDNS port | a full mDNS implementation | by [multicast](#answering-queries) |
| any other | an ordinary DNS tool such as `dig` | by [unicast](#legacy-unicast-responses), to that address and port |

### Names and records

All the names live under `local.`, a domain that only means something on the local link. One published service, instance `Web` of type `_http._tcp` on port 8080, host label `lantern`, has these records:

| Owner | Type | Data | TTL | Kind | Meaning |
|---|---|---|---|---|---|
| `_http._tcp.local.` | PTR | `Web._http._tcp.local.` | 4500 | shared | "there is an instance of this type" |
| `_services._dns-sd._udp.local.` | PTR | `_http._tcp.local.` | 4500 | shared | "this type exists" (RFC 6763 section 9) |
| `Web._http._tcp.local.` | SRV | 0 0 8080 `lantern.local.` | 120 | unique | where the instance is |
| `Web._http._tcp.local.` | TXT | `path=/` | 4500 | unique | more about it |
| `lantern.local.` | A | 127.0.0.1 (the `--interface` address) | 120 | unique | where the host is |

The three names are the **service name** (`_http._tcp.local.`), the **instance name** (`Web._http._tcp.local.`) and the **host name** (`lantern.local.`). This document calls them the three names, and the table's five records **your records**, in that order.

A **shared** record set may have members from many hosts: every web server adds its own PTR. A **unique** record set belongs to one owner, which must first make sure nobody else has it.

The instance name is one label, however many spaces and dots it holds: `Ann's files v1.2` is a single 16-byte label.

### Message format

The message is the DNS message of tutorial 31: a 12-byte header, then questions, answers, authority records and additional records. All numbers are unsigned and big-endian. What differs:

| Offset | Size | Field | In what you send | In what you receive |
|---|---|---|---|---|
| 0 | 2 | ID | 0, except in [legacy](#legacy-unicast-responses) responses | ignored |
| 2 | 2 | Flags | query `0x0000`, response `0x8400` (QR and AA) | see below |
| 4 | 2 | QDCOUNT | 0 in a response, except legacy | |
| 6 | 2 | ANCOUNT | | |
| 8 | 2 | NSCOUNT | used only by probes | |
| 10 | 2 | ARCOUNT | | |

On receipt, `0x8000` (QR) tells a query from a response, and a message with a non-zero **opcode** (`0x7800`) or **RCODE** (`0x000F`) is ignored. Every other flag bit is ignored (RFC 6762 section 18).

The top bit of the **class** field has a new meaning:

| Where | Top bit | Meaning |
|---|---|---|
| question | `0x8000` | QU: "you may answer by unicast". Never sent by `lantern`; ignored |
| record | `0x8000` | **cache-flush**: "this is the whole record set; drop older data" |

The class itself is the other 15 bits: 1 is IN. Questions of class 1 or 255 (ANY) are answered; others are ignored. `lantern` sets cache-flush on its unique records (SRV, TXT, A, NSEC) in multicast responses only: never on PTR, never in a query (including a probe's authority records or a known answer), never in a legacy response.

#### Record data

| Type | Number | Data |
|---|---|---|
| A | 1 | 4 bytes, an IPv4 address |
| PTR | 12 | a name |
| TXT | 16 | one or more strings, each a length byte and that many bytes |
| SRV | 33 | priority (2), weight (2), port (2), target (a name). `lantern` sends priority and weight 0 |
| NSEC | 47 | see below |
| ANY | 255 | question type only: every type |

A TXT record is never empty: with no attributes it is a single zero byte (RFC 6763 section 6.1).

An **NSEC** record here means "this name has these types and no others". It is DNS security's record, borrowed in a restricted form (RFC 6762 section 6.1):

| Part | Size | Value |
|---|---|---|
| next name | a name | the record's own owner name |
| window | 1 | 0 |
| length | 1 | number of bitmap bytes: the highest type divided by 8, plus 1 |
| bitmap | length | bit for type `t` is `0x80 >> (t % 8)` in byte `t / 8`. The NSEC bit itself is not set |

So "only A" is `00 01 40`, and "only TXT and SRV" is `00 05 00 00 80 00 40`.

#### Names and compression

Reading: names use labels and compression pointers exactly as in tutorial 31. Accept a pointer in a question name, an owner name, and in the data of PTR, SRV and NSEC. A pointer must point backwards, to a lower offset than the name or pointer before it; `01` and `10` length bytes are invalid. A name is at most 255 bytes with its final zero (RFC 6762 appendix C).

Comparing: ASCII letters match regardless of case. All other bytes must be equal.

Writing: use one rule, so that your messages are predictable:

> Find the **longest suffix** of the name (whole labels) already written earlier in the message, ignoring case. Write the labels before it, then a pointer to the **earliest** place that suffix was written. If there is none, write the whole name.

It applies to question names, owner names, PTR data, the SRV target and the NSEC next name. In a legacy response the SRV target and the NSEC next name are written in full (RFC 6762 section 18.14), though later names may still point into them.

### Framing

One datagram is one message. A datagram longer than **9000 bytes** is ignored (RFC 6762 section 17). Everything `lantern` sends fits in one datagram.

### What is ignored

A datagram is ignored whole, with no reply and at most a `debug` log line, when any of these is true:

- it is shorter than 12 or longer than 9000 bytes;
- its opcode or RCODE is not 0;
- it does not parse: the counts promise more than is there, bytes are left over, a name is invalid, RDLENGTH runs past the end, or the data of an A, PTR, SRV or TXT record does not exactly fill its RDLENGTH;
- it is a **response** whose source port is not the mDNS port (RFC 6762 section 6);
- `--interface` is a loopback address and the source address is not.

Records of types not in the table are skipped, not errors: `dig` sends an OPT record (type 41) with every query.

`lantern` hears its own multicasts. None of the rules below needs to know that: your own records are identical to your own records, and are never a conflict.

### Querying

#### `browse`

`browse` asks for PTR records of the service name, again and again:

- The first query goes out after a random delay of **20 to 120 ms**.
- The next follows **1 second** later, then 2 seconds, then 4, doubling up to **3600 seconds** (section 5.2).
- Each query has one question (service name, PTR, class 1) and, in its **answer** section, the **known answers**: every PTR in the cache whose remaining life is **at least half** of its TTL, with the remaining whole seconds, rounded down, as TTL (section 7.1). List them in the order first seen. If they would push the message past 1472 bytes, leave the rest out.

The first query for `_http._tcp`:

```text
Q: ID 0, flags 0x0000, 1 question
     _http._tcp.local. PTR IN
```

#### The browse cache

Take PTR records of class IN whose owner is the service name from the answer and additional sections of responses. The data must be one label followed by the service name (when listing types: two labels followed by `local.`); anything else is ignored. Never learn from a query: its answer section is another querier's memory.

| Event | Entry unknown | Entry known |
|---|---|---|
| PTR with TTL > 0 | add, print `+ <name>`; if the cache is full, log a warning and ignore | restart its life with the new TTL |
| PTR with TTL 0 (goodbye) | nothing | expire it **1 second** from now (section 10.1) |
| its life runs out | | remove, print `- <name>` |

Before an entry expires, ask again: when **80%, 85%, 90% and 95%** of its TTL has passed, each plus a random 0 to 2% of the TTL (section 5.2), send the usual query. A new TTL restarts this schedule. These queries are extra and do not disturb the doubling one.

#### `resolve`

`resolve` first waits 20 to 120 ms, then sends one query with two questions, both about the instance name: SRV, then TXT.

```text
Q: ID 0, flags 0x0000, 2 questions
     Web._http._tcp.local. SRV IN
     Web._http._tcp.local. TXT IN
```

- It reads records from the answer and additional sections of every response, its queries' or not. In one message, handle SRV before A. Records with TTL 0 are ignored.
- Of several SRV records, keep one with the lowest priority.
- As soon as it knows the SRV target but no address for it, it sends a query for the target's A record.
- While something is missing, it asks again for what is missing **1 second** after the first query, then 2 seconds after that, doubling. The order of questions is SRV, TXT, A.
- When SRV, TXT and at least one address are known, it prints them and exits. At the timeout it prints what it has if that includes SRV and an address; otherwise it fails.

### Publishing

A publisher goes through these states:

```text
            start
              |
              v
  +------> PROBING ----- conflicting response: rename, probe again
  |           |  \------ lost tiebreak: wait 1 s, probe again
  |           | 250 ms after the third probe
  |           v
  |       ANNOUNCING --- two announcements, 1 s apart
  |           |
  |           v
  +------- PUBLISHED --- Ctrl-C: goodbye, exit
   conflicting response
```

ANNOUNCING and PUBLISHED answer queries. PROBING does not: the names are not yours yet.

#### Probing

Before using the instance name and the host name, ask whether anybody else has them (section 8.1):

1. Wait a random **0 to 250 ms**.
2. Send a **probe** three times, **250 ms** apart.
3. If **250 ms** after the third probe no conflict has arrived, announce.

A probe is a query with two questions (instance name, ANY) and (host name, ANY), and in the **authority** section the records you intend to own: SRV, TXT and A, in that order, without the cache-flush bit.

A response **conflicts** with probing when its answer or additional section holds a record with TTL above 0 whose owner is your instance name or host name, whose type is not NSEC, and which is not identical (same type and data) to one of your records of that name. Then choose a new name for whatever collided, and probe again from step 1:

| Name | First new name | Then |
|---|---|---|
| instance `Web` | `Web (2)` | `Web (3)`, ... |
| host `lantern` | `lantern-2` | `lantern-3`, ... |

The number is added to the name you were given; cut that name, at a character boundary, so that the result fits in 63 bytes. If both names collided, rename both.

After **15** conflicts within **10 seconds**, wait **5 seconds** before each further attempt (section 8.1).

#### Simultaneous probes

Two hosts may probe for one name at the same moment, and neither has anything to answer. The probe of the other carries what it wants in its authority section, so compare (section 8.2). This applies to a query received while probing whose authority section has records for your instance name or host name.

For each such name, sort **your** proposed records and **theirs** by class (without the cache-flush bit), then type, then data as unsigned bytes with names written out in full. Compare the two lists record by record: the first difference decides, and if one list is a prefix of the other, the longer one is later. **The lexicographically later data wins.**

- Theirs is later: you lose. Wait **1 second**, then send your three probes again, with the same name.
- Yours is later, or they are identical: carry on.

If they really do own the name, they will answer your next round with a response, and you rename.

For example, TXT (16) sorts before SRV (33), so the TXT strings are compared first; if equal, the SRV data decides, and a higher port number is later.

#### Announcing

Send all five records as an unsolicited response, then once more **1 second** later (section 8.3). After the first, print to standard output:

```text
published Web on lantern.local.:8080
```

#### Answering queries

This is for queries from the mDNS port. A record **answers** a question when the owner matches, the class matches, and the type matches or the question's type is ANY. Put into the answer section every one of your records that answers any question, each once, in the order of the [table](#names-and-records), followed by NSEC records.

A question about your instance or host name for a type it does not have is answered with its **NSEC** record, TTL 120, in the answer section: instance name `TXT SRV`, host name `A`. Names that are not yours get no answer at all, never an error response.

Then add to the **additional** section, leaving out whatever is already an answer (RFC 6763 section 12, RFC 6762 section 6.1):

| Because the answers hold | Add |
|---|---|
| the service PTR | SRV, TXT, A |
| the SRV record | A |
| the host name's NSEC | A |
| the A record, asked for by type A | the host name's NSEC |

Additional records are sent in the order SRV, TXT, A, NSEC.

Three rules decide whether and when the response goes out:

1. **Known answers** (section 7.1). If the query's answer section holds one of your records (same name, type, class and data) with a TTL at least **half** of yours, leave that record out. If no answer remains, send nothing.
2. **Rate** (section 6). Do not multicast a record **as an answer** if you multicast it as an answer less than **1 second** ago; leave it out. When the query is a probe (it has authority records) the interval is **250 ms**. Additional records are not limited.
3. **Delay** (section 6). If an answer is a shared record (a PTR), wait a random **20 to 120 ms**, so that many hosts do not all speak at once. Otherwise answer at once.

#### Legacy unicast responses

A query from another port gets one unicast response, sent at once, to the address and port it came from (section 6.7):

- the query's ID, flags `0x8400`, and the query's questions, all of them;
- the same answer and additional records, with TTL **10** at most, without the cache-flush bit;
- the SRV target and NSEC next name written in full;
- no rate limit, no delay.

If there is nothing to answer, send nothing.

#### Conflicts after publishing

A response holding, for your instance or host name, a record of a type you own there (SRV, TXT; A) with **different** data and a TTL above 0 means that someone else believes the name is theirs. Go back to probing with the same names (section 9). If they defend it, the probe will find out and you rename. The second time round, `published` is printed again.

#### Defending a goodbye

Another program on your machine may own records identical to yours: the same host A record, or the same type PTR. When it leaves, it says goodbye to them. If a response holds a record identical to one of yours with a TTL **less than half** of yours, send that record again at once, in an announcement of just the affected records, without the rate limit (section 6.6).

#### Goodbye

On Ctrl-C, a publisher that has sent an announcement sends one more with every TTL set to 0, then exits (section 10.1). A publisher still probing just exits.

### Timing

| What | Value |
|---|---|
| Delay before the first probe | 0 to 250 ms |
| Between probes, and after the last | 250 ms |
| Wait after losing a tiebreak | 1 s |
| Wait after too many conflicts | 5 s |
| Between announcements | 1 s |
| Delay of a shared answer | 20 to 120 ms |
| Rate limit per record | 1 s; 250 ms against a probe |
| First query | after 20 to 120 ms |
| Query repeats | 1 s, doubling to 3600 s |
| Life after a goodbye | 1 s |

Nothing is acknowledged or retransmitted otherwise. UDP may lose or reorder any message; the repeats repair it.

### Example sessions

`Q` is a querier, `P` a publisher of `Web`, `→` multicast to 224.0.0.251:5353.

```text
P →  : probe   Web._http._tcp.local. ANY, lantern.local. ANY; authority SRV TXT A
P →  : probe   (250 ms later)
P →  : probe   (250 ms later)
P →  : response PTR PTR SRV TXT A            (250 ms later: announce)
P →  : response PTR PTR SRV TXT A            (1 s later)
Q →  : query    _http._tcp.local. PTR
P →  : response PTR; additional SRV TXT A    (after 20-120 ms)
Q →  : query    _http._tcp.local. PTR; known answer PTR
                                             (P says nothing)
Q →  : query    Web._http._tcp.local. SRV, TXT
P →  : response SRV TXT; additional A
P →  : response PTR PTR SRV TXT A, all TTL 0 (Ctrl-C)
```

#### The browse query, byte by byte

```text
00000000: 0000 0000 0001 0000 0000 0000 055f 6874  ............._ht
00000010: 7470 045f 7463 7005 6c6f 6361 6c00 000c  tp._tcp.local...
00000020: 0001                                     ..
```

| Offset | Size | Field | Bytes |
|---|---|---|---|
| 0 | 2 | ID | `00 00` |
| 2 | 2 | flags | `00 00`, a query |
| 4 | 8 | counts | 1 question, no records |
| 12 | 18 | name | `05 _http`, `04 _tcp`, `05 local`, `00` |
| 30 | 2 | type | `00 0c` PTR |
| 32 | 2 | class | `00 01` IN |

#### An announcement

146 bytes: all five records.

```text
00000000: 0000 8400 0000 0005 0000 0000 055f 6874  ............._ht
00000010: 7470 045f 7463 7005 6c6f 6361 6c00 000c  tp._tcp.local...
00000020: 0001 0000 1194 0006 0357 6562 c00c 095f  .........Web..._
00000030: 7365 7276 6963 6573 075f 646e 732d 7364  services._dns-sd
00000040: 045f 7564 70c0 1700 0c00 0100 0011 9400  ._udp...........
00000050: 02c0 0cc0 2800 2180 0100 0000 7800 1000  ....(.!.....x...
00000060: 0000 001f 9007 6c61 6e74 6572 6ec0 17c0  ......lantern...
00000070: 2800 1080 0100 0011 9400 0706 7061 7468  (...........path
00000080: 3d2f c065 0001 8001 0000 0078 0004 7f00  =/.e.......x....
00000090: 0001                                     ..
```

| Offset | Field | Bytes |
|---|---|---|
| 0 | header | ID 0, flags `84 00`, 0 questions, 5 answers |
| 12 | owner `_http._tcp.local.` | as in the query |
| 30 | PTR, class 1, TTL 4500, length 6 | `00 0c 00 01 00 00 11 94 00 06` |
| 40 | data | `03 Web`, `c0 0c` (the owner): the instance name, at offset 40 |
| 46 | owner `_services._dns-sd._udp.local.` | three labels, `c0 17` (`local` at 23) |
| 71 | PTR, class 1, TTL 4500, length 2 | |
| 81 | data | `c0 0c`: `_http._tcp.local.` |
| 83 | owner `c0 28` | offset 40, the instance name |
| 85 | SRV, class `80 01` (cache-flush), TTL 120, length 16 | |
| 95 | priority, weight, port | `00 00 00 00 1f 90` = 0, 0, 8080 |
| 101 | target | `07 lantern`, `c0 17`: the host name, at offset 101 |
| 111 | owner `c0 28` | |
| 113 | TXT, `80 01`, TTL 4500, length 7 | |
| 123 | data | `06 path=/` |
| 130 | owner `c0 65` | offset 101, the host name |
| 132 | A, `80 01`, TTL 120, length 4 | |
| 142 | address | `7f 00 00 01` |

A goodbye is the same message with all five TTL fields zero.

#### A probe

107 bytes.

```text
00000000: 0000 0000 0002 0000 0003 0000 0357 6562  .............Web
00000010: 055f 6874 7470 045f 7463 7005 6c6f 6361  ._http._tcp.loca
00000020: 6c00 00ff 0001 076c 616e 7465 726e c01b  l......lantern..
00000030: 00ff 0001 c00c 0021 0001 0000 0078 0008  .......!.....x..
00000040: 0000 0000 1f90 c026 c00c 0010 0001 0000  .......&........
00000050: 1194 0007 0670 6174 683d 2fc0 2600 0100  .....path=/.&...
00000060: 0100 0000 7800 047f 0000 01              ....x......
```

| Offset | Field | Bytes |
|---|---|---|
| 0 | header | flags 0, 2 questions, 0 answers, 3 authority records |
| 12 | question 1 name | the instance name; `local` is at offset 27 (`1b`) |
| 34 | type, class | `00 ff` ANY, `00 01` |
| 38 | question 2 name | `07 lantern`, `c0 1b`: the host name, at offset 38 (`26`) |
| 48 | type, class | `00 ff 00 01` |
| 52 | SRV | owner `c0 0c`, class `00 01` (no cache-flush), TTL 120, length 8: 0, 0, 8080, target `c0 26` |
| 72 | TXT | owner `c0 0c`, TTL 4500, `06 path=/` |
| 91 | A | owner `c0 26`, TTL 120, `7f 00 00 01` |

#### An answer to a browser

109 bytes: the PTR as answer, SRV, TXT and A as additional records.

```text
00000000: 0000 8400 0000 0001 0000 0003 055f 6874  ............._ht
00000010: 7470 045f 7463 7005 6c6f 6361 6c00 000c  tp._tcp.local...
00000020: 0001 0000 1194 0006 0357 6562 c00c c028  .........Web...(
00000030: 0021 8001 0000 0078 0010 0000 0000 1f90  .!.....x........
00000040: 076c 616e 7465 726e c017 c028 0010 8001  .lantern...(....
00000050: 0000 1194 0007 0670 6174 683d 2fc0 4000  .......path=/.@.
00000060: 0180 0100 0000 7800 047f 0000 01         ......x......
```

#### Negative answers

`lantern.local. AAAA` gets the host's NSEC, and its A record as an additional:

```text
00000000: 0000 8400 0000 0001 0000 0001 076c 616e  .............lan
00000010: 7465 726e 056c 6f63 616c 0000 2f80 0100  tern.local../...
00000020: 0000 7800 05c0 0c00 0140 c00c 0001 8001  ..x......@......
00000030: 0000 0078 0004 7f00 0001                 ...x......
```

| Offset | Field | Bytes |
|---|---|---|
| 12 | owner | `lantern.local.` |
| 27 | NSEC, `80 01`, TTL 120, length 5 | `00 2f 80 01 00 00 00 78 00 05` |
| 37 | next name | `c0 0c`, the owner |
| 39 | window, length, bitmap | `00 01 40`: only type 1 |
| 42 | additional A | `c0 0c`, then as before |

`Web._http._tcp.local. A` gets the instance's NSEC, with no additional record:

```text
00000000: 0000 8400 0000 0001 0000 0000 0357 6562  .............Web
00000010: 055f 6874 7470 045f 7463 7005 6c6f 6361  ._http._tcp.loca
00000020: 6c00 002f 8001 0000 0078 0009 c00c 0005  l../.....x......
00000030: 0000 8000 40                             ....@
```

#### A legacy response

The reply to `dig`'s query for `_http._tcp.local. PTR` with ID `0x1234`. 120 bytes.

```text
00000000: 1234 8400 0001 0001 0000 0003 055f 6874  .4..........._ht
00000010: 7470 045f 7463 7005 6c6f 6361 6c00 000c  tp._tcp.local...
00000020: 0001 c00c 000c 0001 0000 000a 0006 0357  ...............W
00000030: 6562 c00c c02e 0021 0001 0000 000a 0015  eb.....!........
00000040: 0000 0000 1f90 076c 616e 7465 726e 056c  .......lantern.l
00000050: 6f63 616c 00c0 2e00 1000 0100 0000 0a00  ocal............
00000060: 0706 7061 7468 3d2f c046 0001 0001 0000  ..path=/.F......
00000070: 000a 0004 7f00 0001                      ........
```

The ID and question are copied, every TTL is 10, no class has its top bit set, and the SRV target at offset 70 is written in full.

### Error and edge-case examples

| Datagram | What happens |
|---|---|
| 11 bytes of anything | ignored: shorter than a header |
| header `0000 8400 0000 0001 0000 0000` and nothing else | ignored: the answer it promises is missing |
| a name `c0 0c` at offset 12 (points at itself) | ignored: pointers must go backwards |
| a response with flags `0x8403` (RCODE 3) or `0xac00` (opcode 5) | ignored |
| a response sent from port 40000 | ignored |
| a query for `nobody._http._tcp.local. SRV` | no reply: not your name, and no error is sent |
| a query with class `0x8001` | answered as class 1, by multicast |
| a query with an OPT record | the OPT record is skipped |
| a PTR in the **answer section of a query** | nothing is learned |

**Delivery.** UDP never splits a message across reads and never joins two: each datagram is parsed by itself, and two that arrive close together are both handled, one after the other. A message cut in two is two invalid datagrams. Several **questions** in one message are answered in one response:

```text
Q: query    lantern.local. A, Web._http._tcp.local. TXT
P: response TXT, A; additional lantern.local. NSEC
```

## Output

`browse` prints `+ <name>` or `- <name>`, one per line, written at once. `<name>` is the instance label, or for `_services._dns-sd._udp` the type, such as `_http._tcp`.

```text
+ Web
+ Ann's files v1.2
- Web
```

`resolve` prints, in this order:

```text
name Web
host lantern.local.
address 127.0.0.1
port 8080
txt path=/
```

One `address` line per address, sorted as numbers. One `txt` line per attribute in record order, skipping empty strings, strings that start with `=`, and later repeats of a key, ignoring case (RFC 6763 section 6.4). `name` is the instance as you typed it.

`publish` prints the `published` line.

**Anything from the network is untrusted.** In printed names, `\` is written `\\`, a `.` inside a host label `\.`, and each byte of a control character (ASCII or U+0080 to U+009F) or of invalid UTF-8 as `\DDD`, three decimal digits. In `txt` lines, `\` is `\\` and every byte outside `0x20` to `0x7E` is `\DDD`.

## Behavior

- **R1.** `--help` lists `publish`, `browse` and `resolve`, and `--version` names the program. Both exit with status 0.
- **R2.** Invalid arguments are exit status 2: no command, an unknown flag, a bad instance, type, port, TXT attribute or host label, or a bad `--interface`.
- **R3.** `browse` sends the [query](#browse) from the mDNS port to the group on the interface.
- **R4.** `browse` prints `+` once for each new instance in a response, from either record section, ignoring the case of names when deciding what is new.
- **R5.** Every command [ignores](#what-is-ignored) invalid datagrams and keeps running, and `browse` learns nothing from queries.
- **R6.** `browse` repeats its query after 1 s, then doubling.
- **R7.** Its queries carry the known answers with at least half their life left.
- **R8.** A goodbye removes an entry 1 s later unless the record comes back first; an entry also goes when its TTL runs out. Both print `-`.
- **R9.** `browse` queries again when 80 to 95% of an entry's TTL has passed.
- **R10.** `browse _services._dns-sd._udp` lists types.
- **R11.** The browse cache holds at most `max_instances` entries.
- **R12.** `resolve` sends the SRV and TXT questions, then an A question if needed.
- **R13.** `resolve` retransmits what is missing, and fails with status 1 at the timeout.
- **R14.** `resolve` prints the [output](#output), safely escaped.
- **R15.** `publish` probes three times, with the message and timing in [Probing](#probing).
- **R16.** It then announces twice and prints `published`.
- **R17.** On Ctrl-C it sends a goodbye if it had announced, and exits with status 0.
- **R18.** It answers [queries](#answering-queries) with the records and additional records given.
- **R19.** It sends NSEC for types its unique names do not have, and nothing for names that are not its own.
- **R20.** It suppresses known answers and limits the rate.
- **R21.** It answers [legacy queries](#legacy-unicast-responses) by unicast.
- **R22.** A conflict while probing renames the instance or host. Identical records are no conflict.
- **R23.** While published, it defends its names against probes, probes again after a conflicting response, and re-sends records whose goodbye it hears.
- **R24.** It breaks ties between simultaneous probes, and slows down after 15 conflicts in 10 s.
- **R25.** Settings follow the precedence and validation in [Configuration](#configuration).
- **R26.** Data goes to stdout; logs go to stderr, at level `info` for `publish` and `warn` for the others unless `RUST_LOG` says otherwise. After joining the group, `publish` logs `listening on 224.0.0.251:<port> via <interface>`. A closed stdout is not a panic.

## Limits and timeouts

| Limit | Value |
|---|---|
| Datagram accepted | 9000 bytes |
| Name | 255 bytes; label 63 |
| Browse cache | `max_instances`, default 256 |
| Addresses kept by `resolve` | 16 |
| TXT published | 1300 bytes |
| Conflicts before slowing down | 15 in 10 s |

Every wait has a timer. Memory does not grow with the number of datagrams received.

## Errors and exit codes

| Status | Meaning | Examples |
|---|---|---|
| 0 | Success | `resolve` printed the service; Ctrl-C |
| 1 | The network failed or nothing was found | the interface is not this machine's; `resolve` timed out |
| 2 | Bad arguments or configuration | unknown flag, bad type, a named file that is unreadable or wrong |

Errors go to stderr and say what was being attempted. A failure to send or receive one datagram is logged, and the program carries on.

## Acceptance criteria

1. `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` pass.
2. `cargo run -p draugr-harness -- 54 --bin <path>` passes every stage.
3. `dig @127.0.0.1 -p <port>` reads your PTR, SRV, TXT and A records.
4. A `browse` and a `publish` on one machine find each other, and the `-` line appears when the publisher is interrupted.
5. Every datagram is sent with IP TTL 255 (check with `tcpdump -v`).
