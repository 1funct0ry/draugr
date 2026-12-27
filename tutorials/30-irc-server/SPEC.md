# 30. IRC server: specification

The program is called `parley`. It is a chat server speaking IRC, the Internet Relay Chat protocol: people connect with any IRC client, choose a nickname, join named channels and talk, in public or in private.

The words **must** and **must not** below are requirements of this tutorial. Where they differ from the RFC, the text says so.

## Scope

**Implemented**, from [RFC 2812](https://www.rfc-editor.org/rfc/rfc2812) (the client protocol) and [RFC 2811](https://www.rfc-editor.org/rfc/rfc2811) (channel management), with their verified errata:

- Registration: `PASS`, `NICK`, `USER`, `QUIT`
- Keepalive: `PING`, `PONG`
- Messages: `PRIVMSG`, `NOTICE`, `AWAY`
- Channels: `JOIN`, `PART`, `TOPIC`, `NAMES`, `LIST`, `INVITE`, `KICK`, `MODE`
- Queries: `WHO`, `WHOIS`, `MOTD`, `LUSERS`
- Member modes `o` and `v`; channel modes `b`, `i`, `k`, `l`, `m`, `n`, `t`; user mode `i`
- Flood control as described in [RFC 2813 section 5.8](https://www.rfc-editor.org/rfc/rfc2813#section-5.8), in a simpler form

Taken from common practice and documented at [modern.ircdocs.horse](https://modern.ircdocs.horse/), not from the RFCs: numeric `005`, numeric `417`, `CASEMAPPING`, the `Quit: ` prefix, and accepting several spaces between parameters.

**Left out**, on purpose:

- **Server-to-server links** (RFC 2813). `parley` is a network of one server.
- IRC operators: `OPER`, `KILL`, `WALLOPS`, `DIE`, `REHASH` and the like
- Services: `SERVICE`, `SERVLIST`, `SQUERY`
- The queries `WHOWAS`, `VERSION`, `STATS`, `LINKS`, `TIME`, `CONNECT`, `TRACE`, `ADMIN`, `INFO`, `SUMMON`, `USERS`, `USERHOST`, `ISON`
- Channel types `+` and `!`; channel modes `a`, `e`, `I`, `p`, `q`, `r`, `s`, `O`; user modes `w`, `r`, `s`
- Host masks and server masks as message targets
- Escaping wildcards with `\`, because `\` is a legal nickname character
- IRCv3 capability negotiation: `CAP` is an unknown command
- TLS, accounts and reverse DNS. Messages and the server password cross the network in clear text, so `parley` listens on `127.0.0.1` unless told otherwise

## Command line

```text
parley serve [--host <HOST>] [--port <PORT>] [--name <NAME>] [--motd-file <FILE>]
             [--max-clients <N>] [--max-channels <N>] [--sendq <N>]
             [--registration-timeout <SECS>] [--ping-interval <SECS>]
             [--ping-timeout <SECS>] [--flood-burst <N>] [--flood-rate <N>]
             [--config <FILE>]
parley --help | --version
```

| Command | Effect |
|---|---|
| `serve` | Run an IRC server until Ctrl-C |

| Flag | Environment variable | Default | Allowed |
|---|---|---|---|
| `--host` | `PARLEY_HOST` | `127.0.0.1` | IP address or host name |
| `--port` | `PARLEY_PORT` | `6667` | 0 to 65535, where 0 lets the system choose |
| `--name` | `PARLEY_NAME` | `irc.localhost` | the [server name](#names) |
| `--motd-file` | `PARLEY_MOTD_FILE` | none | path to a UTF-8 text file |
| `--max-clients` | `PARLEY_MAX_CLIENTS` | `100` | 1 to 1024 |
| `--max-channels` | `PARLEY_MAX_CHANNELS` | `20` | 1 to 100, channels one user may be in |
| `--sendq` | `PARLEY_SENDQ` | `256` | 16 to 65536 |
| `--registration-timeout` | `PARLEY_REGISTRATION_TIMEOUT` | `60` | 1 to 3600 seconds |
| `--ping-interval` | `PARLEY_PING_INTERVAL` | `120` | 1 to 3600 seconds |
| `--ping-timeout` | `PARLEY_PING_TIMEOUT` | `60` | 1 to 3600 seconds |
| `--flood-burst` | `PARLEY_FLOOD_BURST` | `20` | 1 to 1000 lines |
| `--flood-rate` | `PARLEY_FLOOD_RATE` | `5` | 0 to 1000 lines a second; 0 turns flood control off |
| `--config` | `PARLEY_CONFIG` | none | path to a TOML file |

The **server password** has no flag, because other users of the machine can read your command line. It comes from `PARLEY_PASSWORD` or from the configuration file. There is no password by default.

`serve` writes nothing to standard output. Logs and error messages go to stderr. `RUST_LOG` controls logging; without it the level is `info`.

## Configuration

`--config` (or `PARLEY_CONFIG`) names a TOML file. No file is read unless one is named. A named file that cannot be read is an error.

```toml
# parley.toml
host = "127.0.0.1"
port = 6667
name = "irc.example.com"
password = "sesame"
motd_file = "motd.txt"
max_clients = 100
max_channels = 20
sendq = 256
registration_timeout = 60
ping_interval = 120
ping_timeout = 60
flood_burst = 20
flood_rate = 5
```

Every key is optional. An unknown key, a value of the wrong type or a value that is not allowed is an error. A password is 1 to 100 bytes with no space, CR, LF or NUL. A relative `motd_file` is relative to the current folder.

For each setting, the first of these that is present wins: **flag, environment variable, configuration file, default**.

## Protocol

### Overview

There are two roles. The **server** listens on TCP port **6667**, the usual port for IRC without TLS, which does not need administrator rights. Each **client** keeps one connection open for as long as its user is online.

1. The client connects. **The server says nothing yet.**
2. The client **registers**: an optional `PASS`, then `NICK` and `USER`.
3. The server answers with a welcome burst, numerics `001` to `005`, user counts and the message of the day.
4. From then on both sides send whenever they like. A line from the server may answer something you sent, or report what someone else did.
5. When the connection has been quiet, the server sends `PING` and the client must answer.
6. The session ends with `QUIT` from the client, or with `ERROR` from the server followed by a close.

In all examples `C:` marks bytes from the client, `S:` bytes from the server, and `\r\n` stands for the bytes CR LF. Where an example omits `\r\n`, every line still ends with it.

### Message format

One line is one message:

```text
[ ":" prefix SPACE ] command *( SPACE middle ) [ SPACE ":" trailing ]
```

In ABNF, simplified from [RFC 2812 section 2.3.1](https://www.rfc-editor.org/rfc/rfc2812#section-2.3.1):

```abnf
message  = [ ":" prefix SPACE ] command *14( SPACE middle )
           [ SPACE ":" trailing ]
command  = 1*ALPHA / 3DIGIT
SPACE    = 1*" "
middle   = nospcrlfcl *( ":" / nospcrlfcl )
trailing = *( ":" / " " / nospcrlfcl )
prefix   = servername / nickname [ "!" user ] [ "@" host ]
nospcrlfcl = <any byte except NUL, CR, LF, " " and ":">
```

- A **parameter** is a `middle` or the `trailing`. Once parsed they are the same kind of thing: `JOIN #a` and `JOIN :#a` mean the same. The colon only lets the last parameter hold spaces, be empty, or start with `:`.
- There are **at most 15 parameters**. After 14, the rest of the line is the fifteenth, with or without the colon.
- **Command words are case-insensitive**: `join` is `JOIN`.
- A client should not send a prefix. If a line has one, it is processed only if the nickname in it (the part before `!` or `@`) is the sender's own, compared with [casemapping](#names). Otherwise the whole line is **ignored in silence**.
- The protocol is about **bytes**, not characters. Text in messages, topics and real names must be passed on exactly as received, whether or not it is valid UTF-8.

### Framing

- **A line ends at CR or at LF.** A conforming client sends CR LF; because empty lines are ignored, treating each of the two bytes as an ending handles CR LF, bare LF and bare CR alike.
- A line may arrive in any number of reads, and one read may hold many lines. **No byte that is not yet processed may be thrown away.**
- **A line from the client holds at most 510 bytes** before its ending, so 512 with CR LF. A longer one is answered `417` and discarded up to the next CR or LF. The server must not store the whole of it.
- A line that contains a NUL byte, or has no command, is ignored.
- A line the client has not finished when the connection ends is discarded.
- **A line from the server is at most 512 bytes, CR LF included.** When a relayed message would be longer (the server adds a prefix to what the sender wrote), it is **cut** to 510 bytes and CR LF is added. Lists of names and channels are split into several lines instead, as described under each command.

### Replies from the server

Replies from the server itself are **numerics**:

```text
:<server> <3 digits> <target> <parameters...>\r\n
```

`<server>` is the server name. `<target>` is the client's nickname, or `*` while it has none. In the tables below, only what follows the target is shown.

Messages that report what a user did carry that user's **prefix**, `nick!user@host`:

```text
:alice!al@127.0.0.1 PRIVMSG #rust :hello there\r\n
```

- `nick` is the user's current nickname, spelled as they chose it.
- `user` is from `USER`.
- `host` is the client's IP address as text. If it would start with `:`, as `::1` does, a `0` is put in front (`0::1`), so that it can never be read as a trailing parameter.

`ERROR` has no prefix. It is always the last line a client gets:

```text
ERROR :Closing Link: <host> (<reason>)\r\n
```

After an `ERROR`, the server **shuts down its sending side**, then reads and discards until the client closes or 2 seconds pass, and only then closes. Closing a socket with unread bytes in it makes the system send a reset, and the client may never see the `ERROR`.

### Names

**Nicknames** are 1 to 9 bytes: a letter or one of the specials ``[ ] \ ` _ ^ { | }``, then letters, digits, specials or `-`.

**Channel names** start with `#` or `&`, are 2 to 50 bytes long, and hold no space, comma, colon, NUL, BEL, CR or LF.

**Casemapping.** Nicknames and channel names are compared without regard to case, and IRC has its own idea of case, called `rfc1459`: besides `A-Z` and `a-z`, these are pairs of upper and lower case:

| Upper | `[` | `]` | `\` | `~` |
|---|---|---|---|---|
| Lower | `{` | `}` | `\|` | `^` |

So `Nick[1]` and `nick{1}` are the same nickname. The server keeps and shows the spelling that was used first: by the owner of a nickname, or by whoever created a channel.

**The server name** is 1 to 63 bytes of letters, digits, `-` and `.`, with at least one dot, and no dot first or last. Clients tell a server prefix from a nickname by the dot.

**Sorting.** Where a list must be sorted, it is by the lower-case form of the name, byte by byte.

### Registration

A new connection is **unregistered**. It may use only `PASS`, `NICK`, `USER`, `PING`, `PONG` and `QUIT`. Anything else, known or not, is answered `451 :You have not registered`, except `CAP`, which is answered `421 CAP :Unknown command` (modern clients ask for capabilities first, and this answer tells them there are none), and `NOTICE`, which is ignored.

It becomes **registered** as soon as it has both an accepted `NICK` and a `USER`, in either order.

#### `PASS <password>`

Gives the server password. The last `PASS` before registration counts. It gets no reply by itself; the password is checked when registration would complete. A server without a password accepts and ignores it.

| Reply | When |
|---|---|
| `461 PASS :Not enough parameters` | No parameter |
| `462 :Unauthorized command (already registered)` | After registration |
| `464 :Password incorrect`, then `ERROR` with reason `Bad password`, and close | At registration, the password is missing or wrong |

#### `NICK <nickname>`

| Reply | When |
|---|---|
| `431 :No nickname given` | No parameter, or an empty one |
| `432 <nickname> :Erroneous nickname` | It breaks the [rules](#names). If what was sent holds a space or starts with `:`, `*` is shown instead |
| `433 <nickname> :Nickname is already in use` | Someone else has it, whatever the case |

A nickname is taken from the moment the server accepts the `NICK`, even before registration, and freed when the connection ends.

After registration, a change is announced as `:old!user@host NICK new` to the user and, **once**, to everyone who shares a channel with them. Changing only the case is a change. "Changing" to exactly the current nickname does nothing.

#### `USER <user> <mode> <unused> <realname>`

```text
C: USER al 0 * :Alice Liddell
```

- `<user>` is cut at the first `@` or `!`, then to 10 bytes.
- If `<mode>` is a number with the bit of value 8 set, the user starts with mode `+i`.
- `<realname>` is cut to 100 bytes.

| Reply | When |
|---|---|
| `461 USER :Not enough parameters` | Fewer than 4 parameters, or nothing left of `<user>` |
| `462 :Unauthorized command (already registered)` | After registration |

Before registration, a second `USER` replaces the first.

#### The welcome burst

Sent once, in this order, when registration completes:

```text
C: NICK alice\r\n
C: USER al 0 * :Alice Liddell\r\n
S: :irc.localhost 001 alice :Welcome to the Internet Relay Network alice!al@127.0.0.1\r\n
S: :irc.localhost 002 alice :Your host is irc.localhost, running version parley-1\r\n
S: :irc.localhost 003 alice :This server was created 2026-12-26T09:00:00Z\r\n
S: :irc.localhost 004 alice irc.localhost parley-1 i biklmnotv\r\n
S: :irc.localhost 005 alice CASEMAPPING=rfc1459 CHANTYPES=#& CHANMODES=b,k,l,imnt PREFIX=(ov)@+ NICKLEN=9 CHANNELLEN=50 TOPICLEN=300 MODES=3 CHANLIMIT=#&:20 :are supported by this server\r\n
S: :irc.localhost 251 alice :There are 1 users and 0 services on 1 servers\r\n
S: :irc.localhost 255 alice :I have 1 clients and 0 servers\r\n
S: :irc.localhost 422 alice :MOTD File is missing\r\n
```

The date in `003` is when the server started; its format is your choice. The number in `CHANLIMIT` is `--max-channels`. Everything after the last line shown is the `LUSERS` reply followed by the `MOTD` reply, so those two commands give the same lines later.

#### `LUSERS`

| Line | Sent |
|---|---|
| `251 :There are <u> users and 0 services on 1 servers` | Always; `<u>` is the number of registered users |
| `253 <n> :unknown connection(s)` | If `<n>`, the unregistered connections, is not 0 |
| `254 <n> :channels formed` | If there are channels |
| `255 :I have <u> clients and 0 servers` | Always |

#### `MOTD`

Without `--motd-file`: `422 :MOTD File is missing`. With it:

| Line | Sent |
|---|---|
| `375 :- <server> Message of the day - ` | First (note the trailing space) |
| `372 :- <text>` | One for each line of the file, cut to 80 characters |
| `376 :End of MOTD command` | Last |

The file is read once, when the server starts.

### Keepalive, errors and leaving

#### `PING <token>` and `PONG`

```text
C: PING abc123\r\n
S: :irc.localhost PONG irc.localhost :abc123\r\n
```

`PING` with no parameter gets `409 :No origin specified`. A second parameter is ignored. `PONG` is accepted and never answered.

#### `QUIT [<message>]`

```text
C: QUIT :gone to lunch\r\n                              (from alice)
S: ERROR :Closing Link: 127.0.0.1 (Quit: gone to lunch)\r\n    (to alice)
S: :alice!al@127.0.0.1 QUIT :Quit: gone to lunch\r\n           (to others)
```

Without a parameter the reason is `Client Quit` in both lines. Nothing the client sends after `QUIT` is processed.

#### Unknown commands

`421 <COMMAND> :Unknown command`, with the command in upper case.

#### Every way out

A registered user who leaves is announced with `QUIT`, **once**, to everyone who shared a channel with them, and leaves all channels:

| What happened | Reason in `QUIT` | The leaver gets |
|---|---|---|
| `QUIT` | `Quit: <message>` or `Client Quit` | `ERROR`, same reason |
| The connection closed or failed | `Connection closed` | nothing |
| No answer to `PING` | `Ping timeout: <n> seconds` | `ERROR`, same reason |
| Its output queue filled up, or a write timed out | `SendQ exceeded` | nothing: there is no room |

An unregistered connection leaves in silence.

### Messages

#### `PRIVMSG <target>[,<target>] <text>`

A target is a nickname or a channel name. At most 4 targets.

```text
C: PRIVMSG bob :lunch?\r\n                              (from alice)
S: :alice!al@127.0.0.1 PRIVMSG bob :lunch?\r\n            (to bob)

C: PRIVMSG #rust :hi all\r\n                              (from alice)
S: :alice!al@127.0.0.1 PRIVMSG #rust :hi all\r\n          (to the other members)
```

The text is always sent on with a `:`. The target shown is the nickname or channel as the server spells it. **The sender gets no copy of a channel message** and no reply when all goes well. A message to your own nickname is delivered to you.

| Reply | When |
|---|---|
| `411 :No recipient given (PRIVMSG)` | No parameters |
| `412 :No text to send` | One parameter, or an empty text |
| `407 <targets> :Too many recipients.` | More than 4 targets; nothing is delivered. `<targets>` is the parameter as sent |
| `401 <target> :No such nick/channel` | For each target that does not exist |
| `404 <channel> :Cannot send to channel` | The channel's modes or bans forbid it |
| `301 <nick> :<away message>` | The message was delivered, and `<nick>` is away |

#### `NOTICE <target> <text>`

The same as `PRIVMSG`, except that **the server never replies to it**, whatever is wrong: no error, no away message, not even `451`. This stops two programs from answering each other for ever.

#### `AWAY [<message>]`

| Parameter | Reply |
|---|---|
| A non-empty message, cut to 200 bytes | `306 :You have been marked as being away` |
| None, or empty | `305 :You are no longer marked as being away` |

### Channels

A channel exists while it has members. The first `JOIN` creates it, with modes `+nt`, and its creator is a **channel operator** (shown as `@`). When the last member leaves, the channel is destroyed with its topic, modes, bans and invitations.

Commands that take `<channel>` answer `403 <channel> :No such channel` for a channel that does not exist or a name that breaks the rules, unless said otherwise. "Members" includes the sender.

#### `JOIN <channel>[,<channel>] [<key>[,<key>]]` and `JOIN 0`

Keys match channels by position. The channels are handled one at a time, in order, and each gets its own reply. `JOIN 0` leaves every channel, as `PART` without a message on each, in sorted order.

On success, everyone in the channel gets the `JOIN`, then the joiner alone gets the topic (only if one is set) and the names:

```text
C: JOIN #rust\r\n                                       (from bob)
S: :bob!b@127.0.0.1 JOIN #rust\r\n                        (to all members)
S: :irc.localhost 332 bob #rust :All about Rust\r\n
S: :irc.localhost 353 bob = #rust :@alice bob\r\n
S: :irc.localhost 366 bob #rust :End of NAMES list\r\n
```

Joining a channel you are already in does nothing. Otherwise the first of these that applies refuses the join:

| Reply | When |
|---|---|
| `461 JOIN :Not enough parameters` | No parameters |
| `403 <channel> :No such channel` | The name breaks the rules |
| `405 <channel> :You have joined too many channels` | Already in `max_channels` channels |
| `473 <channel> :Cannot join channel (+i)` | Invite-only, and not invited |
| `474 <channel> :Cannot join channel (+b)` | A [ban](#bans) matches |
| `475 <channel> :Cannot join channel (+k)` | The key is missing or wrong |
| `471 <channel> :Cannot join channel (+l)` | The channel is full |

#### Names replies (`353`, `366`)

```text
353 = <channel> :<names separated by one space>
366 <channel> :End of NAMES list
```

Names are sorted. An operator is shown as `@nick`, a voiced member as `+nick`, and one who is both as `@nick`. When the names do not fit in one line of 512 bytes, send several `353` lines, never cutting a name, then one `366`.

#### `PART <channel>[,<channel>] [<message>]`

```text
C: PART #rust :bye\r\n
S: :bob!b@127.0.0.1 PART #rust :bye\r\n                   (to all members)
```

Without a message the line ends after the channel name.

| Reply | When |
|---|---|
| `461 PART :Not enough parameters` | No parameters |
| `403 <channel> :No such channel` | No such channel |
| `442 <channel> :You're not on that channel` | It exists, but you are not in it |

#### `TOPIC <channel> [<topic>]`

With one parameter it asks. With two it sets; an empty topic removes it.

```text
C: TOPIC #rust\r\n
S: :irc.localhost 331 alice #rust :No topic is set\r\n
C: TOPIC #rust :All about Rust\r\n
S: :alice!al@127.0.0.1 TOPIC #rust :All about Rust\r\n    (to all members)
C: TOPIC #rust\r\n
S: :irc.localhost 332 alice #rust :All about Rust\r\n
```

A topic is cut to 300 bytes.

| Reply | When |
|---|---|
| `461 TOPIC :Not enough parameters` | No parameters |
| `403 <channel> :No such channel` | No such channel |
| `442 <channel> :You're not on that channel` | Setting, and you are not a member |
| `482 <channel> :You're not channel operator` | Setting, the channel has `+t`, and you are not an operator |

Anyone registered may ask.

#### `NAMES [<channel>[,<channel>]]`

For each channel: its `353` lines if it exists, then `366`. For a channel that does not exist, only `366`, with the name as sent. Without a parameter, only `366 * :End of NAMES list` (the RFC would list everyone).

#### `LIST [<channel>[,<channel>]]`

```text
C: LIST\r\n
S: :irc.localhost 322 alice #chess 1 :\r\n
S: :irc.localhost 322 alice #rust 2 :All about Rust\r\n
S: :irc.localhost 323 alice :End of LIST\r\n
```

`322 <channel> <members> :<topic>`, sorted, then `323`. With a parameter, only the named channels that exist, in the order named.

#### `INVITE <nickname> <channel>`

```text
C: INVITE bob #rust\r\n                                 (from alice)
S: :irc.localhost 341 alice bob #rust\r\n                 (to alice)
S: :alice!al@127.0.0.1 INVITE bob #rust\r\n               (to bob)
```

The invitation lets `bob` join once although the channel is `+i`; it lifts no other restriction. It follows the user through a change of nickname. A channel that does not exist may be named; then nothing is remembered. (`341` is in the order given by [erratum 2821](https://www.rfc-editor.org/errata/eid2821), nickname first.)

| Reply | When, checked in this order |
|---|---|
| `461 INVITE :Not enough parameters` | Fewer than 2 parameters |
| `401 <nickname> :No such nick/channel` | No such user |
| `403 <channel> :No such channel` | The name breaks the rules |
| `442 <channel> :You're not on that channel` | The channel exists and you are not in it |
| `443 <nickname> <channel> :is already on channel` | The user is a member |
| `482 <channel> :You're not channel operator` | The channel is `+i` and you are not an operator |

After `341`, an away invitee adds a `301`.

#### `KICK <channel>[,<channel>] <nick>[,<nick>] [<comment>]`

Give one channel and any number of nicknames, or as many channels as nicknames, matched by position. Anything else is `461`.

```text
C: KICK #rust bob :enough\r\n                             (from alice)
S: :alice!al@127.0.0.1 KICK #rust bob :enough\r\n         (to all members, bob too)
```

Without a comment, the comment is the kicker's nickname. One `KICK` line is sent for each user removed.

| Reply | When, checked for each pair in this order |
|---|---|
| `461 KICK :Not enough parameters` | Fewer than 2 parameters, or lists that do not match |
| `403 <channel> :No such channel` | No such channel |
| `442 <channel> :You're not on that channel` | You are not a member |
| `482 <channel> :You're not channel operator` | You are not an operator |
| `401 <nick> :No such nick/channel` | No such user |
| `441 <nick> <channel> :They aren't on that channel` | The user is not a member |

#### Channel `MODE`

| Mode | Parameter | Effect |
|---|---|---|
| `o` | nickname | Operator: may change modes, kick, and set a `+t` topic |
| `v` | nickname | Voice: may speak when the channel is `+m` or when banned |
| `i` | none | Only invited users may join |
| `m` | none | Only operators and voiced members may send |
| `n` | none | Only members may send |
| `t` | none | Only operators may set the topic |
| `k` | key, to set | A key is needed to join: 1 to 23 printable ASCII bytes with no space or comma |
| `l` | number, to set | At most this many members: 1 to 9999 |
| `b` | mask | Ban; see [Bans](#bans) |

**Asking.** `MODE <channel>` answers `324 <channel> <modes> [<key>] [<limit>]`. The letters `i`, `k`, `l`, `m`, `n`, `t` that are set are given in that order after a `+`, then the key and limit that go with them. Someone who is not a member sees `*` for the key. A channel with no mode set answers `+`.

```text
C: MODE #rust\r\n
S: :irc.localhost 324 alice #rust +klnt sesame 10\r\n
```

`MODE <channel> b` or `MODE <channel> +b`, with no mask, lists the bans: one `367 <channel> <mask>` for each, in the order added, then `368 <channel> :End of channel ban list`. Anyone registered may ask either.

**Changing.** `MODE <channel> <letters> [<parameters>...]`. The letters are a string such as `+o-v+k`: each letter is set or removed according to the last `+` or `-` before it (`+` at the start). Each letter that needs a parameter takes the next one. Parameters left over are ignored.

- At most **3** letters that take a parameter are handled in one command; later ones are skipped.
- `-k` takes a parameter if one is left, and ignores its value. `-l` takes none.
- A missing parameter for `o`, `v`, `+k`, `+l` or `-b` is `461 MODE`; a number for `+l` that is not allowed, or a key that is not allowed, is skipped in silence.

The server announces **what actually changed** as one line to all members. Signs are written when they change, parameters follow in the order of their letters, nicknames are spelled as their owners spell them, and `-k` shows `*`. A change that changes nothing is left out; if nothing changed, nothing is sent.

```text
C: MODE #rust +ov-t bob carol\r\n                         (from alice)
S: :alice!al@127.0.0.1 MODE #rust +ov-t bob carol\r\n     (to all members)
```

| Reply | When |
|---|---|
| `403 <channel> :No such channel` | No such channel |
| `482 <channel> :You're not channel operator` | Any change by a non-operator; nothing changes |
| `472 <letter> :is unknown mode char to me for <channel>` | For each letter not in the table; the others are still handled |
| `461 MODE :Not enough parameters` | A parameter is missing; that letter is skipped |
| `401 <nick> :No such nick/channel` | `o` or `v` names nobody |
| `441 <nick> <channel> :They aren't on that channel` | `o` or `v` names a non-member |
| `467 <channel> :Channel key already set` | `+k` while a key is set |
| `478 <channel> b :Channel list is full` | A 51st ban |

#### Bans

A mask has the form `nick!user@host`, where `*` matches any run of bytes, including none, and `?` matches exactly one. It is compared with the user's prefix using [casemapping](#names). A mask is at most 100 bytes; a longer one is skipped.

A mask is completed when it is added:

| Given | Stored |
|---|---|
| `bob` | `bob!*@*` |
| `*@10.0.0.1` | `*!*@10.0.0.1` |
| `bob!b` | `bob!b@*` |
| `bob!b@host` | unchanged |

A user that matches a ban cannot join, and cannot send to the channel unless they are an operator or voiced. Members already inside are not removed. `-b` removes the stored mask equal to the completed parameter, ignoring case; the announcement shows the mask as stored.

Matching must not take exponential time however many `*` a mask has.

### User `MODE`

```text
C: MODE alice\r\n
S: :irc.localhost 221 alice +\r\n
C: MODE alice +i\r\n
S: :alice!al@127.0.0.1 MODE alice :+i\r\n
```

`+i` makes you **invisible**: see `WHO`.

| Reply | When |
|---|---|
| `502 :Cannot change mode for other users` | The nickname is not yours, whether or not it exists |
| `221 <modes>` | No letters: `+` or `+i` |
| `:nick!user@host MODE nick :<changes>` | `i` actually changed |
| `501 :Unknown MODE flag` | A letter other than `i`, `o` or `O`; once per command |

`+o` and `+O` are ignored in silence: nobody becomes an operator by asking.

A first parameter that starts with `#` or `&` is a channel; anything else is a nickname. With no parameters: `461 MODE`.

### Queries

#### `WHO <name>`

```text
C: WHO #rust\r\n
S: :irc.localhost 352 carol #rust al 127.0.0.1 irc.localhost alice H@ :0 Alice Liddell\r\n
S: :irc.localhost 352 carol #rust b 127.0.0.1 irc.localhost bob G :0 Bob\r\n
S: :irc.localhost 315 carol #rust :End of WHO list\r\n
```

`352 <channel> <user> <host> <server> <nick> <flags> :0 <realname>`. The flags are `H` (here) or `G` (gone, meaning away), then `@` or `+` if the user is an operator or voiced in that channel.

- For a channel: its members, sorted. If you are not a member, invisible users are left out.
- For a nickname: one line, with `*` as the channel.
- Anything else, including no parameter: only `315`. `<name>` in `315` is what was sent, or `*`.

#### `WHOIS [<server>] <nick>[,<nick>]`

With two parameters, the first is ignored. At most the first 4 nicknames are answered. For each one:

```text
C: WHOIS alice\r\n
S: :irc.localhost 311 bob alice al 127.0.0.1 * :Alice Liddell\r\n
S: :irc.localhost 319 bob alice :#chess @#rust\r\n
S: :irc.localhost 312 bob alice irc.localhost :parley\r\n
S: :irc.localhost 301 bob alice :at lunch\r\n
S: :irc.localhost 318 bob alice :End of WHOIS list\r\n
```

`319` lists the channels, sorted, each with `@` or `+` where it applies. It is left out for a user in no channel and split into several lines if needed. `301` appears only if the user is away. `311`, `312` and `301` use the spelling of the server, and `318` the nickname as sent.

| Reply | When |
|---|---|
| `431 :No nickname given` | No parameter |
| `401 <nick> :No such nick/channel`, then `318` | No such user |

### States

| State | Event | Action | Next state |
|---|---|---|---|
| Accepted, server full | (at once) | `ERROR` `Server full` | Draining |
| Unregistered | `NICK`, `USER`, `PASS`, `PING`, `PONG` | As above | Unregistered or Registered |
| Unregistered | Other command | `451` or `421` | Unregistered |
| Unregistered | `registration_timeout` since accepted | `ERROR` `Registration timeout` | Draining |
| Unregistered | Wrong password at completion | `464`, `ERROR` `Bad password` | Draining |
| Registered | A command | As above | Registered |
| Registered | No line for `ping_interval` | `PING :<server>` | Waiting for life |
| Waiting for life | Any complete line | Process it | Registered |
| Waiting for life | `ping_timeout` passes | Announce, `ERROR` | Draining |
| Any but Draining | `QUIT` | Announce if registered, `ERROR` | Draining |
| Any but Draining | EOF, error, queue full | Announce if registered | Closed |
| Any but Draining | Server shutting down | `ERROR` `Server shutting down` | Draining |
| Draining | EOF, error, or 2 seconds | Close | Closed |

A connection counts towards `max_clients` from the moment it is accepted until it is closed.

### Timing

- `registration_timeout` runs from the moment the connection is accepted, whatever the client sends meanwhile.
- `ping_interval` runs from the last complete line the client sent. Bytes that never complete a line do not restart it. When it passes, the server sends `PING :<server>` (with no prefix) once. **Any** complete line within `ping_timeout` after that keeps the connection; a client would normally send `PONG`.
- The `<n>` in `Ping timeout: <n> seconds` is `ping_interval` plus `ping_timeout`.
- **Flood control.** Each connection has an allowance of lines, which starts at `flood_burst`, refills at `flood_rate` lines a second and never exceeds `flood_burst`. Each line that is processed costs 1. When none is left, the server **stops processing and reading** from that client until there is. Nothing is dropped and nobody is disconnected; a flooding client is simply slowed down to `flood_rate`. Other clients are not affected.
- Writes time out after 10 seconds.
- Each connection's lines are processed in the order sent. Everyone who sees two events in a channel sees them in the same order.
- Every line a command produces for its sender arrives before anything produced by the sender's next command.

### Slow clients

The server never makes one client wait for another. Each connection has a **queue** of output waiting to be written, holding at most `sendq` entries. One event, or the whole reply to one command, is one entry. If an entry has to go into a full queue, the client is removed with `SendQ exceeded`.

### Example session

Bob is already in `#rust`, which he created. This is Alice's connection, from connect to close, with the welcome burst shortened:

```text
(alice connects; the server is silent)
C: CAP LS\r\n
S: :irc.localhost 421 * CAP :Unknown command\r\n
C: NICK alice\r\n
C: USER al 0 * :Alice Liddell\r\n
S: :irc.localhost 001 alice :Welcome to the Internet Relay Network alice!al@127.0.0.1\r\n
   ... 002, 003, 004, 005, 251, 254, 255 ...
S: :irc.localhost 422 alice :MOTD File is missing\r\n
C: JOIN #Rust\r\n
S: :alice!al@127.0.0.1 JOIN #rust\r\n
S: :irc.localhost 353 alice = #rust :alice @bob\r\n
S: :irc.localhost 366 alice #rust :End of NAMES list\r\n
C: PRIVMSG #rust :hello\r\n
S: :bob!b@127.0.0.1 PRIVMSG #rust :hi alice\r\n
S: PING :irc.localhost\r\n
C: PONG :irc.localhost\r\n
C: PART #rust\r\n
S: :alice!al@127.0.0.1 PART #rust\r\n
C: QUIT :done\r\n
S: ERROR :Closing Link: 127.0.0.1 (Quit: done)\r\n
(server closes)
```

Note that Alice asked for `#Rust` and was told `#rust`: the channel keeps the spelling of its creator.

Text beyond ASCII is just bytes:

```text
00000000: 5052 4956 4d53 4720 626f 6220 3a6f 6cc3  PRIVMSG bob :ol.
00000010: a90d 0a                                  ...
```

`50 52 49 56 4d 53 47` is `PRIVMSG`, `20` a space, `62 6f 62` is `bob`, `20 3a` a space and the colon that starts the trailing parameter, `6f 6c c3 a9` is `olé` in UTF-8, and `0d 0a` is CR LF.

### Error and edge-case examples

Each on a registered connection of `alice`, showing the reply without its `:irc.localhost` prefix:

```text
C: frob\r\n                    421 alice FROB :Unknown command
C: JOIN\r\n                    461 alice JOIN :Not enough parameters
C: JOIN rust\r\n               403 alice rust :No such channel
C: PRIVMSG\r\n                 411 alice :No recipient given (PRIVMSG)
C: PRIVMSG bob\r\n             412 alice :No text to send
C: PRIVMSG nobody :hi\r\n      401 alice nobody :No such nick/channel
C: NOTICE nobody :hi\r\n       (nothing)
C: NICK 9lives\r\n             432 alice 9lives :Erroneous nickname
C: PING\r\n                    409 alice :No origin specified
C: :bob PING x\r\n             (nothing: the prefix is not hers)
C: USER a 0 * :b\r\n           462 alice :Unauthorized command (already registered)
```

**Too long.** A line of 510 bytes before CR LF is processed. With 511 the only reply is `417 alice :Input line was too long`.

**Split delivery.** This is one command:

```text
C: PI
   (pause)
C: NG ab
   (pause)
C: c\r
   (pause)
C: \n
```

**Pipelining.** One write, three replies, in order:

```text
C: PING 1\r\nNICK alice\r\nPING 2\r\n
S: :irc.localhost PONG irc.localhost :1\r\n
S: :irc.localhost PONG irc.localhost :2\r\n
```

(Two replies, because the accepted `NICK` of an unregistered client gets none.)

**Truncated.** A client that closes in the middle of a line:

```text
C: PRIVMSG #rust :one\r\nPRIVMSG #rust :tw
(client closes)
```

The members get `one`, then `QUIT :Connection closed`. The half line is never delivered.

**The server is full:**

```text
S: ERROR :Closing Link: 127.0.0.1 (Server full)\r\n
(server closes)
```

## Behavior

- **R1.** `--help` and `--version` work and exit with status 0.
- **R2.** Once listening, `serve` logs `listening on HOST:PORT` to stderr, with the address it actually bound. A port that cannot be bound is exit status 1.
- **R3.** Lines are framed as in [Framing](#framing), whether split across reads or sent several at once, and over-long lines get `417`.
- **R4.** Lines are parsed as in [Message format](#message-format).
- **R5.** Unknown and premature commands get `421` and `451` as in [Registration](#registration) and [Unknown commands](#unknown-commands).
- **R6.** `PING`, `PONG` and `QUIT` work as described.
- **R7.** `NICK` and `USER` register a connection and produce the [welcome burst](#the-welcome-burst).
- **R8.** Nicknames follow the [rules](#names) and are unique under `rfc1459` casemapping.
- **R9.** A server password is enforced as under [`PASS`](#pass-password).
- **R10.** `LUSERS` and `MOTD` answer as described, at registration and on request.
- **R11.** `PRIVMSG` and `NOTICE` reach users, with the errors described; `NOTICE` never gets a reply.
- **R12.** `AWAY` sets and clears the away message, and `301` reports it.
- **R13.** `JOIN` creates and joins channels and sends the names.
- **R14.** Channel messages reach every other member.
- **R15.** `PART` and `JOIN 0` leave channels, and empty channels are destroyed.
- **R16.** A change of nickname is announced once to those who share a channel.
- **R17.** Quitting and lost connections are announced once, and free the nickname and channel places.
- **R18.** `TOPIC` asks and sets.
- **R19.** `NAMES` and `LIST` report channels.
- **R20.** Channel modes `o`, `v`, `m`, `n`, `t` are set, asked for and enforced.
- **R21.** `KICK` removes members.
- **R22.** Channel modes `i`, `k`, `l` and `INVITE` control who may join.
- **R23.** Bans are added, listed, removed and enforced.
- **R24.** `WHO` answers as described.
- **R25.** `WHOIS` answers as described.
- **R26.** User `MODE` sets and reports invisibility.
- **R27.** A silent client is sent `PING`, and removed if it stays silent.
- **R28.** A connection that does not register in time is closed.
- **R29.** Flood control slows a fast client without losing lines or affecting others.
- **R30.** A client that does not read is removed, and nobody else is delayed.
- **R31.** While `max_clients` connections are open, a new one is refused. A finished connection frees its place.
- **R32.** On Ctrl-C (SIGINT), the server stops accepting, sends `ERROR` with reason `Server shutting down` to every connection after what was already queued for it, sends no `QUIT` lines, and exits with status 0 within a few seconds.
- **R33.** Settings follow the precedence and validation in [Configuration](#configuration).
- **R34.** No line from the server is longer than 512 bytes.
- **R35.** An error on one connection is logged and does not stop the server. Connecting, registering and leaving are logged at `info` with the client's address. Passwords and message texts are never logged.

## Limits and timeouts

| Limit | Value |
|---|---|
| Line in either direction, with CR LF | 512 bytes |
| Parameters | 15 |
| Nickname | 9 bytes |
| Channel name | 50 bytes |
| User name, real name | 10 and 100 bytes |
| Topic, away message | 300 and 200 bytes |
| Channel key | 23 bytes |
| Bans in a channel, length of a mask | 50, 100 bytes |
| Message targets, `WHOIS` nicknames | 4 |
| Channels per user | `max_channels`, default 20 |
| Open connections | `max_clients`, default 100 |
| Output queue per connection | `sendq`, default 256 entries |
| Time to register | `registration_timeout`, default 60 s |
| Silence before `PING`, and before removal after it | 120 s and 60 s by default |
| Each write | 10 s |
| Draining after `ERROR` | 2 s |

## Errors and exit codes

| Status | Meaning | Examples |
|---|---|---|
| 0 | Success | stopped with Ctrl-C |
| 1 | Something went wrong while starting or running | cannot bind, message of the day file cannot be read |
| 2 | Something is wrong with what you gave the program | unknown flag, value out of range, bad configuration |

Error messages go to stderr, say what was being attempted, and never include a Rust panic.

## Acceptance criteria

- `cargo run -p draugr-harness -- 30 --bin <path to parley>` passes every stage.
- Two real IRC clients, such as `irssi` and `weechat`, can connect to `parley serve`, join a channel and talk.
- Unit tests cover line framing (fed one byte at a time, and over-long lines), message parsing, casemapping, name rules and ban matching.
- Integration tests start the server on a loopback port chosen by the system and drive several clients.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
- No `unwrap`, `expect` or panic is reachable from input or I/O.
