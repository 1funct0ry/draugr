# 43. SNMP agent and manager: specification

## Scope

You build one program, `ratatosk`, that speaks the **Simple Network Management Protocol**, version **SNMPv2c**, from three sides:

- an **agent**, which runs on the thing being managed and answers questions about it,
- a **manager**, which asks those questions (`get`, `next`, `bulk`, `walk`, `set`),
- a **notification receiver** (`listen`), which hears the agent speak unprompted.

It also has a `decode` command that prints the structure of any encoded value, which you will use to inspect your own bytes.

SNMPv2c is the message wrapper of [RFC 1901](https://www.rfc-editor.org/rfc/rfc1901) around the operations of [RFC 3416](https://www.rfc-editor.org/rfc/rfc3416). It travels over UDP ([RFC 3417](https://www.rfc-editor.org/rfc/rfc3417)), is encoded with ASN.1 **Basic Encoding Rules** (BER, ITU-T X.690), uses the data types of [RFC 2578](https://www.rfc-editor.org/rfc/rfc2578), and takes some objects from [RFC 3418](https://www.rfc-editor.org/rfc/rfc3418). You do not need to open any of them to do the tutorial.

**Implemented:** the BER subset SNMP uses, object identifiers, all SNMPv2 data types, GetRequest, GetNextRequest, GetBulkRequest, SetRequest, Response, SNMPv2-Trap, InformRequest (receiving), read and write communities, the `system` group and some of the `snmp` group.

**Left out:**

- **SNMPv1** and **SNMPv3**. Version 3 adds real authentication and encryption.
- **MIB files.** Objects are named by numbers, not names such as `sysDescr.0`.
- **Sending InformRequest**, proxies, and the Report PDU.
- **Row creation and deletion**, MIB views, `snmpEnableAuthenTraps`, `sysORTable`.
- **IPv6.**

The RFCs define what goes over the network. The command line, output format, configuration, limits and several choices where the RFCs leave room are this tutorial's own rules, so that replies can be compared byte for byte.

> A community string is a password sent in clear text. SNMPv2c gives no real security. Keep the agent on `127.0.0.1`.

## Command line

```text
ratatosk decode <HEX>...
ratatosk agent  [--host <IP>] [--port <PORT>] [--community <S>] [--write-community <S>]
                [--max-message <BYTES>] [--trap <HOST:PORT>]... [--trap-community <S>]
                [--auth-traps] [--config <FILE>]
ratatosk get    [client flags] <OID>...
ratatosk next   [client flags] <OID>...
ratatosk bulk   [client flags] [--non-repeaters <N>] [--max-repetitions <M>] <OID>...
ratatosk walk   [client flags] [--max-repetitions <M>] <OID>
ratatosk set    [client flags] (<OID> <TYPE> <VALUE>)...
ratatosk listen [--host <IP>] [--port <PORT>] [--community <S>] [--config <FILE>]
ratatosk --help | --version

client flags: [--host <HOST>] [--port <PORT>] [--community <S>]
              [--timeout-ms <MS>] [--retries <N>] [--config <FILE>]
```

| Flag | Commands | Environment variable | Default | Allowed |
|---|---|---|---|---|
| `--host` | all but `decode` | `RATATOSK_HOST` | `127.0.0.1` | agent, listen: an IPv4 address. Client commands: an IPv4 address or host name |
| `--port` | agent, client | `RATATOSK_PORT` | `1161` | 1 to 65535 |
| `--port` | `listen` | `RATATOSK_PORT` | `1162` | 1 to 65535 |
| `--community` | all but `decode` | `RATATOSK_COMMUNITY` | `public` | 1 to 64 bytes |
| `--write-community` | `agent` | `RATATOSK_WRITE_COMMUNITY` | none: nothing may be set | 1 to 64 bytes |
| `--config` | all but `decode` | `RATATOSK_CONFIG` | none | path to a TOML file |
| `--max-message` | `agent` | none | `1472` | 484 to 65507 |
| `--trap` | `agent` | none | none | `HOST:PORT`; repeat for up to 8 receivers |
| `--trap-community` | `agent` | none | `public` | 1 to 64 bytes |
| `--auth-traps` | `agent` | none | off | |
| `--timeout-ms` | client | none | `1000` | 50 to 60000, the wait for one reply |
| `--retries` | client | none | `1` | 0 to 10 |
| `--non-repeaters` | `bulk` | none | `0` | 0 to 2147483647 |
| `--max-repetitions` | `bulk` | none | `10` | 0 to 2147483647 |
| `--max-repetitions` | `walk` | none | `0`: use GetNext | 0 to 1000 |

The standard SNMP ports are 161 (agent) and 162 (notifications). Both need administrator rights, so the defaults here are 1161 and 1162.

To use `set`, pass the agent's write community as `--community`.

### Object identifiers on the command line

An **object identifier** (OID) names one thing in a tree. It is written as numbers joined by dots: `1.3.6.1.2.1.1.1.0`. One leading dot is allowed and ignored. There are at least 2 and at most 128 numbers, each 0 to 4294967295. The first is 0, 1 or 2. When the first is 0 or 1, the second is at most 39; when it is 2, the second is at most 4294967215.

### Set types

| `TYPE` | Data type | `VALUE` |
|---|---|---|
| `i` | INTEGER | -2147483648 to 2147483647 |
| `u` | Gauge32 | 0 to 4294967295 |
| `t` | TimeTicks | 0 to 4294967295 |
| `a` | IpAddress | a dotted IPv4 address |
| `o` | OBJECT IDENTIFIER | an OID |
| `s` | OCTET STRING | the bytes of the argument |
| `x` | OCTET STRING | pairs of hexadecimal digits, spaces allowed |

### Value output

Every command that shows a value uses these forms:

| Value | Printed as |
|---|---|
| INTEGER | `INTEGER: -5` |
| OCTET STRING with every byte in `0x20` to `0x7E`, or empty | `STRING: "lab"`, with `"` and `\` escaped by a `\` |
| any other OCTET STRING | `Hex: 00 0a ff` |
| NULL | `NULL` |
| OBJECT IDENTIFIER | `OID: 1.3.6.1` |
| IpAddress | `IpAddress: 192.0.2.1` |
| Counter32, Gauge32, TimeTicks, Counter64 | `Counter32: 7`, `Gauge32: 7`, `TimeTicks: 7`, `Counter64: 7` |
| Opaque | `Opaque: 9f 78 04`, or `Opaque:` if empty |
| the three exceptions | `noSuchObject`, `noSuchInstance`, `endOfMibView` |

A **variable binding** (a name with a value) is printed as `<oid> = <value>` on one line. A stranger's bytes never reach your terminal unescaped.

### `decode`

`decode` takes hexadecimal digits in one or more arguments. Spaces and `:` are ignored. It decodes exactly one BER value and prints it, indenting the contents of a constructed value by two spaces:

```console
$ ratatosk decode 30 0c 06 08 2b 06 01 02 01 01 05 00 05 00
SEQUENCE
  OID: 1.3.6.1.2.1.1.5.0
  NULL
```

Constructed values print as their name alone: `SEQUENCE`, `GetRequest`, `GetNextRequest`, `Response`, `SetRequest`, `GetBulkRequest`, `InformRequest`, `SNMPv2-Trap`, `Report`. Primitive values print as in the table above.

If the bytes are not valid under the rules of [Message format](#message-format), `decode` prints nothing on stdout, writes a message containing `bad BER` to stderr and exits 1. If the argument is not an even number of hexadecimal digits, or there are none, it exits 2.

### Output of the client commands

Each variable binding of the reply, one per line, in the order received. `walk` prints only the bindings inside the tree it was asked about. Standard output holds nothing else.

### Output of `listen`

For each notification it accepts, a heading line and then one line per variable binding, flushed at once:

```text
TRAP from 127.0.0.1
1.3.6.1.2.1.1.3.0 = TimeTicks: 0
1.3.6.1.6.3.1.1.4.1.0 = OID: 1.3.6.1.6.3.1.1.5.1
```

The heading is `TRAP from <ip>` or `INFORM from <ip>`.

### Logs

`agent` and `listen` log `listening on <address>:<port>` at `info` once the socket is bound. All logs and errors go to stderr. `RUST_LOG` controls logging; without it the level is `info`.

## Configuration

`--config` (or `RATATOSK_CONFIG`) names a TOML file. No file is read unless one is named.

```toml
# ratatosk.toml
[agent]
host = "127.0.0.1"
port = 1161
community = "public"
write_community = "private"
max_message = 1472
traps = ["127.0.0.1:1162"]
trap_community = "public"
auth_traps = false
description = "ratatosk SNMP agent"
contact = "ops@example.com"
name = "lab-router"
location = "rack 4"

[[agent.objects]]
oid = "1.3.6.1.4.1.32473.2.1.0"
type = "integer"
value = 42
writable = true

[manager]
host = "127.0.0.1"
port = 1161
community = "public"
timeout_ms = 1000
retries = 1

[listen]
host = "127.0.0.1"
port = 1162
community = "public"
```

`agent` uses `[agent]`, the client commands use `[manager]`, and `listen` uses `[listen]`. Every table and key is optional, except that each entry of `agent.objects` needs `oid`, `type` and `value` (`writable` defaults to `false`). An unknown table or key, a wrong type or a value outside the allowed range is an error that names the key.

For each setting, the first present wins: **flag, environment variable, configuration file, default**. If any `--trap` is given, the file's `traps` are ignored. `--auth-traps` or `auth_traps = true` turns the traps on.

`description`, `contact`, `name` and `location` are at most 255 bytes, each in `0x20` to `0x7E`.

### Object entries

| `type` | `value` |
|---|---|
| `integer` | a TOML integer, -2147483648 to 2147483647 |
| `counter32`, `gauge32`, `timeticks` | a TOML integer, 0 to 4294967295 |
| `counter64` | a TOML integer, 0 or more |
| `string` | a TOML string of at most 255 bytes |
| `hex` | a string of hexadecimal pairs, at most 255 bytes; an OCTET STRING |
| `oid` | a string holding an OID |
| `ipaddress` | a string holding an IPv4 address |

There are at most 1000 entries. No OID may appear twice or equal a [built-in object](#built-in-objects). Entries that share their **object** (the OID without its last number) must have the same data type; `string` and `hex` are the same type.

## Protocol

### Overview

A **manager** sends a request to an **agent**; the agent sends back one **response** carrying the same **request-id**. An agent may also send a **notification** to a receiver. There is no connection, greeting or session. Each message is one UDP datagram.

The data an agent offers is a flat, sorted list of **instances**, each an OID with a value. The tree shape comes only from the numbers. A manager reads one instance by its exact name, or walks the list by asking "what comes after this OID?".

A message carries a **community**, a byte string. The agent accepts a message only if it knows the community, and lets only the write community change things.

### Message format

#### Tag, length, value

Every piece of a message is a **TLV**: one **tag** byte saying what it is, a **length**, and that many bytes of **contents**. A **constructed** value contains further TLVs, one after another; a **primitive** value contains plain bytes.

**Length.** Below 128, one byte holds it (the *short form*): `05`. Otherwise the first byte is `0x80` plus the number of length bytes that follow, big-endian (the *long form*): 201 is `81 c9`, 1000 is `82 03 e8`.

- Encoders here write the shortest form.
- Decoders accept a long form with leading zeros, such as `82 00 39`, with at most 4 length bytes.
- The byte `80` alone means "indefinite length". SNMP forbids it.
- A length that runs past the end of the datagram, or past the end of the enclosing value, is an error.

#### Tags

The top two bits of a tag give its class, the next bit says constructed, and the low five bits are a number. This tutorial only needs whole bytes:

| Tag | Name | Form | Contents |
|---|---|---|---|
| `02` | INTEGER | primitive | two's complement, big-endian |
| `04` | OCTET STRING | primitive | any bytes |
| `05` | NULL | primitive | empty |
| `06` | OBJECT IDENTIFIER | primitive | see below |
| `30` | SEQUENCE | constructed | TLVs |
| `40` | IpAddress | primitive | 4 bytes |
| `41` | Counter32 | primitive | unsigned, 32 bits |
| `42` | Gauge32 (also Unsigned32) | primitive | unsigned, 32 bits |
| `43` | TimeTicks | primitive | unsigned, 32 bits, hundredths of a second |
| `44` | Opaque | primitive | any bytes |
| `46` | Counter64 | primitive | unsigned, 64 bits |
| `80` | noSuchObject | primitive | empty |
| `81` | noSuchInstance | primitive | empty |
| `82` | endOfMibView | primitive | empty |
| `a0` | GetRequest | constructed | PDU fields |
| `a1` | GetNextRequest | constructed | PDU fields |
| `a2` | Response | constructed | PDU fields |
| `a3` | SetRequest | constructed | PDU fields |
| `a5` | GetBulkRequest | constructed | PDU fields |
| `a6` | InformRequest | constructed | PDU fields |
| `a7` | SNMPv2-Trap | constructed | PDU fields |
| `a8` | Report | constructed | PDU fields |

Any other tag is an error, including a tag whose low five bits are all ones (the multi-byte tag form) and `a4` (the SNMPv1 trap).

#### Integers

Contents are 1 or more bytes, two's complement: the top bit of the first byte is the sign. Encoders write as few bytes as possible:

| Value | Bytes |
|---|---|
| 0 | `02 01 00` |
| 127 | `02 01 7f` |
| 128 | `02 02 00 80` |
| -1 | `02 01 ff` |
| -129 | `02 02 ff 7f` |
| 2147483647 | `02 04 7f ff ff ff` |

The unsigned types use the same rule, so a large value needs a leading zero: Counter32 4294967295 is `41 05 00 ff ff ff ff`.

Decoders accept unnecessary leading bytes (`02 02 00 05` is 5), up to 9 contents bytes. Empty contents, a value out of the type's range, and a negative value in an unsigned type are errors. INTEGER has the range of a signed 32-bit number.

#### Object identifiers

The first two numbers `X.Y` are combined into one number, `40 * X + Y`. That number and each later number (each a **sub-identifier**) is written in **base 128**, most significant group first, with the top bit set on every byte except the last of the group.

```text
1.3.6.1.4.1.32473      1.3 -> 43 = 2b
                       32473 = 1*16384 + 125*128 + 89 -> 81 fd 59
06 08 2b 06 01 04 01 81 fd 59

2.999.3                40*2 + 999 = 1079 = 8*128 + 55 -> 88 37
06 03 88 37 03
```

To decode the first sub-identifier `v`: `X` is 0 if `v < 40`, 1 if `v < 80`, otherwise 2, and `Y = v - 40 * X`.

Errors: empty contents; a sub-identifier that begins with the byte `80` (a useless leading zero group); contents that end while the top bit is set; a sub-identifier above 4294967295 (the first one too); more than 128 numbers.

#### Limits on structure

`IpAddress` must have 4 bytes. NULL and the three exceptions must be empty. Constructed values may be nested at most 16 deep, the outermost counting as 1.

#### The message

```text
Message ::= SEQUENCE {
    version    INTEGER,          -- 1 means SNMPv2c
    community  OCTET STRING,
    data       PDU
}

PDU      ::= [tag] { request-id INTEGER, error-status INTEGER,
                     error-index INTEGER, variable-bindings VarBindList }
BulkPDU  ::= [a5]  { request-id INTEGER, non-repeaters INTEGER,
                     max-repetitions INTEGER, variable-bindings VarBindList }

VarBindList ::= SEQUENCE of VarBind
VarBind     ::= SEQUENCE { name OBJECT IDENTIFIER, value }
```

`value` is any of the primitive types above, including NULL and the exceptions. In a request that only reads, it is NULL and is ignored, whatever it is.

A **request-id** is a signed 32-bit number that the sender chooses. (The text of RFC 3416 prints a smaller range; that is a known erratum.)

An annotated GetRequest for `sysDescr.0` with request-id `0x1234`:

```text
30 27                                SEQUENCE, 39 bytes           the Message
   02 01 01                          INTEGER 1                    version: SNMPv2c
   04 06 70 75 62 6c 69 63           OCTET STRING "public"        community
   a0 1a                             [0], 26 bytes                GetRequest
      02 02 12 34                    INTEGER 4660                 request-id
      02 01 00                       INTEGER 0                    error-status
      02 01 00                       INTEGER 0                    error-index
      30 0e                          SEQUENCE, 14 bytes           variable-bindings
         30 0c                       SEQUENCE, 12 bytes           VarBind
            06 08 2b 06 01 02 01 01 01 00                         name 1.3.6.1.2.1.1.1.0
            05 00                    NULL                         value
```

and the Response:

```text
30 3a
   02 01 01
   04 06 70 75 62 6c 69 63
   a2 2d                             Response, 45 bytes
      02 02 12 34                    the same request-id
      02 01 00                       noError
      02 01 00
      30 21
         30 1f
            06 08 2b 06 01 02 01 01 01 00
            04 13 72 61 74 61 74 6f 73 6b 20 53 4e 4d 50 20 61 67 65 6e 74
                                     OCTET STRING "ratatosk SNMP agent"
```

### Framing

One datagram holds exactly one Message. Nothing may follow it: **two messages in one datagram** are an error, not two requests. A message cannot be split over datagrams, so there is no partial delivery to reassemble. A datagram can still be **cut short**, and then its lengths run past the end.

Receive into a buffer of 65535 bytes, so that the system never silently truncates a datagram.

### Commands and replies

#### What the agent does with a datagram

The agent applies these in order, and stops at the first that fails:

1. Count it in `snmpInPkts`.
2. The **whole** datagram decodes by all the rules of [Message format](#message-format): one SEQUENCE with nothing after it, holding an INTEGER, an OCTET STRING and one PDU, down to the last value. The integers of a PDU are all INTEGER (tag `02`). Otherwise count `snmpInASNParseErrs` and drop it.
3. The version is 1. Otherwise count `snmpInBadVersions` and drop it.
4. The community equals the read community or the write community. Otherwise count `snmpInBadCommunityNames` and drop it (and see [Notifications](#notifications)).
5. A Response, InformRequest, SNMPv2-Trap or Report is dropped without a count.

**Dropped means silent.** The sender learns nothing.

Every reply is a Response with version 1, the community of the request and its request-id, encoded in the shortest form even if the request was not.

#### GetRequest

For each binding, in order:

- the name is an instance: reply with its value;
- otherwise, if the name **starts with** the object of some instance (the instance's OID without its last number), or equals that object: `noSuchInstance`;
- otherwise: `noSuchObject`.

error-status and error-index are 0.

```text
C: get 1.3.6.1.2.1.1.1.0 1.3.6.1.2.1.1.1.5 1.3.6.1.9.9
S: 1.3.6.1.2.1.1.1.0 = STRING: "ratatosk SNMP agent"
S: 1.3.6.1.2.1.1.1.5 = noSuchInstance
S: 1.3.6.1.9.9 = noSuchObject
```

(These transcripts show the meaning; the bytes follow the format above.)

#### GetNextRequest

For each binding, reply with the first instance whose OID is **greater** than the name, giving its name and value. If there is none, reply with the name unchanged and `endOfMibView`.

OIDs are ordered number by number, as words are ordered letter by letter, and a prefix comes before anything that extends it: `1.3.6` < `1.3.6.0` < `1.3.6.1.2` < `1.3.7` < `1.3.40`. Compare numbers, never the text or the encoded bytes.

```text
C: next 1.3.6.1.2.1.1            S: 1.3.6.1.2.1.1.1.0 = STRING: "ratatosk SNMP agent"
C: next 1.3.6.1.2.1.1.7.0        S: 1.3.6.1.2.1.11.1.0 = Counter32: 2
C: next 2.0                      S: 2.0 = endOfMibView
```

#### GetBulkRequest

Many GetNexts in one exchange. A negative `non-repeaters` or `max-repetitions` counts as 0. Let:

- `N` = the smaller of `non-repeaters` and the number of bindings,
- `M` = `max-repetitions`,
- `R` = the number of bindings minus `N`.

The reply holds:

1. for each of the first `N` bindings, one GetNext;
2. then up to `M` **rounds** over the other `R` bindings. Each round gives one binding per repeater, in request order: the successor of what that repeater returned in the round before (in round 1, of the requested name).

So the order is `a, b, x1, y1, x2, y2, ...`, where `a b` are non-repeaters and `x y` repeaters.

A repeater with no successor gives `endOfMibView`, named after the last instance it returned, or after the requested name if it returned none. After a round in which **every** repeater gave `endOfMibView`, stop (that round is included). If `R` or `M` is 0 there are no rounds.

error-status and error-index are 0.

```text
C: GetBulk non-repeaters=1 max-repetitions=2, names 1.3.6.1.2.1.1.6  1.3.6.1.2.1.1.3  1.3.6.1.2.1.11.5
S: 1.3.6.1.2.1.1.6.0 = STRING: ""                  the non-repeater
S: 1.3.6.1.2.1.1.3.0 = TimeTicks: 512              round 1
S: 1.3.6.1.2.1.11.5.0 = Counter32: 0
S: 1.3.6.1.2.1.1.4.0 = STRING: ""                  round 2
S: 1.3.6.1.2.1.11.6.0 = Counter32: 0
```

#### Size of a reply

The whole Response message must be at most `max-message` bytes.

- **GetBulk:** drop bindings from the end until it fits. error-status stays 0. Fewer bindings, even none, is a valid reply. Stop generating once the message is full: `max-repetitions` may be two billion.
- **Get, GetNext, Set:** reply with error-status `tooBig` (1), error-index 0 and an **empty** binding list. For Set, nothing is changed.

```text
30 18 02 01 01 04 06 70 75 62 6c 69 63 a2 0b 02 01 05 02 01 01 02 01 00 30 00     tooBig, request-id 5
```

#### SetRequest

A Set changes values. It is **atomic**: if any binding is wrong, nothing changes.

If the community is not the write community, and there is at least one binding, reply `noAccess` with error-index 1 and count `snmpInBadCommunityUses`.

Otherwise check each binding in order, and each binding against these rules in order. The first failure ends the checking: reply with that error-status, and error-index set to the binding's position, **counting from 1**. Call the instances that share the name's object (the name without its last number) its **siblings**.

| # | Condition | error-status |
|---|---|---|
| 1 | no sibling is writable | `notWritable` (17) |
| 2 | the value's tag differs from the siblings' type | `wrongType` (7) |
| 3 | an OCTET STRING longer than 255 bytes | `wrongLength` (8) |
| 4 | `sysContact`, `sysName` or `sysLocation` with a byte outside `0x20` to `0x7E` | `wrongValue` (10) |
| 5 | the name is not an existing instance | `noCreation` (11) |
| 6 | the instance is not writable | `notWritable` (17) |

If all pass, apply all of them in order (if a name appears twice, the last wins) and reply with error-status 0. In every case the reply's bindings are the request's, names and values unchanged. Changes last until the agent stops.

A successful Set of `sysName.0` to `lab`, request-id 9:

```text
C: 30 2a 02 01 01 04 07 70 72 69 76 61 74 65 a3 1c 02 01 09 02 01 00 02 01 00 30 11 30 0f 06 08 2b 06 01 02 01 01 05 00 04 03 6c 61 62
S: 30 2a 02 01 01 04 07 70 72 69 76 61 74 65 a2 1c 02 01 09 02 01 00 02 01 00 30 11 30 0f 06 08 2b 06 01 02 01 01 05 00 04 03 6c 61 62
```

The same Set with the read community `public`:

```text
S: 30 29 02 01 01 04 06 70 75 62 6c 69 63 a2 1c 02 01 09 02 01 06 02 01 01 30 11 30 0f 06 08 2b 06 01 02 01 01 05 00 04 03 6c 61 62
                                                   noAccess ^^  index ^^
```

#### All error-status values

A manager must be able to name any of these: `noError` 0, `tooBig` 1, `noSuchName` 2, `badValue` 3, `readOnly` 4, `genErr` 5, `noAccess` 6, `wrongType` 7, `wrongLength` 8, `wrongEncoding` 9, `wrongValue` 10, `noCreation` 11, `inconsistentValue` 12, `resourceUnavailable` 13, `commitFailed` 14, `undoFailed` 15, `authorizationError` 16, `notWritable` 17, `inconsistentName` 18. Your agent sends only those in the sections above.

#### Notifications

A **notification** is a PDU the agent sends unasked. An SNMPv2-Trap (`a7`) gets no reply. An InformRequest (`a6`) is acknowledged with a Response. Both have error-status and error-index 0, and their first two bindings are:

1. `sysUpTime.0` (`1.3.6.1.2.1.1.3.0`), TimeTicks,
2. `snmpTrapOID.0` (`1.3.6.1.6.3.1.1.4.1.0`), an OID saying what happened.

The agent sends these traps, to every configured receiver, from its own socket, with the trap community:

| Trap | `snmpTrapOID.0` value | When |
|---|---|---|
| coldStart | `1.3.6.1.6.3.1.1.5.1` | once, when the agent starts |
| authenticationFailure | `1.3.6.1.6.3.1.1.5.5` | a message is dropped for an unknown community, with auth traps on; at most one per second |

A coldStart trap (request-id `0x01020304`, uptime 0):

```text
30 43 02 01 01 04 06 70 75 62 6c 69 63
   a7 36 02 04 01 02 03 04 02 01 00 02 01 00
      30 28
         30 0d 06 08 2b 06 01 02 01 01 03 00 43 01 00
         30 17 06 0a 2b 06 01 06 03 01 01 04 01 00 06 09 2b 06 01 06 03 01 01 05 01
```

`listen` accepts a message that passes steps 2 to 4 above with its own community and is a Trap or an InformRequest. It ignores everything else silently. It answers an InformRequest with a Response carrying the same request-id and bindings, error-status 0 and error-index 0:

```text
C: 30 ... a6 36 02 04 01 02 03 04 02 01 00 02 01 00 30 28 ...      InformRequest
S: 30 ... a2 36 02 04 01 02 03 04 02 01 00 02 01 00 30 28 ...      Response: only the tag differs
```

A manager that misses the Response sends the same Inform again, and `listen` prints and answers it again.

#### The manager

The client commands send one request at a time.

- **Request:** version 1, the community, error-status and error-index 0 (for GetBulk, the two counts), and every value NULL except in a Set. The request-id is random, from 16777216 to 2147483647, so it always takes 4 bytes. Each new request has a new id.
- **Accepting a reply:** it must come from the address and port asked, decode by all the rules above, have version 1, the same community, be a Response, and carry the request-id. Anything else is ignored, and the wait goes on without extending the deadline.
- **Retrying:** if no accepted reply arrives within `timeout-ms`, send the **same bytes** again, up to `retries` more times. Then fail with exit status 3 and a message containing `no response`. A network error reported for the socket, such as "connection refused", is also exit status 3.
- **Errors:** if error-status is not 0, print nothing on stdout, write a message holding the error's name and the error-index to stderr, such as `agent error: notWritable (17) at index 1`, and exit 1.
- **Exceptions** (`noSuchObject` and the others) are ordinary output. Exit 0.

`walk <OID>` prints every instance **under** the OID (longer than it, and starting with it). It asks for the successor of the OID, then the successor of what it got, and so on: with GetNext if `--max-repetitions` is 0, otherwise with GetBulk (non-repeaters 0). It stops at the first binding that is `endOfMibView` or not under the OID, or at a reply with no bindings. If an agent returns a name that is **not greater** than the one before it, the walk would never end: print an error containing `not increasing` and exit 1. An empty walk prints nothing and exits 0.

### Built-in objects

| OID | Name | Type | Value | Writable |
|---|---|---|---|---|
| `1.3.6.1.2.1.1.1.0` | sysDescr | STRING | `description`, default `ratatosk SNMP agent` | no |
| `1.3.6.1.2.1.1.2.0` | sysObjectID | OID | `1.3.6.1.4.1.32473.1` | no |
| `1.3.6.1.2.1.1.3.0` | sysUpTime | TimeTicks | hundredths of a second since start, wrapping | no |
| `1.3.6.1.2.1.1.4.0` | sysContact | STRING | `contact`, default empty | yes |
| `1.3.6.1.2.1.1.5.0` | sysName | STRING | `name`, default `ratatosk` | yes |
| `1.3.6.1.2.1.1.6.0` | sysLocation | STRING | `location`, default empty | yes |
| `1.3.6.1.2.1.1.7.0` | sysServices | INTEGER | 72 | no |
| `1.3.6.1.2.1.11.1.0` | snmpInPkts | Counter32 | datagrams received | no |
| `1.3.6.1.2.1.11.3.0` | snmpInBadVersions | Counter32 | | no |
| `1.3.6.1.2.1.11.4.0` | snmpInBadCommunityNames | Counter32 | | no |
| `1.3.6.1.2.1.11.5.0` | snmpInBadCommunityUses | Counter32 | | no |
| `1.3.6.1.2.1.11.6.0` | snmpInASNParseErrs | Counter32 | | no |

Counters start at 0 and wrap to 0 after 4294967295. A request is counted before it is answered, so the very first `get` of `snmpInPkts.0` returns 1. (`32473` is the enterprise number reserved for documentation.)

### States

The protocol is stateless. The agent keeps only its instances and counters. The manager's only state is the request it is waiting on:

| State | Event | Next |
|---|---|---|
| waiting | accepted reply | done |
| waiting | anything else arrives | waiting |
| waiting | deadline, retries left | send again, waiting |
| waiting | deadline, none left | failed (exit 3) |

### Timing

The agent handles one datagram at a time and keeps no timers, apart from the one-per-second limit on authentication traps. UDP may lose, duplicate or reorder datagrams: the request-id matches replies, retransmission covers loss. A retransmitted Set is applied again, which is harmless because it sets the same values.

### Error and edge-case examples

Sent to an agent with default settings. "Dropped" means no reply.

| Datagram | What is wrong | Result |
|---|---|---|
| `30 80 02 01 01 ... 00 00` | indefinite length | dropped, `snmpInASNParseErrs` |
| `30 27 02 01 01 04 06 70 75 62` | cut short | dropped, `snmpInASNParseErrs` |
| a valid GetRequest with one extra byte after it | trailing bytes | dropped, `snmpInASNParseErrs` |
| a GetRequest with version `02 01 00` | SNMPv1 | dropped, `snmpInBadVersions` |
| a GetRequest with community `secret` | unknown community | dropped, `snmpInBadCommunityNames` |
| a GetRequest holding the name `06 02 2b 80` | unfinished sub-identifier | dropped, `snmpInASNParseErrs` |
| a PDU with tag `a4` | SNMPv1 trap | dropped, `snmpInASNParseErrs` |
| a Response (`a2`) | agents do not take replies | dropped, not counted |
| `30 82 00 27 02 01 01 ...` | long form where short would do | accepted, answered in short form |

## Behavior

**Decoding**

- **R1** `decode` prints BER values as described under [`decode`](#decode) and [Value output](#value-output).
- **R2** Lengths in short and long form are read; indefinite, over-long and out-of-bounds lengths are errors.
- **R3** Integers of every integer type are read and written by the [rules](#integers), with range checks.
- **R4** Object identifiers are encoded and decoded as [described](#object-identifiers), including first sub-identifiers above 127.
- **R5** Malformed object identifiers are errors.
- **R6** Unknown tags, trailing bytes, nesting deeper than 16 and wrong fixed sizes are errors; `decode` exits 1, or 2 for bad hex.

**Agent**

- **R7** A datagram that is not a well-formed message is dropped silently.
- **R8** A version other than 1 is dropped.
- **R9** An unknown community is dropped.
- **R10** A Response carries version 1, the request's community and request-id, and is encoded in the shortest form.
- **R11** GetRequest returns values, `noSuchObject` and `noSuchInstance`.
- **R12** Response, InformRequest, Trap and Report PDUs are ignored.
- **R13** The [built-in objects](#built-in-objects) exist with the stated types and values.
- **R14** Objects from the configuration are served.
- **R15** GetNextRequest returns the successor or `endOfMibView`.
- **R16** GetBulkRequest follows the [procedure](#getbulkrequest).
- **R17** Replies are limited to `max-message`: GetBulk is shortened, others get `tooBig`.
- **R18** A Set without the write community gets `noAccess`.
- **R19** A Set is validated in the stated order with the stated errors.
- **R20** A Set is atomic, and its changes are seen by later requests.
- **R21** The `snmp` counters count as described.

**Manager**

- **R22** Requests are encoded as described, with a 4-byte request-id.
- **R23** Only a matching Response is accepted.
- **R24** Lost replies are retried, then reported with exit status 3.
- **R25** An error-status gives exit status 1; results print in the stated format.
- **R26** `set` sends typed values.
- **R27** `walk` prints a subtree with GetNext or GetBulk and detects a non-increasing agent.

**Notifications**

- **R28** The agent sends coldStart to every receiver.
- **R29** With auth traps on, an unknown community causes authenticationFailure, at most once a second.
- **R30** `listen` prints traps and informs that carry its community.
- **R31** `listen` acknowledges informs.

**Program**

- **R32** Settings follow the precedence and are validated; a bad setting names the key and exits 2.
- **R33** Ctrl-C stops `agent` and `listen` with exit status 0.
- **R34** `--help` and `--version` work; only data goes to stdout.

## Limits and timeouts

| Limit | Value |
|---|---|
| Receive buffer | 65535 bytes |
| Response size | `max-message`, default 1472 |
| Nesting depth | 16 |
| Length bytes | 4 |
| Numbers in an OID | 128 |
| Community | 64 bytes in settings (longer ones on the wire just do not match) |
| String values | 255 bytes |
| Configured objects | 1000 |
| Trap receivers | 8 |
| Configuration file | 1 MiB |

A failed receive or send in the agent or `listen` is logged and does not stop the program.

## Errors and exit codes

| Code | Meaning |
|---|---|
| 0 | success |
| 1 | runtime failure: bad BER in `decode`, an agent error-status, a walk that does not increase, a port that cannot be bound |
| 2 | usage or configuration error |
| 3 | no response |

## Acceptance criteria

1. Every stage of `draugr-harness -- 43` passes.
2. `snmpget`, `snmpgetnext`, `snmpbulkget`, `snmpwalk` and `snmpset` from Net-SNMP work against your agent with `-v2c`.
3. `ratatosk listen` shows a trap sent by `snmptrap -v2c`.
4. Random bytes sent to `agent`, `listen` or `decode` never cause a panic.
5. `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` pass, and there is no `unwrap` or `expect` on input or I/O paths.
