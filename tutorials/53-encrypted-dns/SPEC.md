# 53. Encrypted DNS forwarder: specification

The program is called `hush`. It takes ordinary DNS queries on your own machine and sends them to a resolver over an encrypted, authenticated channel: **DNS over TLS** (DoT) or **DNS over HTTPS** (DoH).

## Scope

In:

- A forwarder that listens for plain DNS over UDP and TCP
- DoT upstreams ([RFC 7858](https://www.rfc-editor.org/rfc/rfc7858)) and DoH upstreams ([RFC 8484](https://www.rfc-editor.org/rfc/rfc8484))
- The **strict privacy profile** of [RFC 8310](https://www.rfc-editor.org/rfc/rfc8310), authenticating by domain name (or IP address) with certificates
- Persistent, pipelined DoT connections ([RFC 7766](https://www.rfc-editor.org/rfc/rfc7766))
- Query padding ([RFC 7830](https://www.rfc-editor.org/rfc/rfc7830), [RFC 8467](https://www.rfc-editor.org/rfc/rfc8467))
- A `probe` subcommand that tests upstreams

Out: serving DoT or DoH yourself, DNS over QUIC, a cache, DNSSEC validation, SPKI pinning, opportunistic privacy, EDNS Client Subnet, TCP Fast Open, DoH URI templates with variables other than `dns`, discovery of resolvers, and zone transfers.

## Command line

```text
hush serve [OPTIONS]
hush probe [OPTIONS] <NAME>
hush --help | --version
```

| Option             | Commands       | Default          | Meaning |
|--------------------|----------------|------------------|---------|
| `--config <FILE>`  | both           | none             | TOML configuration file |
| `--upstream <U>`   | both           | none             | An upstream; repeat it for several, in order of preference |
| `--ca <FILE>`      | both           | system roots     | PEM file of the only certificate authorities to trust |
| `--timeout-ms <N>` | both           | `5000`           | Time limit for one attempt at one upstream, 100 to 60000 |
| `--doh-method <M>` | both           | `post`           | `post` or `get` |
| `--listen <ADDR>`  | `serve`        | `127.0.0.1:5300` | Address for UDP and TCP, both on the same port |
| `--idle-ms <N>`    | `serve`        | `10000`          | Close an idle connection after this long, 100 to 600000 |
| `--max-inflight <N>` | `serve`      | `256`            | Most queries being forwarded at once, 1 to 4096 |
| `--max-clients <N>` | `serve`       | `64`             | Most client TCP connections at once, 1 to 1024 |
| `--type <T>`       | `probe`        | `a`              | `a`, `aaaa`, `mx`, `ns` or `txt` |

There is **no default upstream**: which company sees your queries is your decision. There is no option that turns certificate checking off.

### Upstream syntax

`URL` or `URL,IP`.

| Upstream                                  | Protocol | Connects to            | Name checked in the certificate |
|-------------------------------------------|----------|------------------------|---------------------------------|
| `tls://192.0.2.1`                         | DoT      | 192.0.2.1 port 853     | the IP address 192.0.2.1 |
| `tls://dns.example:8853,192.0.2.1`        | DoT      | 192.0.2.1 port 8853    | `dns.example` |
| `https://dns.example/dns-query,192.0.2.1` | DoH      | 192.0.2.1 port 443     | `dns.example` |

- The scheme is `tls` or `https`. Anything else is an error.
- A `tls` URL has no path. An `https` URL with an empty path, or `/`, means `/dns-query`.
- If the host is a **name**, `,IP` is required: `hush` may be the machine's resolver, so it never asks the system to look up its own upstream. This is called *bootstrapping*.
- If the host is an IP literal, `,IP` is not allowed. An IPv6 literal is written in brackets (`tls://[2001:db8::1]`).

### `probe` output

`probe` sends one query to each upstream, in order, and prints one line for each on standard output:

```text
tls://dns.test:8853 NOERROR answers=1 time=12ms
https://dns.test/dns-query error: certificate is not valid for dns.test
```

- The line starts with the upstream's URL (without `,IP`), written as the user gave it.
- On success: the response code (`NOERROR`, `FORMERR`, `SERVFAIL`, `NXDOMAIN`, `NOTIMP`, `REFUSED`, or `RCODE<n>`), `answers=` the header's ANCOUNT, and `time=` in whole milliseconds. Any valid response counts as success, whatever its code.
- On failure: `error:` and a reason in your own words.
- Exit code 0 if at least one upstream succeeded, 1 if none did.

## Configuration

```toml
listen = "127.0.0.1:5300"
timeout_ms = 5000
idle_ms = 10000
max_inflight = 256
max_clients = 64
doh_method = "post"
# ca_file = "ca.pem"

[[upstream]]
url = "tls://one.one.one.one"
address = "1.1.1.1"

[[upstream]]
url = "https://cloudflare-dns.com/dns-query"
address = "1.0.0.1"
```

`address` is the `,IP` part of the command-line form. Unknown keys are errors.

Precedence, highest first: **flags, environment, file, defaults**. The variables are `HUSH_CONFIG`, `HUSH_LISTEN`, `HUSH_UPSTREAM` (upstreams separated by spaces), `HUSH_CA`, `HUSH_TIMEOUT_MS`, `HUSH_DOH_METHOD`, `HUSH_IDLE_MS`, `HUSH_MAX_INFLIGHT` and `HUSH_MAX_CLIENTS`. A list of upstreams from a higher layer **replaces** the lower one; they are not merged.

## Protocol

### Overview

```text
              plain DNS (your machine only)            TLS
  client  <------------------------------->  hush  <=============>  resolver
 (dig, OS)     UDP or TCP, port 5300                 DoT: TCP 853
                                                     DoH: HTTPS 443
```

- `hush` is a **server** towards clients and a **client** towards resolvers.
- Clients speak first, on both sides. A plain DNS client sends a query; `hush` answers it with exactly one response.
- Towards a resolver, `hush` opens a TCP connection, completes a **TLS handshake** (TLS 1.2 or later) and only then sends DNS. It never sends a DNS message in cleartext to an upstream, not even after a failed handshake ([RFC 7858 §3.1](https://www.rfc-editor.org/rfc/rfc7858#section-3.1)).
- The standard ports are 853 for DoT and 443 for DoH. `hush` listens on the unprivileged port 5300; port 53 needs administrator rights, and 5353 belongs to multicast DNS.

A **strict privacy** client authenticates the resolver before trusting it: the certificate must chain to a trusted authority, be in date, and name the upstream in its `subjectAltName` ([RFC 8310 §8.1](https://www.rfc-editor.org/rfc/rfc8310#section-8.1)). The certificate's Subject field is not consulted. If that fails, `hush` closes the connection without sending a query.

### Message format

A DNS message is the same bytes on every transport ([RFC 1035 §4.1](https://www.rfc-editor.org/rfc/rfc1035#section-4.1)). `hush` is a forwarder: it reads a few parts and passes the rest through untouched. All integers are big-endian.

```text
+---------------------+
| Header   (12 bytes) |
+---------------------+
| Question            |  QDCOUNT entries
+---------------------+
| Answer              |  ANCOUNT records
| Authority           |  NSCOUNT records
| Additional          |  ARCOUNT records (an OPT record lives here)
+---------------------+
```

| Offset | Size | Field   | Meaning |
|--------|------|---------|---------|
| 0      | 2    | ID      | Chosen by the asker, copied into the response |
| 2      | 2    | flags   | See below |
| 4      | 2    | QDCOUNT | Questions. `hush` accepts exactly 1 |
| 6      | 2    | ANCOUNT | Answer records |
| 8      | 2    | NSCOUNT | Authority records |
| 10     | 2    | ARCOUNT | Additional records |

Flags, from the most significant bit: `QR` (1 bit, 1 in a response), `Opcode` (4 bits, 0 is a standard query), `AA`, `TC` (truncated), `RD` (recursion desired), `RA` (recursion available), `Z`, `AD`, `CD`, `RCODE` (4 bits).

| RCODE | Name     |
|-------|----------|
| 0     | NOERROR  |
| 1     | FORMERR  |
| 2     | SERVFAIL |
| 3     | NXDOMAIN |
| 4     | NOTIMP   |
| 5     | REFUSED  |

**Question:** a name, then QTYPE (2 bytes) and QCLASS (2 bytes, 1 is `IN`). A **name** is a series of labels, each a length byte (1 to 63) followed by that many bytes, ended by a zero byte; 255 bytes at most. The types `probe` can ask for are A = 1, NS = 2, MX = 15, TXT = 16 and AAAA = 28.

**Resource record:** a name, TYPE (2), CLASS (2), TTL (4, seconds), RDLENGTH (2) and RDLENGTH bytes of data. In responses a name may be, or may end with, a **compression pointer**: two bytes whose top two bits are `11`, giving an offset from the start of the message ([RFC 1035 §4.1.4](https://www.rfc-editor.org/rfc/rfc1035#section-4.1.4)). To find where a record ends you only need to skip the name, never to follow the pointer.

**OPT record** (EDNS(0), [RFC 6891](https://www.rfc-editor.org/rfc/rfc6891)): a pseudo-record with TYPE 41, an empty name (one zero byte), CLASS holding the sender's largest UDP payload size, TTL holding extra flags (**not** a time), and data made of options: code (2), length (2), bytes. The one option `hush` handles is **Padding**, code 12, whose bytes should be zero.

### Framing

| Transport | Where one message ends |
|-----------|------------------------|
| UDP       | One datagram holds exactly one message |
| TCP (client side) | A 2-byte length, then that many bytes ([RFC 1035 §4.2.2](https://www.rfc-editor.org/rfc/rfc1035#section-4.2.2)) |
| DoT       | The same 2-byte length framing, inside TLS ([RFC 7858 §3.3](https://www.rfc-editor.org/rfc/rfc7858#section-3.3)) |
| DoH       | The HTTP message body is one DNS message, with **no** length prefix |

A message is at most 65535 bytes. TCP and TLS are byte streams: a prefix or a message may arrive in pieces, and one read may hold several messages. Send the prefix and its message in one write.

### Messages from a client

Each message from a client is handled by the first row that applies.

| The message                                                 | What `hush` does |
|-------------------------------------------------------------|------------------|
| Shorter than 12 bytes                                       | Nothing on UDP; closes the connection on TCP |
| `QR` is 1 (it is a response)                                | The same |
| Opcode is not 0                                             | Answers NOTIMP |
| QDCOUNT is not 1, or the question is cut off, uses a compression pointer, or has a label over 63 or a name over 255 bytes | Answers FORMERR |
| The records after the question do not parse, or end before or after the message does | Answers FORMERR |
| `max_inflight` queries are already being forwarded          | Answers SERVFAIL at once |
| Anything else                                               | Forwards it |

### Responses that `hush` writes itself

**FORMERR and NOTIMP** are 12 bytes: the query's ID; flags with `QR` = 1, `RA` = 1, the query's Opcode and `RD`, everything else 0, and the RCODE; all four counts 0.

```text
C: 12 34 01 00 00 02 00 00 00 00 00 00                    QDCOUNT 2
S: 12 34 81 81 00 00 00 00 00 00 00 00                    FORMERR

C: ab cd 11 00 00 00 00 00 00 00 00 00                    Opcode 2 (STATUS)
S: ab cd 91 84 00 00 00 00 00 00 00 00                    NOTIMP
```

**SERVFAIL** has the same header rules, with QDCOUNT 1 and the query's question copied. If the query had an OPT record, the response ends with this 11-byte one (ARCOUNT 1):

```text
00  00 29  04 d0  00 00 00 00  00 00        name ".", OPT, size 1232, no flags, no options
```

**Truncation.** A UDP client can take a response no longer than the CLASS of the OPT record in its query (values below 512 count as 512), or 512 bytes if it had none. A longer response is replaced with: the response's header with `TC` = 1, QDCOUNT 1 and ANCOUNT and NSCOUNT 0; the question; and, if the query had an OPT record, the 11 bytes above (ARCOUNT 1, otherwise 0). The client then asks again over TCP, where nothing is truncated.

### Forwarding over DoT

`hush` keeps **one connection per DoT upstream**, opened when first needed and then reused ([RFC 7858 §3.4](https://www.rfc-editor.org/rfc/rfc7858#section-3.4)).

- **Pipelining:** send each query as soon as it arrives; do not wait for earlier answers ([RFC 7766 §6.2.1.1](https://www.rfc-editor.org/rfc/rfc7766#section-6.2.1.1)).
- **IDs:** two clients may pick the same ID, so `hush` gives each forwarded query an ID that no other query in flight on that connection has, and puts the client's ID back in the response.
- **Matching:** responses may arrive in any order ([RFC 7766 §7](https://www.rfc-editor.org/rfc/rfc7766#section-7)). A response belongs to a query only if `QR` is 1, the ID is the same, and it has no question or has the same question (names compared ignoring ASCII case; type and class exactly). A response that matches nothing is dropped.
- A length prefix below 12 makes the connection unusable: close it.

### Forwarding over DoH

Each query is one HTTP request to the URL of the upstream. Set the DNS ID to **0** ([RFC 8484 §4.1](https://www.rfc-editor.org/rfc/rfc8484#section-4.1)), so that equal questions make equal requests.

With `post` (the default):

```text
C: POST /dns-query HTTP/1.1\r\n
C: host: dns.example\r\n
C: accept: application/dns-message\r\n
C: content-type: application/dns-message\r\n
C: content-length: 29\r\n
C: \r\n
C: <29 bytes of DNS message>
```

With `get`, the message is encoded with **base64url** ([RFC 4648 §5](https://www.rfc-editor.org/rfc/rfc4648#section-5)) **without** `=` padding, as the `dns` parameter:

```text
C: GET /dns-query?dns=AAABAAABAAAAAAAAB2V4YW1wbGUDY29tAAABAAE HTTP/1.1\r\n
C: host: dns.example\r\n
C: accept: application/dns-message\r\n
C: \r\n
```

Header order does not matter. Header names are written in lowercase (HTTP/2 requires it, and Rust HTTP libraries do it for HTTP/1.1 too). Offer both `h2` and `http/1.1` in the TLS ALPN extension; HTTP/2 is the recommended minimum ([§5.2](https://www.rfc-editor.org/rfc/rfc8484#section-5.2)) and HTTP/1.1 must still work.

The response:

```text
S: HTTP/1.1 200 OK\r\n
S: content-type: application/dns-message\r\n
S: content-length: 45\r\n
S: cache-control: max-age=3600\r\n
S: \r\n
S: <45 bytes of DNS message>
```

- A DNS answer of any kind, including SERVFAIL and NXDOMAIN, comes with a `2xx` status ([§4.2.1](https://www.rfc-editor.org/rfc/rfc8484#section-4.2.1)).
- The attempt **fails** if the status is not `2xx`, the `content-type` is not `application/dns-message`, the body is shorter than 12 or longer than 65535 bytes, `QR` is 0, or the question differs from the one asked.
- Redirects are not followed, proxies from the environment are not used, and cookies are not stored.
- **Age** ([§5.1](https://www.rfc-editor.org/rfc/rfc8484#section-5.1)): if an HTTP cache held the response, it has an `age` header giving seconds. Subtract it from the TTL of every record in the answer, authority and additional sections, stopping at 0. Leave the OPT record alone.

### Padding

Ciphertext is as long as the plaintext, so the size of a query hints at the name in it. Padding rounds sizes up.

- If the client's query has an OPT record, `hush` removes any Padding option from it and adds its own as the **last** option, so that the DNS message (not counting a TCP length prefix) is a multiple of **128** bytes ([RFC 8467 §4.1](https://www.rfc-editor.org/rfc/rfc8467#section-4.1)). The padding bytes are zero. RDLENGTH grows to match. Zero bytes of padding still need the 4-byte option header. If the result would exceed 65535 bytes, do not pad.
- If the query has no OPT record, it is forwarded as it is. (A real stub would add one; this subset does not.)
- If the OPT record is not the last record of a message, leave it unchanged: moving bytes would break the compression pointers after it.
- Padding must not travel over a plaintext link ([RFC 7830 §6](https://www.rfc-editor.org/rfc/rfc7830#section-6)), so before answering a client, remove the Padding option from the response's OPT record (and fix RDLENGTH). This happens before the truncation check.

A padded query for `example.com`, 128 bytes:

```text
0000: 00 00 01 00 00 01 00 00 00 00 00 01 07 65 78 61   header: ARCOUNT 1; "\x07exa
0010: 6d 70 6c 65 03 63 6f 6d 00 00 01 00 01            mple\x03com\0", type A, class IN
001d: 00 00 29 04 d0 00 00 00 00 00 58                  OPT, size 1232, RDLENGTH 0x58 = 88
0028: 00 0c 00 54                                       option 12 (padding), length 84
002c: 00 00 ... 00                                      84 zero bytes, up to offset 128
```

### Connection states

One DoT upstream connection:

| State      | Event                                   | Next state, and action |
|------------|-----------------------------------------|------------------------|
| Closed     | A query is to be sent                   | Connecting |
| Connecting | TCP and TLS complete, certificate valid | Open; send the queued queries |
| Connecting | Any failure or the time limit           | Closed; the waiting queries fail this attempt, or dial again within their own time limit |
| Open       | Query                                   | Open; send it |
| Open       | Matching response                       | Open; answer the client |
| Open       | No query in flight for `idle_ms`        | Closed; send TLS `close_notify` |
| Open       | The resolver closes or resets           | Closed; queries in flight are sent once more on a new connection |
| Open       | An attempt times out and nothing has arrived since its query was sent | Closed; the connection is presumed dead |

### Timing and failover

- Upstreams are tried **in the order given**, for each query. An attempt fails on a connection or handshake error, a bad certificate, a DoH failure listed above, or after `timeout_ms` without a matching response (connecting included).
- A failed attempt moves on to the next upstream. When all have failed, the client gets SERVFAIL.
- A valid response with any RCODE, including SERVFAIL, is an answer: pass it on and do not try another upstream.
- There is no retransmission towards upstreams: TCP handles loss. A client that retries over UDP makes a new query.
- A client TCP connection is closed after `idle_ms` with nothing to read and nothing owed to it. A connection over `max_clients` is closed as soon as it is accepted.
- On the client side, TCP queries on one connection are forwarded concurrently and answered **as each completes**, in any order ([RFC 7766 §6.2.1.1](https://www.rfc-editor.org/rfc/rfc7766#section-6.2.1.1)). A client may send its queries and then shut down its sending side; it still receives the answers.

### Example sessions

#### A query over UDP, forwarded over DoT

The client asks for the A record of `example.com`; 29 bytes:

```text
C: 12 34 01 00 00 01 00 00 00 00 00 00 07 65 78 61 6d 70 6c 65 03 63 6f 6d 00 00 01 00 01
```

| Bytes | Field |
|-------|-------|
| `12 34` | ID |
| `01 00` | flags: a standard query with `RD` |
| `00 01` `00 00` `00 00` `00 00` | QDCOUNT 1, others 0 |
| `07` `65 78 61 6d 70 6c 65` | label "example" |
| `03` `63 6f 6d` `00` | label "com", end of name |
| `00 01` `00 01` | type A, class IN |

`hush` connects, shakes hands and sends the message with its length, `00 1d`, and an ID of its own, here `9a 01`:

```text
--- TCP connect, TLS handshake ---
C: 00 1d 9a 01 01 00 00 01 00 00 00 00 00 00 07 65 78 61 6d 70 6c 65 03 63 6f 6d 00 00 01 00 01
S: 00 2d 9a 01 81 80 00 01 00 01 00 00 00 00 07 65 78 61 6d 70 6c 65 03 63 6f 6d 00 00 01 00 01
S:       c0 0c 00 01 00 01 00 00 0e 10 00 04 c0 00 02 01
--- idle for idle_ms ---
C: TLS close_notify, TCP close
```

The 45-byte response decodes as:

| Bytes | Field |
|-------|-------|
| `9a 01` | the ID `hush` chose |
| `81 80` | `QR`, `RD`, `RA`, NOERROR |
| `00 01` `00 01` `00 00` `00 00` | one question, one answer |
| 17 bytes | the question again |
| `c0 0c` | name: a pointer to offset 12 |
| `00 01` `00 01` | type A, class IN |
| `00 00 0e 10` | TTL 3600 |
| `00 04` `c0 00 02 01` | 4 bytes: 192.0.2.1 |

The client receives the same 45 bytes without the length, and with its own ID `12 34`.

#### The same query over DoH

The request is the one shown under [Forwarding over DoH](#forwarding-over-doh), its body being the 29-byte query with ID `00 00`. The response body is the 45-byte response with ID `00 00`; the client gets it with ID `12 34`.

#### When every upstream fails

```text
C: 12 34 01 00 00 01 00 00 00 00 00 00 07 65 78 61 6d 70 6c 65 03 63 6f 6d 00 00 01 00 01
S: 12 34 81 82 00 01 00 00 00 00 00 00 07 65 78 61 6d 70 6c 65 03 63 6f 6d 00 00 01 00 01
```

#### Delivery cases

- A resolver may deliver `00 2d` in one TLS record and the 45 bytes in two more. The result is the same.
- A resolver may answer two pipelined queries in one record: `00 2d ... 00 2d ...`, second query first. Each client gets its own answer.
- A TCP client may send `00 1d <query 1> 00 1d <query 2>` in one write, or one byte at a time.
- A response with the right ID but another question is ignored; `hush` keeps waiting.

## Behavior

Command line and `probe`:

- **R1** The command line, options and ranges are as above. A usage or configuration error (no upstream, bad URL, a name without `,IP`, unknown key, value out of range, unreadable `ca_file`) exits with code 2 and a message on standard error.
- **R2** Settings follow the precedence: flags, environment, file, defaults.
- **R3** `probe` prints one line per upstream as described and exits 0 if any succeeded, else 1.

Security:

- **R4** A DNS message is sent to an upstream only inside TLS, after the certificate has been verified for the upstream's name or address. There is no fallback.
- **R5** With `--ca`, only the authorities in that file are trusted.

DoT and DoH:

- **R6** DoT messages carry a 2-byte length and survive arbitrary splitting and joining.
- **R7** DoH requests follow the POST and GET forms above, with ID 0.
- **R8** A DoH response is rejected under the conditions listed above; redirects are not followed.
- **R9** The `age` header lowers the TTLs.

Serving clients:

- **R10** A forwarded response reaches the client with the client's ID and otherwise unchanged, apart from padding, age and truncation.
- **R11** Invalid client messages are handled as in the table.
- **R12** The DoT connection is reused, and queries are pipelined.
- **R13** Upstream IDs are unique among queries in flight; responses are matched by ID and question, in any order.
- **R14** A closed or dead DoT connection is replaced; queries in flight are resent once; idle connections are closed.
- **R15** TCP clients are served with the length framing, concurrently, and answered in completion order.
- **R16** Responses too large for a UDP client are truncated as described.
- **R17** Upstreams are tried in order; SERVFAIL when all fail; `timeout_ms` bounds each attempt.
- **R18** Queries with an OPT record are padded to 128 bytes, and padding is removed from responses.
- **R19** `max_inflight`, `max_clients` and the client idle time are enforced.

Operation:

- **R20** When the listening sockets are ready, `hush` logs a line containing `listening on <ADDR>` to standard error. Ctrl-C stops accepting, lets queries in flight finish (at most `timeout_ms`), closes TLS connections cleanly and exits 0.
- **R21** Logs go to standard error and do not contain query names at the default level.

## Limits and timeouts

| Limit | Value |
|-------|-------|
| DNS message | 65535 bytes |
| Attempt at one upstream | `timeout_ms` (5 s) |
| Idle DoT connection, idle client TCP connection | `idle_ms` (10 s) |
| Queries in flight | `max_inflight` (256) |
| Client TCP connections | `max_clients` (64) |
| Unsent responses queued per client TCP connection | bounded; a few dozen is plenty |

## Errors and exit codes

| Code | Meaning |
|------|---------|
| 0    | Success, or a clean shutdown |
| 1    | A runtime failure: the port is in use, or `probe` reached no upstream |
| 2    | Usage or configuration error |

## Acceptance criteria

1. `hush probe example.com --upstream tls://one.one.one.one,1.1.1.1` prints a NOERROR line.
2. With `hush serve` running, `dig @127.0.0.1 -p 5300 example.com` and `dig +tcp ...` return answers, over a DoT and over a DoH upstream.
3. A packet capture of the upstream side shows TLS only.
4. An upstream whose certificate does not match is never sent a query.
5. All harness stages pass.
