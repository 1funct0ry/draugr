# 63. Partitioned log broker: guide

Twenty stages. Stages 1 to 4 get requests and responses moving, 5 to 9 build the log and its three data APIs, 10 to 13 make it durable and patient, 14 and 15 write the client, 16 to 19 add consumer groups, and 20 makes it fit to run. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R5** refer to it.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new annal
```

```bash
cd annal
```

Add these dependencies to `Cargo.toml`:

```toml
[dependencies]
anyhow = "1.0.105"
clap = { version = "4.6.10", features = ["derive", "env"] }
crc32c = "0.6.9"
serde = { version = "1.0.230", features = ["derive"] }
thiserror = "2.0.24"
tokio = { version = "1.55.0", features = ["rt-multi-thread", "macros", "net", "io-util", "io-std", "time", "sync", "signal"] }
tokio-util = { version = "0.7.20", features = ["rt"] }
toml = "1.2.3"
tracing = "0.1.45"
tracing-subscriber = { version = "0.3.24", features = ["env-filter"] }
```

| Crate | Why |
|---|---|
| [`tokio`](https://docs.rs/tokio), [`tokio-util`](https://docs.rs/tokio-util) | Sockets, tasks, timers, signals, cancellation |
| [`clap`](https://docs.rs/clap) | Command line and environment variables |
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | The configuration file (stage 20) |
| [`thiserror`](https://docs.rs/thiserror), [`anyhow`](https://docs.rs/anyhow) | Errors in the library, context in the binary |
| [`tracing`](https://docs.rs/tracing), [`tracing-subscriber`](https://docs.rs/tracing-subscriber) | Diagnostics on stderr |
| [`crc32c`](https://docs.rs/crc32c) | The checksum of a record batch |

No Kafka crate: the codec, the log and the group protocol are the subject.

A shape to aim for. You do not need every file on day one.

```text
src/
  main.rs        arguments, logging, runtime, exit code
  lib.rs         declares the modules
  wire.rs        reading and writing the protocol's types
  batch.rs       record batches and records
  log.rs         one partition on disk; knows nothing of the network
  offsets.rs     committed offsets
  group.rs       the group state machine; knows nothing of bytes
  broker.rs      one request in, one response out
  server.rs      listener, framing, limits, shutdown
  client.rs      the topic, produce and consume commands
  config.rs      settings and precedence
```

Two boundaries make the rest easy. **`log.rs` and `group.rs` never see a protocol message**, so you can test them without sockets. And the handling of a request takes bytes and returns bytes, so you can test that without sockets too.

Run the harness from the Draugr repository:

```bash
cargo run -p draugr-harness -- 63 --bin /path/to/annal/target/debug/annal --stage listen
```

`--stage` runs every stage up to and including the one named. Run `cargo build` first, and these as you go:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

## Stage 1: Command line, listener and frames (`listen`)

### Goal

`annal serve` listens, reads size-prefixed requests and closes on a bad size (**R1** to **R3**).

### Concepts

- **Framing by length.** See [Framing](SPEC.md#framing). You read four bytes, decide whether to believe them, and only then allocate.
- **Subcommands**, with [`clap`'s derive](https://docs.rs/clap/latest/clap/_derive/index.html#subcommands).

### Steps

1. Declare the subcommands `serve` and `dump`, with **every** `serve` flag from the [table](SPEC.md#serve), even those that do nothing yet. The harness passes several from the first stage (`--data-dir`, `--rebalance-delay-ms`, `--min-session-timeout-ms`).
2. Bind, then log `listening on ADDRESS` with [`local_addr`](https://docs.rs/tokio/latest/tokio/net/struct.TcpListener.html#method.local_addr). Send logs to stderr.
3. Spawn a task per connection.
4. In it, read the size with [`read_exact`](https://docs.rs/tokio/latest/tokio/io/trait.AsyncReadExt.html#method.read_exact) (or notice a clean end of stream), check it against both limits, then read that many bytes. Nothing answers yet.

### Check

```bash
cargo run -p draugr-harness -- 63 --bin /path/to/annal/target/debug/annal --stage listen
```

### Hints

<details>
<summary>Hint 1</summary>

The size is signed. Convert it with `try_from` before comparing, so a negative one cannot become a huge `usize`.
</details>

<details>
<summary>Hint 2</summary>

Use `Option` for flags that the file can also set, and apply defaults yourself. If `clap` fills in a default, you cannot later tell whether the user gave the flag (stage 20).
</details>

### Pitfalls

- `read` returning fewer bytes than you asked for.
- `read_exact` treats end of stream before the first byte as an error; that one is the normal end of a connection.

### Go further

Log each connection's address in a [`tracing` span](https://docs.rs/tracing/latest/tracing/#spans).

## Stage 2: The request header and ApiVersions (`versions`)

### Goal

Answer ApiVersions, including versions you do not know (**R3** to **R6**).

### Concepts

- [Data types](SPEC.md#data-types), [Headers](SPEC.md#headers) and [ApiVersions](SPEC.md#apiversions-key-18-version-0).
- **Version negotiation.** A new client cannot know what an old server speaks, so the failure answer has to use a layout every client can read.

### Steps

1. Write a reader over a byte slice and a writer into a `Vec<u8>`. A useful shape:

```rust
pub struct Reader<'a> { /* what is left of the request */ }

impl<'a> Reader<'a> {
    pub fn int32(&mut self) -> Result<i32, Malformed> { todo!() }
    pub fn string(&mut self) -> Result<String, Malformed> { todo!() }
    pub fn array<T>(
        &mut self,
        item: impl FnMut(&mut Self) -> Result<T, Malformed>,
    ) -> Result<Vec<T>, Malformed> {
        todo!()
    }
}
```

2. Unit-test it on truncated input, negative lengths and a huge array count.
3. Keep **one** table of API keys and versions. Use it both to answer ApiVersions and to decide what to accept.
4. Parse the header, dispatch on the key, and frame the response.

### Check

With the broker running:

```bash
printf '\x00\x00\x00\x0b\x00\x12\x00\x00\x00\x00\x00\x01\x00\x01t' | nc -w 1 127.0.0.1 9092 | xxd
```

The output starts like this:

```text
00000000: 0000 0058 0000 0001 0000 0000 000d 0000  ...X............
00000010: 0003 0003 0001 0004 0004 0002 0001 0001  ................
```

Find the size, your correlation id, the error code, the count and the first entry.

### Hints

<details>
<summary>Hint 1</summary>

For ApiVersions above version 0, stop reading after the correlation id. The `client_id` that follows is in a layout you have not met.
</details>

### Pitfalls

- `Vec::with_capacity` with a count taken from the network.
- Accepting a request with bytes left over, which hides codec bugs.

### Go further

Try [`cargo fuzz`](https://rust-fuzz.github.io/book/cargo-fuzz.html) on your reader.

## Stage 3: Metadata (`metadata`)

### Goal

Tell clients which broker to talk to (**R7**).

### Concepts

- [Metadata](SPEC.md#metadata-key-3-version-4).
- **The advertised address.** Clients connect where the broker *says*, not where they first connected. Behind a proxy or in a container these differ, and getting it wrong is the classic Kafka setup problem.
- A **null** array and an **empty** one mean different things.

### Steps

1. Work out the advertised host and port once, at start-up.
2. Add Metadata to your table and handle it for a broker with no topics. An unknown topic is error 3 for now.

### Check

```bash
cargo run -p draugr-harness -- 63 --bin /path/to/annal/target/debug/annal --stage metadata
```

### Hints

<details>
<summary>Hint 1</summary>

If `--port 0` was given, only the listener knows the real port.
</details>

### Pitfalls

- Forgetting a nullable field in the response (`rack`): everything after it shifts.

### Go further

Write a test that decodes your own response with your reader and checks nothing is left over.

## Stage 4: Topics and partitions (`topics`)

### Goal

Create topics, explicitly or through Metadata (**R8** to **R10**).

### Concepts

- [CreateTopics](SPEC.md#createtopics-key-19-version-2) and [topic names](SPEC.md#topic-names).
- **A partition** is the unit of ordering and of parallelism: records are ordered within one, never across a topic.

### Steps

1. Keep topics in a structure shared by all connections. A [`BTreeMap`](https://doc.rust-lang.org/std/collections/struct.BTreeMap.html) gives you sorted listing for free.
2. Write the name check as a function of its own, with unit tests. These names will become paths.
3. Implement the error table in order, then `validate_only`.
4. Make Metadata create topics when allowed.

### Check

```bash
cargo run -p draugr-harness -- 63 --bin /path/to/annal/target/debug/annal --stage topics
```

### Hints

<details>
<summary>Hint 1</summary>

Check and insert under one lock, or two clients can both create the same topic.
</details>

### Pitfalls

- Holding a [`std::sync::MutexGuard`](https://doc.rust-lang.org/std/sync/struct.MutexGuard.html) across an `.await`. If nothing awaits while it is held, a std mutex is the right one; see [the tokio docs](https://docs.rs/tokio/latest/tokio/sync/struct.Mutex.html#which-kind-of-mutex-should-you-use).

### Go further

Add DeleteTopics. Think about what happens to a Fetch that is waiting on the deleted topic.

## Stage 5: Record batches and `dump` (`records`)

### Goal

`annal dump FILE` prints the records in a file, and survives a damaged one (**R11**, **R12**).

### Concepts

- [Record batches](SPEC.md#record-batches): a fixed header, then records made of **varints**.
- **Zig-zag encoding**: why -1 should not take ten bytes.
- **CRC-32C** and which bytes it covers. See [`crc32c`](https://docs.rs/crc32c/latest/crc32c/fn.crc32c.html).

You build the reader before the writer because the hex dump in the specification is a ready-made test.

### Steps

1. Add `varint` reading to your reader, limited to 10 bytes. Unit-test 0, -1, 1, 63, 64 and an endless one.
2. Parse the batch header. Check the lengths before you slice, then the magic, then the CRC.
3. Parse records. A record's `length` must be consumed exactly.
4. Print them. Keys and values are bytes, not necessarily text: write them with [`Write::write_all`](https://doc.rust-lang.org/std/io/trait.Write.html#method.write_all).

### Check

Put the 73-byte batch from the specification in a file and dump it:

```bash
awk '/as a client sends it/{f=1} f&&/^```text/{b=1;next} b&&/^```$/{exit} b' /path/to/draugr/tutorials/63-log-broker/SPEC.md | cut -c1-36 | xxd -r -p > one.log
```

```console
$ annal dump one.log
0	1700000000000		hello
```

### Hints

<details>
<summary>Hint 1</summary>

The last step of zig-zag decoding is a shift and an exclusive or with the sign bit's copy. Work out the table for -2 to 2 on paper first.
</details>

<details>
<summary>Hint 2</summary>

Give each record its own reader over exactly `length` bytes. Then a lying record cannot read into its neighbour.
</details>

### Pitfalls

- Indexing a slice with a length from the file: `&data[..n]` panics. Use [`get`](https://doc.rust-lang.org/std/primitive.slice.html#method.get) or `split_at_checked`.
- `println!` panics if the pipe is closed (`annal dump x | head -1`). Write with `writeln!` and handle the error.

### Go further

Print record headers too.

## Stage 6: Produce (`produce`)

### Goal

Append batches to partition logs on disk and assign offsets (**R13**, **R14**).

### Concepts

- [Produce](SPEC.md#produce-key-0-version-3) and [Storage](SPEC.md#storage).
- **Offsets are assigned by the broker**, and the CRC is arranged so that it need not be recomputed.
- **`acks`**: what the producer is promised.

### Steps

1. Give each partition a type that owns its directory and file. Suggested interface:

```rust
pub struct Log { /* directory, open file, next offset, where each batch is */ }

impl Log {
    pub fn open(dir: &Path, options: Options) -> io::Result<Log> { todo!() }
    /// Stamps the batch and appends it; returns its base offset.
    pub fn append(&mut self, batch: Vec<u8>) -> io::Result<i64> { todo!() }
}
```

2. Keep in memory, for every batch, its offsets, its place in the file and its timestamps. Stages 8 and 9 need them.
3. Open files with [`OpenOptions::append`](https://doc.rust-lang.org/std/fs/struct.OpenOptions.html#method.append).
4. Handle Produce: find the partition, append, report. Send nothing for `acks=0`.

### Check

```bash
cargo run -p draugr-harness -- 63 --bin /path/to/annal/target/debug/annal --stage produce
```

### Hints

<details>
<summary>Hint 1</summary>

One lock per partition lets producers to different partitions work in parallel. The topic map only needs to be locked long enough to clone an [`Arc`](https://doc.rust-lang.org/std/sync/struct.Arc.html) to the partition.
</details>

<details>
<summary>Hint 2</summary>

Plain file writes are short and go to the page cache, so calling `std::fs` here is reasonable. With `--flush always` they are not short; consider [`spawn_blocking`](https://docs.rs/tokio/latest/tokio/task/fn.spawn_blocking.html).
</details>

### Pitfalls

- A write that fails halfway leaves junk that later batches are appended after. Cut the file back to its old length.

### Go further

Measure records per second with `--flush never` and `always`, on your own machine.

## Stage 7: Refusing bad batches (`produce-errors`)

### Goal

Never append something you would not want to serve (**R14**, **R15**).

### Concepts

- The [table of checks](SPEC.md#produce-key-0-version-3). The order matters: it decides which code a doubly wrong batch gets.
- Errors **per partition**, inside a successful response.

### Steps

1. Write the batch check as a function from bytes to either a description of the batch or an error code. Unit-test every row of the table.
2. Reuse the header parser from stage 5.
3. Close the connection for an error under `acks=0`.

### Check

```bash
cargo run -p draugr-harness -- 63 --bin /path/to/annal/target/debug/annal --stage produce-errors
```

### Hints

<details>
<summary>Hint 1</summary>

An `enum` for the reasons, with a method giving the wire code, keeps the numbers in one place.
</details>

### Pitfalls

- Reading header fields before knowing the input is long enough to have them.

### Go further

Parse the records of uncompressed batches on produce, as Kafka does. What does it cost?

## Stage 8: Fetch (`fetch`)

### Goal

Serve whole batches from any offset (**R16** to **R18**).

### Concepts

- [Fetch](SPEC.md#fetch-key-1-version-4).
- **The high watermark**: the end of what a consumer may see. With one broker it is simply the end of the log.
- Why the broker returns whole batches, unmodified: nothing to parse, nothing to recompress.
- **Progress under limits**: the first batch is returned even if it is too big.

### Steps

1. Add a `read` to your log: offset in, bytes of whole batches out, up to a limit.
2. Find the starting batch with a binary search; [`partition_point`](https://doc.rust-lang.org/std/primitive.slice.html#method.partition_point) suits it.
3. Read at a position with [`FileExt::read_exact_at`](https://doc.rust-lang.org/std/os/unix/fs/trait.FileExt.html#method.read_exact_at) (Windows has [`seek_read`](https://doc.rust-lang.org/std/os/windows/fs/trait.FileExt.html#tymethod.seek_read)).
4. Build the response, sharing `max_bytes` between partitions. Ignore `max_wait_ms` until stage 13.

### Check

```bash
cargo run -p draugr-harness -- 63 --bin /path/to/annal/target/debug/annal --stage fetch
```

### Hints

<details>
<summary>Hint 1</summary>

Ask which batch is the first whose *end* is past the offset, not the first whose *start* is at or past it.
</details>

### Pitfalls

- Sending -1 (null) for empty records. Some clients accept it, `annal` promises length 0.

### Go further

Serve reads without holding the partition lock during the file read.

## Stage 9: ListOffsets (`list-offsets`)

### Goal

Answer "where does it start, where does it end, and where is 9 o'clock?" (**R19**).

### Concepts

- [ListOffsets](SPEC.md#listoffsets-key-2-version-1) and its two magic timestamps.
- Timestamps are set by producers, so they need not increase.

### Steps

1. Use your in-memory index for all three questions.

### Check

```bash
cargo run -p draugr-harness -- 63 --bin /path/to/annal/target/debug/annal --stage list-offsets
```

### Hints

<details>
<summary>Hint 1</summary>

Since timestamps may go backwards, a binary search over them is wrong. Search in offset order for the first batch that reaches the time.
</details>

### Pitfalls

- An empty log: earliest and latest are both the next offset.

### Go further

Return the exact record, parsing the batch you found.

## Stage 10: Restart (`durability`)

### Goal

Stop with Ctrl-C, start again, and find everything there (**R20**).

### Concepts

- **The directory is the database.** Topics, partition counts and next offsets are all derived from what is on disk.
- **Graceful shutdown** (**R25**): [`ctrl_c`](https://docs.rs/tokio/latest/tokio/signal/fn.ctrl_c.html), a [`CancellationToken`](https://docs.rs/tokio-util/latest/tokio_util/sync/struct.CancellationToken.html) and a [`TaskTracker`](https://docs.rs/tokio-util/latest/tokio_util/task/task_tracker/struct.TaskTracker.html).

### Steps

1. On start, list the data directory, split each name at its **last** `-`, and open each log.
2. Opening a log reads its segment and rebuilds the index and next offset.
3. Handle Ctrl-C: stop accepting, cancel, wait with a deadline, exit 0.

### Check

```bash
cargo run -p draugr-harness -- 63 --bin /path/to/annal/target/debug/annal --stage durability
```

### Hints

<details>
<summary>Hint 1</summary>

[`str::rsplit_once`](https://doc.rust-lang.org/std/primitive.str.html#method.rsplit_once).
</details>

<details>
<summary>Hint 2</summary>

Create the Ctrl-C future before you log `listening`, or an early signal kills the process the ordinary way.
</details>

### Pitfalls

- Stray files in the data directory: skip them, do not fail.

### Go further

Take a lock on the data directory so two brokers cannot use it at once ([`File::try_lock`](https://doc.rust-lang.org/std/fs/struct.File.html#method.try_lock), Rust 1.89).

## Stage 11: Segments and retention (`segments`)

### Goal

Split logs into segments and delete old ones (**R21**, **R22**).

### Concepts

- [Storage](SPEC.md#storage). **You cannot cheaply delete the start of a file**, but you can delete a whole file. That is why logs are segmented.

### Steps

1. Turn your one file into a list of segments, each with its base offset and index.
2. Roll before an append that would overflow; apply retention after it.
3. Let `read` continue from one segment into the next.
4. Load segments in **numeric** order of their names.

### Check

```bash
cargo run -p draugr-harness -- 63 --bin /path/to/annal/target/debug/annal --stage segments
```

### Hints

<details>
<summary>Hint 1</summary>

Format the name with a width and zero padding: `{:020}`.
</details>

### Pitfalls

- [`read_dir`](https://doc.rust-lang.org/std/fs/fn.read_dir.html) returns entries in no particular order.

### Go further

Add retention by age, using each segment's largest timestamp.

## Stage 12: Recovery (`recovery`)

### Goal

Start correctly after a crash in the middle of a write (**R23**).

### Concepts

- **Torn writes.** A power cut can leave half a batch, garbage or zeros at the end of a file.
- **Trust nothing you have not checked**, and keep the longest prefix that passes.

### Steps

1. While loading, check each batch: complete, magic, CRC, expected offset.
2. At the first failure, truncate with [`set_len`](https://doc.rust-lang.org/std/fs/struct.File.html#method.set_len), delete later segments, warn.

### Check

Append junk to a segment of a stopped broker, then look at it:

```console
$ annal dump annal-data/orders-2/00000000000000000000.log
0	1798345644046	carol	lamp
error: corrupt batch at byte 77
```

(Your timestamp will differ.) Start the broker: it logs a warning that names the file and position 77, and the dump is clean afterwards.

### Hints

<details>
<summary>Hint 1</summary>

A run of zeros parses as a batch of length 12. Your minimum-length check catches it, and it must come before anything that relies on the length.
</details>

### Pitfalls

- A loop that does not advance when a batch claims a length of zero.

### Go further

When a new file is created, sync its directory too. When would the file be lost if you did not?

## Stage 13: Long polling (`long-poll`)

### Goal

A Fetch at the end of the log waits for data (**R24**, **R25**).

### Concepts

- **Long polling**: low latency without busy loops. [Fetch: waiting](SPEC.md#fetch-key-1-version-4).
- Waking waiters: [`watch`](https://docs.rs/tokio/latest/tokio/sync/watch/index.html) or [`Notify`](https://docs.rs/tokio/latest/tokio/sync/struct.Notify.html).
- **The lost wake-up.** If data arrives between your check and your wait, you must still hear of it.

### Steps

1. Give the broker a way to announce "something was appended".
2. In Fetch: take note of the announcement state, collect, and if that is not enough, wait for a new announcement, the deadline or shutdown, then collect again.
3. Release every partition lock before waiting.

### Check

```bash
cargo run -p draugr-harness -- 63 --bin /path/to/annal/target/debug/annal --stage long-poll
```

### Hints

<details>
<summary>Hint 1</summary>

Subscribe to the channel **before** you look at the logs. A `watch` receiver remembers that a value changed since it last looked; `notify_waiters` does not.
</details>

<details>
<summary>Hint 2</summary>

Compute one deadline as an [`Instant`](https://docs.rs/tokio/latest/tokio/time/struct.Instant.html) and use [`sleep_until`](https://docs.rs/tokio/latest/tokio/time/fn.sleep_until.html), so that each wake-up does not restart the clock.
</details>

### Pitfalls

- Counting the idle timeout while a request is being held.

### Go further

Wake only the fetches that are waiting on the partition that changed.

## Stage 14: The client: topics and produce (`producer`)

### Goal

`annal topic create`, `topic list` and `produce` (**R26** to **R29**).

### Concepts

- [Client commands](SPEC.md#client-commands).
- **Correlation ids** match answers to questions.
- **Key partitioning**: records with one key go to one partition, so they stay in order.

### Steps

1. Write a `Client` that connects, and one method that sends a request and returns the response body, with timeouts.
2. Reuse your writer and reader, now from the other side.
3. Add a batch **builder**: the mirror of stage 5. Test it by parsing what it builds.
4. Read standard input line by line with [`AsyncBufReadExt::split`](https://docs.rs/tokio/latest/tokio/io/trait.AsyncBufReadExt.html#method.split), which does not require UTF-8.

### Check

Start the broker, then:

```console
$ annal topic create orders --partitions 3
created orders
$ annal topic list
orders 3
$ printf 'alice:book\nbob:pen\ncarol:lamp\nalice:mug\n' | annal produce orders --key-separator :
1 0
0 0
2 0
1 1
$ annal topic create orders
error: orders: TOPIC_ALREADY_EXISTS (36)
```

### Hints

<details>
<summary>Hint 1</summary>

The server's response size needs a limit too: a client should not allocate 2 GiB because it was told to.
</details>

### Pitfalls

- Indexing into a response array that the server left empty.

### Go further

Send many records in one batch, flushing on a count or after a few milliseconds.

## Stage 15: The client: consume (`consumer`)

### Goal

`annal consume` reads a partition and can follow it (**R30**, **R31**).

### Concepts

- [`consume`](SPEC.md#client-commands). A consumer keeps its own position; the broker does not move it.
- A Fetch may return records **before** the one asked for.

### Steps

1. Find the starting offset.
2. Loop: fetch, parse every batch in the response, print, advance.
3. Stop at the high watermark unless following. Stop cleanly on Ctrl-C.

### Check

```console
$ annal consume orders --partition 1 --print-meta
1	0	alice	book
1	1	alice	mug
$ annal consume orders --partition 0 --offset 99
error: orders: OFFSET_OUT_OF_RANGE (1)
```

In one terminal run `annal consume orders --follow`, and produce to partition 0 from another.

### Hints

<details>
<summary>Hint 1</summary>

The client's read timeout for a Fetch must be longer than `max_wait_ms`.
</details>

### Pitfalls

- Flushing: output through a pipe is buffered, so `--follow` must flush after each response.

### Go further

`--partition all`, with one Fetch for every partition.

## Stage 16: Committed offsets (`offsets`)

### Goal

FindCoordinator, OffsetCommit, OffsetFetch and `consume --group` (**R32** to **R35**).

### Concepts

- [OffsetCommit](SPEC.md#offsetcommit-key-8-version-2), [OffsetFetch](SPEC.md#offsetfetch-key-9-version-1), [FindCoordinator](SPEC.md#findcoordinator-key-10-version-0).
- **At least once.** Commit after processing and a crash repeats records; commit before and it loses them.
- A store of your own design that survives a crash. You have just learned how.

### Steps

1. Choose a file format for commits. It must hold any group name and any metadata, and tolerate a torn last entry.
2. Load it at start into a map; write before you answer.
3. Add the three APIs. There are no members yet, so only the "not a member" rows of the error table apply.
4. Add `--group` to the client.

### Check

```console
$ annal consume orders --partition 2 --group billing
lamp
$ annal consume orders --partition 2 --group billing
$
```

### Hints

<details>
<summary>Hint 1</summary>

An append-only file where the latest entry for a key wins needs no rewriting. Length, body and checksum make a torn entry obvious.
</details>

<details>
<summary>Hint 2</summary>

A line of text per commit breaks on a group name containing a newline. Length-prefix the fields.
</details>

### Pitfalls

- Truncating to the wrong place on load and losing good entries: restart **twice** in your test.

### Go further

**Compact** the file when it has grown far larger than the map: write a new one and [`rename`](https://doc.rust-lang.org/std/fs/fn.rename.html) it over the old.

## Stage 17: Joining a group (`join`)

### Goal

One member can join, sync and heartbeat (**R36** to **R40**).

### Concepts

- [Consumer groups](SPEC.md#consumer-groups): states, generations, leader.
- **The broker coordinates but does not assign.** New strategies need no broker upgrade.
- **Holding a response**: a [`oneshot`](https://docs.rs/tokio/latest/tokio/sync/oneshot/index.html) channel whose sender lives in the group.

### Steps

1. Draw the state table on paper first, with a row for each request in each state.
2. Write the group logic as synchronous methods over plain data. They either answer now or hand back a receiver:

```rust
pub enum Reply<T> {
    Now(T),
    Later(oneshot::Receiver<T>),
}
```

3. Share it behind a mutex. Await the receiver only after releasing the lock, and also watch for shutdown.
4. Drive the delays from a task that wakes often and asks the groups what is due.
5. Implement JoinGroup, SyncGroup, Heartbeat and the generation check in OffsetCommit.

### Check

```bash
cargo run -p draugr-harness -- 63 --bin /path/to/annal/target/debug/annal --stage join
```

### Hints

<details>
<summary>Hint 1</summary>

Let each member hold `Option<oneshot::Sender<...>>`. "Has this member joined this round?" is then just `is_some()`.
</details>

<details>
<summary>Hint 2</summary>

One function that completes the round *if* it is ready, called after every change, is easier to get right than completion logic in several places.
</details>

<details>
<summary>Hint 3</summary>

Pass the current time in as a parameter, and you can unit-test timeouts without sleeping.
</details>

### Pitfalls

- `send` on a oneshot fails when the connection has gone. That is normal; ignore it.

### Go further

Make the group coordinator a task that owns all groups and receives commands on an [`mpsc`](https://docs.rs/tokio/latest/tokio/sync/mpsc/index.html) channel. Compare the two designs.

## Stage 18: Rebalancing (`rebalance`)

### Goal

A second member changes the generation and both get their share (**R41** to **R43**).

### Concepts

- [Group states](SPEC.md#group-states). The `REBALANCE_IN_PROGRESS` answer to a heartbeat is how the broker recalls members it cannot otherwise contact.

### Steps

1. Start a round when membership or a subscription changes.
2. Release held SyncGroups with error 27 when you do.
3. Hold followers' SyncGroups until the leader's arrives.
4. Answer an unchanged follower at once.

### Check

```bash
cargo run -p draugr-harness -- 63 --bin /path/to/annal/target/debug/annal --stage rebalance
```

### Hints

<details>
<summary>Hint 1</summary>

The second JoinGroup of a member already in the round is a replacement, not a new member.
</details>

### Pitfalls

- Sending the member list to followers.
- Starting the round's deadline afresh each time another member arrives.

### Go further

Log every state change with the group, generation and reason. You will want it in stage 19.

## Stage 19: Leaving and expiry (`expiry`)

### Goal

Members that leave or fall silent are replaced (**R44**, **R45**).

### Concepts

- [Sessions](SPEC.md#sessions). A closed connection is not a departure; only time or a LeaveGroup is.
- Failure detection by timeout cannot tell a dead member from a slow one. Generations make the slow one's commits harmless.

### Steps

1. Give each member a deadline and refresh it on the right requests.
2. Exempt members whose response you are holding.
3. Remove the silent ones from your periodic task; drop those that miss a round.

### Check

```bash
cargo run -p draugr-harness -- 63 --bin /path/to/annal/target/debug/annal --stage expiry
```

### Hints

<details>
<summary>Hint 1</summary>

Leave and expiry do the same thing. Write it once.
</details>

### Pitfalls

- Restarting the deadline of a held member only when it was held, not when it is answered.

### Go further

Forget empty groups that have committed nothing, so `--max-groups` cannot be filled for ever.

## Stage 20: Configuration and limits (`production`)

### Goal

A broker you can leave running (**R46** to **R48**, **R25**).

### Concepts

- **Precedence**: flags, environment, file, defaults.
- **Every resource a client controls has a limit.**

### Steps

1. Read the TOML file with `serde`'s [`deny_unknown_fields`](https://serde.rs/container-attrs.html#deny_unknown_fields), merge, then validate the merged result. Errors are status 2.
2. Limit connections with a [`Semaphore`](https://docs.rs/tokio/latest/tokio/sync/struct.Semaphore.html).
3. Add [`timeout`](https://docs.rs/tokio/latest/tokio/time/fn.timeout.html) for the idle wait, the rest of a started request, and each write.
4. Enforce the group and topic limits.
5. Check that Ctrl-C ends held Fetch, JoinGroup and SyncGroup requests.

### Check

Run the whole harness:

```bash
cargo run -p draugr-harness -- 63 --bin /path/to/annal/target/debug/annal
```

### Hints

<details>
<summary>Hint 1</summary>

`toml::from_str` and `clap` cover types. Ranges are yours: check them in one place, after merging.
</details>

### Pitfalls

- A `listener.accept` error (too many open files) in a tight loop.

### Go further

Point a real client at your broker: any Kafka client library, or a command-line client if you have one. Create a topic, produce to it, and consume it with two members of one group, then stop one. With a Java producer, set `enable.idempotence=false`.

## Where next

You have the heart of a streaming platform on one machine. The next tutorials give up "one machine": [64](https://github.com/1funct0ry/draugr/blob/main/ROADMAP.md) detects which nodes are alive, and 65 replicates a log with Raft so that losing a node loses nothing.
