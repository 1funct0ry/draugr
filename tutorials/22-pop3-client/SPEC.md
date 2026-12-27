# 22. POP3 client: specification

## Scope

You build `popr`, a command line POP3 client. It logs in to a mailbox, says what is in it, prints messages, deletes them, and downloads the ones you do not have yet.

POP3 is defined by [RFC 1939](https://www.rfc-editor.org/rfc/rfc1939). [RFC 2449](https://www.rfc-editor.org/rfc/rfc2449) adds extensions and changes one length limit, and [RFC 8314](https://www.rfc-editor.org/rfc/rfc8314) says that mail should be read over TLS.

**Implemented:** the greeting; `USER`, `PASS`, `APOP`; `STAT`, `LIST`, `RETR`, `DELE`, `NOOP`, `RSET`, `QUIT`; the optional commands `TOP` and `UIDL`.

**Left out:**

- **TLS.** `std` has none. That means no port 995 and no `STLS` ([RFC 2595](https://www.rfc-editor.org/rfc/rfc2595)), so `popr` is for test servers and networks you trust. You will meet TLS in tutorial 52.
- **`AUTH` (SASL)** ([RFC 5034](https://www.rfc-editor.org/rfc/rfc5034)).
- **`CAPA`** and the rest of RFC 2449. `popr` tries an optional command and reports the server's `-ERR` if it is refused. A response code such as `[IN-USE]` is printed as part of the server's text.
- **Pipelining.** `popr` sends one command and reads its whole response before the next.
- **Reading mail.** Headers, MIME and character sets are not interpreted. A message is a run of bytes.

The command line, the output, the files, the configuration, the limits and the exit statuses are this tutorial's own rules. So are the places below that are **stricter than the RFC requires**; each is marked *(our choice)*.

## Command line

```text
popr banner
popr stat
popr list [N]
popr uidl [N]
popr show <N>
popr top <N> [-n|--lines <K>]
popr delete <N>...
popr fetch <DIR> [--delete]
popr shell
popr --help | --version

flags, on any command: [--host <HOST>] [--port <PORT>] [-u|--user <NAME>]
                       [--password-file <FILE>] [--apop] [--allow-cleartext]
                       [--timeout <SECS>] [--max-size <BYTES>] [--config <FILE>]
```

| Command | Effect | Logs in |
|---|---|---|
| `banner` | Print the text of the server's greeting | no |
| `stat` | Print the number and total size of the messages | yes |
| `list` | Print each message's number and size | yes |
| `uidl` | Print each message's number and unique id | yes |
| `show` | Print message `N` | yes |
| `top` | Print the header of message `N` and its first `K` body lines | yes |
| `delete` | Delete the named messages, all of them or none | yes |
| `fetch` | Save the messages that `DIR` does not hold yet | yes |
| `shell` | Run several commands in one session, read from standard input | yes |

| Flag | Meaning | Environment variable | Default | Allowed |
|---|---|---|---|---|
| `--host` | Server to connect to | `POPR_HOST` | `127.0.0.1` | IP address or host name |
| `--port` | Server port | `POPR_PORT` | `110` | 1 to 65535 |
| `-u`, `--user` | Mailbox name | `POPR_USER` | none | 1 to 200 visible ASCII characters (`0x21` to `0x7E`) |
| `--password-file` | File whose first line is the password | see [Passwords](#passwords) | none | a path |
| `--apop` | Log in with `APOP` | none | off | |
| `--allow-cleartext` | Permit `USER`/`PASS` to a server that is not this machine | none | off | |
| `--timeout` | Seconds to wait to connect, and for each read or write | `POPR_TIMEOUT` | `30` | 1 to 3600 |
| `--max-size` | Largest message accepted, in bytes | `POPR_MAX_SIZE` | `67108864` | 1 to 1099511627776 |
| `-n`, `--lines` | Body lines for `top` | none | `0` | 0 to 4294967295 |
| `--delete` | `fetch` also deletes what it has saved | none | off | |
| `--config` | A TOML file | `POPR_CONFIG` | none | a path |

A message number `N` is 1 to 4294967295.

Standard output carries only what was asked for. Messages and logs go to standard error. `RUST_LOG` controls logging; without it, the level is `warn`.

### Output

| Command | Standard output |
|---|---|
| `banner` | the greeting text after `+OK `, then LF |
| `stat` | `messages: COUNT`, LF, `octets: SIZE`, LF |
| `list` | one `N SIZE` line per message, LF ended, in the server's order |
| `uidl` | one `N UNIQUE-ID` line per message |
| `show`, `top` | the message bytes, exactly: CRLF line endings, dot-stuffing removed |
| `delete` | `deleted N`, one line per number, **only after** the server has accepted `QUIT` |
| `fetch` | one line per newly saved message: the file name, not the directory |

Control characters other than TAB in server text that `popr` prints in `banner` or in an error message become `?`. Message bytes are not changed.

### Passwords

There is no flag that takes the password itself: other users of the machine can read a command line. The password comes from the first of these that is present:

1. `--password-file FILE`
2. the environment variable `POPR_PASSWORD`
3. `password_file` in the configuration file

From a file, `popr` takes the bytes before the first LF, without one CR before it. A password is 1 to 248 bytes, each printable ASCII (`0x20` to `0x7E`); spaces count, including at the ends.

A command that logs in needs a user name and a password. A missing or invalid one is a usage error, found before anything is connected. `banner` needs neither and ignores both.

### Cleartext passwords

`USER` and `PASS` send the password as it is. Before connecting, `popr` resolves the host. If **any** of its addresses is not a loopback address (`127.0.0.0/8` or `::1`), a command that would log in with `USER`/`PASS` is refused with a message containing `cleartext`, unless `--allow-cleartext` is given *(our choice)*.

`APOP` never sends the password, so the rule does not apply to it. The mail itself still travels unprotected either way.

## Configuration

`--config` (or `POPR_CONFIG`) names a TOML file. No file is read unless one is named. A named file that cannot be read is an error.

```toml
# popr.toml
[client]
host = "127.0.0.1"
port = 110
user = "mrose"
password_file = "mrose.password"
apop = false
allow_cleartext = false
timeout = 30
max_size = 67108864
```

The table and every key are optional. An unknown table or key, a value of the wrong type, or a value outside the allowed range is an error. A relative `password_file` is relative to the directory you run `popr` in.

For each setting, the first of these that is present wins: **flag, environment variable, configuration file, default**. `--apop` and `apop = true` both turn `APOP` on, and likewise for cleartext.

## Protocol

### Overview

There are two roles. The **server** holds a **maildrop** (one user's mailbox) and listens on TCP port **110**. The **client** connects, and the **server speaks first** with a one-line **greeting**. From then on the client sends a **command**, and the server answers it with one **response**. They take strict turns.

A session goes through three states (RFC 1939 [section 3](https://www.rfc-editor.org/rfc/rfc1939#section-3)):

1. **AUTHORIZATION**: the client says who it is.
2. **TRANSACTION**: the server has locked the maildrop, and the client looks, reads and marks messages for deletion.
3. **UPDATE**: the client has said `QUIT`. The server now removes the marked messages, releases the lock and closes.

**Nothing is removed except in UPDATE.** If the connection is lost any other way, the server keeps every message (RFC 1939 [section 6](https://www.rfc-editor.org/rfc/rfc1939#section-6)). This is the most important fact in the protocol.

`popr` plays the client only. You will write a POP3 server in tutorial 25.

### Message format

```abnf
command       = keyword *( SP argument ) CRLF
greeting      = "+OK" [ SP text ] CRLF
single-line   = status [ SP text ] CRLF
status        = "+OK" / "-ERR"
multi-line    = single-line *data-line "." CRLF    ; only after "+OK"
data-line     = <any bytes> CRLF                   ; dot-stuffed, see below

scan-listing  = number SP size [ SP text ]
uid-listing   = number SP unique-id
drop-listing  = "+OK" SP count SP size [ SP text ]
unique-id     = 1*70( %x21-7E )
number        = 1*DIGIT                            ; 1 or more
size          = 1*DIGIT
count         = 1*DIGIT
```

- A **keyword** is 3 or 4 letters. Servers accept any case; `popr` sends upper case.
- A **status** is exactly `+OK` or `-ERR`, in upper case. It is followed by a space or by the CRLF; `+OKAY` is not a status.
- The **text** is for people. Never decide anything from it, except in the responses to `STAT`, `LIST` and `UIDL`, whose single-line forms carry data there.
- A **size** is the message's length in octets (bytes), counting each line ending as two, CR and LF. It counts the message itself, not the dots added for transmission.
- A **message number** counts from 1 and is fixed for the length of one session. It may mean a different message in the next one.
- A **unique-id** names a message across sessions. It is made of printable characters with no space, and two different messages should not share one (identical copies may).

### Framing

#### Lines

Every line ends with CR LF. A response's first line, the greeting included, is at most **512 bytes, CRLF included** (RFC 1939 [section 3](https://www.rfc-editor.org/rfc/rfc1939#section-3)). A longer one is an error. A command is at most **255 bytes, CRLF included** (RFC 2449 [section 4](https://www.rfc-editor.org/rfc/rfc2449#section-4)); the limits on user names and passwords above keep `popr` within it.

A status line that ends in a bare LF is invalid *(our choice)*.

A single read may return part of a line, or several lines. Neither changes their meaning.

#### Multi-line responses

`LIST` and `UIDL` without an argument, `RETR` and `TOP` answer with a status line and then any number of data lines. After `+OK`, the response ends with a line holding only a dot: `.` CR LF. After `-ERR` there are no data lines.

Data may itself have lines that start with a dot. The sender therefore adds one dot to the front of **every** data line that starts with a dot. This is **byte-stuffing**, often called dot-stuffing. The receiver reads each line and:

| The line, between two CRLFs, is | Meaning | Data |
|---|---|---|
| `.` | end of the response | none |
| starts with `.` and is longer | a stuffed line | the line without its first dot |
| anything else | a plain line | the line |

"Between two CRLFs" matters. **A line ends only at CR LF.** A lone LF or CR is an ordinary byte of the data *(our choice; RFC 5322 does not allow either in a message, but they occur)*. So the bytes `a LF . CR LF` are one data line `a LF .`, not an end marker.

The CRLF at the end of each data line belongs to the message. The final `.` CR LF does not.

A data line longer than **1048576 bytes**, CRLF included, is an error *(our choice)*. RFC 5322 limits mail lines to 1000, but real mail breaks that.

### Commands and replies

Every command may be answered by `-ERR` with a reason. A `-ERR` leaves the session in the state it was in, except where noted.

| Command | State | `+OK` carries | Lines |
|---|---|---|---|
| `USER name` | AUTHORIZATION | nothing | one |
| `PASS password` | AUTHORIZATION, directly after a successful `USER` | nothing | one |
| `APOP name digest` | AUTHORIZATION | nothing | one |
| `STAT` | TRANSACTION | count and size | one |
| `LIST` | TRANSACTION | scan listings | many |
| `LIST n` | TRANSACTION | one scan listing | one |
| `UIDL` | TRANSACTION | unique-id listings | many |
| `UIDL n` | TRANSACTION | one unique-id listing | one |
| `RETR n` | TRANSACTION | the message | many |
| `TOP n k` | TRANSACTION | header, empty line, `k` body lines | many |
| `DELE n` | TRANSACTION | nothing | one |
| `NOOP` | TRANSACTION | nothing | one |
| `RSET` | TRANSACTION | nothing | one |
| `QUIT` | AUTHORIZATION or TRANSACTION | nothing | one |

#### The greeting

```text
S: +OK POP3 server ready <1896.697170952@dbc.mtview.ca.us>\r\n
```

A greeting that starts `-ERR` means the server will not serve you. A server that supports `APOP` puts a **timestamp** in its greeting: the text from a `<` to the next `>`, brackets included.

#### USER and PASS

```text
C: USER mrose\r\n
S: +OK mrose is a real hoopy frood\r\n
C: PASS secret\r\n
S: +OK mrose's maildrop has 2 messages (320 octets)\r\n
```

`PASS` takes the whole rest of the line, spaces included. Refusals look like:

```text
S: -ERR sorry, no mailbox for frated here\r\n
S: -ERR invalid password\r\n
S: -ERR [IN-USE] maildrop already locked\r\n
```

#### APOP

Instead of the password, the client sends an [MD5](https://www.rfc-editor.org/rfc/rfc1321) digest of the greeting's timestamp followed directly by the password (RFC 1939 [section 7](https://www.rfc-editor.org/rfc/rfc1939#section-7)), written as 32 lower-case hexadecimal digits.

With the timestamp `<1896.697170952@dbc.mtview.ca.us>` and the password `tanstaaf`, the digest is of the bytes `<1896.697170952@dbc.mtview.ca.us>tanstaaf`:

```text
C: APOP mrose c4c9334bac560ecc979e58001b3e22fb\r\n
S: +OK maildrop has 1 message (369 octets)\r\n
```

`popr` uses the first `<` in the greeting and the first `>` after it. If there is no such pair, or the text between them is not visible ASCII, the server does not offer `APOP`: an error containing `APOP`. `popr` never falls back to `USER`/`PASS`.

APOP is old: MD5 is broken, and anyone who sees the exchange can guess passwords against it. It is here because many test servers offer it and it shows how a challenge keeps a password off the wire.

#### STAT

```text
C: STAT\r\n
S: +OK 2 320\r\n
```

#### LIST

```text
C: LIST\r\n
S: +OK 2 messages (320 octets)\r\n
S: 1 120\r\n
S: 2 200\r\n
S: .\r\n
```

An empty maildrop still sends the end line. With a number, the listing is on the status line:

```text
C: LIST 2\r\n
S: +OK 2 200\r\n
C: LIST 3\r\n
S: -ERR no such message, only 2 messages in maildrop\r\n
```

Messages marked deleted are not listed, so numbers may have gaps. A scan listing may carry extra text after the size; ignore it.

#### UIDL

```text
C: UIDL\r\n
S: +OK\r\n
S: 1 whqtswO00WBw418f9t5JxYwZ\r\n
S: 2 QhdPYR:00WBw1Ph7x7\r\n
S: .\r\n
C: UIDL 2\r\n
S: +OK 2 QhdPYR:00WBw1Ph7x7\r\n
```

Nothing may follow a unique-id.

#### RETR

```text
C: RETR 1\r\n
S: +OK 120 octets\r\n
S: Subject: dots\r\n
S: \r\n
S: ..one dot\r\n
S: ..\r\n
S: .\r\n
```

The message is `Subject: dots`, an empty line, `.one dot` and a line holding one dot, each ending in CRLF.

#### TOP

```text
C: TOP 1 1\r\n
S: +OK\r\n
S: Subject: dots\r\n
S: \r\n
S: ..one dot\r\n
S: .\r\n
```

`k` may be 0 (the header and the empty line). If `k` is more than the body has, the whole message is sent.

#### DELE, RSET, NOOP

```text
C: DELE 1\r\n
S: +OK message 1 deleted\r\n
C: DELE 1\r\n
S: -ERR message 1 already deleted\r\n
C: NOOP\r\n
S: +OK\r\n
C: RSET\r\n
S: +OK maildrop has 2 messages (320 octets)\r\n
```

`DELE` only **marks** a message. `RSET` removes every mark.

#### QUIT

```text
C: QUIT\r\n
S: +OK dewey POP3 server signing off\r\n
```

In TRANSACTION, `QUIT` enters UPDATE. A reply of `-ERR` means some marked messages were not removed.

### States

```text
            connect, greeting
                  |
                  v
          +---------------+   QUIT
          | AUTHORIZATION |------------------> closed
          +---------------+
     PASS or APOP |  +OK
                  v
          +---------------+   QUIT     +--------+
          |  TRANSACTION  |----------->| UPDATE |---> closed
          +---------------+            +--------+
                  |
                  | connection lost, or the server's autologout
                  v
             closed, nothing removed
```

A command sent in the wrong state gets `-ERR`. `popr` never does this: its own code should make it impossible.

### Timing

- The server may close an idle connection after at least 10 minutes, without a word and without removing anything.
- `timeout` applies to each connection attempt and to each read and write: the longest `popr` waits for the server to do **something**. A large message that keeps arriving is never cut off. Every address of a host name is tried in the order the system gives them.
- Nothing is retried. A command whose reply never arrives may or may not have been carried out.

### How `popr` ends a session

| What happened | What `popr` does |
|---|---|
| The work succeeded | `QUIT`, read the reply |
| `-ERR` to `USER`, `PASS`, `APOP`, or to a command when nothing is marked | `QUIT`, read the reply, exit 3 |
| `-ERR` to a command when something is marked | `RSET`, then `QUIT`, exit 3 |
| Invalid, oversized or truncated response, timeout, or a local error such as a full disk | close **without** `QUIT`, so that nothing is removed |
| Ctrl-C | close without `QUIT`, exit 130 |

After `-ERR` to the greeting, `popr` sends nothing and closes. In the two `-ERR` rows, a failure of the `RSET` or `QUIT` that follows does not change the exit status.

If `QUIT` fails or gets no reply after work that removes nothing, the work is still good: log a warning and exit 0.

### Deleting

`delete` sends `DELE` for each number in turn, then `QUIT`. Repeated numbers are sent once, in the order of their first appearance. If any `DELE` gets `-ERR`, none of the messages is deleted (`RSET`, `QUIT`, exit 3). `deleted N` lines are printed only after `+OK` to `QUIT`.

If `QUIT` gets `-ERR`, exit 3. If the connection ends or times out before the reply, exit 1 with a message containing `unknown`: the server may or may not have removed the messages.

### Fetching

`fetch DIR` creates `DIR` if needed, logs in, sends `UIDL`, and reads the whole listing. Then, for each entry in listing order:

1. Work out the file name from the unique-id.
2. If the file already exists, skip the download.
3. Otherwise send `RETR`, write the message to a temporary file in `DIR`, flush it to the disk, and rename it to the file name. Print the file name.
4. With `--delete`, send `DELE` **now**, after the file is safe, also for a message that was skipped.

Then `QUIT`. A server without `UIDL` answers `-ERR`; `popr` reports it and exits 3.

The **file name** is the unique-id with every byte other than `a` to `z`, `0` to `9`, `-` and `_` written as `%` and two lower-case hex digits, followed by `.eml`. The unique-id comes from the server, so it must never be used as a path as it is. Upper-case letters are encoded too, because some file systems do not tell `A.eml` from `a.eml`.

| Unique-id | File name |
|---|---|
| `msg-1_a` | `msg-1_a.eml` |
| `Ab` | `%41b.eml` |
| `../x` | `%2e%2e%2fx.eml` |

No temporary file may remain, whether `fetch` succeeds, fails or is interrupted. Files already saved stay. With `--delete`, a failure or interruption after some `DELE`s removes **nothing** from the server, because `QUIT` is never sent (or `RSET` is sent first); the next run skips the saved files and deletes them then.

If `QUIT` gets `-ERR` after `--delete`, exit 3. If it gets no reply, exit 1 with `unknown`.

### Shell

`popr shell` logs in, then reads commands from standard input, one per line, and runs them in the same session. A line ends at LF; one CR before it is removed. Commands are words separated by spaces, in any case:

| Line | Sends | Standard output |
|---|---|---|
| `stat` | `STAT` | as `popr stat` |
| `list`, `list N` | `LIST` | as `popr list` |
| `uidl`, `uidl N` | `UIDL` | as `popr uidl` |
| `show N` | `RETR N` | as `popr show` |
| `top N K` | `TOP N K` | as `popr top` |
| `dele N` | `DELE N` | `marked N` |
| `rset` | `RSET` | `restored` |
| `noop` | `NOOP` | `ok` |
| `quit` | `QUIT` | nothing |

- Output is flushed after each command. There is no prompt.
- An empty line does nothing. An unknown command, a wrong number of words or a bad number is reported on standard error (the message contains `bad command`), **nothing is sent**, and the shell goes on. A line over 1024 bytes is a bad command.
- `-ERR` is reported on standard error, and the shell goes on.
- `quit` commits the marks: exit 0 on `+OK`, 3 on `-ERR`, 1 with `unknown` if there is no reply.
- **End of input without `quit` discards the marks**: if any message is marked, send `RSET` first, then `QUIT`, warn with a message containing `discarded`, and exit 0 *(our choice)*.
- An invalid response, a timeout or a lost connection ends the shell with exit 1.

### Example sessions

`C:` is sent by the client, `S:` by the server.

`POPR_PASSWORD=secret popr list -u mrose`:

```text
(client connects)
S: +OK POP3 server ready\r\n
C: USER mrose\r\n
S: +OK\r\n
C: PASS secret\r\n
S: +OK\r\n
C: LIST\r\n
S: +OK\r\n
S: 1 120\r\n
S: 2 200\r\n
S: .\r\n
C: QUIT\r\n
S: +OK bye\r\n
(server closes, client closes)
```

`popr delete 1 9 -u mrose`, where there is no message 9:

```text
S: +OK ready\r\n
C: USER mrose\r\n                 S: +OK\r\n
C: PASS secret\r\n                S: +OK\r\n
C: DELE 1\r\n                     S: +OK\r\n
C: DELE 9\r\n                     S: -ERR no such message\r\n
C: RSET\r\n                       S: +OK\r\n
C: QUIT\r\n                       S: +OK\r\n
(exit 3, nothing on stdout, message 1 is still there)
```

`popr fetch inbox --delete -u mrose`, where `inbox` already holds `a1.eml`:

```text
S: +OK ready\r\n
C: USER mrose\r\n                 S: +OK\r\n
C: PASS secret\r\n                S: +OK\r\n
C: UIDL\r\n                       S: +OK\r\n 1 a1\r\n 2 b2\r\n .\r\n
C: DELE 1\r\n                     S: +OK\r\n
C: RETR 2\r\n                     S: +OK\r\n Subject: hi\r\n \r\n yo\r\n .\r\n
(client writes inbox/b2.eml and prints "b2.eml")
C: DELE 2\r\n                     S: +OK\r\n
C: QUIT\r\n                       S: +OK\r\n
```

### Error and edge-case examples

**Invalid responses** (exit 1, message contains `invalid`):

```text
S: OK ready\r\n                  no status
S: +ok ready\r\n                 lower case
S: +OKAY\r\n                     not followed by a space or CRLF
S: +OK ready\n                   bare LF
S: +OK 2\r\n                     to STAT: no size
S: +OK two 320\r\n               to STAT: not a number
S: 0 120\r\n                     a scan listing: number 0
S: 1 abc def\r\n                 a unique-id followed by more
```

**Refused** (exit 3, the message contains the server's text):

```text
S: -ERR too busy\r\n             as the greeting
S: -ERR invalid password\r\n     to PASS
S: -ERR no such message\r\n      to RETR
```

**Truncated** (exit 1, `incomplete`):

```text
S: +OK rea                       (closes)
S: +OK\r\nhello\r\n              to RETR, then closes: no end line
S: +OK\r\nhello\r\n.             to RETR, then closes: no CRLF after the dot
```

**Oversized** (exit 1, `too large`): a status line of more than 512 bytes, a data line of more than 1048576 bytes, a message of more than `max_size` bytes, or a listing of more than 100000 entries.

**Split delivery.** These arrive as separate reads and mean the same as one:

```text
S: +O
   (pause)
S: K\r
   (pause)
S: \nfirst\r\n.
   (pause)
S: .second\r\n.\r
   (pause)
S: \n
```

The message is `first`, CRLF, `.second`, CRLF.

**Several messages in one read.** A status line, the data lines and the end line may all arrive at once. Bytes that have been read but not yet used belong to the next response; they must not be thrown away.

**Unsolicited data.** `popr` waits for the greeting before sending anything, and for each response before the next command.

## Behavior

- **R1.** `--help` and `--version` work and exit with status 0.
- **R2.** Missing or invalid settings and arguments are usage errors, found before anything is connected.
- **R3.** `banner` connects, prints the greeting text, sends `QUIT` and reads the reply.
- **R4.** Every address of the host is tried. A failure contains `cannot connect` and `HOST:PORT`.
- **R5.** Lines are framed as in [Lines](#lines), however they are split or joined.
- **R6.** A response that is not as in [Message format](#message-format) is an error containing `invalid`.
- **R7.** `-ERR` is exit status 3, with the server's text in the message.
- **R8.** A response that ends early is an error containing `incomplete`.
- **R9.** Status lines over 512 bytes, data lines and listings over their limits are errors containing `too large`.
- **R10.** Login is `USER` then `PASS`, one command at a time, and `PASS` is not sent after a refused `USER`.
- **R11.** The password is found as in [Passwords](#passwords), and is never written to standard output, standard error or the logs.
- **R12.** `stat` prints the drop listing.
- **R13.** `list` and `list N` print scan listings.
- **R14.** `uidl` and `uidl N` print unique-id listings; an invalid unique-id is refused.
- **R15.** `show` writes the message with stuffing removed, byte for byte, **as it arrives**.
- **R16.** Only CR LF ends a line of a multi-line response.
- **R17.** `top` sends `TOP N K` and prints as `show` does.
- **R18.** A message over `max_size` is an error containing `too large`.
- **R19.** `delete` removes all the named messages or none, as in [Deleting](#deleting).
- **R20.** An outcome of `QUIT` that cannot be known is reported with `unknown`.
- **R21.** `--apop` logs in with the digest, and fails if the greeting has no timestamp.
- **R22.** `USER`/`PASS` to a server that is not on this machine is refused without `--allow-cleartext`.
- **R23.** `fetch` saves what is missing, under the names in [Fetching](#fetching).
- **R24.** `fetch` leaves no temporary or partial file.
- **R25.** `fetch --delete` sends `DELE` only after the file is in place, and commits only if everything succeeded.
- **R26.** `shell` runs commands in one session as in [Shell](#shell).
- **R27.** At end of input the shell discards deletion marks.
- **R28.** Settings follow the precedence and validation in [Configuration](#configuration).
- **R29.** A server that stays silent is an error containing `timed out`.
- **R30.** Ctrl-C (SIGINT) stops `popr` at once, sends no `QUIT`, removes any temporary file and exits with status 130.
- **R31.** When a session fails, it ends as in [How `popr` ends a session](#how-popr-ends-a-session).

## Limits and timeouts

| Limit | Value |
|---|---|
| Status line, greeting included | 512 bytes with CRLF |
| Data line | 1048576 bytes with CRLF |
| Message | `max_size`, default 64 MiB, counted after unstuffing |
| Entries in a `LIST` or `UIDL` listing | 100000 |
| Shell input line | 1024 bytes |
| Connection attempt, each read and write | `timeout`, default 30 s |

Memory use must not grow with the size of a message.

## Errors and exit codes

| Status | Meaning | Examples |
|---|---|---|
| 0 | Success | |
| 1 | Something went wrong with the network, the server's messages or your disk | cannot resolve or connect, timeout, invalid, incomplete or oversized response, cannot write a file, no timestamp for APOP |
| 2 | Something is wrong with what you gave the program | unknown flag, no password, bad number, bad configuration, cleartext refused |
| 3 | The server answered `-ERR` | wrong password, no such message, maildrop locked |
| 130 | Interrupted | Ctrl-C |

Error messages go to standard error, say what was being attempted, and never include a Rust panic. `show` and `top` may have written part of a message before failing; the exit status tells.

## Acceptance criteria

- `cargo run -p draugr-harness -- 22 --bin <path to popr>` passes every stage.
- Unit tests cover response parsing, listing parsing, unstuffing (fed one byte at a time), file names and the APOP digest.
- Integration tests run the client against a scripted server thread on a loopback port chosen by the system.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
- No `unwrap`, `expect` or panic is reachable from input or I/O.
