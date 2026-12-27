# 41. RADIUS server and test client: specification

## Scope

You build `warden`: a **RADIUS** server that decides who may log in, and a test client that asks it. RADIUS (Remote Authentication Dial-In User Service) is what a Wi-Fi access point, VPN gateway or switch speaks to a central server when somebody types a password.

This page teaches everything you need. The documents behind it, for further reading:

- [RFC 2865](https://www.rfc-editor.org/rfc/rfc2865): the protocol, packet format, password hiding and attributes
- [RFC 3579, section 3.2](https://www.rfc-editor.org/rfc/rfc3579#section-3.2): the `Message-Authenticator` attribute
- [RFC 5080, section 2.2](https://www.rfc-editor.org/rfc/rfc5080#section-2.2): retransmission and duplicate detection
- [draft-ietf-radext-deprecating-radius](https://datatracker.ietf.org/doc/draft-ietf-radext-deprecating-radius/): the fixes for the 2024 [BlastRADIUS](https://www.blastradius.fail/) attack. It was still a draft when this was written.

**Implemented:** `Access-Request`, `Access-Accept`, `Access-Reject` and `Access-Challenge` over UDP and IPv4; PAP and CHAP passwords; a second factor by challenge; reply attributes including vendor-specific ones; `Proxy-State`; `Message-Authenticator`; duplicate detection; client retransmission.

**Left out:**

- **Accounting** (RFC 2866, port 1813).
- **EAP** (the Wi-Fi "enterprise" methods), **MS-CHAP**, tunnel attributes.
- **Proxying** to other RADIUS servers.
- **TLS and DTLS** transports (RadSec), and RADIUS/1.1.
- **Status-Server**, dynamic authorization (RFC 5176), IPv6, and attribute dictionary files.

Where `warden` chooses something the RFCs leave open, or departs from them, the rule is marked *(our choice)*.

> **RADIUS over UDP is weak.** Its protection rests on MD5 and a shared secret, and only the password is hidden: names and reply attributes travel in the clear. The current guidance is to move to TLS. You build the UDP form because it is what you will meet on real networks, and because its weaknesses teach a lot. Keep `warden` on `127.0.0.1`, and use it only with test passwords.

## Command line

```text
warden serve [--config <FILE>] [--host <IP>] [--port <PORT>]
             [--cache-ttl <SECS>] [--challenge-ttl <SECS>]

warden auth  [--config <FILE>] [--host <HOST>] [--port <PORT>]
             [--secret <SECRET>] [--password <PASSWORD>]
             [--method pap|chap] [--nas-id <ID>] [--answer <CODE>]
             [--timeout-ms <MS>] [--retries <N>]
             [--id <0-255>] [--authenticator <32 HEX DIGITS>]
             <USER>
```

| Subcommand | What it does |
|---|---|
| `serve` | Answer `Access-Request` packets |
| `auth` | Test client: send one login, print the answer |

| Flag | Default | Allowed | Meaning |
|---|---|---|---|
| `--config` | none | a readable TOML file | See [Configuration](#configuration) |
| `--host` | `127.0.0.1` | `serve`: an IPv4 address. `auth`: an address or host name | Where to listen, or where the server is |
| `--port` | `1812` | 1 to 65535 | UDP port |
| `--cache-ttl` | `10` | 5 to 30 | Seconds a reply is remembered for retransmissions |
| `--challenge-ttl` | `60` | 1 to 300 | Seconds a challenge may be answered |
| `--secret` | none | 1 byte or more | The shared secret. Required for `auth` |
| `--password` | read from stdin | up to 128 bytes | The user's password |
| `--method` | `pap` | `pap`, `chap` | How the password is sent |
| `--nas-id` | `warden` | 1 to 253 bytes | Sent as `NAS-Identifier` |
| `--answer` | read from stdin | up to 128 bytes | Answer to a challenge |
| `--timeout-ms` | `2000` | 100 to 60000 | Wait before the first retransmission |
| `--retries` | `2` | 0 to 10 | Retransmissions of each request |
| `--id` | random | 0 to 255 | Identifier of the first request |
| `--authenticator` | random | 32 hex digits | Request Authenticator of the first request |

`USER` is 1 to 253 bytes. `--id` and `--authenticator` exist to reproduce a packet byte for byte. Never fix the authenticator in real use.

Without `--password` (or `WARDEN_PASSWORD`), `auth` reads one line from standard input and removes the line ending. A password on the command line can be seen by other users of the machine, which is why the other two ways exist.

`warden --help`, `warden --version` and `warden <subcommand> --help` work and exit 0.

## Configuration

`--config <FILE>` (or `WARDEN_CONFIG`) names a TOML file. `serve` needs one, because clients and users live in it. Unknown keys are an error. One file may serve both sides: each ignores the other's keys.

```toml
host = "127.0.0.1"
port = 1812
cache_ttl = 10
challenge_ttl = 60

# Used by `auth` only.
secret = "testing123"
timeout_ms = 2000
retries = 2

# One table per device allowed to ask. The source address selects the secret.
[[client]]
address = "127.0.0.1"
secret = "testing123"
require_message_authenticator = true   # the default

# One table per user.
[[user]]
name = "nemo"
password = "arctangent"

[[user]]
name = "flopsy"
password = "arctangent"
code = "246810"                        # ask for this as a second factor
service_type = 2
framed_ip = "10.0.0.7"
reply_message = "Welcome, flopsy"
session_timeout = 3600

[[user.vendor]]                        # belongs to the user above
id = 32473
type = 1
value = "netadmin"
```

| Key | In | Allowed |
|---|---|---|
| `address` | `client` | IPv4 address, unique |
| `secret` | `client` | not empty |
| `require_message_authenticator` | `client` | boolean, default `true` |
| `name` | `user` | 1 to 253 bytes, unique |
| `password` | `user` | 1 to 128 bytes, no zero bytes |
| `code` | `user` | 1 to 128 bytes, optional |
| `service_type`, `session_timeout` | `user` | 0 to 4294967295, optional |
| `framed_ip` | `user` | IPv4 address, optional |
| `reply_message` | `user` | 1 to 253 bytes, optional |
| `id` | `user.vendor` | 0 to 16777215 |
| `type` | `user.vendor` | 0 to 255 |
| `value` | `user.vendor` | 1 to 247 bytes |

`code` is a fixed string that stands in for a one-time code. A real system would compute a new one each time.

`serve` needs at least one `client`. A user whose own reply attributes would not fit in one packet is a configuration error.

The environment variables are `WARDEN_` followed by the name in capitals: `WARDEN_CONFIG`, `WARDEN_HOST`, `WARDEN_PORT`, `WARDEN_CACHE_TTL`, `WARDEN_CHALLENGE_TTL`, `WARDEN_SECRET`, `WARDEN_PASSWORD`, `WARDEN_TIMEOUT_MS`, `WARDEN_RETRIES`.

Precedence, highest first: **flag, environment variable, configuration file, default**.

`RUST_LOG` sets the log level; the default is `info`. Logs go to standard error.

## Protocol

### Overview

Three parties take part, and only two speak RADIUS:

```text
user  <-- anything -->  NAS (the RADIUS client)  <-- RADIUS/UDP -->  RADIUS server
```

The **NAS** (network access server) is the access point or gateway the user connects to. It forwards the login to the server and obeys the verdict. `warden auth` plays the NAS.

The transport is **UDP**, one packet per datagram. The assigned port is **1812**. It is above 1023, so it needs no privileges, and `warden` uses it as is. The client speaks first. A session is one request and one reply, or two such pairs when the server sends a challenge. There is no connection to open or close.

The two sides share a **secret** that never crosses the network. The server picks the secret by the **source IP address** of the request, never by anything written inside it.

### Message format

```text
 0                   1                   2                   3
 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|     Code      |  Identifier   |            Length             |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|                                                               |
|                    Authenticator (16 bytes)                   |
|                                                               |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|  Attributes ...
+-+-+-+-+-+-+-+-+-+-+-+-+-
```

| Offset | Size | Field | Type | Values |
|---|---|---|---|---|
| 0 | 1 | Code | unsigned | 1 `Access-Request`, 2 `Access-Accept`, 3 `Access-Reject`, 11 `Access-Challenge` |
| 1 | 1 | Identifier | unsigned | Chosen by the client; the reply copies it |
| 2 | 2 | Length | unsigned, big-endian | Whole packet, 20 to 4096 |
| 4 | 16 | Authenticator | bytes | See [the two authenticators](#the-two-authenticators) |
| 20 | Length − 20 | Attributes | list | See below |

Attributes follow each other with no padding:

```text
+--------+--------+--------------------
|  Type  | Length |  Value ...
+--------+--------+--------------------
```

| Offset | Size | Field | Values |
|---|---|---|---|
| 0 | 1 | Type | Which attribute |
| 1 | 1 | Length | Type, length and value together: at least 2, so at most 253 bytes of value |
| 2 | Length − 2 | Value | Depends on the type |

### Framing

One datagram holds one packet. The `Length` field, not the size of the datagram, says where the packet ends:

- Bytes after `Length` are padding and are ignored.
- A datagram shorter than `Length` is dropped.
- A `Length` below 20 or above 4096 is dropped.

The attributes must fill `Length − 20` bytes exactly. An attribute whose length is below 2, or that runs past the end, makes the whole packet malformed. UDP delivers each datagram whole or not at all, so a packet is never split across reads, and one read never holds two.

### Attribute value types

| Type | Bytes on the wire |
|---|---|
| `text` | 1 to 253 bytes of UTF-8, **no** terminating zero |
| `string` | 1 to 253 arbitrary bytes |
| `address` | 4 bytes, IPv4 in network order |
| `integer` | 4 bytes, big-endian |

### Attributes

| Code | Name | Type | In | Meaning |
|---|---|---|---|---|
| 1 | `User-Name` | text | Request | Who is logging in |
| 2 | `User-Password` | string, 16 to 128, a multiple of 16 | Request | The [hidden password](#user-password-pap) |
| 3 | `CHAP-Password` | 17 bytes | Request | [CHAP](#chap) identifier and response |
| 4 | `NAS-IP-Address` | address | Request | Which device is asking |
| 6 | `Service-Type` | integer | Accept | Kind of service: 2 means Framed |
| 8 | `Framed-IP-Address` | address | Accept | Address to give the user |
| 18 | `Reply-Message` | text | Accept, Challenge | Text for the user |
| 24 | `State` | string | Challenge, then Request | Opaque token, sent back unchanged |
| 26 | `Vendor-Specific` | see below | Accept | Extensions owned by a vendor |
| 27 | `Session-Timeout` | integer | Accept | Seconds the session may last |
| 32 | `NAS-Identifier` | text | Request | Which device is asking, by name |
| 33 | `Proxy-State` | string | any | A proxy's note to itself, [echoed](#proxy-state) |
| 60 | `CHAP-Challenge` | string | Request | The CHAP challenge |
| 80 | `Message-Authenticator` | 16 bytes | any | [Signature of the packet](#message-authenticator) |

A server ignores attributes it does not know.

The value of `Vendor-Specific` holds a vendor's number (its IANA private enterprise number; 32473 is reserved for documentation) and then, by convention, sub-attributes in the same type-length-value shape:

```text
| Vendor-Id (4 bytes) | Vendor-Type (1) | Vendor-Length (1) | value ... |
```

`Vendor-Length` counts itself, the type and the value. `warden` sends one sub-attribute per `Vendor-Specific` attribute.

### The two authenticators

**Request Authenticator.** In an `Access-Request` the field is 16 random bytes, new for every new identifier. It must be unpredictable: it is the only thing that makes the hidden password and the reply different each time.

**Response Authenticator.** In a reply the field is an MD5 digest, which shows that the sender knows the secret and saw this request:

```text
MD5( Code | Identifier | Length | RequestAuthenticator | reply attributes | secret )
```

`|` means concatenation. In words: take the reply as it will be sent, but with the request's authenticator in the authenticator field; append the secret; hash; put the digest in the authenticator field.

### Message-Authenticator

The Response Authenticator uses MD5 in a way that the BlastRADIUS attack can forge. `Message-Authenticator` closes the hole. It is an [HMAC](https://www.rfc-editor.org/rfc/rfc2104)-MD5 of the whole packet, keyed with the secret:

| Packet | Authenticator field while computing | Its own 16 value bytes while computing |
|---|---|---|
| Request | the Request Authenticator | zero |
| Reply | the **request's** authenticator | zero |

In a reply, compute it **first**, then the Response Authenticator, which therefore covers it.

`warden` puts it first among the attributes of every packet it sends, and accepts it anywhere in a packet it receives.

### User-Password (PAP)

The password is padded with zero bytes to a multiple of 16, then each 16-byte block `p1, p2, ...` is XORed with a hash. `S` is the secret and `RA` the Request Authenticator:

```text
b1 = MD5(S | RA)        c1 = p1 XOR b1
b2 = MD5(S | c1)        c2 = p2 XOR b2
bi = MD5(S | c(i-1))    ci = pi XOR bi

User-Password = c1 | c2 | ...
```

Each block's hash depends on the previous **hidden** block. The receiver computes the same hashes from the bytes it has, XORs them away and removes trailing zero bytes. This hides the password from a casual observer. It is not strong encryption.

An empty password still sends one block of zeros *(our choice)*.

### CHAP

With CHAP the password never travels, not even hidden. The NAS sends a challenge to the user's software, which answers with a digest:

```text
response = MD5( CHAP identifier (1 byte) | password | challenge )
CHAP-Password = identifier (1 byte) | response (16 bytes)
```

The challenge is the value of `CHAP-Challenge` if the request has one, and otherwise the Request Authenticator. `warden auth` sends no `CHAP-Challenge`, and uses the packet's Identifier as the CHAP identifier *(our choice)*.

The server must hold the password itself, not a one-way hash of it. That is the price of CHAP.

### Proxy-State

A proxy between NAS and server may add `Proxy-State` attributes. The server copies **all** of them, unchanged and in order, into its reply, whatever the reply is. `warden` puts them last.

### Requests the server accepts

The server applies these checks **in this order**. A packet that fails one of the first five is dropped: no reply at all.

| # | Check | Otherwise |
|---|---|---|
| 1 | Header and length rules of [Framing](#framing), and Code is 1 | drop |
| 2 | The source IP address is a configured client | drop |
| 3 | The attribute list is well formed *(our choice; RFC 2865 suggests a reject)* | drop |
| 4 | Any `Message-Authenticator` is single, 16 bytes and correct | drop |
| 5 | A `Message-Authenticator` is present, if the client requires one. If it does not require one, a request with `Proxy-State` still needs one | drop |
| 6 | Exactly one `User-Name` | `Access-Reject` |
| 7 | Exactly one of `User-Password` and `CHAP-Password` | `Access-Reject` |
| 8 | `NAS-IP-Address` or `NAS-Identifier` is present | `Access-Reject` |
| 9 | The password, CHAP response or challenge answer is right | `Access-Reject` |

An unknown user and a wrong password get the same reply.

### Replies

The server sends attributes in exactly this order.

| Reply | When | Attributes |
|---|---|---|
| `Access-Accept` | Everything is right | `Message-Authenticator`; then those configured for the user: `Service-Type`, `Framed-IP-Address`, `Reply-Message`, `Session-Timeout`, each `Vendor-Specific` in file order; then `Proxy-State` |
| `Access-Reject` | A check from 6 on fails | `Message-Authenticator`, `Proxy-State` |
| `Access-Challenge` | The password is right and the user has a `code` | `Message-Authenticator`, `Reply-Message` with the text `Enter your code`, `State`, `Proxy-State` |

A reply that would be longer than 4096 bytes, which long `Proxy-State` lists can cause, is not sent.

### Challenge and response

`State` is 16 bytes from the operating system's secure random source *(our choice)*. The NAS answers a challenge with a **new** `Access-Request`: new Identifier, new Request Authenticator, the same `User-Name`, the answer in `User-Password`, and the `State` unchanged.

```text
                  Access-Request (password right, user has a code)
   START ------------------------------------------------------------> CHALLENGED
                  reply: Access-Challenge, State = s

   CHALLENGED ----- Access-Request with State s, answer right ------> Access-Accept
   CHALLENGED ----- Access-Request with State s, answer wrong ------> Access-Reject
   CHALLENGED ----- challenge-ttl passes ---------------------------> forgotten
```

The server accepts a `State` only if it issued it, to the same user name and the same client address, within `challenge_ttl`, and it has not been used. Whatever the outcome, using it forgets it. Any other request carrying a `State` is rejected. The answer is always sent as `User-Password`, even if the first request used CHAP.

At most 1024 challenges wait at once; a new one then replaces the oldest.

### Timing

**Client.** It sends the request and waits `timeout_ms`. With no acceptable reply it sends **the same bytes from the same source port** again, at most `retries` times. Each wait is double the previous one, never more than 16 seconds, and varied at random by up to 10% either way so that many clients do not retry in step. After the last wait it gives up.

**Server.** Retransmissions happen because a reply was lost or was slow. A request is a **duplicate** of an earlier one when source address, source port, Identifier and Request Authenticator all match. For a duplicate the server resends the stored reply byte for byte and does nothing else: no second challenge, and no used-up `State`. A request with the same address, port and Identifier but a different authenticator is new, and replaces the entry. Entries last `cache_ttl` seconds, and at most 4096 are kept, oldest removed first. Packets that are dropped by checks 1 to 5 never touch this cache.

### What the client accepts

`auth` ignores a datagram, and keeps waiting, unless **all** of these hold:

- it comes from the server's address and port
- it is well formed, and its Code is 2, 3 or 11
- its Identifier equals the request's
- its Response Authenticator is correct
- it has a correct `Message-Authenticator` *(required, so very old servers will not work)*

### Example sessions

The secret is `testing123`. To keep the examples repeatable, the Request Authenticator is `00 01 02 ... 0f`; a real client never uses a predictable one. `C:` is the client, `S:` the server.

#### A PAP login

User `nemo`, password `arctangent`, sent with `--id 1 --authenticator 000102030405060708090a0b0c0d0e0f`:

```text
C:  01 01 00 46 00 01 02 03 04 05 06 07 08 09 0a 0b
    0c 0d 0e 0f 50 12 02 9b a6 61 21 7b c8 3e 5e f0
    78 8b 72 e8 b5 fb 01 06 6e 65 6d 6f 02 12 f7 9c
    6a be 15 93 1d 7f 7e 32 07 24 00 14 82 8b 20 08
    77 61 72 64 65 6e
```

| Offset | Bytes | Meaning |
|---|---|---|
| 0 | `01` | Code 1, `Access-Request` |
| 1 | `01` | Identifier 1 |
| 2 | `00 46` | Length 70 |
| 4 | `00 01 ... 0f` | Request Authenticator |
| 20 | `50 12` | Attribute 80 (`Message-Authenticator`), 18 bytes |
| 22 | `02 9b ... b5 fb` | HMAC-MD5 |
| 38 | `01 06 6e 65 6d 6f` | `User-Name`, 6 bytes, `nemo` |
| 44 | `02 12` | `User-Password`, 18 bytes |
| 46 | `f7 9c ... 82 8b` | `arctangent` padded to 16 and hidden |
| 62 | `20 08 77 61 72 64 65 6e` | `NAS-Identifier`, `warden` |

The server accepts. `nemo` has no reply attributes:

```text
S:  02 01 00 26 6a 7e ec e8 05 65 be 9d 0b 2d 62 63
    a7 cc be 9c 50 12 9a 39 9f 23 38 8d d3 5f f4 18
    b6 7c 60 42 8f 8f
```

| Offset | Bytes | Meaning |
|---|---|---|
| 0 | `02 01 00 26` | `Access-Accept`, Identifier 1, length 38 |
| 4 | `6a 7e ... be 9c` | Response Authenticator |
| 20 | `50 12 9a 39 ... 8f 8f` | `Message-Authenticator` |

With a wrong password the server sends instead:

```text
S:  03 01 00 26 13 b1 2f f0 26 26 4e 4a 8d 19 5e f2
    9d 64 4b b2 50 12 98 fe e0 cf ac 22 da cc 1f 5d
    5f 86 46 46 70 0a
```

#### Reply attributes

A user configured with `service_type = 2`, `framed_ip = "10.0.0.7"`, `reply_message = "Welcome, flopsy"` and one vendor attribute:

```text
S:  02 01 00 53 63 b3 2d 51 51 79 8d a6 e3 4f a1 61
    84 09 1d 16 50 12 f8 94 af a4 7a 5d 22 a8 21 3b
    12 42 18 e9 b6 0a 06 06 00 00 00 02 08 06 0a 00
    00 07 12 11 57 65 6c 63 6f 6d 65 2c 20 66 6c 6f
    70 73 79 1a 10 00 00 7e d9 01 0a 6e 65 74 61 64
    6d 69 6e
```

| Offset | Bytes | Meaning |
|---|---|---|
| 38 | `06 06 00 00 00 02` | `Service-Type` = 2 |
| 44 | `08 06 0a 00 00 07` | `Framed-IP-Address` = 10.0.0.7 |
| 50 | `12 11 57 ... 79` | `Reply-Message`, 17 bytes |
| 67 | `1a 10` | `Vendor-Specific`, 16 bytes |
| 69 | `00 00 7e d9` | Vendor 32473 |
| 73 | `01 0a 6e ... 6e` | Sub-attribute 1, 10 bytes, `netadmin` |

#### CHAP

The same login as the first example, with `--method chap`:

```text
C:  01 01 00 47 00 01 02 03 04 05 06 07 08 09 0a 0b
    0c 0d 0e 0f 50 12 80 4d 16 e2 bf 57 7e 93 97 b3
    97 2c 7d 19 bd 58 01 06 6e 65 6d 6f 03 13 05 90
    a9 e9 d1 a7 82 9b 60 34 19 cb 7d cd 4c 0f 31 20
    08 77 61 72 64 65 6e
```

At offset 44: `03 13` is `CHAP-Password` of 19 bytes, `05` the CHAP identifier, then the 16-byte response. This example uses identifier 5 to show that it need not equal the packet's; `warden auth --id 1` would use 1.

#### A challenge

User `alice` has a `code`. The password is right, so the server asks for the code. Here the `State` is `9a 1c ... f5 13`; yours will differ.

```text
S:  0b 01 00 49 6c 5f c3 bc 9d d5 ce a7 c0 60 02 22
    37 36 6c 80 50 12 d2 a6 12 37 0b 12 89 ad a2 9d
    ea 04 c2 1b 16 1e 12 11 45 6e 74 65 72 20 79 6f
    75 72 20 63 6f 64 65 18 12 9a 1c 5e 20 7b d3 4f
    0b 88 a2 6c 41 d0 e7 f5 13
C:  01 02 00 59 10 11 12 13 14 15 16 17 18 19 1a 1b
    1c 1d 1e 1f 50 12 d7 69 8b 7c 7a 77 a4 b5 eb d3
    a1 e1 eb 69 f9 e5 01 07 61 6c 69 63 65 02 12 88
    ba ea 7f 3f d4 64 fb 7a 97 5a ba b9 c9 a5 b6 20
    08 77 61 72 64 65 6e 18 12 9a 1c 5e 20 7b d3 4f
    0b 88 a2 6c 41 d0 e7 f5 13
```

The first packet: Code `0b` (11), then `Message-Authenticator`, `Reply-Message` (`12 11`, `Enter your code`) and `State` (`18 12`, 16 bytes). The second: Identifier 2, a new authenticator (`10 ... 1f`), the code `246810` hidden in `User-Password`, and the same `State` at the end. The server then answers with `Access-Accept` or `Access-Reject`.

### Error and edge-case examples

All use the first PAP request as their starting point.

| Input | Response |
|---|---|
| Only the first 19 bytes | Nothing |
| The first 69 bytes (`Length` says 70) | Nothing |
| Nine extra zero bytes after the 70 | The same reply as without them |
| `Length` = `00 13` (19) | Nothing |
| Code `02` sent to the server | Nothing |
| Last byte of the packet changed | Nothing: the `Message-Authenticator` is now wrong |
| Signed with the wrong secret | Nothing |
| From an address that is not a configured client | Nothing |
| `01 01 00 16 <authenticator> 01 01` (attribute length 1) | Nothing |
| Correctly signed, but with no `User-Password` or `CHAP-Password` | `Access-Reject` |
| The same request twice, from the same port | The same reply twice |
| Two different requests sent back to back | Two replies; each carries the Identifier of its request |

`warden auth` prints nothing for ignored datagrams. If nothing acceptable arrives, standard error says `no reply from <address>` and the exit code is 1.

### Client output

Standard output holds the reply's name, then one line for each attribute in the order received, except `Message-Authenticator`:

```text
Access-Accept
Service-Type: 2
Framed-IP-Address: 10.0.0.7
Reply-Message: Welcome, flopsy
Session-Timeout: 3600
Vendor-Specific: 32473/1 netadmin
Proxy-State: 0x6162
```

| Attribute | Printed as |
|---|---|
| `Service-Type`, `Session-Timeout` | decimal |
| `Framed-IP-Address` | dotted address |
| `Reply-Message` | the text |
| `Vendor-Specific` with a well-formed sub-attribute | `<vendor>/<type> <value>` |
| `State`, `Proxy-State` | `0x` and lower-case hex |
| Anything else, or a known one with the wrong size | `Attribute-<code>: 0x<hex>` |

In text from the network, every control character is printed as `?`.

On `Access-Challenge`, `auth` prints the challenge block, then takes the answer from `--answer` or from one line of standard input, sends the second request with the next Identifier (255 wraps to 0), and prints that reply's block. With no answer to give (end of input or an empty line), it stops. It answers at most 3 challenges in a row.

## Behavior

- **R1** The command line is as above. Usage errors, including values out of range, exit 2.
- **R2** Configuration is read and validated as above, with the stated precedence. Errors exit 1 and name what is wrong.
- **R3** `serve` logs `listening on <ip>:<port>` at info level once it can receive. A port in use is an error naming the address.
- **R4** Datagrams that break the framing rules, or whose Code is not 1, are dropped.
- **R5** Requests from unknown source addresses are dropped.
- **R6** Requests with a malformed attribute list are dropped.
- **R7** A wrong, repeated or wrongly sized `Message-Authenticator` drops the request.
- **R8** A missing one drops the request, unless the client is exempt and the request has no `Proxy-State`.
- **R9** Replies copy the Identifier, carry a correct `Message-Authenticator` first, and a correct Response Authenticator.
- **R10** `Proxy-State` is echoed unchanged and in order. Oversized replies are not sent.
- **R11** The request checks 6 to 8 lead to `Access-Reject`.
- **R12** PAP passwords of up to 128 bytes are verified.
- **R13** CHAP responses are verified against either source of the challenge.
- **R14** Unknown users are indistinguishable from wrong passwords.
- **R15** `Access-Accept` carries the user's attributes in the stated order.
- **R16** Users with a `code` are challenged with a fresh random `State`.
- **R17** A `State` works once, for its user and client, within its lifetime.
- **R18** Duplicate requests get the stored reply without reprocessing.
- **R19** `auth` builds requests with attributes in this order: `Message-Authenticator`, `User-Name`, `User-Password` or `CHAP-Password`, `NAS-Identifier`, then `State` in the answer to a challenge.
- **R20** Identifier and Request Authenticator are random unless given.
- **R21** `auth` acts only on replies that pass [What the client accepts](#what-the-client-accepts).
- **R22** Output and exit codes are as described.
- **R23** `auth` retransmits as described.
- **R24** `auth` answers challenges as described.
- **R25** Ctrl-C stops `serve` with exit 0.
- **R26** Passwords, codes and secrets are never logged, at any level.

## Limits and timeouts

| Limit | Value |
|---|---|
| Packet | 4096 bytes |
| Attribute value | 253 bytes |
| Password or code | 128 bytes |
| Stored replies | 4096, each for `cache_ttl` seconds |
| Waiting challenges | 1024, each for `challenge_ttl` seconds |
| Server receive wait | short enough that Ctrl-C takes effect within a second |
| Client wait | `timeout_ms`, doubling, at most 16 s |

The RFC asks for secrets at least 16 bytes long and hard to guess. `serve` logs a warning for a shorter one.

## Errors and exit codes

| Code | Meaning |
|---|---|
| 0 | `auth`: accepted. `serve`: stopped by Ctrl-C |
| 1 | Runtime error: configuration, socket, or no reply |
| 2 | Usage error |
| 3 | `auth`: rejected, or a challenge was left unanswered |

Errors go to standard error, starting with `error:`. A bad packet never stops the server.

## Acceptance criteria

- `cargo run -p draugr-harness -- 41 --bin <path>` passes.
- `warden auth` logs in to `warden serve` with PAP, with CHAP and through a challenge.
- No input from the network can panic either side.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
