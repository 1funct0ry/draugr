# 36. Memcached clone: guide

Sixteen stages. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R6** refer to it.

The first six stages make a threaded server that stores and returns data. The next five give it compare-and-swap, counters and time. The last five bound it, report on it and finish it.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new magpie
```

```bash
cd magpie
```

Add these dependencies to `Cargo.toml`:

```toml
[dependencies]
anyhow = "1.0.105"
clap = { version = "4.6.10", features = ["derive", "env"] }
ctrlc = { version = "3.5.4", features = ["termination"] }
env_logger = "0.11.13"
log = "0.4.35"
serde = { version = "1.0.230", features = ["derive"] }
thiserror = "2.0.24"
toml = "1.2.3"
```

| Crate | Why |
|---|---|
| [`clap`](https://docs.rs/clap) | Command line parsing; its `env` feature reads environment variables too |
| [`thiserror`](https://docs.rs/thiserror), [`anyhow`](https://docs.rs/anyhow) | Error types in the library, context in the binary |
| [`log`](https://docs.rs/log), [`env_logger`](https://docs.rs/env_logger) | Diagnostics, on stderr |
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | The configuration file (stage 16) |
| [`ctrlc`](https://docs.rs/ctrlc) | Running your code on Ctrl-C (stage 16) |

Do not add a memcached or LRU crate: they are the lesson.

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs        parse arguments, set up logging, call the library, choose the exit code
  lib.rs         declares the modules
  command.rs     a command line into a value; no sockets
  cache.rs       items, expiry, eviction, counters; no sockets, no clock of its own
  server.rs      listening, connections, shutdown
  session.rs     one connection: read, run, reply
  config.rs      the configuration file and precedence
```

Two rules will save you a rewrite:

- **`cache.rs` never reads a clock.** Every operation that cares about time takes "now" as an argument. Then a unit test can make an item a month old without sleeping.
- **`command.rs` never touches a socket.** It turns bytes into a command or an error, and unit tests can throw any bytes at it.

To run the harness, stay in the Draugr repository and point it at your binary:

```bash
cargo run -p draugr-harness -- 36 --bin /path/to/magpie/target/debug/magpie --stage listen
```

`--stage` runs every stage up to and including the one named, so earlier work stays checked. Run `cargo build` in your project first.

Run these in your project as you go, not only at the end:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

## Stage 1: Listen and answer the simplest commands (`listen`)

### Goal

`magpie` listens, reads command lines, and answers `version`, `verbosity`, `quit` and everything it does not know (**R1**, **R2**, **R19**, part of **R13**).

### Concepts

- **A line protocol.** [Framing](SPEC.md#framing) says where a command line ends. TCP does not keep your writes apart, so you have to find the end yourself.
- **Bytes, not `String`.** Keys and values need not be UTF-8. Work with `&[u8]` from the first day.
- **Parse, then act.** A command that has become an `enum` value can be tested and matched; a list of words cannot.

### Steps

1. Define the command line with `clap`'s derive. Take `--host` and `--port` now, and the other flags from [Command line](SPEC.md#command-line) with their ranges.
2. Bind, log the address you actually got, and accept connections. Make a failed bind exit with status 1, naming the address.
3. Read a line at a time from the connection. Strip the ending.
4. Split it into words on runs of spaces and turn it into a command or an error.
5. Write the reply. Handle one connection at a time for now.

### Check

```bash
cargo run
```

In another terminal:

```bash
printf 'version\r\nhello\r\nverbosity 1\r\nquit\r\n' | nc 127.0.0.1 11211
```

```text
VERSION 0.1.0
ERROR
OK
```

Then:

```bash
cargo run -p draugr-harness -- 36 --bin /path/to/magpie/target/debug/magpie --stage listen
```

### Hints

<details>
<summary>Hint 1</summary>

[`BufReader`](https://doc.rust-lang.org/std/io/struct.BufReader.html) with [`BufRead::read_until`](https://doc.rust-lang.org/std/io/trait.BufRead.html#method.read_until) reads up to a delimiter. Wrapping the reader in [`Read::take`](https://doc.rust-lang.org/std/io/trait.Read.html#method.take) bounds how much one call may collect; you will need that in stage 3.
</details>

<details>
<summary>Hint 2</summary>

[`slice::split`](https://doc.rust-lang.org/std/primitive.slice.html#method.split) on a byte slice gives empty pieces between two spaces. Think about what to do with those.
</details>

### Pitfalls

- A bare `\n` must work too.
- An empty line is a command: an unknown one.
- `read_until` returning zero bytes means the client has gone.

### Go further

Run `clap` with a wrong value and read what it prints. Improve the help text of every flag.

## Stage 2: Set and get (`store`)

### Goal

`set` stores a value with its flags, and `get` of one key returns it (**R3**).

### Concepts

- **Two kinds of data on one connection**: lines you search for an end, and blocks you count. See [Message format](SPEC.md#message-format).
- **One reader.** If you read lines through a buffer, the block's bytes may already be in it. Read the block through the same reader.

### Steps

1. Parse `set` with its five words, and `get` with one key. Check keys, `flags`, `exptime` and `bytes` as the [grammar](SPEC.md#message-format) says. Keep `exptime` for stage 9.
2. After a `set` line, read exactly `bytes` + 2 bytes.
3. Keep a map from key to item inside your connection loop's owner. One connection at a time still.
4. Answer `get` with the `VALUE` line, the value and `END`. Collect a reply and write it in one go.

### Check

```bash
printf 'set greeting 5 0 5\r\nhello\r\nget greeting\r\nget nothing\r\n' | nc 127.0.0.1 11211
```

```text
STORED
VALUE greeting 5 5
hello
END
END
```

`nc` stays open afterwards; press Ctrl-C. Then run the harness with `--stage store`.

### Hints

<details>
<summary>Hint 1</summary>

[`Read::read_exact`](https://doc.rust-lang.org/std/io/trait.Read.html#method.read_exact) on the `BufReader` takes buffered bytes first, then reads more.
</details>

<details>
<summary>Hint 2</summary>

Parsing digits yourself is not needed: [`str::parse`](https://doc.rust-lang.org/std/primitive.str.html#method.parse) checks ranges. But look at what it accepts before a number that your grammar does not.
</details>

### Pitfalls

- Holding the value in a `String`.
- Writing the reply in many tiny `write` calls, which is slow over TCP.

### Go further

Write unit tests for the parser with every boundary in the grammar.

## Stage 3: Data blocks and awkward delivery (`framing`)

### Goal

Any bytes survive, pieces may arrive in any sizes, and a bad command does not make the server lose its place (**R14**, **R15**, **R16**).

### Concepts

- **Staying in step.** Once a line announces data, those bytes are not commands, even if the line was wrong. Read [Errors in storage commands](SPEC.md#errors-in-storage-commands) carefully: the order of checks is the point.
- **Swallowing** means reading and discarding, in small pieces.
- **When you cannot recover, close.** If the length itself is unreadable there is no safe place to resume. Guessing lets a value be run as commands.

### Steps

1. Check the two bytes after the block.
2. Make your parser report, for a bad storage line, whether it still knows the length. Swallow when it does; close when it does not.
3. Enforce the line limit without collecting more than the limit.
4. Make sure a client that leaves in the middle of a block stores nothing.

### Check

```bash
printf 'set a x 0 3\r\nabc\r\nset a 0 0 5\r\nhello!!\r\nget a\r\n' | nc 127.0.0.1 11211
```

```text
CLIENT_ERROR bad command line format
CLIENT_ERROR bad data chunk
ERROR
END
```

Run the harness with `--stage framing`.

### Hints

<details>
<summary>Hint 1</summary>

[`std::io::copy`](https://doc.rust-lang.org/std/io/fn.copy.html) from a [`take`](https://doc.rust-lang.org/std/io/trait.Read.html#method.take) into [`std::io::sink`](https://doc.rust-lang.org/std/io/fn.sink.html) discards any amount with a small buffer. It returns how much it moved; check it.
</details>

<details>
<summary>Hint 2</summary>

A limited line read that stops without a newline means one of two things: the limit was reached, or the connection ended. Tell them apart by the length.
</details>

### Pitfalls

- Allocating `bytes` + 2 before you have checked `bytes`. A client can name two billion.
- Closing right after an error while unread input is waiting, which can reset the connection and lose your reply.

### Go further

Write a test that feeds your session logic a reader that returns one byte per call.

## Stage 4: Many clients, one cache (`shared`)

### Goal

Connections are served at the same time and see the same items (**R20**).

### Concepts

- **Thread per connection**, with the cache behind a lock.
- **Never hold a lock while doing I/O.** One slow client would stop everyone. Read the whole command, lock, act, unlock, then write.

### Steps

1. Move the map into a `Cache` type in `cache.rs`, with one method per operation.
2. Share it between threads and start a thread per accepted connection.
3. Check every place a lock is taken: what happens between taking it and releasing it?

### Check

Open two `nc 127.0.0.1 11211` terminals. In the first, type `set slow 0 0 10` and stop. In the second, `set` and `get` another key: it must answer at once. Then run the harness with `--stage shared`.

### Hints

<details>
<summary>Hint 1</summary>

[`Arc`](https://doc.rust-lang.org/std/sync/struct.Arc.html) and [`Mutex`](https://doc.rust-lang.org/std/sync/struct.Mutex.html) are enough. A [`RwLock`](https://doc.rust-lang.org/std/sync/struct.RwLock.html) helps less than you might think: from stage 13 a `get` changes the cache too.
</details>

<details>
<summary>Hint 2</summary>

A value you hand out could be an [`Arc<[u8]>`](https://doc.rust-lang.org/std/sync/struct.Arc.html). Cloning it copies a pointer, not a megabyte.
</details>

### Pitfalls

- A `MutexGuard` kept alive by a `match` or `if let` on an expression that locks. Know when temporaries are dropped.
- `unwrap` on `lock()`. Decide what a poisoned lock means for you.

## Stage 5: `add`, `replace`, `append`, `prepend` (`conditions`)

### Goal

The other storage commands work, and `get` takes many keys (**R4**, **R5**, **R3**).

### Concepts

- **Check and act in one step.** "Is the key there?" and "store it" under two separate locks is a race. One lock, both.
- **Six commands, one shape.** They share the line format and differ only in what the cache does.

### Steps

1. Represent which storage command it was, so that one parse path and one reading path serve all of them.
2. Implement each condition as one cache operation.
3. Give `get` a list of keys. Look them all up under one lock, then write without it.

### Check

```bash
printf 'add k 0 0 1\r\na\r\nadd k 0 0 1\r\nb\r\nappend k 0 0 1\r\nc\r\nprepend k 0 0 1\r\nz\r\nget k missing k\r\n' | nc 127.0.0.1 11211
```

```text
STORED
NOT_STORED
STORED
STORED
VALUE k 0 3
zac
VALUE k 0 3
zac
END
```

Run the harness with `--stage conditions`.

### Hints

<details>
<summary>Hint 1</summary>

The [`Entry`](https://doc.rust-lang.org/std/collections/hash_map/enum.Entry.html) API looks a key up once for "only if present" and "only if absent".
</details>

### Pitfalls

- `append` replacing the flags or expiry. It must keep the old ones.

## Stage 6: `delete` and `noreply` (`delete`)

### Goal

Items can be removed, and a client can ask for silence (**R7**, **R12**).

### Concepts

- **`noreply` saves round trips**, at the price of never learning about failures.
- **Silence is a property of the command**, not of each reply. Decide it in one place.

### Steps

1. Add `delete`.
2. Accept `noreply` where [the table](SPEC.md#commands-and-replies) allows it.
3. Send every reply, success or error, through one point that knows whether to speak.

### Check

```bash
printf 'set a 0 0 1 noreply\r\nx\r\ndelete a\r\ndelete a\r\ndelete a noreply\r\nversion\r\n' | nc 127.0.0.1 11211
```

```text
DELETED
NOT_FOUND
VERSION 0.1.0
```

Run the harness with `--stage delete`.

### Hints

<details>
<summary>Hint 1</summary>

If your parser returns errors, the error needs to carry whether the line asked for silence.
</details>

### Pitfalls

- A key that happens to be spelled `noreply`. Only its position makes the word special.

## Stage 7: Compare and swap (`cas`)

### Goal

`gets` shows each item's `unique`, and `cas` stores only if it is unchanged (**R6**).

### Concepts

- **The lost update.** Two clients read 5, both write 6, one increment is gone.
- **Optimistic concurrency.** Instead of locking while the client thinks, you let it try and tell it if it was too late. It then reads again and retries.
- **Why a global counter.** If each item counted its own versions, a key deleted and created again could repeat an old number, and a stale `cas` would succeed. This is a form of the **ABA problem**.

### Steps

1. Give the cache a counter and every item the number it was given. Follow [the numbering rules](SPEC.md#compare-and-swap-cas) exactly: the tests depend on them.
2. Add `gets` and `cas`.
3. Make the compare and the store one operation under one lock.

### Check

Run the session under [Compare and swap](SPEC.md#compare-and-swap-cas) against a freshly started server, then the harness with `--stage cas`.

### Hints

<details>
<summary>Hint 1</summary>

The counter lives inside the data the lock protects. Then it needs no atomic of its own.
</details>

### Pitfalls

- Using up a number for a command that was refused.

### Go further

Write a client loop that uses `gets` and `cas` to add an item to a comma-separated list, and run several at once.

## Stage 8: `incr` and `decr` (`counters`)

### Goal

The server counts, atomically (**R8**).

### Concepts

- **Wrapping and saturating arithmetic.** The two directions behave differently at their ends.
- **Atomic by the server.** `incr` needs no retry loop, because the read and the write happen under one lock.

### Steps

1. Parse the command and its `delta`.
2. Read the stored value as a number by the rules in [Counting](SPEC.md#counting-incr-decr).
3. Store the result and give the item a new `unique`, keeping flags and expiry.

### Check

```bash
printf 'set n 0 0 2\r\n10\r\nincr n 5\r\ndecr n 99\r\nincr n x\r\n' | nc 127.0.0.1 11211
```

```text
STORED
15
0
CLIENT_ERROR invalid numeric delta argument
```

Run the harness with `--stage counters`.

### Hints

<details>
<summary>Hint 1</summary>

Look at [`u64::wrapping_add`](https://doc.rust-lang.org/std/primitive.u64.html#method.wrapping_add) and [`u64::saturating_sub`](https://doc.rust-lang.org/std/primitive.u64.html#method.saturating_sub).
</details>

<details>
<summary>Hint 2</summary>

`"+5".parse::<u64>()` succeeds. Your rules say it is not a number.
</details>

## Stage 9: Items that expire (`expiry`)

### Goal

`exptime` is honoured (**R9**).

### Concepts

- **Two clocks.** [`Instant`](https://doc.rust-lang.org/std/time/struct.Instant.html) only moves forward; [`SystemTime`](https://doc.rust-lang.org/std/time/struct.SystemTime.html) is the calendar, and someone can set it. A lifetime belongs to the first. A client's Unix time has to be turned into a deadline with the help of the second.
- **Lazy expiry.** You do not need a timer per item. An item that has expired only has to look absent when someone asks; remove it then.

### Steps

1. Turn `exptime` into "never" or a deadline, in one function that takes both clocks' "now" as arguments. Test it.
2. Pass "now" into every cache operation.
3. Put the "is it there and alive?" question in one place, and use it from every operation.

### Check

```bash
(printf 'set k 0 2 1\r\nv\r\nget k\r\n'; sleep 3; printf 'get k\r\n') | nc 127.0.0.1 11211
```

```text
STORED
VALUE k 0 1
v
END
END
```

Run the harness with `--stage expiry`.

### Hints

<details>
<summary>Hint 1</summary>

[`Option<Instant>`](https://doc.rust-lang.org/std/option/) can stand for "never or a deadline". For times that are already past, any deadline that is not after "now" will do.
</details>

<details>
<summary>Hint 2</summary>

`Instant + Duration` can overflow for absurd times. [`checked_add`](https://doc.rust-lang.org/std/time/struct.Instant.html#method.checked_add) does not panic.
</details>

### Pitfalls

- One operation that forgets to check. `add` on an expired key must succeed; `incr` must say `NOT_FOUND`.

### Go further

Memory held by expired items that nobody asks for comes back only through eviction. memcached has a background "crawler". How often could you sweep without holding the lock for long?

## Stage 10: `touch`, `gat` and `gats` (`touch`)

### Goal

A client can extend a life without sending the value again (**R10**).

### Concepts

- **Sliding expiry**: a session stays alive as long as it is used.

### Steps

1. Add `touch`.
2. Add `gat` and `gats`. Note where their `exptime` sits in the line.
3. Reuse your retrieval path; only the effect on the item differs.

### Check

Run the sessions under [Expiry](SPEC.md#expiry-exptime-touch-gat-gats), then the harness with `--stage touch`.

### Pitfalls

- Giving the item a new `unique` on `touch`. The value did not change.

## Stage 11: `flush_all` (`flush`)

### Goal

The whole cache can be emptied, now or later (**R11**).

### Concepts

- **Cache stampede.** Emptying many servers at once sends every request to the database. A delay lets an operator stagger them.
- **A deferred action without a timer.** A flush that is due only has to have happened before anyone can tell. You can carry it out just before the next command runs.

### Steps

1. Add the immediate form.
2. Store at most one waiting deadline in the cache.
3. At one place that every operation passes through, carry out a flush that is due, before anything else.

### Check

```bash
(printf 'set a 0 0 1\r\nx\r\nflush_all 1\r\nget a\r\n'; sleep 2; printf 'get a\r\n') | nc 127.0.0.1 11211
```

```text
STORED
OK
VALUE a 0 1
x
END
END
```

Run the harness with `--stage flush`.

### Hints

<details>
<summary>Hint 1</summary>

The delay is read like an `exptime`, except that `0` means now. Your function from stage 9 gets you most of the way.
</details>

### Pitfalls

- Carrying out a due flush *after* the store that triggered the check.

## Stage 12: The largest value (`size`)

### Goal

Values over `max_item_size` are refused without being held in memory (**R14**).

### Concepts

- **Bound every input.** The client names the length; you decide whether to believe it.
- **Stale data is worse than no data.** See why a refused `set` removes the old item.

### Steps

1. Pass the limit to the code that reads blocks. Check it before allocating.
2. Swallow and answer. For `set`, remove the key.
3. Check the length `append` and `prepend` would produce, inside the cache.

### Check

```bash
cargo run -- --max-item-size 20
```

```bash
printf 'set k 0 0 3\r\nold\r\nset k 0 0 21\r\naaaaaaaaaaaaaaaaaaaaa\r\nget k\r\n' | nc 127.0.0.1 11211
```

```text
STORED
SERVER_ERROR object too large for cache
END
```

Run the harness with `--stage size`.

### Pitfalls

- A check against `max_item_size` that forgets the joined length of `append`.

## Stage 13: Evict the least recently used (`evict`)

### Goal

The cache stays within `max_bytes`, and keeps what was used most recently (**R17**).

### Concepts

- **Recency as a prediction.** What was asked for lately is likely to be asked for again.
- **Two questions, two structures.** You must find an item by key, and you must find the oldest item. A hash map answers the first only. Something else has to keep the order, and both must agree.
- **A linked list in safe Rust.** The classic answer is a hash map into a doubly linked list. Nodes that point at each other fight the borrow checker; nodes kept in a `Vec` that refer to each other by **index** do not. A simpler answer is an ordered map keyed by a number that grows with every use. Compare their costs.

### Steps

1. Keep the running total of [sizes](SPEC.md#size-and-eviction). Change it in as few places as you can: ideally one that inserts and one that removes.
2. Record every use listed in the specification, and nothing else.
3. Before an item goes in or grows, remove old ones until it fits. Take care that the one you are changing cannot be chosen.
4. Require `max_bytes` to hold the largest item, and make a unit test for the eviction order.

### Check

```bash
cargo run -- --max-bytes 400 --max-item-size 20
```

Store `a` to `e`, each with 10 bytes, read `a`, store `f`, and then `get a b c d e f`. Only `b` is missing. Then run the harness with `--stage evict`.

### Hints

<details>
<summary>Hint 1</summary>

[`BTreeMap`](https://doc.rust-lang.org/std/collections/struct.BTreeMap.html) keeps its keys sorted, and [`pop_first`](https://doc.rust-lang.org/std/collections/struct.BTreeMap.html#method.pop_first) takes the smallest.
</details>

<details>
<summary>Hint 2</summary>

Taking an item out, changing it and putting it back makes "it cannot evict itself" true without a special case.
</details>

<details>
<summary>Hint 3</summary>

Both structures need the key. `Arc<[u8]>` lets them share one copy, and a map keyed by it can still be searched with a `&[u8]`, thanks to [`Borrow`](https://doc.rust-lang.org/std/borrow/trait.Borrow.html).
</details>

### Pitfalls

- A removal path that updates the map and not the order, or the order and not the total.
- Choosing the victim by looking at every item. It works on five and stalls on five million.

### Go further

Build both designs and measure them with a million small items.

## Stage 14: Statistics (`stats`)

### Goal

`stats` reports what the cache has been doing (**R18**).

### Concepts

- **Hit rate** is how you know whether a cache is earning its memory. **Evictions** tell you it is too small; **reclaimed** items tell you nothing is wrong.
- **Counters live next to what they count**, so they can never disagree with it.

### Steps

1. Keep the counters where the operations happen, inside the lock, except those about connections.
2. Take one consistent copy of them, release the lock, then format.
3. Count expired items thrown out for room apart from live ones.

### Check

```bash
printf 'set a 0 0 1\r\nx\r\nget a b\r\nstats\r\n' | nc 127.0.0.1 11211
```

Among the lines: `STAT cmd_get 2`, `STAT get_hits 1`, `STAT curr_items 1`, `STAT bytes 66`. Then run the harness with `--stage stats`.

### Hints

<details>
<summary>Hint 1</summary>

A plain struct of `u64`s that derives [`Clone`](https://doc.rust-lang.org/std/clone/trait.Clone.html) is a snapshot for free. Counts shared between threads outside the lock can be [`AtomicU64`](https://doc.rust-lang.org/std/sync/atomic/struct.AtomicU64.html).
</details>

## Stage 15: Timeouts and the connection limit (`bounds`)

### Goal

No client can hold a place for ever, and there are only so many places (**R21**).

### Concepts

- **A read timeout is not a deadline.** A socket timeout restarts with every byte that arrives. To bound a whole command you must work out how much time is *left* before each read.
- **Two different waits**: between commands (idle), and inside one (unfinished).
- **Slow readers.** A client that asks and never reads fills the send buffer until your write blocks.

### Steps

1. Set the idle timeout while waiting for a command's first byte.
2. From that byte on, give the whole command one deadline.
3. Set a write timeout.
4. Count open connections; over the limit, say so and close.

### Check

```bash
cargo run -- --timeout 2
```

```bash
(printf 'set a 0 0 5\r\nhe'; sleep 4) | nc 127.0.0.1 11211
```

```text
CLIENT_ERROR timeout
```

Run the harness with `--stage bounds`. One of its tests takes about six seconds.

### Hints

<details>
<summary>Hint 1</summary>

[`set_read_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.set_read_timeout) can be changed before any read. You could wrap the socket in your own type that implements [`Read`](https://doc.rust-lang.org/std/io/trait.Read.html) and carries a deadline, and put the `BufReader` around that.
</details>

<details>
<summary>Hint 2</summary>

With pipelining, the next command's first byte may already be in your buffer. [`BufReader::buffer`](https://doc.rust-lang.org/std/io/struct.BufReader.html#method.buffer) shows it.
</details>

<details>
<summary>Hint 3</summary>

A guard that gives a connection's place back in [`Drop`](https://doc.rust-lang.org/std/ops/trait.Drop.html) covers every way out, panics included.
</details>

### Pitfalls

- `set_read_timeout(Some(Duration::ZERO))` is an error.
- A timed-out read is reported as `WouldBlock` on some systems and `TimedOut` on others.

## Stage 16: Configuration and shutdown (`finish`)

### Goal

A configuration file, and an orderly stop (**R22**, **R23**).

### Concepts

- **One precedence rule** for every setting.
- **Draining**: stop accepting, close what is idle, finish what has begun.
- **Waking a blocked thread.** A thread in `accept` or `read` does not notice a flag. Something has to make the call return.

### Steps

1. Read the TOML file with `serde`, refusing unknown keys. Merge flag or environment (which `clap` gives you as one `Option`), then file, then default.
2. Validate the final values, including the relation between the two sizes. Name the file in errors about it. Exit with status 2.
3. On Ctrl-C, set a flag, wake the accept loop, and end the wait of every idle connection.
4. Wait for the connection threads, then return.

### Check

Press Ctrl-C while `nc 127.0.0.1 11211` is connected in another terminal. Both end at once, and `echo $?` in the server's terminal prints `0`. Then run every stage:

```bash
cargo run -p draugr-harness -- 36 --bin /path/to/magpie/target/debug/magpie
```

### Hints

<details>
<summary>Hint 1</summary>

[`ctrlc::set_handler`](https://docs.rs/ctrlc/latest/ctrlc/fn.set_handler.html) runs your closure on its own thread. Connecting to your own listening address is one way to make `accept` return.
</details>

<details>
<summary>Hint 2</summary>

[`TcpStream::shutdown`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.shutdown) with `Shutdown::Read`, called on a [`try_clone`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.try_clone) of a socket, makes a blocked read return. It must be the idle connections only.
</details>

<details>
<summary>Hint 3</summary>

Each connection can publish whether it is idle or busy. Think about the moment between a byte arriving and the connection marking itself busy.
</details>

### Pitfalls

- Clones of every socket kept after the connection has ended. That leaks a descriptor per connection.

### Go further

- Add the meta command `mn`, then `mg` with the `v` flag, from memcached's [protocol document](https://github.com/memcached/memcached/blob/master/doc/protocol.txt).
- Split the cache into several locked shards chosen by the key's hash, and measure. What happens to the global eviction order and the `unique` counter?
- Point a memcached client library in another language at `magpie`.
