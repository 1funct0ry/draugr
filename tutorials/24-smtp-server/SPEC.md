# 24. SMTP server: specification

## Scope

You build one program, `postbox`, an SMTP server that accepts mail for your own domains and stores each message in a **spool**: a folder with one subfolder per mailbox. It can also list the stored messages and print one of them. [Tutorial 25](https://github.com/1funct0ry/draugr/blob/main/ROADMAP.md) serves the same spool over POP3.

| Document | Defines |
|---|---|
| [RFC 5321](https://www.rfc-editor.org/rfc/rfc5321), updated by [RFC 7504](https://www.rfc-editor.org/rfc/rfc7504) | SMTP: commands, replies, the envelope, trace lines, limits |
| [RFC 5322](https://www.rfc-editor.org/rfc/rfc5322) | The message itself: header fields, folding, dates |
| [RFC 1870](https://www.rfc-editor.org/rfc/rfc1870) | The `SIZE` extension |
| [RFC 2920](https://www.rfc-editor.org/rfc/rfc2920) | The `PIPELINING` extension |
| [RFC 6152](https://www.rfc-editor.org/rfc/rfc6152) | The `8BITMIME` extension |

**Implemented:** `EHLO`, `HELO`, `MAIL`, `RCPT`, `DATA`, `RSET`, `NOOP`, `VRFY`, `HELP`, `QUIT`; the three extensions above; dot-stuffing; `Return-Path` and `Received` trace lines; limits, timeouts and loop detection.

**Left out:**

- **Sending mail onward.** `postbox` only makes *final delivery* to its own domains. There is no relaying, no outgoing queue, no DNS MX lookup, and no bounce messages.
- **TLS** (`STARTTLS`, [RFC 3207](https://www.rfc-editor.org/rfc/rfc3207)) and **authentication** ([RFC 4954](https://www.rfc-editor.org/rfc/rfc4954)). Everything crosses the network in clear text and anyone who can connect can send mail to your mailboxes. Keep it on `127.0.0.1` or on a network you trust. Do not expose it to the Internet.
- **Spam and forgery checks** (SPF, DKIM, DMARC). The sender address is whatever the client says it is.
- `EXPN` (answered with `502`), enhanced status codes ([RFC 2034](https://www.rfc-editor.org/rfc/rfc2034)), delivery status notifications, `SMTPUTF8`, `CHUNKING`.
- The meaning of MIME. A message body is bytes to be kept, not read.

## Command line

```text
postbox serve [--host <HOST>] [--port <PORT>] [--hostname <NAME>]
              [--domain <DOMAIN>]... [--user <NAME>]... [--spool <DIR>]
              [--max-size <BYTES>] [--max-recipients <N>]
              [--max-clients <N>] [--timeout <SECS>] [--config <FILE>]
postbox list  [--spool <DIR>] [--config <FILE>] [MAILBOX]
postbox show  [--spool <DIR>] [--config <FILE>] [--original] <MAILBOX> <NUMBER>
postbox --help | --version
```

| Command | Effect |
|---|---|
| `serve` | Accept mail until Ctrl-C |
| `list` | Print one line for each stored message, or for those of one `MAILBOX` |
| `show` | Write one stored message to standard output |

| Flag | Environment variable | Default | Allowed |
|---|---|---|---|
| `--host` | `POSTBOX_HOST` | `127.0.0.1` | IP address or host name |
| `--port` | `POSTBOX_PORT` | `2525` | 0 to 65535, where 0 lets the system choose |
| `--hostname` | `POSTBOX_HOSTNAME` | `localhost` | a [domain name](#addresses); the name the server gives itself |
| `--domain` | `POSTBOX_DOMAIN` (comma separated) | the host name | domain names whose mail is accepted; repeatable |
| `--user` | `POSTBOX_USER` (comma separated) | none, meaning any | [mailbox names](#mailbox-names) that exist; repeatable |
| `--spool` | `POSTBOX_SPOOL` | `spool` | a folder |
| `--max-size` | `POSTBOX_MAX_SIZE` | `10485760` | 65536 to 104857600 bytes |
| `--max-recipients` | `POSTBOX_MAX_RECIPIENTS` | `100` | 100 to 1000 |
| `--max-clients` | `POSTBOX_MAX_CLIENTS` | `64` | 1 to 1024 |
| `--timeout` | `POSTBOX_TIMEOUT` | `300` | 1 to 3600 seconds |

`--spool` and `--config` (or `POSTBOX_CONFIG`) are accepted by all three commands.

`serve` writes nothing to standard output. Logs and error messages go to stderr. `RUST_LOG` controls logging; without it the level is `info` for `serve` and `warn` for the others.

## Configuration

`--config` names a TOML file. No file is read unless one is named. A named file that cannot be read is an error.

```toml
# postbox.toml
host = "127.0.0.1"
port = 2525
hostname = "mail.example.com"
domains = ["example.com", "example.net"]
users = ["alice", "bob"]
spool = "spool"
max_size = 10485760
max_recipients = 100
max_clients = 64
timeout = 300
```

Every key is optional. An unknown key, a value of the wrong type, or a value that is not allowed is an error, even for a key the command does not use. An empty `domains` list is an error; an empty `users` list means any user.

For each setting, the first of these that is present wins: **flag, environment variable, configuration file, default**. A list is taken whole from one source: a `--domain` flag replaces the file's list, it does not add to it.

## Protocol

### Overview

An SMTP **client** (a mail program, or another mail server) delivers messages to a **server**. It runs over TCP. The standard port for server-to-server mail is 25, which needs administrator rights on most systems, so `postbox` listens on **2525**.

The **server speaks first**, with a `220` greeting. After that the client sends one command line at a time and the server answers each command with exactly one reply. A session looks like this:

1. The client says hello (`EHLO`).
2. It performs zero or more **mail transactions**: `MAIL` (who it is from), one or more `RCPT` (who it is for), `DATA` (the message).
3. It says `QUIT`, and the server answers and closes.

The addresses given in `MAIL` and `RCPT` are the **envelope**. They decide where mail goes and where failures are reported. The `From:` and `To:` lines inside the message are only text for people to read, and may say something quite different. The server never looks at them to decide where to deliver.

### Message format

#### Command lines

```abnf
command-line = verb [ SP argument ] *WSP CRLF
verb         = 1*ALPHA
```

The verb is case-insensitive: `quit`, `Quit` and `QUIT` are the same. Spaces and tabs before the CRLF are ignored. `MAIL` and `RCPT` take their keyword (`FROM:` or `TO:`, also case-insensitive) right after one space, with **no space on either side of the colon**.

A command line may hold only printable US-ASCII, spaces and tabs. A line with any other byte, including a lone CR or LF, is answered `500`.

#### Replies

```abnf
reply      = *( code "-" text CRLF ) code SP text CRLF
code       = 3DIGIT
```

A reply of several lines repeats the code, with `-` after it on every line except the last. The first digit says what happened: `2` success, `3` send more, `4` temporary failure (try again later), `5` permanent failure (do not).

#### Addresses

```abnf
reverse-path = "<>" / path
forward-path = path / "<postmaster>"
path         = "<" [ source-route ":" ] mailbox ">"
source-route = "@" domain *( "," "@" domain )
mailbox      = local-part "@" ( domain / address-literal )
local-part   = dot-string / quoted-string
dot-string   = atom *( "." atom )
atom         = 1*atext          ; letters, digits, and !#$%&'*+-/=?^_`{|}~
quoted-string = DQUOTE *( qtext / "\" %d32-126 ) DQUOTE
qtext        = %d32-33 / %d35-91 / %d93-126
domain       = label *( "." label )
label        = letter-or-digit [ *( letter-or-digit / "-" ) letter-or-digit ]
address-literal = "[" 1*( %d33-90 / %d94-126 ) "]"
```

- A local part is at most **64** bytes, a domain at most **255**, and a whole path, with its angle brackets, at most **256**. Longer is a syntax error (`501`).
- A quoted local part may contain spaces, `>` and `@`: `<"a > b"@example.com>` is one path. `<"alice"@x>` and `<alice@x>` name the same mailbox.
- A **source route** (`<@a.example,@b.example:alice@example.com>`) is an old way to say how to get there. It is accepted and thrown away.
- `<>`, the **null reverse-path**, is the sender of bounce messages. It must be accepted.
- `<postmaster>`, with no domain and in any case, is valid in `RCPT` only and means the postmaster of the first configured domain.
- Address literals are checked only for their brackets and characters.

#### Mailbox names

The **mailbox name** of a recipient is its local part with any quoting removed, in lower case. It is valid if it is 1 to 64 bytes of `a`-`z`, `0`-`9`, `.`, `_`, `+` and `-`, does not start or end with `.`, and does not contain `..`. SMTP allows far more (for example `/`), but this server has no such mailboxes.

RFC 5321 section 2.4 says local parts are case-sensitive to everyone except the server that delivers them. This server is that server, and it ignores case. Domains are always compared without case.

#### The message

What follows `DATA` is an [RFC 5322](https://www.rfc-editor.org/rfc/rfc5322) message: **header fields**, an empty line, and a **body**. A header field is `Name: value`. A long value is **folded** over several lines: a line that starts with a space or tab continues the field above. To **unfold**, remove each CRLF that is followed by a space or tab (section 2.2.3). Field names are case-insensitive. The header section ends at the first empty line.

The server does not reject a message for having a poor or missing header (RFC 5321 section 3.3). Bytes above 127 are kept as they are.

### Framing

Every line, in both directions, ends with **CRLF** (`0D 0A`). A lone LF or a lone CR **does not end a line**, and a server must not treat it as if it did (RFC 5321 sections 2.3.8 and 4.1.1.4).

| Unit | Ends at | Longest | Longer |
|---|---|---|---|
| Command line | CRLF | 512 bytes with CRLF | read through its CRLF, throw away, reply `500 Line too long` once |
| Data line | CRLF | 1000 bytes with CRLF, not counting a stuffed dot | the message is refused, `554`, after its end |
| Message | a line holding only `.` | `max-size` bytes | refused, `552`, after its end |

A server never keeps more of a line than its limit in memory.

#### Dot-stuffing

The message ends at a line that holds only a dot, so a message needs a way to contain such a line. The client adds one `.` in front of **every** line that starts with `.`. The server, for each line after `354`:

- if the line is exactly `.`, the message is over;
- otherwise, if it starts with `.`, remove that one dot;
- and keep the line with its CRLF.

The CRLF before the final dot ends the last line of the message, so it is part of the message. `.` as the very first line is an empty message.

| On the wire | Stored |
|---|---|
| `Hello\r\n` | `Hello\r\n` |
| `..\r\n` | `.\r\n` |
| `..profile\r\n` | `.profile\r\n` |
| `.x\r\n` | `x\r\n` |
| `.\r\n` | end of message |

#### Bare CR and LF, and SMTP smuggling

Suppose one server treats `LF . LF` as the end of a message and the next does not. An attacker can then hide a second `MAIL ... DATA` inside one message, and a server further along runs it as real commands. This is **SMTP smuggling**.

`postbox` ends a message only at `CRLF . CRLF`. If any data line contains a CR or LF that is not part of the line's ending CRLF, the server goes on reading to the real end and then refuses the whole message with `554`. Nothing is stored, and whatever looked like commands inside it is never run.

### Commands and replies

Reply texts are fixed. `<host>` is the configured host name.

| Reply | Sent when |
|---|---|
| `220 <host> ESMTP postbox` | A connection is accepted |
| `214 Commands: EHLO HELO MAIL RCPT DATA RSET NOOP VRFY HELP QUIT` | `HELP` |
| `221 <host> Closing connection` | `QUIT` |
| `250 <host>` | `HELO` |
| `250 OK` | `MAIL`, `RCPT`, `RSET`, `NOOP` |
| `250 OK: message delivered` | The message was stored for every recipient |
| `252 Cannot verify user, will accept message` | `VRFY` |
| `354 End data with <CRLF>.<CRLF>` | `DATA` is accepted |
| `421 <host> Too many connections` | `max-clients` sessions are open; then close |
| `421 <host> Timeout, closing connection` | A line did not arrive in time; then close |
| `421 <host> Service shutting down` | Ctrl-C; then close |
| `451 Local error in processing` | The message could not be stored |
| `452 Too many recipients` | `max-recipients` are already accepted |
| `500 Command not recognized` | Unknown verb, empty line, or forbidden byte |
| `500 Line too long` | A command line over 512 bytes |
| `501 Syntax error in parameters` | The arguments do not fit the grammar |
| `502 Command not implemented` | `EXPN` |
| `503 Bad sequence of commands` | A command that does not fit the [state](#states) |
| `550 Relaying denied` | The recipient's domain is not ours |
| `550 No such user` | The domain is ours, the mailbox is not |
| `552 Message exceeds maximum size` | Declared or actual size over `max-size` |
| `554 No valid recipients` | `DATA` after `MAIL` with no accepted `RCPT` |
| `554 Bare CR or LF in message` | See [above](#bare-cr-and-lf-and-smtp-smuggling) |
| `554 Line too long in message` | A data line over 1000 bytes |
| `554 Too many Received headers` | 100 or more: the message is going in circles |
| `555 Parameter not recognized` | An unknown `MAIL` or `RCPT` parameter |

#### `EHLO` and `HELO`

```text
EHLO <client-name>
HELO <client-name>
```

The client introduces itself. The name is the **first word** of the argument; anything after a space is ignored. It must be 1 to 255 bytes of letters, digits and `.-_:[]` (so that a domain name or an address literal fits, and nothing that could forge a header). Otherwise, or if missing: `501`. The server never refuses a name because it does not match the client's address.

`EHLO` is answered with the server's name and the extensions it offers, in this order, with `10485760` replaced by `max-size`:

```text
C: EHLO client.example.org\r\n
S: 250-mail.example.com\r\n
S: 250-SIZE 10485760\r\n
S: 250-8BITMIME\r\n
S: 250-PIPELINING\r\n
S: 250 HELP\r\n
```

`HELO` gets one line and no extensions:

```text
C: HELO client.example.org\r\n
S: 250 mail.example.com\r\n
```

Either one, sent again at any time, throws away the current transaction. A rejected one changes nothing.

#### `MAIL`

```text
MAIL FROM:<reverse-path>[ SIZE=<n>][ BODY=7BIT|8BITMIME]
```

Starts a transaction. Any sender domain is accepted. Parameter names and `BODY` values are case-insensitive.

- `SIZE` is 1 to 20 digits: the client's estimate of the message size. Larger than `max-size`, even too large for your integer type: `552`, and no transaction starts.
- `BODY` only declares what the message holds; this server keeps all bytes either way.
- Any other parameter: `555`. The same parameter twice, or a bad value: `501`.

```text
C: MAIL FROM:<bob@example.org> SIZE=120\r\n
S: 250 OK\r\n
C: MAIL FROM:<carol@example.org>\r\n
S: 503 Bad sequence of commands\r\n
```

#### `RCPT`

```text
RCPT TO:<forward-path>
```

Adds a recipient. No parameters are supported: any is `555`. The checks, in order:

1. the syntax (`501`), then parameters (`555`);
2. the recipient count: already `max-recipients` accepted → `452`;
3. the domain is one of `domains`, else `550 Relaying denied`;
4. the [mailbox name](#mailbox-names) is valid and, if `users` is not empty, is one of them, else `550 No such user`. `postmaster` always exists in every domain.

A refused recipient leaves the others in place. The same recipient twice is accepted twice, counts twice, and gets **one** copy.

```text
C: RCPT TO:<alice@example.com>\r\n
S: 250 OK\r\n
C: RCPT TO:<alice@elsewhere.org>\r\n
S: 550 Relaying denied\r\n
C: RCPT TO:<nobody@example.com>\r\n
S: 550 No such user\r\n
```

A server that accepts mail for any domain and passes it on is an **open relay**, and spammers find it within hours. `postbox` relays nothing.

#### `DATA`

```text
DATA
```

With at least one recipient, the server answers `354`, and reads the message as in [Framing](#framing). After the final dot it sends exactly one reply and the transaction is over, whether it succeeded or not.

If several things are wrong with a message, the reply is for the first in this list: bare CR or LF, line too long, size, `Received` count, storage.

`max-size` counts the message after dot-unstuffing, CRLFs included and the final dot line excluded. Exactly `max-size` bytes is accepted. The `Received` count looks at header fields named `Received` in the message as the client sent it: 99 are accepted, 100 are refused.

```text
C: DATA\r\n
S: 354 End data with <CRLF>.<CRLF>\r\n
C: Subject: hi\r\n
C: \r\n
C: ..and that's all\r\n
C: .\r\n
S: 250 OK: message delivered\r\n
```

#### `RSET`, `NOOP`, `VRFY`, `HELP`, `EXPN`, `QUIT`

These are allowed in every state, even before `EHLO`.

| Command | Argument | Effect | Reply |
|---|---|---|---|
| `RSET` | none, else `501` | Throws away the transaction | `250 OK` |
| `NOOP` | anything, ignored | Nothing | `250 OK` |
| `VRFY <string>` | required, else `501` | Nothing. It does not say whether the user exists | `252 ...` |
| `HELP [<string>]` | ignored | Nothing | `214 ...` |
| `EXPN <string>` | ignored | Nothing | `502 ...` |
| `QUIT` | none, else `501` | Ends the session; anything the client sent after it is ignored | `221 ...`, close |

```text
C: VRFY alice\r\n
S: 252 Cannot verify user, will accept message\r\n
C: EXPN staff\r\n
S: 502 Command not implemented\r\n
C: HELP\r\n
S: 214 Commands: EHLO HELO MAIL RCPT DATA RSET NOOP VRFY HELP QUIT\r\n
C: NOOP\r\n
S: 250 OK\r\n
C: RSET\r\n
S: 250 OK\r\n
C: TURN\r\n
S: 500 Command not recognized\r\n
C: QUIT now\r\n
S: 501 Syntax error in parameters\r\n
C: QUIT\r\n
S: 221 mail.example.com Closing connection\r\n
```

### States

| State | Reached by | `EHLO`/`HELO` | `MAIL` | `RCPT` | `DATA` | `RSET` |
|---|---|---|---|---|---|---|
| Start | connecting | → Ready | `503` | `503` | `503` | stays |
| Ready | hello, `RSET`, end of data | → Ready | → Mail | `503` | `503` | → Ready |
| Mail | `MAIL` | → Ready | `503` | → Rcpt if accepted | `554` | → Ready |
| Rcpt | accepted `RCPT` | → Ready | `503` | stays | `354`, then Ready | → Ready |

`RSET` before any hello leaves the session in Start. The state is checked **before** the arguments: `MAIL` in the wrong state is `503` whatever follows it. A command answered with any `4` or `5` reply changes nothing, except that the reply after the final dot always ends the transaction.

### Pipelining

Because the server offers `PIPELINING`, a client may send several commands without waiting:

```text
C: MAIL FROM:<bob@example.org>\r\nRCPT TO:<alice@example.com>\r\nDATA\r\n
S: 250 OK\r\n
S: 250 OK\r\n
S: 354 End data with <CRLF>.<CRLF>\r\n
```

The server answers every command, in order, and must never discard input it has read but not yet used (RFC 2920 section 3.2). It must also never sit on a reply while waiting for more input. Message data may be followed, in the same packet, by the next command.

### Timing

- Each time the server starts waiting for a line, command or data, the client has `timeout` seconds to **complete** it. Bytes that do not complete a line do not restart the clock. Then: `421`, close, and the transaction is thrown away.
- Each write to the client has `timeout` seconds too.
- RFC 5321 section 4.5.3.2.7 asks a server to wait at least 5 minutes, hence the default.

### The spool

```text
spool/
  tmp/                      messages being written
  alice@example.com/        one folder for each mailbox that has mail
    1.eml
    2.eml
  postmaster@example.com/
    1.eml
```

A mailbox folder is named `<mailbox-name>@<domain>`, both in lower case. A new message gets the number **one more than the highest** `<number>.eml` there, or 1. Other files in the folder are ignored.

A file holds two trace fields added by the server, then the message exactly as received after dot-unstuffing:

```text
Return-Path: <bob@example.org>\r\n
Received: from client.example.org ([127.0.0.1])\r\n
\tby mail.example.com with ESMTP; Sat, 26 Dec 2026 09:00:00 +0000\r\n
Subject: hi\r\n
\r\n
.and that's all\r\n
```

- `Return-Path` holds the reverse-path: `<>` or `<mailbox>`, without source route, otherwise as the client wrote it (RFC 5321 section 4.4).
- `Received` is folded as shown (the second line starts with one tab). The name after `from` is the client's `EHLO` or `HELO` name; in brackets is its real address, written `[IPv6:::1]` for IPv6. `with` is `ESMTP` after `EHLO` and `SMTP` after `HELO`. The date is the time of receipt in RFC 5322 form, with a numeric zone.
- A `Return-Path` already in the message is left where it is.

**Delivery is all or nothing.** The reply `250` means the server has taken over responsibility for the message. So:

- Before `250`, each recipient's file is complete and flushed to disk.
- A file under its final name is never partly written, and an existing file is never overwritten, even when many sessions deliver to one mailbox at once.
- If the message cannot be stored for every recipient, it is stored for none: remove what was already placed and reply `451`.
- `tmp/` is empty again after each transaction.

`serve` creates the spool and `tmp/` at startup. It creates a mailbox folder when its first message arrives.

### `list` and `show`

`list` prints one line per message, fields separated by a **tab**, sorted by mailbox name and then by number (2 before 10):

```text
alice@example.com	1	32	<bob@example.org>	hi
```

| Field | Meaning |
|---|---|
| mailbox | the folder name |
| number | the file name without `.eml` |
| size | bytes of the message **without** the two added trace fields |
| sender | the value of the added `Return-Path`; `-` if the file does not start with one |
| subject | the first `Subject` field, unfolded, with leading and trailing spaces and tabs removed; `-` if there is none or it is empty |

In sender and subject, a tab is shown as a space, every other control character as `?`, and bytes that are not UTF-8 as `U+FFFD`, so a message cannot send escape codes to your terminal or add a field to the line. Encoded words such as `=?utf-8?...?=` are shown as they are.

Only folders in the spool whose names are a mailbox name, `@` and a domain are listed, and in them only files named `<number>.eml`; everything else, `tmp` included, is ignored. A missing spool folder is an error. An empty one prints nothing.

`show` writes the file's bytes unchanged. With `--original` it leaves out the first field if it is `Return-Path`, then the next if it is `Received` (folded lines included), giving back the message as the client sent it.

`MAILBOX` is `name@domain`, and is turned to lower case. One that is not a valid mailbox name and domain is a usage error: it must never become a path outside the spool.

### Example session

A complete session, byte for byte. `\r\n` and `\t` mark the invisible bytes.

```text
S: 220 mail.example.com ESMTP postbox\r\n
C: EHLO client.example.org\r\n
S: 250-mail.example.com\r\n
S: 250-SIZE 10485760\r\n
S: 250-8BITMIME\r\n
S: 250-PIPELINING\r\n
S: 250 HELP\r\n
C: MAIL FROM:<bob@example.org>\r\n
S: 250 OK\r\n
C: RCPT TO:<alice@example.com>\r\n
S: 250 OK\r\n
C: RCPT TO:<postmaster@example.com>\r\n
S: 250 OK\r\n
C: DATA\r\n
S: 354 End data with <CRLF>.<CRLF>\r\n
C: From: Bob <bob@example.org>\r\n
C: To: alice@example.com\r\n
C: Subject: a folded\r\n
C: \tsubject\r\n
C: \r\n
C: A line, then a dot:\r\n
C: ..\r\n
C: .\r\n
S: 250 OK: message delivered\r\n
C: QUIT\r\n
S: 221 mail.example.com Closing connection\r\n
(server closes)
```

`alice@example.com/1.eml` and `postmaster@example.com/1.eml` now each hold the trace fields followed by the message, ending `A line, then a dot:\r\n.\r\n`.

### Error and edge-case examples

**Out of order.**

```text
C: MAIL FROM:<bob@example.org>\r\n          (before EHLO)
S: 503 Bad sequence of commands\r\n
C: EHLO client.example.org\r\n
S: 250-... 250 HELP\r\n
C: DATA\r\n
S: 503 Bad sequence of commands\r\n
C: MAIL FROM:<bob@example.org>\r\n
S: 250 OK\r\n
C: DATA\r\n
S: 554 No valid recipients\r\n
```

**Bad arguments.**

```text
C: EHLO\r\n
S: 501 Syntax error in parameters\r\n
C: MAIL FROM: <bob@example.org>\r\n         (space after the colon)
S: 501 Syntax error in parameters\r\n
C: MAIL FROM:bob@example.org\r\n            (no angle brackets)
S: 501 Syntax error in parameters\r\n
C: MAIL FROM:<bob@example.org> RET=FULL\r\n
S: 555 Parameter not recognized\r\n
C: MAIL FROM:<bob@example.org> SIZE=999999999\r\n
S: 552 Message exceeds maximum size\r\n
```

**Smuggling attempt.** The client sends a bare `LF . LF`, followed by what looks like a second transaction. It is all one message, and it is refused:

```text
C: DATA\r\n
S: 354 End data with <CRLF>.<CRLF>\r\n
C: Subject: one\r\n\r\nhello\n.\nMAIL FROM:<mallory@example.org>\r\n
C: .\r\n
S: 554 Bare CR or LF in message\r\n
```

**Split delivery.** However the bytes are cut, this is one command and gets one reply, even if the cut falls between CR and LF:

```text
C: NO
C: OP\r
C: \n
S: 250 OK\r\n
```

The same holds for the end of a message: `...\r\n.` in one packet and `\r\n` in the next.

**Several messages in one read.**

```text
C: NOOP\r\nRSET\r\nQUIT\r\nNOOP\r\n
S: 250 OK\r\n
S: 250 OK\r\n
S: 221 mail.example.com Closing connection\r\n
(server closes; the last NOOP is ignored)
```

**Truncated input.** If the client closes the connection, or times out, before the final dot, nothing is stored.

## Behavior

- **R1.** `--help` and `--version` work and exit with status 0.
- **R2.** `serve` creates the [spool](#the-spool), binds, then logs `listening on HOST:PORT` with the address bound. A spool or address that cannot be used is exit status 1.
- **R3.** Each connection is greeted with `220`; `QUIT` is answered with `221` and the connection closed.
- **R4.** `EHLO` and `HELO` are [answered](#ehlo-and-helo) as shown, check their argument, and reset the transaction.
- **R5.** Commands are [lines](#command-lines) ending in CRLF only, in any case, split or pipelined in any way, answered in order.
- **R6.** `NOOP`, `RSET`, `VRFY`, `HELP`, `EXPN` and unknown commands are answered as in [the table](#rset-noop-vrfy-help-expn-quit), in any state.
- **R7.** Sessions run at the same time; a slow one does not delay the others.
- **R8.** `MAIL` checks the [address](#addresses) and its parameters.
- **R9.** `RCPT` accepts only existing mailboxes in local domains, and `postmaster`.
- **R10.** Commands out of order get the replies in [States](#states).
- **R11.** At most `max-recipients` are accepted; further ones get `452`.
- **R12.** `DATA` reads up to `CRLF.CRLF`, removes stuffed dots and keeps every other byte.
- **R13.** Each recipient mailbox gets one numbered file in [the spool](#the-spool).
- **R14.** The server adds `Return-Path` and `Received` at the top.
- **R15.** Delivery is atomic, all or nothing, and never overwrites; failure is `451`.
- **R16.** A bare CR or LF in a message refuses it, and nothing inside it is run.
- **R17.** Over-long command and data lines are refused as in [Framing](#framing), and the session continues.
- **R18.** `max-size` is enforced at `MAIL` and after `DATA`, and the session continues.
- **R19.** A message with 100 or more `Received` fields is refused.
- **R20.** A line that takes longer than `timeout` ends the session with `421`.
- **R21.** While `max-clients` sessions are open, a further connection gets `421` and is closed. A closed session frees its place.
- **R22.** On Ctrl-C (SIGINT) the server stops accepting, sends `421 ... Service shutting down` to every open session and closes it, finishes any delivery already past its final dot (sending its `250` first), and exits with status 0 within a few seconds.
- **R23.** A session that ends before the final dot stores nothing.
- **R24.** `list` prints as described in [`list` and `show`](#list-and-show).
- **R25.** `show` prints a message, with or without the added fields; an unknown one is exit status 1.
- **R26.** Settings follow the precedence and validation in [Configuration](#configuration).

## Limits and timeouts

| Thing | Limit |
|---|---|
| Command line | 512 bytes with CRLF |
| Data line | 1000 bytes with CRLF, not counting a stuffed dot |
| Local part / domain / path | 64 / 255 / 256 bytes |
| Message | `max-size` |
| Recipients per message | `max-recipients` |
| Sessions | `max-clients` |
| Waiting for a line, or for a write | `timeout` |
| `Received` fields | fewer than 100 |

## Errors and exit codes

| Code | Meaning |
|---|---|
| 0 | Success, including a server stopped with Ctrl-C |
| 1 | Cannot bind, cannot use the spool, no such message, or another runtime failure |
| 2 | Bad flag, environment value or configuration file, or a bad `MAILBOX` or `NUMBER` |

`NUMBER` is a whole number from 1. Errors are one line on stderr that names what went wrong. Nothing from the network is logged without escaping.

## Acceptance criteria

- Every requirement above holds, and all harness stages pass.
- A standard client such as `curl`, `swaks` or Python's `smtplib` can deliver a message, and `show --original` returns it unchanged.
- No input makes the program panic, grow without bound, or write outside the spool.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` pass, and there are unit tests for parsing and integration tests over loopback.
