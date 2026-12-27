# 40. STUN client and server: specification

## Scope

You build `glimpse`, a client and server for **STUN**, Session Traversal Utilities for NAT. A program behind a home router does not know what address the rest of the world sees it as. It asks a STUN server, which looks at where the question came from and says so.

The protocol is [RFC 8489](https://www.rfc-editor.org/rfc/rfc8489). Test messages come from [RFC 5769](https://www.rfc-editor.org/rfc/rfc5769). This page teaches what you need, so you do not have to read either.

A **NAT** (network address translator) is the part of a router that lets many machines share one public address. It rewrites the source address and port of what goes out, and remembers the pair (a **mapping**) so that replies find their way back. The address and port a server outside sees is your **reflexive transport address**. "Transport address" means an IP address together with a port.

**Implemented:**

- The **Binding** method, the only one RFC 8489 defines, over UDP and TCP
- Requests, indications, success and error responses
- The attributes `MAPPED-ADDRESS`, `XOR-MAPPED-ADDRESS`, `USERNAME`, `MESSAGE-INTEGRITY`, `MESSAGE-INTEGRITY-SHA256`, `ERROR-CODE`, `UNKNOWN-ATTRIBUTES`, `SOFTWARE` and `FINGERPRINT`
- The **short-term credential** mechanism (RFC 8489 section 9.1)
- Answering old [RFC 3489](https://www.rfc-editor.org/rfc/rfc3489) clients (section 11, and [RFC 5389 section 12](https://www.rfc-editor.org/rfc/rfc5389#section-12))
- A simple test of how a NAT maps, using two servers

**Left out:**

- The **long-term credential** mechanism: `REALM`, `NONCE`, `USERHASH` and the password algorithms (section 9.2)
- TLS and DTLS, DNS discovery (section 8), and `ALTERNATE-SERVER` (section 10)
- The full NAT behavior discovery of [RFC 5780](https://www.rfc-editor.org/rfc/rfc5780), which needs a server with two public addresses
- TURN (relaying) and ICE (connection setup), which are separate protocols built on STUN
- Full [OpaqueString](https://www.rfc-editor.org/rfc/rfc8265) processing of credentials: user names and passwords are limited to printable ASCII, which that processing leaves unchanged
- Caching the measured round trip time between transactions

Where `glimpse` chooses something the RFC leaves open, or departs from it, the rule is marked *(our choice)*.

## Command line

```text
glimpse serve   [--host <HOST>] [--port <PORT>] [--config <FILE>] [--software <TEXT>]
                [--username <NAME>] [--password <PASSWORD>]
                [--max-connections <N>] [--idle-timeout <SECS>]

glimpse query   [--host <HOST>] [--port <PORT>] [--config <FILE>] [--software <TEXT>]
                [--transport <udp|tcp>] [--bind <ADDR:PORT>]
                [--username <NAME>] [--password <PASSWORD>] [--integrity <both|sha1|sha256>]
                [--rto <MS>] [--rc <N>] [--rm <N>] [--timeout <MS>]

glimpse probe   [--config <FILE>] [--software <TEXT>] [--bind <ADDR:PORT>]
                [--rto <MS>] [--rc <N>] [--rm <N>]
                <SERVER_A> <SERVER_B>

glimpse decode  [--password <PASSWORD>]
```

| Subcommand | What it does |
|---|---|
| `serve` | Answer Binding requests on UDP and TCP |
| `query` | Ask one server for your reflexive address and print it |
| `probe` | Ask two servers from one socket and report how you are mapped |
| `decode` | Read one message as hex text from standard input and describe it |

| Flag | Default | Allowed | Meaning |
|---|---|---|---|
| `--host` | `127.0.0.1` | IP address or host name | Address to listen on, or server to ask |
| `--port` | `3478` | 1 to 65535 | Port to listen on, or to ask |
| `--config` | none | a readable TOML file | See [Configuration](#configuration) |
| `--software` | `glimpse` | at most 127 bytes; empty for none | Value of the `SOFTWARE` attribute |
| `--username` | none | 1 to 508 printable ASCII characters | Short-term credential user name |
| `--password` | none | 1 to 508 printable ASCII characters | Short-term credential password |
| `--max-connections` | `64` | 1 to 10000 | TCP connections served at once |
| `--idle-timeout` | `60` | 1 to 86400 | Seconds a TCP connection may go without completing a message |
| `--transport` | `udp` | `udp`, `tcp` | How `query` reaches the server |
| `--bind` | any address, port 0 | `ADDR:PORT` | Local address for UDP (`query` over UDP, and `probe`) |
| `--integrity` | `both` | `both`, `sha1`, `sha256` | Which integrity attributes a request carries |
| `--rto` | `500` | 10 to 60000 | First retransmission timeout, in milliseconds |
| `--rc` | `7` | 1 to 20 | Total number of times a request is sent |
| `--rm` | `16` | 1 to 100 | The last wait is this many times `--rto` |
| `--timeout` | `39500` | 10 to 600000 | TCP: milliseconds to wait for the response |

A "printable ASCII character" is a byte from `0x20` to `0x7E`.

`SERVER_A` and `SERVER_B` are written `host:port`, such as `127.0.0.1:3478` or `[::1]:3478`.

A host name may resolve to several addresses. `query` uses the first one. `probe` uses the first address of `SERVER_A`, then the first address of `SERVER_B` **of the same family**, because one socket cannot reach both IPv4 and IPv6 servers this way; if there is none, it fails with exit 1. (`localhost` often resolves to `::1` first, so give `127.0.0.1` when your server listens there.)

`glimpse --help`, `glimpse --version` and `glimpse <subcommand> --help` work and exit 0.

A password given as a flag can be seen by other users of the machine in the process list. Prefer the environment variable or the configuration file.

## Configuration

`--config <FILE>` (or `GLIMPSE_CONFIG`) names a TOML file. All keys are optional. Unknown keys are an error. One file serves every subcommand, and each ignores the keys it has no use for. `decode` takes no configuration file; it reads only `--password` and `GLIMPSE_PASSWORD`.

```toml
host = "127.0.0.1"
port = 3478
software = "glimpse"
# username = "alice"
# password = "secret"
max_connections = 64
idle_timeout = 60
transport = "udp"
bind = "0.0.0.0:0"
integrity = "both"
rto = 500
rc = 7
rm = 16
timeout = 39500
```

Each key also has an environment variable: `GLIMPSE_` followed by the key in capitals, such as `GLIMPSE_PORT` or `GLIMPSE_PASSWORD`.

Precedence, highest first: **flag, environment variable, configuration file, default**. A value outside the allowed range is an error wherever it came from. A user name without a password, or a password without a user name, is an error for `serve` and `query`. `probe` never sends credentials.

## Protocol

### Overview

There are two roles. The **client** sends a request; the **server** answers it. The standard port is **3478** for both UDP and TCP, and it needs no special privileges, so it is also `glimpse`'s default.

The client speaks first. There is no greeting and no session. Over UDP each request and each response is one datagram. Over TCP the client opens a connection, sends messages one after another, and closes it when it has what it needs.

One request with its response is a **transaction**. An **indication** is a message that expects no answer. The server keeps no state between messages: asking twice gives the same answer twice, so a repeated request needs no special treatment.

### Message format

Every number is **big-endian** (most significant byte first). A message is a 20-byte header followed by zero or more attributes.

```text
 0                   1                   2                   3
 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|0 0|       Message Type        |        Message Length         |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|                   Magic Cookie = 0x2112A442                   |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|                                                               |
|                    Transaction ID (96 bits)                   |
|                                                               |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
```

| Offset | Size | Field | Rules |
|---|---|---|---|
| 0 | 2 | Type | The top two bits are zero. The other 14 hold the method and the class |
| 2 | 2 | Length | Bytes **after** the header. Always a multiple of 4 |
| 4 | 4 | Magic cookie | `21 12 a4 42` |
| 8 | 12 | Transaction ID | Chosen by the client with a secure random source; the server copies it |

#### Method and class

The 14 type bits interleave a 12-bit **method** (`M0` to `M11`) with a 2-bit **class** (`C0`, `C1`):

```text
bit  13  12  11  10   9   8   7   6   5   4   3   2   1   0
    M11 M10  M9  M8  M7  C1  M6  M5  M4  C0  M3  M2  M1  M0
```

| `C1 C0` | Class | Binding type value |
|---|---|---|
| `00` | request | `0x0001` |
| `01` | indication | `0x0011` |
| `10` | success response | `0x0101` |
| `11` | error response | `0x0111` |

The Binding method is `0x001`.

#### Attributes

Each attribute is a type, a length, a value, and padding:

```text
+--------------------------------+--------------------------------+
|        Type (16 bits)          |       Length (16 bits)         |
+--------------------------------+--------------------------------+
|  Value (Length bytes), then 0 to 3 padding bytes to reach a     |
|  multiple of 4                                                  |
+-----------------------------------------------------------------+
```

**Length counts the value only, not the padding.** The header's message length counts everything, padding included. Send padding as zero bytes and ignore its contents on receipt.

Types `0x0000` to `0x7FFF` are **comprehension-required**: a receiver that does not know one cannot process the message. Types `0x8000` to `0xFFFF` are **comprehension-optional**: an unknown one is skipped.

| Type | Name | Value |
|---|---|---|
| `0x0001` | `MAPPED-ADDRESS` | An address, in the clear |
| `0x0006` | `USERNAME` | Text |
| `0x0008` | `MESSAGE-INTEGRITY` | 20 bytes: HMAC-SHA1 |
| `0x0009` | `ERROR-CODE` | A number and a reason |
| `0x000A` | `UNKNOWN-ATTRIBUTES` | A list of 16-bit attribute types |
| `0x001C` | `MESSAGE-INTEGRITY-SHA256` | 32 bytes: HMAC-SHA256 |
| `0x0020` | `XOR-MAPPED-ADDRESS` | An address, obscured |
| `0x8022` | `SOFTWARE` | Text describing the sender |
| `0x8028` | `FINGERPRINT` | 4 bytes: a checksum |

The same type may appear twice. A server or client uses the first and ignores the rest. `decode` shows them all.

RFC 8489 allows `MESSAGE-INTEGRITY-SHA256` to be cut short where an application says so. `glimpse` accepts only the full 32 bytes *(our choice)*.

#### Address attributes

`MAPPED-ADDRESS` and `XOR-MAPPED-ADDRESS` share a layout:

| Offset in value | Size | Field |
|---|---|---|
| 0 | 1 | Zero, ignored on receipt |
| 1 | 1 | Family: `0x01` IPv4, `0x02` IPv6 |
| 2 | 2 | Port |
| 4 | 4 or 16 | Address |

So the value is 8 bytes for IPv4 and 20 for IPv6.

In `XOR-MAPPED-ADDRESS` the port is XORed with the first two bytes of the cookie (`0x2112`), an IPv4 address with the cookie, and an IPv6 address with the 16 bytes formed by the cookie followed by the transaction ID. It exists because some routers helpfully rewrite anything in a packet that looks like their own address, which corrupts `MAPPED-ADDRESS`.

```text
port 27182 = 0x6a2e     0x6a2e ^ 0x2112           = 0x4b3c
127.0.0.1  = 7f000001   0x7f000001 ^ 0x2112a442   = 0x5e12a443
```

#### `ERROR-CODE`

| Offset in value | Size | Field |
|---|---|---|
| 0 | 2 | Zero, ignored on receipt |
| 2 | 1 | Class: the hundreds digit, 3 to 6 (only the low 3 bits count) |
| 3 | 1 | Number: the code modulo 100, 0 to 99 |
| 4 | variable | Reason phrase, UTF-8 |

| Code | Reason `glimpse` sends | When |
|---|---|---|
| 400 | `Bad Request` | Authentication is on and the request lacks what it needs |
| 401 | `Unauthenticated` | Wrong user name or wrong integrity value |
| 420 | `Unknown Attribute` | An unknown comprehension-required attribute |

#### `FINGERPRINT`

The value is the CRC-32 (the one used by gzip and Ethernet) of the message **up to but not including** this attribute, XORed with `0x5354554E`. The header's length field already counts the `FINGERPRINT` attribute when the CRC is taken. `FINGERPRINT` is always the **last** attribute.

#### `MESSAGE-INTEGRITY` and `MESSAGE-INTEGRITY-SHA256`

An **HMAC** is a keyed hash: only someone who has the key can compute it, so it proves who wrote a message and that nobody changed it. For short-term credentials the key is the password's bytes.

The hash covers the message from the start of the header **up to but not including** the integrity attribute. But before hashing, the header's **length field is set as if this attribute were the last one**: it counts up to the end of this attribute and nothing after it. When the message is sent, the field holds the true length again.

So in a message that carries, in order, `MESSAGE-INTEGRITY` at offset 44, `MESSAGE-INTEGRITY-SHA256` at offset 68 and `FINGERPRINT` at offset 104:

| Value | Bytes hashed | Length field while hashing | Length field on the wire |
|---|---|---|---|
| `MESSAGE-INTEGRITY` | 0 to 43 | 48 | 92 |
| `MESSAGE-INTEGRITY-SHA256` | 0 to 67 | 84 | 92 |

A receiver does the same adjustment before checking. It **ignores every attribute after `MESSAGE-INTEGRITY`** except `MESSAGE-INTEGRITY-SHA256` and `FINGERPRINT`, and every attribute after `MESSAGE-INTEGRITY-SHA256` except `FINGERPRINT`, because nothing else there is protected.

### Framing

**UDP:** one datagram holds exactly one message. A datagram whose size is not 20 plus its length field is not a STUN message.

**TCP:** messages follow each other with no separator. Read 20 bytes of header, then exactly as many bytes as the length field says. Nothing else marks the boundary.

**Largest message:** `glimpse` accepts messages of at most **2048 bytes**, header included *(our choice)*.

### What the server does

The server takes each message through these steps and stops at the first that applies.

| Step | Condition | UDP | TCP |
|---|---|---|---|
| 1 | Fewer than 20 bytes, top two type bits set, length not a multiple of 4, or longer than 2048 bytes; on UDP also a length that does not match the datagram | Discard | Close the connection |
| 2 | An attribute runs past the end of the message, or a known attribute has an impossible size or content | Discard | Discard the message, keep the connection |
| 3 | A `FINGERPRINT` is present and is wrong or not last | Discard | Discard |
| 4 | Method is not Binding, or class is a success or error response | Discard | Discard |
| 5 | Authentication is on and the message fails it | Indication: discard. Request: answer 400 or 401 | same |
| 6 | An unknown comprehension-required attribute | Indication: discard. Request: answer 420 | same |
| 7 | Indication | No answer | No answer |
| 8 | Request | Success response | Success response |

"Discard" means: send nothing. A `FINGERPRINT` is never required.

**Authentication** is on when the server has a user name and password. A request then passes only if:

1. it has `USERNAME` and at least one of `MESSAGE-INTEGRITY` and `MESSAGE-INTEGRITY-SHA256`, otherwise **400**;
2. the user name is the configured one, otherwise **401**;
3. the integrity value is right, otherwise **401**. If both kinds are present, only `MESSAGE-INTEGRITY-SHA256` is checked.

When authentication is off, the server ignores `USERNAME` and the integrity attributes, and its responses carry none.

**Response contents**, in this order *(our choice)*:

| Response | Attributes |
|---|---|
| Success | `XOR-MAPPED-ADDRESS`, `SOFTWARE`, integrity, `FINGERPRINT` |
| 420 | `ERROR-CODE`, `UNKNOWN-ATTRIBUTES`, `SOFTWARE`, integrity, `FINGERPRINT` |
| 400, 401 | `ERROR-CODE`, `SOFTWARE`, `FINGERPRINT` |

- `SOFTWARE` is left out if it was configured empty.
- Integrity appears only if authentication is on and the request passed it, and is the **one** kind that was checked. A response never carries `USERNAME`.
- `FINGERPRINT` appears only if the request had one *(our choice)*.
- `UNKNOWN-ATTRIBUTES` lists each unknown type once, in the order first seen.
- A response's transaction ID is the request's, and it goes back where the request came from: the same address and port over UDP, the same connection over TCP.
- The reported address is the source of the request. An IPv4 client reaching an IPv6 socket (`::ffff:192.0.2.1`) is reported as IPv4.

**Old clients.** RFC 3489 had no magic cookie: those four bytes were part of a 128-bit transaction ID. A message whose bytes 4 to 7 are not the cookie comes from such a client. Treat it the same way, except that the response **copies those four bytes** back where the cookie goes, and a success response carries `MAPPED-ADDRESS` instead of `XOR-MAPPED-ADDRESS`.

### What the client does

**The request.** A Binding request with a fresh random transaction ID and these attributes, in order *(our choice)*:

1. `SOFTWARE`, unless configured empty
2. `USERNAME`, if credentials are set
3. `MESSAGE-INTEGRITY`, if credentials are set and `--integrity` is `both` or `sha1`
4. `MESSAGE-INTEGRITY-SHA256`, if credentials are set and `--integrity` is `both` or `sha256`
5. `FINGERPRINT`, always

**Which responses count.** The client waits for a message that is well formed, has the class success response or error response and the Binding method, carries the cookie and **its own transaction ID**, and, if it has a `FINGERPRINT`, a correct one. Over UDP it also accepts only datagrams from the server it asked. Everything else is discarded and the client keeps waiting.

**Integrity of responses.** With credentials set, a response counts only if it carries an integrity attribute of a kind the request carried, with the right value. (If it carries both, check `MESSAGE-INTEGRITY-SHA256`.) The one exception: an error response with code **400 or 401** is accepted without one, because a server that rejected you cannot sign its answer.

- Over UDP, a response that fails this check is discarded and waiting continues. If the transaction then times out, report that integrity failed rather than that there was no response.
- Over TCP, it ends the transaction at once with that report.

**Using the response.** In a success response, the address comes from `XOR-MAPPED-ADDRESS`, or, if there is none, from `MAPPED-ADDRESS` (an old server). An error response ends the transaction with its code and reason. The transaction fails if the response holds an unknown comprehension-required attribute, a success response holds no address, or an error response holds no `ERROR-CODE`.

`glimpse` never retries after an error response.

### Timing and retransmission

UDP may lose either datagram, so the client sends the **same bytes** again if nothing comes back. It waits `--rto` after the first send and doubles the wait each time, until it has sent `--rc` times in all. After the last send it waits `--rm` times `--rto` (the first value), then gives up. With the defaults:

```text
send at  0   500   1500   3500   7500   15500   31500   ms
give up at 31500 + 16 x 500 = 39500 ms
```

A datagram that is discarded does not restart or shorten a wait. If the operating system reports that nothing listens on the server's port (an ICMP "port unreachable", which a connected UDP socket sees as *connection refused*), the client fails at once.

Over TCP the client sends once and waits up to `--timeout`.

The server has no retransmission timers. It closes a TCP connection that completes no message for `--idle-timeout` seconds, counted from the start or from the last complete message.

### Example sessions

In these dumps the transaction ID is `00 01 02 ... 0b` so you can find it. A real client uses random bytes.

#### A bare request and its response

A request needs no attributes. The client is at `127.0.0.1:27182`, and the server's `SOFTWARE` is `glimpse`.

```text
C:  00 01              type: Binding request
    00 00              length: 0
    21 12 a4 42        magic cookie
    00 01 02 03 04 05 06 07 08 09 0a 0b      transaction ID

S:  01 01              type: Binding success response
    00 18              length: 24
    21 12 a4 42        magic cookie
    00 01 02 03 04 05 06 07 08 09 0a 0b      transaction ID
    00 20 00 08        XOR-MAPPED-ADDRESS, 8 bytes
    00 01 4b 3c        zero, IPv4, port 27182 ^ 0x2112
    5e 12 a4 43        127.0.0.1 ^ cookie
    80 22 00 07        SOFTWARE, 7 bytes
    67 6c 69 6d 70 73 65 00                  "glimpse", 1 byte of padding
```

#### What `glimpse query` sends

The client adds `SOFTWARE` and `FINGERPRINT`, so the response ends in a `FINGERPRINT` too.

```text
C:  00 01 00 14 21 12 a4 42 00 01 02 03 04 05 06 07 08 09 0a 0b
    80 22 00 07 67 6c 69 6d 70 73 65 00      SOFTWARE "glimpse"
    80 28 00 04 7a a8 c2 d7                  FINGERPRINT

S:  01 01 00 20 21 12 a4 42 00 01 02 03 04 05 06 07 08 09 0a 0b
    00 20 00 08 00 01 4b 3c 5e 12 a4 43      XOR-MAPPED-ADDRESS
    80 22 00 07 67 6c 69 6d 70 73 65 00      SOFTWARE "glimpse"
    80 28 00 04 81 4f 10 49                  FINGERPRINT
```

#### With credentials

User name `alice`, password `secret`, `--integrity sha256`:

```text
C:  00 01 00 38 21 12 a4 42 00 01 02 03 04 05 06 07 08 09 0a 0b
    00 06 00 05 61 6c 69 63 65 00 00 00      USERNAME "alice"
    00 1c 00 20                              MESSAGE-INTEGRITY-SHA256
    9f 96 90 de 73 b5 da dd 60 cb 15 05 1d 6b 87 45
    79 48 86 bb 41 04 c2 18 7e 4e 08 6f f8 dc 48 20
    80 28 00 04 eb 67 1f ea                  FINGERPRINT

S:  01 01 00 44 21 12 a4 42 00 01 02 03 04 05 06 07 08 09 0a 0b
    00 20 00 08 00 01 4b 3c 5e 12 a4 43      XOR-MAPPED-ADDRESS
    80 22 00 07 67 6c 69 6d 70 73 65 00      SOFTWARE "glimpse"
    00 1c 00 20                              MESSAGE-INTEGRITY-SHA256
    f6 0a 5a 05 e7 2c af 8b f6 51 54 1f 52 be 19 c9
    4d 78 ac 12 52 0c 40 6c 90 b5 57 a4 a6 32 9d 02
    80 28 00 04 80 ea 4f 23                  FINGERPRINT
```

This request leaves `SOFTWARE` out (`--software ""`). The same request with `--integrity both` is 100 bytes:

```text
00 01 00 50 21 12 a4 42 00 01 02 03 04 05 06 07 08 09 0a 0b
00 06 00 05 61 6c 69 63 65 00 00 00
00 08 00 14 29 8c fd fd 20 05 f5 50 b5 70 b2 be 7b cb d6 d2 54 13 00 78
00 1c 00 20 84 36 57 29 34 4b 40 4b 5e 05 4d 95 25 34 8c 9e
            b1 cf 90 32 08 48 9f 50 27 b0 fd 61 be 12 1c 58
80 28 00 04 17 09 c9 c0
```

#### Indication

```text
C:  00 11 00 00 21 12 a4 42 00 01 02 03 04 05 06 07 08 09 0a 0b
(the server sends nothing)
```

#### Old client

Bytes 4 to 7 are `0c 0d 0e 0f`, not the cookie:

```text
C:  00 01 00 00 0c 0d 0e 0f 00 01 02 03 04 05 06 07 08 09 0a 0b

S:  01 01 00 18 0c 0d 0e 0f 00 01 02 03 04 05 06 07 08 09 0a 0b
    00 01 00 08 00 01 6a 2e 7f 00 00 01      MAPPED-ADDRESS 127.0.0.1:27182
    80 22 00 07 67 6c 69 6d 70 73 65 00      SOFTWARE "glimpse"
```

### Error and edge-case examples

**Unknown comprehension-required attribute** `0x7FFF`:

```text
C:  00 01 00 08 21 12 a4 42 00 01 02 03 04 05 06 07 08 09 0a 0b
    7f ff 00 02 61 62 00 00

S:  01 11 00 30 21 12 a4 42 00 01 02 03 04 05 06 07 08 09 0a 0b
    00 09 00 15 00 00 04 14                  ERROR-CODE 420
    55 6e 6b 6e 6f 77 6e 20 41 74 74 72 69 62 75 74 65 00 00 00
    00 0a 00 02 7f ff 00 00                  UNKNOWN-ATTRIBUTES 0x7fff
    80 22 00 07 67 6c 69 6d 70 73 65 00      SOFTWARE
```

**Missing credentials** (a bare request to a server with authentication):

```text
S:  01 11 00 20 21 12 a4 42 00 01 02 03 04 05 06 07 08 09 0a 0b
    00 09 00 0f 00 00 04 00 42 61 64 20 52 65 71 75 65 73 74 00
    80 22 00 07 67 6c 69 6d 70 73 65 00
```

**Wrong user name or password:**

```text
S:  01 11 00 24 21 12 a4 42 00 01 02 03 04 05 06 07 08 09 0a 0b
    00 09 00 13 00 00 04 01 55 6e 61 75 74 68 65 6e 74 69 63 61 74 65 64 00
    80 22 00 07 67 6c 69 6d 70 73 65 00
```

**Truncated or malformed** over UDP, all answered with silence:

```text
00 01 00 00 21 12 a4 42                                       8 bytes: too short
00 01 00 04 21 12 a4 42 00 01 02 03 04 05 06 07 08 09 0a 0b   length says 4, nothing follows
c0 01 00 00 21 12 a4 42 00 01 02 03 04 05 06 07 08 09 0a 0b   top bits set
```

**Delivery over TCP.** A request may arrive in pieces (say 3 bytes, then 17), and two requests may arrive in one read (40 bytes holding two bare requests). The server answers each complete message, in order.

### `decode` input and output

The input is hex digits, in pairs, with any amount of whitespace between pairs. The output is one line for the class and method, one for the transaction ID, and one per attribute in order:

| Line | Notes |
|---|---|
| `Binding request` | Or `Binding indication`, `Binding success response`, `Binding error response`. Another method: `method 0x003 request`. An old client's message ends in ` (RFC 3489)` |
| `transaction b7e7a701bc34d686fa87dfae` | 24 hex digits; 32 for an RFC 3489 message (bytes 4 to 19) |
| `MAPPED-ADDRESS 192.0.2.1:32853` | IPv6 as `[2001:db8::1]:32853` |
| `XOR-MAPPED-ADDRESS 192.0.2.1:32853` | Already un-XORed |
| `USERNAME "evtj:h6vY"` | See quoting below |
| `SOFTWARE "test vector"` | |
| `ERROR-CODE 401 "Unauthenticated"` | |
| `UNKNOWN-ATTRIBUTES 0x0002 0x7fff` | |
| `FINGERPRINT ok` | Or `bad`: wrong value, or not the last attribute |
| `MESSAGE-INTEGRITY ok` | Or `bad`, or `not checked` without `--password` |
| `MESSAGE-INTEGRITY-SHA256 ok` | Likewise |
| `0x0024 (4 bytes)` | Any other type, with its value length |

**Quoting.** Text is shown between double quotes. Bytes `0x20` to `0x7E` appear as themselves, except `"` and `\`; those two and every other byte appear as `\x` and two hex digits, such as `\x22` or `\x1b`. This keeps a hostile message from controlling your terminal. The client quotes an error response's reason the same way, without the surrounding quotes.

## Behavior

### `decode`

- **R1** Prints the class, method and transaction ID of the message on standard input, and exits 0.
- **R2** Rejects input that is not hex in pairs, is shorter than 20 bytes, has a top type bit set, has a length field that is not a multiple of 4 or differs from the number of bytes after the header, is longer than 2048 bytes, has an attribute running past the end, or has a known attribute of impossible size or content. It prints nothing on standard output and `glimpse: invalid message: <why>` on standard error, and exits 1.
- **R3** Lists every attribute in order, in the formats above, skipping padding whatever it contains.
- **R4** Decodes `MAPPED-ADDRESS` and `XOR-MAPPED-ADDRESS` for IPv4 and IPv6.
- **R5** Checks `FINGERPRINT`. If it is `bad`, prints every line, then `glimpse: check failed` on standard error, and exits 1.
- **R6** Checks integrity attributes when a password is given, with the same result on failure.

### `serve`

- **R7** Listens on UDP and TCP on the same host and port, and writes a line containing `listening on <address>` to standard error when both are ready. If either cannot be opened, exits 1.
- **R8** Answers a Binding request with a success response holding the source address, as in [What the server does](#what-the-server-does).
- **R9** Discards what that table says to discard, and keeps serving.
- **R10** Answers 420 to unknown comprehension-required attributes and ignores unknown optional ones.
- **R11** Serves RFC 3489 clients.
- **R12** Over TCP, handles messages split across reads and several in one read, and closes a connection whose header is invalid.
- **R13** Serves at most `--max-connections` TCP connections, closing further ones at once, and closes idle connections.
- **R14** On Ctrl-C (SIGINT), stops listening and exits 0 within two seconds.
- **R15** With credentials, authenticates as described, and signs successful and 420 responses.

### `query`

- **R16** Sends the request described in [What the client does](#what-the-client-does).
- **R17** Prints the reflexive address on one line, such as `127.0.0.1:52114` or `[::1]:52114`, and exits 0.
- **R18** Ignores messages that do not count, and takes `MAPPED-ADDRESS` when there is no `XOR-MAPPED-ADDRESS`.
- **R19** On an error response prints `glimpse: error <code>: <reason>` and exits 1.
- **R20** Retransmits as described and gives up with `glimpse: no response from <address> after <n> requests`, exit 1.
- **R21** With `--transport tcp`, uses one TCP connection, reads exactly one message at a time, and fails if the connection ends or `--timeout` passes first.
- **R22** With credentials, checks the integrity of responses. A failure is reported as `glimpse: integrity check failed`, exit 1.

### `probe`

- **R23** Uses **one** UDP socket to run a transaction with `SERVER_A`, then one with `SERVER_B`, and prints:

  ```text
  local 127.0.0.1:27183
  mapped 203.0.113.5:40000 from 127.0.0.1:3478
  mapped 203.0.113.5:40001 from 127.0.0.1:3479
  mapping: endpoint-dependent
  ```

  `local` is the socket's port with the address this host would use to reach `SERVER_A` (or the `--bind` address if it names one). The verdict is:

  | Verdict | When |
  |---|---|
  | `no NAT` | Both mapped addresses equal `local` |
  | `endpoint-independent` | The two mapped addresses are equal to each other, but not to `local` |
  | `endpoint-dependent` | The two mapped addresses differ |

  An **endpoint-independent** mapping ([RFC 4787](https://www.rfc-editor.org/rfc/rfc4787#section-4.1)) means a peer can reach you at the address a STUN server told you, provided the router's filtering allows it. With an endpoint-dependent one, that address is only good for talking to the STUN server, and you need a relay.

- **R24** If either transaction fails, exits 1 with the same messages as `query`.

### General

- **R25** Applies configuration precedence, and rejects unknown keys and bad values with exit 2.
- **R26** `--help` and `--version` work.

## Limits and timeouts

| Limit | Value |
|---|---|
| Message size | 2048 bytes |
| TCP connections | `--max-connections` (64) |
| Time for a TCP connection to complete a message | `--idle-timeout` (60 s) |
| UDP transaction | From `--rto`, `--rc`, `--rm` (39.5 s) |
| TCP transaction, including connecting | `--timeout` (39.5 s) |

## Errors and exit codes

| Code | Meaning |
|---|---|
| 0 | Success |
| 1 | The operation failed: bad message, no response, error response, failed integrity, cannot bind or connect |
| 2 | Usage or configuration error |

Errors go to standard error as `glimpse: <message>`. (Usage errors found by the argument parser use its own format.) Results go to standard output and logs to standard error.

## Acceptance criteria

1. `glimpse decode` reproduces the four lines of each RFC 5769 sample as `ok`.
2. `glimpse query` against `glimpse serve` prints the client's own address over UDP and over TCP, with and without credentials.
3. A wrong password gives `error 401`.
4. With one datagram in two lost, `query` still succeeds.
5. `glimpse probe` against two local servers says `no NAT`.
6. `cargo clippy --all-targets -- -D warnings` and `cargo test` pass.
7. Every stage of the harness passes.
