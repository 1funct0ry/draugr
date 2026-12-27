# 18. Syslog sender and collector: specification

## Scope

You build one program, `syslogr`, that **sends** log messages in the syslog format and **collects** them: it receives them from the network, takes them apart and writes one line per message.

Three documents define what goes over the network:

| Document | Defines | Status |
|---|---|---|
| [RFC 5424](https://www.rfc-editor.org/rfc/rfc5424) | The message itself | Proposed Standard |
| [RFC 5426](https://www.rfc-editor.org/rfc/rfc5426) | One message per UDP datagram | Proposed Standard |
| [RFC 6587](https://www.rfc-editor.org/rfc/rfc6587) | Messages in a TCP stream | **Historic**: a record of common practice |

**Implemented:** the whole message format, including structured data; UDP, and TCP with both kinds of framing; truncation of long messages; a sender for one message or a stream of lines; a collector that listens on both transports and writes text, JSON or the messages as received.

**Left out:**

- **TLS** ([RFC 5425](https://www.rfc-editor.org/rfc/rfc5425)). RFC 5424 section 5.1 *requires* it of a complete implementation, so `syslogr` is not one. Everything here crosses the network in clear text, and anyone who can reach the collector can send it anything. Keep it on `127.0.0.1` or on a network you trust.
- The older **BSD format** ([RFC 3164](https://www.rfc-editor.org/rfc/rfc3164)), which RFC 5424 replaced. Many programs still send it; the collector reports such messages as `invalid`.
- **Relays**, forwarding, filtering by anything but severity, and log rotation.
- The meaning of the registered structured data elements (RFC 5424 section 7). They are carried and shown like any other.
- A NUL or other custom trailer in TCP framing ([RFC 6587 section 3.4.2](https://www.rfc-editor.org/rfc/rfc6587#section-3.4.2)). Only LF and CR LF are understood.
- Message signing, and reconnecting after a lost connection.

## Command line

```text
syslogr send    [--host <HOST>] [--port <PORT>] [--transport udp|tcp]
                [--framing octet|lf] [--facility <NAME>] [--severity <NAME>]
                [--hostname <NAME>] [--app-name <NAME>] [--procid <ID>]
                [--msgid <ID>] [--timestamp <TIME>] [--sd <SPEC>]...
                [--max-size <N>] [--timeout <SECS>] [--config <FILE>]
                [MESSAGE]
syslogr collect [--host <HOST>] [--port <PORT>] [--transport udp|tcp|both]
                [--format text|raw|json] [--output <FILE>]
                [--min-severity <NAME>] [--max-size <N>] [--max-clients <N>]
                [--idle-timeout <SECS>] [--config <FILE>]
syslogr --help | --version
```

| Command | Effect |
|---|---|
| `send` | Send `MESSAGE` as one syslog message, or one message for each line of standard input |
| `collect` | Receive messages until Ctrl-C |

### Flags of `send`

| Flag | Environment variable | Default | Allowed |
|---|---|---|---|
| `--host` | `SYSLOGR_HOST` | `127.0.0.1` | IP address or host name |
| `--port` | `SYSLOGR_PORT` | `5514` | 1 to 65535 |
| `--transport` | `SYSLOGR_TRANSPORT` | `udp` | `udp`, `tcp` |
| `--framing` | `SYSLOGR_FRAMING` | `octet` | `octet`, `lf`; ignored for UDP |
| `--facility` | `SYSLOGR_FACILITY` | `user` | a [facility name](#priority) |
| `--severity` | `SYSLOGR_SEVERITY` | `notice` | a [severity name](#priority) |
| `--hostname` | `SYSLOGR_HOSTNAME` | the system's host name | [header field](#header-fields), at most 255 |
| `--app-name` | `SYSLOGR_APP_NAME` | `syslogr` | header field, at most 48 |
| `--procid` | none | the process id | header field, at most 128 |
| `--msgid` | `SYSLOGR_MSGID` | `-` | header field, at most 32 |
| `--timestamp` | none | now | a [timestamp](#timestamp), or `-` |
| `--sd` | none | none | [`ID` or `ID NAME=VALUE`](#structured-data-on-the-command-line), repeatable |
| `--max-size` | `SYSLOGR_MAX_SIZE` | `2048` | 480 to 65535 bytes |
| `--timeout` | `SYSLOGR_TIMEOUT` | `10` | seconds, 1 to 3600 |

If the system's host name is not a valid header field, the default is `-`.

### Flags of `collect`

| Flag | Environment variable | Default | Allowed |
|---|---|---|---|
| `--host` | `SYSLOGR_HOST` | `127.0.0.1` | IP address or host name |
| `--port` | `SYSLOGR_PORT` | `5514` | 0 to 65535, where 0 lets the system choose |
| `--transport` | `SYSLOGR_TRANSPORT` | `both` | `udp`, `tcp`, `both` |
| `--format` | `SYSLOGR_FORMAT` | `text` | `text`, `raw`, `json` |
| `--output` | `SYSLOGR_OUTPUT` | standard output | a file path; the file is appended to |
| `--min-severity` | `SYSLOGR_MIN_SEVERITY` | `debug` | a severity name |
| `--max-size` | `SYSLOGR_MAX_SIZE` | `2048` | 480 to 65535 bytes |
| `--max-clients` | `SYSLOGR_MAX_CLIENTS` | `64` | 1 to 1024 TCP connections |
| `--idle-timeout` | `SYSLOGR_IDLE_TIMEOUT` | `600` | seconds, 1 to 86400 |

Both commands take `--config <FILE>` (or `SYSLOGR_CONFIG`).

`send` writes nothing to standard output. `collect` writes only messages there. Logs and error messages go to stderr. `RUST_LOG` controls logging; without it, the level is `info` for `collect` and `warn` for `send`.

## Configuration

`--config` names a TOML file. No file is read unless one is named. A named file that cannot be read is an error.

```toml
# syslogr.toml
[send]
host = "127.0.0.1"
port = 5514
transport = "udp"
framing = "octet"
facility = "local0"
severity = "info"
hostname = "web1.example.com"
app_name = "shop"
msgid = "ORDER"
max_size = 2048
timeout = 10

[collect]
host = "127.0.0.1"
port = 5514
transport = "both"
format = "text"
output = "collected.log"
min_severity = "debug"
max_size = 2048
max_clients = 64
idle_timeout = 600
```

`send` uses `[send]` and `collect` uses `[collect]`. Both tables and every key are optional. An unknown table or key, a value of the wrong type, or a value that is not allowed is an error.

For each setting, the first of these that is present wins: **flag, environment variable, configuration file, default**.

## Protocol

### Overview

There are two roles. The **sender** (the RFC calls it the *originator*) creates messages. The **collector** receives and keeps them.

Syslog is **one way**. The sender speaks, the collector never answers: there is no greeting, no acknowledgement and no error reply. A sender cannot know that a message was accepted, understood or kept.

The standard UDP port is **514**, which needs administrator rights on most systems, so `syslogr` uses **5514** for both transports. There is no standard TCP port for plain syslog: port 514/tcp belongs to another protocol, and deployments choose their own ([RFC 6587 section 3.3](https://www.rfc-editor.org/rfc/rfc6587#section-3.3)).

- **UDP:** there is no session. Each datagram holds exactly one message.
- **TCP:** the sender connects, writes any number of messages one after another, and closes. Either side may close at any time.

### Message format

In [ABNF](https://www.rfc-editor.org/rfc/rfc5234), after [RFC 5424 section 6](https://www.rfc-editor.org/rfc/rfc5424#section-6):

```abnf
message         = header SP structured-data [ SP msg ]
header          = "<" prival ">" version SP timestamp SP hostname
                  SP app-name SP procid SP msgid

prival          = 1*3DIGIT            ; 0 to 191, no leading zero
version         = "1"
hostname        = "-" / 1*255PRINTUSASCII
app-name        = "-" / 1*48PRINTUSASCII
procid          = "-" / 1*128PRINTUSASCII
msgid           = "-" / 1*32PRINTUSASCII

structured-data = "-" / 1*sd-element
sd-element      = "[" sd-name *( SP sd-param ) "]"
sd-param        = sd-name "=" DQUOTE param-value DQUOTE
sd-name         = 1*32<PRINTUSASCII except "=", "]" and DQUOTE>
param-value     = *<UTF-8, with DQUOTE, "\" and "]" escaped>

msg             = *OCTET
PRINTUSASCII    = %d33-126            ; visible ASCII, no space
```

So a message looks like this:

```text
<165>1 2026-12-26T09:00:00.000123Z web1.example.com shop 4242 ORDER [order@32473 id="1017"] paid
└┬──┘│ └────────────┬────────────┘ └──────┬───────┘ └┬─┘ └┬─┘ └─┬─┘ └─────────┬───────────┘ └┬─┘
 PRI │          TIMESTAMP              HOSTNAME   APP-NAME │   MSGID    STRUCTURED-DATA      MSG
   VERSION                                              PROCID
```

Everything before `msg` is separated by **exactly one space**, and every header field is present: a field with nothing to say holds `-`, the **nil value**.

#### Priority

`prival` is `facility * 8 + severity`. `<165>` is facility 20 (`local4`), severity 5 (`notice`). The number is written without leading zeros: `<0>` is valid, `<013>` is not.

Facilities say which part of a system is speaking. `syslogr` uses these names:

| Code | Name | Code | Name | Code | Name | Code | Name |
|---|---|---|---|---|---|---|---|
| 0 | `kern` | 6 | `lpr` | 12 | `ntp` | 18 | `local2` |
| 1 | `user` | 7 | `news` | 13 | `audit` | 19 | `local3` |
| 2 | `mail` | 8 | `uucp` | 14 | `alert` | 20 | `local4` |
| 3 | `daemon` | 9 | `cron` | 15 | `clock` | 21 | `local5` |
| 4 | `auth` | 10 | `authpriv` | 16 | `local0` | 22 | `local6` |
| 5 | `syslog` | 11 | `ftp` | 17 | `local1` | 23 | `local7` |

Severities say how bad it is. **The lower the number, the worse:**

| Code | Name | Meaning |
|---|---|---|
| 0 | `emerg` | the system is unusable |
| 1 | `alert` | act immediately |
| 2 | `crit` | critical condition |
| 3 | `err` | error |
| 4 | `warning` | warning |
| 5 | `notice` | normal but significant |
| 6 | `info` | information |
| 7 | `debug` | debugging detail |

Names are written in lower case, on the command line, in configuration and in output.

#### Timestamp

```abnf
timestamp   = "-" / date "T" time offset
date        = 4DIGIT "-" 2DIGIT "-" 2DIGIT   ; year, month 01-12, day
time        = 2DIGIT ":" 2DIGIT ":" 2DIGIT [ "." 1*6DIGIT ]
offset      = "Z" / ( "+" / "-" ) 2DIGIT ":" 2DIGIT
```

This is [RFC 3339](https://www.rfc-editor.org/rfc/rfc3339) made stricter ([RFC 5424 section 6.2.3](https://www.rfc-editor.org/rfc/rfc5424#section-6.2.3)): `T` and `Z` are upper case, at most **six** digits follow the point, and there is no leap second. The day must exist in that month and year; hours run 00 to 23, minutes and seconds 00 to 59, and the offset likewise.

When `send` chooses the time itself, it writes UTC with exactly six digits after the point: `2026-12-26T09:00:00.000123Z`.

#### Header fields

`hostname`, `app-name`, `procid` and `msgid` are visible ASCII without spaces, within the lengths in the grammar. On the command line and in the configuration, `-` means the nil value, and an empty value is an error.

#### Structured data

Structured data is a list of **elements**, each an identifier followed by `name="value"` **parameters**:

```text
[order@32473 id="1017" total="9.50"][origin ip="192.0.2.7"]
```

- Elements follow one another with **nothing** between them.
- An element's identifier (`SD-ID`) may appear **only once** in a message. A parameter name may repeat within an element.
- Names without `@` are registered with IANA. To invent your own, add `@` and a private enterprise number; `32473` is reserved for examples.
- Inside a value, `"`, `\` and `]` are written `\"`, `\\` and `\]`. A `\` before any other character is just a backslash, and both characters are kept. A `]` with no backslash makes the message invalid.
- Values are UTF-8 and may hold any character, a line feed included.

#### MSG and the byte order mark

`msg` is free text. A sender that writes UTF-8 **must begin it with the byte order mark**, the three bytes `EF BB BF` ([section 6.4](https://www.rfc-editor.org/rfc/rfc5424#section-6.4)). It tells the receiver how to read what follows. Without it, the encoding is unknown.

`send` puts the mark in front of every non-empty message that is valid UTF-8 and does not start with one already. A line that is not UTF-8 is sent as it is, without one. An empty message sends **no** `msg`, and no space before it.

The first message of [Example session](#example-session), in bytes:

```text
00000000: 3c31 333e 3120 3230 3236 2d31 322d 3236  <13>1 2026-12-26
00000010: 5430 393a 3030 3a30 305a 2077 6562 3120  T09:00:00Z web1
00000020: 7368 6f70 2037 202d 202d 20ef bbbf 6361  shop 7 - - ...ca
00000030: 66c3 a9                                  f..
```

| Offset | Bytes | Field |
|---|---|---|
| 0x00 | `3c 31 33 3e` | PRI `<13>`: `user.notice` |
| 0x04 | `31 20` | VERSION `1`, space |
| 0x06 | `32 30 ... 5a 20` | TIMESTAMP `2026-12-26T09:00:00Z`, space |
| 0x1b | `77 65 62 31 20` | HOSTNAME `web1`, space |
| 0x20 | `73 68 6f 70 20` | APP-NAME `shop`, space |
| 0x25 | `37 20` | PROCID `7`, space |
| 0x27 | `2d 20` | MSGID nil, space |
| 0x29 | `2d 20` | STRUCTURED-DATA nil, space |
| 0x2b | `ef bb bf` | byte order mark |
| 0x2e | `63 61 66 c3 a9` | MSG `café` (the `é` is two bytes) |

### Framing

#### UDP

**One datagram is one message** ([RFC 5426 section 3.1](https://www.rfc-editor.org/rfc/rfc5426#section-3.1)). Nothing is added before or after it: no newline, no length.

#### TCP

TCP is a stream, so the sender must mark where each message ends. RFC 6587 records two ways, and the collector tells them apart **by the first byte of each frame**:

```abnf
stream        = *( *( CR / LF ) frame )
frame         = octet-counted / lf-terminated
octet-counted = msg-len SP message
msg-len       = %d49-57 *8DIGIT          ; the length of message, in bytes
lf-terminated = message [ CR ] LF        ; message starts with "<"
```

| First byte | Framing |
|---|---|
| `1` to `9` | **Octet counting.** The number is the length of the message in bytes, then one space, then exactly that many bytes. The message may hold any byte, LF included |
| `<` | **LF terminated.** The message ends at the next LF. A CR just before that LF belongs to the line ending |
| CR, LF | Ignored between frames |
| anything else | A framing error: the collector closes the connection |

A sender may change from one kind to the other between messages, and the collector must cope.

The count is of **bytes**, not characters. `<13>1 - - - - - - ` followed by the mark and `café` is 26 bytes:

```text
C: 26 <13>1 - - - - - - \xef\xbb\xbfcaf\xc3\xa9
```

The same message with LF framing:

```text
C: <13>1 - - - - - - \xef\xbb\xbfcaf\xc3\xa9\n
```

`send` writes `lf-terminated` frames with a bare LF. A message that holds a LF, or ends with a CR, cannot be sent that way, and `send` refuses it.

### Message size

`max-size` is the longest message a program handles, not counting TCP framing. RFC 5424 section 6.1 requires at least 480 bytes and suggests at least 2048.

**Sending.** A message longer than `max-size` is cut at the end. If the `msg` text is UTF-8, the cut does not split a character. A warning is logged. If everything before the text (header, structured data, space and mark) is already longer than `max-size`, nothing is sent and it is an error: cutting there would destroy the message.

**Collecting.** A longer message is cut to its first `max-size` bytes, which are then handled like any message; a warning is logged. Over TCP the rest of the frame is read and thrown away, without being stored, and the next frame follows as usual. A cut may split a character or break the structured data; the message is then shown with escapes, or reported as `invalid`.

UDP cannot carry more than 65507 bytes, and some systems refuse much less by default (macOS: 9216). A datagram the system will not send is an error.

### Timing

- There are no replies, keepalives or retransmissions.
- `send` over TCP gives each connection attempt and each write `timeout` seconds.
- The collector closes a TCP connection that has completed no message for `idle-timeout` seconds, counted from the connection or the last complete message. Bytes that complete nothing do not restart it.
- UDP may lose, repeat or reorder datagrams. The collector writes what arrives, in the order it arrives. Messages from one TCP connection are written in the order sent.

### States

The sender has no states. A collector's TCP connection has these:

| State | Event | Action | Next state |
|---|---|---|---|
| Between frames | `1`-`9` | Start a count | Counting |
| Between frames | `<` | Start a message | Line |
| Between frames | CR, LF | Ignore | Between frames |
| Between frames | other byte | Log, close | Closed |
| Counting | digit, at most 9 in all | Extend the count | Counting |
| Counting | space | | Body |
| Counting | anything else, or a tenth digit | Log, close | Closed |
| Body | the counted bytes have arrived | Handle the message | Between frames |
| Line | LF | Handle the message | Between frames |
| any | EOF or error | Discard an unfinished frame | Closed |
| any | `idle-timeout` | Discard, close | Closed |

### What the collector writes

Each message becomes exactly **one line**, ending in LF.

A message is **valid** if it matches the grammar and rules above. A version other than `1`, a missing field, two spaces between fields, a bad timestamp, a repeated SD-ID or an unterminated value all make it invalid. `msg` is never a reason: any bytes are allowed there.

An empty datagram is ignored.

#### Escaping

Messages are written by strangers, and a line feed in one could forge a whole log line, while terminal control sequences could rewrite your screen. So in `text` and `raw` output, **every control character** (U+0000 to U+001F and U+007F to U+009F, TAB included) is written as `#` and its code as three octal digits, and **every byte that is not part of valid UTF-8** is written the same way:

| In the message | Written |
|---|---|
| LF | `#012` |
| TAB | `#011` |
| ESC | `#033` |
| U+009B (bytes `c2 9b`) | `#233` |
| the byte `ff` | `#377` |

#### `text`

```text
facility.severity TIMESTAMP HOSTNAME APP-NAME PROCID MSGID STRUCTURED-DATA[ MSG]
```

The header fields are written as received, `-` for nil. `STRUCTURED-DATA` is written as received, escapes and all. `MSG` is written without its byte order mark; it and the space before it are left out if there is no text. All of it is [escaped](#escaping).

```text
local4.notice 2026-12-26T09:00:00.000123Z web1.example.com shop 4242 ORDER [order@32473 id="1017"] paid
```

An invalid message is written as `invalid`, a space, and the whole message, escaped. The reason is logged.

```text
invalid <34>Oct 11 22:14:15 mymachine su: failed
```

#### `raw`

The message as received, escaped, mark and all, valid or not.

#### `json`

One JSON object with no line breaks, keys in this order:

```json
{"facility":"local4","severity":"notice","timestamp":"2026-12-26T09:00:00Z","hostname":"web1","app_name":"shop","procid":null,"msgid":"ORDER","structured_data":[{"id":"order@32473","params":[{"name":"id","value":"1017"}]}],"msg":"paid"}
```

| Key | Value |
|---|---|
| `facility`, `severity` | names |
| `timestamp`, `hostname`, `app_name`, `procid`, `msgid` | a string, or `null` for nil |
| `structured_data` | an array of elements in message order, `[]` for nil. Each `params` keeps the order and any repeated names; values are **unescaped** |
| `msg` | the text without its mark; `null` if the message has no `msg` part, `""` if it is present and empty. Bytes that are not UTF-8 become U+FFFD |

An invalid message is `{"invalid":"..."}`, holding the whole message with U+FFFD for bytes that are not UTF-8.

Strings are escaped as [RFC 8259 section 7](https://www.rfc-editor.org/rfc/rfc8259#section-7) requires, so a line feed appears as `\n` and the object stays on one line. JSON output is meant for programs: unlike `text` and `raw`, it does not protect a terminal from U+007F to U+009F.

#### Filtering

With `--min-severity`, a valid message is written only if its severity is that one or worse (a number as low or lower). Invalid messages are always written.

### Example session

`C:` is sent by the sender. There is nothing from the collector to show: it never sends a byte. Three messages on one TCP connection, the first two counted and the third ending in LF:

```text
(sender connects)
C: 51 <13>1 2026-12-26T09:00:00Z web1 shop 7 - - \xef\xbb\xbfcaf\xc3\xa9
C: 77 <165>1 2026-12-26T09:00:01Z web1 shop 7 ORDER [order@32473 id="1017"] \xef\xbb\xbfpaid
C: <11>1 2026-12-26T09:00:02Z web1 shop 7 - - \xef\xbb\xbfpayment failed\n
(sender closes)
```

The collector writes:

```text
user.notice 2026-12-26T09:00:00Z web1 shop 7 - - café
local4.notice 2026-12-26T09:00:01Z web1 shop 7 ORDER [order@32473 id="1017"] paid
user.err 2026-12-26T09:00:02Z web1 shop 7 - - payment failed
```

Over UDP, the same three messages are three datagrams without the counts and the `\n`.

### Error and edge-case examples

The collector never replies, so each example shows what it writes, or what it does with the connection. Byte order marks are left out here.

**Invalid messages.** Each is written as `invalid ...`, and the connection stays open:

| Message | Why |
|---|---|
| `hello` (over UDP) | no PRI |
| `<192>1 - - - - - - x` | priority above 191 |
| `<013>1 - - - - - - x` | leading zero |
| `<13>2 - - - - - - x` | unknown version |
| `<13>1 - - - - - x` | a header field is missing |
| `<13>1 2026-02-29T09:00:00Z - - - - - x` | 2026 is not a leap year |
| `<13>1 2026-12-26t09:00:00Z - - - - - x` | lower case `t` |
| `<13>1 - - - - - [a@1][a@1]` | SD-ID repeated |
| `<13>1 - - - - - [a@1 k="v]"] x` | `]` not escaped |

**Valid, if surprising:**

| Message | `text` output |
|---|---|
| `<13>1 - - - - - - ` (ends in a space) | `user.notice - - - - - -` |
| `<13>1 - - - - - [a@1] [b@1]` | `user.notice - - - - - [a@1] [b@1]`: after the space, `[b@1]` is `msg` |
| `<13>1 - - - - - - one`, LF, `two` (over UDP) | `user.notice - - - - - - one#012two` |

**Split delivery.** This is one message, however long the pauses (up to `idle-timeout`):

```text
C: 2
   (pause)
C: 0 <13>1 - -
   (pause)
C:  - - - - ok
```

**Several in one write:**

```text
C: 19 <13>1 - - - - - - a19 <13>1 - - - - - - b<13>1 - - - - - - c\n
```

**Framing errors.** The connection is closed; messages before the error are kept, and other connections are not affected:

| Sent | Why |
|---|---|
| `hello\n` | starts with neither a digit nor `<` |
| `018 <13>...` | a count cannot start with `0` |
| `18<13>...` | no space after the count |
| `1234567890 ` | more than nine digits |

**Truncated.** A sender that closes in the middle of a frame, such as `40 <13>1 - - -` and then EOF, or `<13>1 - - - - - - half` without its LF, loses that message only. Nothing is written for it.

## Behavior

### Sending

- **R1.** `--help` and `--version` work and exit with status 0.
- **R2.** `send MESSAGE` sends one datagram holding one message in the [format](#message-format) above, with the given header fields, and the mark before the text.
- **R3.** `--facility` and `--severity` set the [priority](#priority).
- **R4.** Without the flags, the header holds the [current time](#timestamp), the system's host name, `syslogr`, the process id and `-`.
- **R5.** A bad header field, timestamp, facility or severity is a usage error, and nothing is sent.
- **R6.** `--sd` builds [structured data](#structured-data-on-the-command-line) with correct escaping.

### Collecting

- **R7.** `collect` binds, then logs `listening on udp HOST:PORT` and `listening on tcp HOST:PORT` (for each transport in use) with the addresses actually bound. Both sockets are bound before either line is logged. An address that cannot be bound is exit status 1.
- **R8.** Each message is written as one [escaped](#escaping) line, promptly: output is flushed whenever nothing more is waiting to be written.
- **R9.** A valid header is shown in [`text`](#text) format.
- **R10.** An invalid message is reported as `invalid`, and collecting goes on.
- **R11.** Structured data is parsed, and [`json`](#json) output shows its parts.

### TCP

- **R12.** `send --transport tcp` writes [octet-counted](#tcp) frames, or LF-terminated ones with `--framing lf`, and then closes. A message that LF framing cannot carry is a usage error, found before connecting.
- **R13.** Without `MESSAGE`, `send` turns each line of standard input (LF or CR LF) into one message, as soon as it is read, skipping empty lines. Over TCP all use one connection.
- **R14.** The collector reads octet-counted frames, split or joined in any way.
- **R15.** It reads LF-terminated frames, also mixed with counted ones.
- **R16.** A framing error closes that connection only. An unfinished frame is discarded.

### Robustness

- **R17.** Long messages are cut as in [Message size](#message-size), by the sender and the collector.
- **R18.** While `max-clients` TCP connections are open, a further one is closed at once. An idle one is closed after `idle-timeout`. A closed connection frees its place.
- **R19.** Senders do not delay one another, over either transport, and output lines are never mixed together.
- **R20.** `--output` appends to a file and `--min-severity` [filters](#filtering). A file that cannot be opened is exit status 1.
- **R21.** On Ctrl-C (SIGINT), the collector stops receiving, writes the messages it had already received in full, and exits with status 0 within a few seconds, with connections still open.
- **R22.** `send` reports a failure to connect or send with the address, such as `127.0.0.1:5514`. A connection attempt that gets no answer within `timeout` gives a message containing `timed out`.

### Both

- **R23.** Settings follow the precedence and validation in [Configuration](#configuration).
- **R24.** TCP connections opening and closing are logged at `info` with the sender's address. Nothing received from the network is logged without escaping.

## Structured data on the command line

`--sd` takes one of two forms:

| Form | Meaning |
|---|---|
| `ID` | an element with this identifier |
| `ID NAME=VALUE` | a parameter of that element |

`ID` ends at the first space, and `NAME` at the first `=` after it. `VALUE` is everything that follows, spaces, quotes and further `=` included; it may be empty. `ID` and `NAME` must be valid `sd-name`s. Give the value as it is: `send` does the escaping.

Flags with the same `ID` add to one element, in the order given. Elements appear in the order their `ID` was first given.

```text
--sd 'order@32473 id=1017' --sd 'flag@32473' --sd 'order@32473 note=a "b" [c]'
```

gives

```text
[order@32473 id="1017" note="a \"b\" [c\]"][flag@32473]
```

## Limits and timeouts

| Limit | Value |
|---|---|
| Message | `max-size`, default 2048 bytes (480 to 65535) |
| Octet count | 9 digits |
| Header fields | 255, 48, 128 and 32 bytes |
| `sd-name` | 32 bytes |
| TCP connections | `max-clients`, default 64 |
| Messages waiting to be written | bounded; when full, TCP senders wait and UDP datagrams may be lost |
| Idle connection | `idle-timeout`, default 600 s |
| Sender: connect and each write | `timeout`, default 10 s |

## Errors and exit codes

| Status | Meaning | Examples |
|---|---|---|
| 0 | Success | the messages were handed to the system, the collector stopped on Ctrl-C |
| 1 | Something went wrong with the network or a file | cannot connect or bind, timeout, connection lost, cannot write output |
| 2 | Something is wrong with what you gave the program | unknown flag, bad header field, value out of range, bad configuration, message that does not fit |

Status 0 from `send` does **not** mean that a collector got anything: the protocol gives no way to know.

Error messages go to stderr, say what was being attempted, and never include a Rust panic.

## Acceptance criteria

- `cargo run -p draugr-harness -- 18 --bin <path to syslogr>` passes every stage.
- `syslogr send` to `syslogr collect` works over UDP, and over TCP with both framings.
- Unit tests cover the parser (every rule in [the invalid examples](#error-and-edge-case-examples)), the encoder, and frame reading fed one byte at a time.
- Integration tests run the collector on a loopback port chosen by the system.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
- No `unwrap`, `expect` or panic is reachable from input or I/O.
