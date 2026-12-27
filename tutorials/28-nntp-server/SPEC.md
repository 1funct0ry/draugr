# 28. NNTP server: specification

The program is called `gazette`. It is a news server: people connect, look through named groups of articles, read them and post new ones. It speaks the reading and posting part of NNTP and keeps everything in a folder, the *spool*.

The words **must** and **must not** below are requirements of this tutorial. Where they differ from the RFC, the text says so.

## Scope

**Implemented**, from [RFC 3977](https://www.rfc-editor.org/rfc/rfc3977) (NNTP) and its verified errata:

- `CAPABILITIES`, `MODE READER`, `QUIT`, `HELP`, `DATE`
- `GROUP`, `LISTGROUP`, `LAST`, `NEXT`
- `ARTICLE`, `HEAD`, `BODY`, `STAT`
- `POST`
- `LIST ACTIVE`, `LIST NEWSGROUPS`, `LIST OVERVIEW.FMT`, `LIST HEADERS`
- `OVER`, `HDR`
- `NEWGROUPS`, `NEWNEWS`
- wildmat patterns, pipelining

Articles follow [RFC 5536](https://www.rfc-editor.org/rfc/rfc5536), and `POST` follows the duties of an *injecting agent* in [RFC 5537 section 3.5](https://www.rfc-editor.org/rfc/rfc5537#section-3.5), in the subset described under [POST](#post).

**Left out**, on purpose:

- Passing articles between servers: `IHAVE` (RFC 3977 section 6.3.2) and streaming (RFC 4644)
- Authentication (RFC 4643) and TLS (RFC 4642, RFC 8143). `gazette` trusts everyone who can connect, so it listens on `127.0.0.1` unless told otherwise
- Moderated groups, control messages (`cancel`, `Supersedes`, `newgroup`) and expiry
- The `LIST` variants `ACTIVE.TIMES` and `DISTRIB.PATS`, and those added by RFC 6048
- Group names outside US-ASCII
- Checking the syntax of addresses in `From` and of dates in `Date`

## Command line

```text
gazette serve  [--host <HOST>] [--port <PORT>] [--hostname <NAME>]
               [--spool <DIR>] [--read-only] [--max-article-bytes <BYTES>]
               [--max-clients <N>] [--timeout <SECS>] [--config <FILE>]
gazette group add  [--spool <DIR>] [--config <FILE>] [--description <TEXT>]
                   [--read-only] <GROUP>
gazette group list [--spool <DIR>] [--config <FILE>]
gazette remove [--spool <DIR>] [--config <FILE>] <MESSAGE-ID>
gazette --help | --version
```

| Command | Effect |
|---|---|
| `serve` | Answer NNTP clients until Ctrl-C |
| `group add` | Create a newsgroup. `--read-only` here means nobody can post to this group |
| `group list` | Print one line for each group |
| `remove` | Delete one article from every group it is in |

| Flag | Environment variable | Default | Allowed |
|---|---|---|---|
| `--host` | `GAZETTE_HOST` | `127.0.0.1` | IP address or host name |
| `--port` | `GAZETTE_PORT` | `1119` | 0 to 65535, where 0 lets the system choose |
| `--hostname` | `GAZETTE_HOSTNAME` | `localhost` | 1 to 200 letters, digits, `.`, `-`; the name the server gives itself |
| `--spool` | `GAZETTE_SPOOL` | `spool` | a folder |
| `--read-only` | `GAZETTE_READ_ONLY` (`true` or `false`) | off | on `serve`: refuse all posting |
| `--max-article-bytes` | `GAZETTE_MAX_ARTICLE_BYTES` | `1048576` | 1024 to 104857600 |
| `--max-clients` | `GAZETTE_MAX_CLIENTS` | `64` | 1 to 1024 |
| `--timeout` | `GAZETTE_TIMEOUT` | `600` | 1 to 3600 seconds |

`--spool` and `--config` (or `GAZETTE_CONFIG`) are accepted by every command. `GAZETTE_READ_ONLY` and the `read_only` key concern `serve` only; they never change what `group add` does.

`serve` writes nothing to standard output. Logs and error messages go to stderr. `RUST_LOG` controls logging; without it the level is `info` for `serve` and `warn` for the others.

`group list` prints one line per group, sorted by name (byte order), with six fields separated by one TAB: name, number of articles, low water mark, high water mark, `y` or `n`, description (empty if none). The last TAB is printed even when the description is empty.

```console
$ gazette group list
local.chat	0	1	0	n	
misc.test	2	1	2	y	General testing
```

## Configuration

`--config` names a TOML file. No file is read unless one is named. A named file that cannot be read is an error.

```toml
# gazette.toml
host = "127.0.0.1"
port = 1119
hostname = "news.example.com"
spool = "spool"
read_only = false
max_article_bytes = 1048576
max_clients = 64
timeout = 600
```

Every key is optional. An unknown key, a value of the wrong type or a value that is not allowed is an error, even for a key the command does not use. A relative `spool` is relative to the current folder.

For each setting, the first of these that is present wins: **flag, environment variable, configuration file, default**.

## The spool

The layout of the spool folder is yours to design. These properties are required:

- Everything the server knows (groups, descriptions, articles, numbers, arrival times) survives a restart.
- An article is never visible half written. A crash during `POST` leaves either the whole article or none of it.
- `serve`, `group add` and `remove` hold an exclusive lock on the spool while they run. If another process holds it, they fail with exit status 1. `group list` takes no lock.
- No name received from the network or the command line can make the program read or write outside the spool.

### Groups

A group name is one or more components joined by `.`. A component is one or more of `a`-`z`, `0`-`9`, `+`, `-` and `_`. The whole name is at most 100 bytes. (RFC 5536 section 3.1.4 allows upper case for old groups and reserves some names; `gazette` allows no upper case and reserves nothing.)

A group has a name, an optional description of 1 to 200 bytes of UTF-8 without TAB, CR, LF or NUL, a status (`y`, posting allowed, or `n`), and a creation time.

### Article numbers

Every article in a group has a number, unique in that group. An article posted to two groups is stored once and has a number in each. The **arrival time** is the moment the server accepted it.

- The first article in a group is number 1. Each later one gets the next number, in order of arrival.
- A number is never used twice, even after its article is removed and the server restarted.
- The **high water mark** is the highest number ever given in the group, or 0.
- The **low water mark** is the lowest number that still has an article. In a group with no articles it is high + 1.
- The **count** is the number of articles in the group now.

So a new group is `count 0, low 1, high 0`.

## Protocol

### Overview

The client is a newsreader; the server holds the articles. NNTP runs over TCP. The standard port is 119; `gazette` uses 1119 by default because ports below 1024 need privileges.

The **server speaks first**, with a greeting. After that the client sends one command line at a time and the server answers each, in order. A session ends when the client sends `QUIT`, or when either side closes the connection.

```text
S: 200 localhost gazette ready, posting allowed\r\n
C: QUIT\r\n
S: 205 Closing connection\r\n
(server closes)
```

In all examples `C:` marks bytes from the client, `S:` bytes from the server, and `\r\n` and `\t` stand for the bytes CR LF and TAB.

### Message format

```text
command   = keyword *( WS argument ) *WS CRLF
WS        = 1*( SP / TAB )
response  = code [ SP text ] CRLF [ data-block ]
code      = 3 DIGIT
data-block = *( line CRLF ) "." CRLF
message-id = "<" 1*248( printable ASCII except ">" ) ">"
range      = number / number "-" / number "-" number
number     = 1*16 DIGIT
```

The first digit of a code says what happened: `1` information, `2` success, `3` send more, `4` the command was understood but could not be done, `5` the command is wrong or not available.

Whether a response has a data block is decided by its code alone, with one exception: `211` has a block after `LISTGROUP` and none after `GROUP`.

### Framing

**Command lines** end with CRLF. They are at most 512 bytes including CRLF. A lone CR or LF does **not** end a line. A line that is too long, or that contains NUL, a lone CR, a lone LF or bytes that are not UTF-8, is answered with `501 Syntax error`; a long line is thrown away up to and including its CRLF, and gets exactly one reply.

**Data blocks** are used for multi-line responses and for the article after `POST`. ([RFC 3977 section 3.1.1](https://www.rfc-editor.org/rfc/rfc3977#section-3.1.1).)

- The block is a sequence of lines, each ended by CRLF, followed by a line holding only `.`.
- **Dot-stuffing**: a line that begins with `.` is sent with one more `.` in front. The receiver removes one leading `.` from every line that has one and is not the terminator.
- An empty block is just `.\r\n`.

A body line that reads `.signature` crosses the wire as `..signature`:

```text
2e 2e 73 69 67 6e 61 74 75 72 65 0d 0a   ..signature\r\n     stuffed line
2e 0d 0a                                 .\r\n               end of block
```

**Pipelining.** A client may send several commands without waiting for the replies. The server must answer them in order and must not discard anything it has received. ([Section 3.5](https://www.rfc-editor.org/rfc/rfc3977#section-3.5).)

### Commands and replies

Keywords are case-insensitive; `group`, `Group` and `GROUP` are the same. So are the second words `READER`, `ACTIVE`, `NEWSGROUPS`, `OVERVIEW.FMT`, `HEADERS`, `MSGID` and `RANGE`, the token `GMT` and header field names. Group names are case-sensitive.

Replies that apply to every command:

| Reply | When |
|---|---|
| `403 Internal error` | The server cannot do what it should, such as read a stored article |
| `500 Unknown command` | An unknown keyword, including an empty line and the unimplemented `IHAVE`, `AUTHINFO` and `STARTTLS` |
| `501 Syntax error` | A known command with wrong, missing or extra arguments, or a line that breaks the [framing](#framing) rules |
| `503 Not supported` | A real `LIST` variant or `HDR` item that `gazette` does not provide |

The exact reply lines are fixed, so write them as shown. Where a reply has arguments, they are all that follows the code.

#### Greeting

Sent as soon as a connection is accepted.

| Reply | When |
|---|---|
| `200 <hostname> gazette ready, posting allowed` | Normal |
| `201 <hostname> gazette ready, posting prohibited` | The server runs with `--read-only` |
| `400 Server busy, try again later` | `max-clients` connections are already open; the server closes at once |

#### CAPABILITIES

`CAPABILITIES [keyword]`. The keyword is ignored. A keyword is a letter followed by at least two letters, digits, `.` or `-`; anything else is `501`.

```text
C: CAPABILITIES\r\n
S: 101 Capability list follows\r\n
S: VERSION 2\r\n
S: READER\r\n
S: POST\r\n
S: NEWNEWS\r\n
S: HDR\r\n
S: OVER MSGID\r\n
S: LIST ACTIVE NEWSGROUPS OVERVIEW.FMT HEADERS\r\n
S: IMPLEMENTATION gazette\r\n
S: .\r\n
```

With `--read-only` the `POST` line is left out. The lines are sent in this order.

#### MODE READER

Changes nothing. Replies `200 Posting allowed`, or `201 Posting prohibited` with `--read-only`. `MODE` with anything else is `501`.

```text
C: MODE READER\r\n
S: 200 Posting allowed\r\n
```

#### QUIT

```text
C: QUIT\r\n
S: 205 Closing connection\r\n
```

The server then closes. Anything received after `QUIT` is ignored.

#### HELP

```text
C: HELP\r\n
S: 100 Help text follows\r\n
S: ARTICLE [message-id|number]\r\n
S: ...one line per command; the wording is yours...\r\n
S: .\r\n
```

#### DATE

The server's clock in UTC, as `yyyymmddhhmmss`.

```text
C: DATE\r\n
S: 111 20261226090000\r\n
```

#### GROUP

`GROUP group`. Selects a group. The reply is `211 count low high group`.

```text
C: GROUP misc.test\r\n
S: 211 2 1 2 misc.test\r\n
C: GROUP no.such.group\r\n
S: 411 No such newsgroup\r\n
```

On success the group becomes the *current group* and the *current article number* becomes the low water mark, or *invalid* if the group is empty. After `411` neither changes. A name that no group could have is also `411`.

#### LISTGROUP

`LISTGROUP [group [range]]`. Selects a group like `GROUP` does (without an argument, the current group again) and lists the numbers of its articles, in order.

```text
C: LISTGROUP misc.test\r\n
S: 211 2 1 2 misc.test\r\n
S: 1\r\n
S: 2\r\n
S: .\r\n
C: LISTGROUP misc.test 2-\r\n
S: 211 2 1 2 misc.test\r\n
S: 2\r\n
S: .\r\n
```

| Reply | When |
|---|---|
| `211 count low high group` and a block | Success. The block may be empty |
| `411 No such newsgroup` | Unknown group |
| `412 No newsgroup selected` | No argument and no current group |
| `501 Syntax error` | A bad range |

The current article number is set to the first article of the group, even if the range does not include it. A range whose end is below its start holds nothing.

#### LAST and NEXT

Move the current article number to the nearest existing article below (`LAST`) or above (`NEXT`). No arguments.

```text
C: GROUP misc.test\r\n
S: 211 2 1 2 misc.test\r\n
C: NEXT\r\n
S: 223 2 <a2@example.com>\r\n
C: NEXT\r\n
S: 421 No next article\r\n
C: LAST\r\n
S: 223 1 <a1@example.com>\r\n
C: LAST\r\n
S: 422 No previous article\r\n
```

Checked in this order: no current group `412 No newsgroup selected`; current number invalid `420 Current article number is invalid`; nothing further `421` or `422`. A failure changes nothing.

#### ARTICLE, HEAD, BODY and STAT

```text
ARTICLE [message-id | number]
```

and the same for the other three. They differ only in what they send:

| Command | Success reply | Data block |
|---|---|---|
| `ARTICLE` | `220 number message-id` | Header lines, an empty line, the body |
| `HEAD` | `221 number message-id` | Header lines only, without the empty line |
| `BODY` | `222 number message-id` | Body only; empty if the body is empty |
| `STAT` | `223 number message-id` | None |

The article is sent exactly as stored, apart from dot-stuffing.

| Form | Which article | Current article number | Failures |
|---|---|---|---|
| `ARTICLE <id>` | By message-id, from any group | Unchanged. The reply number is always `0` | `430 No such article` |
| `ARTICLE 2` | By number in the current group | Becomes 2 on success | `412`, then `423 No article with that number` |
| `ARTICLE` | The current one | Unchanged | `412`, then `420` |

A message-id that starts with `<` but is malformed, or an argument that is neither a message-id nor a number of 1 to 16 digits, is `501`.

```text
C: ARTICLE <a1@example.com>\r\n
S: 220 0 <a1@example.com>\r\n
S: Path: news.example.com!not-for-mail\r\n
S: From: alice@example.com\r\n
S: Newsgroups: misc.test\r\n
S: Subject: First post\r\n
S: Message-ID: <a1@example.com>\r\n
S: Date: Sat, 26 Dec 2026 09:00:00 +0000\r\n
S: Xref: news.example.com misc.test:1\r\n
S: \r\n
S: Hello, news.\r\n
S: ..signature\r\n
S: .\r\n
C: HEAD 9\r\n
S: 423 No article with that number\r\n
C: BODY <nobody@example.com>\r\n
S: 430 No such article\r\n
C: STAT 1\r\n
S: 223 1 <a1@example.com>\r\n
```

#### POST

`POST` has two stages. ([Section 6.3.1](https://www.rfc-editor.org/rfc/rfc3977#section-6.3.1).)

| Stage | Reply | Meaning |
|---|---|---|
| 1 | `340 Send article` | Now send the article as a data block |
| 1 | `440 Posting not permitted` | `--read-only`. Send nothing |
| 2 | `240 Article received` | Stored; it can be read at once |
| 2 | `441 Posting failed: <reason>` | Nothing was stored |

`240` is sent only after the article is safely on disk. If the connection ends, or times out, before the terminating line, nothing is stored.

```text
C: POST\r\n
S: 340 Send article\r\n
C: From: alice@example.com\r\n
C: Newsgroups: misc.test\r\n
C: Subject: First post\r\n
C: Message-ID: <a1@example.com>\r\n
C: Date: Sat, 26 Dec 2026 09:00:00 +0000\r\n
C: \r\n
C: Hello, news.\r\n
C: ..signature\r\n
C: .\r\n
S: 240 Article received
```

**What the client sends** is a *proto-article*: header lines, one empty line, body lines. A header line is `name: content`: a name of printable ASCII characters other than `:`, then a colon and a space. A line that starts with SP or TAB continues the header above it (*folding*). Content may hold bytes above 127 and is passed on unchanged.

Refusals. If an article has more than one fault, any one of the matching reasons will do.

| Reason after `441 Posting failed: ` | Fault |
|---|---|
| `article too large` | More than `max-article-bytes`, counting CRLF and not counting stuffed dots |
| `line too long` | A line of more than 998 bytes, not counting CRLF or a stuffed dot |
| `illegal byte` | NUL, or a CR or LF that is not part of a CRLF |
| `bad header` | No empty line, no headers, a line that is not a header or a continuation, or a header with a continuation as its first line |
| `repeated header` | Two `From`, `Newsgroups`, `Subject`, `Message-ID`, `Date`, `Path` or `Injection-Date` fields |
| `forbidden header` | An `Xref` or `Injection-Info` field |
| `missing From`, `missing Newsgroups`, `missing Subject` | The field is absent, or holds only spaces and TABs |
| `bad Message-ID` | Present, but not a message-id with an `@` in it |
| `duplicate Message-ID` | An article with that id is stored |
| `bad Newsgroups` | An empty or malformed name, or more than 10 names |
| `unknown group` | A listed group does not exist |
| `group is read-only` | A listed group has status `n` |
| `storage error` | The article could not be written |

`Newsgroups` is a comma-separated list; SP and TAB around names are ignored, and a name listed twice counts once. (RFC 5537 lets a server accept a post if only one group exists. `gazette` requires all of them.)

Whatever goes wrong, the server reads up to the terminating line before it replies, so the rest of the article is never taken for commands. It must not keep more than `max-article-bytes` plus one line in memory while doing so.

**What the server stores** is the proto-article with these changes, and no others:

1. `Path` comes first. If the client sent one, the content becomes `<hostname>!` followed by the client's content; otherwise it is `<hostname>!not-for-mail`. The client's `Path` line does not stay where it was.
2. The other client header lines follow, unchanged and in order, folding included.
3. Then, each only if the client sent none:
   - `Message-ID: <unique@hostname>`, unique for all time, across restarts.
   - `Date:` the current time.
   - `Injection-Date:` the current time, **unless** the client sent both `Message-ID` and `Date`.
4. Then `Xref: <hostname> group:number [group:number ...]`, naming the groups in the order of `Newsgroups`.
5. The empty line and the body, unchanged.

Dates the server writes have exactly this form, in UTC, with two-digit days: `Sat, 26 Dec 2026 09:00:00 +0000`.

#### LIST ACTIVE

`LIST [ACTIVE [wildmat]]`. `LIST` alone means `LIST ACTIVE`. One line per group: `name high low status`, separated by one space. Note that high comes **before** low. Groups are sorted by name.

```text
C: LIST ACTIVE\r\n
S: 215 List follows\r\n
S: local.chat 0 1 n\r\n
S: misc.test 2 1 y\r\n
S: .\r\n
C: LIST ACTIVE misc.*\r\n
S: 215 List follows\r\n
S: misc.test 2 1 y\r\n
S: .\r\n
```

With `--read-only` the status still shows the group's own setting.

#### LIST NEWSGROUPS

`LIST NEWSGROUPS [wildmat]`. `name`, one TAB, description, sorted by name. Groups without a description are left out.

```text
C: LIST NEWSGROUPS\r\n
S: 215 List follows\r\n
S: misc.test\tGeneral testing\r\n
S: .\r\n
```

#### Other LIST forms

`LIST ACTIVE.TIMES` and `LIST DISTRIB.PATS`, with or without an argument, are `503`. Any other second word is `501`. `LIST OVERVIEW.FMT` with an argument is `501`.

#### Wildmats

A wildmat is a list of patterns separated by `,`. In a pattern `*` matches any number of characters (also none), `?` matches exactly one character, and every other character matches itself. A pattern must match the whole name. A pattern may be preceded by `!`, except the first. The **rightmost** pattern that matches decides: the name matches unless that pattern had `!`. If none matches, the name does not match. ([Section 4](https://www.rfc-editor.org/rfc/rfc3977#section-4).)

| Wildmat | `misc.test` | `misc.jobs` | `local.test` |
|---|---|---|---|
| `misc.*` | yes | yes | no |
| `*.test` | yes | no | yes |
| `misc.*,!*.test` | no | yes | no |
| `*,!misc.*,*.jobs` | no | yes | yes |
| `misc.?est` | yes | no | no |

An empty pattern, a first pattern with `!`, or any of `[ ] \ !` inside a pattern is `501`.

#### LIST OVERVIEW.FMT and OVER

The *overview* is one line of summary per article, so that a client can show a list without fetching every article.

```text
C: LIST OVERVIEW.FMT\r\n
S: 215 List follows\r\n
S: Subject:\r\n
S: From:\r\n
S: Date:\r\n
S: Message-ID:\r\n
S: References:\r\n
S: :bytes\r\n
S: :lines\r\n
S: Xref:full\r\n
S: .\r\n
```

`OVER [message-id | range]`. Each line has nine fields separated by TAB:

| # | Field | Content |
|---|---|---|
| 1 | number | Article number; `0` for the message-id form |
| 2 to 6 | `Subject`, `From`, `Date`, `Message-ID`, `References` | The content of the header, without name, colon and space; empty if absent |
| 7 | `:bytes` | Bytes of the whole stored article as `ARTICLE` sends it, counting CRLF as 2, without stuffed dots or the terminator |
| 8 | `:lines` | Number of body lines |
| 9 | `Xref:full` | The whole header line, `Xref: ...` |

In fields 2 to 6 and 9, folding is removed (delete the CRLFs), then every TAB becomes a space. If a header appears twice, the first counts.

```text
C: OVER 1-2\r\n
S: 224 Overview follows\r\n
S: 1\tFirst post\talice@example.com\tSat, 26 Dec 2026 09:00:00 +0000\t<a1@example.com>\t\t239\t2\tXref: news.example.com misc.test:1\r\n
S: 2\tRe: First post\tbob@example.org\tSat, 26 Dec 2026 09:05:00 +0000\t<a2@example.com>\t<a1@example.com>\t256\t1\tXref: news.example.com misc.test:2\r\n
S: .\r\n
```

| Reply | When |
|---|---|
| `224 Overview follows` and a block | Success |
| `430 No such article` | Message-id form, unknown id |
| `412 No newsgroup selected` | Range or no argument, no current group |
| `423 No articles in that range` | Range with no article in it |
| `420 Current article number is invalid` | No argument, invalid current number |

`OVER` never changes the current article number.

#### LIST HEADERS and HDR

`HDR field [message-id | range]` returns one header, or one item of metadata, for each article: `number content`, with one space. `field` is a header name without its colon, or `:bytes` or `:lines`. Any other name starting with `:` is `503`; a name containing `:` anywhere else is `501`. A header that is absent gives the number followed by one space. The content is unfolded and TABs become spaces, as in `OVER`. Failures are the same as for `OVER`.

```text
C: HDR Subject 1-2\r\n
S: 225 Headers follow\r\n
S: 1 First post\r\n
S: 2 Re: First post\r\n
S: .\r\n
C: HDR references <a1@example.com>\r\n
S: 225 Headers follow\r\n
S: 0 \r\n
S: .\r\n
C: HDR :lines 1\r\n
S: 225 Headers follow\r\n
S: 1 2\r\n
S: .\r\n
```

`LIST HEADERS [MSGID|RANGE]` lists what `HDR` accepts. A single `:` means "any header". The argument changes nothing; any other argument is `501`.

```text
C: LIST HEADERS\r\n
S: 215 List follows\r\n
S: :\r\n
S: :bytes\r\n
S: :lines\r\n
S: .\r\n
```

#### NEWGROUPS and NEWNEWS

```text
NEWGROUPS date time [GMT]
NEWNEWS wildmat date time [GMT]
```

`date` is `yyyymmdd` or `yymmdd`, `time` is `hhmmss`. A two-digit year `yy` belongs to the current century if `yy` is not greater than the current year's last two digits, otherwise to the previous one. The date must exist; seconds may be 60. Without `GMT` the time is in the server's local zone, which `gazette` defines to be UTC, so both forms mean the same.

`NEWGROUPS` lists, in `LIST ACTIVE` format and sorted by name, the groups created **at or after** that time. `NEWNEWS` lists, once each and in order of arrival, the message-ids of articles that arrived at or after that time in at least one group matching the wildmat.

```text
C: NEWGROUPS 20261201 000000 GMT\r\n
S: 231 New groups follow\r\n
S: local.chat 0 1 n\r\n
S: misc.test 2 1 y\r\n
S: .\r\n
C: NEWNEWS misc.* 20261226 000000 GMT\r\n
S: 230 New articles follow\r\n
S: <a1@example.com>\r\n
S: <a2@example.com>\r\n
S: .\r\n
C: NEWNEWS * 20990101 000000\r\n
S: 230 New articles follow\r\n
S: .\r\n
```

A bad date, time or wildmat, or a token other than `GMT` at the end, is `501`.

### States

A session has two values, and a third while posting.

| Value | At start | Set by |
|---|---|---|
| Current group | invalid | Successful `GROUP` or `LISTGROUP` |
| Current article number | invalid | `GROUP`, `LISTGROUP`, `LAST`, `NEXT`, and `ARTICLE`, `HEAD`, `BODY` or `STAT` with a number |

| State | Accepts | On anything else |
|---|---|---|
| Ready, no group | Every command | `ARTICLE` and friends by number, `LAST`, `NEXT`, `OVER`, `HDR` by number: `412` |
| Ready, group selected, number invalid | Every command | Commands using the current article: `420` |
| Ready, group and number valid | Every command | |
| Receiving an article (after `340`) | Lines of the block | Everything is article text, including words that look like commands |

`remove` and `group add` cannot run while `serve` holds the lock, so no article disappears during a session.

### Timing

- A session that sends nothing for `timeout` seconds is closed **without a reply** ([section 3.1](https://www.rfc-editor.org/rfc/rfc3977#section-3.1)). Any command, or any part of an article, restarts the wait.
- A client that does not read is closed once a write has waited `timeout` seconds.
- RFC 3977 asks for at least three minutes; values below 180 are meant for testing.
- There are no retransmissions or keepalives: TCP delivers in order.

### Example session

```text
S: 200 news.example.com gazette ready, posting allowed\r\n
C: CAPABILITIES\r\n
S: 101 Capability list follows\r\n
S: VERSION 2\r\n
S: READER\r\n
S: POST\r\n
S: NEWNEWS\r\n
S: HDR\r\n
S: OVER MSGID\r\n
S: LIST ACTIVE NEWSGROUPS OVERVIEW.FMT HEADERS\r\n
S: IMPLEMENTATION gazette\r\n
S: .\r\n
C: LIST ACTIVE\r\n
S: 215 List follows\r\n
S: misc.test 0 1 y\r\n
S: .\r\n
C: GROUP misc.test\r\n
S: 211 0 1 0 misc.test\r\n
C: ARTICLE\r\n
S: 420 Current article number is invalid\r\n
C: POST\r\n
S: 340 Send article\r\n
C: From: alice@example.com\r\n
C: Newsgroups: misc.test\r\n
C: Subject: First post\r\n
C: Message-ID: <a1@example.com>\r\n
C: Date: Sat, 26 Dec 2026 09:00:00 +0000\r\n
C: \r\n
C: Hello, news.\r\n
C: ..signature\r\n
C: .\r\n
S: 240 Article received\r\n
C: GROUP misc.test\r\n
S: 211 1 1 1 misc.test\r\n
C: BODY\r\n
S: 222 1 <a1@example.com>\r\n
S: Hello, news.\r\n
S: ..signature\r\n
S: .\r\n
C: QUIT\r\n
S: 205 Closing connection\r\n
(server closes)
```

### Error and edge-case examples

Malformed and out-of-state input:

```text
C: MAIL\r\n                      S: 500 Unknown command
C: \r\n                          S: 500 Unknown command
C: GROUP\r\n                     S: 501 Syntax error
C: HEAD 1 2\r\n                  S: 501 Syntax error
C: ARTICLE a@example.com\r\n     S: 501 Syntax error
C: NEXT\r\n   (no group yet)     S: 412 No newsgroup selected
C: DATE\nDATE\r\n                S: 501 Syntax error      (one line, one reply)
```

An over-long command: 600 bytes of `a`, then CRLF, gets a single `501 Syntax error`, and the next line is read normally.

A refused article. The whole block is consumed; `DATE` here is article text:

```text
C: POST\r\n
S: 340 Send article\r\n
C: Newsgroups: misc.test\r\n
C: Subject: no sender\r\n
C: \r\n
C: DATE\r\n
C: .\r\n
S: 441 Posting failed: missing From\r\n
```

A truncated article: the client sends `POST`, part of an article, and closes. Nothing is stored and no number is used.

One command split across three reads, answered once when the CRLF arrives:

```text
C: GR
C: OUP misc.test\r
C: \n
S: 211 0 1 0 misc.test\r\n
```

Several commands in one read, answered in order:

```text
C: GROUP misc.test\r\nSTAT\r\nQUIT\r\n
S: 211 1 1 1 misc.test\r\n223 1 <a1@example.com>\r\n205 Closing connection\r\n
```

## Behavior

1. **R1** `--help` lists the commands `serve`, `group` and `remove`; `--version` prints the name and version.
2. **R2** `serve` creates the spool if needed, listens, and logs `listening on <address>:<port>` with the port actually bound. Failing to bind or to use the spool is exit status 1.
3. **R3** Each connection gets the [greeting](#greeting). `QUIT` is answered and the connection closed.
4. **R4** `CAPABILITIES`, `MODE READER`, `HELP` and `DATE` reply as specified.
5. **R5** Command lines follow the [framing](#framing) rules, whether split across reads or sent together. Unknown commands get `500`, bad syntax `501`.
6. **R6** Many clients are served at once, at most `max-clients`; one more gets `400`.
7. **R7** `group add` creates a group with the given description and status, and rejects bad or existing names. `group list` prints the format above.
8. **R8** `LIST`, `LIST ACTIVE`, `LIST NEWSGROUPS` and the unsupported `LIST` forms reply as specified.
9. **R9** `GROUP` and `LISTGROUP` select a group and report count, low and high.
10. **R10** `ARTICLE`, `HEAD`, `BODY`, `STAT`, `LAST` and `NEXT` follow the current group and number rules and their failure replies.
11. **R11** `POST` accepts a valid article, adds only the header fields listed, and makes it readable by number and message-id, in every listed group.
12. **R12** `POST` refuses every fault in the table, stores nothing for it, and keeps the session in step.
13. **R13** Dot-stuffing is undone on the way in and applied on the way out.
14. **R14** `OVER` and `LIST OVERVIEW.FMT` reply as specified.
15. **R15** `HDR` and `LIST HEADERS` reply as specified.
16. **R16** Wildmats work as described, and `NEWGROUPS` and `NEWNEWS` select by time.
17. **R17** Groups, articles, numbers and arrival times survive a restart.
18. **R18** `remove` deletes an article from all its groups; its numbers are not reused.
19. **R19** Commands that change the spool hold its lock.
20. **R20** Numbers and message-ids stay unique when several clients post at once.
21. **R21** Idle sessions are closed after `timeout` seconds. Ctrl-C closes all sessions and exits with status 0.
22. **R22** Settings come from flags, environment, file and defaults in that order.
23. **R23** With `--read-only`, the greeting is `201`, `POST` is `440` and `CAPABILITIES` omits `POST`.

## Limits and timeouts

| Thing | Limit |
|---|---|
| Command line | 512 bytes with CRLF |
| Article line | 998 bytes without CRLF |
| Article | `max-article-bytes` |
| Group name / description | 100 / 200 bytes |
| Message-id | 3 to 250 bytes |
| Groups per article | 10 |
| Sessions | `max-clients` |
| Waiting for input, or for a write | `timeout` |

On Ctrl-C the server stops accepting, lets an article that has been fully received finish being stored, closes every connection and exits. RFC 3977 would have it send `400` to the next command first; `gazette` closes without one.

## Errors and exit codes

| Code | Meaning |
|---|---|
| 0 | Success, including a server stopped with Ctrl-C |
| 1 | Cannot bind, cannot use or lock the spool, group exists, no such article, or another runtime failure |
| 2 | Bad flag, environment value, configuration file, group name, description or message-id |

Errors are one line on stderr that names what went wrong. Nothing from the network is logged without escaping.

## Acceptance criteria

- Every requirement above holds, and all harness stages pass.
- A standard NNTP client, such as Python's `nntplib` (in the standard library up to Python 3.12), can list groups, post, read the overview and fetch an article.
- No input makes the program panic, grow without bound, or write outside the spool.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` pass, and there are unit tests for parsing and integration tests over loopback.
