# 37. Redis clone: guide

Eighteen stages. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R6** refer to it.

The first four stages get the protocol right. The next eight build the data store. The last six make it survive: deadlines, a log on disk, and a clean stop.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new hoard
```

```bash
cd hoard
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
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | The configuration file (stage 18) |
| [`ctrlc`](https://docs.rs/ctrlc) | Running your code on Ctrl-C and SIGTERM (stage 18) |

Do not add a Redis or RESP crate: they are the lesson.

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs        parse arguments, set up logging, call the library, choose the exit code
  lib.rs         declares the modules
  resp.rs        bytes to requests, replies to bytes; no sockets, no commands
  command.rs     a request into a typed command; no sockets
  db.rs          keys, values, expiry, memory count; no sockets, no clock of its own
  aof.rs         the log: append, load, rewrite
  server.rs      listening, connections, shutdown
  session.rs     one connection: read, run, reply
  config.rs      the configuration file and precedence
```

Three rules will save you rewrites:

- **`db.rs` never reads a clock.** Every operation that cares about time takes "now" as an argument. Then a unit test can make a key a month old without sleeping.
- **`resp.rs` never knows where its bytes came from.** A connection and a log file hold the same format, and you will read both with it.
- **A command is a value.** Parse it once into an `enum`, then run it. The log, the connections and your tests all use the same function to run it.

To run the harness, stay in the Draugr repository and point it at your binary:

```bash
cargo run -p draugr-harness -- 37 --bin /path/to/hoard/target/debug/hoard --stage ping
```

`--stage` runs every stage up to and including the one named, so earlier work stays checked. Run `cargo build` in your project first.

Run these in your project as you go, not only at the end:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

## Stage 1: Listen and answer inline commands (`ping`)

### Goal

`hoard` listens, reads lines, and answers `PING`, `ECHO`, `QUIT` and what it does not know (**R1**, **R2**, **R3**).

### Concepts

- **Inline requests** are the friendly half of RESP: words on a line. See [Framing](SPEC.md#framing).
- **The reply types.** A status, an error and a bulk string already appear here. See [Message format](SPEC.md#message-format).
- **Replies are values.** An `enum` with one variant per reply type, and one function that writes it to bytes, keeps every command honest.

### Steps

1. Define the command line with `clap`'s derive. Take `--host` and `--port` now, and the other flags from [Command line](SPEC.md#command-line) with their ranges. `--help` must list them.
2. Bind, log the address you actually got, and accept connections, one at a time for now. A failed bind exits with status 1 and names the address.
3. Define your reply type and its encoder. Unit-test the encoder.
4. Read a line, split it into words, and dispatch on the command name, ignoring case.

### Check

```bash
cargo run -- --port 6380
```

In another terminal:

```bash
printf 'PING\r\necho hello\r\nFLY\r\nQUIT\r\n' | nc 127.0.0.1 6380
```

```text
+PONG
$5
hello
-ERR unknown command 'FLY'
+OK
```

Then run the harness with `--stage ping`.

### Hints

<details>
<summary>Hint 1</summary>

[`BufRead::read_until`](https://doc.rust-lang.org/std/io/trait.BufRead.html#method.read_until) reads up to a delimiter. You will replace it in stage 3, so do not grow attached.
</details>

<details>
<summary>Hint 2</summary>

[`eq_ignore_ascii_case`](https://doc.rust-lang.org/std/primitive.slice.html#method.eq_ignore_ascii_case) and [`to_ascii_uppercase`](https://doc.rust-lang.org/std/primitive.slice.html#method.to_ascii_uppercase) work on byte slices.
</details>

### Pitfalls

- A bare `\n` must work.
- The error for a wrong number of arguments names the command in **lower** case.

### Go further

Type into `nc` and watch your logs at debug level. Which bytes end a line when you press Return, and how does that change with `nc -c`?

## Stage 2: Read array requests (`resp`)

### Goal

Requests in the form client libraries send, holding any bytes, plus `HELLO` (**R4**, **R27**).

### Concepts

- **Length-prefixed data needs no escaping.** Read [Framing](SPEC.md#framing). The data may contain your line ending, and it must not matter.
- **One request type, two spellings.** Inline and array requests should both become the same thing: a list of byte strings.
- **Error replies are one line.** Whatever you echo back from a client can break your own framing.

### Steps

1. Look at the first byte to choose the form.
2. For an array: read the count line, then for each element the length line, then exactly that many bytes and the CR LF.
3. Ignore empty requests without replying.
4. Sanitise the name in `unknown command`.
5. Add `HELLO`.

### Check

```bash
printf '*2\r\n$4\r\nECHO\r\n$5\r\nhello\r\n' | nc 127.0.0.1 6380
```

```text
$5
hello
```

Then `redis-cli -p 6380 ping` prints `PONG`. Run the harness with `--stage resp`.

### Hints

<details>
<summary>Hint 1</summary>

[`Read::read_exact`](https://doc.rust-lang.org/std/io/trait.Read.html#method.read_exact) on a `BufReader` takes buffered bytes first, then reads more.
</details>

### Pitfalls

- Treating a bulk string as `String`.
- Searching the data for CR LF instead of counting.

### Go further

Start `redis-cli -p 6380` with no command and log every request your server receives. What does it send before you type anything, and why does your error reply not upset it?

## Stage 3: Survive split and pipelined requests (`framing`)

### Goal

Requests arrive in pieces or in crowds, and each is answered exactly once (**R5**).

### Concepts

- **Incremental parsing.** Stop letting the parser pull from the socket. Turn it around: it is given whatever bytes have arrived, and answers *"here is a request, and it used this many bytes"*, *"not yet, give me more"*, or *"this can never be a request"*. Three outcomes, one type.
- **Why bother?** The same function then serves a socket, a log file and a unit test, and a split at every single byte position is a loop in a test, not a timing experiment.
- **Pipelining and flushing.** If a hundred requests arrive together, a hundred tiny writes are wasteful. When is it safe to hold a reply back, and when must it go?

### Steps

1. Give the parser a byte slice and make it return one of the three outcomes. It must not consume anything on "not yet".
2. Write a unit test that feeds a request cut at each position.
3. In the connection, keep a buffer: parse as many requests as are in it, run them, drop the bytes used, read more.
4. Collect replies and send them when no whole request is left. Also send if the collected bytes grow large.

### Check

```bash
(printf '*2\r\n$4\r\nEC'; sleep 1; printf 'HO\r\n$5\r\nhello\r\nPING\r\n') | nc 127.0.0.1 6380
```

```text
$5
hello
+PONG
```

Run the harness with `--stage framing`.

### Hints

<details>
<summary>Hint 1</summary>

One signature that fixes the interface:

```rust
pub fn parse(input: &[u8], limits: &Limits) -> Result<Option<(Request, usize)>, ProtocolError> {
    todo!()
}
```
</details>

<details>
<summary>Hint 2</summary>

[`Vec::drain`](https://doc.rust-lang.org/std/vec/struct.Vec.html#method.drain) removes the used bytes from the front. Think about how often you want to move the remaining ones.
</details>

<details>
<summary>Hint 3</summary>

A large request arriving in many reads gets parsed from the start each time. That is acceptable here. Remembering how far you got is an optimisation worth a measurement first.
</details>

### Pitfalls

- Consuming half a request.
- Holding a reply while you block on the next read.

### Go further

Keep the parser's progress between calls, and compare on a 1 MiB value sent one kilobyte at a time.

## Stage 4: Refuse bad and oversized input (`errors`)

### Goal

Nonsense gets one clear error and a closed connection, and no announced length is ever believed before it is checked (**R6**).

### Concepts

- **A lost place cannot be found again.** In a length-prefixed format, after one bad length every later byte is suspect. That is why these errors close the connection, unlike `unknown command`.
- **Check before allocate.** `$999999999999` costs the sender a few bytes. What would it cost you?
- **One error type** with a variant for each row of [Protocol errors](SPEC.md#protocol-errors).

### Steps

1. Add `--max-bulk-size` and `--max-request-size`.
2. Parse numbers by the strict rule in [Message format](SPEC.md#message-format). You will reuse it.
3. Check counts, lengths and line lengths as soon as you can know them.
4. Send the error after any earlier replies, then close.

### Check

```bash
printf 'PING\r\n*x\r\n' | nc 127.0.0.1 6380
```

```text
+PONG
-ERR Protocol error: invalid multibulk length
```

Run the harness with `--stage errors`.

### Hints

<details>
<summary>Hint 1</summary>

[`str::parse`](https://doc.rust-lang.org/std/primitive.str.html#method.parse) checks ranges but accepts `+5` and `007`. Check the shape first, or compare the number printed back with what you were given.
</details>

<details>
<summary>Hint 2</summary>

"Request too large" can be decided from a length line alone: add what it announces to what you have already counted.
</details>

### Pitfalls

- Waiting for 65537 bytes before refusing a line of 65536.
- `Vec::with_capacity` on a client's number.

## Stage 5: GET, SET, DEL and EXISTS, shared by all (`strings`)

### Goal

A data store, used by many clients at once (**R7**, **R26**).

### Concepts

- **One lock around the data** makes each command atomic, which is exactly what Redis clients expect: Redis runs one command at a time.
- **Never hold the lock across a socket.** Run the command, take the reply value out, unlock, then write.
- **Command parsing** turns words into a typed command and finds arity errors before any data is touched.

### Steps

1. Parse the request into a command `enum`.
2. Make `db.rs` with a map from key to value, and a method that runs a command and returns a reply.
3. Share it between connection threads.
4. Keep the value an `enum` with one variant so far. You will add two.

### Check

```bash
redis-cli -p 6380 set greeting hello
```

```bash
redis-cli -p 6380 get greeting
```

Run the harness with `--stage strings`.

### Hints

<details>
<summary>Hint 1</summary>

[`Arc<Mutex<_>>`](https://doc.rust-lang.org/std/sync/struct.Mutex.html), and [`thread::spawn`](https://doc.rust-lang.org/std/thread/fn.spawn.html) per connection. A poisoned lock is a `Result`; decide what you will do with it, without `unwrap`.
</details>

### Pitfalls

- Using `HashMap<String, String>`.

## Stage 6: SET with NX, XX and GET (`options`)

### Goal

Conditional stores (**R8**).

### Concepts

- **Check and set in one step.** `SET key value NX` is how programs make a lock out of Redis. Two commands, check then set, could not do it.
- **Options in any order**, with conflicts refused.

### Steps

1. Parse the words after the value into a small options struct. A repeat or a clash is a syntax error.
2. Apply the [table](SPEC.md#strings), and be careful about what `GET` replies when the store does not happen.

### Check

```bash
printf 'SET lock me NX\r\nSET lock you NX\r\nSET lock you XX GET\r\n' | nc 127.0.0.1 6380
```

```text
+OK
$-1
$2
me
```

Run the harness with `--stage options`.

### Pitfalls

- Replying `+OK` when nothing was stored.

## Stage 7: Counters, APPEND, MGET and MSET (`counters`)

### Goal

**R9** and **R10**.

### Concepts

- **Numbers stored as text.** The store has no integer type: `INCR` reads, adds and writes back, under one lock.
- **Overflow is an error.** Rust's arithmetic panics or wraps unless you ask for something else.
- **Atomic multi-key commands** come free with one lock, and would not with one lock per key.

### Steps

1. Reuse your strict number parser on the stored value.
2. Add the four counting commands and their error messages.
3. Add `APPEND`, `STRLEN`, `MGET`, `MSET`.

### Check

```bash
printf 'INCR hits\r\nINCRBY hits 10\r\nSET n 007\r\nINCR n\r\n' | nc 127.0.0.1 6380
```

```text
:1
:11
+OK
-ERR value is not an integer or out of range
```

Run the harness with `--stage counters`.

### Hints

<details>
<summary>Hint 1</summary>

[`i64::checked_add`](https://doc.rust-lang.org/std/primitive.i64.html#method.checked_add) and [`checked_sub`](https://doc.rust-lang.org/std/primitive.i64.html#method.checked_sub).
</details>

### Pitfalls

- Negating a `DECRBY` argument and adding it. One `i64` has no negation.

## Stage 8: Keys that expire (`expiry`)

### Goal

Time to live, in every form (**R11**, **R12**).

### Concepts

- **Store a moment, not a duration.** See [Expiry](SPEC.md#expiry). Unlike a monotonic clock, a wall-clock moment means the same thing after a restart, which stage 15 needs.
- **Lazy expiry**: every lookup asks "is it past?". One function that looks keys up, and no other way to reach them, means no command can forget.
- **What keeps and what clears** an expiry differs between commands.

### Steps

1. Give each entry an optional deadline in Unix milliseconds.
2. Pass "now" into every command. Read the clock in one place.
3. Route all access through a lookup that removes an entry whose time has passed.
4. Add the `SET` options, the four `EXPIRE` commands, `TTL`, `PTTL` and `PERSIST`.

### Check

```bash
printf 'SET s ok EX 100\r\nTTL s\r\nPERSIST s\r\nTTL s\r\n' | nc 127.0.0.1 6380
```

```text
+OK
:100
:1
:-1
```

Run the harness with `--stage expiry`.

### Hints

<details>
<summary>Hint 1</summary>

[`SystemTime::duration_since`](https://doc.rust-lang.org/std/time/struct.SystemTime.html#method.duration_since) with [`UNIX_EPOCH`](https://doc.rust-lang.org/std/time/constant.UNIX_EPOCH.html).
</details>

<details>
<summary>Hint 2</summary>

Seconds times 1000 plus now can overflow. The result of that overflow has its own error message.
</details>

### Pitfalls

- `TTL` truncating: it rounds to the nearest second.
- Testing `SET ... EX -1` and `EXPIRE k -1` as if they were the same. They are not.

## Stage 9: The key space, and expiry without asking (`keys`)

### Goal

`TYPE`, `KEYS`, `DBSIZE`, `FLUSHALL`, and expired keys that go away by themselves (**R13**, **R14**).

### Concepts

- **Lazy expiry is not enough.** A million keys set and never read again would stay for ever.
- **Active expiry**: something has to look. Looking at *every* key while holding the lock stalls everyone. What structure would hand you the next key to die? Redis takes another route and samples at random; read about both.
- **Glob matching.** The obvious recursive matcher takes exponential time on `*a*a*a*a*b`. There is a simple way that remembers only the last `*`.

### Steps

1. Write the matcher as a pure function with many unit tests.
2. Add the four commands.
3. Start a thread that removes due keys, well within a second of their time, without spinning.
4. Make sure that changing or removing a key's expiry cannot make the thread delete the wrong thing.

### Check

```bash
printf 'SET a 1 PX 100\r\nSET b 2\r\nDBSIZE\r\n' | nc 127.0.0.1 6380
```

```text
+OK
+OK
:2
```

Wait two seconds, then `DBSIZE` again says `:1` on a server that held nothing else. Run the harness with `--stage keys`.

### Hints

<details>
<summary>Hint 1</summary>

A [`BTreeSet`](https://doc.rust-lang.org/std/collections/struct.BTreeSet.html) of `(deadline, key)` pairs keeps the soonest first. It must change whenever a deadline changes.
</details>

<details>
<summary>Hint 2</summary>

[`thread::sleep`](https://doc.rust-lang.org/std/thread/fn.sleep.html) for a short, fixed time is enough. [`Condvar::wait_timeout`](https://doc.rust-lang.org/std/sync/struct.Condvar.html#method.wait_timeout) lets you sleep until the next deadline and be woken early, which also helps at shutdown.
</details>

<details>
<summary>Hint 3</summary>

For the matcher: walk both strings; on a `*`, note where you were; on a mismatch, go back there and let the star take one more byte.
</details>

### Pitfalls

- Returning keys that have expired but not yet been removed.
- A `[` that runs off the end of the pattern.

## Stage 10: Lists, and the wrong type (`lists`)

### Goal

A second kind of value (**R15**, **R17**).

### Concepts

- **One key space, several types.** The value is an `enum`; every command asks for the variant it needs. The compiler will show you each place that must decide.
- **Both ends.** A list is pushed and popped at both ends, so a `Vec` is the wrong tool.
- **Empty means gone.**

### Steps

1. Add the `List` variant.
2. Write one helper that gets a list for reading and one for writing, returning `WRONGTYPE` when the key holds something else.
3. Add the commands, then go back and make the string commands refuse lists.

### Check

```bash
printf 'RPUSH q b c\r\nLPUSH q a\r\nLRANGE q 0 -1\r\nGET q\r\n' | nc 127.0.0.1 6380
```

```text
:2
:3
*3
$1
a
$1
b
$1
c
-WRONGTYPE Operation against a key holding the wrong kind of value
```

Run the harness with `--stage lists`.

### Hints

<details>
<summary>Hint 1</summary>

[`VecDeque`](https://doc.rust-lang.org/std/collections/struct.VecDeque.html) pushes and pops at both ends.
</details>

<details>
<summary>Hint 2</summary>

Turn both `LRANGE` indexes into positions first, in a small function with its own tests. Then take the slice.
</details>

### Pitfalls

- An index of `-9223372036854775808`.
- `LPOP key count` on a missing key replies differently from `LPOP key`.

## Stage 11: Hashes (`hashes`)

### Goal

**R16**.

### Concepts

- **A map inside a map.** The same rules as lists: typed access, and empty means gone.
- **Order is not promised** by `HGETALL`, so a `HashMap` will do.

### Steps

1. Add the variant and the five commands.

### Check

```bash
redis-cli -p 6380 hset user name ada lang rust
```

```bash
redis-cli -p 6380 hgetall user
```

Run the harness with `--stage hashes`.

### Pitfalls

- `HSET` counting updated fields as new.

## Stage 12: A memory limit (`memory`)

### Goal

The data set stays within bounds (**R18**).

### Concepts

- **A server that can be filled can be killed.** Refusing writes is one policy; tutorial 36's eviction is another.
- **Counting as you go.** A total that is updated on every change is cheap; adding everything up on demand is not. The risk is that one path forgets.

### Steps

1. Give each value a way to say its size by the [formula](SPEC.md#memory-limit).
2. Keep a running total. Route every removal through one function, including expiry.
3. Refuse the listed commands when already over.
4. In a unit test, run a mix of commands and compare the running total with a fresh sum.

### Check

```bash
cargo run -- --port 6380 --max-memory 1024
```

Set a 2000-byte value, then another key: the second is refused with `-OOM`. Delete the first and the second succeeds. Run the harness with `--stage memory`.

### Pitfalls

- A total that drifts up: the server refuses writes while empty.
- A total that goes below zero: subtracting more than you added.

## Stage 13: Timeouts and the connection limit (`bounds`)

### Goal

No client holds a place for ever (**R19**).

### Concepts

- **A read timeout is not a deadline.** A socket timeout restarts with every byte. To bound a whole request you must work out how much time is *left* before each read.
- **Two waits**: between requests (idle), and inside one.
- **Slow readers** fill your send buffer until a write blocks.

### Steps

1. Idle timeout while your buffer is empty.
2. From a request's first byte, one deadline for all of it.
3. A write timeout.
4. A count of open connections, returned however the connection ends.

### Check

```bash
cargo run -- --port 6380 --timeout 2
```

```bash
(printf '*1\r\n$4\r\nPI'; sleep 4) | nc 127.0.0.1 6380
```

```text
-ERR timeout
```

Run the harness with `--stage bounds`. One test takes about six seconds.

### Hints

<details>
<summary>Hint 1</summary>

[`set_read_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.set_read_timeout) may be called before every read.
</details>

<details>
<summary>Hint 2</summary>

A guard that returns the connection's place in [`Drop`](https://doc.rust-lang.org/std/ops/trait.Drop.html) covers every way out, panics included.
</details>

### Pitfalls

- A timeout of zero is an error to the standard library.
- A timed-out read is `WouldBlock` on some systems and `TimedOut` on others.
- With pipelining, the next request's first bytes may already be in your buffer: its clock has started.

## Stage 14: Record every change (`aof`)

### Goal

With `--aof`, the file holds each change, and only changes (**R20**).

### Concepts

- **A log of commands.** The wire format is already a fine file format, and you have the encoder.
- **Record effects, not requests.** Replayed tomorrow, `EXPIRE k 100` means a different moment, and whether a key had expired when `INCR` ran cannot be guessed. See [The log](SPEC.md#the-log). Write down what happened.
- **Order.** If two threads change one key, the log must list the changes in the order the data saw them. What does that say about where the append goes, relative to the lock?

### Steps

1. Have each command report what should be logged, if anything, along with its reply.
2. Append the records before the reply is sent.
3. Report expiry removals, lazy and active, the same way. A `DEL` for a dead key must come before the records of whatever happens to that key next.
4. A failed write is fatal.

### Check

```bash
cargo run -- --port 6380 --aof hoard.aof
```

```bash
printf 'SET n 1\r\nINCR n\r\nGET n\r\nEXPIRE n 100\r\n' | nc 127.0.0.1 6380
```

```bash
cat hoard.aof
```

You see a `SET`, an `INCR` and a `PEXPIREAT` with a long number. No `GET`, no `EXPIRE`. Run the harness with `--stage aof`.

### Hints

<details>
<summary>Hint 1</summary>

A "list of records to append" that the database fills while it runs a command, and the caller empties before unlocking, keeps `db.rs` free of files.
</details>

<details>
<summary>Hint 2</summary>

[`OpenOptions::append`](https://doc.rust-lang.org/std/fs/struct.OpenOptions.html#method.append). A [`File`](https://doc.rust-lang.org/std/fs/struct.File.html) is not buffered: one `write_all` of the whole record hands it to the system.
</details>

### Pitfalls

- Logging `SET ... EX` as it came.
- Wrapping the file in a `BufWriter` and replying before it is flushed.
- Logging a command that replied with an error.

## Stage 15: Load the log at start (`replay`)

### Goal

Restart, and everything is back (**R21**).

### Concepts

- **Replay is just execution** with the replies thrown away.
- **No expiry, no limits** while loading. See [Loading](SPEC.md#loading): the log already carries its own `DEL`s, and it was within the limits of the server that wrote it.

### Steps

1. Read the file and feed it to your incremental parser.
2. Run each command with expiry and the memory check turned off, and log nothing.
3. Afterwards, let expiry catch up, and only then listen.

### Check

Stop the server from the previous stage, start it again with the same `--aof`, then:

```bash
redis-cli -p 6380 get n
```

```text
"2"
```

Run the harness with `--stage replay`.

### Hints

<details>
<summary>Hint 1</summary>

"Now" is already an argument to your commands. Which value of it makes nothing expired?
</details>

<details>
<summary>Hint 2</summary>

Read the file a chunk at a time, keeping the unparsed tail, exactly as you do for a socket. The log may be larger than you want in memory twice.
</details>

### Pitfalls

- Appending the records you are replaying to the file you are reading.
- A replayed `PEXPIREAT` in the past deleting the key at once.

## Stage 16: Disks, crashes and damaged files (`durability`)

### Goal

Choose how safe to be, repair a torn last record, and refuse a damaged file (**R22**).

### Concepts

- **Written is not durable.** See [Forcing to disk](SPEC.md#forcing-to-disk). `fsync` is slow: measure it.
- **Torn writes.** A crash can leave half a record at the end. Your parser already tells "not yet" from "never": at the end of a file, one is a torn tail and the other is damage.
- **Do not guess at data.** A server that skips bad records serves wrong answers with confidence.

### Steps

1. Add `--fsync`. For `everysec`, use a thread that syncs only if something was written.
2. Do not hold the data lock while the background sync runs.
3. While loading, keep the offset of the last whole record. Truncate a torn tail there; on damage, exit with status 1 and the offset.

### Check

```bash
printf '*3\r\n$3\r\nSET\r\n$1\r\na\r\n$1\r\n1\r\n*3\r\n$3\r\nSE' > torn.aof
```

```bash
cargo run -- --port 6380 --aof torn.aof
```

A warning, then `listening`. `wc -c torn.aof` now says 27. Run the harness with `--stage durability`.

### Hints

<details>
<summary>Hint 1</summary>

[`File::sync_data`](https://doc.rust-lang.org/std/fs/struct.File.html#method.sync_data) and [`File::set_len`](https://doc.rust-lang.org/std/fs/struct.File.html#method.set_len). A [`try_clone`](https://doc.rust-lang.org/std/fs/struct.File.html#method.try_clone) of the file can be synced from another thread.
</details>

### Pitfalls

- Parsing a damaged line as an inline request. In the log, only array requests are allowed.
- `ValueEnum` for `--fsync` gives you the list of values in `--help` for free: see [`clap::ValueEnum`](https://docs.rs/clap/latest/clap/trait.ValueEnum.html).

### Go further

With `always`, ten clients wait for ten syncs. Let one sync serve all who are waiting ("group commit") and measure with `redis-benchmark`.

## Stage 17: Rewrite the log (`rewrite`)

### Goal

`BGREWRITEAOF` shrinks the log (**R23**).

### Concepts

- **Compaction**: the current data is itself the shortest history.
- **Atomic replacement**: write aside, sync, rename. See [Rewriting the log](SPEC.md#rewriting-the-log).
- **The hard part is the writes that happen meanwhile.** Doing it all under the lock is correct and simple, and stalls everyone for as long as it takes. That is allowed here.

### Steps

1. Turn each entry back into commands.
2. Write them to `<FILE>.tmp`, sync, rename over the old file.
3. From then on append to the **new** file.

### Check

Set one key a few times, send `BGREWRITEAOF`, and `cat` the file: one record. Run the harness with `--stage rewrite`.

### Hints

<details>
<summary>Hint 1</summary>

[`std::fs::rename`](https://doc.rust-lang.org/std/fs/fn.rename.html) replaces an existing file in one step on the same filesystem. An open handle still points at the old file after it.
</details>

### Pitfalls

- Appending to the old, now nameless file. Everything looks fine until the restart.
- A background sync thread still holding the old handle.

### Go further

Rewrite without stalling: copy the data under the lock (what makes that cheap?), write outside it, collect the records made meanwhile, then append them and rename.

## Stage 18: Configuration and shutdown (`finish`)

### Goal

A configuration file, and an orderly stop (**R24**, **R25**).

### Concepts

- **One precedence rule** for every setting.
- **Draining**: stop accepting, close what is idle, finish what has begun, sync the log, then exit.
- **Waking a blocked thread.** A thread in `accept` or `read` does not notice a flag.

### Steps

1. Read the TOML file with `serde`, refusing unknown keys. Merge flag or environment (which `clap` gives you as one `Option`), then file, then default.
2. Validate the final values, including the relation between the two sizes. Exit with status 2.
3. On Ctrl-C or SIGTERM, set a flag, wake the accept loop, and end the wait of every idle connection.
4. Wait for the threads, sync the log, return.

### Check

Press Ctrl-C while `redis-cli -p 6380` is open in another terminal. The server exits at once and `echo $?` prints `0`. Then run every stage:

```bash
cargo run -p draugr-harness -- 37 --bin /path/to/hoard/target/debug/hoard
```

### Hints

<details>
<summary>Hint 1</summary>

[`ctrlc::set_handler`](https://docs.rs/ctrlc/latest/ctrlc/fn.set_handler.html) runs your closure on its own thread. Connecting to your own listening address is one way to make `accept` return.
</details>

<details>
<summary>Hint 2</summary>

A connection waiting with an empty buffer can wake every so often to look at the flag. Or keep a [`try_clone`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.try_clone) and call [`shutdown(Read)`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.shutdown) on the idle ones only.
</details>

### Pitfalls

- Cutting off a connection that is half way through a request.
- Exiting before the last `everysec` sync.

### Go further

- Add `MULTI`, `EXEC` and `DISCARD`. What must the log do so that a transaction is replayed whole or not at all?
- Add RESP3 to `HELLO` and see what changes in your reply type.
- Add `BLPOP`. Which thread wakes the waiting client?
- Run `redis-benchmark -p 6380 -t set,get -n 100000` against `hoard` and against Redis, and explain the difference.
