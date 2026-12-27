# 59. SIP registrar and RTP sender: specification

## Scope

You build `switchboard`, a small **voice-over-IP** toolkit in one binary. A voice call on the internet uses two protocols that travel separately:

- **SIP** (Session Initiation Protocol) is the **signalling**: who you are, where you can be reached, and "I want to talk to you". It carries no sound.
- **RTP** (Real-time Transport Protocol) is the **media**: the sound itself, cut into small timed packets, with a companion protocol, **RTCP**, for statistics and goodbyes.

`switchboard` is a registrar that remembers where users are, a user agent that registers and places calls, a second user agent that answers them, and an RTP sender and receiver.

This page teaches everything you need. The official references are [RFC 3261](https://www.rfc-editor.org/rfc/rfc3261) (SIP), [RFC 3581](https://www.rfc-editor.org/rfc/rfc3581) (`rport`), [RFC 2617](https://www.rfc-editor.org/rfc/rfc2617) (digest authentication, as SIP uses it), [RFC 8866](https://www.rfc-editor.org/rfc/rfc8866) (SDP), [RFC 3550](https://www.rfc-editor.org/rfc/rfc3550) (RTP and RTCP) and [RFC 3551](https://www.rfc-editor.org/rfc/rfc3551) (the audio profile). Section numbers below are those RFCs' own.

**Implemented:**

| Area | What |
|---|---|
| Methods | `REGISTER`, `OPTIONS`, `INVITE`, `ACK`, `BYE` |
| Registrar | bindings with expiry, digest authentication, redirecting calls with `302` |
| User agents | register, place a call, answer a call |
| Media | G.711 mu-law (PCMU) over RTP, one way, from caller to answerer |
| RTCP | sender report, source description and goodbye |

**Left out** (a real phone system has all of these):

- **TCP and TLS.** RFC 3261 section 18 requires every SIP element to support TCP; `switchboard` is UDP only.
- Proxying: the registrar never forwards a request. It redirects.
- `CANCEL`, re-`INVITE`, `Record-Route`, forking, subscriptions and messages.
- `INVITE` authentication, and the server's own retransmission of a `302` (the caller's retransmitted `INVITE` gets it again).
- SHA-256 digests ([RFC 8760](https://www.rfc-editor.org/rfc/rfc8760)) and nonce-count replay checks. MD5 is weak; treat passwords sent this way as protected from casual reading only.
- IPv6, ICE, STUN, SRTP (the audio is not encrypted).
- RTCP receiver reports, and the rule that a source is believed only after two packets in a row (RFC 3550 A.1).
- Recording or playing real devices. Audio comes from a file and goes to a file.

Where `switchboard` chooses something the RFCs leave open, or differs from them, the rule is marked *(our choice)*.

> Keep `switchboard` on `127.0.0.1`. An open SIP registrar on the public internet is scanned for and abused within hours.

## Command line

```text
switchboard serve    [--listen <ADDR>] [--domain <NAME>] [--realm <TEXT>] [--no-auth]
                     [--min-expires <SECS>] [--max-expires <SECS>] [--default-expires <SECS>]
                     [--nonce <TEXT>]
switchboard register <AOR> [--server <ADDR>] [--listen <ADDR>] [--expires <SECS>]
                     [--fetch] [--remove-all] [--t1 <MS>]
switchboard call     <URI> --from <AOR> [--server <ADDR>] [--listen <ADDR>]
                     (--file <PATH> | --silence <MS>) [--ptime <MS>] [--t1 <MS>]
                     [--ring-timeout <SECS>]
switchboard answer   <AOR> [--server <ADDR>] [--listen <ADDR>] [--rtp-port <PORT>]
                     [--out <PATH>] [--expires <SECS>] [--once] [--t1 <MS>]
switchboard send     <ADDR> (--file <PATH> | --silence <MS>) [--ptime <MS>]
                     [--ssrc <N>] [--seq <N>] [--timestamp <N>] [--cname <TEXT>]
switchboard recv     [--listen <ADDR>] [--out <PATH>] [--idle-timeout <SECS>]
switchboard --help | --version
```

Every subcommand also accepts `--config <FILE>`. An `<ADDR>` is `host:port`, where the host is an IPv4 address or a name.

| Flag | Used by | Environment variable | Default | Meaning and allowed values |
|---|---|---|---|---|
| `--listen` | `serve` | `SWITCHBOARD_LISTEN` | `127.0.0.1:5060` | Where the registrar listens |
| `--listen` | `register`, `call`, `answer` | `SWITCHBOARD_LISTEN` | `127.0.0.1:0` | The user agent's own SIP address; port 0 lets the system choose. The host must not be `0.0.0.0`, because it is written into messages |
| `--listen` | `recv` | `SWITCHBOARD_LISTEN` | `127.0.0.1:4000` | RTP address. RTCP uses the next port up. Port 1 to 65534 |
| `--server` | `register`, `call`, `answer` | `SWITCHBOARD_SERVER` | `127.0.0.1:5060` | The registrar |
| `--domain` | `serve` | `SWITCHBOARD_DOMAIN` | the host part of `--listen` | The domain whose users this registrar holds |
| `--realm` | `serve` | `SWITCHBOARD_REALM` | the domain | The name shown in authentication challenges. No `"` or `\` |
| `--no-auth` | `serve` | | off | Accept registrations without a password |
| `--min-expires` | `serve` | | `60` | Shortest registration accepted, 0 to 3600 |
| `--max-expires` | `serve` | | `3600` | Longest granted; longer requests are shortened. At least `--min-expires` |
| `--default-expires` | `serve` | | `3600` | Granted when the client names no lifetime. Between the two above |
| `--nonce` | `serve` | | random | **For tests and examples only.** Use this one nonce for every challenge, forever. It defeats replay protection |
| `--expires` | `register`, `answer` | | `3600` | Lifetime asked for, in seconds, 0 to 4294967295 |
| `--fetch` | `register` | | off | List the bindings without changing them |
| `--remove-all` | `register` | | off | Remove every binding of this user. Conflicts with `--fetch` and `--expires` |
| `--t1` | `register`, `call`, `answer` | | `500` | The SIP base timer in milliseconds, 10 to 4000 (see [Timing](#timing)) |
| `--ring-timeout` | `call` | | `30` | Seconds to wait for an answer after the first provisional reply, 1 to 600 |
| `--from` | `call` | | none | The caller's address of record |
| `--file` | `call`, `send` | | none | Raw mu-law audio, one byte per sample, 8000 samples a second |
| `--silence` | `call`, `send` | | none | Send this many milliseconds of silence (the byte `FF`), 1 to 3600000 |
| `--ptime` | `call`, `send` | | `20` | Milliseconds of audio in each packet: 10 to 200, a multiple of 10 |
| `--ssrc`, `--seq`, `--timestamp` | `send` | | random | Fix the first RTP values, for tests. Decimal |
| `--cname` | `send` | | `switchboard@` and the local IP | The RTCP canonical name, 1 to 255 bytes |
| `--rtp-port` | `answer` | | `4000` | RTP port; RTCP uses the next one. 1 to 65534 |
| `--out` | `answer`, `recv` | | none | Write the received audio here, replacing the file |
| `--once` | `answer` | | off | Exit after one call |
| `--idle-timeout` | `recv` | | `5` | Seconds of silence after which a started stream is over, 1 to 3600 |

**Passwords** have no flags, because other users of the machine can read your command line. `register`, `call` and `answer` take the password from `SWITCHBOARD_PASSWORD` or the configuration file. It is needed only if the registrar asks for it. A password is never logged.

`register`, `call`, `answer`, `send` and `recv` write their results to standard output, as lines given under [Behavior](#behavior). Logs and errors go to standard error. `RUST_LOG` controls logging; without it, the level is `info`.

An **AOR** (address of record) is a user's public address: `sip:alice@example.com`. A `<URI>` for `call` has the same form.

## Configuration

`--config` (or `SWITCHBOARD_CONFIG`) names a TOML file. No file is read unless one is named. A named file that cannot be read, or has an unknown key, is an error.

```toml
# switchboard.toml
[server]
listen = "127.0.0.1:5060"
domain = "127.0.0.1"
realm = "127.0.0.1"
min_expires = 60
max_expires = 3600
default_expires = 3600

[users]          # who may register: user name = password
alice = "wonderland"
bob = "builder"

[client]
server = "127.0.0.1:5060"
password = "wonderland"
```

Precedence is flags, then environment variables, then the file, then the defaults. Each command reads only its own sections: `serve` reads `[server]` and `[users]`, the user agents read `[client]`. `serve` without `--no-auth` and without any user is a configuration error.

## Protocol

### Overview

SIP (port 5060) is a text protocol shaped like HTTP: a request has a method, a response has a three-digit status. Over UDP **each datagram is exactly one message**, either side may send requests, and there is no connection. Reliability is the application's job: it retransmits and recognises copies.

The roles:

| Role | Who | Does |
|---|---|---|
| **Registrar** | `serve` | keeps the table "AOR → where the user is now" (**bindings**) |
| **Redirect server** | `serve` | answers an `INVITE` with "try there instead" |
| **UAC** (user agent client) | `register`, `call` | sends requests |
| **UAS** (user agent server) | `answer` | answers requests |

The whole picture:

```text
  answer (bob)                registrar                    call (alice)
      |---- REGISTER ------------>|                              |
      |<--- 401 ------------------|                              |
      |---- REGISTER + password ->|                              |
      |<--- 200 ------------------|                              |
      |                           |<---- INVITE sip:bob@... -----|
      |                           |----- 302 Contact: bob ------>|
      |                           |<---- ACK --------------------|
      |<----------------------------------- INVITE + SDP --------|
      |------------------------------------ 180 Ringing -------->|
      |------------------------------------ 200 OK + SDP ------->|
      |<----------------------------------- ACK -----------------|
      |<=================================== RTP audio ===========|
      |<=================================== RTCP SR, BYE ========|
      |<----------------------------------- BYE -----------------|
      |------------------------------------ 200 OK ------------->|
```

### Message format

```text
message       = start-line *( header ) CRLF [ body ]
start-line    = request-line / status-line
request-line  = method SP request-URI SP "SIP/2.0" CRLF
status-line   = "SIP/2.0" SP 3DIGIT SP reason CRLF
header        = name *WSP ":" *WSP value CRLF
uri           = "sip:" [ user "@" ] host [ ":" port ] *( ";" param [ "=" value ] )
name-addr     = [ display-name ] "<" uri ">" *( ";" param [ "=" value ] )
```

- Lines end with `CR LF`. A receiver also accepts a bare `LF` *(our choice)*.
- Header **names** are case-insensitive, and so are parameter names. Method names, and the user part of a URI, are case-sensitive; a URI's host is not.
- A header line that begins with a space or tab **continues** the line above; join them with a single space (RFC 3261 section 7.3.1).
- Some headers have a one-letter **compact form** that a receiver must accept: `v` Via, `f` From, `t` To, `i` Call-ID, `m` Contact, `l` Content-Length, `c` Content-Type.
- `Via` and `Contact` may hold several values in one line separated by commas, or be repeated. A comma inside `<...>` or `"..."` does not separate.
- In `From`, `To` and `Contact`, a parameter after the closing `>` belongs to the **header**; one inside belongs to the **URI**. Without `<>`, everything after the first `;` belongs to the header.
- `switchboard` **writes** header names in the long form shown here, as `Name: value`, one value per line.

Headers in the subset:

| Header | Meaning |
|---|---|
| `Via` | The path: `SIP/2.0/UDP host:port;branch=z9hG4bK...;rport`. Responses travel back along it |
| `Max-Forwards` | Hop limit. Requests you create say `70` |
| `From`, `To` | Who is asking, and whom the request is about. Each may carry a `tag` |
| `Call-ID` | Random text naming one call or one series of registrations |
| `CSeq` | A number and the method: orders requests that share a `Call-ID` |
| `Contact` | Where the sender really is |
| `Expires`, `Min-Expires` | Lifetimes in seconds |
| `WWW-Authenticate`, `Authorization` | The password challenge and the answer to it |
| `Allow`, `Require`, `Unsupported` | Methods and extensions |
| `Content-Type`, `Content-Length` | The body |

Three values are chosen by the client and must be unpredictable and new (RFC 3261 sections 8.1.1 and 19.3):

- **branch**: names one transaction. It starts with the seven bytes `z9hG4bK`, then at least 8 random characters.
- **tag**: at least 8 hex digits, in `From` of every request that starts something, and added to `To` by whoever answers.
- **Call-ID**: at least 16 random characters.

### Framing

One datagram, one message. The body is `Content-Length` bytes after the empty line:

| Situation | What to do |
|---|---|
| `Content-Length` shorter than what follows | Use that many bytes, ignore the rest (section 18.3) |
| `Content-Length` longer than what follows | A request gets `400`; a response is dropped |
| No `Content-Length` | The body is the rest of the datagram |
| Datagram longer than 8192 bytes | Drop it *(our choice)* |
| Only `CR LF` bytes (a keep-alive) | Ignore |
| No recognisable start line | Drop it silently |

Messages you send always carry `Content-Length`, `0` if there is no body.

### Requests and responses

#### Building a response (section 8.2.6)

A response copies from its request: every `Via` in order, `From`, `Call-ID`, `CSeq`, and `To`. If the request's `To` had no tag, the responder adds `;tag=...`. A retransmitted request must get **the same response, byte for byte**.

#### Where a response goes (section 18.2 and RFC 3581)

The server adjusts the **first** `Via` value before copying it:

- If it has the parameter `rport` with no value, set `rport=<source port>` and add `received=<source IP>`.
- Otherwise, if its host differs from the source IP, add `received=<source IP>`.

The response goes to the source IP; the port is the source port if `rport` was present, else the port in the `Via` (5060 if none).

Request:

```text
OPTIONS sip:127.0.0.1 SIP/2.0\r\n
Via: SIP/2.0/UDP client.invalid:5999;branch=z9hG4bKopt1;rport\r\n
Max-Forwards: 70\r\n
From: <sip:probe@127.0.0.1>;tag=f1\r\n
To: <sip:127.0.0.1>\r\n
Call-ID: options-1\r\n
CSeq: 1 OPTIONS\r\n
Content-Length: 0\r\n
\r\n
```

Response, sent to `127.0.0.1:52000`, the address the request came from:

```text
SIP/2.0 200 OK\r\n
Via: SIP/2.0/UDP client.invalid:5999;branch=z9hG4bKopt1;rport=52000;received=127.0.0.1\r\n
From: <sip:probe@127.0.0.1>;tag=f1\r\n
To: <sip:127.0.0.1>;tag=8c1e04b2\r\n
Call-ID: options-1\r\n
CSeq: 1 OPTIONS\r\n
Allow: INVITE, ACK, BYE, OPTIONS, REGISTER\r\n
Content-Length: 0\r\n
\r\n
```

The order of parameters inside a `Via` value and of different headers in a message is free.

#### `OPTIONS`

Asks what a server can do. Answer `200` with `Allow`.

#### `REGISTER` (sections 10.2 and 10.3)

"I am this user, and I can be reached here for this long."

```text
REGISTER sip:127.0.0.1 SIP/2.0\r\n
Via: SIP/2.0/UDP 127.0.0.1:7000;branch=z9hG4bKreg1;rport\r\n
Max-Forwards: 70\r\n
From: <sip:alice@127.0.0.1>;tag=a1\r\n
To: <sip:alice@127.0.0.1>\r\n
Call-ID: reg-alice\r\n
CSeq: 1 REGISTER\r\n
Contact: <sip:alice@127.0.0.1:7000>\r\n
Expires: 600\r\n
Content-Length: 0\r\n
\r\n
```

- The **Request-URI** names the domain, with no user.
- **`To`** is the AOR being registered. The AOR is its user and host; port and parameters are ignored *(our choice)*.
- Each **`Contact`** is a place to reach the user. Its lifetime is its own `expires=` parameter, else the `Expires` header, else the server's default. A value that is not a number counts as 3600.
- A lifetime of `0` removes that contact. `Contact: *` with `Expires: 0` removes all of them.
- No `Contact` at all changes nothing: it only asks.

The reply lists **every current binding**, each with the seconds it has left (rounded up), oldest first:

```text
SIP/2.0 200 OK\r\n
Via: SIP/2.0/UDP 127.0.0.1:7000;branch=z9hG4bKreg1;rport=7000;received=127.0.0.1\r\n
From: <sip:alice@127.0.0.1>;tag=a1\r\n
To: <sip:alice@127.0.0.1>;tag=5d20aa91\r\n
Call-ID: reg-alice\r\n
CSeq: 1 REGISTER\r\n
Contact: <sip:alice@127.0.0.1:7000>;expires=600\r\n
Content-Length: 0\r\n
\r\n
```

Two contacts are the same binding when their URIs are equal, comparing the host without regard to case *(our choice; section 19.1.4 has the full rules)*. Updating a binding keeps its place in the list. A contact is written back as `<` URI `>;expires=N`.

The registrar processes a `REGISTER` in this order, and the first failure wins:

| Step | Check | Failure |
|---|---|---|
| 1 | The Request-URI's host is the domain | `404` |
| 2 | No `Require` header (no extensions are supported) | `420` with `Unsupported:` listing them |
| 3 | [Authentication](#authentication), unless `--no-auth` | `401` |
| 4 | The authenticated user name is the user in `To` | `403` |
| 5 | The host in `To` is the domain | `404` |
| 6 | `Contact: *` is alone and `Expires` is `0` | `400` |
| 7 | No requested lifetime is above 0, below 3600 and below `--min-expires` | `423` with `Min-Expires:` |
| 8 | For each binding changed that was made with the same `Call-ID`, the `CSeq` number is higher than the stored one | `500` *(our choice)* |
| 9 | The user would have at most 10 bindings | `503` *(our choice)* |

A request that fails changes **nothing**. A lifetime above `--max-expires` is shortened to it. An expired binding is gone, as if never made.

A `423`:

```text
SIP/2.0 423 Interval Too Brief\r\n
... Via, From, To, Call-ID, CSeq as above ...
Min-Expires: 60\r\n
Content-Length: 0\r\n
\r\n
```

#### Authentication

SIP uses HTTP's **Digest** scheme (section 22): the password is never sent; the client sends a hash that only someone who knows it can compute.

1. The server answers `401` with a challenge containing a random **nonce**:

```text
SIP/2.0 401 Unauthorized\r\n
... Via, From, To, Call-ID, CSeq ...
WWW-Authenticate: Digest realm="127.0.0.1", nonce="testnonce", algorithm=MD5, qop="auth"\r\n
Content-Length: 0\r\n
\r\n
```

2. The client sends the request again, with the **same** `Call-ID` and `From` tag, `CSeq` **one higher**, a **new** branch, and:

```text
Authorization: Digest username="alice", realm="127.0.0.1", nonce="testnonce", uri="sip:127.0.0.1", response="7cb27c9e6f06468414360ef54e68a551", algorithm=MD5, qop=auth, nc=00000001, cnonce="0a4f113b"\r\n
```

`MD5(x)` below is written as 32 lower-case hex digits:

```text
HA1      = MD5( username ":" realm ":" password )
HA2      = MD5( method ":" uri )
response = MD5( HA1 ":" nonce ":" nc ":" cnonce ":" qop ":" HA2 )     when qop is used
response = MD5( HA1 ":" nonce ":" HA2 )                               when the challenge has no qop
```

For the request above, with password `wonderland`: `HA1` = `94488eb5f6ad033fd898862e1dfc1211`, `HA2` = `7f83831edc2db7fc4a41972f6cbb2683`, and `response` is the value shown.

- `method` is the request's method; `uri` is the `uri` parameter as sent, which should equal the Request-URI.
- Quoted values are hashed without their quotes. `qop`, `nc` and `algorithm` are not quoted.
- `qop="auth"` in a challenge is a list; the client picks `auth`. `nc` is `00000001` for the first use of a nonce. `cnonce` is a random value of the client's, at least 8 characters.
- A client must handle a challenge without `qop` (an older style). The server always sends `qop` and requires it.

How the server judges an `Authorization` header:

| Case | Reply |
|---|---|
| Missing, not `Digest`, another realm, a parameter missing, or `qop` not `auth` | `401` with a new challenge |
| Unknown user, or wrong `response`, or `uri` differs from the Request-URI | `401` with a new challenge |
| `response` is right but the nonce is not one the server issued and still holds | `401` with a new challenge and `, stale=true` |
| All right | carry on |

A nonce is 32 random hex digits, is good for 300 seconds, and the server holds at most 1024, forgetting the oldest. With `--nonce V`, `V` is the only nonce and never expires.

`stale=true` means "your password was fine, only the nonce was old": the client retries at once with the new one.

#### `INVITE` at the registrar

`serve` does not ring anyone. It looks up the user in the Request-URI and redirects:

| Case | Reply |
|---|---|
| The Request-URI is not a user at the domain, or (with authentication on) not a configured user | `404 Not Found` |
| Known user with no binding (with `--no-auth`, any user without one) | `480 Temporarily Unavailable` |
| Bindings exist | `302 Moved Temporarily`, one `Contact: <uri>` line per binding, oldest first |

The caller then acknowledges with `ACK`, which the server takes silently. **`ACK` is never answered.**

```text
SIP/2.0 302 Moved Temporarily\r\n
... Via, From, To, Call-ID, CSeq ...
Contact: <sip:bob@127.0.0.1:7100>\r\n
Content-Length: 0\r\n
\r\n
```

#### Other requests at the registrar

| Request | Reply |
|---|---|
| `BYE`, `CANCEL` | `481 Call/Transaction Does Not Exist` (the registrar holds no calls) |
| `INFO`, `UPDATE`, `PRACK`, `SUBSCRIBE`, `NOTIFY`, `PUBLISH`, `MESSAGE`, `REFER` | `405 Method Not Allowed` with `Allow: INVITE, ACK, BYE, OPTIONS, REGISTER` |
| Any other method | `501 Not Implemented` |
| A version other than `SIP/2.0` | `505 Version Not Supported` |
| Missing `From`, `To`, `Call-ID` or `CSeq`, a `CSeq` that is not a number below 2^31 followed by the request's method, or a bad `Content-Length` | `400 Bad Request`, copying the headers that are there |
| No `Via` | dropped, since there is nowhere to reply |
| A response | dropped |

`ACK` is never answered, not even when malformed. `Require` on any other request (not `ACK` or `CANCEL`) gets `420` as for `REGISTER`.

### Calls between user agents

#### The offer and the answer (SDP)

The body of the `INVITE` is an **offer** and the body of the `200` is the **answer**, both in SDP: one `letter=value` per line, in a fixed order, with `Content-Type: application/sdp`.

```text
v=0\r\n
o=- 3921874005 1 IN IP4 127.0.0.1\r\n
s=switchboard\r\n
c=IN IP4 127.0.0.1\r\n
t=0 0\r\n
m=audio 40000 RTP/AVP 0\r\n
a=rtpmap:0 PCMU/8000\r\n
a=ptime:20\r\n
a=sendonly\r\n
```

| Line | Meaning |
|---|---|
| `v=0` | SDP version |
| `o=- id version IN IP4 addr` | Origin: a random decimal session id, version `1` |
| `s=` | Session name; any non-empty text |
| `c=IN IP4 addr` | Where to send the media. It may also follow `m=`, which then wins |
| `t=0 0` | No fixed start or end |
| `m=audio port RTP/AVP fmt...` | The RTP port and the payload types offered. `0` is PCMU |
| `a=rtpmap:0 PCMU/8000` | Name and clock rate of type 0 |
| `a=ptime:20` | Milliseconds per packet |
| `a=sendonly` / `a=recvonly` | Direction. The offer says `sendonly`, the answer `recvonly` |

To read one, you need `c=` and the first `m=audio` line. It is acceptable if the protocol is `RTP/AVP`, the port is not 0 and `0` is among the formats. Ignore lines you do not need.

#### `INVITE` and its responses

```text
INVITE sip:bob@127.0.0.1:7100 SIP/2.0\r\n
Via: SIP/2.0/UDP 127.0.0.1:7200;branch=z9hG4bKinv2;rport\r\n
Max-Forwards: 70\r\n
From: <sip:alice@127.0.0.1>;tag=c1\r\n
To: <sip:bob@127.0.0.1>\r\n
Call-ID: call-1\r\n
CSeq: 2 INVITE\r\n
Contact: <sip:alice@127.0.0.1:7200>\r\n
Content-Type: application/sdp\r\n
Content-Length: 160\r\n
\r\n
(the offer)
```

The first `INVITE` goes to `--server`, with the Request-URI and `To` both the URI you are calling, and `CSeq: 1`.

| Reply to the `INVITE` | What the caller does |
|---|---|
| `100`, `180`, other `1xx` | Stop retransmitting, keep waiting up to `--ring-timeout` |
| `302` or other `3xx` | Send `ACK`. Send a new `INVITE` to the first `Contact`: its URI becomes the Request-URI, the datagram goes to its host and port, `Call-ID`, `From` tag and `To` stay, `CSeq` goes up, the branch is new. Only one redirect is followed *(our choice)* |
| `2xx` | Send `ACK`, start the media |
| `4xx`, `5xx`, `6xx`, a second `3xx` | Send `ACK`, give up |

`180` and `200` from `answer` carry a `Contact` and the `To` tag:

```text
SIP/2.0 200 OK\r\n
Via: SIP/2.0/UDP 127.0.0.1:7200;branch=z9hG4bKinv2;rport=7200;received=127.0.0.1\r\n
From: <sip:alice@127.0.0.1>;tag=c1\r\n
To: <sip:bob@127.0.0.1>;tag=b9\r\n
Call-ID: call-1\r\n
CSeq: 2 INVITE\r\n
Contact: <sip:bob@127.0.0.1:7100>\r\n
Content-Type: application/sdp\r\n
Content-Length: 162\r\n
\r\n
(the answer)
```

#### `ACK` (sections 13.2.2.4 and 17.1.1.3)

There are two kinds, and they differ:

| | ACK for `3xx` to `6xx` | ACK for `2xx` |
|---|---|---|
| Request-URI | that of the `INVITE` | the URI in the response's `Contact` |
| Sent to | where the `INVITE` went | that URI's host and port |
| `Via` branch | **the same** as the `INVITE` | **a new one** |
| `To` | from the response, with its tag | from the response, with its tag |
| `From`, `Call-ID` | as the `INVITE` | as the `INVITE` |
| `CSeq` | the `INVITE`'s number, method `ACK` | the `INVITE`'s number, method `ACK` |

```text
ACK sip:bob@127.0.0.1:7100 SIP/2.0\r\n
Via: SIP/2.0/UDP 127.0.0.1:7200;branch=z9hG4bKack2;rport\r\n
Max-Forwards: 70\r\n
From: <sip:alice@127.0.0.1>;tag=c1\r\n
To: <sip:bob@127.0.0.1>;tag=b9\r\n
Call-ID: call-1\r\n
CSeq: 2 ACK\r\n
Content-Length: 0\r\n
\r\n
```

Each time a copy of the final response arrives, send the `ACK` again.

A `2xx`, the `Call-ID` and the two tags make a **dialog**: a relationship in which either side may send more requests.

#### `BYE` (section 15)

Ends a dialog. The caller sends it after the last audio: Request-URI and destination from the `200`'s `Contact`, the same `From`, `To` (with tag) and `Call-ID`, `CSeq` one higher than the `INVITE`, a new branch. The reply is `200`.

```text
BYE sip:bob@127.0.0.1:7100 SIP/2.0\r\n
Via: SIP/2.0/UDP 127.0.0.1:7200;branch=z9hG4bKbye3;rport\r\n
Max-Forwards: 70\r\n
From: <sip:alice@127.0.0.1>;tag=c1\r\n
To: <sip:bob@127.0.0.1>;tag=b9\r\n
Call-ID: call-1\r\n
CSeq: 3 BYE\r\n
Content-Length: 0\r\n
\r\n
```

A `BYE` may also arrive at the caller, from the callee, while audio is flowing: answer `200` and stop.

#### What `answer` replies

`answer` holds **one call at a time**.

| Request | State | Reply |
|---|---|---|
| `INVITE` with an acceptable offer | idle | `180 Ringing`, then `200 OK` with the answer |
| `INVITE` with no acceptable offer | idle | `488 Not Acceptable Here` |
| `INVITE` of another call | busy | `486 Busy Here` |
| `ACK` | | none; stop retransmitting the `200` |
| `BYE` matching the call's `Call-ID` and both tags | in a call | `200`, end the call |
| `BYE`, anything else | | `481` |
| `OPTIONS` | | `200` with `Allow` |
| Anything else | | `501` |

The answer's `m=audio` port is `--rtp-port`, and its `c=` is the address of `--listen`.

The `200` to an `INVITE` is **retransmitted by the user agent** until the `ACK` comes (section 13.3.1.4): after `T1`, then doubling up to `T2`. If none comes within `64 * T1`, `answer` drops the call *(our choice; the RFC says to send `BYE`)*.

### RTP

RTP carries the sound. One packet holds `ptime` milliseconds: with PCMU that is `8 * ptime` bytes, 160 for 20 ms. It uses an even port by convention, with RTCP on the next port up (RFC 3550 section 11).

#### Header (section 5.1)

```text
 0                   1                   2                   3
 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|V=2|P|X|  CC   |M|     PT      |       sequence number         |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|                           timestamp                           |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|                             SSRC                              |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
```

All numbers are big-endian.

| Offset | Size | Field | Sender writes | Receiver |
|---|---|---|---|---|
| 0 | 2 bits | V | 2 | ignores the packet if not 2 |
| | 1 bit | P | 0 | if 1, the last byte says how many bytes at the end, itself included, are padding |
| | 1 bit | X | 0 | if 1, an extension follows the CSRCs: 2 bytes of id, 2 bytes of length in 32-bit words, then that many words |
| | 4 bits | CC | 0 | skips `4 * CC` bytes of CSRC list after the header |
| 1 | 1 bit | M | 0 (no silence suppression, RFC 3551 section 4.1) | ignores |
| | 7 bits | PT | 0 (PCMU) | ignores the packet if not 0 |
| 2 | 2 | sequence number | first is random, then +1 per packet, wrapping | detects loss and disorder |
| 4 | 4 | timestamp | first is random, then + the number of samples in the previous packet | places the audio in time |
| 8 | 4 | SSRC | random, fixed for the stream | identifies the source |

A packet shorter than its header says is ignored.

**Example.** The first packet of `--ssrc 42 --seq 1000 --timestamp 8000` with 20 ms of silence:

```text
80 00 03 e8   V=2 P=0 X=0 CC=0, M=0 PT=0, sequence 1000
00 00 1f 40   timestamp 8000
00 00 00 2a   SSRC 42
ff ff ff ...  160 bytes of audio
```

The second starts `80 00 03 e9 00 00 1f e0 00 00 00 2a`.

The sequence number counts **packets**; the timestamp counts **samples**. The last packet of a file may be short.

**Pacing.** Packet `n` (from 0) is sent `n * ptime` after the first. Measure from the start, not from the previous send, or small delays add up.

### RTCP (section 6)

RTCP packets travel together in one datagram, a **compound packet**: first a sender or receiver report, then a source description naming the sender, then anything else. Each packet starts with:

| Offset | Size | Field |
|---|---|---|
| 0 | 1 | `V=2`, `P=0`, and a 5-bit count (`0x80` + count) |
| 1 | 1 | packet type: 200 SR, 201 RR, 202 SDES, 203 BYE |
| 2 | 2 | length of this packet **in 32-bit words, minus one** |

`switchboard send` sends the following to the RTP port **+ 1**, from its RTP socket *(our choice)*.

**Sender report** (type 200, count 0, length 6; 28 bytes):

| Offset | Size | Field |
|---|---|---|
| 4 | 4 | SSRC |
| 8 | 8 | NTP timestamp: seconds since 1900-01-01 (Unix time + 2208988800), then the fraction of a second in units of 2^-32 |
| 16 | 4 | RTP timestamp that matches that instant |
| 20 | 4 | packets sent |
| 24 | 4 | payload bytes sent (headers not counted) |

**SDES** (type 202, count 1): after the 4-byte header one **chunk**: the SSRC, then an item of type 1 (`CNAME`), a length byte and that many bytes of text, then `00` bytes: at least one, and enough to end on a 4-byte boundary.

**BYE** (type 203, count 1, length 1): the 4-byte header and the SSRC.

The sender transmits **SR + SDES** every 5 seconds while sending (first after 5 seconds), and, one `ptime` after the last RTP packet, **SR + SDES + BYE**.

**Example.** The final compound packet after 3 packets of 160 bytes, `--ssrc 42 --cname t@x`:

```text
80 c8 00 06                      SR, length 6
00 00 00 2a                      SSRC 42
ed 3c 5a 00 80 00 00 00          NTP timestamp (varies)
00 00 21 20                      RTP timestamp 8480 = 8000 + 480
00 00 00 03                      packets 3
00 00 01 e0                      bytes 480
81 ca 00 03                      SDES, 1 chunk, length 3
00 00 00 2a                      SSRC 42
01 03 74 40 78                   CNAME, 3 bytes, "t@x"
00 00 00                         end of items, padding
81 cb 00 01                      BYE, 1 source, length 1
00 00 00 2a                      SSRC 42
```

A receiver walks the datagram packet by packet using the length fields, skips types it does not use, and stops at anything that does not fit. A `BYE` listing the stream's SSRC ends the stream.

### Receiving and measuring

The receiver follows the **first SSRC** it gets a valid packet from, and ignores others.

**Order and loss** (appendix A.1 and A.3). Keep the highest sequence number seen (`max`), the number of times it has wrapped (`cycles`) and the first one (`base`). For each packet, let `d` be `seq - max` modulo 65536:

| `d` | Meaning | Action |
|---|---|---|
| 1 to 2999 | newer | if `seq < max`, `cycles` += 1; `max` = `seq` |
| 0, or 65437 to 65535 | a duplicate or a late packet | count it as **out of order** (duplicates too) |
| anything else | too far off | ignore the packet entirely |

```text
extended = cycles * 65536 + max
expected = extended - base + 1
lost     = expected - received        (negative if there were duplicates)
```

**Jitter** (section 6.4.1) measures how unevenly packets arrive. For each received packet, let `R` be its arrival time and `S` its RTP timestamp, both in samples (1 ms = 8 samples). Against the packet received before it:

```text
D = (R - R_previous) - (S - S_previous)
J = J + (|D| - J) / 16                 J starts at 0; the first packet changes nothing
```

Report `J / 8` milliseconds.

**The audio file.** Each payload belongs at byte `timestamp - first timestamp` (modulo 2^32) of the file. Bytes never received are `FF`, silence. A payload that would start before the file (an earlier timestamp than the first packet) or more than 80000 bytes past its current end is not written.

The statistics line, printed once when the stream ends:

```text
received 5 packets, lost 1, out of order 1, jitter 2.5 ms
```

`jitter` has one decimal. The stream ends at the `BYE` (after reading anything that arrives in the next 100 ms), or after `--idle-timeout` without a packet.

### States

The caller:

```text
          INVITE            1xx                 2xx / ACK            media sent / BYE        200
  start ---------> calling ------> proceeding -----------> streaming -----------------> ending ----> done
                     |  3xx-6xx / ACK   |                      | BYE received / 200
                     +------------------+---> done             +--------------------> done
```

`answer`:

```text
  idle --INVITE / 180, 200--> answered --ACK--> streaming --BYE / 200--> idle
              ^                    |                 (RTP is accepted in both)
              +--- 64*T1, no ACK --+
```

### Timing

`T1` (`--t1`, default 500 ms) estimates a round trip; `T2` is `8 * T1` (4 s by default).

| Who | Retransmits | Schedule | Gives up after |
|---|---|---|---|
| Client, `INVITE` (timers A, B) | until any response | after `T1`, doubling, no cap | `64 * T1` |
| Client, other requests (E, F) | until a final response | after `T1`, doubling, capped at `T2` | `64 * T1` |
| `answer`, its `200` to `INVITE` | until the `ACK` | after `T1`, doubling, capped at `T2` | `64 * T1` |

A retransmission is **the identical datagram**, same branch and `CSeq`. A response belongs to a request when the branch of its first `Via` and the method in its `CSeq` match; drop others.

A server remembers each final response for `64 * 500 ms` = 32 s, under the request's first `Via` branch, `Via` host and port, and method, and resends it for a retransmission without acting again (timer J). It remembers at most 1024, forgetting the oldest.

### Example sessions

All text lines end in `CR LF`. `C` is the sender of a request, `S` the registrar.

**Registering with a password** (`serve --nonce testnonce`, user `alice` / `wonderland`):

```text
C: REGISTER sip:127.0.0.1 SIP/2.0\r\n
C: Via: SIP/2.0/UDP 127.0.0.1:7000;branch=z9hG4bKa1;rport\r\n
C: Max-Forwards: 70\r\n
C: From: <sip:alice@127.0.0.1>;tag=a1\r\n
C: To: <sip:alice@127.0.0.1>\r\n
C: Call-ID: reg-alice\r\n
C: CSeq: 1 REGISTER\r\n
C: Contact: <sip:alice@127.0.0.1:7000>\r\n
C: Content-Length: 0\r\n
C: \r\n
S: SIP/2.0 401 Unauthorized\r\n
S: Via: SIP/2.0/UDP 127.0.0.1:7000;branch=z9hG4bKa1;rport=7000;received=127.0.0.1\r\n
S: From: <sip:alice@127.0.0.1>;tag=a1\r\n
S: To: <sip:alice@127.0.0.1>;tag=1f0c9a44\r\n
S: Call-ID: reg-alice\r\n
S: CSeq: 1 REGISTER\r\n
S: WWW-Authenticate: Digest realm="127.0.0.1", nonce="testnonce", algorithm=MD5, qop="auth"\r\n
S: Content-Length: 0\r\n
S: \r\n
C: REGISTER sip:127.0.0.1 SIP/2.0\r\n
C: Via: SIP/2.0/UDP 127.0.0.1:7000;branch=z9hG4bKa2;rport\r\n
C: Max-Forwards: 70\r\n
C: From: <sip:alice@127.0.0.1>;tag=a1\r\n
C: To: <sip:alice@127.0.0.1>\r\n
C: Call-ID: reg-alice\r\n
C: CSeq: 2 REGISTER\r\n
C: Contact: <sip:alice@127.0.0.1:7000>\r\n
C: Authorization: Digest username="alice", realm="127.0.0.1", nonce="testnonce", uri="sip:127.0.0.1", response="7cb27c9e6f06468414360ef54e68a551", algorithm=MD5, qop=auth, nc=00000001, cnonce="0a4f113b"\r\n
C: Content-Length: 0\r\n
C: \r\n
S: SIP/2.0 200 OK\r\n
S: Via: SIP/2.0/UDP 127.0.0.1:7000;branch=z9hG4bKa2;rport=7000;received=127.0.0.1\r\n
S: From: <sip:alice@127.0.0.1>;tag=a1\r\n
S: To: <sip:alice@127.0.0.1>;tag=77b01c2e\r\n
S: Call-ID: reg-alice\r\n
S: CSeq: 2 REGISTER\r\n
S: Contact: <sip:alice@127.0.0.1:7000>;expires=3600\r\n
S: Content-Length: 0\r\n
S: \r\n
```

A complete **call**, from `INVITE` to `BYE`, is the diagram under [Overview](#overview) with the messages shown in the sections above.

### Error and edge-case examples

| Input | Result |
|---|---|
| `hello\r\n` or random bytes | nothing |
| `\r\n\r\n` | nothing |
| An `OPTIONS` without `Call-ID` | `400`, with `Via`, `From`, `To` and `CSeq` copied |
| `Content-Length: 50` with an empty body | `400` |
| `Content-Length: 0` followed by 4 extra bytes | handled; the extra bytes are ignored |
| `OPTIONS sip:127.0.0.1 SIP/3.0` | `505` |
| `FROB sip:127.0.0.1 SIP/2.0` | `501` |
| Compact and folded headers, `v:`, `f:`, `t:`, `i:`, `l:` | handled like the long ones; the reply uses long names |
| A message split across two datagrams | each half is treated on its own: the first is a request whose missing headers or short body give `400`, or nothing; the second is dropped |
| Two messages in one datagram | the first is handled; the rest is beyond its `Content-Length` and ignored |
| An RTP datagram of 11 bytes, or version 1 | ignored |
| An RTCP packet whose length runs past the datagram | the rest is ignored |

## Behavior

Registrar (`serve`):

- **R1** Listens on UDP at `--listen` and logs a line containing `listening` to standard error when ready.
- **R2** Answers `OPTIONS` with `200` and `Allow`.
- **R3** Builds responses as under [Building a response](#building-a-response-section-826): copied headers, an added `To` tag, `rport` and `received`.
- **R4** Accepts compact, folded and case-varied headers, and ignores bytes past `Content-Length`.
- **R5** Replies `400`, `405`, `420`, `481`, `501`, `505` as tabled, drops non-SIP input and responses, never answers `ACK`, and keeps running.
- **R6** Adds, updates, lists and removes bindings, and expires them.
- **R7** Applies `--min-expires`, `--max-expires`, `--default-expires`, the `*` rules and the `CSeq` rule, changing nothing on failure.
- **R8** Answers a retransmitted request with the identical response and does not act on it again.
- **R9** Challenges with `401` and verifies digests, with `403` for another user's AOR and `stale=true` for an unknown nonce.
- **R10** Redirects `INVITE` with `302`, or replies `404` or `480`.

User agents:

- **R11** `register` sends a well-formed `REGISTER` to `--server` from its `--listen` address, with `Contact: <sip:user@listen-address>` and `Expires`. The Request-URI is `sip:` and the AOR's host (and port, if written); `From` and `To` hold the AOR as `<URI>`, with no display name. `--fetch` sends no `Contact` and no `Expires`. `--remove-all` sends `Contact: *` and `Expires: 0`.
- **R12** `register` answers a `401` once (once more if `stale=true`), with or without `qop`, and retries a `423` once with its `Min-Expires`.
- **R13** On `200`, `register` prints one line per `Contact` in the reply, `<uri> expires=N` (the URI without brackets), or `no bindings`, and exits 0.
- **R14** Requests are retransmitted and time out as under [Timing](#timing).
- **R15** `call` prints `redirected to <uri>` when redirected, `answered by <uri>` on `2xx` (the `Contact` URI), then `sent N packets, B bytes`, then `call ended`.
- **R16** `call` offers SDP, follows one redirect, sends the right `ACK`s, streams to the answer's address and port, sends RTCP to that port + 1, and ends with `BYE`.
- **R17** `answer` registers, prints `registered`, replies as tabled, retransmits its `200` until `ACK`, and refreshes its registration after half of the lifetime granted.
- **R18** `answer` receives the audio and, when the call ends, prints the statistics line and writes `--out`. With `--once` it then removes its binding and exits 0. A new call replaces the file.
- **R19** On Ctrl-C: `answer` removes its binding and exits 0; `call` sends `BYE` if in a call, and exits 0; `serve` exits 0; `recv` prints its statistics line and exits 0.

Media:

- **R20** `send` sends RTP packets as specified, one every `ptime`, then prints `sent N packets, B bytes`.
- **R21** `send` sends RTCP to the next port: SR and SDES, and BYE at the end.
- **R22** `recv` logs `listening`, follows one SSRC, ignores invalid packets, and ends on `BYE` or idleness.
- **R23** `recv` computes received, lost, out of order and jitter as above, and writes the audio file.

## Limits and timeouts

| Limit | Value |
|---|---|
| SIP datagram | 8192 bytes; longer ones are dropped |
| Headers in a message | 64; more gets `400` *(our choice)* |
| Bindings per user | 10 |
| Users holding bindings at once | 10000 |
| Remembered responses, nonces | 1024 each |
| RTP datagram | 2048 bytes |
| Audio file written | 64 MiB; later audio is not written |
| Input audio file | 64 MiB; larger is an error |

## Errors and exit codes

| Code | Meaning |
|---|---|
| `0` | Success, or a clean stop on Ctrl-C |
| `1` | Runtime or configuration error: cannot bind, unreadable or invalid file, missing password when challenged |
| `2` | Command-line usage error |
| `3` | The other side refused: a final status of 300 or above that was not handled, or a second `401`. Standard error holds the status line's code and reason, such as `403 Forbidden` |
| `4` | No answer: a request timed out, or `--ring-timeout` passed |

## Acceptance criteria

- Every test in `stages.toml` passes: `cargo run -p draugr-harness -- 59 --bin <path>`.
- With `serve`, `answer` and `call` in three terminals, a file sent by `call --file` arrives byte for byte in `answer --out`.
- `cargo clippy --all-targets -- -D warnings` is clean, and no input from the network can make `switchboard` panic.
