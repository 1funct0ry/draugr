# 51. Load balancer and reverse proxy: specification

## Scope

You build `turnstile`, a **reverse proxy** for HTTP/1.1 that shares requests among several servers, on the [tokio](https://tokio.rs) runtime. Clients talk to it as if it were the web server. Behind it are your real servers, here called **backends**. `turnstile` picks one for each request, passes the request on, and passes the answer back. It watches the health of the backends, keeps connections to them open for reuse, and reports what it is doing.

In the words of RFC 9110 [section 3.7](https://www.rfc-editor.org/rfc/rfc9110#section-3.7) it is a **gateway**: to the client it is the server, and to the backend it is a client.

The rules come from:

| Document | What it defines |
|---|---|
| [RFC 9110](https://www.rfc-editor.org/rfc/rfc9110) | What HTTP messages mean; gateways, connection fields, `Via`, retries, status codes |
| [RFC 9112](https://www.rfc-editor.org/rfc/rfc9112) | How HTTP/1.1 puts messages on a connection |
| [RFC 6585](https://www.rfc-editor.org/rfc/rfc6585) | Status `431` |
| [Prometheus text format](https://prometheus.io/docs/instrumenting/exposition_formats/) | The format of the metrics page (version 0.0.4) |

**Implemented:** requests with any method but `CONNECT` and `TRACE`; request and response bodies of any size, passed on as they arrive; persistent client connections; round-robin and least-connections balancing with weights; failover when a backend cannot be reached; a pool of backend connections with safe retry; active health checks; a metrics and status listener; graceful shutdown; a configuration file.

**Left out:**

- **HTTPS**, on either side. Tutorial 52 builds a TLS terminating proxy.
- **HTTP/2 and HTTP/3.** Both sides speak HTTP/1.
- **Upgrades and tunnels.** `Upgrade` is removed, so WebSockets do not work, and `CONNECT` is refused.
- **Trailer fields** (read and discarded), content caching (tutorial 34), and request routing by host or path: every request may go to any backend.
- **The `Forwarded` field** of [RFC 7239](https://www.rfc-editor.org/rfc/rfc7239). `turnstile` writes the older, far more common `X-Forwarded-*` fields, which no RFC defines.
- **Passive health checks** (marking a backend down because real requests to it fail).

The command line, the configuration, the limits, the wording of errors, the order of fields, the health rules and the metric names are this tutorial's own. So are the places that are **stricter or simpler than the RFC requires**; each is marked *(our choice)*.

> Run `turnstile`, its backends and any load tool on your own machine, or on machines you are allowed to test.

## Command line

```text
turnstile serve --backend <HOST:PORT[=WEIGHT]>... [--host <HOST>] [--port <PORT>]
                [--admin-host <HOST>] [--admin-port <PORT>] [--policy <POLICY>]
                [--name <NAME>] [--max-connections <N>] [--timeout <SECS>]
                [--connect-timeout <SECS>] [--idle-timeout <SECS>]
                [--pool-size <N>] [--pool-idle-timeout <SECS>]
                [--health-path <PATH>] [--health-interval <MS>]
                [--health-timeout <MS>] [--health-fall <N>] [--health-rise <N>]
                [--shutdown-timeout <SECS>] [--config <FILE>]
turnstile status [--admin-host <HOST>] [--admin-port <PORT>] [--timeout <SECS>]
                 [--config <FILE>]
turnstile --help | --version
```

| Command | Effect |
|---|---|
| `serve` | Run the proxy until Ctrl-C |
| `status` | Ask a running `turnstile` for its backend table and print it |

### Flags

| Flag | Meaning | Environment variable | Default | Allowed |
|---|---|---|---|---|
| `--backend` | A backend; repeat for more. `=WEIGHT` gives it a larger share | `TURNSTILE_BACKENDS` (comma-separated) | none | at least one; see below |
| `--host` | Address the proxy listens on | `TURNSTILE_HOST` | `127.0.0.1` | IP address or host name |
| `--port` | Port the proxy listens on | `TURNSTILE_PORT` | `8080` | 0 to 65535; 0 lets the system choose |
| `--admin-host` | Address of the admin listener | `TURNSTILE_ADMIN_HOST` | `127.0.0.1` | IP address or host name |
| `--admin-port` | Port of the admin listener | `TURNSTILE_ADMIN_PORT` | `9901` | `serve`: 0 to 65535; `status`: 1 to 65535 |
| `--policy` | How a backend is chosen | `TURNSTILE_POLICY` | `round-robin` | `round-robin`, `least-connections` |
| `--name` | The proxy's name in `Via` | `TURNSTILE_NAME` | `turnstile` | a token that starts with a letter, 1 to 64 bytes |
| `--max-connections` | Client connections served at once | `TURNSTILE_MAX_CONNECTIONS` | `512` | 1 to 10000 |
| `--timeout` | Seconds for a head to arrive, and for each read or write | `TURNSTILE_TIMEOUT` | `30` | 1 to 3600 |
| `--connect-timeout` | Seconds to connect to a backend | `TURNSTILE_CONNECT_TIMEOUT` | `5` | 1 to 3600 |
| `--idle-timeout` | Seconds a client connection may wait for its next request | `TURNSTILE_IDLE_TIMEOUT` | `60` | 1 to 3600 |
| `--pool-size` | Idle connections kept for each backend; `0` turns reuse off | `TURNSTILE_POOL_SIZE` | `8` | 0 to 1024 |
| `--pool-idle-timeout` | Seconds an idle backend connection is kept | `TURNSTILE_POOL_IDLE_TIMEOUT` | `30` | 1 to 3600 |
| `--health-path` | Path to probe; without it there are no health checks | `TURNSTILE_HEALTH_PATH` | none | starts with `/`, visible ASCII, at most 1024 bytes |
| `--health-interval` | Milliseconds between probes of one backend | `TURNSTILE_HEALTH_INTERVAL` | `5000` | 10 to 3600000 |
| `--health-timeout` | Milliseconds for one probe | `TURNSTILE_HEALTH_TIMEOUT` | `2000` | 10 to 3600000 |
| `--health-fall` | Failed probes in a row that take a backend down | `TURNSTILE_HEALTH_FALL` | `3` | 1 to 100 |
| `--health-rise` | Good probes in a row that bring it back | `TURNSTILE_HEALTH_RISE` | `2` | 1 to 100 |
| `--shutdown-timeout` | Seconds requests in progress get to finish on Ctrl-C | `TURNSTILE_SHUTDOWN_TIMEOUT` | `10` | 0 to 3600 |
| `--config` | A TOML file | `TURNSTILE_CONFIG` | none | a path |

A **backend** is written `HOST:PORT` or `HOST:PORT=WEIGHT`. `HOST` is a name, an IPv4 address, or an IPv6 address in brackets; `PORT` is 1 to 65535; `WEIGHT` is 1 to 100, default 1. Listing the same `HOST:PORT` twice is an error, and at most 64 backends are allowed. In logs, metrics and the status page a backend is named by its `HOST:PORT` exactly as written, without the weight.

`serve` writes nothing to standard output. Logs and errors go to standard error. `RUST_LOG` controls logging; without it, the level is `info` for `serve` and `warn` for `status`.

## Configuration

`--config` (or `TURNSTILE_CONFIG`) names a TOML file. No file is read unless one is named. A named file that cannot be read is an error.

```toml
# turnstile.toml
[server]
host = "127.0.0.1"
port = 8080
admin_host = "127.0.0.1"
admin_port = 9901
policy = "round-robin"
name = "turnstile"
max_connections = 512
timeout = 30
connect_timeout = 5
idle_timeout = 60
pool_size = 8
pool_idle_timeout = 30
shutdown_timeout = 10

[health]
path = "/healthz"
interval = 5000
timeout = 2000
fall = 3
rise = 2

[[backend]]
address = "127.0.0.1:9001"
weight = 2

[[backend]]
address = "127.0.0.1:9002"
```

`status` uses only `admin_host`, `admin_port` and `timeout` from `[server]`. All tables and keys are optional, except `address` in a `[[backend]]`. An unknown table or key, a value of the wrong type, or a value outside the allowed range is an error.

For each setting, the first of these that is present wins: **flag, environment variable, configuration file, default**. The list of backends is taken whole from one source; lists are not merged.

## Protocol

### Overview

There are three roles:

- the **client**, which sends requests;
- the **gateway**, `turnstile`;
- the **backends**, ordinary HTTP servers.

Everything runs over TCP. HTTP's standard port is 80; `8080` is the customary unprivileged one. The client **connects and speaks first**, with a request. The gateway picks a backend, sends the request there on a connection of its own (new, or taken from the pool), and passes the response back. Both connections may then carry more messages, one exchange at a time.

```text
client ──request──▶ turnstile ──request──▶ backend
client ◀─response── turnstile ◀─response── backend
```

The gateway also **starts** exchanges with each backend on its own: the [health probes](#health-checks). A second listener, the [admin listener](#the-admin-listener), answers questions about the gateway itself.

### Message format

A request and a response have the same shape: a **start line**, zero or more **field lines** (header fields), an **empty line**, and then perhaps **content** (the body).

```abnf
request        = request-line *( field-line CRLF ) CRLF [ content ]
request-line   = method SP request-target SP HTTP-version CRLF
response       = status-line *( field-line CRLF ) CRLF [ content ]
status-line    = HTTP-version SP 3DIGIT SP [ reason ] CRLF
HTTP-version   = "HTTP/" DIGIT "." DIGIT
field-line     = field-name ":" OWS field-value OWS
field-name     = token
OWS            = *( SP / HTAB )
method         = token
token          = 1*tchar
tchar          = ALPHA / DIGIT / "!" / "#" / "$" / "%" / "&" / "'" / "*"
               / "+" / "-" / "." / "^" / "_" / "`" / "|" / "~"

; the request-target forms turnstile accepts
origin-form    = "/" *VCHAR                                 ; path and query
asterisk-form  = "*"                                        ; OPTIONS only
absolute-form  = "http://" authority [ "/" *VCHAR / "?" *VCHAR ]
authority      = host [ ":" [ 1*DIGIT ] ]                   ; no "@"
```

- **Field names are case-insensitive**, and so are the words `close`, `chunked` and `100-continue`. Method names are case-sensitive.
- A field value is what is left after removing the white space around it. It may hold bytes above `0x7F`, which need not be UTF-8.
- Several lines with one name mean the same as one line with the values joined by commas (RFC 9110 [section 5.3](https://www.rfc-editor.org/rfc/rfc9110#section-5.3)). `Set-Cookie` is the exception, so never join lines that you forward.

A client of a reverse proxy normally writes only the path (`GET /a HTTP/1.1`) and names the site in `Host`. A server must also accept the whole URL (RFC 9112 [section 3.2.2](https://www.rfc-editor.org/rfc/rfc9112#section-3.2.2)).

### Framing

#### Heads

- A head ends with an empty line. A line ends at LF; a CR just before it belongs to the line ending, so a **bare LF is accepted** (RFC 9112 [section 2.2](https://www.rfc-editor.org/rfc/rfc9112#section-2.2)). A CR anywhere else makes the message invalid. NUL in a field value does too.
- A field line with no `:`, with a name that is not a token (so white space before the colon), or starting with SP or HTAB (obsolete line folding) makes the message invalid.
- Empty lines before a request line are ignored.
- A request line is at most **8192 bytes** without its line ending. A request head is at most **16384 bytes**, a response head at most **65536 bytes**, both counted from the start line to the empty line inclusive *(our choice)*. Each `1xx` head is counted on its own.

A head may arrive in any number of reads, and one read may hold the end of one message and the start of the next.

#### Request bodies

In this order (RFC 9112 [section 6.3](https://www.rfc-editor.org/rfc/rfc9112#section-6.3)):

1. `Transfer-Encoding` is present:
   - in an HTTP/1.0 request, or together with `Content-Length`: `400` *(our choice for the second: the RFC allows it)*;
   - if the value is not exactly `chunked`: `501`;
   - otherwise the body is [chunked](#chunked-bodies).
2. `Content-Length` is present: take every value from every such line, split at commas. All must be the same string of digits that fits in 64 bits, or the answer is `400`. The body is exactly that many bytes.
3. Neither: there is no body.

#### Response bodies

In this order:

1. The request was `HEAD`, or the status is `1xx`, `204` or `304`: **no body**, whatever the fields say.
2. `Transfer-Encoding` is present: if the response is HTTP/1.1, the value is exactly `chunked` and there is no `Content-Length`, the body is chunked. Otherwise the response is **invalid** *(our choice)*.
3. `Content-Length` is present: as for requests. Bad or conflicting values make the response invalid.
4. Otherwise the body is everything **until the backend closes** the connection.

A body that ends early (cases 2 and 3), or a bad chunk, makes the response **incomplete**. By then the client has been sent part of it, so `turnstile` closes the client connection without finishing the message. The client can tell, because the length is not reached or the last chunk never comes.

#### Chunked bodies

```abnf
chunked-body  = *chunk last-chunk trailer CRLF
chunk         = size [ extension ] CRLF data CRLF   ; data is exactly size bytes
last-chunk    = 1*"0" [ extension ] CRLF
size          = 1*HEXDIG
extension     = OWS ";" *<any byte except CR and LF>
trailer       = *( field-line CRLF )
```

Lines here end in **CRLF**. A size line is at most 4096 bytes and the trailer at most 16384. A size that is malformed or does not fit in 64 bits, or data not followed by CRLF, is an error.

`turnstile` **decodes** chunked bodies and writes chunked framing of its own. How it cuts a body into chunks is up to you. Extensions and trailers are dropped.

### Handling a request

Apply these steps in order. The first that fails decides the [error](#errors-of-the-gateways-own).

| Step | Check | Failure |
|---|---|---|
| 1 | The head arrives within `timeout` of its first byte | `408` |
| 2 | The request line is at most 8192 bytes | `414` |
| 3 | The head is at most 16384 bytes | `431` |
| 4 | The request line is a method token, one space, a target of visible ASCII, one space, `HTTP/`digit`.`digit | `400` |
| 5 | The major version is `1` | `505` |
| 6 | Every field line is well formed | `400` |
| 7 | An HTTP/1.1 request has exactly one `Host` line, any request at most one, and its value is empty or visible ASCII without `,` or `@` | `400` |
| 8 | [Body framing](#request-bodies) | `400`, `501` |
| 9 | The method is not `CONNECT` or `TRACE` *(our choice)* | `501` |
| 10 | The target is origin-form, or absolute-form with the scheme `http` and a non-empty host and no `@`, or `*` with `OPTIONS` | `501` for `https://`, otherwise `400` |
| 11 | No `Via` entry names this gateway | `508` |

Step 11 stops a gateway that is configured, by mistake, as its own backend (RFC 9110 [section 7.6](https://www.rfc-editor.org/rfc/rfc9110#section-7.6)). A `Via` entry is `protocol SP name`, entries are separated by commas, and the check compares the second word with `--name`, ignoring case. `508 Loop Detected` comes from [RFC 5842](https://www.rfc-editor.org/rfc/rfc5842#section-7.2) *(our choice of status)*.

**`Max-Forwards`** (only for `OPTIONS`, RFC 9110 [section 7.6.2](https://www.rfc-editor.org/rfc/rfc9110#section-7.6.2)). If its value is `0`, do not forward: answer `HTTP/1.1 200 OK` yourself with `Date`, `Content-Length: 0` and, if closing, `Connection: close`. This is not an error, so the connection stays open. If it is a larger number, forward it decreased by one, in its place. Anything else is forwarded unchanged.

### Forwarding the request

`turnstile` sends the backend:

1. `METHOD TARGET HTTP/1.1`. For origin-form and `*`, the target is **exactly as written**. For absolute-form it is the path and query as written; an empty path becomes `/`, or `*` for `OPTIONS` with no query.
2. `Host:` with, for absolute-form, the authority from the target (RFC 9112 section 3.2.2 says the received `Host` must be ignored). Otherwise the client's `Host` value unchanged. A HTTP/1.0 request without `Host` gets the backend's `HOST:PORT`.
3. The client's other field lines, in order, **except** the removed ones below.
4. `X-Forwarded-For: ` the client's IP address, without brackets or port.
5. `X-Forwarded-Host: ` the value that the client's `Host` (or absolute-form authority) had; left out if there was none.
6. `X-Forwarded-Proto: http`
7. The body framing: `Content-Length: N` if the client sent `Content-Length` (also when `N` is 0), or `Transfer-Encoding: chunked` if the body is chunked, or nothing.
8. `Via: 1.1 turnstile`, naming the version of the client's request (`1.0` or `1.1`) and `--name`. It comes after any `Via` lines the client sent, which are kept.
9. `Connection: close`, only if `pool_size` is 0.
10. An empty line, then the body.

**Removed fields** (RFC 9110 [section 7.6.1](https://www.rfc-editor.org/rfc/rfc9110#section-7.6.1)): the first group belongs to one connection, not to the message.

- `Connection`, and **every field it names**;
- `Proxy-Connection`, `Keep-Alive`, `TE`, `Transfer-Encoding`, `Upgrade`, `Trailer`, `Proxy-Authorization`;
- `Host`, `Content-Length` and `Expect`, which the gateway writes or handles itself;
- `Forwarded`, `X-Real-IP` and every field whose name starts with `X-Forwarded-`. A client can write anything into these, and backends trust them, so the gateway replaces what the client said with what it saw *(our choice)*.

**Bodies** of any size are passed on as they arrive.

**`Expect: 100-continue`.** If an HTTP/1.1 request with a body carries it, `turnstile` answers `HTTP/1.1 100 Continue` CRLF CRLF to the client, once it has a backend connection and before reading the body, and removes the field. To the client the gateway **is** the server, so the answer is its own to give.

For example, this request from a client at `127.0.0.1`:

```text
C: POST /a?x=1 HTTP/1.1\r\n
C: Host: shop.example\r\n
C: Connection: X-Hop\r\n
C: X-Hop: 1\r\n
C: X-Forwarded-For: 10.0.0.1\r\n
C: Content-Length: 2\r\n
C: \r\n
C: hi
```

reaches the backend as:

```text
G: POST /a?x=1 HTTP/1.1\r\n
G: Host: shop.example\r\n
G: X-Forwarded-For: 127.0.0.1\r\n
G: X-Forwarded-Host: shop.example\r\n
G: X-Forwarded-Proto: http\r\n
G: Content-Length: 2\r\n
G: Via: 1.1 turnstile\r\n
G: \r\n
G: hi
```

### Sending the response

The client gets, in this order:

1. `HTTP/1.1 NNN reason`, with the backend's status and reason.
2. The backend's field lines, in order, **except** `Connection` and every field it names, `Proxy-Connection`, `Keep-Alive`, `TE`, `Transfer-Encoding`, `Upgrade`, `Trailer`, `Proxy-Authenticate`, `Proxy-Authentication-Info` and `Content-Length`.
3. `Date: …`, only if the backend sent no `Date` (RFC 9110 [section 6.6.1](https://www.rfc-editor.org/rfc/rfc9110#section-6.6.1)).
4. `Via: 1.1 turnstile`, naming the version of the backend's response.
5. The framing:
   - `204`: nothing. `HEAD` or `304`: `Content-Length` with the backend's value if it had one, otherwise nothing;
   - a length is known: `Content-Length: N`;
   - no length known, HTTP/1.1 client: `Transfer-Encoding: chunked`;
   - no length known, HTTP/1.0 client: nothing, and the body ends when the connection closes.
6. `Connection: close`, if the connection will close after this response.

A response body is passed on **as it arrives**, without waiting for the end.

**Interim responses.** Each `1xx` from the backend is passed to an HTTP/1.1 client at once, as its status line and its end-to-end fields, with no additions. HTTP/1.0 clients get none. `101 Switching Protocols` is an invalid response, because the gateway never asks to switch.

**Client connections** (RFC 9112 [section 9.3](https://www.rfc-editor.org/rfc/rfc9112#section-9.3)). The connection stays open after a response unless one of these holds:

- the request is HTTP/1.0;
- its `Connection` field lists `close`;
- the response body has no length and ends by closing;
- the response was an [error of the gateway's own](#errors-of-the-gateways-own);
- the gateway is shutting down.

A connection that sends nothing of a next request for `idle_timeout` is closed silently. Pipelined requests are answered one at a time, in order.

### Choosing a backend

Only backends that are **up** can be chosen. Without health checks every backend is always up. A backend is **in flight** for a request from the moment it is chosen until its response has been relayed or the attempt is over.

- **`round-robin`** walks the list in which each backend appears `weight` times in a row, in the order configured, and starts over at the end. Backends `A` with weight 2 and `B` with weight 1 give `A A B A A B …`. A backend that is down is skipped.
- **`least-connections`** chooses the backend with the smallest number of requests in flight divided by its weight. Ties go to the one configured first.

**Failover.** If connecting to the chosen backend fails or takes longer than `connect_timeout`, **nothing has been sent**, so any request, whatever its method, may go to another one. `turnstile` tries the other backends that are up, each at most once, following the policy. If all fail, the answer is `502`, or `504` if the last attempt timed out.

If no backend is up, the answer is `503` with `Retry-After`.

### The connection pool

After a response has been read **to its end**, the backend connection is kept for the next request to that backend, unless:

- the response is HTTP/1.0, or its `Connection` field lists `close`;
- its body ended by closing;
- the request body was not wholly sent;
- the backend sent bytes after the response (RFC 9112 [section 9.2](https://www.rfc-editor.org/rfc/rfc9112#section-9.2));
- there are already `pool_size` idle connections to that backend.

An idle connection is dropped when the backend closes it, after `pool_idle_timeout`, or when the backend goes down. A request prefers an idle connection to a new one.

**The stale connection.** A backend may close an idle connection just as the gateway writes to it. If a **reused** connection fails or closes **before any byte of a response**, and the method is idempotent (`GET`, `HEAD`, `OPTIONS`, `PUT`, `DELETE`) and the request has **no body** (no framing field, or `Content-Length: 0`), `turnstile` sends it once more, on a new connection to the same backend. A request with any other method is **never** sent twice (RFC 9110 [section 9.2.2](https://www.rfc-editor.org/rfc/rfc9110#section-9.2.2)), and the answer is `502`. A request with a body is not resent either, because the body is not kept *(our choice)*.

### Health checks

With `--health-path`, `turnstile` probes every backend at start and then every `health_interval` milliseconds. Each probe opens a **new** connection, sends the following, and closes the connection:

```text
G: GET /healthz HTTP/1.1\r\n
G: Host: 127.0.0.1:9001\r\n
G: User-Agent: turnstile-health\r\n
G: Connection: close\r\n
G: \r\n
```

`Host` is the backend's `HOST:PORT`. The probe is **good** if a response head with a status from 200 to 399 arrives within `health_timeout`, counted from the start of the connection. Anything else (refused, timeout, another status, an invalid head) is a failure. The body is not read.

Every backend starts **up**. `health_fall` failures in a row take it down; `health_rise` good probes in a row bring it back. Each change is logged at `info`, exactly as:

```text
backend 127.0.0.1:9001 down
backend 127.0.0.1:9001 up
```

The probes of one backend never wait for those of another, and never overlap each other. Going down does not cut off requests already in progress.

### Errors of the gateway's own

```text
HTTP/1.1 502 Bad Gateway\r\n
Date: Sat, 26 Dec 2026 09:00:00 GMT\r\n
Content-Type: text/plain; charset=utf-8\r\n
Content-Length: 16\r\n
Connection: close\r\n
\r\n
502 Bad Gateway\n
```

The body is the code, a space, the reason and LF; it is left out in answer to `HEAD`, though `Content-Length` stays. There is no `Via`. `turnstile` **always closes** after such an error *(our choice)*. It first shuts down its sending side and then reads and discards what arrives, until EOF or for 2 seconds, so that the error is not lost to a reset (RFC 9112 [section 9.6](https://www.rfc-editor.org/rfc/rfc9112#section-9.6)).

A `503` also carries `Retry-After: N`, after `Date`. `N` is `health_interval` in seconds, rounded up, when no backend is up, and `1` when the gateway is full.

| Status line | When |
|---|---|
| `HTTP/1.1 400 Bad Request` | a malformed request, target or chunked body |
| `HTTP/1.1 408 Request Timeout` | the head, or the next part of a body, did not arrive in time |
| `HTTP/1.1 414 URI Too Long` | a request line over 8192 bytes |
| `HTTP/1.1 431 Request Header Fields Too Large` | a request head over 16384 bytes |
| `HTTP/1.1 501 Not Implemented` | `CONNECT`, `TRACE`, an `https` URL, an unsupported transfer coding |
| `HTTP/1.1 502 Bad Gateway` | cannot resolve or connect to any backend; the backend closed early; an invalid or oversized response head |
| `HTTP/1.1 503 Service Unavailable` | no backend is up; `max_connections` is reached |
| `HTTP/1.1 504 Gateway Timeout` | the backend did not connect or answer in time |
| `HTTP/1.1 505 HTTP Version Not Supported` | not HTTP/1.x |
| `HTTP/1.1 508 Loop Detected` | the request has already been through this gateway |

If the failure comes after the response head has been sent to the client, no error can be sent: the connection is closed.

### The admin listener

The admin listener speaks the same HTTP, one request per connection: every response has `Connection: close`, `Date`, `Content-Type` and `Content-Length`. Request heads are limited as for clients, and `timeout` applies. Only `GET` and `HEAD` are accepted.

| Request | Response |
|---|---|
| `/healthz` | `200` with body `ok` LF if at least one backend is up, else `503` with `no backend is up` LF |
| `/status` | `200`, `text/plain; charset=utf-8`, the [status table](#status-table) |
| `/metrics` | `200`, `text/plain; version=0.0.4; charset=utf-8`, the [metrics](#metrics) |
| any other path | `404` with body `404 Not Found` LF |
| another method | `405` with `Allow: GET, HEAD` and body `405 Method Not Allowed` LF |

A request head that is invalid gets `400`. The query part of the path is ignored.

```text
C: GET /healthz HTTP/1.1\r\nHost: localhost\r\n\r\n
S: HTTP/1.1 200 OK\r\nDate: …\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: 3\r\nConnection: close\r\n\r\nok\n
```

#### Status table

One line per backend, in configured order, ending in LF:

```text
ADDRESS SP state SP "in_flight=" N SP "requests=" N LF
```

`state` is `up` or `down`, and `requests` is the number of responses relayed from this backend.

```text
127.0.0.1:9001 up in_flight=0 requests=12
127.0.0.1:9002 down in_flight=0 requests=3
```

`turnstile status` sends `GET /status HTTP/1.1` with `Host` and `Connection: close`, and writes the body to standard output, unchanged. A status other than `200`, or a connection that fails, is exit status 1.

#### Metrics

The Prometheus text format is one sample per line, `name{label="value",...} number`, ending in LF, with `# HELP name text` and `# TYPE name type` comment lines before the first sample of each name. All samples of one name are together. In a label value, `\`, `"` and LF are written `\\`, `\"` and `\n`. A **counter** only goes up; a **gauge** goes up and down; a **histogram** is the series `name_bucket{le="X"}` (how many observations were at most `X`, so each bucket includes the ones before), `name_sum` and `name_count`, where the `le="+Inf"` bucket equals the count.

| Name | Type | Labels | Meaning |
|---|---|---|---|
| `turnstile_responses_total` | counter | `class` | Final responses sent to clients, the gateway's own included. `class` is `2xx`, `3xx`, `4xx` or `5xx` |
| `turnstile_backend_requests_total` | counter | `backend` | Final responses relayed from this backend |
| `turnstile_backend_up` | gauge | `backend` | `1` or `0` |
| `turnstile_backend_in_flight` | gauge | `backend` | Requests in progress |
| `turnstile_backend_connections_total` | counter | `backend` | Connections opened for requests (not probes) |
| `turnstile_retries_total` | counter | none | Times a request was tried again: each failover and each resend |
| `turnstile_client_connections` | gauge | none | Open client connections on the proxy listener |
| `turnstile_request_duration_seconds` | histogram | none | From a complete request head to the end of the response, for relayed responses. Buckets `0.005`, `0.05`, `0.5`, `5`, `+Inf` |

Every sample with a `backend` label is present from the start, at 0 or 1. All four `class` samples are present from the start.

```text
# HELP turnstile_backend_up Whether the backend is up.
# TYPE turnstile_backend_up gauge
turnstile_backend_up{backend="127.0.0.1:9001"} 1
turnstile_backend_up{backend="127.0.0.1:9002"} 0
```

### States

A client connection:

| State | Event | Action | Next |
|---|---|---|---|
| Idle | first byte of a request | Start the head deadline | Head |
| Idle | `idle_timeout`, EOF or shutdown | Close without sending | Closed |
| Head | head complete and acceptable | Choose a backend | Connecting |
| Head | a check fails | Send the error | Draining |
| Head | deadline passes / EOF | `408` / close without sending | Draining / Closed |
| Connecting | a connection, new or pooled | Send the request | Exchange |
| Connecting | connect fails, another backend left | Choose again | Connecting |
| Connecting | no backend left | `502`, `503` or `504` | Draining |
| Exchange | response head | Relay | Respond |
| Exchange | stale pooled connection, resend allowed | New connection | Connecting |
| Exchange | backend error or timeout | `502` or `504` | Draining |
| Respond | complete, connection persists | Pool the backend connection | Idle |
| Respond | complete and closing, or backend truncated | | Draining |
| Draining | EOF, error or 2 seconds | Close | Closed |

While a request body is being sent, the backend may answer before the body ends (for example with `413`). `turnstile` must relay such an answer *(at the latest when sending the body fails or finishes)*, then close both connections.

### Timing

- A connection with no request in progress is closed after `idle_timeout`, silently.
- From the first byte, a request head must arrive within `timeout`, however it trickles in.
- A connection attempt may take `connect_timeout`. Each read or write on either side may take `timeout`. A response head from a backend must arrive within `timeout` of the request being sent.
- No request is retried except by [failover](#choosing-a-backend) and the [stale connection](#the-connection-pool) rule.

### Example sessions

`C:` is the client, `G:` the gateway talking to a backend, `B:` the backend, `S:` the gateway talking to the client. Invisible bytes are written out. All messages are text, so there are no hex dumps.

Two requests on one client connection, with backends `127.0.0.1:9001` and `127.0.0.1:9002`:

```text
(client connects)
C: GET /hello HTTP/1.1\r\n
C: Host: shop.example\r\n
C: \r\n
(gateway connects to 9001)
G: GET /hello HTTP/1.1\r\n
G: Host: shop.example\r\n
G: X-Forwarded-For: 127.0.0.1\r\n
G: X-Forwarded-Host: shop.example\r\n
G: X-Forwarded-Proto: http\r\n
G: Via: 1.1 turnstile\r\n
G: \r\n
B: HTTP/1.1 200 OK\r\n
B: Date: Sat, 26 Dec 2026 09:00:00 GMT\r\n
B: Content-Length: 6\r\n
B: \r\n
B: hello\n
S: HTTP/1.1 200 OK\r\n
S: Date: Sat, 26 Dec 2026 09:00:00 GMT\r\n
S: Via: 1.1 turnstile\r\n
S: Content-Length: 6\r\n
S: \r\n
S: hello\n
(the connection to 9001 goes into the pool)

C: GET /hello HTTP/1.1\r\n
C: Host: shop.example\r\n
C: Connection: close\r\n
C: \r\n
(round-robin: gateway connects to 9002, sends the same request as above)
B: HTTP/1.1 200 OK\r\nDate: …\r\nContent-Length: 6\r\n\r\nhello\n
S: HTTP/1.1 200 OK\r\nDate: …\r\nVia: 1.1 turnstile\r\nContent-Length: 6\r\nConnection: close\r\n\r\nhello\n
(gateway closes the client connection)
```

A chunked request with `Expect`, and a chunked response:

```text
C: POST /form HTTP/1.1\r\nHost: h\r\nTransfer-Encoding: chunked\r\nExpect: 100-continue\r\n\r\n
S: HTTP/1.1 100 Continue\r\n\r\n
C: 3\r\nabc\r\n0\r\n\r\n
G: POST /form HTTP/1.1\r\nHost: h\r\nX-Forwarded-For: 127.0.0.1\r\nX-Forwarded-Host: h\r\nX-Forwarded-Proto: http\r\nTransfer-Encoding: chunked\r\nVia: 1.1 turnstile\r\n\r\n3\r\nabc\r\n0\r\n\r\n
B: HTTP/1.1 201 Created\r\nDate: …\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nok\r\n0\r\n\r\n
S: HTTP/1.1 201 Created\r\nDate: …\r\nVia: 1.1 turnstile\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nok\r\n0\r\n\r\n
```

The same response to an HTTP/1.0 client is unchunked and ends by closing:

```text
S: HTTP/1.1 201 Created\r\nDate: …\r\nVia: 1.1 turnstile\r\nConnection: close\r\n\r\nok
```

### Error and edge-case examples

```text
C: GET /a HTTP/1.1\r\n\r\n                                       400  (no Host)
C: GET  /a HTTP/1.1\r\nHost: h\r\n\r\n                           400  (two spaces)
C: GET a HTTP/1.1\r\nHost: h\r\n\r\n                             400
C: GET https://h/ HTTP/1.1\r\nHost: h\r\n\r\n                    501
C: CONNECT h:443 HTTP/1.1\r\nHost: h:443\r\n\r\n                 501
C: TRACE / HTTP/1.1\r\nHost: h\r\n\r\n                           501
C: GET / HTTP/2.0\r\n\r\n                                        505
C: GET / HTTP/1.1\r\nHost : h\r\n\r\n                            400
C: GET / HTTP/1.1\r\nHost: h\r\nVia: 1.1 turnstile\r\n\r\n       508
C: POST / HTTP/1.1\r\nHost: h\r\nContent-Length: 1\r\nContent-Length: 2\r\n\r\n   400
C: POST / HTTP/1.1\r\nHost: h\r\nContent-Length: 1\r\nTransfer-Encoding: chunked\r\n\r\n   400
C: POST / HTTP/1.1\r\nHost: h\r\nTransfer-Encoding: gzip\r\n\r\n                  501
```

**Oversized:** a request line over 8192 bytes is `414`; otherwise a head over 16384 bytes is `431`; a response head over 65536 bytes is `502`.

**Bad responses** (`502`): `HTTP/2.0 200 OK`, a status of `099` or `600`, `101`, both `Content-Length` and `Transfer-Encoding`, `Transfer-Encoding: gzip, chunked`, two different lengths, or EOF before the end of the head.

**Truncated response:** the backend says `Content-Length: 10`, sends `abc` and closes. The client receives the head and `abc`, then EOF.

**Split delivery.** This is one request:

```text
C: GET /a HT
   (pause)
C: TP/1.1\r\nHost: h\r\n\r
   (pause)
C: \n
```

**Pipelining.** Two requests in one write get two responses, in order.

**Out of state.** Bytes that arrive on a pooled backend connection while no request is waiting make it unusable; they are never taken as the next response.

## Behavior

- **R1.** `--help` and `--version` work and exit with status 0.
- **R2.** Once listening, `serve` logs `listening on HOST:PORT (proxy)` and `listening on HOST:PORT (admin)` with the addresses it actually bound. A port that cannot be bound is reported with the address, and the exit status is 1. `serve` without a backend is a usage error.
- **R3.** The request is checked as in [Handling a request](#handling-a-request); errors are written as in [Errors of the gateway's own](#errors-of-the-gateways-own).
- **R4.** The request is forwarded to a backend as in [Forwarding the request](#forwarding-the-request).
- **R5.** The response is relayed as in [Sending the response](#sending-the-response).
- **R6.** Connection-specific and forwarding fields are removed or replaced, `Via` loops are refused, and `Max-Forwards` is obeyed.
- **R7.** Chunked and close-delimited responses, `HEAD`, `204`, `304` and interim responses are handled as described.
- **R8.** Client connections persist, pipeline and close as described.
- **R9.** Request bodies and `Expect: 100-continue` are handled as described, as they arrive.
- **R10.** Backends are chosen as in [Choosing a backend](#choosing-a-backend).
- **R11.** A backend that fails gives failover, `502` or `504`; an incomplete body closes the client connection.
- **R12.** Backend connections are [pooled](#the-connection-pool) and reused.
- **R13.** A stale pooled connection is handled as described; no unsafe request is sent twice.
- **R14.** [Health checks](#health-checks) probe the backends and change their state.
- **R15.** Backends that are down receive no requests; if all are down the answer is `503` with `Retry-After`.
- **R16.** The [admin listener](#the-admin-listener) answers `/healthz`, `/status` and `/metrics`.
- **R17.** `turnstile status` prints the status table.
- **R18.** A slow or idle client does not delay others. Over `max_connections`, a new connection gets `503` and is closed, and a finished connection frees its place.
- **R19.** On Ctrl-C (SIGINT), `serve` stops accepting, closes idle client connections at once, lets requests in progress finish for up to `shutdown_timeout`, then closes what is left and exits with status 0.
- **R20.** Settings follow the precedence and validation in [Configuration](#configuration).
- **R21.** Each response is logged at `info` as `ADDR "REQUEST-LINE" STATUS BYTES BACKEND`: the client's `IP:PORT`; the request line without its line ending (`-` if none was read), with `"`, `\` and bytes outside visible ASCII and space written as `\x` and two lower-case hex digits; the status; the body bytes sent, without chunk framing; and the backend's `HOST:PORT`, or `-` for the gateway's own responses. Errors on one connection never stop the server.

A line of the access log:

```text
127.0.0.1:52114 "GET /hello HTTP/1.1" 200 6 127.0.0.1:9001
```

## Limits and timeouts

| Limit | Value |
|---|---|
| Request line | 8192 bytes |
| Request head, chunked trailer | 16384 bytes |
| Response head | 65536 bytes |
| Chunk size line | 4096 bytes |
| Backends | 64 |
| Client connections | `max_connections`, default 512 |
| Idle connections per backend | `pool_size`, default 8 |
| Request head, read, write, response head | `timeout`, default 30 s |
| Connecting to a backend | `connect_timeout`, default 5 s |
| Idle client connection | `idle_timeout`, default 60 s |
| Idle backend connection | `pool_idle_timeout`, default 30 s |
| One health probe | `health_timeout`, default 2 s |
| Requests in progress at shutdown | `shutdown_timeout`, default 10 s |
| Draining before close | 2 s |

## Errors and exit codes

| Status | Meaning | Examples |
|---|---|---|
| 0 | Success | Ctrl-C, `status` printed the table |
| 1 | Something went wrong with the network | cannot bind, `status` cannot connect or gets another answer |
| 2 | Something is wrong with what you gave the program | unknown flag, no backend, bad value, bad configuration |

Error messages go to standard error, say what was being attempted, and never include a Rust panic.

## Acceptance criteria

- `cargo run -p draugr-harness -- 51 --bin <path to turnstile>` passes every stage.
- `curl` through `turnstile` to two HTTP servers of your own alternates between them, and keeps working when you stop one.
- A file of 100 MiB passes through unchanged while memory use stays small.
- `GET /metrics` is accepted by `promtool check metrics`, if you have it.
- Unit tests cover head parsing (fed one byte at a time), body framing, the chunk decoder, both policies, and the health state rules. At least one timeout test runs on tokio's paused clock.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
- No `unwrap`, `expect` or panic is reachable from input or I/O.
