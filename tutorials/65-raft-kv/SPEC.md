# 65. Replicated key-value store: specification

## Scope

You build one program, `conclave`: a key-value server that runs as a small **cluster**, keeps the same data on every member with the **Raft** consensus algorithm, and keeps working while a minority of members are down or cut off. The same program is the client.

The algorithm is the one in Diego Ongaro and John Ousterhout, [*In Search of an Understandable Consensus Algorithm (Extended Version)*](https://raft.github.io/raft.pdf), "the paper" below. Section numbers such as §5.4 refer to it. The paper fixes the algorithm but no wire format, so this page defines one, **CONCLAVE/1**, and settles the choices the paper leaves open (when exactly to send, what a rejection says, how reads are confirmed). Where this page is stricter than the paper, follow this page: the stage tests play your peers and expect these exact messages.

**Implemented:** leader election (§5.2), log replication and repair (§5.3), the election restriction and commit rule (§5.4), durable state (Figure 2), redirection, exactly-once writes and linearizable reads (§8), and switches for injecting network partitions.

**Left out:** cluster membership changes (§6), log compaction and snapshots (§7), pre-vote and leadership transfer (described in Ongaro's dissertation), authentication and encryption. The log grows until it reaches a fixed limit. Anyone who can connect can read, write, vote and cut links, so keep the cluster on `127.0.0.1`.

## Command line

```text
conclave serve  --id <ID> --data <DIR> [--peers <ID=HOST:PORT,...>] [--host <HOST>] [--port <PORT>]
                [--election-min <MS>] [--election-max <MS>] [--heartbeat <MS>]
                [--commit-timeout <MS>] [--max-log <N>] [--max-connections <N>]
                [--idle-timeout <SECS>] [--allow-faults] [--config <FILE>]

conclave get <KEY>
conclave set <KEY> <VALUE>
conclave del <KEY>
conclave incr <KEY>
conclave status
conclave block <ID>...
conclave unblock
conclave --help | --version
```

Every client command also takes `[--cluster <HOST:PORT,...>] [--timeout <SECS>] [--client-id <NAME>] [--config <FILE>]`.

| Flag | Used by | Environment variable | Default | Allowed |
|---|---|---|---|---|
| `--id` | `serve` | `CONCLAVE_ID` | none, required | 1 to 255 |
| `--data` | `serve` | `CONCLAVE_DATA` | none, required | a directory, created if missing |
| `--peers` | `serve` | `CONCLAVE_PEERS` | empty | 0 to 6 `ID=HOST:PORT` items; no ID twice, none equal to `--id` |
| `--host` | `serve` | `CONCLAVE_HOST` | `127.0.0.1` | IP address or host name |
| `--port` | `serve` | `CONCLAVE_PORT` | `7800` | 1 to 65535 |
| `--election-min` | `serve` | `CONCLAVE_ELECTION_MIN` | `300` | milliseconds, up to 600000; more than `heartbeat` |
| `--election-max` | `serve` | `CONCLAVE_ELECTION_MAX` | `600` | milliseconds, `election-min` to 600000 |
| `--heartbeat` | `serve` | `CONCLAVE_HEARTBEAT` | `100` | milliseconds, at least 10 |
| `--commit-timeout` | `serve` | `CONCLAVE_COMMIT_TIMEOUT` | `2000` | milliseconds, 10 to 600000 |
| `--max-log` | `serve` | `CONCLAVE_MAX_LOG` | `100000` | entries, 1 to 10000000 |
| `--max-connections` | `serve` | `CONCLAVE_MAX_CONNECTIONS` | `64` | 1 to 1024 |
| `--idle-timeout` | `serve` | `CONCLAVE_IDLE_TIMEOUT` | `300` | seconds, 1 to 86400 |
| `--allow-faults` | `serve` | `CONCLAVE_ALLOW_FAULTS` | off | flag; the variable is `true` or `false` |
| `--cluster` | client | `CONCLAVE_CLUSTER` | `127.0.0.1:7800` | 1 to 7 addresses |
| `--timeout` | client | `CONCLAVE_TIMEOUT` | `10` | seconds, 1 to 3600 |
| `--client-id` | client | `CONCLAVE_CLIENT_ID` | random | a `client` name, see [Message format](#message-format) |
| `--config` | all | `CONCLAVE_CONFIG` | none | path to a TOML file |

### Client output

Data goes to standard output, each line ending in `\n`. Logs and error messages go to standard error. `RUST_LOG` controls logging; without it, the level is `info` for `serve` and `warn` for the client commands.

| Command | Standard output on success |
|---|---|
| `get` | the value, then `\n` |
| `set`, `del`, `block`, `unblock` | nothing |
| `incr` | the new number |
| `status` | one line per `--cluster` address, in the order given |

## Configuration

`--config` (or `CONCLAVE_CONFIG`) names a TOML file. No file is read unless one is named, and a named file that cannot be read is an error.

```toml
# node1.toml
[server]
id = 1
data = "data/n1"
host = "127.0.0.1"
port = 7801
election_min = 300
election_max = 600
heartbeat = 100
commit_timeout = 2000
max_log = 100000
max_connections = 64
idle_timeout = 300
allow_faults = false

[server.peers]
2 = "127.0.0.1:7802"
3 = "127.0.0.1:7803"

[client]
cluster = ["127.0.0.1:7801", "127.0.0.1:7802", "127.0.0.1:7803"]
timeout = 10
```

`serve` uses `[server]`; the other commands use `[client]`. Both tables and every key are optional. An unknown table or key, a value of the wrong type, or a value outside the allowed range is an error.

For each setting, the first of these that is present wins: **flag, environment variable, configuration file, default**. Limits that involve two settings are checked on the final values.

## Protocol

### Overview

A **cluster** is 1 to 7 **nodes**, each with a number (its **ID**) and one TCP port. That one port serves both the other nodes (**peers**) and clients. CONCLAVE has no registered port; the default is 7800. The **majority** is more than half of the nodes, counting yourself: 2 of 3, 3 of 4, 3 of 5.

Whoever opens a connection **speaks first**. Messages are lines of text.

- A node that has a request for a peer opens a connection to that peer's address, if it has none, and keeps it for later requests. It only **sends requests** on it and reads the replies. The peer's requests arrive on a different connection, the one the peer opened.
- A node sends **one request at a time** to each peer and waits for the reply before the next.
- A client connects, sends a command, reads the reply, and may send more. Commands on one connection are handled **one after another**, in order.

A node learns who sent a peer request from the ID inside it, not from the connection.

### Message format

```abnf
line       = message eol
eol        = CRLF / LF                     ; a node sends CRLF

; between nodes
reqvote    = "REQVOTE" SP term SP id SP index SP term            ; term candidate lastIndex lastTerm
vote       = "VOTE" SP term SP bool                              ; term granted
append     = "APPEND" SP term SP id SP index SP term SP index SP count
                                           ; term leader prevIndex prevTerm leaderCommit count
entry      = "ENTRY" SP term SP logged                           ; `count` of these follow `append`
appended   = "APPENDED" SP term SP bool SP index                 ; term success index
logged     = "NOOP" / [ "ID" SP client SP seq SP ] write

; from clients
command    = read / [ "ID" SP client SP seq SP ] write / "STATUS" / "BLOCK" 1*( SP id ) / "UNBLOCK"
read       = "GET" SP key
write      = "SET" SP key SP value / "DEL" SP key / "INCR" SP key

term       = 1*DIGIT                       ; unsigned 64-bit
index      = 1*DIGIT                       ; unsigned 64-bit; log positions start at 1, 0 means "none"
seq        = 1*DIGIT                       ; 1 to 18446744073709551615
count      = 1*DIGIT                       ; 0 to 64
id         = 1*3DIGIT                      ; 1 to 255
bool       = "0" / "1"
client     = 1*64( ALPHA / DIGIT / "-" / "_" )
key        = 1*128VCHAR                    ; visible ASCII, 0x21 to 0x7E
value      = *1024OCTET                    ; any byte but NUL, CR and LF
```

- Words are separated by **exactly one space**. A doubled or trailing space makes an empty word, which is an error.
- **A value is the rest of the line** after the space that follows the key. It may hold spaces, begin with one, or be empty (`SET k ` with a space at the end).
- Client command names (`GET`, `set`, `Id` …) are accepted in any case. The command inside `ENTRY` is always written with upper-case names. Peer message names are upper case.

### Framing

A line ends at LF; a CR just before it belongs to the line ending. A line, including its ending, is at most **2048 bytes**. As soon as that many bytes have arrived without an LF, the node replies `ERR line too long` and closes.

Whenever a node closes a connection after sending an error, it shuts down its sending side first and reads and discards what still arrives, for up to 2 seconds. Closing a socket with unread bytes in it makes the system send a reset, which can destroy the reply.

An `APPEND` message is its first line **plus exactly `count` `ENTRY` lines**. Nothing in it takes effect until all of them have arrived; if the connection ends first, the message is dropped.

Lines may be split over any number of reads, and one read may hold several messages.

### Peer messages

#### `REQVOTE` and `VOTE` (§5.2, §5.4.1)

A candidate asks for a vote. It gives its term, its ID, and the index and term of the **last** entry in its log (both `0` for an empty log). The reply gives the receiver's current term and `1` if the vote is granted.

```text
C: REQVOTE 4 2 7 3\r\n        "I am node 2, term 4; my log ends at index 7, written in term 3"
S: VOTE 4 1\r\n
```

The receiver, after the [term rule](#the-term-rule):

1. refuses (`0`) if the request's term is lower than its own;
2. refuses if it has already voted for a **different** node in this term;
3. refuses if its own log is **more up to date**: the log whose last entry has the higher term is more up to date; with equal last terms, the longer log is;
4. otherwise grants, records the vote durably, and restarts its election timer.

#### `APPEND`, `ENTRY` and `APPENDED` (§5.3)

The leader replicates its log, and with `count` 0 says "I am still here" (a **heartbeat**). `prevIndex` and `prevTerm` name the entry just before the ones sent.

```text
C: APPEND 4 2 7 3 6 2\r\n     term 4, leader 2, entries follow index 7 (term 3); leader has committed 6
C: ENTRY 4 NOOP\r\n           index 8
C: ENTRY 4 SET color red\r\n  index 9
S: APPENDED 4 1 9\r\n         accepted; my log matches yours up to index 9
```

The receiver, after the [term rule](#the-term-rule):

1. If the request's term is lower than its own, it replies `APPENDED <its term> 0 0` and changes nothing.
2. Otherwise the sender is the leader of this term. The receiver becomes (or stays) a follower, remembers the leader, and restarts its election timer.
3. If it has no entry at `prevIndex` with term `prevTerm` (index 0 always matches), it replies `APPENDED <term> 0 <hint>`, where the hint is the **smaller of its own last index and `prevIndex` - 1**. Its log does not change.
4. Otherwise it goes through the entries. The first one whose index holds an entry of a **different term** causes that entry and everything after it to be deleted. Entries it does not have are appended. Entries it already has stay, and so does anything after the last one sent.
5. It makes the change durable.
6. If `leaderCommit` is higher than its commit index, its commit index becomes the smaller of `leaderCommit` and `prevIndex + count`. It never moves backwards.
7. It replies `APPENDED <term> 1 <prevIndex + count>`.

#### The term rule

Every node keeps a **current term**, a counter that only goes up. When any request or reply carries a term **higher** than the node's own, the node first adopts it, forgets its vote and the leader, and becomes a follower; a leader or candidate that does so starts its election timer. Then it handles the message.

A reply that carries a term **lower** than the node's current term belongs to the past and is ignored.

#### Errors between nodes

| Cause | Reply | Connection |
|---|---|---|
| `REQVOTE`, `APPEND` or `ENTRY` that does not match the grammar, a `count` over 64, or a line that is not `ENTRY` where one is due | `ERR bad message` | closed |
| the sender's ID is not in `--peers` | `ERR unknown peer` | closed |
| the sender is [blocked](#fault-injection) | none | closed |

In all three cases nothing changes, not even the term.

A node that receives anything but the expected kind of reply, or whose connection fails, drops the request and closes the connection.

### Client commands

| Command | Who answers | Replies |
|---|---|---|
| `GET key` | leader | `VALUE <value>`, `NOT_FOUND` |
| `SET key value` | leader | `OK` |
| `DEL key` | leader | `OK`, `NOT_FOUND` |
| `INCR key` | leader | `VALUE <n>`, `ERR not an integer`, `ERR overflow` |
| `ID client seq <write>` | leader | the reply of the write, or `ERR stale request` |
| `STATUS` | any node | `STATUS <id> <role> <term> <leader> <commit> <last>` |
| `BLOCK id ...` | any node | `OK`, `ERR faults disabled`, `ERR unknown peer` |
| `UNBLOCK` | any node | `OK`, `ERR faults disabled` |

A node that is not the leader answers `GET` and writes with `REDIRECT <host:port>`, the leader's address exactly as written in `--peers`, or with `NOLEADER` if it knows of no leader in its current term.

In `STATUS`, `<role>` is `follower`, `candidate` or `leader`; `<leader>` is the leader's ID (its own for a leader) or `0`; `<commit>` is the commit index and `<last>` the index of the last log entry.

```text
C: STATUS\r\n
S: STATUS 1 follower 4 2 9 9\r\n
C: GET color\r\n
S: REDIRECT 127.0.0.1:7802\r\n
```

`INCR` treats a missing key as `0`. The stored value must be an optional `-` and digits that fit in a signed 64-bit integer. The result is stored in canonical decimal form. A failed `INCR` changes nothing.

When several things are wrong with a command, the first of these decides:

| Order | Reply | Cause |
|---|---|---|
| 1 | `ERR unknown command` | the first word is not a client command, or the line is empty |
| 2 | `ERR wrong arguments` | too few or too many words, an empty word, or `ID` followed by something that is not a write |
| 3 | `ERR bad argument` | an invalid `client`, `seq`, `id` or `key` |
| 4 | `ERR bad value` | a value holding NUL or CR |
| 5 | `ERR value too long` | a value over 1024 bytes |
| 6 | `REDIRECT` / `NOLEADER` | not the leader |
| 7 | `ERR log full` | a write when the last index is already `max_log` or more |

All of these leave the connection open and change nothing.

Other errors: `ERR unavailable` (see [States](#states)), `ERR line too long` (closed), and `ERR busy` (too many connections; sent at once, then closed).

### States

A node starts as a **follower** with an election timer.

| State | Event | Action | Next state |
|---|---|---|---|
| Follower, Candidate | election timer runs out | start an election | Candidate |
| Candidate | votes from a majority | become leader | Leader |
| Candidate, Leader | higher term seen | adopt it | Follower |
| Candidate | `APPEND` with its own term | accept the leader | Follower |

**Election timer.** Each time it is started it gets a new random length between `election_min` and `election_max`. It restarts when the node grants a vote, accepts an `APPEND` of the current term, or starts an election. A leader has no election timer.

**Starting an election.** Add 1 to the term, vote for yourself, make both durable, restart the timer, and send `REQVOTE` to every peer. Any request still waiting for a reply is abandoned by closing that connection. A candidate that cannot connect to a peer tries again every `heartbeat` until the election is over. A node with no peers already has a majority.

**Becoming leader.** Log `became leader of term <term>` at `info`. Set each peer's **next index** to your last index + 1 and its **match index** to 0. Then append a `NOOP` entry with your term to your own log (§8).

**What the leader sends.** To each peer that has no request waiting, the leader sends one `APPEND` as soon as **any** of these holds, with the entries from the peer's next index on (at most 64, possibly none):

- it has just become leader;
- the peer's next index is not past the leader's last index;
- a [read](#linearizable-reads) is waiting and no request sent to this peer since it arrived is on the way or answered;
- `heartbeat` has passed since the last request to this peer was sent.

It sends nothing otherwise. In particular, a new commit index travels with the next message, not in a message of its own. After a connection failure it waits for the next heartbeat before trying again.

**Replies to `APPEND`.** On success the peer's match index becomes the reply's index and its next index one more. On failure its next index becomes the reply's index + 1 (so the leader sends again at once, from further back).

**Commit (§5.4.2).** The leader sets its commit index to the highest index N such that a majority (itself included, once the entry is durable) has match index at least N **and the entry at N has the leader's current term**. Entries of earlier terms become committed only along with a later entry of the current term.

**Apply.** Every node applies committed entries to its key-value map, in index order, each exactly once per run. After a restart the map is empty, the commit index is 0, and entries are applied again as the node learns that they are committed.

**Waiting writes.** The leader replies to a client's write only when **that entry** has been applied. It replies `ERR unavailable` if that has not happened within `commit_timeout`, or as soon as it stops being leader. The entry may still be committed later, or never: the client cannot tell.

### Exactly-once writes

A client that gets no answer retries, and a retried write could run twice (§8). So a write may carry `ID <client> <seq>`. The client picks its name, and a `seq` that **rises** with each new write; a retry reuses the same number.

The map remembers, for each client name, the last `seq` it applied and the reply it produced. When an entry with `ID` is applied:

- a `seq` higher than the remembered one runs, and is remembered;
- the same `seq` does **not** run again; the remembered reply is returned;
- a lower `seq` does not run; the reply is `ERR stale request`.

This table is part of the replicated state: every node builds the same one from the log. The leader appends an entry for every write it receives, duplicate or not; applying is where duplicates are caught.

```text
C: ID shop-7 1 INCR orders\r\n      S: VALUE 1\r\n
C: ID shop-7 1 INCR orders\r\n      S: VALUE 1\r\n          (retry: not counted twice)
C: ID shop-7 2 INCR orders\r\n      S: VALUE 2\r\n
C: ID shop-7 1 INCR orders\r\n      S: ERR stale request\r\n
```

### Linearizable reads

A read must see every write that finished before it began. A leader that has been cut off may not know that another node took over, so it must not answer from its map on its own authority (§8). For each `GET` the leader:

1. waits until it has committed an entry of its **own** term (its `NOOP` will do);
2. notes the commit index;
3. waits until a majority (itself included) has replied, in this term, to an `APPEND` **sent after the `GET` arrived**;
4. waits until that commit index is applied, then answers from the map.

A `GET` never goes into the log. It gets `ERR unavailable` under the same two conditions as a write.

### Durability

The current term, the vote and the log must be on disk (`fsync`) **before** a node sends any message that depends on them: a vote, an `APPENDED`, its own `REQVOTE`, or counting itself towards a commit. A node that is killed at any moment, even in the middle of writing, must start again from its data directory with everything it had told anyone. The format of the files is yours.

### Fault injection

With `--allow-faults`, `BLOCK 2 3` cuts this node off from peers 2 and 3, and `UNBLOCK` restores every link. Blocking adds to what is already blocked. While a peer is blocked, the node sends it nothing (and closes the connection to it), and closes, without a reply, any connection on which that peer's `REQVOTE` or `APPEND` arrives. Without the flag both commands answer `ERR faults disabled`.

### Timing

| What | Time |
|---|---|
| Election timer | random, `election_min` to `election_max` |
| Heartbeat | `heartbeat` |
| Giving up on a peer's reply | `election_max`; then close the connection |
| Waiting write or read | `commit_timeout` |
| A connection on which no complete message arrives | closed silently after `idle_timeout` |

The paper's rule of thumb is: time to send a request and get an answer (including `fsync`) much smaller than the election timeout, which is much smaller than the time between machine failures (§5.6).

### Example session

Three nodes start. Node 1's timer runs out first. Lines below show node 1's connection **to node 2** and then a client's connection to node 1. `C:` is what the connection's opener sends.

```text
(node 1 connects to node 2)
C: REQVOTE 1 1 0 0\r\n
S: VOTE 1 1\r\n                      node 1 now leads term 1
C: APPEND 1 1 0 0 0 1\r\n
C: ENTRY 1 NOOP\r\n                  index 1
S: APPENDED 1 1 1\r\n                node 1 commits index 1
C: APPEND 1 1 1 1 1 0\r\n            heartbeat, carrying commit index 1
S: APPENDED 1 1 1\r\n

        (client connects to node 1 and sends: SET color blue\r\n)

C: APPEND 1 1 1 1 1 1\r\n            sent at once
C: ENTRY 1 SET color blue\r\n        index 2
S: APPENDED 1 1 2\r\n                majority has it: commit 2, apply, answer the client

        (client receives: OK\r\n, then sends: GET color\r\n)

C: APPEND 1 1 2 1 2 0\r\n            sent at once, to confirm node 1 still leads
S: APPENDED 1 1 2\r\n

        (client receives: VALUE blue\r\n and closes)
```

### Error and edge-case examples

**A follower's log is shorter** than the leader thinks. The hint skips straight to its end:

```text
C: APPEND 3 1 9 2 9 0\r\n            follower's log ends at index 4
S: APPENDED 3 0 4\r\n
C: APPEND 3 1 4 1 9 5\r\n            (then the five ENTRY lines)
S: APPENDED 3 1 9\r\n
```

**A conflicting entry** (the follower has index 9 from term 2, the leader says it was term 3):

```text
C: APPEND 4 1 9 3 9 0\r\n
S: APPENDED 4 0 8\r\n
```

**A stale leader** is told the newer term, and steps down:

```text
C: APPEND 1 3 0 0 0 0\r\n            the receiver is already in term 4
S: APPENDED 4 0 0\r\n
```

**Malformed**, then closed:

```text
C: APPEND 1 2 0 0 0\r\n              (no count)
S: ERR bad message\r\n
C: APPEND 1 2 0 0 0 1\r\n
C: SET a 1\r\n                       (an ENTRY was due)
S: ERR bad message\r\n
```

**Client errors** (the connection stays open):

```text
C: FETCH k\r\n                  S: ERR unknown command\r\n
C: GET\r\n                      S: ERR wrong arguments\r\n
C: ID a 1 GET k\r\n             S: ERR wrong arguments\r\n
C: ID a.b 1 DEL k\r\n           S: ERR bad argument\r\n
C: ID a 0 DEL k\r\n             S: ERR bad argument\r\n
C: SET k a\x00b\r\n             S: ERR bad value\r\n
```

**Split delivery.** This is one command: `SE`, pause, `T k v\r`, pause, `\n`. **Several at once:** `SET a 1\r\nINCR a\r\nGET a\r\n` in one write gets `OK`, `VALUE 2`, `VALUE 2`, in order.

**Truncated.** A client that sends `SET k hal` and closes has changed nothing. A peer that sends an `APPEND` with `count` 2, one `ENTRY`, and closes has changed nothing.

## The client

A client command opens a connection to the first `--cluster` address and sends its command. Then:

| What happens | The client |
|---|---|
| a final reply | prints the result and exits |
| `REDIRECT <addr>` | connects to that address and sends the command again |
| `NOLEADER`, `ERR unavailable`, `ERR busy`, or the connection fails or closes | waits 100 ms, moves to the next `--cluster` address, sends again |
| `--timeout` seconds pass in all | fails with status 3 |

Writes are sent as `ID <client-id> 1 …`, so a retry cannot run twice. Without `--client-id`, the client makes up a name that no other run will have. (A name you give yourself can be used for **one** write; a second one with the same name is taken as a retry.) `get` is sent without `ID`.

Arguments are checked before connecting: a bad key, value or client name is an error with status 2.

`status` asks every address once and prints, for each, `<addr> <role> <term> <leader> <commit> <last>`, or `<addr> unreachable`. `block` and `unblock` go to the first address only and are not redirected or retried.

## Behavior

### Starting and stopping

- **R1.** `--help` and `--version` work and exit with status 0.
- **R2.** Once listening, `serve` logs `listening on HOST:PORT`.
- **R3.** Settings follow the precedence and validation in [Configuration](#configuration) and [Command line](#command-line).
- **R4.** On Ctrl-C (SIGINT), `serve` stops accepting, closes every connection and exits with status 0 within a few seconds.

### Protocol

- **R5.** Lines and messages are framed as in [Framing](#framing), however they are split or joined.
- **R6.** `STATUS` is answered as described, and command errors as in [Client commands](#client-commands).
- **R7.** Votes are granted and refused as in [`REQVOTE` and `VOTE`](#reqvote-and-vote-52-541).
- **R8.** The term, vote and log survive being killed, as in [Durability](#durability).
- **R9.** Elections run as in [States](#states): timers, retries, majority, `NOOP`, stepping down.
- **R10.** `APPEND` is checked and answered as in [the receiver rules](#append-entry-and-appended-53), including the hint.
- **R11.** A follower adds, keeps and deletes entries and advances its commit index as described.
- **R12.** The leader sends `APPEND` when, and only when, [the sending rules](#states) say.
- **R13.** Entries are committed by the commit rule; writes are answered once applied, or `ERR unavailable`.
- **R14.** The leader repairs a follower that is behind or disagrees.
- **R15.** `GET`, `SET`, `DEL` and `INCR` behave as described.
- **R16.** Reads are linearizable, as in [Linearizable reads](#linearizable-reads).
- **R17.** Writes with `ID` run once, as in [Exactly-once writes](#exactly-once-writes).
- **R18.** A node that is not the leader answers `REDIRECT` or `NOLEADER`.

### Cluster

- **R19.** With a majority alive and connected, the cluster accepts writes; a restarted node catches up.
- **R20.** `BLOCK` and `UNBLOCK` behave as in [Fault injection](#fault-injection). A node cut off from the majority completes no read or write.

### Client and limits

- **R21.** The client behaves as in [The client](#the-client).
- **R22.** The line, value, log, connection and idle limits are enforced.

## Limits and timeouts

| Limit | Value |
|---|---|
| Line | 2048 bytes |
| Key, value | 128 and 1024 bytes |
| Entries in one `APPEND` | 64 |
| Log | `max_log` entries; only `NOOP` may go past it |
| Nodes | 7 |
| Connections accepted at once (clients and peers together) | `max_connections` |

The map and the client table are built from the log, so the log limit bounds them too.

## Errors and exit codes

| Status | Meaning | Examples |
|---|---|---|
| 0 | Success | the command worked; the server stopped on Ctrl-C |
| 1 | The answer is "no" | `get` or `del` found no key (`not found`) |
| 2 | Something is wrong with what you gave the program | unknown flag, bad key, value out of range, bad configuration |
| 3 | The operation failed | cannot bind, data directory unreadable, no leader within `--timeout`, the server replied `ERR` |

When the server replies `ERR <text>` to a client command and the client gives up, standard error includes `<text>`. Error messages say what was being attempted and never include a Rust panic.

## Acceptance criteria

- `cargo run -p draugr-harness -- 65 --bin <path to conclave>` passes every stage.
- In a three-node cluster, a loop that runs `conclave incr hits` 500 times while you kill and restart one node at a time ends at exactly 500.
- With the leader cut off by `conclave block`, it completes no write and serves no read, and the other two carry on.
- Unit tests cover message parsing and every rule of the vote, append and commit logic **without sockets, disks or real time**, including a test that runs a simulated cluster with dropped messages.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
- No `unwrap`, `expect` or panic is reachable from input or I/O.
