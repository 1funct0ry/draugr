# 14. HTTP client: specification

## Scope

You build `httpr`, a command line HTTP/1.1 client in the spirit of `curl`. It sends one request, follows redirects when asked, and writes the response to standard output or a file.

HTTP is defined by [RFC 9110](https://www.rfc-editor.org/rfc/rfc9110) (what messages mean) and [RFC 9112](https://www.rfc-editor.org/rfc/rfc9112) (how HTTP/1.1 puts them on a connection). URLs are defined by [RFC 3986](https://www.rfc-editor.org/rfc/rfc3986).

**Implemented:** `http` URLs; any method; request header fields and bodies; reading responses framed by `Content-Length`, by chunked transfer coding or by the end of the connection; interim (`1xx`) responses; redirects `301`, `302`, `303`, `307` and `308`; time and size limits.

**Left out:**

- **`https`.** TLS is not in `std`. An `https` URL is refused. You will meet TLS in tutorial 52.
- **Persistent connections.** Every request uses a new connection and says `Connection: close` (RFC 9112 [section 9.3](https://www.rfc-editor.org/rfc/rfc9112#section-9.3) asks exactly this of a client that does not reuse connections).
- **Compression** and other transfer codings. `httpr` asks for none, and refuses a `Transfer-Encoding` other than `chunked`. A body with a `Content-Encoding` is written as received.
- **Proxies**, `CONNECT`, cookies storage, authentication flags, `Expect: 100-continue`, protocol upgrades, caching, and URLs with a user name (`http://user@host/`).

The command line, the output, the configuration, the limits and the exit statuses are this tutorial's own rules. So are the places below that are **stricter or more lenient than the RFC requires**; each is marked *(our choice)*.

## Command line

```text
httpr <URL> [-X|--request <METHOD>] [-H|--header <LINE>]... [-d|--data <DATA>]
            [-I|--head] [-i|--include] [-o|--output <FILE>] [-f|--fail]
            [-L|--location] [--max-redirs <N>] [-A|--user-agent <TEXT>]
            [--connect-timeout <SECS>] [--timeout <SECS>] [--max-size <BYTES>]
            [-v|--verbose] [--config <FILE>]
httpr --help | --version
```

| Flag | Meaning | Environment variable | Default | Allowed |
|---|---|---|---|---|
| `-X`, `--request` | The method | none | `GET`, `POST` with `-d`, `HEAD` with `-I` | a [token](#message-format), not `CONNECT` |
| `-H`, `--header` | Add, replace or remove a request field; may be repeated | none | none | see [Request fields](#request-fields) |
| `-d`, `--data` | The request body: the argument's bytes, `@FILE` for a file, `@-` for standard input | none | no body | up to 16 MiB |
| `-I`, `--head` | Ask with `HEAD` and print the response head | none | off | not with `-d` or `-X` |
| `-i`, `--include` | Print the response head before the body | none | off | |
| `-o`, `--output` | Write to this file; `-` means standard output | none | standard output | a path |
| `-f`, `--fail` | Status 400 or higher is a failure with no output | none | off | |
| `-L`, `--location` | Follow redirects | none | off | |
| `--max-redirs` | Most redirects followed | `HTTPR_MAX_REDIRS` | `10` | 0 to 100 |
| `-A`, `--user-agent` | Value of `User-Agent` | `HTTPR_USER_AGENT` | `httpr` | visible ASCII and spaces; empty removes the field |
| `--connect-timeout` | Seconds for each connection attempt | `HTTPR_CONNECT_TIMEOUT` | `10` | 1 to 3600 |
| `--timeout` | Seconds for the whole operation | `HTTPR_TIMEOUT` | `30` | 1 to 3600 |
| `--max-size` | Most body bytes accepted | `HTTPR_MAX_SIZE` | `1073741824` | 1 to 1099511627776 |
| `-v`, `--verbose` | Show request and response heads on standard error | none | off | |
| `--config` | A TOML file | `HTTPR_CONFIG` | none | a path |

Standard output carries only the response. Messages and logs go to standard error. `RUST_LOG` controls logging; without it, the level is `warn`.

### URLs

```abnf
url       = [ scheme "://" ] host [ ":" [ port ] ] [ path ] [ "?" query ] [ "#" fragment ]
scheme    = "http"                          ; any case
host      = "[" IPv6address "]" / name      ; name: 1 or more, none of / ? # : @ [ ]
port      = 1*DIGIT                         ; 1 to 65535
path      = "/" *<any character except "?" and "#">
query     = *<any character except "#">
```

- Every character of a URL must be visible ASCII (`0x21` to `0x7E`). Spaces and other characters must be percent-encoded by the user; `httpr` does not encode or decode anything.
- A missing scheme means `http`. Any other scheme, `https` included, is refused.
- `@` before the first `/`, `?` or `#` is a user name, which is refused (RFC 9110 [section 4.2.4](https://www.rfc-editor.org/rfc/rfc9110#section-4.2.4)).
- A missing or empty port means **80**.
- The **request target** is the path and query exactly as written. An empty path becomes `/`. The fragment is never sent.

## Configuration

`--config` (or `HTTPR_CONFIG`) names a TOML file. No file is read unless one is named. A named file that cannot be read is an error.

```toml
# httpr.toml
[client]
follow = false
max_redirs = 10
user_agent = "httpr"
connect_timeout = 10
timeout = 30
max_size = 1073741824
headers = ["Accept: application/json"]
```

The table and every key are optional. An unknown table or key, a value of the wrong type, or a value outside the allowed range is an error.

For each setting, the first of these that is present wins: **flag, environment variable, configuration file, default**. `-L` and `follow = true` both turn redirects on.

`headers` are request fields written like `-H` values. They come before the `-H` fields, and an `-H` field replaces every configured field of the same name.

## Protocol

### Overview

There are two roles. The **server** listens on TCP, on port **80** for `http` (test servers in this tutorial use unprivileged ports). The **client** connects and **speaks first**: it sends one **request**. The server answers with one **response**, possibly after some **interim** responses. With `Connection: close`, the server then closes the connection, and so does the client.

`httpr` plays the client only. You will write the server in tutorial 15.

### Message format

A request and a response have the same shape: a **start line**, zero or more **field lines** (header fields), an **empty line**, and then perhaps **content** (the body).

```abnf
request       = request-line *( field-line CRLF ) CRLF [ content ]
request-line  = method SP request-target SP "HTTP/1.1" CRLF

response      = status-line *( field-line CRLF ) CRLF [ content ]
status-line   = "HTTP/" DIGIT "." DIGIT SP 3DIGIT [ SP [ reason ] ] CRLF

field-line    = field-name ":" OWS field-value OWS
field-name    = token
OWS           = *( SP / HTAB )                  ; optional white space
token         = 1*tchar
tchar         = ALPHA / DIGIT / "!" / "#" / "$" / "%" / "&" / "'" / "*"
              / "+" / "-" / "." / "^" / "_" / "`" / "|" / "~"
```

- **Field names are case-insensitive.** `content-length` and `Content-Length` are the same field.
- A **field value** is what is left after removing the white space around it. It may be empty. In a response it may hold bytes above `0x7F`, which are not necessarily UTF-8.
- A field may appear on several lines. For fields whose value is a comma-separated list, the lines mean the same as one line with the values joined by commas (RFC 9110 [section 5.3](https://www.rfc-editor.org/rfc/rfc9110#section-5.3)).
- The **reason phrase** (`OK`, `Not Found`) is for people. Never decide anything from it.

The **status code** is what a program reads. Its first digit is the class:

| Class | Meaning | Examples |
|---|---|---|
| `1xx` | Interim: the real answer is still coming | `100`, `103` |
| `2xx` | Success | `200`, `204` |
| `3xx` | Look elsewhere | `301`, `302`, `304` |
| `4xx` | Your request was wrong | `404`, `403` |
| `5xx` | The server failed | `500`, `503` |

The full list is in RFC 9110 [section 15](https://www.rfc-editor.org/rfc/rfc9110#section-15).

### Framing

A TCP connection is a stream of bytes. HTTP finds the parts like this.

#### The head

The head is the status line and the field lines, ending with an empty line.

- A line ends at LF. A CR before it belongs to the line ending. RFC 9112 [section 2.2](https://www.rfc-editor.org/rfc/rfc9112#section-2.2) allows a recipient to accept a bare LF; `httpr` does.
- A CR anywhere else in a line is replaced with SP.
- The head, from the first byte of the status line to the end of the empty line, is at most **65536 bytes** *(our choice)*.
- **Folded lines.** A field line that starts with SP or HTAB continues the field line before it (`obs-fold`, obsolete). Replace the white space at the end of the previous line, the line ending and the white space at the start of this one with **one SP** ([section 5.2](https://www.rfc-editor.org/rfc/rfc9112#section-5.2)). A continuation with no field before it is an error.

A head is **invalid**, and the response is refused, when:

- the status line does not match the grammar, the major version is not `1`, or the status code starts with `0` (white space other than one SP between its parts is invalid, *our choice*);
- a field line has no colon, its name is not a token (so white space before the colon is invalid), or it holds a NUL byte.

`HTTP/1.1 200` with nothing after the code is accepted *(our choice)*.

#### The body length

How long the body is depends on the request and the head, checked **in this order** (RFC 9112 [section 6.3](https://www.rfc-editor.org/rfc/rfc9112#section-6.3)):

1. The request method was `HEAD`, or the status is `1xx`, `204` or `304`: **there is no body**, whatever the fields say.
2. There is a `Transfer-Encoding` field:
   - together with `Content-Length`, the response is **refused** *(our choice; the RFC says it ought to be treated as an error)*;
   - in an `HTTP/1.0` response it is **refused** (the RFC calls such framing faulty);
   - if the value, ignoring case, is exactly `chunked`, the body is [chunked](#chunked-bodies);
   - anything else is **refused** *(our choice: we support no other coding)*.
3. There is a `Content-Length` field: take every value, from every such line, split at commas, with white space removed. All must be the same string of digits, and it must fit in 64 bits; otherwise the response is **refused**. The body is exactly that many bytes.
4. Otherwise the body is everything **until the server closes** the connection.

In cases 2 and 3 the response is complete as soon as the last byte of the body (or of the trailer) has arrived. The client does not wait for the server to close, and it ignores anything that follows.

A response whose body ends early is **incomplete**, which is an error (RFC 9112 [section 8](https://www.rfc-editor.org/rfc/rfc9112#section-8)). In case 4 the client cannot tell a short body from a whole one, unless the connection is reset. That is the weakness the other two cases fix.

#### Chunked bodies

A server that does not know the length in advance sends the body in pieces, each with its own length (RFC 9112 [section 7.1](https://www.rfc-editor.org/rfc/rfc9112#section-7.1)).

```abnf
chunked-body  = *chunk last-chunk trailer CRLF
chunk         = size [ extension ] CRLF data CRLF   ; data is exactly size bytes
last-chunk    = 1*"0" [ extension ] CRLF
size          = 1*HEXDIG                            ; either case
extension     = OWS ";" *<any byte except CR and LF>
trailer       = *( field-line CRLF )
```

- Lines in a chunked body end in **CRLF**. A bare LF is an error here. (The leniency of the head does not reach into the body.)
- **Extensions** mean nothing to `httpr` and are skipped.
- A size line, including CRLF, is at most 4096 bytes *(our choice)*.
- A size that does not fit in 64 bits is an error. So is a size line with no digits, or with something other than an extension after them.
- The **trailer** holds field lines like those of the head. `httpr` checks and discards them. The trailer is at most 65536 bytes.
- The data is bytes, not text. It may contain CRLF, `0`, or anything else.

As bytes, the body `Wiki` + `pedia in\r\n\r\nchunks.`:

```text
00000000: 340d 0a57 696b 690d 0a31 333b 6e3d 310d  4..Wiki..13;n=1.
00000010: 0a70 6564 6961 2069 6e0d 0a0d 0a63 6875  .pedia in....chu
00000020: 6e6b 732e 0d0a 300d 0a58 2d53 756d 3a20  nks...0..X-Sum: 
00000030: 370d 0a0d 0a                             7....
```

| Offset | Bytes | Meaning |
|---|---|---|
| `0x00` | `34 0d 0a` | size line: 4 |
| `0x03` | `57 69 6b 69` | 4 bytes of data, `Wiki` |
| `0x07` | `0d 0a` | end of chunk |
| `0x09` | `31 33 3b 6e 3d 31 0d 0a` | size line: `0x13` = 19, with the extension `;n=1` |
| `0x11` | `70 65 … 73 2e` | 19 bytes of data, including `0d 0a 0d 0a` |
| `0x24` | `0d 0a` | end of chunk |
| `0x26` | `30 0d 0a` | last chunk |
| `0x29` | `58 2d 53 75 6d 3a 20 37 0d 0a` | trailer field `X-Sum: 7` |
| `0x33` | `0d 0a` | end of the body |

### Request fields

The request is these lines in this order, each ending in CRLF, then an empty line, then the body:

1. `METHOD target HTTP/1.1`
2. `Host: HOST` for port 80, otherwise `Host: HOST:PORT`. `HOST` is written as in the URL, brackets included (RFC 9112 [section 3.2](https://www.rfc-editor.org/rfc/rfc9112#section-3.2))
3. `User-Agent: httpr`
4. `Accept: */*`
5. `Accept-Encoding: identity`
6. `Connection: close`
7. the configured and `-H` fields, in order, as `Name: value`
8. `Content-Type: application/x-www-form-urlencoded`, if there is a `-d` body
9. `Content-Length: N`, if there is a body, or if the method is `POST`, `PUT` or `PATCH` (then `0`)

A `-H` line (or configured header) is split at the first `:`. The name must be a token. The value may hold visible ASCII, spaces and TABs; white space around it is removed. **Anything else, CR and LF above all, is a usage error**: otherwise one argument could add fields, or a whole second request.

- A field named `User-Agent`, `Accept`, `Accept-Encoding` or `Content-Type` **replaces** the built-in line, at its own place in item 7. With an empty value (`-H 'Accept:'`) it only removes the built-in line.
- A `Host` field replaces the value in line 2 and stays there. It cannot be empty, and only one is allowed.
- `Connection`, `Content-Length` and `Transfer-Encoding` cannot be given: `httpr` owns the framing.
- Any other field is added as written, and may be repeated. With an empty value it is sent with an empty value: `X-Name: `.

### Interim responses

Before the response, a server may send any number of `1xx` responses: a status line, fields and an empty line, with no body. The client reads and discards each and waits for the next (RFC 9110 [section 15.2](https://www.rfc-editor.org/rfc/rfc9110#section-15.2)). `101 Switching Protocols` is refused, because `httpr` never asks to switch.

### Redirects

With `-L`, a response with status `301`, `302`, `303`, `307` or `308` **and** a `Location` field is followed: the client opens a new connection and sends a new request. The body of the redirect response is not read. Other `3xx` statuses, and a redirect status without `Location`, are ordinary final responses.

- More than one `Location` line, or a value that is not visible ASCII, is an error.
- If following would exceed `max_redirs`, the client fails with `too many redirects`. This also stops loops.
- The new URL must be an `http` URL without a user name; otherwise it is an error.

#### Resolving `Location`

The value may be **relative**. It is resolved against the URL of the request that received it, as RFC 3986 [section 5.2](https://www.rfc-editor.org/rfc/rfc3986#section-5.2) describes. In short, for a reference `R` and a base `B`:

| `R` has | Result |
|---|---|
| a scheme | `R`, with dot segments removed from its path |
| no scheme, starts with `//` | `R`'s host, port, path (dot segments removed) and query |
| a path starting with `/` | `B`'s host and port, `R`'s path (dot segments removed) and query |
| another non-empty path | `B`'s path up to and including its last `/`, followed by `R`'s path, dot segments removed; `R`'s query |
| no path, a query | `B`'s path, `R`'s query |
| neither | `B`'s path and query |

A reference starts with a scheme when it begins with a letter, continues with letters, digits, `+`, `-` or `.`, and then has `:`, all before any `/`, `?` or `#`.

**Removing dot segments** ([section 5.2.4](https://www.rfc-editor.org/rfc/rfc3986#section-5.2.4)): read the path segment by segment. Drop each `.`. For each `..`, drop it and the segment before it, if there is one. A path that ended in `.` or `..` ends in `/`. It never climbs above the root.

With the base `http://h/a/b/c?q`:

| Reference | Result |
|---|---|
| `d` | `http://h/a/b/d` |
| `.` | `http://h/a/b/` |
| `..` | `http://h/a/` |
| `../d` | `http://h/a/d` |
| `../../../g` | `http://h/g` |
| `/x/./y/../z` | `http://h/x/z` |
| `g;x?y#s` | `http://h/a/b/g;x?y` |
| `?y` | `http://h/a/b/c?y` |
| `#s` | `http://h/a/b/c?q` |
| `//other:8080/p` | `http://other:8080/p` |
| `http://other` | `http://other/` |

The fragment is never sent, so `httpr` may drop it.

#### What the next request looks like

| Status | Method | Body |
|---|---|---|
| `301`, `302` | `POST` becomes `GET`; others are kept | dropped only for `POST` |
| `303` | `HEAD` stays `HEAD`; everything else becomes `GET` | dropped |
| `307`, `308` | kept | kept |

(The rule for `308` is stated by [erratum 7109](https://www.rfc-editor.org/errata/eid7109).)

- When the body is dropped, so are `Content-Type`, `Content-Length` and any configured or `-H` fields named `Content-Encoding`, `Content-Language`, `Content-Location`, `Content-Type`, `Digest` or `Last-Modified`.
- When the **origin** changes (a different host, compared without case, or a different port), configured and `-H` fields named `Authorization`, `Cookie`, `Proxy-Authorization` and `Host` are dropped, and **stay dropped** for the rest of the chain. Secrets meant for one server must not be handed to another.

### States

| State | Event | Action | Next state |
|---|---|---|---|
| Connecting | connected | Send the request | Head |
| Connecting | every address failed | Fail | Done |
| Head | a `1xx` head other than `101` | Discard it | Head |
| Head | a redirect to follow | Close, open a new connection | Connecting |
| Head | any other final head | Act on it | Body |
| Head | invalid or oversized head, `101`, or EOF | Fail | Done |
| Body | the framing says it is complete | Close, succeed | Done |
| Body | EOF too early, bad chunk, size limit | Fail | Done |
| any | the deadline passes | Fail | Done |

### Timing

- Each connection attempt has `connect_timeout`. A host name may have several addresses; they are tried in the order the system gives them, until one connects.
- `timeout` is **one deadline** for everything from the first connection attempt to the last byte, redirects included. Data that trickles in does not extend it.
- Nothing is retransmitted or retried by `httpr`; TCP handles delivery and order.

### Example sessions

`C:` is sent by the client, `S:` by the server. Invisible bytes are written out.

A complete session, `httpr http://127.0.0.1:8000/hello.txt`:

```text
(client connects)
C: GET /hello.txt HTTP/1.1\r\n
C: Host: 127.0.0.1:8000\r\n
C: User-Agent: httpr\r\n
C: Accept: */*\r\n
C: Accept-Encoding: identity\r\n
C: Connection: close\r\n
C: \r\n
S: HTTP/1.1 200 OK\r\n
S: Content-Type: text/plain\r\n
S: Content-Length: 6\r\n
S: \r\n
S: hello\n
(client has 6 bytes of body: it is done, and closes)
```

A `POST` with a body, `httpr http://127.0.0.1:8000/form -d name=ada`:

```text
C: POST /form HTTP/1.1\r\n
C: Host: 127.0.0.1:8000\r\n
C: User-Agent: httpr\r\n
C: Accept: */*\r\n
C: Accept-Encoding: identity\r\n
C: Connection: close\r\n
C: Content-Type: application/x-www-form-urlencoded\r\n
C: Content-Length: 8\r\n
C: \r\n
C: name=ada                       (8 bytes, no CRLF after them)
S: HTTP/1.1 204 No Content\r\n
S: \r\n
```

A redirect, `httpr -L http://127.0.0.1:8000/old`:

```text
C: GET /old HTTP/1.1\r\n  ...  \r\n
S: HTTP/1.1 301 Moved Permanently\r\n
S: Location: /new\r\n
S: Content-Length: 0\r\n
S: \r\n
(client closes and connects again)
C: GET /new HTTP/1.1\r\n  ...  \r\n
S: HTTP/1.1 200 OK\r\n
S: \r\n
S: moved here\n
(server closes: that ends the body)
```

### Error and edge-case examples

**Methods and fields.**

```text
httpr -X DELETE URL            C: DELETE / HTTP/1.1\r\n ...
httpr -I URL                   C: HEAD / HTTP/1.1\r\n ...
httpr -H 'Accept: text/*' URL  ... Accept-Encoding: identity, Connection: close, Accept: text/*
httpr -H $'X: a\r\nY: b' URL   usage error, exit 2, nothing is sent
```

**Interim response.** One final answer, `200`:

```text
S: HTTP/1.1 103 Early Hints\r\nLink: </a.css>\r\n\r\nHTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nhi
```

**Lenient head, accepted.** Bare LFs and a folded line:

```text
S: HTTP/1.1 200 OK\nX-Long: one\n  two\nContent-Length: 0\n\n
```

`-i` prints it as `HTTP/1.1 200 OK`, `X-Long: one two`, `Content-Length: 0`, each with CRLF, then an empty line.

**Invalid, refused** (exit 1):

```text
S: HTTP/2.0 200 OK\r\n\r\n
S: HTTP/1.1 20 OK\r\n\r\n
S: HTTP/1.1 200 OK\r\nContent-Length : 2\r\n\r\nhi
S: HTTP/1.1 200 OK\r\nContent-Length: 2\r\nContent-Length: 3\r\n\r\nhi
S: HTTP/1.1 200 OK\r\nContent-Length: 2\r\nTransfer-Encoding: chunked\r\n\r\n
S: HTTP/1.1 200 OK\r\nTransfer-Encoding: gzip, chunked\r\n\r\n
S: HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nxyz\r\n
```

**Truncated** (exit 1, `incomplete`):

```text
S: HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nabc          (closes)
S: HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n   (closes: no last chunk)
S: HTTP/1.1 200 OK\r\nContent-                                (closes)
```

**Oversized** (exit 1, `too large`): a head over 65536 bytes, or a body over `max_size`.

**Split delivery.** These arrive as separate reads and mean the same as one:

```text
S: HTTP/1.1 2
   (pause)
S: 00 OK\r\nTransfer-Enc
   (pause)
S: oding: chunked\r\n\r\n1
   (pause)
S: 0\r\n0123456789abcdef\r
   (pause)
S: \n0\r\n\r\n
```

The body is `0123456789abcdef` (chunk size `10` is 16).

**Several messages in one read.** An interim response, the final head, the whole chunked body and junk after it may all arrive at once. The junk is ignored.

**Out of state.** The client sends one request per connection and reads until that request's final response, so nothing from the server is "unexpected" except as listed above.

## Behavior

- **R1.** `--help` and `--version` work and exit with status 0.
- **R2.** A missing or bad URL, an unsupported scheme (the message contains `unsupported`), and a user name in a URL are usage errors, found before anything is connected.
- **R3.** The client connects to the URL's host and port, trying every address of a name. A failure contains `cannot connect` and `HOST:PORT`.
- **R4.** The request is exactly as in [Request fields](#request-fields), with the target from [URLs](#urls).
- **R5.** The head is read as in [The head](#the-head), however it is split.
- **R6.** An invalid head is an error whose message contains `invalid`, and nothing is printed.
- **R7.** The body is written to standard output byte for byte, **as it arrives**, without waiting for the rest.
- **R8.** `-i` writes the head of each response other than `1xx` before the body: the lines as received, folded lines joined, each ending in CRLF, then an empty line.
- **R9.** A `Content-Length` body is read as in [The body length](#the-body-length), and the client finishes without waiting for the server to close.
- **R10.** A response that ends early is an error whose message contains `incomplete`.
- **R11.** `HEAD` (`-I` or `-X HEAD`), `204` and `304` responses have no body. `-I` prints the head.
- **R12.** Bad `Content-Length` values, and combinations that the framing rules refuse, are errors containing `invalid`; an unsupported transfer coding contains `unsupported`.
- **R13.** Chunked bodies are decoded as in [Chunked bodies](#chunked-bodies).
- **R14.** A malformed chunked body is an error containing `invalid`.
- **R15.** `-H` and `-A` add, replace and remove fields; bad or forbidden fields are usage errors.
- **R16.** `-X`, `-d`, `-d @FILE` and `-d @-` set the method and body. A body file that cannot be read, or a body over 16 MiB, is a usage error.
- **R17.** `-o` writes to a file. The file appears only if the whole operation succeeds; an existing file is left alone otherwise. No temporary file remains.
- **R18.** `-v` writes each request line, then `>`, and each response head line, then `<`, to standard error, prefixed `> ` and `< `. Control characters other than TAB become `?`.
- **R19.** Without `-f`, any final status is success. With `-f`, status 400 or higher exits with status 3, a message containing the status code, nothing on standard output and no output file.
- **R20.** Interim responses are skipped; `101` is an error.
- **R21.** A head over 65536 bytes is an error containing `too large`.
- **R22.** A body over `max_size` is an error containing `too large`.
- **R23.** When the deadline or the connect timeout passes, the message contains `timed out`.
- **R24.** With `-L`, redirects are followed as in [Redirects](#redirects); without it they are final responses.
- **R25.** The redirect limit is enforced, with a message containing `too many redirects`.
- **R26.** A bad `Location` is an error: a message containing `unsupported` for a scheme other than `http`, `invalid` otherwise.
- **R27.** Relative `Location` values are resolved as in [Resolving `Location`](#resolving-location).
- **R28.** The method and body change as in [What the next request looks like](#what-the-next-request-looks-like).
- **R29.** Sensitive fields are not sent to another origin.
- **R30.** Settings follow the precedence and validation in [Configuration](#configuration).
- **R31.** Ctrl-C (SIGINT) stops the client at once, removes any temporary file and exits with status 130.

## Limits and timeouts

| Limit | Value |
|---|---|
| Response head, and trailer | 65536 bytes each |
| Chunk size line | 4096 bytes |
| Response body | `max_size`, default 1 GiB |
| Request body | 16 MiB |
| Redirects | `max_redirs`, default 10 |
| Connection attempt | `connect_timeout`, default 10 s |
| Whole operation | `timeout`, default 30 s |

Memory use must not grow with the size of the response body.

## Errors and exit codes

| Status | Meaning | Examples |
|---|---|---|
| 0 | Success | a response was received and written, whatever its status (without `-f`) |
| 1 | Something went wrong with the network or the server | cannot connect, timeout, invalid or incomplete or oversized response, too many redirects, cannot write output |
| 2 | Something is wrong with what you gave the program | unknown flag, bad URL, bad header, value out of range, bad configuration, unreadable body file |
| 3 | `-f` was given and the status is 400 or higher | `404 Not Found` |
| 130 | Interrupted | Ctrl-C |

Error messages go to standard error, say what was being attempted, and never include a Rust panic.

## Acceptance criteria

- `cargo run -p draugr-harness -- 14 --bin <path to httpr>` passes every stage.
- `httpr` fetches files from a server you did not write, such as `python3 -m http.server`.
- Unit tests cover URL parsing, reference resolution, head parsing, the body length rules and the chunked decoder (fed one byte at a time).
- Integration tests run the client against a server thread on a loopback port chosen by the system.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
- No `unwrap`, `expect` or panic is reachable from input or I/O.
