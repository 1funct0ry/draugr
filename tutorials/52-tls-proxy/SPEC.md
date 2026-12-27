# 52. TLS terminating proxy: specification

`portcullis` accepts TLS connections, ends the TLS session itself, and passes the plain bytes to a TCP backend chosen by the name the client asked for. It also makes test certificates, checks its own configuration, decodes a ClientHello, and connects to a TLS server.

## Scope

[`rustls`](https://docs.rs/rustls) does the handshake and the cryptography. You write everything around it, and you decode one message, the ClientHello, by hand.

**Implemented**

- TLS 1.3 and TLS 1.2 on the server side ([RFC 9846](https://www.rfc-editor.org/rfc/rfc9846), which replaced RFC 8446; TLS 1.2 is [RFC 5246](https://www.rfc-editor.org/rfc/rfc5246))
- Server Name Indication ([RFC 6066, section 3](https://www.rfc-editor.org/rfc/rfc6066#section-3))
- Application-Layer Protocol Negotiation ([RFC 7301](https://www.rfc-editor.org/rfc/rfc7301))
- Wildcard certificate names ([RFC 9525, section 6.3](https://www.rfc-editor.org/rfc/rfc9525#section-6.3))
- Closure alerts and half-close ([RFC 9846, section 6.1](https://www.rfc-editor.org/rfc/rfc9846#section-6.1))
- The [PROXY protocol](https://www.haproxy.org/download/3.0/doc/proxy-protocol.txt), version 1, towards the backend

**Left out**

- Client certificates (mutual TLS)
- 0-RTT early data, which can be replayed by an attacker (RFC 9846, sections 2.3 and 8). `rustls` refuses it unless you turn it on; leave it off.
- TLS to the backend, and passing TLS through without ending it
- Reading HTTP: the proxy moves bytes and does not care what they mean
- Reloading certificates while running, and checking when they expire
- PROXY protocol version 2, system root certificates

## Command line

```text
portcullis serve [--config <FILE>] [--listen <ADDR>]
                 [--cert <FILE> --key <FILE> --backend <HOST:PORT>]
                 [--min-version <1.2|1.3>] [--proxy-protocol]
                 [--handshake-timeout <SECS>] [--connect-timeout <SECS>]
                 [--idle-timeout <SECS>] [--max-connections <N>] [--grace <SECS>]
portcullis check [--config <FILE>]
portcullis cert --dir <DIR> --name <NAME>... [--stem <STEM>] [--days <N>]
portcullis inspect <FILE>
portcullis connect <HOST:PORT> --ca <FILE> [--sni <NAME>] [--alpn <PROTO>]... [--timeout <SECS>]
portcullis --help | --version
```

| Command | Effect |
|---|---|
| `serve` | Run the proxy until Ctrl-C |
| `check` | Load the configuration and every certificate, report, and exit |
| `cert` | Make a test certificate authority and a server certificate signed by it |
| `inspect` | Decode the ClientHello in a file (`-` reads standard input) |
| `connect` | Open a TLS connection and copy standard input and output over it |

`check` accepts the same flags as `serve`.

### Flags of `serve`

| Flag | Environment variable | Default | Allowed |
|---|---|---|---|
| `--listen` | `PORTCULLIS_LISTEN` | `127.0.0.1:8443` | IP address and port |
| `--cert` | `PORTCULLIS_CERT` | none | PEM file, certificate chain, leaf first |
| `--key` | `PORTCULLIS_KEY` | none | PEM file, private key |
| `--backend` | `PORTCULLIS_BACKEND` | none | `HOST:PORT` |
| `--min-version` | `PORTCULLIS_MIN_VERSION` | `1.2` | `1.2` or `1.3` |
| `--proxy-protocol` | `PORTCULLIS_PROXY_PROTOCOL` | off | on or off (`true` or `false`) |
| `--handshake-timeout` | `PORTCULLIS_HANDSHAKE_TIMEOUT` | `10` | seconds, 1 to 3600 |
| `--connect-timeout` | `PORTCULLIS_CONNECT_TIMEOUT` | `5` | seconds, 1 to 3600 |
| `--idle-timeout` | `PORTCULLIS_IDLE_TIMEOUT` | `300` | seconds, 1 to 86400 |
| `--max-connections` | `PORTCULLIS_MAX_CONNECTIONS` | `256` | 1 to 10000 |
| `--grace` | `PORTCULLIS_GRACE` | `10` | seconds, 0 to 3600 |
| `--config` | `PORTCULLIS_CONFIG` | none | path to a TOML file |

`--cert`, `--key`, `--backend` and `--proxy-protocol` describe the [default route](#routes).

### Flags of the other commands

| Flag | Command | Default | Meaning |
|---|---|---|---|
| `--dir` | `cert` | required | Folder for the files; created if missing |
| `--name` | `cert` | required, repeatable | A DNS name (`*.` wildcard allowed) or IP address the certificate is valid for |
| `--stem` | `cert` | `server` | File name of the server certificate, without extension; letters, digits, `.`, `_` and `-` only |
| `--days` | `cert` | `90` | Lifetime of the server certificate, 1 to 825 |
| `--ca` | `connect` | required | PEM file of the authority to trust |
| `--sni` | `connect` | the host of `HOST:PORT` | Name to ask for and to verify |
| `--alpn` | `connect` | none, repeatable | Protocol to offer, most preferred first; 1 to 255 bytes |
| `--timeout` | `connect` | `10` | Seconds for connecting and the handshake, 1 to 3600 |

## Configuration

`--config` (or `PORTCULLIS_CONFIG`) names a TOML file. No file is read unless one is named.

```toml
# portcullis.toml
[server]
listen = "127.0.0.1:8443"
min_version = "1.2"
handshake_timeout = 10
connect_timeout = 5
idle_timeout = 300
max_connections = 256
grace = 10

[[route]]
name = "app.example.test"
cert = "certs/app.pem"
key = "certs/app.key"
backend = "127.0.0.1:9001"
alpn = ["http/1.1"]

[[route]]
name = "*.pages.example.test"
cert = "certs/pages.pem"
key = "certs/pages.key"
backend = "127.0.0.1:9002"
proxy_protocol = true

[default]
cert = "certs/app.pem"
key = "certs/app.key"
backend = "127.0.0.1:9000"
```

For each setting, the first of these that is present wins: **flag, environment variable, configuration file, default**. `--cert`, `--key`, `--backend` and `--proxy-protocol` override single keys of `[default]`.

Relative `cert` and `key` paths in the file are relative to **the folder of the file**. Paths given as flags are relative to the current folder.

Every table and every key is optional, except that each `[[route]]` needs `name`, `cert`, `key` and `backend`. `alpn` is a list of protocol names, empty by default. An unknown table or key, a wrong type or a value out of range is an error.

### Routes

A route is a name (for `[[route]]`), a certificate and key, a backend, an ALPN list and a PROXY protocol switch.

- There must be at least one route, the default route included.
- The default route exists if any of `cert`, `key` or `backend` is given for it, and then all three must be.
- A route name is a DNS name, or `*.` followed by a DNS name of at least two labels. Not an IP address, no trailing dot. Two routes may not have the same name (ignoring case).
- Each route's certificate must be valid for its name. For a wildcard route it must be valid for any single label in the place of `*`.
- Each key must belong to its certificate.

## Protocol

### Overview

```text
client  <-- TLS over TCP -->  portcullis  <-- plain TCP -->  backend
```

The client connects to the proxy and speaks first. The TLS handshake establishes keys and proves the proxy's identity. Then **application data** flows both ways. Each side ends its own direction with a `close_notify` alert.

The standard port for TLS depends on what it carries (443 for HTTPS). The default here is 8443, which needs no privileges.

The proxy is a full TLS server towards the client. Nothing of the client's handshake reaches the backend (RFC 9846, section 9.3).

### Records

Everything on a TLS connection is a sequence of **records**. All numbers are big-endian.

| Offset | Size | Field | Values |
|---|---|---|---|
| 0 | 1 | content type | 20 `change_cipher_spec`, 21 `alert`, 22 `handshake`, 23 `application_data` |
| 1 | 2 | record version | `03 03`; the first ClientHello may use `03 01`. Receivers ignore it |
| 3 | 2 | length | bytes in the fragment |
| 5 | length | fragment | |

- A plaintext fragment is at most 2^14 (16384) bytes, an encrypted one at most 16384 + 256. Longer is refused: RFC 9846 names the `record_overflow` alert, and `rustls` answers an impossible length in the first record with `decode_error`.
- A handshake message may be split across several records, and one record may hold several messages. A handshake or alert record is never empty.
- Once keys are in place, every TLS 1.3 record says it is type 23; the real type is inside the encryption.

### Handshake messages

The fragments of handshake records, joined, form messages:

| Offset | Size | Field |
|---|---|---|
| 0 | 1 | type: 1 `client_hello`, 2 `server_hello`, 8 `encrypted_extensions`, 11 `certificate`, 15 `certificate_verify`, 20 `finished` |
| 1 | 3 | length of the body |
| 4 | length | body |

A TLS 1.3 handshake (RFC 9846, section 2). `{}` marks messages encrypted with handshake keys:

```text
C -> S   ClientHello          (name, protocols, versions, ciphers, key shares)
S -> C   ServerHello          (chosen version, cipher, key share)
S -> C   {EncryptedExtensions} {Certificate} {CertificateVerify} {Finished}
C -> S   {Finished}
C <-> S  application data
```

A server that wants a different key share answers first with a HelloRetryRequest, and the client sends a second ClientHello. TLS 1.3 connections may also carry one-byte `change_cipher_spec` records during the handshake, for old middleboxes; they are ignored. `rustls` handles both.

### ClientHello

The only message you decode yourself. "vec&lt;n&gt;" below means an n-byte length followed by that many bytes.

| Field | Form | Notes |
|---|---|---|
| legacy_version | 2 bytes | `03 03` in every modern client |
| random | 32 bytes | |
| legacy_session_id | vec&lt;1&gt; | 0 to 32 bytes |
| cipher_suites | vec&lt;2&gt; | 2 bytes each, so an even, non-zero length |
| legacy_compression_methods | vec&lt;1&gt; | at least 1 byte |
| extensions | vec&lt;2&gt; | may be missing altogether in old clients |

Each **extension** is a 2-byte type followed by a vec&lt;2&gt; of data. A type appears at most once. You read three and skip the rest:

| Type | Name | Data |
|---|---|---|
| 0 | `server_name` | vec&lt;2&gt; of entries, each a 1-byte name type (0 = host name) and a vec&lt;2&gt; name |
| 16 | `application_layer_protocol_negotiation` | vec&lt;2&gt; of entries, each a vec&lt;1&gt; protocol name |
| 43 | `supported_versions` | vec&lt;1&gt; of 2-byte versions: `03 04` is TLS 1.3, `03 03` is TLS 1.2 |

The list in `server_name` is not empty, holds at most one host name, and the name is ASCII without a trailing dot. The list in `alpn` is not empty and no name in it is empty.

Example, a ClientHello in one record (126 bytes). It is a sample for decoding, not for a real handshake: it has no key share.

```text
16                        content type: handshake
03 01                     record version
00 79                     record length: 121
01                        message type: client_hello
00 00 75                  body length: 117
03 03                     legacy_version
11 11 ... 11              random (32 bytes)
00                        session id: empty
00 02 13 01               cipher suites: one, TLS_AES_128_GCM_SHA256
01 00                     compression methods: "null"
00 4a                     extensions: 74 bytes
  00 00 00 15             server_name, 21 bytes
    00 13                 list: 19 bytes
      00                  name type: host_name
      00 10               16 bytes
      61 70 70 2e 65 78 61 6d 70 6c 65 2e 74 65 73 74      "app.example.test"
  00 10 00 0e             alpn, 14 bytes
    00 0c                 list: 12 bytes
      02 68 32                                             "h2"
      08 68 74 74 70 2f 31 2e 31                           "http/1.1"
  00 2b 00 05             supported_versions, 5 bytes
    04 03 04 03 03        4 bytes: TLS 1.3, TLS 1.2
  00 0a 00 04 00 02 00 1d        supported_groups (skipped)
  00 0d 00 04 00 02 04 03        signature_algorithms (skipped)
  00 33 00 02 00 00              key_share (skipped)
```

#### `inspect` output

Exactly these six lines on standard output:

```text
record_version: 0x0301
legacy_version: 0x0303
versions: 0x0304,0x0303
cipher_suites: 1
server_name: app.example.test
alpn: h2,http/1.1
```

`record_version` is that of the first record. `versions`, `server_name` and `alpn` print `-` when the extension is absent. Bytes of a name outside `0x21` to `0x7e`, and `,` and `\` in a protocol name, are printed as `\x` and two hex digits, so that a hostile name cannot garble the terminal.

The input is one or more handshake records holding one ClientHello. Bytes after the ClientHello are ignored. `inspect` fails with status 1, printing nothing to stdout and a message containing the given words to stderr:

| Input | Message contains |
|---|---|
| ends before the ClientHello is complete | `truncated` |
| a record that is not type 22 | `not a handshake record` |
| a record length of 0 or above 16384 | `record length` |
| a first handshake message that is not type 1 | `not a ClientHello` |
| a ClientHello longer than 65536 bytes | `too long` |
| lengths that do not add up, a repeated extension, or a list breaking the rules above | `malformed` |

### Choosing a route

The name in `server_name` is compared ignoring case:

1. a route with exactly that name, else
2. a wildcard route whose `*` stands for exactly one label (`*.example.test` matches `a.example.test`, but not `example.test` or `a.b.example.test`), else
3. the default route, else
4. refuse with a fatal alert.

A ClientHello without `server_name` goes to the default route or is refused.

When refusing, no key has been agreed, so the alert is **plaintext**. Send these seven bytes and close:

```text
15 03 03 00 02 02 70      unrecognized_name: no route has this name
15 03 03 00 02 02 6d      missing_extension: no server_name and no default route
```

Both are content type 21, version `03 03`, length 2, level 2 (fatal), then the description. (`rustls` offers no way to choose these two, so you write them.)

### ALPN

If the chosen route has an `alpn` list:

- and the client offered protocols, the first protocol **of the route's list** that the client offered is selected;
- and none of the route's protocols was offered, the handshake fails with `no_application_protocol` (RFC 7301, section 3.2);
- and the client sent no ALPN extension, the connection proceeds with none selected.

If the route's list is empty, the client's offer is ignored and none is selected.

### Versions

The server negotiates the highest version both sides allow, never below `min_version`. A client that cannot reach it gets the `protocol_version` alert. TLS 1.0 and 1.1 are never spoken.

### Alerts

An alert is two bytes, a level (1 warning, 2 fatal) and a description. TLS 1.3 treats every alert except `close_notify` and `user_canceled` as fatal: both sides drop the connection at once. After the handshake alerts are encrypted.

| Value | Name | When you will see it here |
|---|---|---|
| 0 | `close_notify` | a side has finished sending |
| 10 | `unexpected_message` | a message at the wrong time |
| 20 | `bad_record_mac` | a record does not decrypt |
| 22 | `record_overflow` | a record is too long |
| 42 | `bad_certificate` | the client dislikes the certificate |
| 45 | `certificate_expired` | |
| 48 | `unknown_ca` | the client does not trust the authority |
| 50 | `decode_error` | a message cannot be parsed |
| 70 | `protocol_version` | below `min_version` |
| 109 | `missing_extension` | no name and no default route |
| 112 | `unrecognized_name` | unknown name |
| 120 | `no_application_protocol` | no ALPN overlap |

The full list is in RFC 9846, section 6.

### Closing

`close_notify` means "I will send nothing more". It closes **one direction**; the other stays open. A TCP connection that ends **without** it may have been cut by an attacker, so the data must be treated as incomplete (truncated).

| Event | What the proxy does |
|---|---|
| client sends `close_notify` | half-closes the backend (TCP FIN); keeps copying backend to client |
| backend ends its side (EOF) | sends `close_notify` and FIN to the client; keeps copying client to backend |
| both directions ended | closes both connections |
| client's TCP ends without `close_notify` | logs a warning containing `truncated`; closes both |
| reading or writing fails on either side | closes both, **without** `close_notify`, so the client can tell the data is incomplete |

`close_notify` on the wire in TLS 1.3 is an encrypted record of type 23, so you cannot see it in a packet capture. Inside it is `01 00`.

### PROXY protocol

The backend sees every connection coming from the proxy. With `proxy_protocol` on, the first bytes the proxy writes to the backend, before any client data, are one line:

```text
PROXY TCP4 127.0.0.1 127.0.0.1 51234 8443\r\n
```

`PROXY`, the family (`TCP4` or `TCP6`), the client's address, the address the client connected to, the client's port, that destination port; single spaces; CRLF. The line is at most 107 bytes. It is sent once per connection, after a successful handshake.

### Timing

| Timer | Starts | Ends | On expiry |
|---|---|---|---|
| handshake | when the connection is accepted | when the TLS handshake completes | close; no bytes are owed |
| connect | when the proxy dials the backend | when connected | send `close_notify`, close |
| idle | with the copying | never; every byte in either direction restarts it | send `close_notify`, close both |

The proxy dials the backend only after the handshake succeeds. A backend that refuses or cannot be resolved is treated like a connect timeout.

### Example sessions

A successful session, with `server_name` `app.example.test` and a PROXY protocol route. `C` client, `P` proxy, `B` backend.

```text
C -> P   TCP connect
C -> P   ClientHello (server_name app.example.test, ALPN h2,http/1.1)
P -> C   ServerHello ... Finished         (selected ALPN: http/1.1)
C -> P   Finished
P -> B   TCP connect
P -> B   PROXY TCP4 127.0.0.1 127.0.0.1 51234 8443\r\n
C -> P   [TLS] ping\n
P -> B   ping\n
B -> P   pong\n
P -> C   [TLS] pong\n
C -> P   [TLS] close_notify
P -> B   FIN
B -> P   bye\n
P -> C   [TLS] bye\n
B -> P   FIN
P -> C   [TLS] close_notify, FIN
```

With `connect`:

```console
$ printf 'ping\n' | portcullis connect 127.0.0.1:8443 --ca certs/ca.pem --sni app.example.test
connected: version=1.3 alpn=-
ping
```

(The first line is on stderr; `ping` came back from an echo backend.)

### Error and edge-case examples

| What the client sends | What happens |
|---|---|
| `GET / HTTP/1.1\r\n\r\n` (no TLS) | `15 03 03 00 02 02 32` (`decode_error`), close |
| an impossible record length (`16 03 01 ff ff`) | `15 03 03 00 02 02 32`, close |
| an application data record first (`17 03 03 00 01 00`) | close |
| half a ClientHello, then silence | closed when the handshake timer expires |
| a ClientHello for an unknown name, no default route | `15 03 03 00 02 02 70`, close |
| a ClientHello split over two records, or over many TCP segments | handled like one |
| TLS 1.2 when `min_version` is `1.3` | `protocol_version` alert |
| `ping\n` and `close_notify` in one TCP segment | the backend gets `ping\n`, then FIN |

The backend is never contacted for a connection that fails the handshake.

## Behavior

### `inspect`

- **R1** `inspect` prints the six lines described above for a valid ClientHello, including one split over several records.
- **R2** Invalid input fails as in the table above, without a panic.

### `cert`

- **R3** `cert` writes `ca.pem` and `ca.key` in `--dir` if both are missing, and `<stem>.pem` and `<stem>.key` signed by that authority. An existing authority is loaded and reused, unchanged.
- **R4** It never overwrites a file: if either server file exists, or only one of the two authority files does, it exits 1 naming the file, and writes nothing.
- **R5** Key files are readable by the owner only. The server certificate lists each `--name` as a subject alternative name. The authority certificate is marked as a CA; the server certificate is not.

### Terminating

- **R6** `serve` logs a line containing `listening on <address>` once it accepts connections.
- **R7** A client that trusts the authority completes a handshake, and bytes pass unchanged in both directions between it and the backend.
- **R8** Closing follows the table in [Closing](#closing): half-close works in both directions.
- **R9** A client connection that ends without `close_notify` is logged as `truncated`, and the backend connection is closed.

### Configuration and routes

- **R10** Precedence is flag, environment, file, default. Relative paths in the file are relative to the file.
- **R11** `check` prints one line per route to stdout and exits 0: `route <name>: ok (backend <HOST:PORT>)` in the order of the file, then `default: ok (backend <HOST:PORT>)`.
- **R12** An invalid configuration, an unreadable certificate or key, a key that does not match, or a certificate not valid for its route's name, makes `check` and `serve` exit 2 with a message naming the route (`default` for the default route). `serve` does so before listening.
- **R13** Routes are chosen as in [Choosing a route](#choosing-a-route), and each serves its own certificate.
- **R14** An unmatched connection is refused with `unrecognized_name` or `missing_extension`.

### ALPN, versions and bad input

- **R15** ALPN is selected as in [ALPN](#alpn).
- **R16** `min_version` is enforced.
- **R17** Input that is not a valid TLS handshake gets the alert `rustls` produces, if it produces one, and closes only that connection; the server keeps serving. The backend is not contacted.
- **R18** A handshake not completed within `handshake_timeout` is closed, however the bytes trickle in.
- **R19** If the backend cannot be reached within `connect_timeout`, the client gets `close_notify`.

### PROXY protocol and limits

- **R20** With `proxy_protocol` on for the route, the backend receives the header line before any data.
- **R21** At most `max_connections` client connections are served at once. A connection beyond that is closed immediately, and a warning is logged.
- **R22** A connection with no bytes in either direction for `idle_timeout` is closed with `close_notify`. Activity in either direction keeps it open.

### Shutdown

- **R23** On Ctrl-C the proxy stops accepting, lets open connections finish for up to `grace` seconds, then closes what is left and exits 0.

### `connect`

- **R24** `connect` verifies the server's certificate against `--ca` and the name, then copies stdin to the server and the server's data to stdout. It writes `connected: version=<1.2|1.3> alpn=<PROTO or ->` to stderr.
- **R25** At the end of stdin it sends `close_notify` and keeps reading until the server's. Then it exits 0. If the server's `close_notify` comes first, it exits 0 without waiting for the end of stdin.
- **R26** If the connection ends without the server's `close_notify`, it exits 3 with a message containing `truncated`.
- **R27** If the handshake or verification fails, it exits 4. If the TCP connection cannot be made, it exits 1.

## Limits and timeouts

| What | Limit |
|---|---|
| concurrent client connections | `max_connections` |
| handshake, connect, idle | as above |
| copy buffers | fixed size, a few tens of KiB per direction |
| ClientHello read by `inspect` | 65536 bytes |
| file read by `inspect` | 131072 bytes |
| a slow receiver | the proxy stops reading from the sender; it does not buffer without bound |

## Errors and exit codes

| Status | Meaning | Examples |
|---|---|---|
| 0 | Success | clean shutdown, `check` passed, a connection closed properly |
| 1 | Runtime or data failure | cannot bind or connect, `cert` would overwrite, `inspect` input invalid |
| 2 | Something is wrong with what you gave the program | unknown flag, value out of range, bad configuration or certificate, unreadable `--ca` |
| 3 | `connect`: the server's data was truncated | |
| 4 | `connect`: TLS failed | unknown authority, wrong name, alert from the server |

Messages go to stderr, say what was being attempted, and never include a Rust panic. Logs go to stderr; `RUST_LOG` controls them, and the default level is `info` for `serve` and `warn` otherwise. Never log key material or the data passing through.

## Acceptance criteria

- `cargo run -p draugr-harness -- 52 --bin <path to portcullis>` passes every stage.
- With certificates from `portcullis cert`, `curl --cacert certs/ca.pem` and `openssl s_client` complete a handshake with `portcullis serve` in front of a web server or echo server on your machine.
- Unit tests cover the ClientHello parser (including every truncation of a valid one), route matching, and configuration precedence.
- An integration test runs a handshake and a half-close over loopback.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
- No `unwrap`, `expect` or panic is reachable from input or I/O.
