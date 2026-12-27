# 34. HTTP caching proxy: specification

## Scope

You build `larder`, a **forward proxy** for HTTP. Clients such as `curl` or a web browser send their requests to it instead of to the web server. `larder` passes them on, keeps a copy of the answers that may be kept, and serves that copy again while it is good. For `https`, where it cannot see inside, it opens a **tunnel**.

The rules come from:

| Document | What it defines |
|---|---|
| [RFC 9110](https://www.rfc-editor.org/rfc/rfc9110) | What HTTP messages mean; proxies, `CONNECT`, conditional requests |
| [RFC 9111](https://www.rfc-editor.org/rfc/rfc9111) | Caching: what may be stored, for how long, and how to check it again |
| [RFC 9112](https://www.rfc-editor.org/rfc/rfc9112) | How HTTP/1.1 puts messages on a connection |
| [RFC 9211](https://www.rfc-editor.org/rfc/rfc9211) | The `Cache-Status` field, which says what a cache did |
| [RFC 9931](https://www.rfc-editor.org/rfc/rfc9931) | Why a proxy closes the connection after refusing `CONNECT` |

**Implemented:** `http` requests in absolute-form with any method; request bodies; responses framed by length, chunks or close; `CONNECT` tunnels; a shared in-memory cache with freshness, age, validation, `Vary`, invalidation and a size limit.

**Left out:**

- **Range requests and partial content.** A request with `Range` goes to the origin, and `206` responses are never stored.
- **A disk cache.** The cache lives in memory and is empty at each start.
- **Updating stored responses from `HEAD`** (RFC 9111 [section 4.3.5](https://www.rfc-editor.org/rfc/rfc9111#section-4.3.5) says a cache should).
- **Reusing connections to origins.** Each forwarded request uses a new one. Tutorial 51 pools them.
- **Collapsing** simultaneous misses for one URI into one request.
- **Trailer fields** (read and discarded), protocol upgrades (`Upgrade` is removed, so plain-HTTP WebSockets do not work), `TRACE`, proxy authentication, chaining to another proxy, and `https` in absolute-form.
- **The `stale-while-revalidate` and `stale-if-error`** extensions of RFC 5861, and `immutable`.

The command line, the configuration, the limits, the wording of errors and the order of fields are this tutorial's own rules. So are the places that are **stricter or simpler than the RFC requires**; each is marked *(our choice)*.

> A proxy acts for whoever can reach it. Keep `larder` on `127.0.0.1`. An open proxy on a network is found within hours and used to attack others under your address.

## Command line

```text
larder [--host <HOST>] [--port <PORT>] [--name <NAME>] [--connect-port <PORT>]...
       [--max-size <BYTES>] [--max-object <BYTES>] [--max-connections <N>]
       [--timeout <SECS>] [--idle-timeout <SECS>] [--tunnel-timeout <SECS>]
       [--config <FILE>]
larder --help | --version
```

| Flag | Meaning | Environment variable | Default | Allowed |
|---|---|---|---|---|
| `--host` | Address to listen on | `LARDER_HOST` | `127.0.0.1` | IP address or host name |
| `--port` | Port to listen on | `LARDER_PORT` | `3128` | 0 to 65535; 0 lets the system choose |
| `--name` | The proxy's name in `Via` and `Cache-Status` | `LARDER_NAME` | `larder` | a [token](#message-format) that starts with a letter, 1 to 64 bytes |
| `--connect-port` | A port `CONNECT` may reach; repeat for more | `LARDER_CONNECT_PORTS` (comma-separated) | `443` | 1 to 65535 |
| `--max-size` | Most bytes the cache holds; `0` turns caching off | `LARDER_MAX_SIZE` | `67108864` | 0 to 1099511627776 |
| `--max-object` | Largest body the cache stores | `LARDER_MAX_OBJECT` | `1048576` | 0 to 1073741824 |
| `--max-connections` | Client connections served at once, tunnels included | `LARDER_MAX_CONNECTIONS` | `128` | 1 to 4096 |
| `--timeout` | Seconds for a request head to arrive, to connect to an origin, and for each read or write | `LARDER_TIMEOUT` | `10` | 1 to 3600 |
| `--idle-timeout` | Seconds a client connection may wait for its next request | `LARDER_IDLE_TIMEOUT` | `5` | 1 to 3600 |
| `--tunnel-timeout` | Seconds a tunnel may carry nothing in either direction | `LARDER_TUNNEL_TIMEOUT` | `300` | 1 to 86400 |
| `--config` | A TOML file | `LARDER_CONFIG` | none | a path |

`larder` writes nothing to standard output (except for `--help` and `--version`). Logs and errors go to standard error. `RUST_LOG` controls logging; without it, the level is `info`.

## Configuration

`--config` (or `LARDER_CONFIG`) names a TOML file. No file is read unless one is named. A named file that cannot be read is an error.

```toml
# larder.toml
[proxy]
host = "127.0.0.1"
port = 3128
name = "larder"
connect_ports = [443, 8443]
max_connections = 128
timeout = 10
idle_timeout = 5
tunnel_timeout = 300

[cache]
max_size = 67108864
max_object = 1048576
```

Both tables and every key are optional. An unknown table or key, a value of the wrong type, or a value outside the allowed range is an error. An empty `connect_ports` list turns `CONNECT` off.

For each setting, the first of these that is present wins: **flag, environment variable, configuration file, default**. A list is taken whole from one source; lists are not merged.

## Protocol

### Overview

There are three roles:

- the **client**, which is configured to use a proxy;
- the **proxy**, `larder`, which is a server to the client and a client to the origin;
- the **origin server**, which holds the real resource.

Everything runs over TCP. A proxy has no standard port; `3128` is customary and needs no special rights. The client **connects and speaks first**, with a request. The proxy answers, either from its cache or by connecting to the origin (default port 80 for `http`), sending the request there and passing the response back. The client connection may then carry more requests.

```text
client ──request──▶ larder ──request──▶ origin
client ◀─response── larder ◀─response── origin
```

With `CONNECT`, the client asks for a raw pipe to a host and port. Once the proxy says `200`, it copies bytes both ways and understands none of them.

### Message format

A request and a response have the same shape: a **start line**, zero or more **field lines** (header fields), an **empty line**, and then perhaps **content** (the body).

```abnf
request        = request-line *( field-line CRLF ) CRLF [ content ]
request-line   = method SP request-target SP HTTP-version CRLF
response       = status-line *( field-line CRLF ) CRLF [ content ]
status-line    = HTTP-version SP 3DIGIT SP reason CRLF
HTTP-version   = "HTTP/" DIGIT "." DIGIT
field-line     = field-name ":" OWS field-value OWS
field-name     = token
OWS            = *( SP / HTAB )
method         = token
token          = 1*tchar
tchar          = ALPHA / DIGIT / "!" / "#" / "$" / "%" / "&" / "'" / "*"
               / "+" / "-" / "." / "^" / "_" / "`" / "|" / "~"

; the two request-target forms larder accepts
absolute-form  = "http://" authority [ path ] [ "?" query ]   ; every method but CONNECT
authority-form = host ":" port                                ; CONNECT only
authority      = host [ ":" [ port ] ]
host           = "[" IPv6address "]" / name     ; name: 1 or more, none of / ? # : @ [ ]
port           = 1*DIGIT                        ; 1 to 65535
```

- **Field names are case-insensitive**, and so are the words `close`, `chunked`, `100-continue` and the cache directive names. Method names are case-sensitive.
- A field value is what is left after removing the white space around it. It may hold bytes above `0x7F`, which need not be UTF-8.
- Several lines with one name mean the same as one line with the values joined by commas (RFC 9110 [section 5.3](https://www.rfc-editor.org/rfc/rfc9110#section-5.3)). `Set-Cookie` is the exception, so never join lines that you forward.

A client talking to a proxy writes the **whole URL** in the request line. That is how the proxy learns where to go:

```text
GET http://example.org:8080/a?b=1 HTTP/1.1
```

### Framing

#### Heads

- A head ends with an empty line. A line ends at LF; a CR just before it belongs to the line ending, so a **bare LF is accepted** (RFC 9112 [section 2.2](https://www.rfc-editor.org/rfc/rfc9112#section-2.2)). A CR anywhere else makes the message invalid. NUL in a field value does too.
- A field line with no `:`, with a name that is not a token (so white space before the colon), or starting with SP or HTAB (obsolete line folding) makes the message invalid.
- Empty lines before a request line are ignored.
- A request head is at most **32768 bytes**; a response head from an origin at most **65536 bytes** *(our choice)*. Each `1xx` head is counted on its own.

A head may arrive in any number of reads, and one read may hold the end of one message and the start of the next.

#### Request bodies

In this order (RFC 9112 [section 6.3](https://www.rfc-editor.org/rfc/rfc9112#section-6.3)):

1. `Transfer-Encoding` is present:
   - in an HTTP/1.0 request, or together with `Content-Length`: `400`;
   - if the value is not exactly `chunked`: `501`;
   - otherwise the body is [chunked](#chunked-bodies).
2. `Content-Length` is present: take every value from every such line, split at commas. All must be the same string of digits that fits in 64 bits, or the answer is `400`. The body is exactly that many bytes.
3. Neither: there is no body.

#### Response bodies

In this order:

1. The request was `HEAD`, or the status is `1xx`, `204` or `304`: **no body**, whatever the fields say.
2. `Transfer-Encoding` is present: if the response is HTTP/1.1, the value is exactly `chunked` and there is no `Content-Length`, the body is chunked. Otherwise the response is **invalid** *(our choice)*.
3. `Content-Length` is present: as for requests. Bad or conflicting values make the response invalid.
4. Otherwise the body is everything **until the origin closes** the connection.

A body that ends early (cases 2 and 3), or a bad chunk, makes the response **incomplete**. An incomplete response is **never stored**. If the client has already been sent part of it, `larder` closes the client connection without finishing the message, so the client can tell.

#### Chunked bodies

```abnf
chunked-body  = *chunk last-chunk trailer CRLF
chunk         = size [ extension ] CRLF data CRLF   ; data is exactly size bytes
last-chunk    = 1*"0" [ extension ] CRLF
size          = 1*HEXDIG
extension     = OWS ";" *<any byte except CR and LF>
trailer       = *( field-line CRLF )
```

Lines here end in **CRLF**. A size line is at most 4096 bytes and the trailer at most 65536. A size that is malformed or does not fit in 64 bits, or data not followed by CRLF, is an error.

`larder` **decodes** chunked bodies and never copies the framing through. How it cuts a response into chunks of its own is up to you.

### Handling a request

Apply these steps in order. The first that fails decides.

| Step | Check | Failure |
|---|---|---|
| 1 | The head arrives within `timeout` of its first byte | `408` |
| 2 | The head is within 32768 bytes | `431` |
| 3 | The request line is a method token, one space, a target of visible ASCII, one space, `HTTP/`digit`.`digit | `400` |
| 4 | The major version is `1` | `505` |
| 5 | Every field line is well formed | `400` |
| 6 | An HTTP/1.1 request has exactly one `Host` line; any request has at most one | `400` |
| 7 | [Body framing](#request-bodies) | `400`, `501` |
| 8 | The method is not `TRACE` *(our choice)* | `501` |
| 9 | The target has the right form for the method (below) | `400`, `501` |
| 10 | No `Via` entry names this proxy | `508` |
| 11 | `CONNECT` only: the port is in the allowed list | `403` |

For step 9:

- For `CONNECT` the target must be authority-form, and the request must have no body (`Transfer-Encoding`, or a length above 0, is `400`).
- Otherwise it must be absolute-form. The scheme is `http` in any case. An `https` URL is `501`; `*`, a path such as `/a`, or anything else is `400`: `larder` is not an origin server.
- A user name (`@` in the authority), an empty host or a bad port is `400`. An empty or missing port in absolute-form means 80.

Step 10 stops loops through other proxies (RFC 9110 [section 7.6](https://www.rfc-editor.org/rfc/rfc9110#section-7.6)). A request `larder` sends straight back to itself is in origin form, so step 9 already refuses it. A `Via` entry is `protocol SP name`, entries are separated by commas, and the check compares the second word with `--name`, ignoring case. `508 Loop Detected` comes from [RFC 5842](https://www.rfc-editor.org/rfc/rfc5842#section-7.2) *(our choice of status)*.

The `Host` field of the client is **ignored** once it has passed step 6: the target says where the request goes (RFC 9112 [section 3.2.2](https://www.rfc-editor.org/rfc/rfc9112#section-3.2.2)).

### Forwarding the request

`larder` connects to the target's host and port, trying every address of a name, and sends:

1. `METHOD path?query HTTP/1.1`. The path and query are **exactly as written**; an empty path becomes `/`, or `*` for `OPTIONS` with no query.
2. `Host: AUTHORITY`, the authority exactly as written in the target.
3. The client's other field lines, in order, **except** those listed below.
4. `If-None-Match` and `If-Modified-Since`, only when [validating](#validation).
5. `Content-Length: N`, if the request had a body (also when `N` is 0).
6. `Via: 1.1 larder`, naming the version of the client's request (`1.0` or `1.1`) and `--name`. It comes after any `Via` lines the client sent, which are kept.
7. `Connection: close`
8. An empty line, then the body.

**Removed fields** (RFC 9110 [section 7.6.1](https://www.rfc-editor.org/rfc/rfc9110#section-7.6.1)): these belong to one connection, not to the message.

- `Connection`, and **every field it names**;
- `Proxy-Connection`, `Keep-Alive`, `TE`, `Transfer-Encoding`, `Upgrade`, `Trailer`, `Proxy-Authorization`;
- `Host`, `Content-Length` and `Expect`, which the proxy writes or handles itself.

**Bodies.** A `Content-Length` body is passed on as it arrives, however large. A chunked body is collected first, so that its length is known, and is at most **16777216 bytes**; `413` as soon as the chunk sizes add up to more.

**`Expect: 100-continue`.** If an HTTP/1.1 request with a body carries it, `larder` answers `HTTP/1.1 100 Continue` CRLF CRLF to the client before reading the body *(our choice: RFC 9110 [section 10.1.1](https://www.rfc-editor.org/rfc/rfc9110#section-10.1.1) has a proxy forward the expectation; answering at once is what it allows only for an HTTP/1.0 next hop)*.

**`Max-Forwards`** (only for `OPTIONS`, RFC 9110 [section 7.6.2](https://www.rfc-editor.org/rfc/rfc9110#section-7.6.2)). If it is `0`, do not forward: answer `HTTP/1.1 200 OK` yourself with `Date`, `Content-Length: 0` and, if closing, `Connection: close`. If it is a larger number, forward it decreased by one, at its place. Anything else is forwarded unchanged.

For example, this request from the client:

```text
C: GET http://127.0.0.1:8000/a?x=1 HTTP/1.1\r\n
C: Host: wrong.example\r\n
C: User-Agent: curl/8.7.1\r\n
C: Proxy-Connection: Keep-Alive\r\n
C: Connection: X-Hop\r\n
C: X-Hop: 1\r\n
C: Accept: */*\r\n
C: \r\n
```

reaches the origin as:

```text
P: GET /a?x=1 HTTP/1.1\r\n
P: Host: 127.0.0.1:8000\r\n
P: User-Agent: curl/8.7.1\r\n
P: Accept: */*\r\n
P: Via: 1.1 larder\r\n
P: Connection: close\r\n
P: \r\n
```

### Sending the response

The client gets, in this order:

1. `HTTP/1.1 NNN reason`, with the origin's status and reason.
2. The origin's (or the stored) field lines, in order, **except** the removed ones: `Connection` and every field it names, `Proxy-Connection`, `Keep-Alive`, `TE`, `Transfer-Encoding`, `Upgrade`, `Trailer`, `Proxy-Authenticate`, `Proxy-Authentication-Info` and `Content-Length`. A `Cache-Status` line added by another cache is kept.
3. `Date: …`, only if the origin sent no `Date`: the time the response was received (RFC 9110 [section 6.6.1](https://www.rfc-editor.org/rfc/rfc9110#section-6.6.1)).
4. `Via: 1.1 larder`, naming the version of the origin's response.
5. `Age: N`, only on a response [from the cache](#age) that was not just validated.
6. `Cache-Status: larder; …`, see [Cache-Status](#cache-status).
7. The framing:
   - no body (`HEAD`, `204`, `304`): `Content-Length` with the origin's value if it had one (the stored body's length for a `HEAD` answered from the cache), otherwise nothing;
   - a length is known: `Content-Length: N`;
   - no length known, HTTP/1.1 client: `Transfer-Encoding: chunked`;
   - no length known, HTTP/1.0 client: nothing, and the body ends when the connection closes.
8. `Connection: close`, if the connection will close after this response.

A response body is passed on **as it arrives**, without waiting for the end.

**Interim responses.** Each `1xx` from the origin is passed to an HTTP/1.1 client at once, as its status line and its end-to-end fields, with no additions. HTTP/1.0 clients get none. `101 Switching Protocols` is an invalid response, because `larder` never asks to switch.

**Client connections** (RFC 9112 [section 9.3](https://www.rfc-editor.org/rfc/rfc9112#section-9.3)). The connection stays open after a response unless one of these holds:

- the request is HTTP/1.0 (a proxy must not keep such a connection);
- its `Connection` field lists `close`;
- the response body has no length and ends by closing;
- the response was an [error of the proxy's own](#errors-of-the-proxys-own);
- the server is shutting down.

A connection that sends nothing of a next request for `idle_timeout` is closed silently. Pipelined requests are answered in order.

### Errors of the proxy's own

```text
HTTP/1.1 502 Bad Gateway\r\n
Date: Sat, 26 Dec 2026 09:00:00 GMT\r\n
Content-Type: text/plain; charset=utf-8\r\n
Content-Length: 16\r\n
Connection: close\r\n
\r\n
502 Bad Gateway\n
```

The body is the code, a space, the reason and LF; it is left out in answer to `HEAD`. There is no `Via` and no `Cache-Status`. `larder` **always closes** after such an error *(our choice)*. It first shuts down its sending side and then reads and discards what arrives, until EOF or for 2 seconds, so that the error is not lost to a reset.

| Status line | When |
|---|---|
| `HTTP/1.1 400 Bad Request` | a malformed request or target |
| `HTTP/1.1 403 Forbidden` | `CONNECT` to a port that is not allowed |
| `HTTP/1.1 408 Request Timeout` | the request did not arrive in time |
| `HTTP/1.1 413 Content Too Large` | a chunked request body over 16 MiB |
| `HTTP/1.1 431 Request Header Fields Too Large` | a request head over 32768 bytes |
| `HTTP/1.1 501 Not Implemented` | `TRACE`, an `https` URL, an unsupported transfer coding |
| `HTTP/1.1 502 Bad Gateway` | cannot resolve or connect; the origin closed early; an invalid or oversized response head |
| `HTTP/1.1 504 Gateway Timeout` | the origin did not connect or answer in time; see also [the cache](#when-the-origin-cannot-be-reached) |
| `HTTP/1.1 505 HTTP Version Not Supported` | not HTTP/1.x |
| `HTTP/1.1 508 Loop Detected` | the request has already been through this proxy |

### CONNECT tunnels

```text
C: CONNECT example.org:443 HTTP/1.1\r\n
C: Host: example.org:443\r\n
C: \r\n
S: HTTP/1.1 200 Connection Established\r\n
S: \r\n
(from here on, raw bytes both ways)
```

- The proxy connects to the host and port **first**. Failure is `502` or `504`.
- The `200` response has **no fields at all**, and no body framing: the tunnel begins right after the empty line (RFC 9110 [section 9.3.6](https://www.rfc-editor.org/rfc/rfc9110#section-9.3.6)).
- Bytes the client sent after its request head are the first bytes of the tunnel. They are held until the connection is made, then passed on. They are not another request.
- **Every refusal closes the connection** (RFC 9931 [section 8](https://www.rfc-editor.org/rfc/rfc9931#section-8)). A client may send data before it hears the answer; if the proxy went on reading requests, that data could be taken for one.
- When **either side** closes or fails, the proxy delivers what it has already read from that side to the other, then **closes both** (RFC 9110 section 9.3.6).
- If no byte moves in **either** direction for `tunnel_timeout`, both are closed. A one-way transfer is not idle.

### The cache

The cache is **shared**: it serves many users. It keeps responses under the **target URI**: the scheme and host in lower case, the port unless it is 80, and the path and query exactly as written (an empty path is `/`). `HTTP://Example.org:80` and `http://example.org/` are one entry. Percent-encoding is not normalised.

#### Cache-Control

The field is a comma-separated list, over all its lines, of `name` or `name=value`, where the value is a token or a quoted string (which may hold commas). Names are case-insensitive. Unknown names are ignored. If a name appears twice, the **first** counts.

A value of seconds (`delta-seconds`) is digits only. One larger than 2147483648 counts as 2147483648. An invalid or missing value in a **response** directive means `0` (stale); in a **request** directive the directive is ignored. A quoted value (`max-age="60"`) is read like a plain one.

| Response directive | Meaning for `larder` |
|---|---|
| `max-age=N` | fresh for N seconds |
| `s-maxage=N` | the same, for shared caches; it wins over `max-age`, and forbids serving stale |
| `public` | may be stored, even for a request with `Authorization` |
| `private` | do not store (with field names too, *our choice*) |
| `no-store` | do not store |
| `no-cache` | may be stored, but **never used without validation** (with field names too, *our choice*) |
| `must-revalidate` | once stale, never use without validation |
| `proxy-revalidate` | the same, for shared caches |
| `must-understand` | do not store *(our choice)* |

| Request directive | Meaning |
|---|---|
| `no-cache` | do not answer from the cache without validation |
| `no-store` | do not store this response |
| `max-age=N` | the stored response's age must be at most N; `max-age=0` rejects any stored response *(our choice: ages are whole seconds)* |
| `min-fresh=N` | it must stay fresh for at least N more seconds |
| `max-stale`, `max-stale=N` | stale is acceptable (by at most N seconds) |
| `only-if-cached` | answer from the cache or fail |

`Pragma` is ignored (it is obsolete). A proxy passes `Cache-Control` through unchanged, whether it uses it or not.

#### What is stored

A response to a **`GET`** is stored if **all** of these hold (RFC 9111 [section 3](https://www.rfc-editor.org/rfc/rfc9111#section-3)):

- the request had no `Range`, `If-Match` or `If-Unmodified-Since`;
- the status is not `1xx`, `206` or `304`;
- neither the request nor the response says `no-store`;
- the response says neither `private` nor `must-understand`;
- if the request had `Authorization`, the response says `public`, `s-maxage` or `must-revalidate` ([section 3.5](https://www.rfc-editor.org/rfc/rfc9111#section-3.5));
- the status is **heuristically cacheable** (`200`, `203`, `204`, `300`, `301`, `308`, `404`, `405`, `410`, `414`, `501`), or the response has `public`, `max-age`, `s-maxage` or `Expires`;
- there is no `Set-Cookie` *(our choice)*;
- no `Vary` value is `*` (it could never be used) *(our choice)*;
- the body is complete, is at most `max_object` bytes, and the entry fits in `max_size`.

What is stored is the status, reason and field lines as they would be forwarded (with the added `Date`), except `Age`, together with the body, when the request was sent and when the response arrived.

#### Freshness

The **freshness lifetime** of a stored response is the first of:

1. `s-maxage`;
2. `max-age`;
3. `Expires` minus `Date`. An `Expires` that is not a valid date, or is before `Date`, gives 0;
4. **heuristic**: if there is a `Last-Modified`, and the status is heuristically cacheable or the response says `public`, one tenth of (`Date` minus `Last-Modified`), at most 86400 seconds *(our choice of the limit)*;
5. otherwise 0.

The response is **fresh** while `lifetime > current_age`, and stale otherwise. A date is an HTTP date (RFC 9110 [section 5.6.7](https://www.rfc-editor.org/rfc/rfc9110#section-5.6.7)); an invalid `Date` counts as the time the response arrived.

#### Age

How old a response is counts time spent in caches before this one as well as in this one (RFC 9111 [section 4.2.3](https://www.rfc-editor.org/rfc/rfc9111#section-4.2.3)):

```text
apparent_age          = max(0, response_time - date_value)
response_delay        = response_time - request_time
corrected_age_value   = age_value + response_delay
corrected_initial_age = max(apparent_age, corrected_age_value)
resident_time         = now - response_time
current_age           = corrected_initial_age + resident_time
```

`age_value` is the response's `Age` field: its first value if it is a list, and 0 if it is absent or invalid. `request_time` is when the proxy sent its request and `response_time` when the response head arrived. Everything is in whole seconds, rounded down. `Age: current_age` replaces any `Age` when a stored response is served without validation.

#### Vary

A response with `Vary: Accept-Encoding, X-Lang` depends on those **request** fields (RFC 9111 [section 4.1](https://www.rfc-editor.org/rfc/rfc9111#section-4.1)). With the entry, `larder` keeps their values from the request that fetched it: all lines of a name, white space trimmed, joined with `, `. An absent field is different from an empty one. A later request matches only if every named field is **identical** *(our choice: no further normalisation)*.

One URI may have several entries, one per set of values. A new response replaces the entries its request matches. If several match, the newest wins.

#### Deciding how to answer

For each request, the first row that applies:

| # | Situation | Action | `Cache-Status` |
|---|---|---|---|
| 1 | The method is not `GET` or `HEAD` | forward | `fwd=method` |
| 2 | The cache is off (`max_size` is 0) | forward | `fwd=bypass` |
| 3 | It has `Range`, `If-Match` or `If-Unmodified-Since` | forward unchanged | `fwd=request` |
| 4 | No entry for the URI | forward | `fwd=uri-miss` |
| 5 | Entries, but none matches `Vary` | forward | `fwd=vary-miss` |
| 6 | The request has `Authorization` and the entry lacks `public`, `s-maxage` and `must-revalidate` | forward | `fwd=request` |
| 7 | The entry says `no-cache`, or is stale and the request's `max-stale` does not allow it | [validate](#validation) | `fwd=stale` |
| 8 | The request's `no-cache`, `max-age` or `min-fresh` rejects the entry | validate | `fwd=request` |
| 9 | Otherwise | **serve from the cache** | `hit` |

For row 7, `max-stale` allows a stale entry if `current_age - lifetime` is at most its value (any, if it has none) and the entry has none of `no-cache`, `must-revalidate`, `proxy-revalidate` and `s-maxage`.

If the request says `only-if-cached` and the row is not 9, the answer is `504` and nothing is forwarded.

A `HEAD` request is answered from a `GET` entry, by the same rows. When it must be forwarded, it is forwarded as `HEAD`, unchanged: nothing is validated, stored or removed.

Requests that share the cache do not wait for one another's network traffic.

#### Validation

A stale response is often still right. The proxy asks the origin whether it has changed (RFC 9111 [section 4.3](https://www.rfc-editor.org/rfc/rfc9111#section-4.3)), for a `GET` with a matching entry:

- The client's `If-None-Match`, `If-Modified-Since` and `If-Range` are not forwarded.
- If the entry has an `ETag`, send `If-None-Match` with that value. If it has a `Last-Modified`, send `If-Modified-Since` with that value. (If it has neither, the request is simply unconditional.)

Then:

| Origin's answer | What `larder` does |
|---|---|
| `304` | Update the entry (below) and serve it. `Cache-Status: larder; fwd=stale; fwd-status=304` (or `fwd=request; …`), and **no `Age`** |
| `5xx` | Forward it. The entry is kept, and the `5xx` is not stored |
| anything else | Forward it. The entry is removed, and the new response is stored if [allowed](#what-is-stored) (if the request says `no-store`, the old entry stays) |
| no answer | See [below](#when-the-origin-cannot-be-reached) |

**Updating from a `304`.** If the `304` and the entry both have an `ETag` and the tags differ (ignoring a leading `W/`), the `304` is about something else: remove the entry and send the request again without the two conditions. Otherwise, for each field name in the `304` (leaving out the removed fields and `Content-Length`), the stored lines of that name are replaced by the new ones. A missing `Date` is replaced by the time the `304` arrived. The `304`'s `Age`, if any, is the new `age_value`, and the request and response times are the new ones. If the updated response may no longer be stored, it is served once and removed.

#### When the origin cannot be reached

If validating and the origin cannot be connected to, times out or closes before a response head:

- if the entry has `no-cache`, `must-revalidate`, `proxy-revalidate` or `s-maxage`: `504` (RFC 9111 [section 5.2.2.2](https://www.rfc-editor.org/rfc/rfc9111#section-5.2.2.2));
- otherwise, if the request had none of `no-cache`, `max-age` and `min-fresh`: **serve the stale entry**, with `Age` and `Cache-Status: larder; fwd=stale; detail=offline` ([section 4.2.4](https://www.rfc-editor.org/rfc/rfc9111#section-4.2.4));
- otherwise: the ordinary `502` or `504`.

#### Conditional requests from clients

When a response with status `200` is served **from the cache** (row 9, a `304` validation, or offline), the client's own conditions are checked against it (RFC 9110 [section 13](https://www.rfc-editor.org/rfc/rfc9110#section-13)):

1. If there is `If-None-Match`: it is met if it is `*`, or if any tag in the list equals the stored `ETag` ignoring a leading `W/` (**weak comparison**). `If-Modified-Since` is then ignored.
2. Otherwise, if there is one valid `If-Modified-Since` date: it is met if the stored `Last-Modified`, or `Date` if there is none, is earlier than or equal to it.

If a condition is met, the client gets `HTTP/1.1 304 Not Modified` with, from the stored response, `Cache-Control`, `Content-Location`, `Date`, `ETag`, `Expires` and `Vary` (and `Last-Modified` if there is no `ETag`), in their stored order; then `Via`, `Age` and `Cache-Status` as usual. It has no `Content-Length` and no body.

When a request is forwarded without an entry to validate, the client's conditions go to the origin unchanged, and a `304` is passed back and not stored.

#### Invalidation

A request with a method other than `GET`, `HEAD`, `OPTIONS` and `TRACE` may change things. When it gets a `2xx` or `3xx`, `larder` removes **every** entry for the target URI (RFC 9111 [section 4.4](https://www.rfc-editor.org/rfc/rfc9111#section-4.4)). It also removes those for `Location` and `Content-Location` if the value is an `http` URL with the same host and port, or starts with a single `/`. Other values are ignored.

#### Size

The size of an entry is its body length plus the lengths of its stored field names and values. When the total would exceed `max_size`, the **least recently used** entries (stored or served longest ago) are removed until the new one fits.

#### Cache-Status

`Cache-Status: larder; hit` or `larder; fwd=REASON`, where `larder` is `--name` (RFC 9211). Never both `hit` and `fwd`. The values used are:

| Value | Meaning |
|---|---|
| `hit` | served from the cache without asking the origin (a `304` made from the cache is a hit) |
| `fwd=bypass`, `fwd=method`, `fwd=request`, `fwd=uri-miss`, `fwd=vary-miss`, `fwd=stale` | forwarded, for the reason in the table above |
| `…; fwd-status=304` | the origin confirmed the stored response |
| `fwd=stale; detail=offline` | served stale because the origin could not be reached |

### States

| State | Event | Action | Next state |
|---|---|---|---|
| Accepted, at the connection limit | (at once) | Close without sending | Closed |
| Idle | a byte arrives | Start the request deadline | Head |
| Idle | `idle_timeout`, EOF or shutdown | Close without sending | Closed |
| Head | head complete and acceptable | Look in the cache | Forward or Respond |
| Head | a check fails | Send the error | Draining |
| Head | deadline passes / EOF | `408` / close without sending | Draining / Closed |
| Forward | `CONNECT`, connected | Send `200` | Tunnel |
| Forward | response head from the origin | Relay | Respond |
| Forward | gateway error | Send `502` or `504`, or serve stale | Draining or Respond |
| Respond | complete, connection persists | | Idle |
| Respond | complete and closing, or origin truncated | | Draining |
| Tunnel | either side ends, idle, or shutdown | Flush, close both | Closed |
| Draining | EOF, error or 2 seconds | Close | Closed |

### Timing

- A connection with no request in progress is closed after `idle_timeout`, silently.
- From the first byte, a request head must arrive within `timeout`, however it trickles in.
- Each connection attempt to an origin, and each read or write on either side, may take `timeout`. A response head from the origin must arrive within `timeout` of the request being sent.
- A tunnel is closed after `tunnel_timeout` of silence in both directions.
- Nothing is retried, except once after a mismatching `304`.

### Example sessions

`C:` is the client, `P:` the proxy talking to the origin, `O:` the origin, `S:` the proxy talking to the client. Invisible bytes are written out. All messages are text, so there are no hex dumps.

A miss, then a hit, on one client connection. `larder` listens on 3128 and an origin on 8000:

```text
(client connects)
C: GET http://127.0.0.1:8000/hello HTTP/1.1\r\n
C: Host: 127.0.0.1:8000\r\n
C: \r\n
(proxy connects to the origin)
P: GET /hello HTTP/1.1\r\n
P: Host: 127.0.0.1:8000\r\n
P: Via: 1.1 larder\r\n
P: Connection: close\r\n
P: \r\n
O: HTTP/1.1 200 OK\r\n
O: Date: Sat, 26 Dec 2026 09:00:00 GMT\r\n
O: Cache-Control: max-age=60\r\n
O: Content-Length: 6\r\n
O: \r\n
O: hello\n
S: HTTP/1.1 200 OK\r\n
S: Date: Sat, 26 Dec 2026 09:00:00 GMT\r\n
S: Cache-Control: max-age=60\r\n
S: Via: 1.1 larder\r\n
S: Cache-Status: larder; fwd=uri-miss\r\n
S: Content-Length: 6\r\n
S: \r\n
S: hello\n                                  (6 bytes; the connection stays open)

(5 seconds later)
C: GET http://127.0.0.1:8000/hello HTTP/1.1\r\n
C: Host: 127.0.0.1:8000\r\n
C: Connection: close\r\n
C: \r\n
S: HTTP/1.1 200 OK\r\n
S: Date: Sat, 26 Dec 2026 09:00:00 GMT\r\n
S: Cache-Control: max-age=60\r\n
S: Via: 1.1 larder\r\n
S: Age: 5\r\n
S: Cache-Status: larder; hit\r\n
S: Content-Length: 6\r\n
S: Connection: close\r\n
S: \r\n
S: hello\n
(proxy closes; the origin was not contacted)
```

Validation of a stale entry that had `ETag: "v1"`:

```text
P: GET /hello HTTP/1.1\r\n
P: Host: 127.0.0.1:8000\r\n
P: If-None-Match: "v1"\r\n
P: Via: 1.1 larder\r\n
P: Connection: close\r\n
P: \r\n
O: HTTP/1.1 304 Not Modified\r\n
O: ETag: "v1"\r\n
O: Cache-Control: max-age=60\r\n
O: \r\n
S: HTTP/1.1 200 OK\r\n
S: …stored fields, updated…\r\n
S: Via: 1.1 larder\r\n
S: Cache-Status: larder; fwd=stale; fwd-status=304\r\n
S: Content-Length: 6\r\n
S: \r\n
S: hello\n
```

A client revalidating its own copy of a fresh entry:

```text
C: GET http://127.0.0.1:8000/hello HTTP/1.1\r\nHost: h\r\nIf-None-Match: W/"v1"\r\n\r\n
S: HTTP/1.1 304 Not Modified\r\nDate: …\r\nCache-Control: max-age=60\r\nETag: "v1"\r\n
S: Via: 1.1 larder\r\nAge: 2\r\nCache-Status: larder; hit\r\n\r\n
```

A chunked response, and the same for an HTTP/1.0 client:

```text
O: HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n0\r\n\r\n
S: HTTP/1.1 200 OK\r\n…\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n0\r\n\r\n   (HTTP/1.1)
S: HTTP/1.1 200 OK\r\n…\r\nConnection: close\r\n\r\nhello                    (HTTP/1.0, then close)
```

A request body, forwarded with its length:

```text
C: POST http://127.0.0.1:8000/form HTTP/1.1\r\nHost: h\r\nTransfer-Encoding: chunked\r\nExpect: 100-continue\r\n\r\n
S: HTTP/1.1 100 Continue\r\n\r\n
C: 3\r\nabc\r\n2;x=1\r\nde\r\n0\r\n\r\n
P: POST /form HTTP/1.1\r\nHost: 127.0.0.1:8000\r\nContent-Length: 5\r\nVia: 1.1 larder\r\nConnection: close\r\n\r\nabcde
```

A tunnel:

```text
C: CONNECT 127.0.0.1:8443 HTTP/1.1\r\nHost: 127.0.0.1:8443\r\n\r\n
S: HTTP/1.1 200 Connection Established\r\n\r\n
C: any bytes\x00\xff
(the origin receives exactly those bytes, and answers in any way it likes)
```

### Error and edge-case examples

```text
C: GET /a HTTP/1.1\r\nHost: h\r\n\r\n                              400  (origin-form)
C: GET https://h/ HTTP/1.1\r\nHost: h\r\n\r\n                      501
C: GET http://u@h/ HTTP/1.1\r\nHost: h\r\n\r\n                     400
C: GET http://h/ HTTP/1.1\r\n\r\n                                  400  (no Host)
C: GET http://h/ HTTP/2.0\r\n\r\n                                  505
C: GET http://h/ HTTP/1.1\r\nHost : h\r\n\r\n                      400
C: TRACE http://h/ HTTP/1.1\r\nHost: h\r\n\r\n                     501
C: GET http://h/ HTTP/1.1\r\nHost: h\r\nVia: 1.1 larder\r\n\r\n    508
C: POST http://h/ HTTP/1.1\r\nHost: h\r\nContent-Length: 1\r\nContent-Length: 2\r\n\r\n   400
C: CONNECT h:25 HTTP/1.1\r\nHost: h:25\r\n\r\n                     403, then close
C: CONNECT h HTTP/1.1\r\nHost: h\r\n\r\n                           400, then close
```

**Oversized:** a head over 32768 bytes is `431`; a response head over 65536 bytes is `502`.

**Bad responses** (`502`): `HTTP/2.0 200 OK`, a status of `099` or `600`, `101`, both `Content-Length` and `Transfer-Encoding`, `Transfer-Encoding: gzip, chunked`, two different lengths, or EOF before the end of the head.

**Truncated response:** the origin says `Content-Length: 10`, sends `abc` and closes. The client receives the head and `abc`, then EOF. Nothing is stored.

**Split delivery.** This is one request:

```text
C: GET http://127.0.0.1:8000/a HT
   (pause)
C: TP/1.1\r\nHost: h\r\n\r
   (pause)
C: \n
```

**Pipelining.** Two requests in one write get two responses, in order.

**Out of state.** Once a `CONNECT` succeeds, nothing is read as HTTP again.

## Behavior

- **R1.** `--help` and `--version` work and exit with status 0.
- **R2.** Once listening, `larder` logs `listening on HOST:PORT` with the address it bound. A port it cannot bind is reported with the address, and the exit status is 1.
- **R3.** The request is checked as in [Handling a request](#handling-a-request); errors are written as in [Errors of the proxy's own](#errors-of-the-proxys-own).
- **R4.** The forwarded request is exactly as in [Forwarding the request](#forwarding-the-request).
- **R5.** The response is exactly as in [Sending the response](#sending-the-response).
- **R6.** Connection-specific fields are removed in both directions, and `Via` is added.
- **R7.** Chunked and close-delimited responses are relayed as described, as they arrive, and interim responses are passed on.
- **R8.** Client connections persist, pipeline and close as described.
- **R9.** Request bodies, `Expect: 100-continue` and `Max-Forwards` are handled as described.
- **R10.** Origin failures and invalid responses give `502` or `504`; an incomplete body closes the client connection.
- **R11.** `CONNECT` is handled as in [CONNECT tunnels](#connect-tunnels).
- **R12.** A `GET` response is stored when [allowed](#what-is-stored) and served again, to `GET` and `HEAD`, with `Age` and `Cache-Status`.
- **R13.** Nothing that [may not be stored](#what-is-stored) is reused.
- **R14.** Freshness and age follow [Freshness](#freshness) and [Age](#age).
- **R15.** Request directives are obeyed as in [Deciding how to answer](#deciding-how-to-answer).
- **R16.** Stale entries are validated and updated as in [Validation](#validation).
- **R17.** An unreachable origin is handled as in [When the origin cannot be reached](#when-the-origin-cannot-be-reached).
- **R18.** Client conditions are answered from the cache.
- **R19.** `Vary` selects entries.
- **R20.** Unsafe methods invalidate.
- **R21.** `max_object` and `max_size` are enforced, least recently used first.
- **R22.** A slow or idle client does not delay others; over `max_connections`, a new connection is closed without data.
- **R23.** Settings follow the precedence and validation in [Configuration](#configuration).
- **R24.** On Ctrl-C (SIGINT) `larder` stops accepting, closes idle connections and tunnels at once, lets requests already in progress finish, and exits with status 0.
- **R25.** Each response is logged at `info` as `ADDR "REQUEST-LINE" STATUS BYTES RESULT`: the client's `IP:PORT`; the request line without its line ending (`-` if none was read), with `"`, `\` and bytes outside visible ASCII and space written as `\x` and two lower-case hex digits; the status; the body bytes sent; and `RESULT`, which is the part of `Cache-Status` after the name (`hit`, `fwd=uri-miss`, …), `tunnel`, or `error`. A tunnel is logged when it ends, with status 200 and the bytes sent to the client. Errors on one connection never stop the server.

A line of the access log:

```text
127.0.0.1:52114 "GET http://127.0.0.1:8000/hello HTTP/1.1" 200 6 fwd=uri-miss
```

## Limits and timeouts

| Limit | Value |
|---|---|
| Request head | 32768 bytes |
| Response head, chunked trailer | 65536 bytes |
| Chunk size line | 4096 bytes |
| Chunked request body | 16 MiB |
| Stored body | `max_object`, default 1 MiB |
| Cache total | `max_size`, default 64 MiB |
| Client connections | `max_connections`, default 128 |
| Request head, connect, read, write | `timeout`, default 10 s |
| Idle client connection | `idle_timeout`, default 5 s |
| Idle tunnel | `tunnel_timeout`, default 300 s |
| Draining before close | 2 s |

Apart from a chunked request body and what it stores, `larder`'s memory use must not grow with the size of a message.

## Errors and exit codes

| Status | Meaning | Examples |
|---|---|---|
| 0 | Success | stopped on Ctrl-C |
| 1 | The system refused | cannot bind the address |
| 2 | Something is wrong with what you gave the program | unknown flag, value out of range, bad configuration |

Error messages go to standard error, say what was being attempted, and never include a Rust panic.

## Acceptance criteria

- `cargo run -p draugr-harness -- 34 --bin <path to larder>` passes every stage.
- `curl -x http://127.0.0.1:3128 http://…` works, and a second fetch of a cacheable page is a `hit`.
- `curl -x http://127.0.0.1:3128 --proxytunnel` reaches a server through `CONNECT`.
- Unit tests cover request and head parsing, `Cache-Control` parsing, freshness and age, the storing rules, the `Vary` match and eviction.
- Integration tests run the proxy and a fake origin on loopback ports chosen by the system.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
- No `unwrap`, `expect` or panic is reachable from input or I/O.
