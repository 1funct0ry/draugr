# 36. Memcached clone: specification

## Scope

You build `magpie`, an **in-memory cache server** that speaks the memcached **text protocol**. Programs store small pieces of data in it under a key, and ask for them again later, so that they do not have to compute or fetch them twice. When `magpie` is full it throws away what has been used least recently.

The protocol is defined by memcached's [protocol.txt](https://github.com/memcached/memcached/blob/master/doc/protocol.txt), which is not an RFC. This page teaches the whole subset, so you do not need to read it.

**Implemented:** `set`, `add`, `replace`, `append`, `prepend`, `cas`, `get`, `gets`, `gat`, `gats`, `delete`, `incr`, `decr`, `touch`, `flush_all`, `stats`, `verbosity`, `version`, `quit`, `noreply`, expiry, least-recently-used eviction, limits and timeouts.

**Left out:**

- The **meta commands** (`mg`, `ms`, `md`, `ma`, `mn`, `me`), memcached's newer command set.
- The **binary protocol** and **UDP**.
- **Authentication** (`-Y` in memcached) and **TLS**.
- **Slab allocation.** memcached carves memory into size classes, each with its own eviction list. `magpie` has one list and uses the ordinary allocator.
- The administration commands `slabs`, `lru`, `lru_crawler`, `watch`, `cache_memlimit`, `shutdown`, and every `stats` sub-command.

Where `magpie` is **stricter or simpler than memcached**, or memcached's document does not say, the rule is marked *(our choice)*.

> memcached has no access control in this subset. Anyone who can connect can read and destroy everything. Keep `magpie` on `127.0.0.1`. Open memcached servers have also been used to attack third parties.

## Command line

```text
magpie [--host <HOST>] [--port <PORT>] [--max-bytes <BYTES>] [--max-item-size <BYTES>]
       [--max-connections <N>] [--timeout <SECS>] [--idle-timeout <SECS>] [--config <FILE>]
magpie --help | --version
```

| Flag | Meaning | Environment variable | Default | Allowed |
|---|---|---|---|---|
| `--host` | Address to listen on | `MAGPIE_HOST` | `127.0.0.1` | IP address or host name |
| `--port` | Port to listen on | `MAGPIE_PORT` | `11211` | 0 to 65535; 0 lets the system choose |
| `--max-bytes` | Most bytes the [cache](#size-and-eviction) holds | `MAGPIE_MAX_BYTES` | `67108864` | 334 to 1099511627776 |
| `--max-item-size` | Longest value accepted | `MAGPIE_MAX_ITEM_SIZE` | `1048576` | 20 to 134217728 |
| `--max-connections` | Clients served at once | `MAGPIE_MAX_CONNECTIONS` | `1024` | 1 to 4096 |
| `--timeout` | Seconds for a started command to arrive in full, and for each write | `MAGPIE_TIMEOUT` | `10` | 1 to 3600 |
| `--idle-timeout` | Seconds a connection may wait between commands | `MAGPIE_IDLE_TIMEOUT` | `300` | 1 to 86400 |
| `--config` | A TOML file | `MAGPIE_CONFIG` | none | a path |

`--max-bytes` must be at least `--max-item-size` + 314, so that the largest item always fits *(our choice)*. The check applies to the final values, wherever each came from.

`magpie` writes nothing to standard output (except for `--help` and `--version`). Logs and errors go to standard error. `RUST_LOG` controls logging; without it, the level is `info`.

## Configuration

`--config` (or `MAGPIE_CONFIG`) names a TOML file. No file is read unless one is named. A named file that cannot be read is an error.

```toml
# magpie.toml
[server]
host = "127.0.0.1"
port = 11211
max_connections = 1024
timeout = 10
idle_timeout = 300

[cache]
max_bytes = 67108864
max_item_size = 1048576
```

Both tables and every key are optional. An unknown table or key, a value of the wrong type, or a value outside the allowed range is an error.

For each setting, the first of these that is present wins: **flag, environment variable, configuration file, default**.

## Protocol

### Overview

There are two roles. The **server** holds the items and listens on TCP; port 11211 is memcached's usual port and needs no special rights. The **client** connects and **speaks first**. There is no greeting.

The client sends commands, and the server answers each one in the order they arrived. A client may send many without waiting for the answers (**pipelining**). The session ends when the client closes the connection or sends `quit`, or when the server has a reason to close it. All connections share **one cache**.

An **item** is what the cache holds:

| Part | What it is |
|---|---|
| key | the name it is stored under |
| value | any bytes, `0` or more of them |
| flags | a 32-bit unsigned number the client chooses; the server only stores it and gives it back |
| expiry | when the item stops existing, or never |
| cas unique | a 64-bit number that changes whenever the value is changed |

### Message format

Two kinds of data travel: **lines** of text, and **data blocks** of raw bytes whose length a line has announced.

```abnf
line-command  = word *( 1*SP word ) eol
store-command = line-command data-block
data-block    = <exactly "bytes" octets> CRLF
eol           = CRLF / LF

key           = 1*250keychar
keychar       = %x21-7E / %x80-FF          ; no space, no control character
flags         = 1*DIGIT                    ; 0 to 4294967295
bytes         = 1*DIGIT                    ; 0 to 2147483647
exptime       = ["-"] 1*DIGIT              ; signed 64-bit
unique        = 1*DIGIT                    ; unsigned 64-bit
delta         = 1*DIGIT                    ; unsigned 64-bit
```

- Words are separated by **one or more spaces**. Spaces at the start or end of a line are ignored.
- Command names are lower-case and **case-sensitive**. `GET` is an unknown command.
- Keys are bytes, not text, and are case-sensitive. They need not be UTF-8.
- A number is digits only (`exptime` may start with `-`). No `+`, no spaces inside, and it must fit its range.

### Framing

**Command lines** end at LF. A CR just before it belongs to the ending, so a bare `\n` is accepted, which is convenient with `nc`. A CR anywhere else is part of the line.

A command line, **including its ending**, is at most **8192 bytes** *(our choice; memcached lets `get` lines grow)*. As soon as 8192 bytes have arrived without an LF, the server replies `CLIENT_ERROR line too long` and closes.

**Data blocks** follow the command lines of the six storage commands. The line says how many bytes the value has, and the server reads **exactly that many**, whatever they are: CR, LF, NUL and text that looks like a command are all just data. Two more bytes must follow, and they must be CR LF. A bare LF does **not** do here.

So the server never searches a data block for its end. It counts.

A line or block may arrive in any number of reads, and one read may hold several commands, or the end of one and the start of the next. A client that closes in the middle of a command gets no reply to it, and it has no effect.

Replies always end lines in CR LF. In a `VALUE` reply the server, too, sends the length first and then exactly that many bytes and CR LF.

### Commands and replies

Each reply line shown is followed by CR LF. `[...]` marks an optional word.

| Command | Replies |
|---|---|
| `set <key> <flags> <exptime> <bytes> [noreply]` + data | `STORED` |
| `add <key> <flags> <exptime> <bytes> [noreply]` + data | `STORED`, `NOT_STORED` |
| `replace <key> <flags> <exptime> <bytes> [noreply]` + data | `STORED`, `NOT_STORED` |
| `append <key> <flags> <exptime> <bytes> [noreply]` + data | `STORED`, `NOT_STORED` |
| `prepend <key> <flags> <exptime> <bytes> [noreply]` + data | `STORED`, `NOT_STORED` |
| `cas <key> <flags> <exptime> <bytes> <unique> [noreply]` + data | `STORED`, `EXISTS`, `NOT_FOUND` |
| `get <key> [<key> ...]` | `VALUE` items, then `END` |
| `gets <key> [<key> ...]` | `VALUE` items with `unique`, then `END` |
| `gat <exptime> <key> [<key> ...]` | `VALUE` items, then `END` |
| `gats <exptime> <key> [<key> ...]` | `VALUE` items with `unique`, then `END` |
| `delete <key> [noreply]` | `DELETED`, `NOT_FOUND` |
| `incr <key> <delta> [noreply]` | the new number, `NOT_FOUND` |
| `decr <key> <delta> [noreply]` | the new number, `NOT_FOUND` |
| `touch <key> <exptime> [noreply]` | `TOUCHED`, `NOT_FOUND` |
| `flush_all [<delay>] [noreply]` | `OK` |
| `stats` | `STAT` lines, then `END` |
| `verbosity <level> [noreply]` | `OK` |
| `version` | `VERSION <text>` |
| `quit` | none; the server closes |

#### Storing: `set`, `add`, `replace`

| Command | Stores when | Otherwise |
|---|---|---|
| `set` | always | |
| `add` | the key is **not** present | `NOT_STORED` |
| `replace` | the key **is** present | `NOT_STORED` |

A stored item has the value, flags and expiry from this command and a new `unique`. `NOT_STORED` changes nothing at all.

```text
C: set greeting 5 0 5\r\n
C: hello\r\n
S: STORED\r\n
C: add greeting 0 0 3\r\n
C: hey\r\n
S: NOT_STORED\r\n
C: replace greeting 0 0 2\r\n
C: yo\r\n
S: STORED\r\n
```

#### Extending: `append`, `prepend`

They add the data **after** or **before** the value of a present item. For a missing key they answer `NOT_STORED`.

The `flags` and `exptime` words must still be there and be valid, but they are **ignored**: the item keeps its own flags and expiry. It gets a new `unique`. If the joined value would be longer than `max_item_size`, the reply is `SERVER_ERROR object too large for cache` and the item is left as it was *(our choice)*.

```text
C: set log 0 0 1\r\n
C: b\r\n
S: STORED\r\n
C: append log 9 9 1\r\n
C: c\r\n
S: STORED\r\n
C: prepend log 0 0 1\r\n
C: a\r\n
S: STORED\r\n
C: get log\r\n
S: VALUE log 0 3\r\n
S: abc\r\n
S: END\r\n
```

#### Retrieving: `get`, `gets`

For each key **in the order asked** that is present, the server sends

```text
VALUE <key> <flags> <bytes> [<unique>]\r\n
<value>\r\n
```

and after the last one `END`. A missing key is skipped without a word. A key named twice is answered twice. `gets` adds the `unique`.

All keys of one command are looked up **at one instant**. If any key is not a valid key, the reply is one `CLIENT_ERROR bad command line format` and no items *(our choice)*.

With `greeting` and `log` left by the two sessions above:

```text
C: get greeting nothing log\r\n
S: VALUE greeting 0 2\r\n
S: yo\r\n
S: VALUE log 0 3\r\n
S: abc\r\n
S: END\r\n
```

An empty value is a `VALUE` line with length `0`, followed by an empty line.

#### Compare and swap: `cas`

`cas` is `set` with a condition: store only if **nobody has changed the item since you read it**. The client reads with `gets`, computes a new value, and sends it back with the `unique` it was given.

| State of the key | Reply | Effect |
|---|---|---|
| missing | `NOT_FOUND` | none |
| present, `unique` differs | `EXISTS` | none |
| present, `unique` equal | `STORED` | value, flags and expiry replaced, new `unique` |

**The `unique` numbers** *(our choice, and close to what memcached does)*: the server keeps one counter for the whole cache. Each time an item is created or its value changes (a storage command that answers `STORED`, or `incr` or `decr` that answers with a number), the counter goes up by one and the item gets the new number. The first item stored after start gets `1`. `touch`, `gat`, `delete`, `flush_all` and refused commands do not use numbers. A number is never used twice.

Here is a session against a freshly started server:

```text
C: set n 0 0 1\r\n
C: 5\r\n
S: STORED\r\n
C: gets n\r\n
S: VALUE n 0 1 1\r\n
S: 5\r\n
S: END\r\n
C: cas n 0 0 1 1\r\n
C: 6\r\n
S: STORED\r\n
C: cas n 0 0 1 1\r\n
C: 7\r\n
S: EXISTS\r\n
C: cas gone 0 0 1 1\r\n
C: 7\r\n
S: NOT_FOUND\r\n
```

#### Deleting: `delete`

With `n` left by the session above:

```text
C: delete n\r\n
S: DELETED\r\n
C: delete n\r\n
S: NOT_FOUND\r\n
```

#### Counting: `incr`, `decr`

The value of the item is read as an **unsigned 64-bit decimal number**: 1 to 20 digits and nothing else *(our choice)*. The server adds or subtracts `delta`, stores the result in place of the value, and replies with it on a line of its own.

- `incr` past 18446744073709551615 **wraps around** to 0 and goes on.
- `decr` below 0 **stops at 0**.
- The result is written without leading zeros. It is not padded.
- Flags and expiry are kept; the item gets a new `unique`.
- A missing key is `NOT_FOUND`. These commands never create an item.

```text
C: set hits 0 0 2\r\n
C: 10\r\n
S: STORED\r\n
C: incr hits 5\r\n
S: 15\r\n
C: decr hits 100\r\n
S: 0\r\n
C: incr nothing 1\r\n
S: NOT_FOUND\r\n
C: incr hits one\r\n
S: CLIENT_ERROR invalid numeric delta argument\r\n
C: set word 0 0 3\r\n
C: cat\r\n
S: STORED\r\n
C: incr word 1\r\n
S: CLIENT_ERROR cannot increment or decrement non-numeric value\r\n
```

#### Expiry: `exptime`, `touch`, `gat`, `gats`

`exptime` in every command that has one means:

| `exptime` | The item |
|---|---|
| `0` | never expires (it can still be evicted) |
| `1` to `2592000` (30 days) | expires that many **seconds from now** |
| above `2592000` | expires at that **Unix time**, seconds since 1970-01-01 UTC |
| negative | is expired at once |

A Unix time in the past also means expired at once. An expired item behaves in every way like a missing one. A command that stores an already expired item still answers `STORED`, uses a `unique`, and leaves nothing to find. It does remove the old item under that key.

A relative time is measured with a clock that does not jump, and the item is gone once exactly that many seconds have passed *(our choice; memcached counts whole seconds and may be up to a second off)*.

`touch` sets a new expiry on an item without reading it. `gat` ("get and touch") and `gats` work like `get` and `gets`, and also give every item they return the new expiry. Neither changes the value or the `unique`.

```text
C: set session 0 60 2\r\n
C: ok\r\n
S: STORED\r\n
C: touch session 3600\r\n
S: TOUCHED\r\n
C: gat 0 session\r\n
S: VALUE session 0 2\r\n
S: ok\r\n
S: END\r\n
C: touch nothing 10\r\n
S: NOT_FOUND\r\n
C: touch session -1\r\n
S: TOUCHED\r\n
C: get session\r\n
S: END\r\n
```

After `gets`-style commands:

```text
C: set s 0 60 2\r\n
C: ok\r\n
S: STORED\r\n
C: gats 3600 s\r\n
S: VALUE s 0 2 1\r\n
S: ok\r\n
S: END\r\n
```

#### Emptying: `flush_all`

`flush_all` removes **every** item and answers `OK`.

`flush_all <delay>` answers `OK` at once and removes, **when the delay has passed**, every item present at that moment, including ones stored after the command. `<delay>` is read like an `exptime`: up to 30 days it is seconds from now, above that a Unix time. A delay of `0`, or a time already past, means now. A negative delay is an `invalid exptime argument`.

There is at most one flush waiting. A newer `flush_all`, with or without a delay, replaces it.

```text
C: set a 0 0 1\r\n
C: x\r\n
S: STORED\r\n
C: flush_all\r\n
S: OK\r\n
C: get a\r\n
S: END\r\n
C: flush_all 30\r\n
S: OK\r\n
```

#### `stats`

One line `STAT <name> <value>` per statistic, in **any order**, then `END`. Clients must ignore names they do not know. `magpie` sends at least these:

| Name | Value |
|---|---|
| `pid` | process id |
| `uptime` | whole seconds since start |
| `time` | current Unix time |
| `version` | the text `version` replies with |
| `curr_connections` | connections open now |
| `total_connections` | connections accepted since start |
| `curr_items` | items held now. An expired item may be counted until something notices it |
| `total_items` | storage commands answered `STORED` since start |
| `bytes` | [size](#size-and-eviction) of the items held now |
| `limit_maxbytes` | `max_bytes` |
| `cmd_get` | keys looked up by `get`, `gets`, `gat`, `gats` |
| `get_hits`, `get_misses` | how many of those were found, and were not |
| `cmd_set` | storage commands whose data block was accepted, whatever the reply |
| `cmd_flush` | `flush_all` commands |
| `cmd_touch` | keys looked up by `touch`, `gat`, `gats` |
| `touch_hits`, `touch_misses` | how many of those were found, and were not |
| `delete_hits`, `delete_misses` | `delete` answered `DELETED`, `NOT_FOUND` |
| `incr_hits`, `incr_misses` | `incr` answered a number, `NOT_FOUND` |
| `decr_hits`, `decr_misses` | the same for `decr` |
| `cas_hits`, `cas_badval`, `cas_misses` | `cas` answered `STORED`, `EXISTS`, `NOT_FOUND` |
| `evictions` | live items thrown away to make room |
| `reclaimed` | expired items thrown away to make room |

A `gat` key counts in **both** the `get` and the `touch` statistics.

```text
C: stats\r\n
S: STAT pid 4711\r\n
S: STAT uptime 12\r\n
...
S: STAT curr_items 3\r\n
...
S: END\r\n
```

`stats` with any word after it is answered `ERROR`.

#### `verbosity`, `version`, `quit`

`verbosity <level>` takes a number from 0 to 4294967295, answers `OK` and changes nothing; some clients send it when they connect. `version` answers with one line; the text after `VERSION ` is yours to choose, and `magpie`'s own version number is a good choice. `quit` makes the server close without replying.

```text
C: verbosity 1\r\n
S: OK\r\n
C: version\r\n
S: VERSION 0.1.0\r\n
C: quit\r\n
(the server closes)
```

`version` and `quit` take no words.

#### `noreply`

Where the table shows `[noreply]`, that word in that place makes the server send **nothing** for this command: not the result, and not an error about its words or its data. The command still takes effect, and a data block is still read.

```text
C: set a 0 0 1 noreply\r\n
C: x\r\n
C: delete nothing noreply\r\n
C: get a\r\n
S: VALUE a 0 1\r\n
S: x\r\n
S: END\r\n
```

A line with the wrong number of words is not a command with `noreply`; it is answered `ERROR`.

### Size and eviction

The **size** of an item is

```text
key length + value length + 64
```

where 64 stands for the bookkeeping around it *(our choice)*. The cache never holds more than `max_bytes` in total size.

When storing or growing an item would pass that limit, the server removes items until the new one fits, always the **least recently used** first. The item being replaced or extended is not counted twice and is never removed to make room for itself. A removed item that was still alive counts as an `eviction`; one that had expired counts as `reclaimed`.

An item is **used** when:

- a `get`, `gets`, `gat`, `gats` or `touch` finds it,
- a storage command answers `STORED` for it,
- `incr` or `decr` changes it.

A refused `add`, `replace` or `cas` is **not** a use *(our choice)*.

Example, with `--max-bytes 400 --max-item-size 20`. An item with a 1-byte key and a 10-byte value has size 75, so five fit (375) and six do not. After storing `a`, `b`, `c`, `d`, `e` and then reading `a`, storing `f` evicts `b`.

Finding the item to evict must not take longer as the cache fills up.

### States

Each connection is in one of these states:

| State | What arrives | Next |
|---|---|---|
| **idle** | the first byte of a line | reading a line |
| **reading a line** | a whole line: a retrieval or other command | answer it, then idle |
| | a whole line: a storage command whose `bytes` can be read | reading a block, or swallowing |
| **reading a block** | `bytes` + 2 bytes | execute, answer, then idle |
| **swallowing** | `bytes` + 2 bytes, thrown away | idle |

There is no login and no order between commands: every command is valid whenever a new line is expected.

### Timing

- **Idle.** A connection with no unread bytes that sends nothing for `idle_timeout` seconds is closed without a word.
- **Unfinished command.** From the first byte of a command, the whole command, data block included, must arrive within `timeout` seconds. Otherwise the server replies `CLIENT_ERROR timeout` and closes *(our choice)*. Sending one byte now and then does not extend the time.
- **Slow reader.** If a write to the client makes no progress for `timeout` seconds, the server closes.
- **Connection limit.** Past `max_connections`, a new connection is sent `SERVER_ERROR too many open connections` and closed.
- One connection's slowness never delays another.

### Errors

| Reply | When | Connection |
|---|---|---|
| `ERROR` | unknown command, empty line, or the wrong number of words for a command | stays open |
| `CLIENT_ERROR bad command line format` | a key, flags, exptime, unique or level that is not valid | stays open |
| `CLIENT_ERROR bad command line format` | the `bytes` of a storage command is not valid | **closed** |
| `CLIENT_ERROR bad data chunk` | the two bytes after the data are not CR LF | stays open |
| `CLIENT_ERROR invalid numeric delta argument` | the `delta` of `incr`/`decr` is not valid | stays open |
| `CLIENT_ERROR cannot increment or decrement non-numeric value` | the stored value is not a number | stays open |
| `CLIENT_ERROR invalid exptime argument` | the `exptime` of `touch`, `gat`, `gats`, or the delay of `flush_all`, is not valid | stays open |
| `SERVER_ERROR object too large for cache` | a value over `max_item_size` | stays open |
| `CLIENT_ERROR line too long` | see [Framing](#framing) | closed |
| `CLIENT_ERROR timeout` | see [Timing](#timing) | closed |
| `SERVER_ERROR too many open connections` | see [Timing](#timing) | closed |

A command answered with an error changes nothing, with one exception below.

#### Errors in storage commands

The server must not lose its place in the stream, so the order of checks matters:

1. **Number of words.** Wrong (the last word, if there is one extra, must be `noreply`): `ERROR`. No data block is expected, so whatever follows is read as commands.
2. **`bytes`.** Not a valid number: the server cannot know where the data ends. It replies `CLIENT_ERROR bad command line format` and closes.
3. **The other words.** An invalid key, flags, exptime or unique: the server **swallows** `bytes` + 2 bytes, then replies `CLIENT_ERROR bad command line format`.
4. **Size.** `bytes` above `max_item_size`: the server swallows `bytes` + 2 bytes, then replies `SERVER_ERROR object too large for cache`. **For `set` only**, any item already under that key is removed, so that nobody goes on reading a value the client meant to replace.
5. **The block.** It reads `bytes` + 2 bytes. If the last two are not CR LF it replies `CLIENT_ERROR bad data chunk`. It has consumed exactly `bytes` + 2 bytes; what follows is the next command.

Swallowing throws bytes away as they arrive. It must not collect them in memory first.

### Example sessions

A complete session against a freshly started server, from connect to close. `\r\n` marks the two bytes CR LF.

```text
(connect)
C: set colour 0 0 4\r\n
C: blue\r\n
S: STORED\r\n
C: gets colour\r\n
S: VALUE colour 0 4 1\r\n
S: blue\r\n
S: END\r\n
C: append colour 0 0 5\r\n
C: -grey\r\n
S: STORED\r\n
C: cas colour 0 0 3 1\r\n
C: red\r\n
S: EXISTS\r\n
C: get colour\r\n
S: VALUE colour 0 9\r\n
S: blue-grey\r\n
S: END\r\n
C: delete colour\r\n
S: DELETED\r\n
C: quit\r\n
(the server closes)
```

A value may hold anything. Here the value is the 6 bytes `a`, CR, LF, NUL, `E`, `0xFF`:

```text
C: set blob 0 0 6\r\n            73 65 74 20 62 6c 6f 62 20 30 20 30 20 36 0d 0a
C: <value>\r\n                  61 0d 0a 00 45 ff 0d 0a
S: STORED\r\n                   53 54 4f 52 45 44 0d 0a
C: get blob\r\n                 67 65 74 20 62 6c 6f 62 0d 0a
S: VALUE blob 0 6\r\n           56 41 4c 55 45 20 62 6c 6f 62 20 30 20 36 0d 0a
S: <value>\r\n                  61 0d 0a 00 45 ff 0d 0a
S: END\r\n                      45 4e 44 0d 0a
```

### Error and edge-case examples

Wrong words and unknown commands:

```text
C: fetch a\r\n
S: ERROR\r\n
C: get\r\n
S: ERROR\r\n
C: \r\n
S: ERROR\r\n
C: set a 0 0\r\n
S: ERROR\r\n
```

A bad `flags` word. The data block is swallowed, so the next command is read correctly:

```text
C: set a x 0 3\r\n
C: abc\r\n
S: CLIENT_ERROR bad command line format\r\n
C: get a\r\n
S: END\r\n
```

A data block that is longer than announced. Five bytes `hello` are expected, then CR LF; the server reads `hello` and then `!!`, which is wrong. The CR LF left over is an empty line:

```text
C: set a 0 0 5\r\n
C: hello!!\r\n
S: CLIENT_ERROR bad data chunk\r\n
S: ERROR\r\n
```

Too large, with `--max-item-size 20`:

```text
C: set a 0 0 21\r\n
C: aaaaaaaaaaaaaaaaaaaaa\r\n
S: SERVER_ERROR object too large for cache\r\n
```

A length that cannot be read:

```text
C: set a 0 0 lots\r\n
S: CLIENT_ERROR bad command line format\r\n
(the server closes)
```

**Split delivery.** These four pieces, sent with pauses between them, are one command, answered once:

```text
C: se
C: t a 0 0 5\r
C: \nhel
C: lo\r\n
S: STORED\r\n
```

**Pipelining.** One write holding three commands gets three replies in order:

```text
C: set a 0 0 1\r\nx\r\nget a\r\ndelete a\r\n
S: STORED\r\nVALUE a 0 1\r\nx\r\nEND\r\nDELETED\r\n
```

## Behavior

- **R1.** `--help` and `--version` work and exit with status 0.
- **R2.** Once listening, `magpie` logs `listening on HOST:PORT` with the address it bound. A port it cannot bind is reported with the address, and the exit status is 1.
- **R3.** `set` stores and `get` returns a value byte for byte, with its flags.
- **R4.** `add` and `replace` store only under their condition.
- **R5.** `append` and `prepend` extend a present value and keep its flags and expiry.
- **R6.** `gets` and `cas` behave as in [Compare and swap](#compare-and-swap-cas), with the `unique` numbering given there.
- **R7.** `delete` removes an item.
- **R8.** `incr` and `decr` behave as in [Counting](#counting-incr-decr).
- **R9.** Expiry times behave as in [Expiry](#expiry-exptime-touch-gat-gats).
- **R10.** `touch`, `gat` and `gats` set a new expiry and leave the `unique` alone.
- **R11.** `flush_all`, with and without a delay, behaves as in [Emptying](#emptying-flush_all).
- **R12.** `noreply` behaves as in [`noreply`](#noreply).
- **R13.** Unknown commands, wrong word counts and invalid words are answered as in [Errors](#errors).
- **R14.** Data blocks, swallowing and too-large values follow [Errors in storage commands](#errors-in-storage-commands).
- **R15.** The line limit is enforced.
- **R16.** Commands split over several reads, and several commands in one read, work. A half command has no effect.
- **R17.** Sizes, the limit and least-recently-used eviction follow [Size and eviction](#size-and-eviction).
- **R18.** `stats` reports the statistics listed.
- **R19.** `version`, `verbosity` and `quit` work.
- **R20.** Connections are served at the same time, and each command is atomic.
- **R21.** Timeouts and the connection limit follow [Timing](#timing).
- **R22.** Settings follow the precedence and validation in [Configuration](#configuration).
- **R23.** On Ctrl-C (SIGINT) `magpie` stops accepting, closes idle connections at once, finishes commands already started, and exits with status 0.

## Limits and timeouts

| Limit | Value |
|---|---|
| Command line, with its ending | 8192 bytes |
| Key | 250 bytes |
| Value | `max_item_size`, default 1 MiB |
| Cache total | `max_bytes`, default 64 MiB |
| Client connections | `max_connections`, default 1024 |
| Unfinished command, stalled write | `timeout`, default 10 s |
| Idle connection | `idle_timeout`, default 300 s |

## Errors and exit codes

| Status | Meaning | Examples |
|---|---|---|
| 0 | Success | stopped on Ctrl-C |
| 1 | The system refused | cannot bind the address |
| 2 | Something is wrong with what you gave the program | unknown flag, value out of range, bad configuration |

Error messages go to standard error, say what was being attempted, and never include a Rust panic.

## Acceptance criteria

- `cargo run -p draugr-harness -- 36 --bin <path to magpie>` passes every stage.
- The sessions on this page, typed into `nc`, get the replies shown.
- Unit tests cover command-line parsing, expiry times, `incr`/`decr` arithmetic, sizes and eviction order, without any sockets or sleeping.
- Integration tests run the server on a port chosen by the system.
- Eviction does not search the whole cache.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
- No `unwrap`, `expect` or panic is reachable from input or I/O.
