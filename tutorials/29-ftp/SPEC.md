# 29. FTP server and client: specification

## Scope

`porter` is an FTP server and a command line client in one binary. It implements a subset of the File Transfer Protocol.

| Document | What it covers | Used here |
|---|---|---|
| [RFC 959](https://www.rfc-editor.org/rfc/rfc959) | FTP itself | Control and data connections, replies, the commands below, stream mode, file structure, types `A` and `I` |
| [RFC 2428](https://www.rfc-editor.org/rfc/rfc2428) | `EPRT` and `EPSV` | All of it, for IPv4 |
| [RFC 3659](https://www.rfc-editor.org/rfc/rfc3659) | Extensions | `SIZE`, `MDTM`, `REST` in stream mode |
| [RFC 2389](https://www.rfc-editor.org/rfc/rfc2389) | `FEAT` | `FEAT` |
| [RFC 1123 section 4.1](https://www.rfc-editor.org/rfc/rfc1123#section-4.1) | Corrections to RFC 959 | Reply parsing, `227` parsing, idle timeout |
| [RFC 2577](https://www.rfc-editor.org/rfc/rfc2577) | Security advice | Bounce attacks, port stealing, login limits |

**Left out:** TLS (`AUTH`, `PROT`; FTP without it sends passwords in clear text), `ACCT`, `SMNT`, `REIN`, `STOU`, `APPE`, `ALLO`, `SITE`, `STAT`, `MLST`/`MLSD`, `OPTS`, types `E` and `L`, except `L 8`, record and page structure, block and compressed modes, restarting an upload, IPv6, and third-party transfers. RFC 1123 requires some of these of a full server.

**Simplified:** `porter` cannot interrupt a running transfer (RFC 959 and RFC 1123 require `ABOR` to do so); commands sent during a transfer are answered after it. `porter` does not read TCP urgent data, so one byte of an `ABOR` sent that way (as Python's `ftplib.abort` does) is lost and the command is not answered. Telnet negotiations are removed from the input and not answered. In active mode the server does not connect from port 20.

## Command line

```text
porter serve [OPTIONS]
porter ls    [OPTIONS] [--names] [PATH]
porter get   [OPTIONS] [-o LOCAL] [--continue] REMOTE
porter put   [OPTIONS] LOCAL [REMOTE]
porter --help | --version
```

`serve` options:

| Flag | Environment | Default | Meaning |
|---|---|---|---|
| `--host` | `PORTER_HOST` | `127.0.0.1` | Address to listen on |
| `--port` | `PORTER_PORT` | `2121` | Control port |
| `--root` | `PORTER_ROOT` | `.` | Directory that clients see as `/` |
| `--anonymous` | | off | Allow read-only anonymous logins |
| `--data-ports LOW-HIGH` | | any | Ports for passive data connections |
| `--timeout` | | `300` | Seconds a silent session is kept |
| `--data-timeout` | | `30` | Seconds to wait for a data connection, or for data on it |
| `--max-clients` | | `32` | Sessions at the same time |
| `--max-file-bytes` | | `1073741824` | Largest upload |
| `--config` | `PORTER_CONFIG` | none | TOML file |

Client options, for `ls`, `get` and `put`:

| Flag | Environment | Default | Meaning |
|---|---|---|---|
| `--host` | `PORTER_HOST` | `127.0.0.1` | Server name or address |
| `--port` | `PORTER_PORT` | `2121` | Control port |
| `--user` | `PORTER_USER` | `anonymous` | Login name |
| (none) | `PORTER_PASSWORD` | `porter@` | Password. There is no flag, because other users can read command lines |
| `--active` | | off | Active mode instead of passive |
| `--data-ports LOW-HIGH` | | any | Ports to listen on in active mode |
| `--timeout` | | `30` | Seconds to wait for the server |
| `--config` | `PORTER_CONFIG` | none | TOML file |

`LOW-HIGH` is two port numbers with `1 <= LOW <= HIGH <= 65535`. Timeouts and limits are at least 1.

- `ls` writes the listing of `PATH` (default: the current directory of the session) to standard output, one line per entry, ending with `\n`. With `--names` it writes names only.
- `get` downloads `REMOTE` to `LOCAL`. The default `LOCAL` is the part of `REMOTE` after its last `/`. `-o -` writes to standard output.
- `put` uploads the file `LOCAL` as `REMOTE`. The default `REMOTE` is the file name of `LOCAL`.

Logs go to standard error. The server logs `listening on <address>:<port>` at level `info`, which is shown by default.

## Configuration

Precedence: flags, then environment variables, then the file named by `--config`, then the defaults. A file that cannot be read, is not TOML, or has an unknown key or a bad value is an error.

```toml
[server]
host = "127.0.0.1"
port = 2121
root = "shared"
anonymous = false
data_ports = "50000-50100"
timeout = 300
data_timeout = 30
max_clients = 32
max_file_bytes = 1073741824

[server.users]
alice = "wonderland"

[client]
host = "127.0.0.1"
port = 2121
user = "alice"
password = "wonderland"
active = false
data_ports = "50200-50300"
timeout = 30
```

Every key is optional. A relative `root` is relative to the working directory. Users are only set in the file.

## Protocol

### Overview

FTP uses **two kinds of TCP connection**.

```text
   client                                             server
     |  control connection: commands and replies         | port 21 (here 2121)
     |-------------------------------------------------->|
     |  data connection: one file or listing, then closed|
     |<=================================================>|
```

The **control connection** lasts for the whole session. The client opens it, the server speaks first with a greeting, and then the client sends one command at a time and reads the reply. It carries no file data.

A **data connection** carries exactly one file or one listing and is then closed. Before each transfer the client and server agree who connects to whom:

- **Passive mode** (`PASV`, `EPSV`): the server listens, tells the client where, and the client connects. This works through the client's firewall, and is what most clients use.
- **Active mode** (`PORT`, `EPRT`): the client listens, tells the server where, and the server connects.

The session ends when the client sends `QUIT` and the server replies `221` and closes.

### Message format

```abnf
command    = keyword [ SP argument ] CRLF
keyword    = 3*4ALPHA
argument   = 1*(any character but CR, LF, NUL)

reply      = one-line / multi-line
one-line   = code SP text CRLF
multi-line = code "-" text CRLF *( text CRLF ) code SP text CRLF
code       = 3DIGIT
```

The argument is **everything after the first space**, unchanged: `RETR my file.txt` names a file with a space in it. Keywords are case-insensitive. Text is UTF-8.

The first digit of a reply code says what happened ([RFC 959 section 4.2](https://www.rfc-editor.org/rfc/rfc959#section-4.2)):

| First digit | Meaning | What the client does |
|---|---|---|
| `1` | Started; another reply follows | Read the next reply |
| `2` | Done | Carry on |
| `3` | Send the next command of a sequence | Send it |
| `4` | Failed now, might work later | Give up or retry |
| `5` | Failed; do not repeat as it is | Give up |

A **multi-line reply** starts with the code and a hyphen. It ends at the first later line that starts with *the same code followed by a space*. Lines in between can be anything, including lines that start with digits:

```text
211-Features:\r\n
 SIZE\r\n
211-still inside\r\n
226 also inside, the code differs\r\n
211 End\r\n
```

### Framing

**Control connection.** A line ends at LF; a CR just before it is part of the terminator. So the server also accepts a bare LF, but it always sends CRLF. A command line is at most 4096 bytes including the terminator. A longer line is answered once with `500 Line too long` and discarded up to and including its LF.

The control connection is a Telnet stream ([RFC 959 section 3.4](https://www.rfc-editor.org/rfc/rfc959#section-3.4)). Some clients put Telnet commands into it, mostly around `ABOR`. A byte `0xFF` (IAC) starts one. The server removes them before reading the line:

| Bytes | Meaning | Result |
|---|---|---|
| `FF FF` | An escaped `0xFF` | One byte `0xFF` |
| `FF FB xx`, `FF FC xx`, `FF FD xx`, `FF FE xx` | Option negotiation | All three removed |
| `FF xx`, any other `xx` | A Telnet command | Both removed |

After that, a line that holds NUL, a CR or is not valid UTF-8 is answered with `501 Syntax error`.

**Data connection, stream mode.** There is no framing. The file is every byte sent, and it ends when the sender closes the connection. A receiver cannot tell a complete file from one cut off by a clean close; only the reply on the control connection (`226`) and, if asked, `SIZE` can.

### Types

`TYPE` says how file bytes travel. A session starts in type `A`.

| Command | Meaning |
|---|---|
| `TYPE I` or `TYPE L 8` | **Image**: bytes are sent as they are |
| `TYPE A` or `TYPE A N` | **ASCII**: line ends are CRLF on the wire and LF on the server's disk |

In type `A`, the sender of a `RETR` turns every LF that does not follow a CR into CRLF; other bytes are unchanged. The receiver of a `STOR` turns every CRLF into LF; a CR not followed by LF stays. This applies however the bytes are split into reads.

```text
on disk:          61 0a 62 0d 0a 63          a\n b\r\n c
RETR in type A:   61 0d 0a 62 0d 0a 63       a\r\n b\r\n c
STOR in type A of 61 0d 0a 62 0d 63 0d 0a
stores:           61 0a 62 0d 63 0a          a\n b\r c\n
```

Listings are always sent with CRLF line ends, whatever the type.

### Commands and replies

The reply lines are fixed. Write them as shown.

Replies that can follow any command:

| Reply | When |
|---|---|
| `500 Unknown command` | Unknown keyword, or an empty line |
| `500 Line too long` | See [framing](#framing) |
| `501 Syntax error` | Missing, unwanted or malformed argument, or a bad byte |
| `502 Command not implemented` | `ACCT`, `SMNT`, `REIN`, `STOU`, `APPE`, `ALLO`, `SITE`, `STAT`, `MLST`, `MLSD`, `OPTS` |
| `530 Please log in` | Any other command before login, except `USER`, `PASS`, `QUIT`, `NOOP`, `SYST`, `FEAT`, `HELP`, `ABOR` |
| `451 Local error` | The server could not do what it should, for example read a file |

Checks are made in this order: line length and bytes, keyword, login, argument, then the rest.

#### Greeting

| Reply | When |
|---|---|
| `220 porter ready` | A new session |
| `421 Too many connections` | `max-clients` sessions are open; the server closes at once |

#### USER and PASS

```text
C: USER alice\r\n
S: 331 Password required\r\n
C: PASS wonderland\r\n
S: 230 Logged in\r\n
```

`USER` gets `331` for **every** name, so that nobody can find out which users exist. `PASS` takes the rest of the line as the password; a bare `PASS` is an empty password. Names and passwords are case-sensitive, except the anonymous names.

| Reply | When |
|---|---|
| `331 Password required` | `USER` with any name, while logged out |
| `230 Logged in` | Correct password |
| `530 Login incorrect` | Wrong name or password. Sent one second after the `PASS` arrives. The client must send `USER` again |
| `421 Too many failed logins` | Instead of the third `530` in one connection; the server then closes |
| `503 Send USER first` | `PASS` that does not directly follow a `331` |
| `503 Already logged in` | `USER` or `PASS` after `230` |

With `--anonymous`, the names `anonymous` and `ftp`, in any case, accept any password and may only read. Without it they are ordinary names.

```text
C: USER nobody\r\n
S: 331 Password required\r\n
C: PASS guess\r\n
S: 530 Login incorrect\r\n          (after one second)
```

#### QUIT, NOOP, SYST, FEAT, HELP, ABOR

```text
C: NOOP\r\n
S: 200 OK\r\n
C: SYST\r\n
S: 215 UNIX Type: L8\r\n
C: FEAT\r\n
S: 211-Features:\r\n
S:  EPRT\r\n
S:  EPSV\r\n
S:  MDTM\r\n
S:  REST STREAM\r\n
S:  SIZE\r\n
S: 211 End\r\n
C: HELP\r\n
S: 214-Commands:\r\n
S:  ...wording is yours, each line starts with a space...\r\n
S: 214 End\r\n
C: ABOR\r\n
S: 226 No transfer to abort\r\n
C: QUIT\r\n
S: 221 Goodbye\r\n
```

`NOOP`, `SYST`, `FEAT`, `ABOR` and `QUIT` take no argument. `HELP` ignores one. After `221` the server closes and ignores what else was received.

#### TYPE, MODE, STRU

```text
C: TYPE I\r\n
S: 200 Type set to I\r\n
C: TYPE A N\r\n
S: 200 Type set to A\r\n
C: MODE S\r\n
S: 200 Mode set to S\r\n
C: STRU F\r\n
S: 200 Structure set to F\r\n
C: TYPE E\r\n
S: 504 Unsupported parameter\r\n
```

The argument letters are case-insensitive. `TYPE L 8` replies `200 Type set to I`. Any other value of the three commands is `504`; no argument is `501`.

#### Paths

Clients see `--root` as `/`. A path argument is **absolute** if it starts with `/`, otherwise it is relative to the session's current directory, which starts at `/`. Paths are then resolved as text:

- empty parts and `.` are dropped;
- `..` removes the part before it, and does nothing at `/`.

So `/../../etc` means `/etc` *inside the root*. A path that would reach outside the root through a symbolic link does not exist. Files whose name starts with `.porter-` are the server's own and do not exist either.

#### PWD, CWD, CDUP

```text
C: PWD\r\n
S: 257 "/" is the current directory\r\n
C: CWD docs\r\n
S: 250 Directory changed\r\n
C: CDUP\r\n
S: 250 Directory changed\r\n
C: CWD nothing\r\n
S: 550 No such directory\r\n
```

The path in a `257` reply is between double quotes, and **each double quote in it is doubled** ([RFC 959 appendix II](https://www.rfc-editor.org/rfc/rfc959#page-63)): a directory `say "hi"` is sent as `257 "/say ""hi""" is the current directory`. `CDUP` takes no argument and is the same as `CWD ..`. `XPWD`, `XCWD`, `XCUP`, `XMKD` and `XRMD` are old names for `PWD`, `CWD`, `CDUP`, `MKD` and `RMD`.

#### PASV and EPSV

The server listens on a new port, on the same IP address that the client reached for the control connection, and replies with where.

```text
C: PASV\r\n
S: 227 Entering Passive Mode (127,0,0,1,195,80).\r\n
```

The six numbers, each 0 to 255, are the four bytes of the IPv4 address and the two bytes of the port, high byte first: port = 195 × 256 + 80 = 50000.

```text
C: EPSV\r\n
S: 229 Entering Extended Passive Mode (|||50000|)\r\n
```

`229` carries only the port; the client uses the address it already talks to. `EPSV 1` asks for IPv4 and is the same. `EPSV ALL` promises that the client will use only `EPSV` from now on.

| Command | Reply | When |
|---|---|---|
| `PASV` | `227 Entering Passive Mode (h1,h2,h3,h4,p1,p2).` | Listening |
| `EPSV`, `EPSV 1` | `229 Entering Extended Passive Mode (\|\|\|port\|)` | Listening |
| `EPSV 2`, other numbers | `522 Network protocol not supported, use (1)` | |
| `EPSV ALL` | `200 EPSV ALL accepted` | |
| `PASV`, `PORT`, `EPRT` after `EPSV ALL` | `503 EPSV ALL was sent` | |
| any of the above | `425 Cannot open data connection` | No port of `--data-ports` is free |

The server accepts only a data connection from the **same IP address as the control connection**. Others are closed, and the server keeps waiting. ([RFC 2577 section 8](https://www.rfc-editor.org/rfc/rfc2577#section-8).)

#### PORT and EPRT

The client listens and tells the server where.

```text
C: PORT 127,0,0,1,195,80\r\n
S: 200 PORT accepted\r\n
C: EPRT |1|127.0.0.1|50000|\r\n
S: 200 EPRT accepted\r\n
```

`EPRT` takes `<d>1<d>address<d>port<d>`, where `<d>` is any one character from 33 to 126, usually `|`.

| Reply | When |
|---|---|
| `200 PORT accepted`, `200 EPRT accepted` | The address is noted. Nothing connects yet |
| `501 Syntax error` | Wrong count of numbers, a number out of range, or a bad address |
| `522 Network protocol not supported, use (1)` | `EPRT` with a protocol number other than 1 |
| `504 Refused data address` | The address differs from the control connection's, or the port is below 1024 |

The last rule stops the **bounce attack**, where a client uses the server to connect to a third machine ([RFC 2577 section 3](https://www.rfc-editor.org/rfc/rfc2577#section-3)). A refused command leaves no data setup.

#### Transfers: the common sequence

`LIST`, `NLST`, `RETR` and `STOR` move data over a data connection.

```text
client                                   server
  EPSV                      ------->
                            <-------     229 (|||50000|)
  connect to 50000          ======>
  RETR notes.txt            ------->
                            <-------     150 Opening data connection
                            <======      file bytes, then close
                            <-------     226 Transfer complete
```

1. A successful `PASV`, `EPSV`, `PORT` or `EPRT` makes the **data setup**. A new one replaces the old, whose listener is closed.
2. A transfer command **takes** the data setup, whether it then succeeds or not.
3. With no data setup the reply is `425 Use PASV or PORT first`. Then the path and permissions are checked. A failure is a single `4xx` or `5xx` reply, with no `150`.
4. The server sends `150 Opening data connection`. Then it accepts (passive) or connects (active). If that does not happen within `data-timeout` seconds, or is refused, the reply is `425 Cannot open data connection`.
5. The data moves. The sender closes the data connection.
6. The server sends `226 Transfer complete`. If the data connection broke, or was silent for `data-timeout` seconds, it sends `426 Transfer aborted` instead. The session continues in either case.

#### LIST and NLST

`LIST [path]` sends one line per entry, like `ls -l`, sorted by name in byte order. The format is fixed: nine fields separated by **one** space, the name last (it may hold spaces).

```text
drwxr-xr-x 1 ftp ftp 0 Dec 26 2026 docs\r\n
-rw-r--r-- 1 ftp ftp 6 Dec 06 2026 notes.txt\r\n
```

Directories have the first form's permissions and size `0`; files the second's. The date is the file's modification date in UTC: English month abbreviation, two-digit day, four-digit year. `.`, `..`, `.porter-*` files, names that are not UTF-8 or hold CR or LF, and symbolic links that lead outside the root or nowhere are left out. If `path` is a file, the listing is its one line, with the name of the file. An argument that starts with `-` (clients send `LIST -a`) is ignored as if it were absent.

`NLST [path]` sends names only, the same entries in the same order. With an argument, each name is prefixed by the argument exactly as given and a `/` (no second `/` if it ends with one), so that the result can be passed to `RETR`. For a file it sends the argument.

An empty directory is a transfer of zero bytes. A path that does not exist is `550 No such file`.

#### RETR

```text
C: RETR notes.txt\r\n
S: 150 Opening data connection\r\n
S: 226 Transfer complete\r\n
```

`550 No such file` if the path does not exist or is not a regular file.

#### SIZE, MDTM, REST

```text
C: TYPE I\r\n
S: 200 Type set to I\r\n
C: SIZE notes.txt\r\n
S: 213 6\r\n
C: MDTM notes.txt\r\n
S: 213 20261226090000\r\n
C: REST 4\r\n
S: 350 Restarting at 4\r\n
```

`SIZE` gives the number of bytes `RETR` would send. In type `A` that would need reading the whole file, so the reply is `550 SIZE needs TYPE I`. `MDTM` gives the modification time in UTC as `yyyymmddhhmmss`. Both reply `550 No such file` for anything that is not a regular file.

`REST n`, with `n` a decimal number that fits in 64 bits, makes the next `RETR` skip the first `n` bytes of the file. It stays until the next transfer command, which uses it up; a new `REST` replaces it, and `REST 0` cancels it. It is checked when the transfer command arrives:

| Reply | When |
|---|---|
| `554 Restart needs TYPE I` | `RETR` with a non-zero offset in type `A` |
| `554 Restart position is past the end` | `RETR` with an offset larger than the file. Equal to the size is allowed and sends nothing |
| `554 Restart is only for RETR` | `STOR`, `LIST` or `NLST` with a non-zero offset |

These come after the `425` check and before `150`.

#### STOR

```text
C: STOR upload.bin\r\n
S: 150 Opening data connection\r\n
S: 226 Transfer complete\r\n
```

The file is created or replaced. The server writes to a temporary file, named `.porter-...`, in the same directory, and renames it over the target only when the client has closed the data connection cleanly. After `426` or `552` the target is as it was before, and no temporary file remains.

| Reply | When |
|---|---|
| `550 Permission denied` | Anonymous user |
| `553 Cannot use that name` | The parent directory does not exist, the target is a directory (including `/`), or the name starts with `.porter-` |
| `552 File too large` | More than `max-file-bytes` bytes arrived on the data connection; the server closes it |

`226` is sent only after the file has its final name.

#### DELE, MKD, RMD, RNFR, RNTO

```text
C: MKD inbox\r\n
S: 257 "/inbox" created\r\n
C: RNFR notes.txt\r\n
S: 350 Ready for RNTO\r\n
C: RNTO inbox/old.txt\r\n
S: 250 Renamed\r\n
C: DELE inbox/old.txt\r\n
S: 250 File deleted\r\n
C: RMD inbox\r\n
S: 250 Directory removed\r\n
```

All of them reply `550 Permission denied` to an anonymous user.

| Command | Success | Failures |
|---|---|---|
| `DELE path` | `250 File deleted` | `550 No such file`; `550 Cannot delete` for a directory |
| `MKD path` | `257 "<absolute path>" created` | `550 Cannot create directory` if it exists or has no parent |
| `RMD path` | `250 Directory removed` | `550 No such directory`; `550 Cannot remove directory` if not empty, or `/` |
| `RNFR path` | `350 Ready for RNTO` | `550 No such file` if it does not exist; `550 Cannot rename` for `/` |
| `RNTO path` | `250 Renamed` | `503 Send RNFR first`; `553 Cannot use that name` if the target exists, its parent does not, or it is inside the source |

`RNTO` must be the very next command after `350`. Any other command forgets the `RNFR`.

### States

```text
connected --USER--> wants password --PASS ok--> logged in
    ^                    |                          |
    +----- PASS wrong ---+                          |
                                        QUIT from any state closes
```

| Value | At start | Changed by |
|---|---|---|
| Login | none | `USER`, `PASS` |
| Current directory | `/` | `CWD`, `CDUP` |
| Type | `A` | `TYPE` |
| Data setup | none | `PASV`, `EPSV`, `PORT`, `EPRT`; taken by transfers |
| Restart offset | 0 | `REST`; taken by transfers |
| Rename source | none | `RNFR`; forgotten by the next command |

### Timing

- A session that sends no complete command line for `timeout` seconds gets `421 Idle timeout` and is closed. The wait does not run during a transfer.
- `data-timeout` limits both waiting for the data connection and each wait for data to move on it.
- Replies are sent in command order. A client may send several commands at once; none may be lost.
- On Ctrl-C (SIGINT) or SIGTERM the server stops accepting, sends `421 Server shutting down` to each session once it is idle, lets running transfers finish for up to 10 seconds, and exits with status 0.

### The client's side

The client talks to any FTP server that follows the RFCs:

1. Read the greeting. A `1xx` greeting means: wait for another. It must be `2xx`.
2. Send `USER`. On `331`, send `PASS`. The result must be `230`.
3. Send `TYPE I`.
4. For `get`: send `SIZE`. A `213` gives the expected size; a `5xx` means the server will not say, which is fine. For `get --continue` with something to continue, send `REST`; the reply must be `350`.
5. Make the data setup. Passive: send `EPSV`, and if the reply is `5xx`, `PASV`. Active (`--active`): listen on the control connection's local address, send `EPRT`, and if the reply is `5xx`, `PORT`.
6. Send the transfer command: `LIST`, `NLST`, `RETR` or `STOR`, followed by the path if there is one. A first reply that is not `1xx` is a refusal.
7. Transfer, close the data connection, read the final reply, which must be `2xx`.
8. Send `QUIT`, wait for the reply, exit. A failed `QUIT` does not change the result.

After a refusal or a wrong size **following** a successful login, the client still sends `QUIT` before it exits. After a refused greeting or login, or a network or protocol failure, it just closes.

The order above is the order the client uses. The client judges replies **by the first digit**, except where this specification names a code (`331`, `227`, `229`, `213`, `350`). It reads multi-line replies correctly.

**Reading `227`.** The text is not standardised: servers may leave out the parentheses. Skip the code, find the first digit, and read six comma-separated numbers ([RFC 1123 section 4.1.2.6](https://www.rfc-editor.org/rfc/rfc1123#section-4.1.2.6)). **Ignore the address in them** and connect to the address of the control connection, so that a hostile server cannot send you elsewhere. **Reading `229`:** between the parentheses are three copies of one delimiter, the port, and the delimiter.

In active mode, the client accepts only a data connection from the server's IP address.

**Downloads.** The client writes to `LOCAL.part` and renames it to `LOCAL` only after a `2xx` final reply and, if `SIZE` answered, after the file has that size. Otherwise `LOCAL.part` stays. With `--continue`, if `LOCAL.part` exists and is not empty, the client sends `REST <its size>` and appends; otherwise it starts from the beginning. Without `--continue` it starts again. With `-o -` there is no `.part` file, and `--continue` is a usage error.

**Injection.** A path, user name or password that holds CR, LF or NUL would become a second command. The client refuses it before connecting (exit 2).

### Example sessions

A passive download. `C>` and `S>` mark the control connection, `D>` the data connection.

```text
S> 220 porter ready\r\n
C> USER alice\r\n
S> 331 Password required\r\n
C> PASS wonderland\r\n
S> 230 Logged in\r\n
C> TYPE I\r\n
S> 200 Type set to I\r\n
C> SIZE notes.txt\r\n
S> 213 6\r\n
C> EPSV\r\n
S> 229 Entering Extended Passive Mode (|||50000|)\r\n
   (the client connects to port 50000)
C> RETR notes.txt\r\n
S> 150 Opening data connection\r\n
D> hello\n                              (server to client)
D> (server closes)
S> 226 Transfer complete\r\n
C> QUIT\r\n
S> 221 Goodbye\r\n
```

An active upload:

```text
C> EPRT |1|127.0.0.1|50200|\r\n          (the client is already listening)
S> 200 EPRT accepted\r\n
C> STOR hello.txt\r\n
S> 150 Opening data connection\r\n
   (the server connects to 127.0.0.1:50200)
D> hi\n                                 (client to server)
D> (client closes)
S> 226 Transfer complete\r\n
```

### Error and edge-case examples

Out of order:

```text
S> 220 porter ready\r\n
C> RETR x\r\n
S> 530 Please log in\r\n
C> PASS wonderland\r\n
S> 503 Send USER first\r\n
C> HELLO there\r\n
S> 500 Unknown command\r\n
C> NOOP now\r\n
S> 501 Syntax error\r\n
C> SITE CHMOD 777 x\r\n
S> 530 Please log in\r\n                 (502 once logged in)
```

Transfers that cannot start:

```text
C> RETR notes.txt\r\n
S> 425 Use PASV or PORT first\r\n
C> EPSV\r\n
S> 229 Entering Extended Passive Mode (|||50000|)\r\n
C> RETR nothing\r\n
S> 550 No such file\r\n                  (the data setup is used up)
C> RETR notes.txt\r\n
S> 425 Use PASV or PORT first\r\n
C> PORT 10,0,0,1,195,80\r\n
S> 504 Refused data address\r\n
C> PORT 127,0,0,1,0,80\r\n
S> 504 Refused data address\r\n
C> PORT 127,0,0,1,256,1\r\n
S> 501 Syntax error\r\n
```

One command in several reads, and several commands in one read, are both normal:

```text
read 1: NO
read 2: OP\r
read 3: \nNOOP\r\nNOOP\r\n
S> 200 OK\r\n200 OK\r\n200 OK\r\n
```

Telnet bytes before a command are removed (`FF F4` is Interrupt Process, `FF F2` is Data Mark):

```text
C> ff f4 ff f2 41 42 4f 52 0d 0a        IAC IP, IAC DM, ABOR\r\n
S> 226 No transfer to abort\r\n
```

A line of 4097 bytes gets `500 Line too long`, once; the next line is read normally.

## Behavior

- **R1** `porter --help` lists `serve`, `ls`, `get` and `put`; `porter --version` names `porter`. A bad command line is exit status 2.
- **R2** `serve` listens on `host:port`, logs the address, and serves many clients at once. A port in use, or a root that is not a directory, is exit status 1.
- **R3** A new session is greeted, and `QUIT` closes it.
- **R4** Command lines are [framed](#framing) correctly however they arrive; Telnet commands are removed; long and malformed lines are answered as specified.
- **R5** `NOOP`, `SYST`, `FEAT`, `HELP`, `ABOR` and the unknown and unimplemented replies.
- **R6** Login, anonymous access, the failed login limit and `530` before login.
- **R7** `PWD`, `CWD`, `CDUP` and their `X` names, with [path](#paths) resolution that never leaves the root.
- **R8** `TYPE`, `MODE` and `STRU`.
- **R9** `PASV` and `EPSV`, `--data-ports`, and `425`.
- **R10** `LIST` and `NLST`.
- **R11** `RETR` follows the [transfer sequence](#transfers-the-common-sequence).
- **R12** `SIZE` and `MDTM`.
- **R13** `REST`.
- **R14** `STOR` replaces files atomically and obeys `max-file-bytes`.
- **R15** `DELE`, `MKD`, `RMD`, `RNFR`, `RNTO`.
- **R16** Anonymous users cannot change anything.
- **R17** Type `A` converts line ends.
- **R18** `PORT` and `EPRT`, with their refusals.
- **R19** The client logs in, makes a passive data setup, reads replies of any shape, and `ls` prints the listing. A refusal is exit status 3.
- **R20** `get`, with `.part` files, `--continue` and the size check.
- **R21** `put`.
- **R22** The client's active mode and its fallbacks to `PASV` and `PORT`.
- **R23** Configuration and precedence.
- **R24** `max-clients`, the idle and data timeouts, and graceful shutdown.

## Limits and timeouts

| Limit | Value |
|---|---|
| Command line | 4096 bytes including the terminator |
| Reply line read by the client | 4096 bytes; a longer line is an error |
| Reply read by the client | 100 lines; more is an error |
| Listing read by the client | 16 MiB |
| Sessions | `max-clients` |
| Upload | `max-file-bytes` |
| Failed logins | 3 per connection |
| Memory per transfer | A fixed buffer; files are never read whole |

## Errors and exit codes

| Status | Meaning |
|---|---|
| 0 | Success, or a shutdown on request |
| 1 | Network, file or protocol failure: cannot connect, timeout, closed connection, unreadable reply, wrong size, bad configuration file |
| 2 | Usage error, including `--continue` with `-o -` and a CR, LF or NUL in a name |
| 3 | The server refused with a `4xx` or `5xx` reply. The reply is shown on standard error |

## Acceptance criteria

- Every stage of `cargo run -p draugr-harness -- 29 --bin <porter>` passes.
- `curl ftp://127.0.0.1:2121/notes.txt` downloads a file, in passive mode, with `--disable-epsv`, and in active mode with `-P -`.
- `porter get`, `put` and `ls` work against another FTP server.
- No input from the network or the disk can make the program panic.
- A file of several gigabytes moves in constant memory.
