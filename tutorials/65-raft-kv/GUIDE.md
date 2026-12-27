# 65. Replicated key-value store: guide

Work through the stages in order. Each one leaves you with a program that compiles and runs. The [specification](SPEC.md) has the exact messages; keep it open, together with [Figure 2 of the paper](https://raft.github.io/raft.pdf), which states the whole algorithm on one page.

Most stage tests run **one** node and play its peers themselves, so you can finish elections and replication before you ever start three.

## Setup

Create the project outside the Draugr repository:

```bash
cargo new conclave
```

```toml
[dependencies]
anyhow = "1.0.105"
clap = { version = "4.6.10", features = ["derive", "env"] }
serde = { version = "1.0.230", features = ["derive"] }
thiserror = "2.0.24"
tokio = { version = "1.55.0", features = ["rt-multi-thread", "macros", "net", "io-util", "time", "sync", "signal"] }
tokio-util = { version = "0.7.20", features = ["rt"] }
toml = "1.2.3"
tracing = "0.1.45"
tracing-subscriber = { version = "0.3.24", features = ["env-filter"] }
```

| Crate | Why |
|---|---|
| [`tokio`](https://docs.rs/tokio), [`tokio-util`](https://docs.rs/tokio-util) | Sockets, tasks, timers, channels, cancellation |
| [`clap`](https://docs.rs/clap) | Command line and environment variables |
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | The configuration file (stage 16) |
| [`thiserror`](https://docs.rs/thiserror), [`anyhow`](https://docs.rs/anyhow) | Errors in the library, context in the binary |
| [`tracing`](https://docs.rs/tracing), [`tracing-subscriber`](https://docs.rs/tracing-subscriber) | Diagnostics on stderr |

No Raft crate and no storage engine: those are the subject. You need a little randomness for election timers and client names; decide for yourself whether that is worth a dependency ([`getrandom`](https://docs.rs/getrandom), [`rand`](https://docs.rs/rand)) or whether something in [`std::collections::hash_map::RandomState`](https://doc.rust-lang.org/std/collections/hash_map/struct.RandomState.html) is enough for this job.

### The one design decision

Write the Raft rules as a **state machine that does no input or output**. It takes an event (a message arrived, a timer fired, a client asked for something, time is now *t*) and returns a list of things to be done (send this, store that, answer this client). A thin outer layer owns the sockets, the clock and the disk.

```text
   sockets ──▶ events ──▶ ┌──────────────┐ ──▶ actions ──▶ sockets
   timers  ──▶            │  Raft state  │ ──▶           ▶ disk
   clients ──▶            └──────────────┘
```

This costs some thought now and pays for itself from stage 8. A test can create three of these states, hand messages from one to another, lose or reorder whichever it likes, and move time forward by assignment. Raft bugs hide in rare orderings; this is how you make rare orderings happen.

One way to run it: a single task owns the state and receives events from a [`tokio::sync::mpsc`](https://docs.rs/tokio/latest/tokio/sync/mpsc/index.html) channel; a client's event carries a [`oneshot::Sender`](https://docs.rs/tokio/latest/tokio/sync/oneshot/index.html) for the reply; each peer has a task of its own that does the connecting and waiting. One owner means no locks and no lock order to get wrong.

## Stage 1: Parse the command line, listen and report status (`status`)

### Goal
`conclave serve` listens, frames lines and answers `STATUS` as a follower in term 0.

### Concepts
The library and binary split, and the shape of the node described above. [R1, R2, R5, R6](SPEC.md#behavior).

### Steps
1. Define the subcommands and flags with `clap`'s derive API. Give every `serve` setting you add now its environment variable.
2. Parse `--peers` into a map from ID to address. A newtype with [`FromStr`](https://doc.rust-lang.org/std/str/trait.FromStr.html) keeps the rules in one place.
3. In `lib.rs`, write the types for client commands and replies, a function from a line of bytes to a command or an error, and unit tests for it. Values are bytes, not `String`s.
4. Accept connections, one task each. Read lines with a length limit.
5. Log `listening on HOST:PORT` only after `bind` has succeeded.
6. Answer `STATUS` by asking whatever owns the node's state.

### Check
```bash
cargo run -p draugr-harness -- 65 --bin /path/to/conclave --stage status
```

### Hints
<details>
<summary>Hint 1</summary>

[`AsyncBufReadExt::read_until`](https://docs.rs/tokio/latest/tokio/io/trait.AsyncBufReadExt.html) has no limit of its own. [`AsyncReadExt::take`](https://docs.rs/tokio/latest/tokio/io/trait.AsyncReadExt.html#method.take) gives it one.
</details>

<details>
<summary>Hint 2</summary>

An interface to aim for, with the bodies yours to write:

```rust,ignore
fn parse_line(line: &[u8]) -> Result<Message, ParseError> { todo!() }
```
</details>

### Pitfalls
`split(' ')` on a whole `SET` line tears the value apart. Split off only as many words as the command has before its value.

### Go further
Fuzz your parser with [`cargo fuzz`](https://rust-fuzz.github.io/book/).

## Stage 2: Answer REQVOTE (`vote`)

### Goal
The node grants and refuses votes.

### Concepts
**Terms** are Raft's clock: a term has at most one leader, and every message says which term it belongs to. Read [the term rule](SPEC.md#the-term-rule), [R7](SPEC.md#behavior) and §5.1 and §5.2 of the paper.

### Steps
1. Give the state its current term and vote.
2. Write the term rule **once**, as a method that every incoming term passes through.
3. Handle `REQVOTE` with the refusals of the specification, in order. Your log is empty for now, but compare logs properly anyway.
4. Refuse unknown senders and malformed messages without touching the state.
5. Unit test the state directly: no sockets.

### Check
```bash
cargo run -p draugr-harness -- 65 --bin /path/to/conclave --stage vote
```
By hand, with a node started with `--peers 2=127.0.0.1:1` and long election timeouts:
```console
$ printf 'REQVOTE 3 2 0 0\r\nSTATUS\r\n' | nc -w 1 127.0.0.1 7800
VOTE 3 1
STATUS 1 follower 3 0 0 0
```

### Hints
<details>
<summary>Hint 1</summary>

"Already voted for this candidate" must grant again. A reply can be lost, and the candidate will ask again.
</details>

### Pitfalls
Adopting a newer term and granting the vote are two separate decisions. A request with a newer term and a worse log moves your term **and** is refused.

### Go further
Make `Term`, `Index` and `NodeId` newtypes, so that the compiler stops you from passing one for another.

## Stage 3: Keep the term and vote on disk (`durable`)

### Goal
A killed node comes back with its term and vote.

### Concepts
A vote is a promise. If a node forgets it, it can vote twice in one term, and two leaders can exist at once. So the order is: decide, **write, sync**, then speak. See [Durability](SPEC.md#durability).

[`File::sync_all`](https://doc.rust-lang.org/std/fs/struct.File.html#method.sync_all) returns when the data is on the device. Replacing a file safely takes a temporary file, a sync, a [`rename`](https://doc.rust-lang.org/std/fs/fn.rename.html), and a sync of the directory.

### Steps
1. Create a storage module behind a small trait, with a second implementation in memory for tests.
2. Load at start-up. A missing directory means a new node; an unreadable or nonsensical one is a fatal error, not a fresh start.
3. Make the state report that something must be saved, and save it before any reply leaves.

### Check
```bash
cargo run -p draugr-harness -- 65 --bin /path/to/conclave --stage durable
```
By hand: grant a vote, `kill -9` the node, start it again, and ask `STATUS`.

### Hints
<details>
<summary>Hint 1</summary>

If actions come out of the state as a list, "persist" can simply be first in the list, and the outer layer performs them in order.
</details>

<details>
<summary>Hint 2</summary>

`fsync` blocks. Think about which thread you are blocking, and see [`spawn_blocking`](https://docs.rs/tokio/latest/tokio/task/fn.spawn_blocking.html) or a dedicated thread.
</details>

### Pitfalls
`write_all` alone proves nothing: the bytes are still in the operating system's memory. A test with `kill` passes without `sync_all`; a power cut would not.

### Go further
Read about what databases learned from [failed `fsync` calls](https://wiki.postgresql.org/wiki/Fsync_Errors). What should your node do when a sync fails?

## Stage 4: Stand for election (`election`)

### Goal
A node that hears nothing becomes a candidate, asks its peers, and leads if a majority agrees.

### Concepts
§5.2 of the paper. **Randomised** timeouts make it unlikely that two nodes stand at once, and very unlikely that it keeps happening. A majority of the whole cluster is needed, not of the nodes you can reach: two halves of a split cluster cannot both have one. [R9](SPEC.md#behavior).

### Steps
1. Give the state an election deadline. Choose it anew each time it is restarted.
2. On expiry: the steps under [Starting an election](SPEC.md#states).
3. Write the peer link: a task per peer that connects when there is something to send, sends one request, reads one reply, and hands the reply back as an event. It gives up after `election_max`, and when a new election abandons the request.
4. Count votes. Count each voter once, and only for the current term.
5. On winning: log `became leader of term N`, and append a `NOOP` to your own log.

### Check
```bash
cargo run -p draugr-harness -- 65 --bin /path/to/conclave --stage election
```

### Hints
<details>
<summary>Hint 1</summary>

[`tokio::time::sleep_until`](https://docs.rs/tokio/latest/tokio/time/fn.sleep_until.html) inside [`select!`](https://docs.rs/tokio/latest/tokio/macro.select.html), with the deadline read from the state on every turn of the loop, needs no timer tasks and nothing to cancel.
</details>

<details>
<summary>Hint 2</summary>

A way to abandon a request: give each one a number. The link drops its connection when a newer number arrives, and the state ignores answers that carry an old one.
</details>

### Pitfalls
- A vote from term 1 must not count in term 2.
- Never restart the election timer just because **some** message arrived. Only the three cases in the specification do.

### Go further
Add pre-vote (Ongaro's dissertation, §9.6), so that a node returning from a partition does not force an election. Keep it behind a flag: it changes the messages the tests see.

## Stage 5: Follow a leader (`heartbeat`)

### Goal
`APPEND` messages without entries are answered, they hold the election timer back, and clients are redirected.

### Concepts
A heartbeat is an ordinary `APPEND` that happens to be empty. [R10, R18](SPEC.md#behavior).

### Steps
1. Handle `APPEND` with a `count` of 0: the term test, then follow the sender.
2. Remember the leader. Forget it when the term changes.
3. Answer `GET` and writes with `REDIRECT` or `NOLEADER`.

### Check
```bash
cargo run -p draugr-harness -- 65 --bin /path/to/conclave --stage heartbeat
```

### Hints
<details>
<summary>Hint 1</summary>

A candidate that receives an `APPEND` of its own term has lost the election, and follows.
</details>

### Pitfalls
A stale `APPEND` must not restart your timer, or a dethroned leader could stop a healthy node from ever standing.

### Go further
Model the role as an `enum` whose variants carry the data that only that role has: votes for a candidate, next and match indexes for a leader. Which bugs become impossible?

## Stage 6: Store the leader's entries (`log`)

### Goal
The node keeps a log, checks it against the leader's, and tracks what is committed.

### Concepts
The **Log Matching Property** (§5.3): if two logs hold an entry with the same index and term, they are identical up to that index. The check on `prevIndex` and `prevTerm` is what makes it true, one message at a time.

An entry is **committed** when it can never be lost. A follower only learns that from the leader.

### Steps
1. Choose a log type whose indexes start at 1, with index 0 meaning "nothing". Put every index calculation in that one type.
2. Read a whole `APPEND`, entries and all, before acting on any of it.
3. Follow [the receiver rules](SPEC.md#append-entry-and-appended-53) in order, including the hint.
4. Persist the log. Appending to the end is the common case; make it cheap. Cutting the end off happens too.
5. On load, detect a half-written last record and drop it.

### Check
```bash
cargo run -p draugr-harness -- 65 --bin /path/to/conclave --stage log
```

### Hints
<details>
<summary>Hint 1</summary>

One record per entry, each with its length and a checksum, can be checked at load time. So can one line per entry, if you treat a final line without its newline as never written. Either way, `set_len` on a [`File`](https://doc.rust-lang.org/std/fs/struct.File.html#method.set_len) truncates.
</details>

<details>
<summary>Hint 2</summary>

"Delete from the first conflict" and "delete from `prevIndex` + 1" differ exactly when an old request arrives late. One test in this stage is about that.
</details>

### Pitfalls
`commit = leaderCommit` is wrong: you may not yet hold those entries, or you may hold different ones there.

### Go further
Write a property test: any sequence of `APPEND`s built from one leader's log, delivered in any order and any number of times, leaves a follower with a prefix of that log.

## Stage 7: Lead: send the log and heartbeats (`leader`)

### Goal
A leader sends its entries to each peer, then heartbeats, and steps down when told of a newer term.

### Concepts
The leader keeps, for each peer, a **next index** (what to send) and a **match index** (what the peer is known to have). [R12](SPEC.md#behavior) and [the sending rules](SPEC.md#states).

### Steps
1. Initialise both indexes on winning, **before** appending the `NOOP`.
2. Write one function that answers: "does this peer need a message now, and if so, which?" Call it after anything that could change the answer.
3. Handle `APPENDED`: the term rule first, then success or failure.
4. Heartbeat deadlines are part of the state too.

### Check
```bash
cargo run -p draugr-harness -- 65 --bin /path/to/conclave --stage leader
```

### Hints
<details>
<summary>Hint 1</summary>

Keep "a request is waiting" per peer in the state. Then the one-at-a-time rule is testable without a network.
</details>

<details>
<summary>Hint 2</summary>

To handle a reply you must know what you asked: the term, and ideally which request. Store that with the flag.
</details>

### Pitfalls
A loop that sends whenever a reply arrives, needed or not, spins two nodes at full speed. The test that expects silence is looking for it.

### Go further
Why does the specification send a new commit index with the next heartbeat rather than at once? Measure how much later followers apply, and what an extra message would cost.

## Stage 8: Replicate a write and commit it (`replicate`)

### Goal
A client's write is answered `OK` once a majority has stored it, and `ERR unavailable` if that cannot happen.

### Concepts
The leader counts copies, itself included, once its own copy is durable. Read the commit rule in [States](SPEC.md#states) now; stage 9 shows why it has its odd second half. [R13](SPEC.md#behavior).

### Steps
1. On a write, append to your log, persist, and remember who is waiting for that index and term.
2. After each successful reply, see whether the commit index can rise.
3. Apply newly committed entries in order to a `HashMap`, and answer the waiting client with the result of applying.
4. Time out waiting clients, and fail all of them when you stop being leader.
5. Now write the **simulated cluster** test: several states, a queue of messages in flight, and code that delivers them. Check after every step that no term has two leaders and that no two nodes apply different commands at one index.

### Check
```bash
cargo run -p draugr-harness -- 65 --bin /path/to/conclave --stage replicate
```

### Hints
<details>
<summary>Hint 1</summary>

For the highest index held by a majority, sort the match indexes (counting your own last index) and think about which position in the sorted list you want.
</details>

<details>
<summary>Hint 2</summary>

A dropped `oneshot::Sender` tells the waiting task that no answer is coming. See what [`Receiver`](https://docs.rs/tokio/latest/tokio/sync/oneshot/struct.Receiver.html) returns then.
</details>

### Pitfalls
Waiting on an index alone is a bug: after a change of leader, a **different** entry can be committed at that index, and you would tell the client that its write succeeded.

### Go further
Give the simulation a seed, and have it drop, delay, duplicate and reorder at random. Print the seed when a check fails, so that you can replay the run.

## Stage 9: Repair a follower's log (`repair`)

### Goal
A follower that is behind, or holds entries the leader does not have, is brought into line.

### Concepts
§5.3 for the repair and §5.4 for safety. Draw [Figure 8](https://raft.github.io/raft.pdf) on paper until you can say why counting copies of an **old** entry is not enough.

### Steps
1. On a refusal, move the next index back using the hint, and send again.
2. Never send more than 64 entries at once.
3. Check your commit rule and your vote rule against the tests of this stage.
4. Add Figure 7's follower logs to your unit tests and watch each one converge.

### Check
```bash
cargo run -p draugr-harness -- 65 --bin /path/to/conclave --stage repair
```

### Hints
<details>
<summary>Hint 1</summary>

Comparing logs for a vote looks at the last **term** first. A short log with a newer last entry beats a long old one.
</details>

### Pitfalls
The next index is at least 1, whatever a confused peer sends. The match index comes from the reply, not from what you hoped to have sent.

### Go further
Implement the faster hint from §5.3, with the conflicting term and its first index. It changes the wire format, so do it on a branch.

## Stage 10: Run the key-value commands (`commands`)

### Goal
`SET`, `GET`, `DEL` and `INCR`, on a single node, surviving restarts.

### Concepts
The **replicated state machine**: the same commands in the same order give the same result everywhere. So applying must depend on nothing but the map and the entry: no clock, no randomness, no local configuration.

### Steps
1. Put the map in its own type, with one method that applies a command and returns the reply.
2. Check arguments and errors in the order of [the table](SPEC.md#client-commands).
3. A node with no peers is its own majority: check that it commits without sending anything. For now `GET` may answer from the map on the leader, once something of this term is committed.
4. Restart a node and confirm that the map is rebuilt from the log.

### Check
```bash
cargo run -p draugr-harness -- 65 --bin /path/to/conclave --stage commands
```

### Hints
<details>
<summary>Hint 1</summary>

[`i64::checked_add`](https://doc.rust-lang.org/std/primitive.i64.html#method.checked_add). `str::parse` accepts a leading `+`; the specification does not.
</details>

### Pitfalls
Persisting the map as well as the log invites the two to disagree, and `INCR` to run twice. Rebuild it from the log.

### Go further
Add `CAS key old new`. Which of the arguments may contain spaces?

## Stage 11: Serve reads that are never stale (`reads`)

### Goal
A leader answers `GET` only after a majority has confirmed that it still leads.

### Concepts
**Linearizability**: each operation appears to happen at one instant between its request and its reply. A leader cut off from the others does not know it has been replaced, and its map stops changing while the real one moves on. §8, and [Linearizable reads](SPEC.md#linearizable-reads). [R16](SPEC.md#behavior).

### Steps
1. Keep a queue of waiting reads, each with the commit index it must see and what it still needs.
2. Count only replies to requests sent **after** the read arrived.
3. A new read is a reason to send at once (the third sending rule).
4. Time them out like writes, and fail them on stepping down.

### Check
```bash
cargo run -p draugr-harness -- 65 --bin /path/to/conclave --stage reads
```

### Hints
<details>
<summary>Hint 1</summary>

A counter that goes up with every request lets each reply say how recent its question was.
</details>

### Pitfalls
"I received a heartbeat reply recently" is a lease, and a lease is only safe if clocks run at similar speeds. This stage does not rely on that.

### Go further
Let one round confirm every read that was waiting when it started. You may already have done it: measure with many concurrent readers.

## Stage 12: Run a retried write only once (`dedup`)

### Goal
A write sent twice with the same client name and number takes effect once.

### Concepts
The client cannot tell a lost request from a lost reply, so it must retry, and the server must recognise the retry. The memory of what has run belongs to the **state machine**, not to the leader: the next leader needs it too. §8.

### Steps
1. Carry the client name and `seq` inside the log entry.
2. Keep, per client, the last `seq` and its reply, and consult it when applying.

### Check
```bash
cargo run -p draugr-harness -- 65 --bin /path/to/conclave --stage dedup
```

### Hints
<details>
<summary>Hint 1</summary>

The check belongs in the same method that applies the command. Checking when the request arrives misses two copies that are both already in the log.
</details>

### Pitfalls
Remember error replies too. A retry that succeeds where the first attempt failed has not told the truth.

### Go further
This table only grows. §8 and the dissertation discuss client sessions that expire: why can the expiry not use each node's own clock?

## Stage 13: Survive the loss of a node (`cluster`)

### Goal
Three real nodes replicate, fail over and catch up.

### Concepts
With 3 nodes you can lose 1; with 5, 2. An even size adds cost without tolerating more failures. §5.6 on timing: heartbeats well inside the election timeout, which must be well above the time a request with its `fsync` takes.

### Steps
This stage tests what you already have. Run three nodes in three terminals and break things:
1. Write, read, `kill -9` the leader, read again.
2. Restart it and watch `STATUS` until it has caught up.
3. Fix what you find. Logging every change of role and term at `info` or `debug` pays off here.

### Check
```bash
cargo run -p draugr-harness -- 65 --bin /path/to/conclave --stage cluster
```

### Hints
<details>
<summary>Hint 1</summary>

If leaders keep changing on a healthy cluster, something blocks the task that sends heartbeats or handles them, very often the disk.
</details>

<details>
<summary>Hint 2</summary>

A connection to a killed and restarted peer fails on first use. Treat that like any other failure: drop it, and connect again at the next heartbeat.
</details>

### Pitfalls
A slow or dead peer must not delay the others. If you await peers one after another, it does.

### Go further
Run five nodes and kill two. Then three: what still answers, and with what?

## Stage 14: Cut links and heal them (`faults`)

### Goal
`BLOCK` and `UNBLOCK` partition a running cluster, and nothing goes wrong when they do.

### Concepts
A crash is the easy failure. In a **partition** both sides keep running, and one of them may still believe it leads. Raft stays safe because only a majority can commit. [R20](SPEC.md#behavior).

### Steps
1. Keep the set of blocked peers next to the network code, or in the state if that is simpler to test.
2. Drop in both directions: what you would send, and what arrives.
3. Try it by hand: block the leader, write on both sides, heal, and follow the logs.

### Check
```bash
cargo run -p draugr-harness -- 65 --bin /path/to/conclave --stage faults
```

### Hints
<details>
<summary>Hint 1</summary>

To your Raft code a blocked send should look exactly like a failed connection.
</details>

### Pitfalls
After healing, the old leader's uncommitted entry must disappear. If its client was told `OK`, you have a bug in stage 8.

### Go further
Block one direction only, or one follower only, and watch terms climb. This is the disruption that pre-vote removes.

## Stage 15: Write the client (`client`)

### Goal
`conclave set`, `get`, `del`, `incr`, `status`, `block` and `unblock` find the leader by themselves.

### Concepts
Retrying, and what makes it safe: the same client name and `seq` on every attempt. [The client](SPEC.md#the-client), [R21](SPEC.md#behavior).

### Steps
1. Put the client in the library: one function for "perform this command against this cluster before this deadline".
2. Follow redirects; on other retryable results wait 100 ms and take the next address.
3. Map outcomes to the [exit codes](SPEC.md#errors-and-exit-codes).
4. Invent a client name that two runs will not share.

### Check
```bash
cargo run -p draugr-harness -- 65 --bin /path/to/conclave --stage client
```
Then the second acceptance criterion: increment in a loop while you kill nodes.

### Hints
<details>
<summary>Hint 1</summary>

One [`tokio::time::timeout`](https://docs.rs/tokio/latest/tokio/time/fn.timeout.html) around the whole retry loop enforces the deadline without arithmetic in every step.
</details>

### Pitfalls
A new name or number on each retry turns exactly-once into at-least-once, and nothing shows it until a reply is lost.

### Go further
Add `conclave watch`, a [`ratatui`](https://docs.rs/ratatui) view that polls `STATUS` and shows roles, terms and indexes while you break the cluster.

## Stage 16: Configuration, limits and shutdown (`limits`)

### Goal
The finished utility: a configuration file, bounded resources and a clean exit.

### Concepts
Precedence and validation, backpressure, and [graceful shutdown](https://tokio.rs/tokio/topics/shutdown). [R3, R4, R22](SPEC.md#behavior).

### Steps
1. Merge file, environment and flags. Deserialize with [`deny_unknown_fields`](https://serde.rs/container-attrs.html#deny_unknown_fields), then validate the merged result, including the rules that involve two settings.
2. Limit connections, log length, line length and idle time.
3. Bound your channels. Decide what happens when one is full.
4. On Ctrl-C stop accepting, end the tasks and return. Nothing needs saving: you saved it already.
5. Write integration tests that start a real cluster on loopback.

### Check
```bash
cargo run -p draugr-harness -- 65 --bin /path/to/conclave
cargo fmt --check
cargo clippy --all-targets -- -D warnings
```

### Hints
<details>
<summary>Hint 1</summary>

With `Option<T>` for every flag, `flag.or(file).unwrap_or(default)` states the precedence in one line; `clap` already puts the environment behind the flag.
</details>

<details>
<summary>Hint 2</summary>

[`CancellationToken`](https://docs.rs/tokio-util/latest/tokio_util/sync/struct.CancellationToken.html) and [`TaskTracker`](https://docs.rs/tokio-util/latest/tokio_util/task/struct.TaskTracker.html), and [`Semaphore`](https://docs.rs/tokio/latest/tokio/sync/struct.Semaphore.html) for the connection limit.
</details>

### Pitfalls
If the disk fails, stop the node. One that carries on answering without being able to remember is worse than one that is down.

### Go further
- **Snapshots** (§7): save the map and drop the log before it, with an `InstallSnapshot` message for peers that have fallen behind.
- **Membership changes** (§6, or the simpler one-server-at-a-time method in the dissertation; read the [bug report and fix](https://groups.google.com/g/raft-dev/c/t4xj6dJTP6E) before you trust the simple one).
- Record the history of many concurrent clients and check it with a linearizability checker such as [Porcupine](https://github.com/anishathalye/porcupine).
