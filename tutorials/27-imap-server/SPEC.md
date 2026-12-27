# 27. IMAP server: specification

## Scope

You build one program, `mailroom`, an IMAP server for the mail spool written by `postbox` in [tutorial 24](https://github.com/1funct0ry/draugr/blob/main/ROADMAP.md) and also served over POP3 by `maildrop` in [tutorial 25](https://github.com/1funct0ry/draugr/blob/main/ROADMAP.md). Where POP3 downloads and deletes, IMAP keeps mail on the server: messages have stable identifiers and flags, several clients may look at one mailbox at once, and each is told what the others changed. `mailroom` works with `curl` and with Python's `imaplib`.

| Document | Defines |
|---|---|
| [RFC 9051](https://www.rfc-editor.org/rfc/rfc9051) | IMAP4rev2: tagged commands, states, literals, mailboxes, UIDs, flags, `FETCH`, `STORE`, `APPEND` |
| [RFC 3501](https://www.rfc-editor.org/rfc/rfc3501) | IMAP4rev1, obsoleted by RFC 9051 but still what many clients speak |
| [RFC 7888](https://www.rfc-editor.org/rfc/rfc7888) | Non-synchronizing literals (`LITERAL-`) |
| [RFC 4616](https://www.rfc-editor.org/rfc/rfc4616) | SASL `PLAIN` |
| [RFC 4959](https://www.rfc-editor.org/rfc/rfc4959) | SASL initial response (`SASL-IR`) |
| [RFC 5322](https://www.rfc-editor.org/rfc/rfc5322) | Message header and body layout |
| [RFC 5530](https://www.rfc-editor.org/rfc/rfc5530) | Response codes such as `[TRYCREATE]` and `[EXPUNGEISSUED]` |

**Implemented:** `CAPABILITY`, `NOOP`, `LOGOUT`, `LOGIN`, `AUTHENTICATE PLAIN`, `ENABLE`, `SELECT`, `EXAMINE`, `LIST`, `STATUS`, `APPEND`, `CHECK`, `CLOSE`, `UNSELECT`, `EXPUNGE`, `FETCH`, `STORE`, and `UID FETCH`, `UID STORE`, `UID EXPUNGE`; literals; persistent UIDs and flags.

**Left out:**

- **TLS and `STARTTLS`.** `std` has no TLS. RFC 9051 requires a server to offer `STARTTLS` and `LOGINDISABLED` on a clear-text port; `mailroom` does **not** comply. Passwords travel in clear text, so bind to `127.0.0.1`, never expose it to the Internet and never use real passwords.
- **Other mailboxes.** Every account has exactly one mailbox, `INBOX`. There is no `CREATE`, `DELETE`, `RENAME`, `SUBSCRIBE`, `LSUB`, `NAMESPACE`, `COPY`, `MOVE` or `IDLE`; all are answered `BAD Unknown command`.
- **`SEARCH`.** A large command of its own. Also `BAD Unknown command`.
- **Parsed message structure.** No `ENVELOPE`, `BODYSTRUCTURE`, `BODY` (without brackets), numbered MIME parts, `BINARY`, `HEADER.FIELDS.NOT`, the `ALL` and `FULL` macros, or the obsolete `RFC822`, `RFC822.HEADER` and `RFC822.TEXT` items. Graphical mail clients need several of these, so they are not a test target.
- **Keywords.** Only the five system flags exist.
- **Extended `LIST`** options, and modified UTF-7 mailbox names (there are no other names).

Where this specification is stricter than the RFCs, or chooses among options they allow, it is marked *(our choice)*.

## Command line

```text
mailroom serve [--host <HOST>] [--port <PORT>] [--domain <DOMAIN>]
               [--spool <DIR>] [--users <FILE>] [--max-clients <N>]
               [--max-size <BYTES>] [--timeout <SECS>]
               [--login-timeout <SECS>] [--config <FILE>]
mailroom --help | --version
```

| Flag | Environment variable | Default | Allowed |
|---|---|---|---|
| `--host` | `MAILROOM_HOST` | `127.0.0.1` | IP address or host name |
| `--port` | `MAILROOM_PORT` | `1143` | 0 to 65535, where 0 lets the system choose |
| `--domain` | `MAILROOM_DOMAIN` | none | a domain name; appended to login names without `@` |
| `--spool` | `MAILROOM_SPOOL` | `spool` | an existing directory |
| `--users` | `MAILROOM_USERS` | `users.txt` | a readable [users file](#users-file) |
| `--max-clients` | `MAILROOM_MAX_CLIENTS` | `64` | 1 to 1024 |
| `--max-size` | `MAILROOM_MAX_SIZE` | `10485760` | 65536 to 104857600 bytes; the largest message `APPEND` accepts |
| `--timeout` | `MAILROOM_TIMEOUT` | `1800` | 1 to 86400 seconds, after login |
| `--login-timeout` | `MAILROOM_LOGIN_TIMEOUT` | `60` | 1 to 3600 seconds, before login |
| `--config` | `MAILROOM_CONFIG` | none | a TOML file |

`serve` writes nothing to standard output. Diagnostics go to standard error. `RUST_LOG` controls logging; when unset, the level is `info`.

## Configuration

`--config` (or `MAILROOM_CONFIG`) names a TOML file. No file is read unless one is named. A named file that cannot be read or parsed is an error.

```toml
# mailroom.toml
host = "127.0.0.1"
port = 1143
domain = "example.com"
spool = "spool"
users = "users.txt"
max_clients = 64
max_size = 10485760
timeout = 1800
login_timeout = 60
```

Every key is optional. An unknown key, a value of the wrong type, or a value outside the allowed range is a usage error (exit status 2). For each setting the first source present wins: **flag, environment variable, configuration file, default**. Relative paths are resolved against the current working directory.

### Users file

The same format as in tutorial 25: one `<mailbox>:<password>` per line, LF or CRLF.

- Blank lines, and lines whose first non-blank character is `#`, are ignored.
- The line is split on the **first** colon.
- `<mailbox>` is lower-cased and must be `<local>` or `<local>@<domain>`. `<local>` is 1 to 64 bytes of `a`-`z`, `0`-`9`, `.`, `_`, `+`, `-`, not starting or ending with `.` and without `..`. `<domain>` is 1 to 255 bytes of dot-separated labels of letters, digits and `-`, each starting and ending with a letter or digit.
- `<password>` is 1 to 248 bytes of printable ASCII (`0x20` to `0x7E`), spaces included.
- Duplicate mailboxes are an error. On Unix, a file readable or writable by group or others is a warning. Passwords are never logged.

## Protocol

### Overview

The **server** listens on TCP and speaks first with a greeting. The standard port for clear-text IMAP is **143** (993 with TLS), so `mailroom` uses the unprivileged **1143**.

The **client** then sends **commands**. Each begins with a **tag**, a short name the client chooses, such as `a1`. The server answers with any number of **untagged** lines, which start with `*`, followed by exactly one **tagged** line that repeats the tag and says how the command went:

| Result | Meaning |
|---|---|
| `OK` | It worked |
| `NO` | It was understood and failed |
| `BAD` | It was not understood, or is not allowed now; nothing changed |

```text
C: a1 NOOP\r\n
S: a1 OK NOOP completed\r\n
```

Untagged lines are not only answers: they also carry news, such as new mail. A client may send several commands without waiting; the server answers them one at a time, in order.

The server begins with:

```text
S: * OK [CAPABILITY IMAP4rev2 IMAP4rev1 AUTH=PLAIN SASL-IR LITERAL- ENABLE UNSELECT] mailroom ready\r\n
```

The session ends when the client sends `LOGOUT`, either side closes the connection, or the server sends `* BYE` and closes.

#### Why both revisions are advertised

RFC 9051 is IMAP4rev2, but many clients, Python's `imaplib` among them, refuse a server that does not also advertise `IMAP4rev1`. RFC 9051 Appendix A allows both. A client that wants revision 2 behaviour then sends [`ENABLE IMAP4rev2`](#enable). In this subset the only difference is that before `ENABLE`, `SELECT` and `EXAMINE` also send `* 0 RECENT`.

### Message format

```abnf
command      = tag SP command-name [ SP arguments ] CRLF
tag          = 1*<ASTRING-CHAR except "+">
astring      = 1*ASTRING-CHAR / string
string       = quoted / literal
quoted       = DQUOTE *quoted-char DQUOTE
quoted-char  = <any byte except NUL, CR, LF, DQUOTE, "\"> / "\" ( DQUOTE / "\" )
literal      = "{" number [ "+" ] "}" CRLF <number bytes, no NUL>
ASTRING-CHAR = <any printable ASCII except SP ( ) { % * " \>
mailbox      = astring                ; "INBOX" in any case
flag         = "\Answered" / "\Flagged" / "\Deleted" / "\Seen" / "\Draft"
flag-list    = "(" [ flag *( SP flag ) ] ")"
sequence-set = seq-part *( "," seq-part )
seq-part     = seq-number [ ":" seq-number ]
seq-number   = nz-number / "*"
date-time    = DQUOTE dd "-" Mon "-" yyyy SP hh ":" mm ":" ss SP ("+"/"-") hhmm DQUOTE
```

- `ASTRING-CHAR` includes `]` and excludes the space and control characters.
- Command names, `INBOX`, flag names, data item names and month names are case-insensitive. Tags are echoed exactly.
- Exactly one space separates arguments. A missing or extra space is a syntax error.
- In `date-time`, a day below 10 may be written with a leading space or zero.

#### Quoted strings

`"a \"b\" \\ c"` is the text `a "b" \ c`. No other backslash escape is allowed.

```text
C: a1 LOGIN "alice@example.com" "pass word"\r\n
```

#### Literals

A **literal** carries any bytes, including CR and LF, by announcing their count first.

A **synchronizing** literal, `{n}`, ends a line. The client then **waits** until the server invites it with a **continuation request**, a line starting with `+`:

```text
C: a2 LOGIN {17}\r\n
S: + Ready for literal data\r\n
C: alice@example.com {6}\r\n
S: + Ready for literal data\r\n
C: secret\r\n
S: a2 OK LOGIN completed\r\n
```

After the 17 bytes, the same command line continues with `" {6}"`. The count does not include any CRLF.

A **non-synchronizing** literal, `{n+}`, is sent without waiting and gets no `+`. It may be at most **4096** bytes (the `LITERAL-` extension):

```text
C: a3 LOGIN {17+}\r\nalice@example.com {6+}\r\nsecret\r\n
S: a3 OK LOGIN completed\r\n
```

Server literals are always the `{n}` form and are sent at once: `{5}\r\nhello`.

### Framing

A command is one line, or, when it contains literals, several lines and counted blocks of bytes. A line ends **only at CRLF**.

| Unit | Limit | When exceeded |
|---|---|---|
| Command text: all lines of one command, CRLFs included, literal bytes excluded | 8192 bytes | Read through the next CRLF without keeping it, reply `<tag> BAD Command line too long` (`* BAD ...` if there is no usable tag), continue. If that line ends in `{n+}`, send `* BYE [TOOBIG] Literal too large` and close |
| Synchronizing literal, other than an `APPEND` message | 4096 bytes | `<tag> NO [TOOBIG] Literal too large`, no `+`; the command is over |
| Non-synchronizing literal, any command | 4096 bytes | `* BYE [TOOBIG] Literal too large`, close |
| `APPEND` message (synchronizing) | `max-size` | `<tag> NO [TOOBIG] Message too large`, no `+` |

*(Our choice: RFC 9051 sets no line limit.)* A line that ends in a `{n}` or `{n+}` marker (digits, optional `+`, braces, immediately before CRLF) always announces a literal. Every literal the server accepts is read in full before the command is judged, so bytes inside a literal are never taken as commands.

The other rules:

- A line with a NUL, a bare CR or a bare LF, outside a literal, is answered `<tag> BAD Invalid characters`.
- An empty line, or a line that does not begin with a valid tag followed by a space or the end of the line, is answered `* BAD Invalid command`.
- A tag with nothing after it is `<tag> BAD Syntax error`.
- A command may arrive split across several reads, and several commands may arrive in one read. Bytes already read are never discarded.

```text
C: \r\n
S: * BAD Invalid command\r\n
C: a1\r\n
S: a1 BAD Syntax error\r\n
C: a2 FROB\r\n
S: a2 BAD Unknown command\r\n
C: a3 NOOP\nx\r\n
S: a3 BAD Invalid characters\r\n
```

### States

A session is **not authenticated**, then **authenticated** after logging in, then **selected** while a mailbox is open (RFC 9051 [section 3](https://www.rfc-editor.org/rfc/rfc9051#section-3)).

| Command | Not authenticated | Authenticated | Selected |
|---|---|---|---|
| `CAPABILITY`, `NOOP`, `LOGOUT` | yes | yes | yes |
| `LOGIN`, `AUTHENTICATE` | yes | no | no |
| `ENABLE` | no | yes | no |
| `SELECT`, `EXAMINE`, `LIST`, `STATUS`, `APPEND` | no | yes | yes |
| `CHECK`, `CLOSE`, `UNSELECT`, `EXPUNGE`, `FETCH`, `STORE`, `UID` | no | no | yes |

A command in the wrong state is `<tag> BAD Command not valid in this state`. Checks happen in this order: tag, command name (`Unknown command`), state, then arguments (`BAD Syntax error`). `APPEND` has extra rules [below](#append).

### Commands

Response texts are fixed. In the examples, `a1` stands for the client's tag.

#### `CAPABILITY`, `NOOP`, `CHECK`, `LOGOUT`

```text
C: a1 CAPABILITY\r\n
S: * CAPABILITY IMAP4rev2 IMAP4rev1 AUTH=PLAIN SASL-IR LITERAL- ENABLE UNSELECT\r\n
S: a1 OK CAPABILITY completed\r\n
C: a2 NOOP\r\n
S: a2 OK NOOP completed\r\n
C: a3 LOGOUT\r\n
S: * BYE Logging out\r\n
S: a3 OK LOGOUT completed\r\n
```

The capability list is the same in every state. In the selected state `NOOP` first reports [changes](#changes-made-by-others). `CHECK`, from IMAP4rev1, does the same and replies `a1 OK CHECK completed`. None of the four takes arguments.

#### `LOGIN` and `AUTHENTICATE`

```text
C: a1 LOGIN alice@example.com secret\r\n
S: a1 OK LOGIN completed\r\n
C: a2 LOGIN alice@example.com wrong\r\n
S: a2 NO [AUTHENTICATIONFAILED] Invalid credentials\r\n
```

`LOGIN` takes two `astring`s. The name is lower-cased, and if `--domain` is set and it has no `@`, `@<domain>` is appended. Passwords are compared byte for byte, in constant time. An unknown user and a wrong password give the same reply.

`AUTHENTICATE PLAIN` sends the same credentials as one **base64** string (RFC 4648 section 4) of `authzid NUL authcid NUL password`. It may follow the mechanism name (the initial response), or be sent after an empty continuation request `+ ` (plus and space):

```text
C: a1 AUTHENTICATE PLAIN AGFsaWNlQGV4YW1wbGUuY29tAHNlY3JldA==\r\n
S: a1 OK AUTHENTICATE completed\r\n
```

```text
C: a1 AUTHENTICATE PLAIN\r\n
S: + \r\n
C: AGFsaWNlQGV4YW1wbGUuY29tAHNlY3JldA==\r\n
S: a1 OK AUTHENTICATE completed\r\n
```

| Situation | Reply |
|---|---|
| Another mechanism | `a1 NO Unsupported authentication mechanism` |
| The client answers `*` | `a1 BAD Authentication cancelled` |
| Invalid base64 | `a1 BAD Syntax error` |
| Decodes, but is not three NUL-separated fields, or wrong name or password | `a1 NO [AUTHENTICATIONFAILED] Invalid credentials` |
| `authzid` is neither empty nor the same account as `authcid` | `a1 NO [AUTHORIZATIONFAILED] Cannot act as another user` |

An initial response of `=` means "empty". The continuation answer is a command line for the length limit and timeout.

#### `ENABLE`

```text
C: a1 ENABLE IMAP4rev2\r\n
S: * ENABLED IMAP4rev2\r\n
S: a1 OK ENABLE completed\r\n
C: a2 ENABLE CONDSTORE\r\n
S: * ENABLED\r\n
S: a2 OK ENABLE completed\r\n
```

One or more capability names. Unknown ones are ignored. `ENABLED` lists only what this command newly turned on, so enabling `IMAP4rev2` twice gives an empty list the second time.

#### `SELECT` and `EXAMINE`

```text
C: a1 SELECT INBOX\r\n
S: * FLAGS (\Answered \Flagged \Deleted \Seen \Draft)\r\n
S: * 2 EXISTS\r\n
S: * 0 RECENT\r\n
S: * OK [PERMANENTFLAGS (\Answered \Flagged \Deleted \Seen \Draft)] Flags permitted\r\n
S: * OK [UIDVALIDITY 1000] UIDs valid\r\n
S: * OK [UIDNEXT 7] Predicted next UID\r\n
S: * LIST () "/" INBOX\r\n
S: a1 OK [READ-WRITE] SELECT completed\r\n
```

`EXAMINE` is the same, but opens the mailbox **read-only**: the `PERMANENTFLAGS` line is `* OK [PERMANENTFLAGS ()] No permanent flags permitted` and the last line `a1 OK [READ-ONLY] EXAMINE completed`. In a read-only mailbox nothing on disk changes, apart from the mailbox state file gaining new messages.

`* 0 RECENT` is omitted after `ENABLE IMAP4rev2`.

If a mailbox is already selected, the first line sent is `* OK [CLOSED] Previous mailbox is now closed`, and it is deselected **even if the new selection fails**:

```text
C: a2 SELECT Drafts\r\n
S: * OK [CLOSED] Previous mailbox is now closed\r\n
S: a2 NO [NONEXISTENT] No such mailbox\r\n
```

The session is now authenticated, with nothing selected.

#### `LIST`

```text
LIST <reference> <pattern>
```

Both are `astring`s, except that an unquoted pattern may also contain `%` and `*`. The name to match is the reference followed by the pattern. `*` and `%` match any number of characters; since there is no hierarchy they behave alike here. Matching `INBOX` ignores case.

```text
C: a1 LIST "" "*"\r\n
S: * LIST () "/" INBOX\r\n
S: a1 OK LIST completed\r\n
C: a2 LIST "" ""\r\n
S: * LIST (\Noselect) "/" ""\r\n
S: a2 OK LIST completed\r\n
C: a3 LIST "" Sent\r\n
S: a3 OK LIST completed\r\n
```

An empty pattern asks only for the hierarchy separator, `/`, whatever the reference.

#### `STATUS`

Reports on a mailbox without selecting it and without affecting the selected one.

```text
C: a1 STATUS INBOX (MESSAGES UIDNEXT UIDVALIDITY UNSEEN DELETED SIZE)\r\n
S: * STATUS INBOX (MESSAGES 2 UIDNEXT 7 UIDVALIDITY 1000 UNSEEN 2 DELETED 0 SIZE 111)\r\n
S: a1 OK STATUS completed\r\n
C: a2 STATUS Drafts (MESSAGES)\r\n
S: a2 NO [NONEXISTENT] No such mailbox\r\n
```

Items are answered in the order asked. The list must not be empty. `RECENT` (IMAP4rev1) is always `0`. `SIZE` is the sum of the messages' `RFC822.SIZE`. An unknown item is a syntax error.

#### Sequence numbers, UIDs and sets

Each message has two numbers:

- Its **UID**: assigned once, never reused, and larger than that of every message that arrived before it.
- Its **sequence number**: its position, 1 to the message count, in UID order, in this session's view. It shifts down when an earlier message is expunged.

`FETCH` and `STORE` take sequence numbers. `UID FETCH`, `UID STORE` and `UID EXPUNGE` take UIDs. A **sequence set** lists numbers and ranges: `1`, `2:4`, `1,3:*`. `*` is the last message (in a UID set, the largest UID). A range may be written backwards: `4:2` is `2:4`. A message named twice is processed once, and messages are processed in ascending order.

| | A number that names no message |
|---|---|
| Sequence numbers | The whole command is `BAD No such message`, and nothing happens. `*` in an empty mailbox is such a number |
| UIDs | Ignored; an empty result is still `OK`. In a non-empty mailbox `999:*` includes the last message |

#### `FETCH`

```text
FETCH <sequence-set> <items>
UID FETCH <uid-set> <items>
```

`<items>` is one item, or a parenthesised, space-separated list, or the macro `FAST` alone, meaning `(FLAGS INTERNALDATE RFC822.SIZE)`.

| Item | Value |
|---|---|
| `UID` | The UID |
| `FLAGS` | `(` the flags `)`, in the order `\Answered \Flagged \Deleted \Seen \Draft` |
| `INTERNALDATE` | When the message was stored: its file modification time, in UTC, as `"26-Dec-2026 09:00:00 +0000"`; a day below 10 is padded with a **space** |
| `RFC822.SIZE` | The size of the file in bytes |
| `BODY[<section>]<<partial>>` | Part of the message; sets `\Seen` |
| `BODY.PEEK[<section>]<<partial>>` | The same, without setting `\Seen` |

`<section>` is one of:

| Section | Bytes |
|---|---|
| empty | The whole file |
| `HEADER` | Every byte up to and including the first empty line, which may be the first line of the message; the whole message if it has none |
| `TEXT` | Everything after that; empty if there is none |
| `HEADER.FIELDS (name ...)` | The header fields whose names match (ignoring case), in message order, each with its folded continuation lines, followed by an empty line. The empty line is left out if the message has none |

The optional `<<partial>>` is written `<start.count>`, for example `BODY[]<0.512>`: at most `count` bytes (which must not be 0) starting at byte `start`, counting from 0. It applies to the section's bytes. Past the end, the result is empty.

One `* <seq> FETCH (...)` line is sent per message, with items in the order requested. The response name drops `.PEEK`, upper-cases the section and field names, and writes a partial as `<start>` only. Values of `BODY` items are literals.

```text
C: a1 FETCH 1:2 (UID FLAGS)\r\n
S: * 1 FETCH (UID 5 FLAGS ())\r\n
S: * 2 FETCH (UID 6 FLAGS (\Seen))\r\n
S: a1 OK FETCH completed\r\n
C: a2 FETCH 1 (INTERNALDATE RFC822.SIZE)\r\n
S: * 1 FETCH (INTERNALDATE " 6-Dec-2026 09:00:00 +0000" RFC822.SIZE 52)\r\n
S: a2 OK FETCH completed\r\n
C: a3 FETCH 2 BODY.PEEK[HEADER.FIELDS (subject)]\r\n
S: * 2 FETCH (BODY[HEADER.FIELDS (SUBJECT)] {17}\r\n
S: Subject: dots\r\n
S: \r\n
S: )\r\n
S: a3 OK FETCH completed\r\n
C: a4 FETCH 1 BODY[TEXT]<0.3>\r\n
S: * 1 FETCH (BODY[TEXT]<0> {3}\r\n
S: hi\r FLAGS (\Seen))\r\n
S: a4 OK FETCH completed\r\n
```

In `a4` the three literal bytes are `h`, `i` and CR, and the line continues straight after them.

**The implicit `\Seen`.** A `BODY[...]` item (not `.PEEK`) in a read-write mailbox sets `\Seen`. If that changed the flags, `FLAGS` with the new value is added to the reply (or, if `FLAGS` was requested, shows the new value).

**`UID FETCH`** always reports the `UID`. Items appear in this order: those requested, then an added `FLAGS`, then an added `UID`.

```text
C: a5 UID FETCH 6 RFC822.SIZE\r\n
S: * 2 FETCH (RFC822.SIZE 59 UID 6)\r\n
S: a5 OK UID FETCH completed\r\n
```

An unsupported item (`ALL`, `FULL`, `ENVELOPE`, `BODY`, `BODYSTRUCTURE`, `RFC822`, `BINARY[...]`, part numbers, `HEADER.FIELDS.NOT`) is `BAD Unsupported FETCH item`.

#### `STORE`

```text
STORE <sequence-set> <action> <flags>
UID STORE <uid-set> <action> <flags>
```

`<action>` is `FLAGS` (replace), `+FLAGS` (add) or `-FLAGS` (remove), each optionally with `.SILENT`. `<flags>` is a flag list, or flags separated by spaces without parentheses.

```text
C: a1 STORE 1 +FLAGS (\Deleted)\r\n
S: * 1 FETCH (FLAGS (\Deleted))\r\n
S: a1 OK STORE completed\r\n
C: a2 UID STORE 6 -FLAGS.SILENT (\Seen)\r\n
S: a2 OK UID STORE completed\r\n
C: a3 UID STORE 6 FLAGS \Flagged \Seen\r\n
S: * 2 FETCH (FLAGS (\Flagged \Seen) UID 6)\r\n
S: a3 OK UID STORE completed\r\n
```

Without `.SILENT`, each affected message is reported even if nothing changed. In a read-only mailbox: `NO Mailbox is read-only`. Any other flag name, including `\Recent` and keywords: `NO [CANNOT] Unknown flag`, and no message changes. Changes are on disk before the reply.

#### `EXPUNGE`, `UID EXPUNGE`, `CLOSE`, `UNSELECT`

`EXPUNGE` permanently removes every message flagged `\Deleted`: its file is deleted. `UID EXPUNGE <uid-set>` removes only those also in the set. Each removal is announced with `* <seq> EXPUNGE`, using the number the message has **at that moment**: earlier removals have already shifted the later ones.

With messages 1, 2 and 4 of four flagged `\Deleted`:

```text
C: a1 EXPUNGE\r\n
S: * 1 EXPUNGE\r\n
S: * 1 EXPUNGE\r\n
S: * 2 EXPUNGE\r\n
S: a1 OK EXPUNGE completed\r\n
```

`EXPUNGE` then reports other [changes](#changes-made-by-others) as `NOOP` does; all removals, whoever made them, are announced in the one ascending list. The reply to `UID EXPUNGE` is `a1 OK UID EXPUNGE completed`.

`CLOSE` removes the `\Deleted` messages **without** `EXPUNGE` lines and returns to the authenticated state (`a1 OK CLOSE completed`). `UNSELECT` returns there and removes nothing (`a1 OK UNSELECT completed`).

In a read-only mailbox, `EXPUNGE` and `UID EXPUNGE` are `NO Mailbox is read-only`, and `CLOSE` succeeds but removes nothing. `LOGOUT`, `SELECT`, a dropped connection and Ctrl-C never expunge.

#### Changes made by others

Several sessions may have the mailbox selected, `postbox` delivers into it, and `maildrop` may delete from it. A session keeps its own **view**: the list of UIDs, in sequence-number order, that it has been told about, with the flags last reported. The view changes only when the server says so.

`NOOP`, `CHECK`, `EXPUNGE`, `UID EXPUNGE` and a successful `APPEND` re-read the mailbox and then send, in this order:

1. `* <seq> EXPUNGE` for each message of the view that no longer exists (ascending, numbers shifting as above);
2. `* <count> EXISTS`, if messages were added;
3. `* <seq> FETCH (UID <uid> FLAGS (...))` for each older message whose flags differ from those last reported.

```text
C: a9 NOOP\r\n
S: * 1 EXPUNGE\r\n
S: * 2 EXISTS\r\n
S: * 1 FETCH (UID 6 FLAGS (\Flagged))\r\n
S: a9 OK NOOP completed\r\n
```

No other command sends `EXPUNGE` or `EXISTS` (RFC 9051 [section 7.5.1](https://www.rfc-editor.org/rfc/rfc9051#section-7.5.1) forbids `EXPUNGE` during `FETCH` and `STORE`).

If `FETCH` or `STORE` names a message in the view that has since been removed, the others are processed normally, nothing is sent for that one, and the reply is `NO [EXPUNGEISSUED] Some messages were expunged` instead of `OK`. The client learns the details with `NOOP`.

#### `APPEND`

```text
APPEND <mailbox> [(<flags>)] [<date-time>] <literal>
```

Stores a new message. The literal is the message, byte for byte.

```text
C: a1 APPEND INBOX (\Seen) "26-Dec-2026 09:00:00 +0530" {24}\r\n
S: + Ready for literal data\r\n
C: Subject: note\r\n\r\nhello\r\n\r\n
S: a1 OK [APPENDUID 1000 7] APPEND completed\r\n
```

The first 24 bytes after `+` are the message (it ends in CRLF); the last CRLF ends the command.

The `OK` carries the mailbox's UIDVALIDITY and the new message's UID. If `INBOX` is selected, the [changes](#changes-made-by-others) (here an `EXISTS`) are sent before it. Without a flag list the message has no flags; without a date it gets the current time. A date sets `INTERNALDATE` (the file's modification time), converted from the given zone; a date before 1970 is a syntax error.

All checks happen **before** the `+`, in this order, so a refused client never sends the message. With a `{n+}` literal of up to 4096 bytes, the server reads the message first and then gives the same reply.

| Check | Reply |
|---|---|
| Syntax of the arguments | `BAD Syntax error` |
| Logged in | `BAD Command not valid in this state` |
| Mailbox is `INBOX` | `NO [TRYCREATE] No such mailbox` |
| Flags are system flags | `NO [CANNOT] Unknown flag` |
| Size at most `max-size` | `NO [TOOBIG] Message too large` |
| Size at least 1 | `NO [CANNOT] Empty message` |

A message containing a NUL byte is `BAD Invalid characters`; anything but CRLF after it is `BAD Syntax error`. In both cases nothing is stored. If the connection ends early, nothing is stored. If writing fails: `NO [SERVERBUG] Internal error`.

The literal after `APPEND` is the message when a mailbox name has already been read; a literal in the mailbox position is an ordinary literal.

### Storage

```text
spool/
  tmp/                        messages being written (shared with postbox)
  alice@example.com/          one folder per mailbox; INBOX
    1.eml
    2.eml
  .imap/                      created by mailroom
    server.lock
    alice@example.com.state
```

**Messages** are the regular files (not links or folders) named `<number>.eml`, where `<number>` is a positive integer without leading zeros. A missing folder is an empty `INBOX`. `APPEND` writes under `spool/tmp/` first, then claims the next number (highest plus one) without ever overwriting a file, even if `postbox` is delivering at the same moment.

**One server per spool.** At start-up `mailroom` takes an exclusive lock on `spool/.imap/server.lock` and keeps it until it exits.

#### The mailbox state file

Files have no identifiers, and `postbox` reuses a number once the highest file is gone. So `mailroom` keeps, for each mailbox, a text file `spool/.imap/<mailbox>.state`:

```text
mailroom 1
uidvalidity 1000
uidnext 7
5 1 52 1798275600123456789 \Seen
6 2 59 1798275600223456789
```

Line 1 is the format version. Then come `uidvalidity` and `uidnext`, then one line per message: `<uid> <file-number> <size> <mtime> [<flag> ...]`, where `<mtime>` is the file's modification time in nanoseconds since 1970. Lines end in LF; UIDs are strictly ascending and below `uidnext`.

To **synchronise** a mailbox (on `SELECT`, `EXAMINE`, `STATUS`, `APPEND` and the commands that report changes):

1. A missing state file means a new one: `uidvalidity` is the current Unix time, `uidnext` 1, no messages.
2. An entry is kept only if the file with its number still has the same size and modification time.
3. Every other message file is a new message. In ascending file-number order, each gets `uidnext`, which then grows by one.

The state file is replaced atomically (write a temporary file, then rename) whenever it changes. A state file that cannot be parsed is never overwritten: `SELECT`, `EXAMINE`, `STATUS` and `APPEND` reply `NO [SERVERBUG] Mailbox state is unreadable`.

### Timing

- Before login the client has `login-timeout` seconds, and after login `timeout` seconds, to **complete** each command, its literals and continuation lines included. The clock starts when the server begins waiting and is not restarted by partial data.
- On expiry: `* BYE Autologout; idle for too long`, then close. Nothing is expunged.
- Each write has the same limit.
- RFC 9051 [section 5.4](https://www.rfc-editor.org/rfc/rfc9051#section-5.4) requires at least 30 minutes after login, hence the default; smaller values are for testing.

A connection beyond `max-clients` receives `* BYE Too many connections` instead of a greeting, and is closed. On Ctrl-C each open session receives `* BYE Server shutting down` and is closed.

### A complete session

```text
S: * OK [CAPABILITY IMAP4rev2 IMAP4rev1 AUTH=PLAIN SASL-IR LITERAL- ENABLE UNSELECT] mailroom ready\r\n
C: a1 LOGIN alice@example.com secret\r\n
S: a1 OK LOGIN completed\r\n
C: a2 SELECT INBOX\r\n
S: * FLAGS (\Answered \Flagged \Deleted \Seen \Draft)\r\n
S: * 1 EXISTS\r\n
S: * 0 RECENT\r\n
S: * OK [PERMANENTFLAGS (\Answered \Flagged \Deleted \Seen \Draft)] Flags permitted\r\n
S: * OK [UIDVALIDITY 1000] UIDs valid\r\n
S: * OK [UIDNEXT 6] Predicted next UID\r\n
S: * LIST () "/" INBOX\r\n
S: a2 OK [READ-WRITE] SELECT completed\r\n
C: a3 UID FETCH 5 BODY[]\r\n
S: * 1 FETCH (BODY[] {24}\r\n
S: Subject: note\r\n
S: \r\n
S: hello\r\n
S:  FLAGS (\Seen) UID 5)\r\n
S: a3 OK UID FETCH completed\r\n
C: a4 STORE 1 +FLAGS.SILENT (\Deleted)\r\n
S: a4 OK STORE completed\r\n
C: a5 EXPUNGE\r\n
S: * 1 EXPUNGE\r\n
S: a5 OK EXPUNGE completed\r\n
C: a6 LOGOUT\r\n
S: * BYE Logging out\r\n
S: a6 OK LOGOUT completed\r\n
```

The literal ends after `hello\r\n`, so the line continues with a space and `FLAGS`.

**Split and combined delivery.** `a1 NO` followed by `OP\r` and then `\n` in three reads is one command. `a1 NOOP\r\na2 LOGOUT\r\n` in one read is two, answered in order.

## Behavior

- **R1.** `--help` and `--version` work and exit with status 0.
- **R2.** `serve` checks `--spool` and `--users`, locks the spool, binds, and logs `listening on HOST:PORT` with the bound address. Startup failures, including a spool already served, exit with status 1.
- **R3.** The greeting, `CAPABILITY`, `NOOP` and `LOGOUT` are as above.
- **R4.** Sessions run concurrently; a slow or silent client does not block others.
- **R5.** Lines end only at CRLF, are bounded as in [Framing](#framing), and survive split and combined reads.
- **R6.** Invalid tags, unknown commands, bad characters, commands in the wrong state and bad arguments get the fixed replies, and change nothing.
- **R7.** The users file is parsed and validated as above, and passwords are never logged.
- **R8.** `LOGIN` accepts atoms and quoted strings and rejects bad credentials without saying which part was wrong.
- **R9.** Login names are case-insensitive, and `--domain` completes names without `@`.
- **R10.** Synchronizing and non-synchronizing literals work wherever a string is allowed, with their limits; bytes inside them are never read as commands.
- **R11.** `AUTHENTICATE PLAIN` works with and without an initial response, including cancel and error cases.
- **R12.** UIDs and UIDVALIDITY follow the [state file](#the-mailbox-state-file) rules and survive restarts.
- **R13.** `SELECT` and `EXAMINE` send the responses above and handle reselection and failure.
- **R14.** `LIST` handles patterns, wildcards and the separator request.
- **R15.** `STATUS` reports the requested items.
- **R16.** `ENABLE IMAP4rev2` is acknowledged and suppresses `RECENT`.
- **R17.** Sequence sets and UID sets behave as in the [table](#sequence-numbers-uids-and-sets).
- **R18.** `FETCH` reports `UID`, `FLAGS`, `INTERNALDATE`, `RFC822.SIZE` and `FAST`, and rejects unsupported items.
- **R19.** `BODY` sections and partial fetches return exactly the specified bytes as literals, in bounded memory for whole-message and `TEXT` fetches.
- **R20.** `BODY[...]` sets `\Seen` in a read-write mailbox; `BODY.PEEK[...]` and `EXAMINE` do not.
- **R21.** `STORE` and `UID STORE` change flags, report them unless `.SILENT`, and reject unknown flags and read-only mailboxes.
- **R22.** Flags persist across sessions and restarts.
- **R23.** `EXPUNGE` and `UID EXPUNGE` delete the right files and announce correct sequence numbers.
- **R24.** `CLOSE` and `UNSELECT` behave as above; nothing else expunges.
- **R25.** `NOOP` and the other reporting commands announce other sessions' and `postbox`'s changes, in order.
- **R26.** `FETCH` and `STORE` on a removed message reply `[EXPUNGEISSUED]` without renumbering.
- **R27.** `APPEND` checks before the continuation, stores the exact bytes without overwriting, sets flags and date, and reports `APPENDUID`.
- **R28.** At most `max-clients` sessions run; extra connections get `BYE`, and a finished session frees its place.
- **R29.** Both timeouts apply and send `BYE`.
- **R30.** Ctrl-C sends `BYE` to every session, expunges nothing and exits with status 0.
- **R31.** Configuration follows flags, environment, file, default, and rejects bad values with status 2.

## Limits and timeouts

| Limit | Value |
|---|---|
| Command text | 8192 bytes |
| Literal (not an `APPEND` message) | 4096 bytes |
| `APPEND` message | `max-size` |
| Active sessions | `max-clients` |
| Command completion and each write | `login-timeout` before login, `timeout` after |

A response must never be built whole in memory when it holds a message body. A slow client must not hold a lock that other sessions need.

## Errors and exit codes

| Exit code | Meaning | Examples |
|---|---|---|
| 0 | Success | Clean Ctrl-C shutdown, `--help` |
| 1 | Runtime error | Missing spool, invalid users file, spool already served, port in use |
| 2 | Usage or configuration error | Unknown flag, out-of-range value, invalid TOML |

Errors go to standard error with context. No input or I/O path may panic.

## Acceptance criteria

- `cargo run -p draugr-harness -- 27 --bin <path to mailroom>` passes every stage.
- Unit tests cover command and string parsing, sequence sets, the state file, header selection, partial ranges and dates.
- Integration tests over loopback cover two sessions on one mailbox and `APPEND` racing a file delivery.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
- No `unwrap`, `expect` or panic is reachable from input or I/O.
