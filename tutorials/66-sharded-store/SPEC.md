# 66. Sharded transactional store: specification

## Scope

You build `tessera`, a key-value store whose keys are spread over several **shards** (separate server processes, each holding part of the data). A **router** stands in front of them. It decides which shard holds each key, and it runs transactions that touch several shards so that either every change happens or none does.

There is no RFC: `tessera` speaks its own two protocols, both defined entirely on this page. The ideas have well-known sources, for further reading: consistent hashing comes from [Karger et al., 1997](https://doi.org/10.1145/258533.258660); two-phase commit is treated at length in chapter 7 of [Bernstein, Hadzilacos and Goodman](https://www.microsoft.com/en-us/research/people/philbe/book/), free to download; the variant used here, **presumed abort**, comes from [Mohan, Lindsay and Obermarck, 1986](https://doi.org/10.1145/7239.7266).

**Implemented:**

| Area | What |
|---|---|
| Placement | consistent hashing with virtual nodes, identical in every implementation |
| Data | `GET`, `SET`, `DEL`, `ADD` on text keys and values |
| Transactions | `BEGIN`, `COMMIT`, `ABORT` across any number of shards |
| Isolation | two-phase locking that never waits: a conflict aborts at once |
| Atomicity | two-phase commit with presumed abort |
| Crashes | shards and router survive being killed, and finish what they started |
| Growth | adding a shard while the store runs, moving only the keys that must move |

**Left out:**

- **Replication.** Each shard is one process. If it is down, its keys are unavailable. Real systems make every shard a replicated group, as in [tutorial 65](https://github.com/1funct0ry/draugr/blob/main/ROADMAP.md).
- **A replicated router.** While the router is down, a prepared transaction stays blocked.
- Automatic membership and failure detection (the shard list is given to the router), removing or renaming a shard, range queries, expiry, authentication and encryption.
- Compacting the logs: they grow for as long as the store runs.

> Anyone who can connect to the router or to a shard can read and change everything. Keep `tessera` on `127.0.0.1`.

## Command line

```text
tessera shard  --name <NAME> --data <DIR> [--host <HOST>] [--port <PORT>] [--max-keys <N>]
               [--txn-timeout <SECS>] [--timeout <SECS>] [--max-connections <N>] [--config <FILE>]
tessera router --data <DIR> --shard <NAME=HOST:PORT>... [--host <HOST>] [--port <PORT>]
               [--vnodes <N>] [--retry-ms <MS>] [--timeout <SECS>] [--idle-timeout <SECS>]
               [--max-ops <N>] [--max-connections <N>] [--config <FILE>]
tessera client [--host <HOST>] [--port <PORT>] [--timeout <SECS>] [--config <FILE>]
tessera ring   --node <NAME>... [--vnodes <N>] <KEY>...
tessera --help | --version
```

| Flag | Used by | Environment variable | Default | Allowed |
|---|---|---|---|---|
| `--host` | `shard`, `router`, `client` | `TESSERA_HOST` | `127.0.0.1` | IP address or host name |
| `--port` | `router`, `client` | `TESSERA_PORT` | `7900` | 0 to 65535; `client` needs 1 or more |
| `--port` | `shard` | `TESSERA_PORT` | `7901` | 0 to 65535 |
| `--data` | `shard`, `router` | `TESSERA_DATA` | none, required | a directory, created if missing |
| `--name` | `shard` | `TESSERA_NAME` | none, required | a [shard name](#tokens) |
| `--shard` | `router`, repeated | none | none | `name=host:port` |
| `--vnodes` | `router`, `ring` | `TESSERA_VNODES` | `64` | 1 to 1024 |
| `--retry-ms` | `router` | `TESSERA_RETRY_MS` | `500` | 10 to 60000 |
| `--timeout` | `shard`, `router`, `client` | `TESSERA_TIMEOUT` | `5` | seconds, 1 to 3600 |
| `--txn-timeout` | `shard` | `TESSERA_TXN_TIMEOUT` | `30` | seconds, 1 to 3600 |
| `--idle-timeout` | `router` | `TESSERA_IDLE_TIMEOUT` | `20` | seconds, 1 to 3600 |
| `--max-keys` | `shard` | `TESSERA_MAX_KEYS` | `100000` | 1 to 10000000 |
| `--max-ops` | `router` | `TESSERA_MAX_OPS` | `64` | 1 to 10000 |
| `--max-connections` | `shard`, `router` | `TESSERA_MAX_CONNECTIONS` | `256` | 1 to 4096 |
| `--config` | `shard`, `router`, `client` | `TESSERA_CONFIG` | none | a path |

`--port 0` lets the system choose; the log line then shows the port chosen.

`tessera ring` needs no server. For each key, in the order given, it prints one line, `<key> <shard name>`, on standard output: the [placement](#placement) over the named nodes.

`tessera client` reads lines from standard input. It sends each to the router, waits for the one reply line, and prints it on standard output without the `CR`, ending in `\n`. It exits 0 when standard input ends, whatever the replies said.

## Configuration

`--config` (or `TESSERA_CONFIG`) names a TOML file. No file is read unless one is named. A named file that cannot be read is an error.

```toml
# tessera.toml
[router]
host = "127.0.0.1"
port = 7900
data = "data/router"
vnodes = 64
retry_ms = 500
timeout = 5
idle_timeout = 20
max_ops = 64
max_connections = 256

[[router.shards]]
name = "s1"
addr = "127.0.0.1:7901"

[[router.shards]]
name = "s2"
addr = "127.0.0.1:7902"

[shard]
name = "s1"
host = "127.0.0.1"
port = 7901
data = "data/s1"
max_keys = 100000
txn_timeout = 30
timeout = 5
max_connections = 256

[client]
host = "127.0.0.1"
port = 7900
timeout = 5
```

`router` uses `[router]`, `shard` uses `[shard]`, `client` uses `[client]`. Every table and key is optional. An unknown table or key, a value of the wrong type, or a value outside the allowed range is an error.

For each setting, the first of these that is present wins: **flag, environment variable, configuration file, default**. If any `--shard` flag is given, the flags replace the whole `[[router.shards]]` list.

## Protocol

### Overview

```text
                                  TCP            +----------+
                             +------------------>| shard s1 |  :7901
+--------+   TCP   +--------+|                   +----------+
| client |-------->| router |+  shard protocol   +----------+
+--------+ client  +--------++------------------>| shard s2 |  :7902
          protocol      :7900                    +----------+
```

There are two protocols, both **lines of text over TCP**:

- The **client protocol**, between a client and the router. Default port 7900.
- The **shard protocol**, between the router and each shard. Default port 7901.

In both, the side that connects speaks first. Each request is one line and gets exactly **one reply line**, in order. A client may send several requests without waiting (**pipelining**); the replies come back in the order of the requests. Shards never connect to anything: the router always calls them.

A client connection ends with `QUIT` or by closing it. How long the router keeps its connections to shards is set by [shard connections](#shard-connections).

### Framing

A line ends with **`CRLF`** (bytes `0d 0a`). A receiver also accepts a bare `LF` and removes one `CR` before it, if present. Every line `tessera` sends ends in `CRLF`.

A request line may be at most **2048 bytes**, ending included. A longer one gets `ERR LINE`, and the connection is closed. Reply lines may be up to **16384 bytes**; a longer one is a broken peer.

A line may arrive in pieces, and one read may hold several lines.

### Tokens

A line is tokens separated by **exactly one space**. The first token is the command, in upper case.

| Token | Rule |
|---|---|
| `key` | 1 to 128 bytes, each from `0x21` to `0x7e` (printable ASCII, no space) |
| `value` | 1 to 1024 bytes, same bytes |
| `name` (shard name) | 1 to 32 of `a`-`z`, `0`-`9`, `-` |
| `delta` | a decimal integer that fits in `i64`, optionally starting with `-` |
| `txid` | `<epoch>-<number>`, two decimal numbers, such as `1-42` |
| `address` | `host:port` |

An unknown command, a missing or extra token, a doubled space, or a token that breaks its rule gets `ERR SYNTAX`.

### Error replies

An error reply is `ERR <CODE> <text>`. The code is fixed; the text is free, for people.

| Code | Meaning |
|---|---|
| `SYNTAX` | the line is not a valid request |
| `LINE` | the line is too long (the connection closes) |
| `STATE` | the command is not allowed now |
| `NOTINT` | `ADD` on a value that is not an integer, or the sum does not fit in `i64` |
| `FULL` | the shard already holds `--max-keys` keys |
| `CONFLICT` | another transaction holds a lock on the key |
| `UNAVAILABLE` | a shard cannot be reached, is the wrong shard, or did not answer in time |
| `LIMIT` | too many connections (the connection closes) or too many data commands in one transaction |
| `BUSY` | a shard is being added, or cannot be added right now |
| `ABORTED` | the transaction already failed; only `COMMIT` and `ABORT` are useful |
| `EXISTS` | a shard of that name is already there, or there are already 16 |
| `NOTEMPTY` | the shard to be added already holds keys |

A shard sends `SYNTAX`, `LINE`, `STATE`, `NOTINT`, `FULL`, `CONFLICT` and `LIMIT`. The router passes a shard's error code on to the client.

### Client protocol

| Request | Replies | Meaning |
|---|---|---|
| `PING` | `PONG` | is the router there |
| `GET <key>` | `VALUE <value>`, `NIL` | read a key |
| `SET <key> <value>` | `OK` | store a value |
| `DEL <key>` | `OK`, `NIL` | remove a key; `NIL` if it was not there |
| `ADD <key> <delta>` | `VALUE <new value>` | add to an integer; a missing key counts as 0 |
| `WHERE <key>` | `SHARD <name>` | which shard holds this key |
| `SHARDS` | `SHARDS <name>...` | all shards, sorted by name |
| `BEGIN` | `OK` | start a transaction |
| `COMMIT` | `OK`, `ABORTED <reason>` | make its changes permanent |
| `ABORT` | `OK` | discard its changes |
| `ADDSHARD <name> <address>` | `OK <moved>` | [add a shard](#adding-a-shard) |
| `QUIT` | `BYE` | the router closes the connection |

```text
C: SET alice 100\r\n
S: OK\r\n
C: ADD alice -30\r\n
S: VALUE 70\r\n
C: GET alice\r\n
S: VALUE 70\r\n
C: GET nobody\r\n
S: NIL\r\n
C: DEL nobody\r\n
S: NIL\r\n
C: WHERE alice\r\n
S: SHARD s1\r\n
C: SHARDS\r\n
S: SHARDS s1 s2\r\n
```

Without `BEGIN`, each data command (`GET`, `SET`, `DEL`, `ADD`) is a transaction of its own.

### Client states

| State | `GET` `SET` `DEL` `ADD` | `BEGIN` | `COMMIT` | `ABORT` | `ADDSHARD` |
|---|---|---|---|---|---|
| **idle** | run and commit at once | → **open** | `ERR STATE` | `ERR STATE` | run |
| **open** | run inside the transaction | `ERR STATE` | commit, → **idle** | discard, → **idle** | `ERR STATE` |
| **failed** | `ERR ABORTED` | `ERR ABORTED` | `ABORTED <reason>`, → **idle** | `OK`, → **idle** | `ERR ABORTED` |

`PING`, `WHERE`, `SHARDS` and `QUIT` work in every state and change nothing. `ERR SYNTAX` and `ERR STATE` change nothing either.

An **open** transaction becomes **failed** when a data command in it gets any other error. The router aborts it on every shard at once, so its locks are free. This matters for pipelining: without the failed state, the commands after the one that failed would run on their own, outside any transaction.

```text
C: BEGIN\r\n
S: OK\r\n
C: SET name ada\r\n
S: OK\r\n
C: ADD name 1\r\n
S: ERR NOTINT value is not an integer\r\n
C: SET other 1\r\n
S: ERR ABORTED transaction failed\r\n
C: COMMIT\r\n
S: ABORTED transaction failed\r\n
C: GET name\r\n
S: NIL\r\n
```

### Placement

Every implementation must put the same key on the same shard.

**The hash.** `h(text)` is the first 8 bytes of the SHA-256 digest of `text`, read as a big-endian unsigned 64-bit integer. For example, `h("alice")` is `0x2bd806c97f0e00af` and `h("s1#0")` is `0x7f63bd8ca5d25b56`.

**The ring.** Picture the 64-bit numbers on a circle. Each shard gets `vnodes` **points** on it (virtual nodes): `h("<name>#<i>")` for `i` from 0 to `vnodes - 1`, with `i` written in decimal.

**Ownership.** A key belongs to the shard of the first point **greater than or equal to** `h(key)`. If there is none, it belongs to the shard of the smallest point (the circle wraps round). If two shards have the same point, the name that sorts first wins.

With 64 virtual nodes:

| Key | on `s1 s2` | on `s1 s2 s3` |
|---|---|---|
| `alice` | `s1` | `s1` |
| `judy` | `s2` | `s2` |
| `frank` | `s2` | `s3` |
| `ivan` | `s1` | `s3` |

Adding `s3` moves some keys **to `s3`** and no key between `s1` and `s2`. That is the point of consistent hashing.

### The ring over time

The router records the shard names, their addresses and `vnodes` in its data directory the first time it starts, when at least one and at most 16 shards must be given, with different names. After that, **the record decides**:

- Shards given by `--shard` or the file only update the address of a recorded name. A name that is not recorded is ignored, with a warning. New shards join only through `ADDSHARD`.
- A recorded shard that is not given keeps its recorded address.
- `--vnodes` that differs from the recorded number is a usage error (exit status 2): it would move keys that nothing would copy.

### Shard protocol

| Request | Replies | Meaning |
|---|---|---|
| `HELLO` | `SHARD <name>` | who are you |
| `TGET <txid> <key>` | `VALUE <value>`, `NIL` | read, taking a shared lock |
| `TSET <txid> <key> <value>` | `OK` | write, taking an exclusive lock |
| `TDEL <txid> <key>` | `OK`, `NIL` | delete, taking an exclusive lock |
| `TADD <txid> <key> <delta>` | `VALUE <new value>` | add, taking an exclusive lock |
| `PREPARE <txid>` | `YES`, `NO <reason>` | phase 1: can you commit |
| `COMMIT <txid>` | `DONE` | phase 2: do it |
| `ABORT <txid>` | `DONE` | discard it |
| `PENDING` | `PENDING [<txid>...]` | prepared transactions with no decision yet, oldest first |
| `SCAN [<after>]` | `KEYS [<key>...]` | up to 100 committed keys that sort after `after`, in byte order |
| `QUIT` | `BYE` | the shard closes the connection |

"Oldest first" means by epoch, then by number, both compared as numbers. `SCAN` without `after` starts at the first key; an empty `KEYS` means there are no more.

#### Transactions on a shard

A transaction on a shard is in one of two states. It is **active** from its first `T` command: its writes are kept aside, invisible to others, but visible to its own later commands. It is **prepared** after `YES`: it is on disk, and only the router's decision ends it.

| Request | no such transaction | active | prepared |
|---|---|---|---|
| `T...` | starts it, **active** | runs | `ERR STATE` |
| `PREPARE` | `NO unknown` | `YES`, → **prepared** | `YES` |
| `COMMIT` | `DONE` | `ERR STATE` | apply, `DONE` |
| `ABORT` | `DONE` | discard, `DONE` | discard, `DONE` |

An active transaction **belongs to the connection** that started it. `T` commands and `PREPARE` for it from another connection get `ERR STATE`. When that connection closes, the shard discards it. A prepared transaction belongs to nobody: any connection may `COMMIT` or `ABORT` it.

`COMMIT` of an unknown transaction answers `DONE`, because the router sends `COMMIT` only after `YES`, and a prepared transaction survives crashes: if it is gone, it has already been applied.

#### Locks

Each key can be locked **shared** by any number of transactions, or **exclusive** by one. A transaction that holds the only shared lock may upgrade it to exclusive. A request that cannot have its lock at once gets `ERR CONFLICT`; **nothing ever waits**, so there are no deadlocks. A lock is held until the transaction commits, aborts or is discarded.

`ERR CONFLICT` leaves the transaction active with the locks it had. So does `ERR NOTINT` (the lock it took on that key stays) and `ERR FULL`. `FULL` is sent when `TSET` or `TADD` would create a key while committed keys plus keys being created by unfinished transactions already number `max_keys`.

```text
(connection A)                      (connection B)
C: TSET 1-1 alice 100\r\n
S: OK\r\n
                                    C: TGET 1-2 alice\r\n
                                    S: ERR CONFLICT key is locked\r\n
C: PREPARE 1-1\r\n
S: YES\r\n
C: COMMIT 1-1\r\n
S: DONE\r\n
                                    C: TGET 1-2 alice\r\n
                                    S: VALUE 100\r\n
```

#### What a shard must remember

Before a shard sends `YES`, the transaction's writes must be **on disk** (written and synced, `File::sync_data`). Before it sends `DONE` for a commit or an abort of a prepared transaction, so must the decision. After a crash and restart:

- every committed write is there,
- every prepared transaction is prepared again, **with its write locks**,
- every transaction that was only active is gone.

A crash can leave the last record half written. A shard ignores such an unfinished tail and starts; it was never acknowledged.

The file format is your own choice. Keep everything inside `--data`.

### Two-phase commit

`COMMIT` of an open transaction runs these steps. Its **participants** are the shards the transaction has sent `T` commands to; with none, the reply is `OK` at once.

1. **Prepare.** The router sends `PREPARE` to every participant **without waiting for one before sending to the next**, and collects the answers, each within `--timeout`.
2. **If any answer is not `YES`** (a `NO`, an error, a lost connection, a timeout), the router sends `ABORT` on every connection that still works, one that answered `NO` included, and replies `ABORTED <reason>`. A connection that broke or timed out is closed, and that shard is [resolved](#recovery-presumed-abort) later: it may have prepared. Nothing needs to be written: see presumed abort, below.
3. **Decide.** If all said `YES`, the router writes "commit this txid" to its own log and **syncs it**. This write is the moment the transaction commits.
4. **Commit.** Only then does it send `COMMIT` to every participant, again without waiting for one before the next. It replies `OK` when each has answered `DONE` or failed. A participant that failed is [resolved](#recovery-presumed-abort) until it answers; the client's `OK` stands, because the decision is made.

Every transaction, with one participant or several, reading or writing, goes this way, with one exception: **a single `GET` outside a transaction** sends `TGET` and then `ABORT`, since there is nothing to keep.

Here is a transfer between two shards. The left column is what the client sends, the others what each shard receives.

```text
client -> router          router -> s1               router -> s2
BEGIN               OK
ADD alice -30             HELLO        -> SHARD s1
                          TADD 1-3 alice -30
                    VALUE 70           -> VALUE 70
ADD judy 30                                          HELLO       -> SHARD s2
                                                     TADD 1-3 judy 30
                    VALUE 130                                    -> VALUE 130
COMMIT                    PREPARE 1-3  -> YES        PREPARE 1-3 -> YES
                    (router syncs "commit 1-3")
                          COMMIT 1-3   -> DONE       COMMIT 1-3  -> DONE
                    OK    (both connections close)
```

#### Transaction ids

The **epoch** counts the starts of the router with this data directory: 1 the first time. It is on disk before the router sends any txid of that epoch. The number after the dash counts from 1 in each epoch. A txid is given to a transaction when its **first data command** runs, so `BEGIN` alone, or a command that fails before reaching a shard, need not use one, and no txid is ever used twice.

#### Shard connections

For each transaction, the router opens **one new connection to each participant**, at the first command for that shard. It first sends `HELLO` and requires `SHARD` with the expected name; anything else is `ERR UNAVAILABLE`. It keeps the connection until the `ABORT` or `COMMIT` of this transaction has been answered, then closes it.

#### Recovery: presumed abort

The router's log holds only **commit** decisions. A transaction that is not in it, and is not being decided at this moment, was never committed, so it is aborted.

The router **resolves** a shard like this: connect, `HELLO`, `PENDING`; for each txid listed, send `COMMIT` if the log says commit, leave it alone if this router is still deciding it, and otherwise send `ABORT`; close.

It does this for **every shard when it starts**, for a shard where a `COMMIT` or `ABORT` could not be delivered, and for every shard again **every 30 seconds**. The last catches a `PREPARE` that a slow shard carried out after the router had given up and already looked. If it cannot finish, it tries again every `--retry-ms`, for as long as it takes. It listens for clients without waiting for this: keys still locked by an undecided transaction answer `ERR CONFLICT`.

```text
(the router was killed after step 3 and started again)
C: HELLO\r\n                 (router -> s2)
S: SHARD s2\r\n
C: PENDING\r\n
S: PENDING 1-3\r\n
C: COMMIT 1-3\r\n
S: DONE\r\n
```

A shard with a prepared transaction and no router can do nothing but wait: it may not commit (another shard might have said `NO`) and may not abort (the router might have decided to commit). This is the **blocking** weakness of two-phase commit.

### Adding a shard

`ADDSHARD <name> <address>` adds an empty shard and moves to it the keys it now owns. The replies, in the order checked:

1. `ERR EXISTS` if the name is in the ring, or the ring has 16 shards.
2. `ERR BUSY` if a shard is already being added. Otherwise the router **stops starting transactions** (see below) and waits for those that have already reached a shard to finish, for at most `--timeout`. They carry on as usual. If some are still open after that, `ERR BUSY`, and the router takes new ones again. Without this draining, a store in steady use could never grow.
3. `ERR UNAVAILABLE` if the new shard cannot be reached or gives the wrong name. `ERR NOTEMPTY` if it holds any key. The router checks on one connection: `HELLO`, `SCAN`.
4. `ERR UNAVAILABLE` if a current shard cannot be reached; `ERR BUSY` if one has a pending transaction. It checks on one connection each: `HELLO`, `PENDING`.

Then the router **writes to its log that it is adding the shard** (synced), and moves the keys:

- the current shards in name order, each read with `SCAN` pages on one connection;
- for each key, in order, that the **new** ring gives to the new shard: one transaction with the next txid, on its own two connections. `TGET` on the old shard; if `NIL`, abort and go on. Otherwise `TSET` on the new shard, `TDEL` on the old, then two-phase commit.

When all are moved, and every `COMMIT` has been delivered, the router records the new ring, uses it, and replies `OK <moved>`, the number of keys this run moved.

From step 2 until the addition ends, `GET`, `SET`, `DEL`, `ADD` and `ADDSHARD` get `ERR BUSY`, except data commands of a transaction that had already reached a shard when step 2 began. `BEGIN` still answers `OK`: the refusal comes at the first data command, which [fails the transaction](#client-states). Had `BEGIN` been refused, the commands pipelined behind it would have run one by one, outside any transaction. `PING`, `WHERE` and `SHARDS` answer with the old ring.

Once the record in the log says a shard is being added, **it must be finished**. If a step fails, the router replies `ERR UNAVAILABLE`, stays busy, and tries again every `--retry-ms`. Each new attempt, after a failure or a restart, first resolves all shards, the new one included, and only then carries on moving (it does not repeat the checks of steps 1 to 4). Each key is moved by one atomic transaction, so at any instant it is on exactly one of the two shards.

```text
C: ADDSHARD s3 127.0.0.1:7903\r\n
S: OK 2\r\n
C: SHARDS\r\n
S: SHARDS s1 s2 s3\r\n
C: ADDSHARD s3 127.0.0.1:7903\r\n
S: ERR EXISTS s3 is already in the ring\r\n
```

### Timing

| What | Limit | When it passes |
|---|---|---|
| Router connecting to a shard, and waiting for each reply | `--timeout` | `ERR UNAVAILABLE`, or `ABORTED` during prepare |
| A request line that has started arriving, and each write | `--timeout` | close |
| Client silent on the router | `--idle-timeout` | abort its transaction, close |
| Connection with an active transaction silent on a shard | `--txn-timeout` | discard its active transactions, close |
| Any other connection silent on a shard | `--txn-timeout` | close |
| Retry of resolving or moving | `--retry-ms` | try again |

A prepared transaction has **no timeout**.

`--txn-timeout` is longer than `--idle-timeout` by default, so that the router gives up first.

### Ordering and disconnects

A client that disconnects with an **open** transaction: the router sends `ABORT` on each of its shard connections. A client that disconnects after `COMMIT` was sent: the commit carries on to the end. A command from one client never waits for a slow command of another.

### More edge cases

| Input | Result |
|---|---|
| `get alice` | `ERR SYNTAX` (commands are upper case) |
| `GET  alice` (two spaces) | `ERR SYNTAX` |
| an empty line | `ERR SYNTAX` |
| `PI` then, later, `NG\r\n` | one `PONG` |
| `PING\r\nPING\r\n` in one write | two `PONG` |
| a line of 3000 bytes | `ERR LINE ...`, then the connection closes |
| `PREPARE 9-9` to a shard | `NO unknown` |
| `COMMIT 9-9` to a shard | `DONE` |
| a connection over `--max-connections` | `ERR LIMIT ...`, then closed |

## Behavior

- **R1.** `--help` lists the commands `shard`, `router`, `client` and `ring`; `--version` names `tessera`.
- **R2.** `ring` prints the [placement](#placement) of each key.
- **R3.** Settings follow the precedence above. A bad value, file, shard list or missing required setting is a usage error.
- **R4.** `shard` logs `shard <name> listening on <host>:<port>`, and `router` logs `router listening on <host>:<port>`, to standard error. Neither writes to standard output.
- **R5.** Both servers follow the [framing](#framing) and [token](#tokens) rules.
- **R6.** A shard keeps a transaction's writes apart until commit, and lets the transaction read them.
- **R7.** A shard locks keys as described and never waits.
- **R8.** A shard answers `PREPARE`, `COMMIT`, `ABORT` and `PENDING` according to the [state table](#transactions-on-a-shard).
- **R9.** A shard discards an active transaction when its connection closes or times out.
- **R10.** A shard that is killed and restarted has what [it must remember](#what-a-shard-must-remember).
- **R11.** The router sends each command to the key's shard and checks its name.
- **R12.** `client` sends standard input lines and prints the replies.
- **R13.** Transactions follow the [client states](#client-states).
- **R14.** `COMMIT` runs [two-phase commit](#two-phase-commit); any failure to prepare aborts everywhere.
- **R15.** The router logs the decision before sending `COMMIT`, and delivers it even if it must retry.
- **R16.** A restarted router resolves every shard by presumed abort and never reuses a txid.
- **R17.** A client's disconnection aborts an open transaction and does not stop a commit.
- **R18.** `ADDSHARD` works as [described](#adding-a-shard).
- **R19.** An interrupted addition is finished after a restart.
- **R20.** The limits below are enforced.
- **R21.** Ctrl-C stops either server with exit status 0, after finishing commits already decided (waiting at most `--timeout`).

Log lines go to standard error. `RUST_LOG` controls logging; without it the level is `info` for servers and `warn` for `client`.

## Limits and timeouts

| Limit | Value |
|---|---|
| Request line | 2048 bytes |
| Reply line | 16384 bytes |
| Key, value | 128, 1024 bytes |
| Data commands in one transaction (`BEGIN` to `COMMIT`) | `--max-ops`; the next one gets `ERR LIMIT` and fails the transaction |
| Connections at once, per server | `--max-connections` |
| Shards in a ring | 16 |
| Keys per shard | `--max-keys` |

## Errors and exit codes

| Code | When |
|---|---|
| 0 | success; a server stopped by Ctrl-C |
| 1 | a runtime failure: port in use, data directory unusable or log damaged before its last record, `client` cannot connect or loses the connection |
| 2 | wrong usage or configuration |

## Acceptance criteria

1. `tessera ring --node s1 --node s2 alice judy` prints `alice s1` and `judy s2`.
2. With a router and two shards, the transfer above changes both accounts, or neither.
3. Killing a shard after it answered `YES` and restarting it leaves the transaction prepared and its keys locked.
4. Killing the router after it decided to commit and restarting it commits on every participant.
5. Killing the router before it decided and restarting it aborts on every participant.
6. `ADDSHARD` moves only keys that the new shard owns, and every key keeps its value.
7. Ten clients making transfers between accounts at once, retrying on conflicts, leave the total unchanged.
