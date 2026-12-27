# 66. Sharded transactional store: guide

The [specification](SPEC.md) says what `tessera` must do. This guide takes you there in eighteen stages: placement first, then one shard that keeps its promises, then the router that makes several of them act as one.

## Setup

Create the project outside the Draugr repository:

```bash
cargo new tessera
cd tessera
```

Add to `Cargo.toml`:

```toml
[dependencies]
anyhow = "1"
clap = { version = "4", features = ["derive", "env"] }
serde = { version = "1", features = ["derive"] }
sha2 = "0.11"
thiserror = "2"
tokio = { version = "1", features = ["rt-multi-thread", "macros", "net", "io-util", "sync", "time", "signal"] }
tokio-util = { version = "0.7", features = ["rt"] }
toml = "1"
tracing = "0.1"
tracing-subscriber = { version = "0.3", features = ["env-filter"] }
```

- [`sha2`](https://docs.rs/sha2) computes the hash the ring is built on. The ring itself is yours.
- [`tokio-util`](https://docs.rs/tokio-util) gives you [`CancellationToken`](https://docs.rs/tokio-util/latest/tokio_util/sync/struct.CancellationToken.html) and, with `rt`, [`TaskTracker`](https://docs.rs/tokio-util/latest/tokio_util/task/task_tracker/struct.TaskTracker.html) for shutting down without dropping work.

A layout that works: `lib.rs`, with modules for the command line and settings, the ring, the line protocol, the shard's state, the shard's server, the shard's log, the router and the client. Keep the shard's state (transactions and locks) free of sockets and files: you will test it directly.

Build the harness once, in the Draugr repository, and check any stage with:

```bash
cargo run -p draugr-harness -- 66 --bin /path/to/tessera/target/debug/tessera --stage cli
```

Without `--stage`, it runs everything.

## Stage 1: The command line (`cli`)

### Goal
`tessera --help` lists `shard`, `router`, `client` and `ring`.

### Concepts
Four programs in one binary, sharing settings and a line protocol.

### Steps
1. Define the four subcommands with `clap` derive, with the flags of [the command line](SPEC.md#command-line). Leave each one unimplemented but returning an error, not panicking.
2. Keep `main` to parsing, logging set-up and mapping errors to [exit codes](SPEC.md#errors-and-exit-codes).

### Check
```bash
cargo run -p draugr-harness -- 66 --bin /path/to/tessera --stage cli
```

### Hints
<details>
<summary>Hint 1</summary>

`clap` already exits with status 2 on usage errors. For your own configuration errors, you need your error type to say which kind it is.
</details>

### Pitfalls
- Logs must go to standard error. [`tracing_subscriber::fmt`](https://docs.rs/tracing-subscriber/latest/tracing_subscriber/fmt/index.html) writes to standard output unless told otherwise.

### Go further
Generate shell completions with `clap_complete`.

## Stage 2: Consistent hashing (`ring`)

### Goal
`tessera ring --node s1 --node s2 alice judy` says where each key lives.

### Concepts
The obvious placement, `hash(key) % number_of_shards`, moves almost every key when the number changes. On a [ring](SPEC.md#placement), a new shard takes over only the arcs just before its own points. Virtual nodes give each shard many small arcs instead of one large one, so the shares even out.

### Steps
1. Write `h`, the 64-bit hash of a text. Test it against the two values in the specification.
2. Build a type that holds the points of all shards, ordered, and answers "who owns this key?".
3. Test properties, not only examples: with a thousand keys, adding a shard moves keys only to the new one; with 64 virtual nodes no shard holds more than about half of them when there are three.

An interface to start from:

```rust
pub struct Ring { /* yours */ }

impl Ring {
    pub fn new(names: &[String], vnodes: u32) -> Ring {
        todo!()
    }

    pub fn owner(&self, key: &str) -> &str {
        todo!()
    }
}
```

### Check
```bash
tessera ring --node s1 --node s2 --node s3 alice judy frank ivan
```
```text
alice s1
judy s2
frank s3
ivan s3
```

### Hints
<details>
<summary>Hint 1</summary>

[`BTreeMap::range`](https://doc.rust-lang.org/std/collections/struct.BTreeMap.html#method.range) finds the first key at or after a value. A sorted `Vec` with [`partition_point`](https://doc.rust-lang.org/std/primitive.slice.html#method.partition_point) does too. Either way, something special happens past the last point.
</details>
<details>
<summary>Hint 2</summary>

Two points can collide in principle. Decide what your map does on insert, and compare it with the rule in the specification.
</details>

### Pitfalls
- `std`'s `DefaultHasher` is not specified and may change between Rust versions. Data placed by it would be lost after an upgrade.
- Reading the eight bytes little-endian gives a ring that works and disagrees with everyone else's.

### Go further
Print each shard's share of the circle for 1, 16, 64 and 512 virtual nodes, and plot it.

## Stage 3: Settings (`config`)

### Goal
Flags, environment and a TOML file, in that order of preference.

### Concepts
You have done this since tutorial 03. Two things are new: a list (the shards), and one file with a table per role.

### Steps
1. One `serde` struct per table, with `deny_unknown_fields`, every field optional.
2. Merge into a checked settings struct for each command. Validate ranges, shard names, duplicates.
3. Let `shard` do just enough to show it worked: listen, log the line of [R4](SPEC.md#behavior), and wait.

### Check
```bash
cargo run -p draugr-harness -- 66 --bin /path/to/tessera --stage config
```

The test "a router needs `--data`, and shards the first time" needs the router only as far as refusing to start.

### Hints
<details>
<summary>Hint 1</summary>

`clap`'s `env` attribute makes "flag, else environment" one `Option`. What is left is `.or(from_file).unwrap_or(default)`.
</details>

### Pitfalls
- Giving `clap` a `default_value` hides whether the user passed the flag, and the file can then never win.

### Go further
Add `tessera config` that prints the effective settings and where each came from.

## Stage 4: A shard that reads lines (`listen`)

### Goal
`HELLO` answers `SHARD s1`; anything malformed gets a proper error.

### Concepts
[Framing](SPEC.md#framing) is the easy part this time. Put the effort into one `Request` enum, parsed by a pure function, so the server only ever sees valid requests.

### Steps
1. Accept connections and spawn a task for each.
2. Read lines with a length limit. The limit must apply **while reading**, not after: a peer can send gigabytes without a newline.
3. Parse all shard commands now, as data. Answer `HELLO` and `QUIT`; the rest can answer an error for the moment.
4. Make an error type whose variants are the [reply codes](SPEC.md#error-replies). You will use it in both servers.

### Check
```bash
printf 'HELLO\r\nfly\r\n' | nc -w 2 127.0.0.1 7901
```
```text
SHARD s1
ERR SYNTAX unknown command
```

Your wording after the code may differ.

### Hints
<details>
<summary>Hint 1</summary>

[`AsyncBufReadExt::read_until`](https://docs.rs/tokio/latest/tokio/io/trait.AsyncBufReadExt.html#method.read_until) on a [`take`](https://docs.rs/tokio/latest/tokio/io/trait.AsyncReadExt.html#method.take)-limited reader bounds one line. [`LinesCodec::new_with_max_length`](https://docs.rs/tokio-util/latest/tokio_util/codec/struct.LinesCodec.html) is another way (`codec` feature); check exactly which bytes it counts.
</details>
<details>
<summary>Hint 2</summary>

`split(' ')` yields an empty token for a doubled space, where `split_whitespace` hides it. One of them is what you want.
</details>

### Pitfalls
- Closing a socket with unread input can send a reset that destroys your `ERR LINE` before the peer reads it. After writing it, shut down your write side, then discard input for a moment before closing.
- `read_line` requires UTF-8 and fails on other bytes. Those bytes deserve `ERR SYNTAX`, not a dropped connection.

### Go further
Fuzz the parser with [`cargo-fuzz`](https://rust-fuzz.github.io/book/cargo-fuzz.html).

## Stage 5: Transactions inside one shard (`shard-ops`)

### Goal
`TSET`, `TGET`, `TDEL`, `TADD`, `SCAN`, and enough of `PREPARE` and `COMMIT` to see writes appear.

### Concepts
A transaction's writes are a **private overlay** on the committed data: its own reads look there first. A deletion is a write too.

### Steps
1. Design the shard state: committed data (ordered, because of `SCAN`), and transactions by id, each with its writes and a state.
2. Give it one method that takes a request and returns a reply, no I/O.
3. Share it between connections. A single mutex around the whole state is correct and fast enough; no method needs to await while holding it.
4. Implement `--max-keys`.

### Check
```bash
cargo run -p draugr-harness -- 66 --bin /path/to/tessera --stage shard-ops
```

### Hints
<details>
<summary>Hint 1</summary>

What does a write entry need to express "deleted"? The value type you want is already in `std`.
</details>

### Pitfalls
- `TADD` with `i64::MAX` must not wrap or panic: see [`checked_add`](https://doc.rust-lang.org/std/primitive.i64.html#method.checked_add).
- `SCAN` returns only committed keys, and "after" means strictly greater.

### Go further
Make `SCAN`'s page size adjustable and check that a key written between two pages is handled sensibly.

## Stage 6: Locks that never wait (`locks`)

### Goal
A second transaction touching a written key gets `ERR CONFLICT`.

### Concepts
**Two-phase locking**: take locks as you go, release none until the end. That is what makes transactions **serializable**, meaning their result equals running them one at a time. (The "two phases" here are growing and releasing, unrelated to two-phase commit.) Waiting for a lock risks **deadlock**; refusing at once cannot deadlock, at the price of retries.

### Steps
1. Represent a lock: who shares it, or who owns it.
2. Acquire before touching data: shared for `TGET`, exclusive otherwise.
3. Handle the upgrade case.
4. Release everything a transaction holds in one place, used by every way it can end.
5. Write the truth table of (existing lock, requested lock, same transaction or not) as a unit test.

### Check
Open two terminals with `nc 127.0.0.1 7901` and reproduce the [locks example](SPEC.md#locks).

### Hints
<details>
<summary>Hint 1</summary>

An enum with two variants covers a held lock. "No lock" is the absence of the map entry, so remember to remove it.
</details>

### Pitfalls
- A transaction asking again for a lock it has must succeed, including a shared request on its own exclusive lock, which must not downgrade it.

### Go further
Implement **wait-die**: an older transaction waits, a younger one dies. Measure how many retries it saves.

## Stage 7: Prepare, commit, abort (`prepare`)

### Goal
The full [state table](SPEC.md#transactions-on-a-shard), ownership by connection, and `--txn-timeout`.

### Concepts
`YES` is a **promise**: "I will commit if you say so, whatever happens to me." A shard that has promised gives up the right to change its mind, which is why a prepared transaction has no owner and no timeout.

### Steps
1. Give each connection an identity, and record it in the transactions it starts.
2. Fill in every cell of the state table. A `match` on (state, request) makes the compiler check you left none out.
3. When a connection ends, for any reason, discard its active transactions.
4. Add the read timeout.

### Check
```bash
cargo run -p draugr-harness -- 66 --bin /path/to/tessera --stage prepare
```

### Hints
<details>
<summary>Hint 1</summary>

"For any reason" includes errors in the middle of your connection function. Clean up where that function is **called**, or in a guard's `Drop`.
</details>

### Pitfalls
- A timed-out connection must be **closed**, not only cleaned up. Otherwise its next `TSET` starts a fresh transaction with the same id, and `PREPARE` says `YES` to half the writes.
- `PENDING` sorts `1-9` before `1-10`. Strings do not.

### Go further
Add the **read-only** vote: a participant with no writes answers `PREPARE` by releasing its locks and dropping out of phase 2. Think about when that is safe.

## Stage 8: Survive a crash (`durability`)

### Goal
Kill a shard at any moment; what it promised is still true when it returns.

### Concepts
A **write-ahead log**: append what you are about to do, make it durable, then do it and answer. At start, replay the log. A successful `write` only reaches the operating system's cache; [`File::sync_data`](https://doc.rust-lang.org/std/fs/struct.File.html#method.sync_data) waits for the disk. The harness kills processes, which the cache survives, so **it cannot tell whether you sync**. A power cut can. Check this one yourself.

### Steps
1. Decide which events need a record. Then ask of each: what reply depends on it?
2. Choose a format that lets you recognize an unfinished last record. Your own tokens contain no newlines, which helps.
3. Write and sync before the reply leaves.
4. Replay at start, restoring the write locks of prepared transactions.
5. Unit test replay: a whole log, a log cut off at every byte of its last record, and damage in the middle.

### Check
```bash
cargo run -p draugr-harness -- 66 --bin /path/to/tessera --stage durability
```

### Hints
<details>
<summary>Hint 1</summary>

An active transaction needs no record at all. Everything it wrote can travel in the one record written at `PREPARE`.
</details>
<details>
<summary>Hint 2</summary>

File I/O blocks. [`tokio::task::spawn_blocking`](https://docs.rs/tokio/latest/tokio/task/fn.spawn_blocking.html), or one dedicated thread that owns the file and is sent records over a channel, keeps it off the async workers. The order of records in the log must match the order the state changed.
</details>
<details>
<summary>Hint 3</summary>

After cutting off a torn record, remove it from the file too, or the next record is appended to its remains.
</details>

### Pitfalls
- Changing memory, releasing the state lock, and then logging lets another transaction build on a change that may never reach the disk.
- A newly created file also needs its directory synced to be sure to exist after a power cut (on Unix, open the directory and `sync_all` it).
- If a write to the log fails, you no longer know what is on disk. Stop the process instead of answering.

### Go further
**Group commit**: sync once for all records that arrived while the last sync ran. Measure the difference.

## Stage 9: Route each command (`router`)

### Goal
A client talks to the router and never needs to know which shard holds what.

### Concepts
The router is a client of the shards and a server to everyone else. A single command is a tiny transaction: the machinery you write now is the one `BEGIN` uses, with one participant.

### Steps
1. At start, read or create the router's record: shards, addresses, `vnodes`, epoch ([the ring over time](SPEC.md#the-ring-over-time)). Sync it.
2. Write a type for a connection to a shard: connect, `HELLO`, check the name, then one request and reply at a time, every await under a timeout.
3. Accept clients; answer `PING`, `WHERE`, `SHARDS`, `QUIT`.
4. Run a data command: take a txid, open the connection, send the `T` command, then end the transaction as [two-phase commit](SPEC.md#two-phase-commit) says (`GET` excepted).
5. Turn every failure into the right `ERR` line. A client is never left without a reply.
6. At start, in one background task per shard: connect, `HELLO`, `PENDING`, close, retrying every `--retry-ms` until it works. There is nothing to decide yet, but the fake shards in the tests expect this call, and later stages give it its job.

For now, commit in the simplest way that sends the right messages; stages 12 to 14 make it safe.

### Check
```bash
printf 'SET judy 7\r\nWHERE judy\r\n' | nc -w 2 127.0.0.1 7900
printf 'SCAN\r\n' | nc -w 2 127.0.0.1 7902
```
```text
OK
SHARD s2
KEYS judy
```

### Hints
<details>
<summary>Hint 1</summary>

[`tokio::time::timeout`](https://docs.rs/tokio/latest/tokio/time/fn.timeout.html) wraps any future, including `TcpStream::connect`.
</details>
<details>
<summary>Hint 2</summary>

A shard's `ERR` code must reach the client unchanged. Keep it as data in your error, not as text inside a message.
</details>

### Pitfalls
- Holding a lock on the whole router while talking to a shard makes every client wait for the slowest one.

### Go further
Pool connections to shards. What must change about "close discards the transaction"?

## Stage 10: The client (`client`)

### Goal
`tessera client` turns lines on standard input into replies on standard output.

### Concepts
One line out, one line back. The client knows nothing about transactions.

### Steps
1. Connect, then loop over standard input.
2. Fail with status 1 if the router cannot be reached or goes away.

### Check
```bash
printf 'PING\nGET judy\n' | tessera client
```
```text
PONG
VALUE 7
```

### Hints
<details>
<summary>Hint 1</summary>

Reading standard input with `std` inside `spawn_blocking`, or writing this one command without async at all, are both fine. Tokio's `stdin` needs the `io-std` feature.
</details>

### Pitfalls
- A broken pipe on standard output (`tessera client | head -1`) should end the program quietly, not panic.

### Go further
Add `--retry` that repeats a whole `BEGIN`…`COMMIT` block after a conflict, with random back-off.

## Stage 11: Transactions (`transactions`)

### Goal
`BEGIN`, several commands on several shards, then `COMMIT` or `ABORT`.

### Concepts
The [client states](SPEC.md#client-states). The interesting one is **failed**: an error must not quietly drop you out of a transaction while your next commands are already on their way.

### Steps
1. Give each client session a state that owns the open transaction: its txid (once it has one) and one connection per participant.
2. Open participants lazily.
3. On any data error inside a transaction, abort everywhere immediately and move to failed.
4. `ABORT` sends `ABORT` to each participant.

### Check
```bash
cargo run -p draugr-harness -- 66 --bin /path/to/tessera --stage transactions
```

### Hints
<details>
<summary>Hint 1</summary>

An enum whose "open" variant carries the transaction makes "commit while idle" impossible to write by accident.
</details>

### Pitfalls
- Autocommit commands and `BEGIN` blocks should share the code that ends a transaction. Two copies will drift.

### Go further
Add `MGET` and run its reads on all shards at once.

## Stage 12: Two-phase commit (`two-phase`)

### Goal
The messages are exactly right: all `PREPARE`s go out together, one `NO` or silence aborts everyone.

### Concepts
Phase 1 collects votes; phase 2 announces the verdict. No shard can act alone, because only the router sees all the votes. Asking shards in turn works but makes commit time grow with the number of participants, and the harness notices.

### Steps
1. Send all `PREPARE`s concurrently and gather every answer, each under its own timeout.
2. On unanimity, send `COMMIT`s the same way. Otherwise `ABORT` on each connection that still works.
3. Give the per-shard task of stage 9 its first job. When a shard did not confirm, wake it: it lists `PENDING` and sends `ABORT` for each txid that the router is **not** in the middle of deciding.

### Check
```bash
cargo run -p draugr-harness -- 66 --bin /path/to/tessera --stage two-phase
```

To watch it by hand, play a shard with `nc -l 7902` and type the replies yourself.

### Hints
<details>
<summary>Hint 1</summary>

[`tokio::task::JoinSet`](https://docs.rs/tokio/latest/tokio/task/struct.JoinSet.html) runs tasks together and hands back their results, including the connection if the task returns it.
</details>

### Pitfalls
- After a timeout, the connection may still hold a late `YES`. Reusing it would read that as the answer to your `ABORT`.
- Returning on the first `NO` and dropping the other futures leaves shards in an unknown state.

### Go further
Add **one-phase commit** for a single participant. What can the router tell the client if the connection breaks right after it asks?

## Stage 13: The commit point (`decision`)

### Goal
Once decided, a commit reaches every participant, however long it takes.

### Concepts
Before the router's log record is durable, the transaction can still abort. After, it cannot. That single synced write turns many machines' separate state into one decision.

### Steps
1. Append and sync the commit record before the first `COMMIT` leaves. Only commits are recorded.
2. Keep the committed txids in memory too.
3. Complete the per-shard task into the **resolver** of [recovery](SPEC.md#recovery-presumed-abort): `COMMIT` what was committed, leave what is being decided, `ABORT` the rest.
4. Make sure a failed `COMMIT` wakes it, and that it tries every `--retry-ms` until it succeeds.
5. Also wake it every 30 seconds. Work out why first: a shard reads your `PREPARE`, spends a long time syncing, and you time out and ask it for `PENDING` on a new connection.

### Check
```bash
cargo run -p draugr-harness -- 66 --bin /path/to/tessera --stage decision
```

### Hints
<details>
<summary>Hint 1</summary>

[`tokio::sync::Notify`](https://docs.rs/tokio/latest/tokio/sync/struct.Notify.html) wakes a task and remembers one wake-up that arrived while it was busy.
</details>
<details>
<summary>Hint 2</summary>

The resolver runs beside live commits. It must be able to ask "is this txid being decided right now?" and "was it committed?" and get answers that are consistent with each other. Which lock makes that true?
</details>

### Pitfalls
- If the resolver sends `ABORT` for a transaction whose votes are still coming in, a committed transaction loses writes on one shard. This is the worst bug available in this program.

### Go further
Record `done` once every participant has answered, and rewrite the log without finished transactions.

## Stage 14: Recover the router (`recovery`)

### Goal
Kill the router anywhere; after a restart every shard reaches the same outcome.

### Concepts
**Presumed abort**: no commit record means abort, so aborts cost no disk write and need no record. You already wrote recovery: it is the resolver, run for every shard at start.

### Steps
1. Replay the router's log at start. Increase and sync the epoch before anything is sent.
2. Mark every shard as needing resolution, and listen without waiting.
3. Walk through [two-phase commit](SPEC.md#two-phase-commit) and, for a kill between any two lines of your code, say aloud what happens on restart.

### Check
```bash
cargo run -p draugr-harness -- 66 --bin /path/to/tessera --stage recovery
```

### Hints
<details>
<summary>Hint 1</summary>

A txid reused after a restart could match an old commit record, or an old prepared transaction on a shard. The epoch is what prevents both.
</details>

### Pitfalls
- A log you sync but replace by truncating and rewriting in place can be lost entirely. Append, or write a new file and [`rename`](https://doc.rust-lang.org/std/fs/fn.rename.html) it over the old one.

### Go further
Add `tessera indoubt`, which lists every shard's pending transactions and what the router's log says about them.

## Stage 15: Clients that leave (`disconnects`)

### Goal
A vanished client never leaves locks behind, and never half-cancels a commit.

### Concepts
**Cancellation safety**: dropping a future stops it at its last `.await`. If your commit runs inside the client's connection future, and that future is dropped by a `select!` or an abort, the commit stops between two messages.

### Steps
1. Run the commit in its own tracked task and have the session await its result.
2. When a session ends with an open transaction, abort it.
3. Give client reads the `--idle-timeout`.

### Check
```bash
cargo run -p draugr-harness -- 66 --bin /path/to/tessera --stage disconnects
```

### Hints
<details>
<summary>Hint 1</summary>

A spawned task keeps running when its `JoinHandle` is dropped. `TaskTracker` still lets shutdown wait for it.
</details>

### Pitfalls
- A write to a departed client fails. That error must not skip the clean-up that follows it.

### Go further
Make the router send `ABORT` when it notices a client has gone **while** a shard request of that client is still waiting.

## Stage 16: Add a shard (`add-shard`)

### Goal
`ADDSHARD s3 127.0.0.1:7903` moves exactly the keys `s3` now owns.

### Concepts
Consistent hashing says **which** keys move. Your transactions say **how**: deleting from one shard and writing to another is just a transfer, and two-phase commit already makes it atomic.

### Steps
1. Check the conditions in [the order given](SPEC.md#adding-a-shard).
2. Make "a shard is being added" part of the router state that sessions consult. Set it first, then wait for the count of unfinished transactions to reach zero. Counting a new transaction and looking at the flag must be one step.
3. Log the start, build the new ring beside the old one, scan and move, log the end, swap.

### Check
```bash
tessera shard --name s3 --port 7903 --data data/s3
```
```bash
printf 'ADDSHARD s3 127.0.0.1:7903\nWHERE frank\n' | tessera client
```
```text
OK 1
SHARD s3
```

The number depends on what you have stored.

### Hints
<details>
<summary>Hint 1</summary>

`Ring` has no state beyond its names, so two rings cost nothing, and "does this key move?" is one comparison.
</details>

### Pitfalls
- A move deletes keys while you page through them. Because `SCAN after` is defined by key, not position, this is safe; make sure you pass the last key you received.
- A client can start a transaction between your look at the flag and your increment of the count, unless both are one critical section.
- Every way out of the wait, including an error, must clear the flag again if nothing has been logged.

### Go further
Add `REMOVESHARD`. Which keys move, and to whom?

## Stage 17: Finish an interrupted move (`resume`)

### Goal
A move interrupted by a failure or a kill completes by itself.

### Concepts
The log record "adding `s3`" is a commitment, like the commit record. A half-moved ring cannot be served, so the only way out is forwards. Because each key moves atomically, starting the scan again is harmless.

### Steps
1. On replay, notice a start with no end.
2. First resolve every shard, the new one included; only then scan again.
3. On failure, reply, stay busy, and retry in the background. The addition must not belong to the client that asked for it.

### Check
```bash
cargo run -p draugr-harness -- 66 --bin /path/to/tessera --stage resume
```

### Hints
<details>
<summary>Hint 1</summary>

Write one function that does "wait until every shard is resolved, then move all, then record". Let the per-shard resolvers do the resolving, so each shard has only one at a time. The first attempt, a retry and a restart then differ only in who calls it.
</details>

### Pitfalls
- Resolving only the old shards leaves the new one with prepared, locked keys, and the scan moves nothing over them.

### Go further
Let reads continue during a move. Which shard do you ask, and what if the key moves between your choice and your request?

## Stage 18: Limits and shutdown (`limits`)

### Goal
Bounded everything, and a clean stop.

### Concepts
You did this in tutorial 50. The new part: a shutdown should wait for decided commits, but it does not have to, since recovery would finish them.

### Steps
1. Enforce `--max-ops` and `--max-connections`. A [`Semaphore`](https://docs.rs/tokio/latest/tokio/sync/struct.Semaphore.html) with `try_acquire_owned` counts connections.
2. On [Ctrl-C](https://docs.rs/tokio/latest/tokio/signal/fn.ctrl_c.html), stop accepting, cancel idle reads, wait for tracked commits up to `--timeout`, exit 0.
3. Write an integration test for acceptance criterion 7: several clients transfer between random accounts, retrying conflicts, while you check that the total never changes. Then do it again while killing and restarting a shard.
4. Run `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings`.

### Check
```bash
cargo run -p draugr-harness -- 66 --bin /path/to/tessera
```

### Hints
<details>
<summary>Hint 1</summary>

To read all balances at one instant, do it inside one transaction. Reading them one by one can see a transfer half done, and that is not a bug.
</details>

### Pitfalls
- `std::process::exit` skips destructors and abandons tasks. Return from `main`.
- Retrying a conflict at once, from every client, can repeat the same collision for ever. Wait a random moment.

### Go further
You have now built placement, atomic commit and recovery. The two weaknesses left, a shard or router that is down, are what replication fixes: make each shard, and the router, a replicated group as in tutorial 65, and find members with the gossip of tutorial 64.
