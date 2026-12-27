# 15. HTTP static file server: specification

## Scope

You build `servr`, an HTTP/1.1 server that publishes the files of one directory. A browser or `curl` can fetch from it, over connections that stay open for many requests.

HTTP is defined by [RFC 9110](https://www.rfc-editor.org/rfc/rfc9110) (what messages mean) and [RFC 9112](https://www.rfc-editor.org/rfc/rfc9112) (how HTTP/1.1 puts them on a connection). Paths are percent-encoded as in [RFC 3986](https://www.rfc-editor.org/rfc/rfc3986).

**Implemented:** `GET` and `HEAD`; persistent connections and pipelining; reading and discarding request bodies, chunked ones included; `Expect: 100-continue`; content types by file extension; `Last-Modified` and `If-Modified-Since`; directory index files and the trailing-slash redirect; limits on sizes, times and connections.

**Left out:**

- **HTTPS.** TLS is not in `std`. You will meet it in tutorial 52.
- **Range requests.** `Range` is ignored and the whole file is sent, which RFC 9110 [section 14.2](https://www.rfc-editor.org/rfc/rfc9110#section-14.2) allows.
- **Entity tags** and the conditions that use them. `If-None-Match` only switches off `If-Modified-Since`, as RFC 9110 requires. `If-Match` and `If-Unmodified-Since`, which guard changes to a resource, are ignored: nothing here can be changed.
- **Compression**, content negotiation, `Cache-Control`, generated directory listings, virtual hosts (every `Host` gets the same files), uploads and `CONNECT`.
- **Trailer fields** of a request are checked for size and discarded.

The command line, the configuration, the limits, the wording of responses and the order of their fields are this tutorial's own rules. So are the places that are **stricter than the RFC requires**; each is marked *(our choice)*.

## Command line

```text
servr [--root <DIR>] [--host <HOST>] [--port <PORT>] [--index <NAME>]
      [--timeout <SECS>] [--idle-timeout <SECS>] [--max-requests <N>]
      [--max-connections <N>] [--max-body <BYTES>] [--config <FILE>]
servr --help | --version
```

| Flag | Meaning | Environment variable | Default | Allowed |
|---|---|---|---|---|
| `--root` | The directory to publish | `SERVR_ROOT` | none (required) | a readable directory |
| `--host` | Address to listen on | `SERVR_HOST` | `127.0.0.1` | IP address or host name |
| `--port` | Port to listen on | `SERVR_PORT` | `8080` | 0 to 65535; 0 lets the system choose |
| `--index` | File that stands for a directory | `SERVR_INDEX` | `index.html` | a file name: not empty, no `/`, not starting with `.` |
| `--timeout` | Seconds for a whole request to arrive, and for each write | `SERVR_TIMEOUT` | `10` | 1 to 3600 |
| `--idle-timeout` | Seconds a connection may wait for its next request | `SERVR_IDLE_TIMEOUT` | `5` | 1 to 3600 |
| `--max-requests` | Requests served on one connection | `SERVR_MAX_REQUESTS` | `100` | 1 to 1000000 |
| `--max-connections` | Connections served at once | `SERVR_MAX_CONNECTIONS` | `64` | 1 to 1024 |
| `--max-body` | Largest request body accepted | `SERVR_MAX_BODY` | `65536` | 0 to 1073741824 |
| `--config` | A TOML file | `SERVR_CONFIG` | none | a path |

`servr` writes nothing to standard output (except for `--help` and `--version`). Logs and errors go to standard error. `RUST_LOG` controls logging; without it, the level is `info`.

## Configuration

`--config` (or `SERVR_CONFIG`) names a TOML file. No file is read unless one is named. A named file that cannot be read is an error.

```toml
# servr.toml
[server]
root = "site"
host = "127.0.0.1"
port = 8080
index = "index.html"
timeout = 10
idle_timeout = 5
max_requests = 100
max_connections = 64
max_body = 65536

[types]
toml = "application/toml"
log = "text/plain; charset=utf-8"
```

Both tables and every key are optional. An unknown table or key in `[server]`, a value of the wrong type, or a value outside the allowed range is an error. A relative `root` is relative to the directory you run `servr` in.

For each setting, the first of these that is present wins: **flag, environment variable, configuration file, default**.

`[types]` adds to, or overrides, the [built-in content types](#content-types). A key is a file extension without its dot, compared without case. A value must be non-empty and hold only visible ASCII and spaces; anything else is an error, because the value goes into a response field as it is.

## Protocol

### Overview

There are two roles. The **server** listens on TCP; the standard port is 80, which needs administrator rights on most systems, so `servr` uses **8080**. The **client** connects and **speaks first**: it sends a **request**, and the server answers with one **response**. Then, unless one of them said otherwise, the connection **stays open** for the next request. Either side may close it between messages.

The client may send several requests without waiting (**pipelining**). The server answers them in the order they arrived.

### Message format

A request and a response have the same shape: a **start line**, zero or more **field lines** (headers), an **empty line**, and then perhaps **content** (the body).

```abnf
request       = request-line *( field-line CRLF ) CRLF [ content ]
request-line  = method SP request-target SP HTTP-version CRLF
HTTP-version  = "HTTP/" DIGIT "." DIGIT        ; "HTTP" is case-sensitive
request-target = 1*VCHAR                       ; see "The request target"

response      = status-line *( field-line CRLF ) CRLF [ content ]
status-line   = "HTTP/1.1" SP 3DIGIT SP reason CRLF

field-line    = field-name ":" OWS field-value OWS
field-name    = token
OWS           = *( SP / HTAB )                 ; optional white space
method        = token
token         = 1*tchar
tchar         = ALPHA / DIGIT / "!" / "#" / "$" / "%" / "&" / "'" / "*"
              / "+" / "-" / "." / "^" / "_" / "`" / "|" / "~"
```

- **Field names are case-insensitive.** So are the words `close`, `keep-alive`, `chunked` and `100-continue` inside field values. Method names are **case-sensitive**: `get` is not `GET`.
- A **field value** is what is left after removing the white space around it. It may be empty. It may hold bytes above `0x7F`, which need not be UTF-8.
- Some fields hold a comma-separated list. Several lines with the same name mean the same as one line with the values joined by commas (RFC 9110 [section 5.3](https://www.rfc-editor.org/rfc/rfc9110#section-5.3)).

`servr` always answers with version `HTTP/1.1`, whatever `1.x` the request used (RFC 9110 [section 6.2](https://www.rfc-editor.org/rfc/rfc9110#section-6.2)).

### Framing

#### The request head

The head is the request line and the field lines, ending with an empty line.

- A line ends at LF. A CR just before it belongs to the line ending, so a **bare LF is accepted** (RFC 9112 [section 2.2](https://www.rfc-editor.org/rfc/rfc9112#section-2.2)). A CR anywhere else makes the request invalid.
- **Empty lines before the request line are ignored** (same section). Some clients send a stray CRLF after a body.
- The **request line**, including its line ending, is at most **8192 bytes** (RFC 9112 [section 3](https://www.rfc-editor.org/rfc/rfc9112#section-3) asks for at least 8000).
- The **whole head**, ignored empty lines included, is at most **32768 bytes**, and holds at most **100 field lines** *(our choice)*.

A head may arrive in any number of reads, and one read may hold the end of one request and the start of the next.

#### The request body

A request has a body only if it says so with `Content-Length` or `Transfer-Encoding`, whatever its method (RFC 9112 [section 6.3](https://www.rfc-editor.org/rfc/rfc9112#section-6.3)). `servr` has no use for a body, but **it must read all of it, or close the connection** ([section 9.3](https://www.rfc-editor.org/rfc/rfc9112#section-9.3)). Otherwise the body would be taken for the next request.

Apply these rules in order. A request refused here is answered, and the connection is then closed.

1. `Transfer-Encoding` is present:
   - in an HTTP/1.0 request: `400`;
   - together with `Content-Length`: `400` *(our choice; the RFC allows it)*;
   - join all its lines and split at commas. If the last coding is not `chunked`: `400`. If there is any coding besides that one `chunked`: `501`;
   - otherwise the body is [chunked](#chunked-bodies).
2. `Content-Length` is present: take every value from every such line, split at commas, white space removed. All must be the same string of digits that fits in 64 bits, or the answer is `400`. A length over `max_body` is `413`. Otherwise the body is exactly that many bytes.
3. Neither: there is no body.

If the client closes before the body is complete, the server closes without answering.

#### Chunked bodies

The body comes in pieces, each with its own length (RFC 9112 [section 7.1](https://www.rfc-editor.org/rfc/rfc9112#section-7.1)).

```abnf
chunked-body  = *chunk last-chunk trailer CRLF
chunk         = size [ extension ] CRLF data CRLF   ; data is exactly size bytes
last-chunk    = 1*"0" [ extension ] CRLF
size          = 1*HEXDIG                            ; either case
extension     = OWS ";" *<any byte except CR and LF>
trailer       = *( field-line CRLF )
```

- Lines here end in **CRLF**. A bare LF is an error inside a chunked body.
- A size line, including CRLF, is at most 4096 bytes. The trailer is at most 32768 bytes *(our choice)*.
- A malformed size, a size that does not fit in 64 bits, or data not followed by CRLF is `400`.
- As soon as the data would add up to more than `max_body`: `413`.

#### The response body

Every response with a body says its length with `Content-Length`; `servr` never sends chunked responses. A response to `HEAD`, a `304` and a `100` have **no body**.

### Processing a request

Decide the answer by applying these steps **in order**. The first that fails decides.

| Step | Check | Failure | Connection after failure |
|---|---|---|---|
| 1 | Request line and head are within the size limits | `414` (line), `431` (head or field count) | closed |
| 2 | The request line matches the grammar, and the target holds no `#` or `\` *(our choice)* | `400` | closed |
| 3 | The major version is `1` | `505` | closed |
| 4 | Every field line is well formed | `400` | closed |
| 5 | [`Host`](#host) | `400` | closed |
| 6 | [Body framing](#the-request-body); read the body | `400`, `413`, `501` | closed |
| 7 | [Method](#methods) | `405`, `501` | **may stay open** |
| 8 | [Target](#the-request-target) | `400` | **may stay open** |
| 9 | [File](#from-path-to-file) | `301`, `403`, `404` | **may stay open** |
| 10 | [`If-Modified-Since`](#if-modified-since) | `304` (not an error) | **may stay open** |

The rule behind the last column: **when the server cannot be sure where the next request begins, it closes.** "May stay open" means [persistence](#persistent-connections) is decided as for a success.

In step 2, the line is split at single spaces into exactly three parts: a method that is a token, a target of visible ASCII (`0x21` to `0x7E`), and a version. Extra spaces, tabs or missing parts are `400`. A minor version above 1 (`HTTP/1.2`) is treated as `1.1`.

In step 4 (RFC 9112 [sections 5.1 and 5.2](https://www.rfc-editor.org/rfc/rfc9112#section-5.1)):

- a line without `:`, or whose name is not a token, is invalid. This covers **white space before the colon**;
- a line starting with SP or HTAB (the obsolete **line folding**, or white space before the first field) is invalid;
- a value holding NUL or a bare CR is invalid.

### Host

An HTTP/1.1 request must have **exactly one** `Host` line (RFC 9112 [section 3.2](https://www.rfc-editor.org/rfc/rfc9112#section-3.2)). None is `400`. In a request of any `1.x` version, two or more lines, or a value holding anything but visible ASCII, or holding `/`, `?`, `#` or `@`, is `400`. An empty value is allowed. HTTP/1.0 requests need no `Host` at all. `servr` does nothing else with it.

### Methods

| Method | Answer |
|---|---|
| `GET` | the file |
| `HEAD` | the same status and fields as `GET`, with **no body** |
| `POST`, `PUT`, `DELETE`, `CONNECT`, `OPTIONS`, `TRACE`, `PATCH` | `405`, with `Allow: GET, HEAD` |
| anything else | `501` |

### The request target

Two forms are accepted (RFC 9112 [section 3.2](https://www.rfc-editor.org/rfc/rfc9112#section-3.2)):

| Form | Example | Path | Query |
|---|---|---|---|
| origin-form | `/docs/a.txt?v=2` | `/docs/a.txt` | `v=2` |
| absolute-form | `http://example.org:8080/docs/a.txt?v=2` | `/docs/a.txt` | `v=2` |

In absolute-form the scheme is `http` in any case, the authority runs to the next `/` or `?`, and an empty path means `/`. A server must accept this form. Any other target (`*`, `example.org:443`, `docs/a.txt`) is `400`.

The query is ignored: it never changes which file is served.

### From path to file

1. **Split** the path at `/`.
2. **Percent-decode** each piece once: `%` followed by two hexadecimal digits (either case) stands for that byte. A `%` not followed by two hexadecimal digits is `400`.
3. A decoded piece is **refused with `400`** if it is `.` or `..`, holds `/` or a control character (bytes `0x00` to `0x1F` and `0x7F`), or is not valid UTF-8 *(our choice)*. These are step 8 failures, so the connection may stay open.
4. Empty pieces are dropped, so `//docs///a.txt` means `/docs/a.txt`. Remember whether the path **ended in `/`**.
5. Walk from the root. A piece that **starts with `.`** (hidden), does not exist, is a **symbolic link**, or is a pipe, socket or other special file is `404`. So is using a file as a directory. A name too long for the file system is `404`. (The root itself may be a link: you chose it.)
6. A file or directory that the system will not let you open is `403`.
7. If the result is a **file** and the path ended in `/`: `404`.
8. If the result is a **directory** and the path did not end in `/`: `301` to the same path with `/` added. See below.
9. If it is a directory and the path ended in `/`: serve the index file inside it, following steps 5 and 6. No index file, or an index that is not a regular file, is `404`.

The redirect's `Location` is the path **exactly as received** (still encoded; for absolute-form, its path part), with any run of `/` at its start reduced to **one**, then `/`, then `?` and the query if there was one. So `/docs?v=2` gives `Location: /docs/?v=2`.

Reducing the leading slashes matters: `Location: //docs/` would mean "the host named `docs`".

The root is read afresh for every request.

### Content types

The type comes from the file name's extension (after the last `.`), ignoring case. `[types]` in the configuration is looked up first.

| Extensions | `Content-Type` |
|---|---|
| `html`, `htm` | `text/html; charset=utf-8` |
| `css` | `text/css; charset=utf-8` |
| `js`, `mjs` | `text/javascript; charset=utf-8` |
| `txt` | `text/plain; charset=utf-8` |
| `md` | `text/markdown; charset=utf-8` |
| `json` | `application/json` |
| `xml` | `application/xml` |
| `pdf` | `application/pdf` |
| `wasm` | `application/wasm` |
| `svg` | `image/svg+xml` |
| `png` | `image/png` |
| `jpg`, `jpeg` | `image/jpeg` |
| `gif` | `image/gif` |
| `webp` | `image/webp` |
| `ico` | `image/vnd.microsoft.icon` |
| anything else, or none | `application/octet-stream` |

The type describes the file **sent**: for a directory, the index file.

### Responses

Field lines come in exactly this order. A line in brackets appears only when it applies.

| Response | Status line, then fields |
|---|---|
| `200` | `Date`, `Server: servr`, `Content-Type`, `Content-Length`, [`Last-Modified`], [`Connection`] |
| `304` | `Date`, `Server: servr`, [`Last-Modified`], [`Connection`] |
| `301` | `Date`, `Server: servr`, `Content-Type`, `Content-Length`, `Location`, [`Connection`] |
| `405` | `Date`, `Server: servr`, `Content-Type`, `Content-Length`, `Allow: GET, HEAD`, [`Connection`] |
| other errors | `Date`, `Server: servr`, `Content-Type`, `Content-Length`, [`Connection`] |
| `100` | none: the response is exactly `HTTP/1.1 100 Continue` CRLF CRLF |

The status codes and reason phrases:

| Status line | Meaning here |
|---|---|
| `HTTP/1.1 100 Continue` | send the body |
| `HTTP/1.1 200 OK` | here is the file |
| `HTTP/1.1 301 Moved Permanently` | a directory asked for without `/` |
| `HTTP/1.1 304 Not Modified` | your copy is current |
| `HTTP/1.1 400 Bad Request` | the request is malformed or unsafe |
| `HTTP/1.1 403 Forbidden` | the file may not be read |
| `HTTP/1.1 404 Not Found` | no such file |
| `HTTP/1.1 405 Method Not Allowed` | a known method, but not for these files |
| `HTTP/1.1 408 Request Timeout` | the request did not arrive in time |
| `HTTP/1.1 413 Content Too Large` | the request body is over `max_body` |
| `HTTP/1.1 414 URI Too Long` | the request line is over 8192 bytes |
| `HTTP/1.1 431 Request Header Fields Too Large` | the head is too large ([RFC 6585](https://www.rfc-editor.org/rfc/rfc6585#section-5)) |
| `HTTP/1.1 500 Internal Server Error` | the server could not read a file for any other reason |
| `HTTP/1.1 501 Not Implemented` | unknown method or transfer coding |
| `HTTP/1.1 505 HTTP Version Not Supported` | not HTTP/1.x |

**Error bodies.** Every response with status `301` or `400` and above has `Content-Type: text/plain; charset=utf-8` and a body of one line: the code, a space, the reason phrase and LF. For `404` that is `404 Not Found\n`, 14 bytes. In answer to `HEAD`, the fields are the same and the body is left out. If the request line was never understood, the method is unknown, and the body is sent.

**`Date`** is the time of the response, in the HTTP date format (RFC 9110 [section 5.6.7](https://www.rfc-editor.org/rfc/rfc9110#section-5.6.7)): `Sat, 26 Dec 2026 09:00:00 GMT`. Always English names, two-digit day, and `GMT`.

**`Last-Modified`** is the file's modification time in whole seconds, in the same format. If it is later than `Date`, send the value of `Date` instead (RFC 9110 [section 8.8.2.1](https://www.rfc-editor.org/rfc/rfc9110#section-8.8.2.1)). If the system gives no time, or one before 1970, leave the line out.

**`Content-Length`** is the file's size when it was opened. Exactly that many bytes are sent. If the file grows meanwhile, stop there; if it shrinks, close the connection, so the client can see the response is incomplete.

### If-Modified-Since

A client that already has a copy sends the date it got as `If-Modified-Since`. If the file's modification time (whole seconds) is **earlier than or equal to** that date, the answer is `304` with no body (RFC 9110 [section 13.1.3](https://www.rfc-editor.org/rfc/rfc9110#section-13.1.3)).

The field is **ignored** when:

- the request is not `GET` or `HEAD`, or would not have been a `200` anyway;
- the request has an `If-None-Match` field;
- there is more than one `If-Modified-Since` line, or the value is not an HTTP date;
- the file has no usable modification time.

A recipient must understand all three date formats of RFC 9110 section 5.6.7:

```text
Sun, 06 Nov 1994 08:49:37 GMT     ; the one to send
Sunday, 06-Nov-94 08:49:37 GMT    ; obsolete
Sun Nov  6 08:49:37 1994          ; obsolete
```

### Persistent connections

After a response, the connection is kept open or closed (RFC 9112 [section 9.3](https://www.rfc-editor.org/rfc/rfc9112#section-9.3)). The first rule that applies wins:

1. A [failure that closes](#processing-a-request), a `408`, or the server is shutting down: **close**.
2. The request's `Connection` field lists `close`: **close**.
3. This is request number `max_requests` on this connection: **close**.
4. The request is HTTP/1.1: **keep open**.
5. The request is HTTP/1.0 and `Connection` lists `keep-alive`: **keep open**.
6. Otherwise: **close**.

`Connection` is a comma-separated list: `Connection: keep-alive, Close` lists both, and `close` wins.

The response says what will happen:

- closing: `Connection: close`;
- keeping an HTTP/1.0 connection open: `Connection: keep-alive`;
- keeping an HTTP/1.1 connection open: no `Connection` line.

**Closing safely** (RFC 9112 [section 9.6](https://www.rfc-editor.org/rfc/rfc9112#section-9.6)). If a socket is closed while unread bytes are waiting in it, the system sends a reset, and the client may lose the response it has not read yet. So after a last response the server **shuts down only its sending side**, then reads and discards what arrives until the client closes, or for 2 seconds, and only then closes. Requests that arrive after the last one are never processed.

### Expect: 100-continue

A client may send `Expect: 100-continue` and wait before sending a large body (RFC 9110 [section 10.1.1](https://www.rfc-editor.org/rfc/rfc9110#section-10.1.1)). In an HTTP/1.1 request that has a body (chunked, or a length above 0) and passes the framing checks, the server sends `100 Continue` **before reading the body**, then the final response after it. A request refused at step 6 or earlier gets its error at once, and no `100`. The field is ignored in HTTP/1.0 requests and in requests without a body. Other `Expect` values are ignored.

### States

| State | Event | Action | Next state |
|---|---|---|---|
| Accepted, at the connection limit | (at once) | Close without sending | Closed |
| Idle | a byte arrives | Start the request deadline | Head |
| Idle | `idle_timeout` passes, EOF, or shutdown | Close without sending | Closed |
| Head | head complete and acceptable, body expected | Send `100` if asked for | Body |
| Head | head complete, no body | Respond | Idle or Draining |
| Head | step 1 to 6 fails | Send the error | Draining |
| Body | body complete | Respond | Idle or Draining |
| Body | bad or oversized chunk | Send `400` or `413` | Draining |
| Head, Body | request deadline passes | Send `408` | Draining |
| Head, Body | EOF | Close without sending | Closed |
| Draining | EOF, error, or 2 seconds | Close | Closed |

A response that cannot be written (the client has gone, or does not read for `timeout` seconds) ends the connection.

### Timing

- A connection that has sent **nothing** of its next request (the first one included) is closed after `idle_timeout` seconds, silently.
- From the first byte of a request, the whole head **and body** must arrive within `timeout` seconds, however steadily the bytes trickle in. Otherwise the answer is `408`. A pipelined request whose first bytes are already waiting is counted from when the server starts on it.
- Each write of a response times out after `timeout` seconds.

### Example session

`C:` is sent by the client, `S:` by the server. Invisible bytes are written out. The directory holds `hello.txt` with the 6 bytes `hello\n`, last modified at `Tue, 14 Nov 2023 22:13:20 GMT`.

```text
(client connects)
C: GET /hello.txt HTTP/1.1\r\n
C: Host: 127.0.0.1:8080\r\n
C: \r\n
S: HTTP/1.1 200 OK\r\n
S: Date: Sat, 26 Dec 2026 09:00:00 GMT\r\n
S: Server: servr\r\n
S: Content-Type: text/plain; charset=utf-8\r\n
S: Content-Length: 6\r\n
S: Last-Modified: Tue, 14 Nov 2023 22:13:20 GMT\r\n
S: \r\n
S: hello\n                                   (6 bytes; the connection stays open)

C: HEAD /nope HTTP/1.1\r\n
C: Host: 127.0.0.1:8080\r\n
C: Connection: close\r\n
C: \r\n
S: HTTP/1.1 404 Not Found\r\n
S: Date: Sat, 26 Dec 2026 09:00:01 GMT\r\n
S: Server: servr\r\n
S: Content-Type: text/plain; charset=utf-8\r\n
S: Content-Length: 14\r\n
S: Connection: close\r\n
S: \r\n                                      (no body: it was HEAD)
(server closes)
```

In the examples below, `Date` and `Server` are left out, and `…` stands for fields you have already seen.

### Request and response examples

**`301`**, a directory without its slash:

```text
C: GET /docs?v=2 HTTP/1.1\r\nHost: h\r\n\r\n
S: HTTP/1.1 301 Moved Permanently\r\n …
S: Content-Type: text/plain; charset=utf-8\r\n
S: Content-Length: 22\r\n
S: Location: /docs/?v=2\r\n
S: \r\n
S: 301 Moved Permanently\n
```

**`304`**:

```text
C: GET /hello.txt HTTP/1.1\r\nHost: h\r\nIf-Modified-Since: Tue, 14 Nov 2023 22:13:20 GMT\r\n\r\n
S: HTTP/1.1 304 Not Modified\r\n …
S: Last-Modified: Tue, 14 Nov 2023 22:13:20 GMT\r\n
S: \r\n                                      (nothing follows; the connection stays open)
```

**`405` and `501`**:

```text
C: DELETE /hello.txt HTTP/1.1\r\nHost: h\r\n\r\n
S: HTTP/1.1 405 Method Not Allowed\r\n …
S: Content-Length: 23\r\n
S: Allow: GET, HEAD\r\n
S: \r\n
S: 405 Method Not Allowed\n

C: BREW /pot HTTP/1.1\r\nHost: h\r\n\r\n
S: HTTP/1.1 501 Not Implemented\r\n …
S: \r\n
S: 501 Not Implemented\n
```

**A chunked request body and `100 Continue`**. The body is read, discarded and then the method is refused:

```text
C: POST /x HTTP/1.1\r\nHost: h\r\nTransfer-Encoding: chunked\r\nExpect: 100-continue\r\n\r\n
S: HTTP/1.1 100 Continue\r\n\r\n
C: 4\r\nWiki\r\n5;n=1\r\npedia\r\n0\r\nX-Sum: 1\r\n\r\n
S: HTTP/1.1 405 Method Not Allowed\r\n …
```

The body as bytes:

```text
00000000: 340d 0a57 696b 690d 0a35 3b6e 3d31 0d0a  4..Wiki..5;n=1..
00000010: 7065 6469 610d 0a30 0d0a 582d 5375 6d3a  pedia..0..X-Sum:
00000020: 2031 0d0a 0d0a                            1....
```

| Offset | Bytes | Meaning |
|---|---|---|
| `0x00` | `34 0d 0a` | size line: 4 |
| `0x03` | `57 69 6b 69` | data, `Wiki` |
| `0x07` | `0d 0a` | end of chunk |
| `0x09` | `35 3b 6e 3d 31 0d 0a` | size line: 5, with the extension `;n=1` |
| `0x10` | `70 65 64 69 61` | data, `pedia` |
| `0x15` | `0d 0a` | end of chunk |
| `0x17` | `30 0d 0a` | last chunk |
| `0x1a` | `58 2d 53 75 6d 3a 20 31 0d 0a` | trailer field `X-Sum: 1` |
| `0x24` | `0d 0a` | end of the body |

**HTTP/1.0** kept open:

```text
C: GET /hello.txt HTTP/1.0\r\nConnection: keep-alive\r\n\r\n
S: HTTP/1.1 200 OK\r\n …
S: Connection: keep-alive\r\n
S: \r\n
S: hello\n
```

### Error and edge-case examples

**Malformed** (`400`, then close):

```text
C: GET /\r\n\r\n                                   (no version)
C: GET  / HTTP/1.1\r\n…                            (two spaces)
C: GET / http/1.1\r\n…                             (lower-case protocol name)
C: GET / HTTP/1.1\r\n\r\n                           (no Host)
C: GET / HTTP/1.1\r\nHost : h\r\n\r\n                 (space before the colon)
C: GET / HTTP/1.1\r\nHost: h\r\nX: a\r\n b\r\n\r\n        (folded line)
C: GET / HTTP/1.1\r\nHost: h\r\nContent-Length: 1\r\nContent-Length: 2\r\n\r\n
C: GET / HTTP/1.1\r\nHost: h\r\nContent-Length: 0\r\nTransfer-Encoding: chunked\r\n\r\n
```

**Other refusals** (then close):

```text
C: GET / HTTP/2.0\r\n\r\n                                               505
C: GET / HTTP/1.1\r\nHost: h\r\nTransfer-Encoding: gzip, chunked\r\n\r\n      501
C: GET / HTTP/1.1\r\nHost: h\r\nContent-Length: 70000\r\n\r\n               413
C: GET /aaaa…  (8192 bytes and no LF)                                   414
C: (a head over 32768 bytes, or a 101st field line)                     431
```

**Climbing out** (`400`, connection may stay open):

```text
C: GET /../secret HTTP/1.1\r\n…
C: GET /%2e%2e/secret HTTP/1.1\r\n…
C: GET /docs%2f..%2fsecret HTTP/1.1\r\n…
```

`/.env` and `/docs/.git/config` are `404`. `/%252e%252e` is decoded **once**, to the name `%2e%2e`, which is `404`.

**Truncated.** The client closes in the middle of a head or a body: nothing is sent. The client goes silent there: `408` after `timeout` seconds.

**Split delivery.** This is one request:

```text
C: GET /hel
   (pause)
C: lo.txt HTTP/1.1\r
   (pause)
C: \nHost: h\r\n\r
   (pause)
C: \n
```

**Pipelining.** Two requests in one write get two responses, in order:

```text
C: GET /hello.txt HTTP/1.1\r\nHost: h\r\n\r\nGET /nope HTTP/1.1\r\nHost: h\r\n\r\n
S: HTTP/1.1 200 OK\r\n …\r\n\r\nhello\nHTTP/1.1 404 Not Found\r\n …\r\n\r\n404 Not Found\n
```

**The server is full:** the client reads EOF with no bytes.

## Behavior

### Starting and stopping

- **R1.** `--help` and `--version` work and exit with status 0.
- **R2.** Once listening, `servr` logs `listening on HOST:PORT` with the address it bound.
- **R3.** A missing root, or one that is not a readable directory, is reported with its path before listening.
- **R4.** Settings follow the precedence and validation in [Configuration](#configuration).
- **R5.** On Ctrl-C (SIGINT), the server stops accepting, closes idle connections at once, lets a request that has started arriving be answered with `Connection: close`, and exits with status 0.

### Messages

- **R6.** The request head is framed as in [The request head](#the-request-head), however it is split.
- **R7.** Responses are as in [Responses](#responses), fields in order.
- **R8.** A malformed request line or field line is `400`.
- **R9.** A major version other than 1 is `505`.
- **R10.** `Host` is checked as in [Host](#host).
- **R11.** Methods are handled as in [Methods](#methods). `HEAD` never gets a body.
- **R12.** Origin-form and absolute-form targets are accepted; others are `400`.

### Files

- **R13.** A file is sent byte for byte with its `Content-Type`, `Content-Length` and `Last-Modified`, in pieces, so memory use does not grow with its size.
- **R14.** Content types follow [Content types](#content-types), `[types]` included.
- **R15.** Paths are percent-decoded and checked as in [From path to file](#from-path-to-file). No request can read anything outside the root.
- **R16.** Hidden names, symbolic links and special files are not served.
- **R17.** A directory is redirected or served through its index as described.
- **R18.** `If-Modified-Since` is handled as in [If-Modified-Since](#if-modified-since).

### Connections

- **R19.** Connections persist or close as in [Persistent connections](#persistent-connections).
- **R20.** Pipelined requests are answered in order, and no bytes are lost between requests.
- **R21.** `max_requests` is enforced.
- **R22.** Request bodies are framed, read and discarded as in [The request body](#the-request-body).
- **R23.** `Expect: 100-continue` is handled as described.
- **R24.** After a failure that closes, the response reaches the client even if it is still sending.
- **R25.** The size limits give `414`, `431` and `413`.
- **R26.** Idle connections are closed, and slow requests get `408`, as in [Timing](#timing).
- **R27.** A slow or idle connection does not delay others.
- **R28.** While `max_connections` connections are open, a new one is closed without data. A finished connection frees its place.
- **R29.** An error on one connection is logged and does not stop the server.
- **R30.** Every response except `100` is logged at `info` as `ADDR "REQUEST-LINE" STATUS BYTES`: the client's address, the request line without its line ending (`-` if none was read), the status code and the number of body bytes sent. In the request line, `"`, `\` and every byte outside visible ASCII and space are written as `\x` and two lower-case hex digits (`"` becomes `\x22`). `ADDR` is the client's `IP:PORT`.

A line of the access log looks like this:

```text
127.0.0.1:52114 "GET /hello.txt HTTP/1.1" 200 6
```

## Limits and timeouts

| Limit | Value |
|---|---|
| Request line | 8192 bytes |
| Request head | 32768 bytes, 100 field lines |
| Chunk size line | 4096 bytes |
| Request trailer | 32768 bytes |
| Request body | `max_body`, default 64 KiB |
| Requests per connection | `max_requests`, default 100 |
| Open connections | `max_connections`, default 64 |
| Idle connection | `idle_timeout`, default 5 s |
| Whole request; each write | `timeout`, default 10 s |
| Draining before close | 2 s |

## Errors and exit codes

| Status | Meaning | Examples |
|---|---|---|
| 0 | Success | the server stopped on Ctrl-C |
| 1 | The system refused | cannot bind the address |
| 2 | Something is wrong with what you gave the program | unknown flag, value out of range, bad configuration, bad root |

Error messages go to standard error, say what was being attempted, and never include a Rust panic.

## Acceptance criteria

- `cargo run -p draugr-harness -- 15 --bin <path to servr>` passes every stage.
- `curl` and a web browser can load a small site with a stylesheet and images.
- `curl -v` fetching two URLs in one command reuses the connection.
- Unit tests cover request parsing, the framing rules, the chunked decoder (fed one byte at a time), path checking and content types.
- Integration tests start the server on a loopback port chosen by the system.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
- No `unwrap`, `expect` or panic is reachable from input or I/O.
