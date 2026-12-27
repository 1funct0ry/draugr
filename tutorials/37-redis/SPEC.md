# 37. Redis clone: specification

## Scope

You build `hoard`, an **in-memory data store** that speaks **RESP**, the Redis serialization protocol. Clients keep strings, lists and hashes in it under keys, give keys a time to live, and, if asked to, `hoard` keeps a log on disk so that the data is still there after a restart. `redis-cli` and Redis client libraries can talk to it.

The protocol is defined by the [Redis serialization protocol specification](https://redis.io/docs/latest/develop/reference/protocol-spec/), and the commands by the [Redis command reference](https://redis.io/docs/latest/commands/). Neither is an RFC. This page teaches the whole subset, so you do not need to read them.

**Implemented:** RESP2 requests and replies, inline commands, pipelining, `PING`, `ECHO`, `HELLO`, `QUIT`, `GET`, `SET`, `MGET`, `MSET`, `APPEND`, `STRLEN`, `INCR`, `DECR`, `INCRBY`, `DECRBY`, `DEL`, `EXISTS`, `TYPE`, `KEYS`, `DBSIZE`, `FLUSHALL`, `EXPIRE`, `PEXPIRE`, `EXPIREAT`, `PEXPIREAT`, `TTL`, `PTTL`, `PERSIST`, `LPUSH`, `RPUSH`, `LPOP`, `RPOP`, `LLEN`, `LRANGE`, `HSET`, `HGET`, `HDEL`, `HGETALL`, `HLEN`, `BGREWRITEAOF`, an append-only log, a memory limit and timeouts.

**Left out:**

- **RESP3**, the newer protocol version.
- **Sets, sorted sets, streams** and the other data types.
- **Publish/subscribe**, blocking commands (`BLPOP`), transactions (`MULTI`), scripting.
- **Passwords**, access control and **TLS**.
- **Replication** and **Cluster**.
- **RDB snapshots** (`SAVE`, `BGSAVE`). Persistence is the append-only log only.
- **Numbered databases** (`SELECT`) and **eviction** (when memory is full, writes are refused).
- The `NX`, `XX`, `GT`, `LT` options of `EXPIRE` and friends.
- **Quoting** in inline commands.

Where `hoard` is **stricter or simpler than Redis**, the rule is marked *(our choice)*.

> `hoard` has no access control. Anyone who can connect can read and destroy everything. Keep it on `127.0.0.1`.

## Command line

```text
hoard [--host <HOST>] [--port <PORT>] [--aof <FILE>] [--fsync <POLICY>] [--max-memory <BYTES>]
      [--max-bulk-size <BYTES>] [--max-request-size <BYTES>] [--max-connections <N>]
      [--timeout <SECS>] [--idle-timeout <SECS>] [--config <FILE>]
hoard --help | --version
```

| Flag | Meaning | Environment variable | Default | Allowed |
|---|---|---|---|---|
| `--host` | Address to listen on | `HOARD_HOST` | `127.0.0.1` | IP address or host name |
| `--port` | Port to listen on | `HOARD_PORT` | `6379` | 0 to 65535; 0 lets the system choose |
| `--aof` | [Append-only log](#persistence) file | `HOARD_AOF` | none: memory only | a path |
| `--fsync` | When the log is forced to disk | `HOARD_FSYNC` | `everysec` | `always`, `everysec`, `no` |
| `--max-memory` | [Memory limit](#memory-limit) | `HOARD_MAX_MEMORY` | `268435456` | 1024 to 1099511627776 |
| `--max-bulk-size` | Longest single argument | `HOARD_MAX_BULK_SIZE` | `1048576` | 64 to 536870912 |
| `--max-request-size` | Longest whole request | `HOARD_MAX_REQUEST_SIZE` | `16777216` | 1088 to 1073741824 |
| `--max-connections` | Clients served at once | `HOARD_MAX_CONNECTIONS` | `1024` | 1 to 4096 |
| `--timeout` | Seconds for a started request to arrive in full, and for each write | `HOARD_TIMEOUT` | `10` | 1 to 3600 |
| `--idle-timeout` | Seconds a connection may wait between requests | `HOARD_IDLE_TIMEOUT` | `300` | 1 to 86400 |
| `--config` | A TOML file | `HOARD_CONFIG` | none | a path |

`--max-request-size` must be at least `--max-bulk-size` + 1024 *(our choice)*. The check applies to the final values, wherever each came from.

`hoard` writes nothing to standard output (except for `--help` and `--version`). Logs and errors go to standard error. `RUST_LOG` controls logging; without it, the level is `info`.

## Configuration

`--config` (or `HOARD_CONFIG`) names a TOML file. No file is read unless one is named. A named file that cannot be read is an error.

```toml
# hoard.toml
[server]
host = "127.0.0.1"
port = 6379
max_connections = 1024
timeout = 10
idle_timeout = 300

[limits]
max_memory = 268435456
max_bulk_size = 1048576
max_request_size = 16777216

[persistence]
aof = "hoard.aof"
fsync = "everysec"
```

All tables and keys are optional. An unknown table or key, a value of the wrong type, or a value outside the allowed range is an error. A relative `aof` path is relative to the directory `hoard` runs in.

For each setting, the first of these that is present wins: **flag, environment variable, configuration file, default**.

## Protocol

### Overview

There are two roles. The **server** holds the data and listens on TCP; 6379 is the usual Redis port and needs no special rights. The **client** connects and **speaks first**. There is no greeting.

The client sends **requests** (a command name and its arguments) and the server sends exactly one **reply** to each, in the order the requests arrived. A client may send many requests without waiting (**pipelining**). The session ends when the client closes the connection or sends `QUIT`, or when the server has a reason to close it. All connections share one data set.

### Message format

RESP values start with a **type byte**, and their parts end in CR LF:

```abnf
reply        = simple / error / integer / bulk / null-bulk / array / null-array
simple       = "+" *text CRLF              ; a short status, such as OK
error        = "-" *text CRLF              ; the first word names the kind of error
integer      = ":" number CRLF             ; signed 64-bit
bulk         = "$" length CRLF *OCTET CRLF ; exactly "length" octets
null-bulk    = "$-1" CRLF                  ; "there is no such thing"
array        = "*" count CRLF *reply       ; exactly "count" replies
null-array   = "*-1" CRLF
text         = %x20-7E

request      = array-request / inline
array-request = "*" count CRLF 1*bulk      ; exactly "count" bulk strings
inline       = [word *(1*(SP / HTAB) word)] [CR] LF
```

- A **bulk string** may hold any bytes: CR, LF, NUL, anything. Its length is announced, so nothing is escaped.
- An empty bulk string is `$0\r\n\r\n`. It is not the same as null.
- An empty array is `*0\r\n`.

**Numbers**, in headers, in arguments and in stored values, are written one way only: `0`, or an optional `-` followed by a digit from 1 to 9 and then any digits. No `+`, no leading zeros, no spaces, no `-0`. They must fit a signed 64-bit integer. Redis applies the same rule.

### Framing

The **first byte** of a request says which form it has.

**Array requests** (the first byte is `*`) are what client libraries send. The command name is the first bulk string. Each header line ends in exactly CR LF, and each bulk string's data is followed by CR LF. The server counts the data and never searches it.

A count of zero or less (`*0`, `*-1`) is an empty request: it is **ignored, with no reply**.

**Inline requests** (any other first byte) are for typing by hand. The line ends at LF, with an optional CR before it. Words are separated by spaces or tabs; there is no quoting *(our choice)*. A line with no words is ignored, with no reply.

A request may arrive in any number of reads, and one read may hold several requests, or the end of one and the start of the next. A client that closes in the middle of a request gets no reply to it, and it has no effect.

**Limits:**

| What | Limit |
|---|---|
| An inline line or a header line, with its ending | 65536 bytes |
| Elements in a request | 1048576 |
| One bulk string | `max_bulk_size` |
| One whole array request, headers included | `max_request_size` |

The server checks an announced count or length **before** it allocates anything for it.

### Protocol errors

When the server cannot tell where the next request starts, it sends one error and **closes**. Replies to earlier requests are sent first.

| Reply | When |
|---|---|
| `-ERR Protocol error: invalid multibulk length` | the count after `*` is not a number, is over 1048576, or its line does not end in CR LF |
| `-ERR Protocol error: expected '$', got 'X'` | an element does not start with `$`. `X` is the byte found, or `?` if it is not printable ASCII |
| `-ERR Protocol error: invalid bulk length` | a length that is not a number, is negative or over `max_bulk_size`; a header line not ending in CR LF; data not followed by CR LF *(our choice)* |
| `-ERR Protocol error: too big inline request` | 65536 bytes of an inline or header line have arrived with no LF |
| `-ERR Protocol error: request too large` | the request would be longer than `max_request_size` *(our choice)* |

```text
C: *1\r\n:1\r\n
S: -ERR Protocol error: expected '$', got ':'\r\n
(the server closes)

C: *x\r\n
S: -ERR Protocol error: invalid multibulk length\r\n
(the server closes)

C: *1\r\n$-1\r\n
S: -ERR Protocol error: invalid bulk length\r\n
(the server closes)
```

### Command errors

The request was read whole, so the connection **stays open** and nothing changes.

| Reply | When |
|---|---|
| `-ERR unknown command 'NAME'` | the command is not one of those here *(our choice; Redis adds more text)* |
| `-ERR wrong number of arguments for 'name' command` | `name` is the command in lower case |
| `-ERR syntax error` | an option that is unknown, repeated, contradictory or missing its value |
| `-ERR value is not an integer or out of range` | a [number](#message-format) was needed |
| `-ERR increment or decrement would overflow` | the result of counting does not fit |
| `-ERR invalid expire time in 'name' command` | see [Expiry](#expiry) |
| `-WRONGTYPE Operation against a key holding the wrong kind of value` | for example `GET` on a list |
| `-OOM command not allowed when used memory > 'maxmemory'.` | see [Memory limit](#memory-limit) |

In `unknown command`, `NAME` is the name as sent, cut to 128 bytes, with every byte that is not printable ASCII replaced by `?`. An error reply is one line, and a client must not be able to put a line break into it.

**Command names and option words are not case-sensitive.** Keys, fields and values are bytes, and are compared exactly.

Arguments are checked in this order: the command is known, the number of arguments, the options and numbers, then the type of the key.

```text
C: FLY\r\n
S: -ERR unknown command 'FLY'\r\n
C: GET\r\n
S: -ERR wrong number of arguments for 'get' command\r\n
```

### Commands

Examples show **inline** requests for readability. The array form of the same request gives the same reply. `[...]` is optional and `...` repeats.

#### Connection

| Command | Reply |
|---|---|
| `PING [message]` | `+PONG`, or the message as a bulk string |
| `ECHO message` | the message as a bulk string |
| `HELLO [version]` | server facts, below |
| `QUIT` | `+OK`, then the server closes. Extra arguments are ignored |

```text
C: PING\r\n
S: +PONG\r\n
C: PING hi\r\n
S: $2\r\nhi\r\n
C: ECHO hello\r\n
S: $5\r\nhello\r\n
C: QUIT\r\n
S: +OK\r\n
(the server closes)
```

`HELLO` with no argument or with `2` replies with an array of 14 elements, alternating names and values (the example puts one pair on each line, spaced apart for reading). Its `id` is a number that is different for every connection, and `version` is `hoard`'s own:

```text
C: HELLO 2\r\n
S: *14\r\n
S: $6\r\nserver\r\n    $5\r\nhoard\r\n
S: $7\r\nversion\r\n   $5\r\n0.1.0\r\n
S: $5\r\nproto\r\n     :2\r\n
S: $2\r\nid\r\n        :1\r\n
S: $4\r\nmode\r\n      $10\r\nstandalone\r\n
S: $4\r\nrole\r\n      $6\r\nmaster\r\n
S: $7\r\nmodules\r\n   *0\r\n
C: HELLO 3\r\n
S: -NOPROTO unsupported protocol version\r\n
```

A version that is not a number is `-ERR Protocol version is not an integer or out of range`. Any argument after the version is a syntax error.

#### Strings

| Command | Reply |
|---|---|
| `GET key` | the value, or `$-1` |
| `SET key value [options]` | `+OK`, `$-1`, or the old value |
| `MGET key [key ...]` | an array, one value or `$-1` for each key |
| `MSET key value [key value ...]` | `+OK` |
| `APPEND key value` | `:` the new length |
| `STRLEN key` | `:` the length, or `:0` |
| `INCR key`, `DECR key` | `:` the new number |
| `INCRBY key n`, `DECRBY key n` | `:` the new number |

The options of `SET`, in any order:

| Option | Effect |
|---|---|
| `NX` | store only if the key does **not** exist |
| `XX` | store only if the key **does** exist |
| `GET` | reply with the old value (or `$-1`) instead of `+OK` |
| `EX s` | expire in `s` seconds |
| `PX ms` | expire in `ms` milliseconds |
| `EXAT t` | expire at Unix time `t`, in seconds |
| `PXAT t` | expire at Unix time `t`, in milliseconds |
| `KEEPTTL` | keep the expiry the key has now |

At most one of `NX` and `XX`, and at most one of `EX`, `PX`, `EXAT`, `PXAT` and `KEEPTTL`. When `NX` or `XX` stops the store, the reply is `$-1`, unless `GET` was given: then it is the old value, as always. `SET` replaces a key of **any** type, and removes its expiry unless told otherwise. With `GET`, a key that is not a string is a `WRONGTYPE` error and nothing is stored.

```text
C: SET colour blue\r\n
S: +OK\r\n
C: GET colour\r\n
S: $4\r\nblue\r\n
C: GET nothing\r\n
S: $-1\r\n
C: SET colour red NX\r\n
S: $-1\r\n
C: SET colour red XX GET\r\n
S: $4\r\nblue\r\n
C: SET colour green NX GET\r\n
S: $3\r\nred\r\n
C: SET colour pink NX XX\r\n
S: -ERR syntax error\r\n
```

`MSET` stores all its pairs at one instant and removes their expiry. A missing value is a wrong number of arguments. `MGET` gives `$-1` for a key that is missing **or not a string**.

```text
C: MSET a 1 b 2\r\n
S: +OK\r\n
C: MGET a nothing b\r\n
S: *3\r\n$1\r\n1\r\n$-1\r\n$1\r\n2\r\n
```

`APPEND` adds to the end of a string; a missing key starts empty. If the result would be longer than `max_bulk_size`, the reply is `-ERR string exceeds maximum allowed size` and nothing changes.

```text
C: APPEND log ab\r\n
S: :2\r\n
C: APPEND log c\r\n
S: :3\r\n
C: STRLEN log\r\n
S: :3\r\n
```

The counting commands read the value as a [number](#message-format); a missing key counts as `0`. They store the result as text and keep the key's expiry. A value that is not a number is `not an integer`; a result outside 64 bits is `would overflow`, and `DECRBY` by -9223372036854775808 is `-ERR decrement would overflow`.

```text
C: INCR hits\r\n
S: :1\r\n
C: INCRBY hits 10\r\n
S: :11\r\n
C: DECR hits\r\n
S: :10\r\n
C: DECRBY hits 20\r\n
S: :-10\r\n
C: SET word cat\r\n
S: +OK\r\n
C: INCR word\r\n
S: -ERR value is not an integer or out of range\r\n
```

#### Keys

| Command | Reply |
|---|---|
| `DEL key [key ...]` | `:` how many were removed |
| `EXISTS key [key ...]` | `:` how many exist; a key named twice counts twice |
| `TYPE key` | `+string`, `+list`, `+hash`, or `+none` |
| `KEYS pattern` | an array of the matching keys, in **any order** |
| `DBSIZE` | `:` the number of keys |
| `FLUSHALL [ASYNC \| SYNC]` | `+OK`; every key is removed. The word changes nothing |

```text
C: SET a 1\r\n
S: +OK\r\n
C: EXISTS a a nothing\r\n
S: :2\r\n
C: TYPE a\r\n
S: +string\r\n
C: DBSIZE\r\n
S: :1\r\n
C: KEYS *\r\n
S: *1\r\n$1\r\na\r\n
C: DEL a nothing\r\n
S: :1\r\n
C: FLUSHALL\r\n
S: +OK\r\n
```

A **pattern** is matched byte by byte against the whole key:

| In the pattern | Matches |
|---|---|
| `*` | any run of bytes, including none |
| `?` | exactly one byte |
| `[abc]` | one of the bytes listed |
| `[a-z]` | one byte in the range; the ends may be in either order |
| `[^abc]` | one byte **not** listed |
| `\x` | the byte `x` itself, inside or outside brackets |
| any other byte | itself |

A `[` with no closing `]` matches nothing *(our choice)*. Matching must take time proportional, at worst, to pattern length × key length: a pattern of many `*` must not stall the server.

#### Expiry

| Command | Reply |
|---|---|
| `EXPIRE key seconds` | `:1` done, `:0` no such key |
| `PEXPIRE key milliseconds` | the same |
| `EXPIREAT key unix-seconds` | the same |
| `PEXPIREAT key unix-milliseconds` | the same |
| `TTL key` | seconds left, rounded to the nearest; `-1` no expiry; `-2` no key |
| `PTTL key` | the same in milliseconds |
| `PERSIST key` | `:1` an expiry was removed, `:0` otherwise |

An expiry is kept as a **moment**: a Unix time in milliseconds. A relative time is added to the current time when the command runs. So an expiry survives a restart, and if the system clock is changed, expiry moves with it. Redis does the same.

- A key whose moment has passed **does not exist**, for every command.
- It is also **removed within one second**, even if nobody asks for it, so that `DBSIZE` and memory recover.
- In the four `EXPIRE` commands, a moment that is now or past (including zero or negative seconds) removes the key at once, and replies `:1`.
- In `SET`, the number after `EX`, `PX`, `EXAT` or `PXAT` must be **greater than 0**, else `invalid expire time`. An `EXAT` or `PXAT` in the past is accepted: the reply is `+OK` and the key does not exist afterwards.
- A moment that does not fit a signed 64-bit count of milliseconds is `invalid expire time`, naming the command.
- `INCR`, `APPEND`, `LPUSH`, `HSET` and the like keep the expiry. `SET` and `MSET` remove it.

```text
C: SET session ok EX 100\r\n
S: +OK\r\n
C: TTL session\r\n
S: :100\r\n
C: PERSIST session\r\n
S: :1\r\n
C: TTL session\r\n
S: :-1\r\n
C: PEXPIRE session 5000\r\n
S: :1\r\n
C: PTTL session\r\n
S: :4999\r\n            (some number up to 5000)
C: EXPIRE nothing 10\r\n
S: :0\r\n
C: EXPIRE session -1\r\n
S: :1\r\n
C: TTL session\r\n
S: :-2\r\n
C: SET k v EX 0\r\n
S: -ERR invalid expire time in 'set' command\r\n
C: SET k v\r\n
S: +OK\r\n
C: EXPIREAT k 4102444800\r\n
S: :1\r\n
C: PEXPIREAT k 1\r\n
S: :1\r\n
C: EXISTS k\r\n
S: :0\r\n
```

#### Lists

A list is a sequence of byte strings with a **head** (left) and a **tail** (right). Indexes start at 0 at the head.

| Command | Reply |
|---|---|
| `LPUSH key element [element ...]` | `:` the new length. Elements go to the head one at a time |
| `RPUSH key element [element ...]` | `:` the new length; they go to the tail |
| `LPOP key [count]`, `RPOP key [count]` | removed elements, below |
| `LLEN key` | `:` the length, or `:0` |
| `LRANGE key start stop` | an array of the elements from `start` to `stop`, both included |

Without `count`, a pop replies with one bulk string, or `$-1` if the key is missing. With `count`, it replies with an array of up to `count` elements in the order removed, `*0` for a count of 0, or `*-1` if the key is missing. A count that is negative or not a number is `-ERR value is out of range, must be positive`.

In `LRANGE`, a negative index counts from the end (`-1` is the last element). Indexes outside the list are cut to it. If `start` ends up after `stop`, or the key is missing, the reply is `*0`.

A list with no elements **does not exist**: popping the last one removes the key.

```text
C: RPUSH q b c\r\n
S: :2\r\n
C: LPUSH q a\r\n
S: :3\r\n
C: LRANGE q 0 -1\r\n
S: *3\r\n$1\r\na\r\n$1\r\nb\r\n$1\r\nc\r\n
C: LLEN q\r\n
S: :3\r\n
C: LPOP q\r\n
S: $1\r\na\r\n
C: RPOP q 5\r\n
S: *2\r\n$1\r\nc\r\n$1\r\nb\r\n
C: EXISTS q\r\n
S: :0\r\n
C: LPOP q\r\n
S: $-1\r\n
C: LPOP q 2\r\n
S: *-1\r\n
```

#### Hashes

A hash maps **fields** to values.

| Command | Reply |
|---|---|
| `HSET key field value [field value ...]` | `:` how many fields are **new** |
| `HGET key field` | the value, or `$-1` |
| `HDEL key field [field ...]` | `:` how many were removed |
| `HGETALL key` | an array: field, value, field, value, ... in **any order**; `*0` if missing |
| `HLEN key` | `:` the number of fields, or `:0` |

A hash with no fields does not exist.

```text
C: HSET user name ada\r\n
S: :1\r\n
C: HSET user name eve lang rust\r\n
S: :1\r\n
C: HGET user name\r\n
S: $3\r\neve\r\n
C: HLEN user\r\n
S: :2\r\n
C: HDEL user lang nothing\r\n
S: :1\r\n
C: HGETALL user\r\n
S: *2\r\n$4\r\nname\r\n$3\r\neve\r\n
C: GET user\r\n
S: -WRONGTYPE Operation against a key holding the wrong kind of value\r\n
```

#### `BGREWRITEAOF`

See [Rewriting the log](#rewriting-the-log).

```text
C: BGREWRITEAOF\r\n
S: +Background append only file rewriting started\r\n
```

### States

| State | What arrives | Next |
|---|---|---|
| **idle** | the first byte of a request | reading |
| **reading** | the rest of a request | execute, reply, then idle |
| any | a [protocol error](#protocol-errors), or `QUIT` | closed |

There is no login and no required order: every command is valid whenever a new request is expected.

### Timing

- **Idle.** A connection with no unread bytes that sends nothing for `idle_timeout` seconds is closed without a word.
- **Unfinished request.** From the first byte of a request, the whole request must arrive within `timeout` seconds. Otherwise the server replies `-ERR timeout` and closes *(our choice)*. Sending one byte now and then does not extend the time.
- **Slow reader.** If a write to the client makes no progress for `timeout` seconds, the server closes.
- **Connection limit.** Past `max_connections`, a new connection is sent `-ERR max number of clients reached` and closed.
- One connection's slowness never delays another.

### Memory limit

`hoard` keeps an estimate of the bytes it holds *(our choice; Redis measures its allocator)*:

```text
for each key:        64 + key length
  plus, a string:    value length
  plus, a list:      16 + element length, for each element
  plus, a hash:      16 + field length + value length, for each field
```

When the total is **already over** `max_memory`, these commands are refused with the `OOM` error: `SET`, `MSET`, `APPEND`, `INCR`, `DECR`, `INCRBY`, `DECRBY`, `LPUSH`, `RPUSH`, `HSET`. All others work, so a client can read and delete its way out. The check happens before the command runs, so one command may carry the total past the limit, by no more than its own size. Redis behaves this way too.

### Example sessions

A complete session against a freshly started server, as `redis-cli` or a client library would send it. `\r\n` marks the two bytes CR LF.

```text
(connect)
C: *3\r\n$3\r\nSET\r\n$4\r\nname\r\n$5\r\nhoard\r\n
S: +OK\r\n
C: *2\r\n$3\r\nGET\r\n$4\r\nname\r\n
S: $5\r\nhoard\r\n
C: *4\r\n$5\r\nRPUSH\r\n$1\r\nq\r\n$1\r\na\r\n$0\r\n\r\n
S: :2\r\n
C: *4\r\n$6\r\nLRANGE\r\n$1\r\nq\r\n$1\r\n0\r\n$2\r\n-1\r\n
S: *2\r\n$1\r\na\r\n$0\r\n\r\n
C: *2\r\n$4\r\nINCR\r\n$1\r\nq\r\n
S: -WRONGTYPE Operation against a key holding the wrong kind of value\r\n
C: *1\r\n$4\r\nQUIT\r\n
S: +OK\r\n
(the server closes)
```

A value holding CR, LF and NUL, byte by byte. The request is `SET k` with the 5 bytes `a CR LF NUL b`:

```text
2a 33 0d 0a                *3 CRLF        array of 3
24 33 0d 0a 53 45 54 0d 0a $3 CRLF SET CRLF
24 31 0d 0a 6b 0d 0a       $1 CRLF k CRLF
24 35 0d 0a                $5 CRLF        the value is 5 bytes
61 0d 0a 00 62             a CR LF NUL b  data, not line endings
0d 0a                      CRLF           ends the bulk string
```

```text
2b 4f 4b 0d 0a             +OK CRLF       reply: simple string
```

Then `GET k`:

```text
2a 32 0d 0a 24 33 0d 0a 47 45 54 0d 0a 24 31 0d 0a 6b 0d 0a
24 35 0d 0a 61 0d 0a 00 62 0d 0a    reply: bulk string of 5 bytes
```

### Error and edge-case examples

**Split delivery.** These four pieces, sent with pauses between them, are one request, answered once:

```text
C: *2\r\n$4\r
C: \nEC
C: HO\r\n$5\r\nhe
C: llo\r\n
S: $5\r\nhello\r\n
```

**Pipelining.** One write holding three requests gets three replies in order. The two forms may be mixed:

```text
C: SET a 1\r\n*2\r\n$3\r\nGET\r\n$1\r\na\r\nPING\r\n
S: +OK\r\n$1\r\n1\r\n+PONG\r\n
```

**Ignored requests.** None of these gets a reply; the `PING` does:

```text
C: \r\n*0\r\n*-1\r\nPING\r\n
S: +PONG\r\n
```

**Too long**, with `--max-bulk-size 64`. The server does not wait for the data:

```text
C: *2\r\n$4\r\nECHO\r\n$65\r\n
S: -ERR Protocol error: invalid bulk length\r\n
(the server closes)
```

## Persistence

With `--aof <FILE>`, every change is appended to the file, and the file is replayed at start. Without it, nothing is written to disk.

### The log

The file is a sequence of **array requests**, exactly as on the wire, with nothing between them. A change is written to the file **before its reply is sent**. The records are in the order the changes happened.

Only commands that **changed something** are logged: no reads, no refused commands, no `SET NX` that did not store, no `DEL` or `PERSIST` that replied `:0`. The record is the command **as received, with the name in upper case**, except:

| Command | Record |
|---|---|
| `SET` with any options | `SET key value`, or `SET key value PXAT ms` if the key now has an expiry |
| `EXPIRE`, `PEXPIRE`, `EXPIREAT`, `PEXPIREAT` | `PEXPIREAT key ms` |
| any of the above whose moment is already past | `DEL key` if the key existed, else nothing |
| `hoard` removes a key because it expired | `DEL key` |

Times are logged as **moments**, never as "in 100 seconds": replayed an hour later, that would mean something else. A key's `DEL` for having expired is logged before any later change to that key.

For example, `SET n 1`, `INCR n`, `GET n` on an empty log leave exactly:

```text
*3\r\n$3\r\nSET\r\n$1\r\nn\r\n$1\r\n1\r\n*2\r\n$4\r\nINCR\r\n$1\r\nn\r\n
```

### Forcing to disk

Writing to a file only hands the bytes to the operating system. `fsync` forces them to the disk.

| `--fsync` | `fsync` happens | A power cut can lose |
|---|---|---|
| `always` | before the reply to a change | nothing acknowledged |
| `everysec` | in the background, at least once a second while there is something new | about a second of changes |
| `no` | when the system decides | whatever was not yet written out |

In all three, the record is **written** before the reply, so a crash of `hoard` alone loses nothing acknowledged. If the log cannot be written or forced, `hoard` logs the error and exits with status 1 *(our choice)*: it must not acknowledge what it cannot keep.

### Loading

At start, before listening, `hoard` reads the file if it exists, and creates it if it does not.

- Each record is executed in order, with no replies.
- **Nothing expires while loading.** The log already says, by `DEL`, when a key was removed. Keys whose moment has passed are removed after the last record.
- The memory limit and the request limits do not apply. They are for clients. An announced length must still never make `hoard` allocate more than the file holds.
- A file that **ends in the middle of a record** was cut short by a crash. `hoard` logs a warning, cuts the file back to the end of the last whole record, and starts. This has a limit you should know: a length damaged in the *middle* of the file, so that it points past the end, looks exactly the same, and everything after it is cut away. A format with checksums could tell the two apart.
- Anything else that is wrong (bytes that are not an array request, an unknown command, a command that fails) means the file is damaged. `hoard` does **not** start: it reports the byte offset of the bad record, leaves the file unchanged, and exits with status 1.

### Rewriting the log

The log grows for ever: a counter increased a million times is a million records for one number. `BGREWRITEAOF` replaces the log with the shortest one that gives the same data:

| Key | Records |
|---|---|
| a string | `SET key value`, with `PXAT ms` if it expires |
| a list | `RPUSH key element ...`, then `PEXPIREAT key ms` if it expires |
| a hash | `HSET key field value ...`, then `PEXPIREAT key ms` if it expires |

A long list or hash may be split into several `RPUSH` or `HSET` records. Keys may be in any order.

The new log is written to a temporary file named `<FILE>.tmp`, forced to disk, and then **renamed** over the old one, so that at every instant the name refers to a complete log. No change made before, during or after the rewrite may be lost.

The reply is `+Background append only file rewriting started`. Despite its name, the command may do the whole rewrite before replying *(our choice)*. Without `--aof`, the reply is `-ERR the append only file is not enabled`.

## Behavior

- **R1.** `--help` and `--version` work and exit with status 0.
- **R2.** Once listening, `hoard` logs `listening on HOST:PORT` with the address it bound. A port it cannot bind is reported with the address, and the exit status is 1.
- **R3.** Inline requests work, including `PING`, `ECHO` and `QUIT`. Names are not case-sensitive, and unknown commands are answered as in [Command errors](#command-errors).
- **R4.** Array requests work, are binary safe, and empty requests are ignored. Wrong argument counts are reported.
- **R5.** Requests split over several reads, and several requests in one read, work. Half a request has no effect.
- **R6.** Malformed and oversized input is answered as in [Protocol errors](#protocol-errors).
- **R7.** `GET`, `SET`, `DEL` and `EXISTS` work.
- **R8.** `SET` with `NX`, `XX` and `GET` behaves as in [Strings](#strings).
- **R9.** `INCR`, `DECR`, `INCRBY` and `DECRBY` work, with the errors given.
- **R10.** `APPEND`, `STRLEN`, `MGET` and `MSET` work.
- **R11.** The expiry options of `SET` work.
- **R12.** `EXPIRE`, `PEXPIRE`, `EXPIREAT`, `PEXPIREAT`, `TTL`, `PTTL` and `PERSIST` behave as in [Expiry](#expiry).
- **R13.** Expired keys are removed without being asked for.
- **R14.** `TYPE`, `KEYS`, `DBSIZE` and `FLUSHALL` work.
- **R15.** List commands behave as in [Lists](#lists).
- **R16.** Hash commands behave as in [Hashes](#hashes).
- **R17.** Using a command on a key of another type is a `WRONGTYPE` error and changes nothing.
- **R18.** The [memory limit](#memory-limit) is enforced.
- **R19.** Timeouts and the connection limit follow [Timing](#timing).
- **R20.** Changes are recorded as in [The log](#the-log).
- **R21.** The log is replayed as in [Loading](#loading).
- **R22.** A log cut short is repaired; a damaged log stops the start. All three `--fsync` policies are accepted.
- **R23.** `BGREWRITEAOF` behaves as in [Rewriting the log](#rewriting-the-log).
- **R24.** Settings follow the precedence and validation in [Configuration](#configuration).
- **R25.** On Ctrl-C (SIGINT) or SIGTERM `hoard` stops accepting, closes idle connections at once, finishes requests already started, forces the log to disk and exits with status 0.
- **R26.** Connections are served at the same time, and each command is atomic.
- **R27.** `HELLO` behaves as in [Connection](#connection).

## Limits and timeouts

| Limit | Value |
|---|---|
| Inline or header line, with its ending | 65536 bytes |
| Elements in a request | 1048576 |
| One argument, and a string after `APPEND` | `max_bulk_size`, default 1 MiB |
| One request | `max_request_size`, default 16 MiB |
| Data set | `max_memory`, default 256 MiB |
| Client connections | `max_connections`, default 1024 |
| Unfinished request, stalled write | `timeout`, default 10 s |
| Idle connection | `idle_timeout`, default 300 s |

## Errors and exit codes

| Status | Meaning | Examples |
|---|---|---|
| 0 | Success | stopped on Ctrl-C |
| 1 | The system refused, or the data cannot be trusted | cannot bind, cannot open or write the log, damaged log |
| 2 | Something is wrong with what you gave the program | unknown flag, value out of range, bad configuration |

Error messages go to standard error, say what was being attempted, and never include a Rust panic.

## Acceptance criteria

- `cargo run -p draugr-harness -- 37 --bin <path to hoard>` passes every stage.
- `redis-cli -p 6379` can run the commands on this page.
- Unit tests cover request parsing, pattern matching, expiry arithmetic and log replay, without sockets or sleeping.
- Integration tests run the server on a port chosen by the system.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
- No `unwrap`, `expect` or panic is reachable from input or I/O.
