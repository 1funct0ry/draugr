# 16. Key-value store: guide

Keep the [specification](SPEC.md) open. This guide tells you what to build and in what order; the specification says exactly how it must behave.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new stash
```

```bash
cd stash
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
| [`thiserror`](https://docs.rs/thiserror) | Error types for your library |
| [`anyhow`](https://docs.rs/anyhow) | Adding context to errors in the binary |
| [`log`](https://docs.rs/log), [`env_logger`](https://docs.rs/env_logger) | Diagnostics on stderr |
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | The configuration file (stage 11) |
| [`ctrlc`](https://docs.rs/ctrlc) | Running your code on Ctrl-C (stage 12) |

The store itself comes from `std`: [`HashMap`](https://doc.rust-lang.org/std/collections/struct.HashMap.html), [`BTreeMap`](https://doc.rust-lang.org/std/collections/struct.BTreeMap.html), [`Mutex`](https://doc.rust-lang.org/std/sync/struct.Mutex.html) and [`RwLock`](https://doc.rust-lang.org/std/sync/struct.RwLock.html). No concurrent-map crate.

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs       parse arguments, set up logging, call the library, choose the exit code
  lib.rs        declares the modules
  command.rs    parsing one line into a command, and formatting replies
  store.rs      the data and what each command does to it: no sockets, no locks
  shared.rs     the store behind a lock
  server.rs     accepting, the connection limit, shutdown
  connection.rs reading lines with limits and deadlines
  client.rs     the client commands and the shell
  config.rs     the configuration file and precedence
```

The split between `store.rs` and `shared.rs` is worth the effort. A store that knows nothing about threads is easy to test, and a lock that lives in one small file is easy to check.

To run the harness, stay in the Draugr repository and point it at your binary:

```bash
cargo run -p draugr-harness -- 16 --bin /path/to/stash/target/debug/stash --stage start
```

`--stage` runs every stage up to and including the one named, so earlier work stays checked. Run `cargo build` in your project first.

Run these in your project as you go, not only at the end:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

## Stage 1: Listen and answer PING (`start`)

### Goal

`stash serve` binds, logs its address, and answers `PING` with `PONG` (**R1**, **R2**, **R6**).

### Concepts

- **One binary, two roles.** `clap` subcommands keep the server and each client command separate, with shared flags declared once.
- **Exit statuses** say what went wrong. This program has four: see [Errors and exit codes](SPEC.md#errors-and-exit-codes).
- **Port 0** asks the system for a free port, which is why you log the address you *got*.

### Steps

1. Define `serve` with `--host` and `--port` using clap's derive. The client commands come in stage 9.
2. Set up `env_logger` with `info` as the default level.
3. Bind and log `listening on ...`.
4. For now, serve one connection at a time: read a line, and if it is `PING`, write `PONG` and CRLF.
5. Give your library an error type that lets `main` choose the exit status.

### Check

```bash
cargo run -- serve
```

In another terminal:

```bash
printf 'PING\n' | nc 127.0.0.1 7700
```

```console
PONG
```

Run the harness with `--stage start`.

### Hints

<details>
<summary>Hint 1</summary>

[`#[command(flatten)]`](https://docs.rs/clap/latest/clap/_derive/index.html#flatten) lets several subcommands share one `struct` of flags.
</details>

<details>
<summary>Hint 2</summary>

A [`value_parser!`](https://docs.rs/clap/latest/clap/macro.value_parser.html) with a `range` rejects bad numbers with status 2 before your code runs.
</details>

### Pitfalls

- `println!` for logs. Standard output is for data.

### Go further

Print a shell completion script with [`clap_complete`](https://docs.rs/clap_complete).

## Stage 2: Frame lines and report errors (`lines`)

### Goal

Lines are found however TCP delivers them, long ones are refused, unknown commands are answered, and `QUIT` closes cleanly (**R5** to **R7**, **R15**).

### Concepts

- **One read is not one line.** Read through a buffer that lives as long as the connection.
- **Every input needs a bound.** A client that never sends LF must not make you allocate without end.
- **Parsing is separate from doing.** Turn a line into a value of an `enum`, or into an error. Then everything after that works with types, not strings.
- **Draining.** Closing with unread input makes the system send a reset, which can destroy your last reply.

Read [Framing](SPEC.md#framing), [Errors](SPEC.md#errors) and [States](SPEC.md#states).

### Steps

1. Write a function that reads one line, up to a byte limit, from any [`BufRead`](https://doc.rust-lang.org/std/io/trait.BufRead.html). It must report "too long" and "the stream ended" separately.
2. Define a command type and a function from bytes to it. Start with `PING` and `QUIT`; you will add to it in every stage.

   ```rust,ignore
   pub enum Command {
       Ping,
       Quit,
       // ...
   }

   pub fn parse(line: &[u8]) -> Result<Command, CommandError> {
       todo!()
   }
   ```

3. Make `CommandError` an enum whose `Display` gives the text after `ERR `.
4. Turn the connection into a loop, and continue after errors that keep it open.
5. For the errors that close, and after `BYE`, [shut down](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.shutdown) your sending side, then read and discard for a short while.
6. Unit test the line reader with input that arrives one byte at a time.

### Check

```console
$ printf 'ping\nFETCH k\nQUIT\nPING\n' | nc 127.0.0.1 7700
PONG
ERR unknown command
BYE
```

The `PING` after `QUIT` gets no answer. Run the harness with `--stage lines`.

### Hints

<details>
<summary>Hint 1</summary>

[`Read::take`](https://doc.rust-lang.org/std/io/trait.Read.html#method.take) on a `&mut` reader caps how much [`read_until`](https://doc.rust-lang.org/std/io/trait.BufRead.html#method.read_until) can collect.
</details>

<details>
<summary>Hint 2</summary>

[`slice::split`](https://doc.rust-lang.org/std/primitive.slice.html#method.split) on `b' '` keeps empty words, which is what you want: it lets you refuse two spaces.
</details>

<details>
<summary>Hint 3</summary>

A `&TcpStream` implements both `Read` and `Write`, so a `BufReader<&TcpStream>` and writes to the same stream can live side by side.
</details>

### Pitfalls

- `lines()`, which needs UTF-8 and has no limit.
- A new `BufReader` for each line: it throws away what it had buffered.
- Treating a half line at end of stream as a command.

### Go further

Feed your parser random bytes in a loop and check that it never panics.

## Stage 3: SET, GET and DEL (`store`)

### Goal

Values can be stored, read and deleted, byte for byte, and they stay after the client disconnects (**R7**, **R8**, **R11**).

### Concepts

- **Bytes, not strings.** A value need not be UTF-8, so keys and values are `Vec<u8>`.
- **The value is the rest of the line.** Split off the command and the key, and leave what follows alone.
- **The store outlives the connection.** It belongs to the server, and the connection borrows it.
- **Order of checks** matters when two things are wrong. The specification fixes it.

Read [Message format](SPEC.md#message-format) and [Commands and replies](SPEC.md#commands-and-replies).

### Steps

1. Choose the map. `KEYS` (stage 6) wants keys in order. Which map gives you that for nothing, and what does it cost?
2. Write the store: a `struct` with a method that takes a command and returns a reply. No sockets and no locks in it.
3. Add `GET`, `SET` and `DEL` to the parser, with key and value checks.
4. Format replies into bytes in one place, and write each with a single call.
5. Unit test the parser against the [error examples](SPEC.md#error-and-edge-case-examples), and the store on its own.

The server still handles one connection at a time, so it can simply own the store and lend it to each connection in turn.

### Check

```console
$ printf 'SET k  two words\nGET k\nDEL k\nGET k\n' | nc 127.0.0.1 7700
OK
VALUE  two words
OK
NOT_FOUND
```

There are two spaces after `VALUE`: the first separates, the second belongs to the value. Run the harness with `--stage store`.

### Hints

<details>
<summary>Hint 1</summary>

[`slice::splitn`](https://doc.rust-lang.org/std/primitive.slice.html#method.splitn) stops splitting after a given number of pieces.
</details>

<details>
<summary>Hint 2</summary>

[`u8::is_ascii_graphic`](https://doc.rust-lang.org/std/primitive.u8.html#method.is_ascii_graphic) is exactly the set of bytes a key may hold.
</details>

### Pitfalls

- [`trim`](https://doc.rust-lang.org/std/primitive.slice.html#method.trim_ascii) on the line. It eats spaces that belong to the value. Remove only the LF and one CR.
- `String::from_utf8_lossy` on a value: it changes the bytes.

### Go further

Keep a count of the bytes stored, and add a command of your own that reports it. Where must the count be updated?

## Stage 4: One store, many clients (`shared`)

### Goal

Connections run at the same time and share the store (**R11**, **R13**, **R18**).

### Concepts

- **Two needs.** Every thread must be able to reach the store (shared ownership: [`Arc`](https://doc.rust-lang.org/std/sync/struct.Arc.html)), and only one may change it at a time (mutual exclusion: [`Mutex`](https://doc.rust-lang.org/std/sync/struct.Mutex.html)). Rust will not compile a version that forgets the second.
- **The guard is the lock.** `lock()` returns a [guard](https://doc.rust-lang.org/std/sync/struct.MutexGuard.html). The lock is held until the guard is dropped, so where the guard lives decides how long everyone else waits.
- **Never hold a lock while you wait for someone else.** Read the line, *then* lock, run the command, *unlock*, then write the reply.
- **Poisoning.** If a thread panics while holding a lock, later `lock()` calls return an error. You may not `unwrap` it. Read about [poisoning](https://doc.rust-lang.org/std/sync/struct.Mutex.html#poisoning) and decide what your program should do, and why that is safe for your store.

Here is the pattern in another setting, a scoreboard updated by several threads:

```rust,ignore
let scores = Arc::new(Mutex::new(Vec::new()));
let mut players = Vec::new();
for name in ["ada", "bo"] {
    let scores = Arc::clone(&scores);
    players.push(thread::spawn(move || {
        let points = play_a_round(name); // slow, and no lock held
        if let Ok(mut board) = scores.lock() {
            board.push((name, points));
        } // the guard drops here
    }));
}
```

Read [Consistency](SPEC.md#consistency).

### Steps

1. Spawn a thread for each accepted connection. Log its errors; never let them end the server.
2. Put your store behind `Arc<Mutex<_>>`, or better, inside a small type of your own that only offers "run this command":

   ```rust,ignore
   pub struct SharedStore {
       // your choice of lock, around your Store
   }

   impl SharedStore {
       pub fn run(&self, command: Command) -> Reply {
           todo!()
       }
   }
   ```

   Nobody outside can then hold the lock too long, because nobody outside can reach it.
3. Make the reply own its data, so that no borrow of the store survives the lock.

### Check

Open `nc 127.0.0.1 7700` in two terminals. `SET` in one and `GET` in the other. Then type half a command in one, without pressing Enter (use Ctrl-D once to send it), and check that the other still answers. Run the harness with `--stage shared`.

### Hints

<details>
<summary>Hint 1</summary>

A guard made in a temporary, as in `map.lock()?.len()`, drops at the end of the statement. A guard bound with `let` drops at the end of the block. A guard in the expression of a `match` or `if let` can live until the end of the whole statement.
</details>

<details>
<summary>Hint 2</summary>

[`PoisonError::into_inner`](https://doc.rust-lang.org/std/sync/struct.PoisonError.html#method.into_inner) gives you the guard anyway.
</details>

<details>
<summary>Hint 3</summary>

[`thread::scope`](https://doc.rust-lang.org/std/thread/fn.scope.html) lets threads borrow the store without an `Arc`. Either is fine.
</details>

### Pitfalls

- Locking once per connection instead of once per command: the second client then waits for the first to leave.
- Calling a method that locks while you already hold the lock. A `std` `Mutex` is not reentrant: the thread waits for itself for ever.

### Go further

Hold the lock across a 100 ms sleep and time two clients. Then read what [`Mutex`](https://doc.rust-lang.org/std/sync/struct.Mutex.html) says about fairness.

## Stage 5: Change values atomically (`atomic`)

### Goal

`ADD`, `APPEND` and `INCR` work, and no update is ever lost (**R9**, **R12**).

### Concepts

- **Check-then-act.** "Read the number, add one, write it back" is three steps. If you lock for the read, unlock, and lock again for the write, two threads can both read `5` and both write `6`. The borrow checker does not catch this: each access is safe, and the result is wrong.
- **The unit of atomicity is the command**, so the lock is taken once around the whole of it.
- **Overflow is an error**, not a wrap or a panic.

### Steps

1. Add the three commands to the parser and the store.
2. For `INCR`, parse the stored bytes as the spec's `number`. Note that Rust's parser accepts more than the spec does.
3. Make every failure leave the store as it was: decide first, change after.
4. Unit test each rule, including the edges of `i64`.
5. Test atomicity: several threads, one `SharedStore`, many increments, one exact total.

### Check

```bash
for i in 1 2 3 4; do yes 'INCR race' | head -n 10000 | nc 127.0.0.1 7700 >/dev/null & done; wait
```

```console
$ printf 'INCR race 0\n' | nc 127.0.0.1 7700
VALUE 40000
```

If your `nc` stays open after its input ends, as some Linux versions do, add `-N` or `-q 1`. Run the harness with `--stage atomic`.

### Hints

<details>
<summary>Hint 1</summary>

[`i64::checked_add`](https://doc.rust-lang.org/std/primitive.i64.html#method.checked_add), and [`str::parse`](https://doc.rust-lang.org/std/primitive.str.html#method.parse) after [`std::str::from_utf8`](https://doc.rust-lang.org/std/str/fn.from_utf8.html).
</details>

<details>
<summary>Hint 2</summary>

The [entry API](https://doc.rust-lang.org/std/collections/btree_map/enum.Entry.html) finds a place once, whether it is occupied or vacant.
</details>

### Pitfalls

- `str::parse::<i64>` accepts a leading `+`.
- Changing the value in place, then finding it is too long. Check before you change.

### Go further

Add `CAS key old new`, "compare and swap". How would a client use it to build its own `INCR`? (Tutorial 36 does this properly.)

## Stage 6: Work with several keys (`keys`)

### Goal

`RENAME`, `EXISTS`, `SIZE` and `KEYS` work, each on one consistent picture of the store (**R10**, **R12**).

### Concepts

- **Invariants across keys.** A rename removes one key and adds another. Under one lock, no one can see the moment in between.
- **Snapshots.** `KEYS` must show one instant, but sending a long list can take seconds. Copy what you need while locked; send it after unlocking. You trade memory for not stalling everyone.
- **Many locks would be another design.** A lock per key or per shard lets unrelated commands run together, but a rename then needs two locks, and two threads taking them in opposite orders **deadlock**. One lock cannot deadlock with itself this way.

### Steps

1. Add the four commands.
2. Handle `RENAME k k`, and a missing source, before you remove anything.
3. Let `Reply` represent a list, and format it as `KEY` lines and `END`.
4. Unit test them.

### Check

```console
$ printf 'SET b 1\nSET a 2\nKEYS\nRENAME a c\nEXISTS a b c\nSIZE\n' | nc 127.0.0.1 7700
OK
OK
KEY a
KEY b
END
OK
COUNT 2
COUNT 2
```

This assumes a freshly started server. Run the harness with `--stage keys`.

### Hints

<details>
<summary>Hint 1</summary>

A `BTreeMap` can start iterating at a given key: see [`range`](https://doc.rust-lang.org/std/collections/struct.BTreeMap.html#method.range). Combine it with [`take_while`](https://doc.rust-lang.org/std/iter/trait.Iterator.html#method.take_while) for a prefix.
</details>

### Pitfalls

- Returning an iterator that borrows the locked map. The compiler stops you; do not answer it by keeping the guard alive longer.

### Go further

Add `SCAN cursor count`, which lists keys a few at a time. What can it promise while others write?

## Stage 7: Bound everything (`limits`)

### Goal

Value size, key count, connections and time all have limits (**R3**, **R15** to **R17**).

### Concepts

- **Memory is the sum of the limits.** `max_keys` times the largest entry is the most your store can grow to. Without both, one client can fill the machine.
- **A limit is also check-then-act.** "Is there room?" and "insert" must happen under the same lock.
- **A count that cannot leak.** A connection's place must be freed however its thread ends.
- **Two clocks.** An idle connection may sit for minutes, but a line that has started must finish soon, however slowly its bytes trickle in.

Read [Limits and timeouts](SPEC.md#limits-and-timeouts) and [Timing](SPEC.md#timing).

### Steps

1. Add `--max-value` and `--max-keys`, and pass them to wherever each check belongs. The line limit depends on `--max-value`.
2. Add `--max-connections`. Count open connections, send `ERR busy` to the one too many, and free places in a [`Drop`](https://doc.rust-lang.org/std/ops/trait.Drop.html) implementation.
3. Add `--idle-timeout` and `--timeout`: a read timeout for the first byte of a line, then a deadline for the whole line, and a write timeout.
4. Unit test the store at exactly the limit and one past it.

### Check

```bash
cargo run -- serve --max-keys 1 --idle-timeout 3
```

```console
$ printf 'SET a 1\nSET b 1\nSET a 2\n' | nc 127.0.0.1 7700
OK
ERR store full
OK
```

Then run `nc 127.0.0.1 7700`, type nothing, and see it close after three seconds. Run the harness with `--stage limits`.

### Hints

<details>
<summary>Hint 1</summary>

An [`AtomicUsize`](https://doc.rust-lang.org/std/sync/atomic/struct.AtomicUsize.html) in an `Arc`, and a small guard type that decrements it.
</details>

<details>
<summary>Hint 2</summary>

A read timeout applies to each `read`, not to a whole line. Before each one, set it to what is left until the [deadline](https://doc.rust-lang.org/std/time/struct.Instant.html#method.saturating_duration_since). A zero duration is refused by [`set_read_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.set_read_timeout).
</details>

<details>
<summary>Hint 3</summary>

[`BufRead::fill_buf`](https://doc.rust-lang.org/std/io/trait.BufRead.html#tymethod.fill_buf) with [`consume`](https://doc.rust-lang.org/std/io/trait.BufRead.html#tymethod.consume) lets you take what has arrived, check the clock and the length, and go back for more.
</details>

### Pitfalls

- A timeout read is reported as `WouldBlock` on some systems and `TimedOut` on others. Handle both.
- `read_until` with a per-read timeout: a client sending one byte a second stays for ever.

### Go further

Report `max_keys` and the current count with a command of your own, and watch it under load.

## Stage 8: Never hold the lock while waiting (`readers`)

### Goal

A client that does not read its replies delays nobody, and commands that only read run side by side (**R13**, **R14**).

### Concepts

- **The slow reader.** Ask for a large value many times and never read: the socket buffers fill, and the server's `write` blocks. If that thread still holds the lock, every other client stops. The harness does exactly this.
- **Many readers or one writer.** [`RwLock`](https://doc.rust-lang.org/std/sync/struct.RwLock.html) has two kinds of guard. Readers share; a writer excludes everyone.
- **What it does not promise.** The standard library [does not say](https://doc.rust-lang.org/std/sync/struct.RwLock.html) whether waiting writers or new readers go first; it depends on the system. Taking a second read lock while you hold one can deadlock.
- **Faster is not automatic.** A read-write lock costs more to take than a mutex. When each command holds it for a few nanoseconds, readers may gain little or nothing. Measure before you believe.

Another setting, a setting read often and changed rarely:

```rust,ignore
let target = RwLock::new(20.0_f64);

if let Ok(value) = target.read() {
    println!("heating to {value}"); // others may read at the same time
}

if let Ok(mut value) = target.write() {
    *value = 18.5; // nobody else is in
}
```

The `println!` while holding a guard is harmless in a toy. In your server, it is the mistake this stage is about.

### Steps

1. Check where every guard in your program is dropped. No socket call may happen while one is alive. That includes `KEYS`.
2. Split your store's commands into those that need `&Store` and those that need `&mut Store`. Let the type system enforce it.
3. Replace the `Mutex` with an `RwLock`, taking the kind of guard each command needs.
4. Do not "upgrade" by reading, unlocking and then writing based on what you read. That is stage 5's bug again. A command that might write takes the write lock from the start.

### Check

```console
$ python3 -c 'print("SET big " + "x"*4000)' | nc 127.0.0.1 7700
OK
```

Then, in one terminal, ask for the value many times into a program that does not read:

```bash
( yes 'GET big' | head -n 100000; sleep 60 ) | nc 127.0.0.1 7700 | sleep 60
```

In another, `printf 'SET x 1\n' | nc 127.0.0.1 7700` still answers `OK` at once. Run the harness with `--stage readers`.

### Hints

<details>
<summary>Hint 1</summary>

`RwLock::read` gives a guard that derefs to `&T` only, so the compiler rejects a write under it. Two methods on the store, one with `&self` and one with `&mut self`, map onto the two guards.
</details>

<details>
<summary>Hint 2</summary>

A method on `Command` that says whether it only reads keeps the decision in one place.
</details>

### Pitfalls

- A reply that holds a reference into the map. It forces the guard to live until the reply is written.
- Assuming `RwLock` is faster because it sounds it.

### Go further

Write a small load generator with a few threads and a chosen share of reads. Compare `Mutex` and `RwLock`, in release mode, at 50%, 90% and 99% reads, with small and with large values. Then try splitting the store into several shards, each with its own lock, and measure again. What happens to `KEYS`, `SIZE` and `RENAME`?

## Stage 9: Be the client too (`client`)

### Goal

Each command of the [command line](SPEC.md#command-line) works against a running server (**R19**, **R20**).

### Concepts

- **The client is a translator**: arguments to one line, one reply to output and an exit status.
- **Injection.** An argument holding CR LF would become a second command. Check arguments before you connect. This is the same attack that hits HTTP headers, SMTP and SQL, in its smallest form.
- **"No" is not a failure.** A missing key gets status 1, a broken connection 3, so that a shell script can tell them apart.

Read [The client](SPEC.md#the-client) and [Client output](SPEC.md#client-output).

### Steps

1. Add the subcommands. Reuse your key, value and number checks from the server.
2. Connect with a timeout, set read and write timeouts, send one line.
3. Parse the reply into a type, the other direction of your reply formatting. Read lines with a bound.
4. A connection that ends before the CRLF is a failure, even if something arrived.
5. Write values to standard output as bytes.

### Check

```console
$ stash set k 'two words'; stash get k; stash get nope; echo $?
two words
stash: error: not found
1
```

Run the harness with `--stage client`.

### Hints

<details>
<summary>Hint 1</summary>

[`ToSocketAddrs`](https://doc.rust-lang.org/std/net/trait.ToSocketAddrs.html) resolves a name to addresses, and [`connect_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.connect_timeout) takes one at a time.
</details>

<details>
<summary>Hint 2</summary>

`allow_hyphen_values` on a clap argument lets `-5` be a value rather than a flag.
</details>

<details>
<summary>Hint 3</summary>

[`std::io::stdout().write_all`](https://doc.rust-lang.org/std/io/fn.stdout.html) writes bytes; `println!` cannot. On Unix, [`OsStringExt`](https://doc.rust-lang.org/std/os/unix/ffi/trait.OsStringExt.html) keeps a non-UTF-8 argument intact, if you want to go that far.
</details>

### Pitfalls

- Panicking when standard output is closed early, as in `stash keys | head -1`. Handle the write error.

### Go further

Add `--raw` to `get`, which leaves out the final newline.

## Stage 10: A shell (`shell`)

### Goal

`stash shell` sends the lines you give it and prints the replies (**R21**).

### Concepts

- **Request and reply, one at a time**, over one connection: the simplest client that reuses a connection.
- **Knowing when a reply ends.** Every reply is one line except a listing. Look at what comes back to decide.
- **Flushing.** When standard output is a pipe, it may be buffered. A person or a program waiting for the reply must get it now.

### Steps

1. Read standard input by lines, as bytes.
2. Send each non-empty line, read its whole reply, print it, flush.
3. Stop on `BYE` or end of input. A server that closes on you otherwise is a failure.

### Check

```console
$ printf 'set a 1\nincr a\nkeys\nquit\n' | stash shell
OK
VALUE 2
KEY a
END
BYE
```

Run the harness with `--stage shell`.

### Hints

<details>
<summary>Hint 1</summary>

[`BufRead::read_until`](https://doc.rust-lang.org/std/io/trait.BufRead.html#method.read_until) on a locked standard input gives bytes, line by line.
</details>

### Pitfalls

- Sending all input first and reading afterwards. With enough input, both sides block on a full buffer.

### Go further

Show a `stash> ` prompt only when standard input is a terminal ([`IsTerminal`](https://doc.rust-lang.org/std/io/trait.IsTerminal.html)).

## Stage 11: Read a configuration file (`config`)

### Goal

Every setting comes from a flag, the environment, the file or a default, in that order (**R3**).

### Concepts

The pattern from tutorial 03: clap arguments are `Option<T>` with `env` attached and **no** clap default; a `serde` struct mirrors the file with [`deny_unknown_fields`](https://serde.rs/container-attrs.html#deny_unknown_fields); one pure function merges them.

Read [Configuration](SPEC.md#configuration).

### Steps

1. Attach the environment variables.
2. Define the file structure with its `[server]` and `[client]` tables.
3. Write the merge, and unit test it.
4. Apply the same range checks to file values as to flags, and name the key in the message.

### Check

```bash
printf '[server]\nmax_keys = 1\n' > stash.toml
```

```bash
cargo run -- serve --config stash.toml
```

Storing a second key gives `ERR store full`. With `--max-keys 2` added, it does not. Run the harness with `--stage config`.

### Hints

<details>
<summary>Hint 1</summary>

[`Option::or`](https://doc.rust-lang.org/std/option/enum.Option.html#method.or) then [`unwrap_or`](https://doc.rust-lang.org/std/option/enum.Option.html#method.unwrap_or) reads like the precedence rule.
</details>

### Pitfalls

- Printing only the outer error. With `anyhow`, `{:#}` shows the causes.

### Go further

Print the effective settings at `debug` level, with where each came from.

## Stage 12: Stop cleanly (`shutdown`)

### Goal

Ctrl-C closes every connection and the server exits with status 0 (**R4**).

### Concepts

- **Blocked threads cannot read a flag.** A thread waiting in `read` or `write` has to be woken, or has to wait in short slices.
- **Commands are atomic**, so whenever a thread stops, the store is whole. It is also about to be forgotten.

### Steps

1. Install the handler. It tells the accept loop to stop.
2. Choose how to wake the accept loop: a non-blocking listener that you poll, or a connection to yourself from the handler.
3. Choose how to wake the connections: a registry of streams that you shut down, or short read slices and a flag. Which of the two can also wake a thread blocked in `write`?
4. Wait for the connection threads before returning from the library.

### Check

Start the server, leave `nc 127.0.0.1 7700` open in another terminal, and press Ctrl-C. Both end at once, and `echo $?` prints `0`. Then run the whole suite by leaving out `--stage`.

### Hints

<details>
<summary>Hint 1</summary>

[`TcpStream::try_clone`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.try_clone) gives a second handle to the same socket, and [`shutdown(Shutdown::Both)`](https://doc.rust-lang.org/std/net/enum.Shutdown.html) on it wakes the thread using the first.
</details>

<details>
<summary>Hint 2</summary>

A registry is shared state like your store: a lock, held briefly. Remove each entry when its connection ends, or the clones keep sockets open.
</details>

### Pitfalls

- A registry clone that outlives its thread: the client never sees end of stream.
- On macOS and some other systems, a stream accepted from a non-blocking listener is non-blocking too. Call [`set_nonblocking(false)`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.set_nonblocking).
- `process::exit` in the handler.

### Go further

Save the store to a file on shutdown and load it on start. Write to a temporary file and rename it, so that a crash cannot leave half a file.

## Finishing

Go through the [acceptance criteria](SPEC.md#acceptance-criteria):

```bash
cargo fmt --check
```

```bash
cargo clippy --all-targets -- -D warnings
```

```bash
cargo test
```

Then search your code for `unwrap`, `expect`, `[` indexing and `panic!`. For each, ask what input could reach it. And for each place you take a lock, say out loud when it is released.
