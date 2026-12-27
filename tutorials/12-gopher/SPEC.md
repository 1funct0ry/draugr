# 12. Gopher: specification

## Scope

You build one program, `gophr`, that is both a Gopher server and a Gopher client, following [RFC 1436](https://www.rfc-editor.org/rfc/rfc1436). Gopher is the menu-driven document system that came just before the Web. (The name `gophr` keeps it from hiding any `gopher` command your system may have.)

**Implemented:** menus, text documents and binary files; a server that publishes a directory tree, with optional hand-written menus (`gophermap` files); a client that fetches one item (`get`) or lets you walk from menu to menu (`browse`); Gopher URLs as in [RFC 4266](https://www.rfc-editor.org/rfc/rfc4266) section 2.1.

**Left out:**

- **Search** (item type `7`), CSO phone books (`2`) and Telnet sessions (`8`, `T`). The client shows such items in menus but cannot open them.
- **Gopher+**, a later, unofficial extension. Its extra fields are ignored.
- **Redundant servers** (item type `+`), shown but not used for failover.
- IPv6 addresses written inside a URL.
- TLS. Everything travels in the clear, as the protocol was designed.
- The standard port 70 is not the server's default.

Two widely used additions that RFC 1436 does **not** define are included, and marked "extension" below: the item types `i` (information line) and `h` (a link to another kind of URL).

RFC 1436 describes the protocol loosely. The command line, the layout of menus on your terminal, the `gophermap` rules, the configuration file and the limits are this tutorial's own rules. Neither of its two errata changes any behavior: [7551](https://www.rfc-editor.org/errata/eid7551) (verified) fixes a typing error, and [8962](https://www.rfc-editor.org/errata/eid8962) (reported) adds a missing step to the description of search.

## Command line

```text
gophr get <URL> [--raw] [-o <FILE>] [--timeout <SECS>] [--max-size <BYTES>] [--config <FILE>]
gophr browse <URL> [--timeout <SECS>] [--max-size <BYTES>] [--config <FILE>]
gophr serve [--root <DIR>] [--host <HOST>] [--port <PORT>]
            [--public-host <NAME>] [--public-port <PORT>]
            [--timeout <SECS>] [--max-connections <N>] [--config <FILE>]
gophr --help | --version
```

| Command | Effect |
|---|---|
| `get` | Fetch one item and print or save it |
| `browse` | Show a menu, then follow the items you choose |
| `serve` | Publish a directory as a Gopher server |

### URL

```text
[gopher://]host[:port][/[type[selector]]]
```

| Part | Meaning | When absent |
|---|---|---|
| `gopher://` | the scheme; any other scheme is a usage error | assumed |
| `host` | a host name or IPv4 address | usage error |
| `port` | 1 to 65535 | `70` |
| `type` | the one character right after `/`: the item type | `1` (menu) |
| `selector` | everything after the type, sent to the server | empty |

In the selector, `%` followed by two hexadecimal digits stands for that byte. A `%` not followed by two hexadecimal digits is a usage error. So is a selector that, after decoding, holds a TAB, CR, LF or NUL byte: such a byte would end the request line early or start a second field.

So `gopher://example.org/0/docs/read%20me.txt` connects to `example.org:70`, expects a text document, and sends `/docs/read me.txt`.

When `gophr` prints a URL it writes `gopher://`, the host, `:`, the port (always), `/`, the type and the selector, with every selector byte other than letters, digits and `-` `.` `_` `~` `/` `:` written as `%XX` in upper case.

### Flags

| Flag | Commands | Environment variable | Default | Allowed |
|---|---|---|---|---|
| `--raw` | `get` | none | off | |
| `-o`, `--output` | `get` | none | standard output | path |
| `--max-size` | `get`, `browse` | `GOPHR_MAX_SIZE` | `10485760` (10 MiB) | bytes, 1 to 1073741824 |
| `--timeout` | all | `GOPHR_TIMEOUT` | `10` | seconds, 1 to 3600 |
| `--root` | `serve` | `GOPHR_ROOT` | none (required) | path to a directory |
| `--host` | `serve` | `GOPHR_HOST` | `127.0.0.1` | IP address or host name to bind |
| `--port` | `serve` | `GOPHR_PORT` | `7070` | 0 to 65535; 0 lets the system choose |
| `--public-host` | `serve` | `GOPHR_PUBLIC_HOST` | the value of `--host` | printable ASCII without space or `/`, not empty |
| `--public-port` | `serve` | `GOPHR_PUBLIC_PORT` | the port actually bound | 1 to 65535 |
| `--max-connections` | `serve` | `GOPHR_MAX_CONNECTIONS` | `64` | 1 to 1024 |
| `--config` | all | `GOPHR_CONFIG` | none | path to a TOML file |

`--public-host` and `--public-port` are what menus tell clients to connect to. A server bound to `0.0.0.0` or `::` must be given `--public-host`, because no client can connect to those; without it, `serve` exits with status 2.

Only fetched items and menus go to stdout. `serve` writes nothing to stdout. Prompts, logs and errors go to stderr. `RUST_LOG` controls logging; without it the level is `info` for `serve` and `warn` otherwise.

## Configuration

`--config` (or `GOPHR_CONFIG`) names a TOML file. No file is read unless one is named. A named file that cannot be read is an error.

```toml
# gophr.toml
[server]
root = "site"
host = "127.0.0.1"
port = 7070
public_host = "127.0.0.1"
public_port = 7070
timeout = 10
max_connections = 64

[client]
timeout = 10
max_size = 10485760
```

`serve` uses `[server]`; `get` and `browse` use `[client]`. Both tables and every key are optional. An unknown table or key, a value of the wrong type, or a value outside the allowed range is an error. A relative `root` is relative to the directory you run `gophr` in.

For each setting, the first of these that is present wins: **flag, environment variable, configuration file, default**.

## Published directory

`serve` publishes the directory given by `--root`, reading it afresh for every request.

- Only **directories** and **regular files** inside it exist. Symbolic links, named pipes and other special files are treated as absent, at any depth. (The root itself may be a link: you chose it.)
- Names starting with `.` are **hidden**: not listed, and not served.
- Names that are not valid UTF-8, or that hold a control character, are treated as absent.
- A file named `gophermap` is never listed or served. See [Gophermap](#gophermap).

A file's item type comes from its extension, ignoring case:

| Extension | Type | Sent as |
|---|---|---|
| `.txt`, `.md` | `0` | text |
| `.gif` | `g` | binary |
| `.png`, `.jpg`, `.jpeg` | `I` | binary |
| anything else, or none | `9` | binary |

A directory has type `1`.

## Protocol

### Overview

There are two roles. The **server** listens on a TCP port. The **client** connects to it. The standard port is 70, which needs administrator rights on most systems, so `gophr serve` uses **7070** by default.

1. The client opens a connection. The server says nothing.
2. The client sends **one line**: the *selector* of the item it wants.
3. The server sends the item and closes the connection.

One connection carries one item. There are no status codes, no greeting and no headers. The reply does not say what type it is: the client already knows, from the menu line or URL that led it there.

A **selector** is a string that means something only to the server. The client never changes it. The empty selector asks for the server's top menu.

### Message format

In [ABNF](https://www.rfc-editor.org/rfc/rfc5234):

```abnf
request     = selector [ HTAB rest ] CRLF
selector    = *255octet-field
rest        = *octet-line                 ; a search string or Gopher+ data

menu        = *menu-line terminator
menu-line   = type display HTAB selector HTAB host HTAB port *( HTAB extra ) CRLF
type        = octet-field                 ; one byte
display     = *octet-field
host        = *octet-field
port        = 1*5DIGIT

text-doc    = *text-line terminator
text-line   = *octet-line CRLF            ; a leading "." is doubled
terminator  = "." CRLF

binary-doc  = *OCTET                      ; ends only when the connection closes

octet-field = %x01-08 / %x0B-0C / %x0E-FF  ; not NUL, HTAB, LF or CR
octet-line  = octet-field / HTAB
```

A menu line, field by field:

```text
0About this server<TAB>/about.txt<TAB>127.0.0.1<TAB>7070<CR><LF>
│└── display ────┘     └selector┘     └─ host ──┘     └port┘
└ type
```

### Item types

| Type | Meaning | How it is fetched | `gophr` calls it |
|---|---|---|---|
| `0` | text document | text | `text` |
| `1` | menu | menu | `dir` |
| `2` | CSO phone book | not supported | `?2` |
| `3` | error | not fetched | `error` |
| `5` | PC binary archive | binary | `binary` |
| `7` | search server | not supported | `search` |
| `9` | binary file | binary | `binary` |
| `g` | GIF image | binary | `image` |
| `I` | other image | binary | `image` |
| `h` | link to a URL (extension) | not supported | `html` |
| `i` | information, not selectable (extension) | not fetched | `info` |
| any other `X` | unknown | not supported | `?X` |

### Framing

- **The request** ends at the first LF. A CR just before the LF belongs to the line ending, so a bare LF also works. The selector is everything before the first TAB, or the whole line if there is none. The server ignores what follows the TAB. A request may arrive in any number of reads and may be at most **1024 bytes, including the LF**. Bytes after the first LF are discarded.
- **A menu** is lines ending in CRLF, then a line holding only `.`, then the server closes.
- **A text document** is lines ending in CRLF, then `.`, then close. So that no line of the document looks like the end, the server puts an extra `.` in front of **every line that starts with `.`** (*dot-stuffing*). The client removes one.
- **A binary file** is sent exactly as it is. Its only end is the close of the connection, so there is no terminator and nothing is stuffed.

### Requests and replies

#### A menu request

The server answers with one menu line for each visible entry of the directory, sorted by name in byte order. The display string is the file name. The selector is `/` followed by the path from the root, with `/` between names (`/docs/guide.txt`). Host and port are the public ones.

```text
C: \r\n
S: 0about.txt\t/about.txt\t127.0.0.1\t7070\r\n
S: 1docs\t/docs\t127.0.0.1\t7070\r\n
S: 9tool.bin\t/tool.bin\t127.0.0.1\t7070\r\n
S: .\r\n
(close)
```

An empty directory gives `.\r\n` alone. An entry whose selector would be longer than 255 bytes is left out.

As hex, a one-file menu:

```text
00000000: 3061 2e74 7874 092f 612e 7478 7409 3132  0a.txt./a.txt.12
00000010: 372e 302e 302e 3109 3730 3730 0d0a 2e0d  7.0.0.1.7070....
00000020: 0a                                       .
```

| Offset | Bytes | Field |
|---|---|---|
| `00` | `30` | type `0` |
| `01`-`05` | `61 2e 74 78 74` | display `a.txt` |
| `06` | `09` | TAB |
| `07`-`0c` | `2f 61 2e 74 78 74` | selector `/a.txt` |
| `0d` | `09` | TAB |
| `0e`-`16` | `31 32 37 2e 30 2e 30 2e 31` | host `127.0.0.1` |
| `17` | `09` | TAB |
| `18`-`1b` | `37 30 37 30` | port `7070` |
| `1c`-`1d` | `0d 0a` | CRLF |
| `1e`-`20` | `2e 0d 0a` | terminator |

#### A text request

The server splits the file at LF, removes one CR at the end of a line if there is one, stuffs the dots, ends every line with CRLF and adds the terminator. A final LF in the file does not add an empty line. An empty file gives `.\r\n` alone. Other bytes are sent unchanged.

The file holding `Hello\n.hidden\n.\n` is sent as:

```text
C: /notes.txt\r\n
S: Hello\r\n
S: ..hidden\r\n
S: ..\r\n
S: .\r\n
(close)
```

```text
00000000: 4865 6c6c 6f0d 0a2e 2e68 6964 6465 6e0d  Hello....hidden.
00000010: 0a2e 2e0d 0a2e 0d0a                      ........
```

`48 65 6c 6c 6f 0d 0a` is `Hello`. `2e 2e 68 ...` is `.hidden` with its added dot. `2e 2e 0d 0a` is the line `.`, stuffed. The final `2e 0d 0a` is the terminator.

#### A binary request

```text
C: /tool.bin\r\n
S: (the file's bytes)
(close)
```

For a file holding the bytes `00 2e 0d 0a 2e 0d 0a ff`, the reply is exactly those eight bytes. The `2e 0d 0a` inside is data.

#### Errors

A failed request is answered with a menu holding one item of type `3`, whatever type the client expected:

```text
C: /nope.txt\r\n
S: 3gophr: not found\t\terror.host\t1\r\n
S: .\r\n
(close)
```

The selector is empty, and `error.host` and `1` are fillers. The messages are:

| Message | When |
|---|---|
| `gophr: not found` | nothing visible is at that selector, or it cannot be read |
| `gophr: bad selector` | a name in the selector is `.` or `..`, or the selector holds a control character, is not UTF-8, or is longer than 255 bytes |
| `gophr: request too long` | 1024 bytes arrived without an LF |
| `gophr: bad gophermap` | the directory's `gophermap` is larger than 65536 bytes or is not UTF-8 |

### From selector to file

A **control character** here and below means U+0000 to U+001F and U+007F to U+009F.

1. An empty selector and `/` both mean the root.
2. Check the whole selector against the `bad selector` rule.
3. Split it at `/`. Empty pieces are dropped, so `docs`, `/docs` and `//docs/` all mean the same.
4. If a piece starts with `.` or is `gophermap`, the answer is `not found`. So is a piece that is missing, is a symbolic link, or is not the right kind of thing (every piece but the last must be a directory).

The server never decodes `%XX`: that belongs to URLs, and the client does it.

### Gophermap

If a directory holds a regular file named `gophermap`, its menu is built from that file **instead of** the listing. The file is UTF-8 text, at most 65536 bytes. It is split into lines as a text document is. Each line becomes one menu line:

| Line in the file | Menu line |
|---|---|
| no TAB | type `i`, the whole line as display, empty selector, `error.host`, `1` |
| `Xdisplay<TAB>selector` | type `X`, this server's public host and port |
| `Xdisplay<TAB>selector<TAB>host` | type `X`, that host, port `70` |
| `Xdisplay<TAB>selector<TAB>host<TAB>port` | type `X`, that host and port |

- When the line names **no host** (or an empty one), it points at this server: the public host and port are used, and any port field is ignored. A selector that does not start with `/` or `URL:` and is not empty is then relative: the directory's selector and `/` are put in front of it. In the root, `about.txt` becomes `/about.txt`; in `/docs`, `a.txt` becomes `/docs/a.txt`, however the request spelled `/docs`.
- When the line names a host, the selector is used as written. An empty port field after a host is not a number, so the line is skipped.
- Fields after the fourth are ignored.
- In the display string, a control character is sent as `?`.
- A line that has a TAB is **skipped**, with a warning in the log, if its first field is empty or does not start with a printable ASCII character (that byte is the type), it names a host and its port is not a number from 1 to 65535, it names a host that has a space, `/` or a byte outside printable ASCII, or its selector has a control character or ends up longer than 255 bytes.

```text
Welcome to my hole.
0About me<TAB>about.txt
1Another place<TAB>/<TAB>gopher.example.org
hMy web page<TAB>URL:https://example.org/
```

is sent, from the root, as:

```text
S: iWelcome to my hole.\t\terror.host\t1\r\n
S: 0About me\t/about.txt\t127.0.0.1\t7070\r\n
S: 1Another place\t/\tgopher.example.org\t70\r\n
S: hMy web page\tURL:https://example.org/\t127.0.0.1\t7070\r\n
S: .\r\n
```

### States

What the server does with one connection:

| State | Event | Action | Next state |
|---|---|---|---|
| Accepted, at the connection limit | (immediately) | Close without sending | Closed |
| Reading | LF arrives | Send the reply, shut down the sending side | Draining |
| Reading | 1024 bytes without LF | Send `request too long`, shut down the sending side | Draining |
| Reading | EOF before LF | Close without sending | Closed |
| Reading | `timeout` seconds since the connection was accepted | Close without sending | Closed |
| Draining | Client sends bytes | Discard them | Draining |
| Draining | EOF, an error, or 2 seconds have passed | Close | Closed |

The client: send the request, then read until EOF. It does not shut down its sending side first.

### Timing

- The server allows `timeout` seconds for the **whole** request to arrive. Each write of the reply also times out after `timeout` seconds, so a client that stops reading is dropped.
- The client's `timeout` is one deadline for receiving the **whole** reply, counted from when the connection is established. The same value limits each connection attempt and the sending of the request.
- There are no retransmissions or keepalives.

### Example session

A client walks from the top menu to a document, using two connections:

```text
(client connects)
C: \r\n
S: 1docs\t/docs\t127.0.0.1\t7070\r\n
S: .\r\n
(server closes)

(client connects again)
C: /docs/a.txt\r\n
S: first line\r\n
S: .\r\n
(server closes)
```

### Error and edge-case examples

**Bare LF, and data after a TAB.** Both ask for `/a.txt`:

```text
C: /a.txt\n
C: /a.txt\tsearch words\r\n
```

**Trying to climb out.** Answered with `bad selector`:

```text
C: /../secret\r\n
C: docs/./a.txt\r\n
```

**Not decoded.** `/%2e%2e/secret` names a directory called `%2e%2e`, which does not exist: `not found`.

**Too long.** 1024 or more bytes with no LF among the first 1024 get `request too long`. A line of exactly 1024 bytes ending in LF is processed normally (its selector, if over 255 bytes, is bad).

**Truncated.** The client closes, or goes silent, before sending LF. The server sends nothing and closes.

**Split delivery.** This is one request:

```text
C: /a.
   (pause)
C: txt\r
   (pause)
C: \n
```

**Several lines at once.** Only the first is answered: `/a.txt\r\n/b.txt\r\n` returns `a.txt`.

**The server is full:** the client reads EOF with no bytes.

**Out of state.** There is none to be: a server only ever waits for one line.

## The client

### What it does with a reply

The type in the URL decides:

| Type | Treatment |
|---|---|
| `1` | parse as a menu and print it |
| `0` | undo the text framing and print it |
| `5`, `9`, `g`, `I` | write the bytes unchanged |
| any other | usage error, before connecting |

With `--raw`, `get` writes the reply exactly as received, for any type it can fetch, and does none of the checks below about content.

**Server errors.** If the first line of the reply starts with `3` and holds a TAB, and nothing follows it but an optional `.` line, the reply is an error: the client writes its display string (made safe) to stderr and fails. This applies to every type.

**Empty reply.** For types `0` and `1`, EOF before any byte is an error. A binary file may be empty.

**Text.** Read line by line. A line is ended by LF, or by the end of the reply; one CR before it is removed. A line that is exactly `.` ends the document, and anything after it is ignored. A line starting with `..` loses its first `.`. Then the line is made safe and printed with `\n`. A server that closes without sending `.` is accepted (RFC 1436 asks for this).

**Menu.** Lines are ended the same way, and `.` ends the menu. Empty lines are skipped. The first byte of a line is the type; the rest is split at TABs.

- Types `i` and `3` need only a display string.
- Every other type needs a display string, selector, host and port. The port is a number from 1 to 65535. The host is printable ASCII, not empty, with no space or `/`. A line that fails any of this is skipped.
- Further fields are ignored.

**Made safe.** Text from a server goes to your terminal. Read it as UTF-8. Keep TAB, printable ASCII and non-ASCII characters that are not control characters. Print `?` for every other character (including ESC, CR, DEL and U+0080 to U+009F), and one `?` for each invalid UTF-8 sequence.

### `get` output for a menu

One line per item, fields separated by TAB:

```text
info	Welcome to my hole.
text	About me	gopher://127.0.0.1:7070/0/about.txt
dir	docs	gopher://127.0.0.1:7070/1/docs
html	My web page	https://example.org/
```

`info` and `error` lines have two fields. Every other line has a third, the item's URL. For an item of type `h` whose selector starts with `URL:`, the third field is what follows `URL:`, made safe.

A binary item is not written to a terminal: if stdout is a terminal and there is no `-o`, `get` fails with a message suggesting `-o`.

With `-o FILE`, the output goes to `FILE`, replacing it. Nothing is created if the fetch fails.

### `browse`

`browse` needs a URL of type `1`. It prints that menu, then reads commands from standard input, one per line, writing the prompt `> ` to stderr before each.

The menu is printed as a header line `== URL`, then one line per item, fields separated by TAB:

```text
== gopher://127.0.0.1:7070/1
	info	Welcome to my hole.
1	text	About me
2	dir	docs
```

Items other than `info` and `error` are numbered from 1. The first field of an unnumbered line is empty.

| Command | Effect |
|---|---|
| a number | Open that item. A menu becomes the current menu and is printed. A text document is printed as `get` prints it, and the current menu stays |
| `b` | Go back to the previous menu and print it (fetched again) |
| `r` | Fetch the current menu again and print it |
| `q`, or end of input | Exit with status 0 |

For a binary item, `browse` writes the command `gophr get <URL> -o FILE` to stderr and fetches nothing. For any type it cannot fetch, it writes the item's URL (for `h` with `URL:`, the address after it) to stderr. A wrong number, an unknown command, `b` on the first menu, or a fetch that fails writes a message to stderr and leaves the current menu as it was. The history holds at most 100 menus; older ones are forgotten.

If the **first** menu cannot be fetched, `browse` fails like `get`.

## Behavior

### Client

- **R1.** The URL is parsed, and the selector decoded, as in [URL](#url). `get` sends the selector followed by CRLF and reads until EOF.
- **R2.** A bad URL, a forbidden selector byte or a type that cannot be fetched is a usage error, and nothing is sent.
- **R3.** Text documents are unframed and unstuffed as described.
- **R4.** Menus are parsed and printed as described.
- **R5.** Everything from a server that is printed (not `--raw` or binary) is made safe.
- **R6.** Binary items are written unchanged; `--raw` writes any reply unchanged.
- **R7.** A server error reply fails with its message.
- **R8.** A connection failure is reported with `HOST:PORT`.
- **R9.** An empty reply to a text or menu request is an error whose message contains `no reply`.
- **R10.** If the whole reply has not arrived within `timeout`, the client fails with a message containing `timed out`.
- **R11.** A reply longer than `--max-size` is an error whose message contains `too large`, and nothing is written. A reply of exactly that size is accepted.
- **R12.** `-o` writes to the named file, and creates nothing on failure.
- **R13.** `browse` behaves as in [`browse`](#browse).

### Server

- **R14.** Once listening, `serve` logs `listening on HOST:PORT` with the address it bound. A `--root` that is not a readable directory is reported with its path, before listening.
- **R15.** Menus are built as in [A menu request](#a-menu-request), with item types from [Published directory](#published-directory).
- **R16.** Text files are sent as in [A text request](#a-text-request).
- **R17.** Other files are sent unchanged.
- **R18.** Errors are answered as in [Errors](#errors).
- **R19.** No request can read anything outside the root: see [From selector to file](#from-selector-to-file).
- **R20.** Symbolic links, special files and hidden names are neither listed nor served.
- **R21.** `gophermap` files are handled as in [Gophermap](#gophermap).
- **R22.** The request is framed and limited as in [Framing](#framing) and [States](#states).
- **R23.** A slow connection does not delay others.
- **R24.** While `max_connections` connections are open, a new one is closed without data. A finished connection frees its place.
- **R25.** An error on one connection is logged and does not stop the server.
- **R26.** Every request is logged with the client's address at `info`, with control bytes escaped.
- **R27.** Files are sent in pieces, so memory use does not grow with file size.

### All commands

- **R28.** Settings follow the precedence and validation in [Configuration](#configuration).
- **R29.** On Ctrl-C (SIGINT), `serve` stops accepting, lets open connections finish, and exits with status 0.
- **R30.** `--help` and `--version` work and exit with status 0.

## Limits and timeouts

| Limit | Value |
|---|---|
| Request line, including LF | 1024 bytes |
| Selector | 255 bytes |
| `gophermap` | 65536 bytes |
| Reply the client accepts | `max_size`, default 10 MiB |
| Menus `browse` remembers | 100 |
| Request deadline and each write (server); reply deadline and connect timeout (client) | `timeout`, default 10 s |
| Drain after replying | 2 s |
| Open connections | `max_connections`, default 64 |

## Errors and exit codes

| Status | Meaning | Examples |
|---|---|---|
| 0 | Success | an item was printed, `browse` was quit, the server stopped on Ctrl-C |
| 1 | The network or the server failed you | cannot connect or bind, timeout, empty or oversized reply, server error reply, cannot write output |
| 2 | Something is wrong with what you gave the program | unknown flag, bad URL, value out of range, bad configuration, bad root |

Error messages go to stderr, say what was being attempted, and never include a Rust panic.

## Acceptance criteria

- `cargo run -p draugr-harness -- 12 --bin <path to gophr>` passes every stage.
- `curl gopher://127.0.0.1:7070/1/` against your server prints its top menu.
- Unit tests cover URL parsing, menu-line parsing, dot-stuffing both ways, the output filter and selector checking.
- Integration tests start the server on a loopback port chosen by the system and fetch from it.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
- No `unwrap`, `expect` or panic is reachable from input or I/O.
