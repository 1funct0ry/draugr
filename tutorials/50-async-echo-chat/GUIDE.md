# 50. Async echo and chat: guide

Seventeen stages. Stages 1 to 12 build the server, stages 13 to 16 the three clients, and the last adds the configuration file. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R14** refer to it.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new hubbub
```

```bash
cd hubbub
```

Add these dependencies to `Cargo.toml`:

```toml
[dependencies]
anyhow = "1.0.105"
clap = { version = "4.6.10", features = ["derive", "env"] }
serde = { version = "1.0.230", features = ["derive"] }
thiserror = "2.0.24"
tokio = { version = "1.55.0", features = ["rt-multi-thread", "macros", "net", "io-util", "io-std", "time", "sync", "signal"] }
tokio-util = { version = "0.7.20", features = ["rt"] }
toml = "1.2.3"
tracing = "0.1.45"
tracing-subscriber = { version = "0.3.24", features = ["env-filter"] }

[dev-dependencies]
tokio = { version = "1.55.0", features = ["test-util"] }
```

| Crate | Why |
|---|---|
| [`tokio`](https://docs.rs/tokio) | The runtime: tasks, sockets, timers, channels and signals |
| [`tokio-util`](https://docs.rs/tokio-util) | [`CancellationToken`](https://docs.rs/tokio-util/latest/tokio_util/sync/struct.CancellationToken.html) and [`TaskTracker`](https://docs.rs/tokio-util/latest/tokio_util/task/task_tracker/struct.TaskTracker.html) |
| [`clap`](https://docs.rs/clap) | Command line parsing; its `env` feature reads environment variables too |
| [`thiserror`](https://docs.rs/thiserror) | Error types for your library |
| [`anyhow`](https://docs.rs/anyhow) | Adding context to errors in the binary |
| [`tracing`](https://docs.rs/tracing), [`tracing-subscriber`](https://docs.rs/tracing-subscriber) | Diagnostics on stderr, the usual choice beside tokio |
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | The configuration file (stage 17) |

`tokio-util` also has a line codec. **Do not use it here.** Writing a line reader that survives cancellation is one of the things this tutorial is about.

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs       parse arguments, set up logging, build the runtime, choose the exit code
  lib.rs        declares the modules
  line.rs       reading bounded lines, used by server and chat client
  proto.rs      commands, replies, nicknames
  room.rs       who is here, and delivering to them; no sockets
  server.rs     listeners, connection limit, shutdown
  echo.rs       one echo connection
  session.rs    one chat connection
  client.rs     the chat and echo clients
  load.rs       the load tool
  config.rs     the configuration file and precedence
```

Keep the package name `hubbub`, so that log lines read as in the spec.

To run the harness, stay in the Draugr repository and point it at your binary:

```bash
cargo run -p draugr-harness -- 50 --bin /path/to/hubbub/target/debug/hubbub --stage listen
```

`--stage` runs every stage up to and including the one named, so earlier work stays checked. Run `cargo build` in your project first.

Run these in your project as you go, not only at the end:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

## Stage 1: Command line and two listeners (`listen`)

### Goal

`hubbub serve` binds both ports on a tokio runtime and logs both addresses (**R1**, **R2**).

### Concepts

- **A future does nothing until it is awaited.** An `async fn` returns a value that describes work. A **runtime** polls it: it asks "can you make progress?", and the future answers "done" or "wake me when this socket is ready". It is the event loop of tutorial 49, written once and shared by everyone.
- **A runtime has to be started.** [`#[tokio::main]`](https://docs.rs/tokio/latest/tokio/attr.main.html) does it for you; [`runtime::Builder`](https://docs.rs/tokio/latest/tokio/runtime/struct.Builder.html) lets you do it yourself, and see the error if it fails.

Read the first chapters of the [tokio tutorial](https://tokio.rs/tokio/tutorial), up to "Spawning".

### Steps

1. Define the command line with `clap`'s derive API: `--help`, `--version`, and the four subcommands. The three clients may report "not yet" for now.
2. Set up `tracing_subscriber` in `main`: write to stderr, and read the level from `RUST_LOG`, with `info` for `serve` when it is unset.
3. In the library, bind both listeners, then log `listening on HOST:PORT (echo)` and `(chat)` with the address each one actually got. Then wait for ever.
4. Make `main` return an [`ExitCode`](https://doc.rust-lang.org/std/process/struct.ExitCode.html): 1 if you cannot bind, with a message that names the address.

### Check

```console
$ hubbub serve
2026-12-26T17:00:00.000000Z  INFO hubbub::server: listening on 127.0.0.1:7007 (echo)
2026-12-26T17:00:00.000000Z  INFO hubbub::server: listening on 127.0.0.1:7879 (chat)
```

Your timestamps and module path will differ. Then run the harness with `--stage listen`.

### Hints

<details>
<summary>Hint 1</summary>

[`tokio::net::TcpListener`](https://docs.rs/tokio/latest/tokio/net/struct.TcpListener.html) looks much like the `std` one, with `.await` after `bind`. [`std::future::pending`](https://doc.rust-lang.org/std/future/fn.pending.html) is a future that never finishes.
</details>

<details>
<summary>Hint 2</summary>

[`EnvFilter`](https://docs.rs/tracing-subscriber/latest/tracing_subscriber/filter/struct.EnvFilter.html) reads `RUST_LOG`. The formatting subscriber writes to stdout unless you give it another writer.
</details>

### Pitfalls

- Binding with `std::net::TcpListener` inside async code. It compiles, and then blocks a runtime thread.

### Go further

Build the runtime by hand with `new_current_thread`. Keep it in mind: in later stages, try both.

## Stage 2: Echo, one task per connection (`echo`)

### Goal

The echo port returns every byte, for any number of clients at once (**R3**, **R4**, **R23**).

### Concepts

- **A task is a future the runtime drives on its own.** [`tokio::spawn`](https://docs.rs/tokio/latest/tokio/task/fn.spawn.html) starts one. It costs a small allocation, not a thread with its own stack, so one per connection is fine for thousands.
- **A few threads run many tasks.** A task only gives up its thread at an `.await` that has to wait. Code that blocks without awaiting stops every task on that thread.
- **Reading and writing** come from the extension traits [`AsyncReadExt`](https://docs.rs/tokio/latest/tokio/io/trait.AsyncReadExt.html) and [`AsyncWriteExt`](https://docs.rs/tokio/latest/tokio/io/trait.AsyncWriteExt.html).

Read [The echo service](SPEC.md#the-echo-service).

### Steps

1. Loop on `accept` for the echo listener and spawn a task for each connection. An error from `accept` is logged, not fatal.
2. In the task: read into a buffer of fixed size, write what you got, stop at end of stream or on an error.
3. A task's error has nowhere to go unless you send it somewhere. Log it inside the task.

### Check

```console
$ printf 'hello\nworld\n' | nc 127.0.0.1 7007
hello
world
```

macOS's `nc` then waits; press Ctrl-C, or add `-N` on Linux to half-close at end of input. Run the harness with `--stage echo`.

### Hints

<details>
<summary>Hint 1</summary>

`read` returning `Ok(0)` means the client has finished sending. [`write_all`](https://docs.rs/tokio/latest/tokio/io/trait.AsyncWriteExt.html#method.write_all) takes care of short writes.
</details>

<details>
<summary>Hint 2</summary>

[`tokio::io::copy`](https://docs.rs/tokio/latest/tokio/io/fn.copy.html) with [`TcpStream::split`](https://docs.rs/tokio/latest/tokio/net/struct.TcpStream.html#method.split) is very short. Stage 9 needs a deadline on each read and each write, so a loop of your own will serve you better.
</details>

### Pitfalls

- Awaiting the connection's work directly in the accept loop: one client at a time again.
- A buffer that grows with what the client sends.

### Go further

Add a `std::thread::sleep` to the echo task and connect two clients on a `current_thread` runtime. Then use [`tokio::time::sleep`](https://docs.rs/tokio/latest/tokio/time/fn.sleep.html). Explain the difference to yourself, then remove both.

## Stage 3: The chat listener and `select!` (`greet`)

### Goal

The chat port greets, answers `PING` and `QUIT`, and refuses unknown commands (**R5**, **R6**, **R21**).

### Concepts

- **Two listeners, two loops.** You can spawn each accept loop as a task, or write one loop that waits on both with [`select!`](https://docs.rs/tokio/latest/tokio/macro.select.html), which runs the branch that is ready first and **drops** the other futures.
- **A polite close.** See [Leaving](SPEC.md#leaving): why `BYE` can be lost if you just drop the socket.

Read [Commands and replies](SPEC.md#commands-and-replies).

### Steps

1. Accept chat connections and give each its own task. Send `HELLO hubbub 1`.
2. Read lines and answer `PING`, `QUIT`, the empty line, and everything else with `ERR unknown`. A [`BufReader`](https://docs.rs/tokio/latest/tokio/io/struct.BufReader.html) with `read_line` is good enough for one stage.
3. After `BYE`: shut down the writing side, then read and discard until end of stream or for 2 seconds.

### Check

```console
$ printf 'PING\r\nhello\r\nQUIT\r\n' | nc 127.0.0.1 7879
HELLO hubbub 1
PONG
ERR unknown unknown command
BYE quit
```

Run the harness with `--stage greet`.

### Hints

<details>
<summary>Hint 1</summary>

[`into_split`](https://docs.rs/tokio/latest/tokio/net/struct.TcpStream.html#method.into_split) gives a read half and a write half that you can own separately. [`AsyncWriteExt::shutdown`](https://docs.rs/tokio/latest/tokio/io/trait.AsyncWriteExt.html#method.shutdown) half-closes.
</details>

<details>
<summary>Hint 2</summary>

[`tokio::time::timeout`](https://docs.rs/tokio/latest/tokio/time/fn.timeout.html) wraps any future. When the time is up it drops the future: that is the simplest form of cancellation.
</details>

### Pitfalls

- Writing `\n` where the specification says CRLF.
- Trusting `read_line` with a stranger: it has no limit. The next stage replaces it.

### Go further

Read [the `select!` documentation](https://docs.rs/tokio/latest/tokio/macro.select.html) on `biased;`. When would polling the branches in a fixed order be a problem?

## Stage 4: A line reader that can be interrupted (`lines`)

### Goal

Lines are framed whatever way they arrive, long lines and bad UTF-8 are refused, and the session goes on (**R7**, **R13**).

### Concepts

- **Cancel safety.** In stage 6 the session waits for a line *or* for news from the room. When the news wins, the future that was reading the line is dropped. Anything that future had read and kept **inside itself** is gone.
- **The rule that follows:** progress lives in your struct, not in the future. A future that is dropped and created again must carry on where the last one stopped.
- **Which tokio reads are safe to drop?** The `select!` documentation lists them. [`read`](https://docs.rs/tokio/latest/tokio/io/trait.AsyncReadExt.html#method.read) and [`fill_buf`](https://docs.rs/tokio/latest/tokio/io/trait.AsyncBufReadExt.html#method.fill_buf) are; [`read_line`](https://docs.rs/tokio/latest/tokio/io/trait.AsyncBufReadExt.html#method.read_line) and [`read_exact`](https://docs.rs/tokio/latest/tokio/io/trait.AsyncReadExt.html#method.read_exact) are not.
- **Bytes first.** Split at LF on bytes, and only then ask whether a line is UTF-8.

Read [Framing](SPEC.md#framing).

### Steps

1. Write a line reader over any [`AsyncRead`](https://docs.rs/tokio/latest/tokio/io/trait.AsyncRead.html), so that you can test it without a socket. A shape to aim at:

   ```rust,ignore
   pub enum Event { Line(Vec<u8>), TooLong, Eof }

   pub struct LineReader<R> { /* your fields */ }

   impl<R: tokio::io::AsyncRead + Unpin> LineReader<R> {
       /// Cancel safe.
       pub async fn next_line(&mut self) -> std::io::Result<Event> {
           todo!()
       }
   }
   ```

2. Keep at most one line's worth of bytes. Report an over-long line once, then discard up to the next LF.
3. In `proto.rs`, turn a line into a value that says which command it is.
4. Test the reader with [`tokio::io::duplex`](https://docs.rs/tokio/latest/tokio/io/fn.duplex.html): write half a line, call `next_line` inside a short `timeout` so that it is cancelled, write the rest, call it again.

### Check

```console
$ (printf 'PI'; sleep 1; printf 'NG\r\n'; printf '\xff\r\n'; sleep 1) | nc 127.0.0.1 7879
HELLO hubbub 1
PONG
ERR utf8 not valid UTF-8
```

Run the harness with `--stage lines`.

### Hints

<details>
<summary>Hint 1</summary>

Ask of each `.await` in your function: if execution stops here for ever, where are the bytes? They must all be reachable from `self`.
</details>

<details>
<summary>Hint 2</summary>

One `.await` on a cancel-safe read, followed by moving what arrived into `self` with no further `.await` in between, cannot lose anything. The same reader must also remember that it is in the middle of discarding.
</details>

### Pitfalls

- A local `Vec` that collects the line inside `next_line`. Every test passes until stage 6.
- Treating the limit as applying to one read. It applies to the line.

### Go further

Feed your reader every way of splitting one input into two writes.

## Stage 5: Join and list the room (`join`)

### Goal

`JOIN` takes a unique nickname; `WHO` lists the room (**R8**, **R9**).

### Concepts

- **Shared state between tasks** goes behind an [`Arc`](https://doc.rust-lang.org/std/sync/struct.Arc.html). For a short critical section with no `.await` in it, a [`std::sync::Mutex`](https://doc.rust-lang.org/std/sync/struct.Mutex.html) is the right lock, even here. Read [which mutex to use](https://docs.rs/tokio/latest/tokio/sync/struct.Mutex.html#which-kind-of-mutex-should-you-use).
- **The alternative** is a task that owns the room and takes requests from a channel. Both are sound. Pick one, and be able to say why.

### Steps

1. In `room.rs`, keep the members, keyed by nickname without regard to case. No sockets here.
2. Give each session a state: not joined, or joined under a name.
3. Make sure the name is freed however the task ends, including by an error halfway.
4. Refuse what the state or the nickname rules forbid. Unit test the rules.

### Check

With `nc 127.0.0.1 7879`, type `JOIN alice` and `WHO`. In a second terminal, try `JOIN ALICE`. Run the harness with `--stage join`.

### Hints

<details>
<summary>Hint 1</summary>

A [`BTreeMap`](https://doc.rust-lang.org/std/collections/struct.BTreeMap.html) keyed by the lower-case name gives `WHO` its order for free.
</details>

<details>
<summary>Hint 2</summary>

A value whose [`Drop`](https://doc.rust-lang.org/std/ops/trait.Drop.html) takes the member out of the room runs on every way out, and also when a task is aborted.
</details>

### Pitfalls

- Checking that a name is free and then taking it in two separate lock sections.
- Holding a `std` lock guard across an `.await`. The compiler usually stops you in a spawned task; do not work around it.

### Go further

Write the other design too, and compare which is easier to test.

## Stage 6: Talk to the room (`room`)

### Goal

`SAY` reaches everyone else; joining and leaving are announced (**R10**, **R11**, **R14**).

### Concepts

- **The session now has two sources**: its socket and the room. It waits for both with `select!` in a loop.
- **A channel per member.** The room holds the sending end of a bounded [`mpsc`](https://docs.rs/tokio/latest/tokio/sync/mpsc/fn.channel.html) channel for each member; the session holds the receiving end. Putting an event into every channel while you hold the room's lock gives everyone the same order.
- **Why not [`broadcast`](https://docs.rs/tokio/latest/tokio/sync/broadcast/index.html)?** It is made for this, and it tells a slow receiver that it `Lagged`. Read its documentation, then think about private messages and about a sender receiving its own lines. You may still choose it, if you can meet the specification.

Read [Ordering](SPEC.md#ordering) and [States](SPEC.md#states).

### Steps

1. Give each member a queue. Send events with [`try_send`](https://docs.rs/tokio/latest/tokio/sync/mpsc/struct.Sender.html#method.try_send), which never waits. Ignore a full queue for now; stage 10 deals with it.
2. Turn the session into a loop around `select!` with two branches: a line from the client, and an event from the queue.
3. Write replies to your own commands straight to the socket, not through your queue.
4. Announce `LEFT` with the right reason.

### Check

Join two `nc` sessions and talk. Run the harness with `--stage room`.

### Hints

<details>
<summary>Hint 1</summary>

[`Receiver::recv`](https://docs.rs/tokio/latest/tokio/sync/mpsc/struct.Receiver.html#method.recv) is cancel safe, and so is your `next_line` if stage 4 is right.
</details>

<details>
<summary>Hint 2</summary>

Both branches borrow things at once. Keeping the reader, the writer and the receiver in separate variables keeps the borrow checker content.
</details>

### Pitfalls

- The body of a `select!` branch is **not** cancelled by the other branches, but nothing else is watched while it runs. Remember this for stage 10.
- Using `else` or a closed channel in a way that spins the loop.

### Go further

Read about [`tokio::pin!`](https://docs.rs/tokio/latest/tokio/macro.pin.html): when must a future survive several turns of a `select!` loop instead of being recreated?

## Stage 7: Private messages and careful parsing (`private`)

### Goal

`MSG` reaches one person; every bad parameter and control character is refused (**R12**, **R13**).

### Concepts

- **Parse once, at the edge.** If `proto.rs` turns bytes into a command or an error, the session never looks at raw text again.
- **Order of checks** matters when two things are wrong at once; see [Errors](SPEC.md#errors).

### Steps

1. Add `MSG`, delivered through the same queue as room events.
2. Parse parameters exactly: one space between words, nothing surplus. Define your errors with `thiserror`, each knowing its `ERR` line.
3. Refuse control characters in a `text`. TAB is allowed.
4. Unit test the parser with the table in the specification.

### Check

```console
$ (printf 'JOIN alice\r\nMSG alice note\r\n'; sleep 1; printf 'MSG bob hi\r\nSAY\r\nQUIT\r\n') | nc 127.0.0.1 7879
HELLO hubbub 1
OK JOIN alice
PRIVATE alice note
ERR nouser no such user
ERR syntax bad parameters
BYE quit
```

The pause matters: `PRIVATE` travels through your queue, and a `QUIT` sent right behind it may win. Run the harness with `--stage private`.

### Hints

<details>
<summary>Hint 1</summary>

[`str::split_once`](https://doc.rust-lang.org/std/primitive.str.html#method.split_once) on a single space is exact where `split_whitespace` is forgiving. [`char::is_control`](https://doc.rust-lang.org/std/primitive.char.html#method.is_control) covers both ranges.
</details>

### Pitfalls

- A message to yourself that deadlocks because you wait on your own queue while holding the lock.

### Go further

Fuzz the parser with random bytes and check that it never panics.

## Stage 8: Delayed messages (`later`)

### Goal

`LATER` says its text after a delay, `CANCEL` stops it, and leaving cancels everything that waits (**R15**, **R16**).

### Concepts

- **A set of tasks you own.** A [`JoinSet`](https://docs.rs/tokio/latest/tokio/task/struct.JoinSet.html) holds tasks, hands back their results as they finish, and **aborts them all when it is dropped**. A set that lives in the session dies with the session.
- **Cancelling one task**: spawning into the set gives you an [`AbortHandle`](https://docs.rs/tokio/latest/tokio/task/struct.AbortHandle.html).
- **Cancellation happens at an `.await`.** An aborted task stops the next time it would wait, or never if it has finished.

### Steps

1. A waiting message is a task that sleeps and then returns its id and text.
2. Add a third branch to the session's `select!`: the next finished task. Say the text to the room from the session, then send `SENT`.
3. Keep what you need to find a waiting message by its id, and to count how many wait.
4. Handle `CANCEL`, the limit of 8, and `ERR nolater`.

### Check

Join two sessions and type `LATER 5 tea` in one. Then again with `CANCEL`. Run the harness with `--stage later`.

### Hints

<details>
<summary>Hint 1</summary>

`join_next` returns `None` at once when the set is empty. `select!` accepts a condition on a branch: `, if` followed by an expression.
</details>

<details>
<summary>Hint 2</summary>

A task can finish a moment before you cancel it, with its result still unread in the set. After `OK CANCEL` the text must never be said, so decide from your own record of what is waiting, not from the task.
</details>

### Pitfalls

- Sleeping inside the session loop. Nothing else happens until you wake.
- `tokio::spawn` without keeping the handle: the message outlives its author.

### Go further

Do it without tasks, using [`sleep_until`](https://docs.rs/tokio/latest/tokio/time/fn.sleep_until.html) on the earliest due time. Which do you prefer?

## Stage 9: Deadlines (`timeouts`)

### Goal

Clients that never join, or go silent, are removed, on both ports (**R17**).

### Concepts

- **A deadline is a point in time, not a duration.** A `timeout` around "the next event" starts again at every event. Store an [`Instant`](https://docs.rs/tokio/latest/tokio/time/struct.Instant.html) and sleep until it.
- **Testing time.** With [`start_paused`](https://docs.rs/tokio/latest/tokio/attr.test.html#configure-the-runtime-to-start-with-time-paused), tokio's clock jumps to the next timer whenever there is nothing else to do, so a ten-minute timeout tests in milliseconds.

Read [Timing](SPEC.md#timing).

### Steps

1. Add `--join-timeout` and `--idle-timeout`.
2. Give the chat session one more `select!` branch for its current deadline: join before `JOIN`, idle after. Move the idle deadline only when a complete line arrives.
3. Give each echo read a time limit.
4. Write a test on the paused clock. Run a session over a `duplex` pipe: make your session function generic over its reader and writer.

### Check

```bash
hubbub serve --join-timeout 3
```

Connect with `nc` and wait: `BYE join-timeout`. Run the harness with `--stage timeouts`.

### Hints

<details>
<summary>Hint 1</summary>

Tokio's own `Instant` follows the paused clock; `std::time::Instant` does not.
</details>

### Pitfalls

- Restarting the idle clock when the *room* sends something. Silence is the client's.
- A test on the paused clock that also uses real sockets: time may jump while bytes are still on their way.

### Go further

Test that a `LATER 3600` is said, without waiting an hour.

## Stage 10: Readers that do not read (`slow`)

### Goal

A full queue or a stuck write removes that client and no other (**R18**, **R19**).

### Concepts

- **Backpressure.** When a client stops reading, its socket buffer fills, and then `write_all` waits. That is right for echo: stop reading until you can write. In a room it is not: one person must not slow the others, so the queue is bounded and overflowing it means removal.
- **Cancelling a stuck write.** The session is inside a `select!` branch body, awaiting a write. It will not look at anything else. Someone outside must be able to interrupt it: a [`CancellationToken`](https://docs.rs/tokio-util/latest/tokio_util/sync/struct.CancellationToken.html) that the room cancels, raced against the write.
- **Is `write_all` cancel safe?** No: some bytes may be out. It does not matter for a connection you are about to close.

Read [Slow clients](SPEC.md#slow-clients).

### Steps

1. Give each member a token along with its queue. On `try_send` failing because the queue is full, remove the member and cancel its token.
2. Removing a member announces `LEFT ... slow`, which goes into other queues and may overflow one of them. Handle that without recursion that can run away.
3. Make every write by the server wait for three things: the write itself, `write_timeout`, and the token.
4. Do the same time limit on echo writes.

### Check

```bash
hubbub serve --queue 16
```

Join two sessions with `nc`, suspend one with Ctrl-Z, and paste a lot of `SAY` lines into the other (or let the harness do it: `--stage slow`). You should see `LEFT ... slow`, and the talker must never stall.

### Hints

<details>
<summary>Hint 1</summary>

One helper that does "write this, unless the deadline passes or the token is cancelled" keeps the session readable.
</details>

<details>
<summary>Hint 2</summary>

[`TrySendError`](https://docs.rs/tokio/latest/tokio/sync/mpsc/error/enum.TrySendError.html) says whether the queue is full or the receiver is gone. They are not the same event.
</details>

### Pitfalls

- [`send`](https://docs.rs/tokio/latest/tokio/sync/mpsc/struct.Sender.html#method.send) on a full channel waits. Inside the room that stalls everyone.
- An unbounded channel: the queue is then your memory.

### Go further

Count the bytes queued rather than the lines. Which is the better limit?

## Stage 11: Limit connections (`limit`)

### Goal

At most `max_connections` at a time, over both ports (**R20**).

### Concepts

- **A [`Semaphore`](https://docs.rs/tokio/latest/tokio/sync/struct.Semaphore.html)** holds a number of permits. Take one per connection; it returns when dropped.
- [`try_acquire_owned`](https://docs.rs/tokio/latest/tokio/sync/struct.Semaphore.html#method.try_acquire_owned) refuses at once instead of waiting, and gives a permit a task can own.

### Steps

1. Add `--max-connections` and share one semaphore between both accept paths.
2. Move the permit into the connection's task.
3. Over the limit: echo closes; chat says `ERR full` and closes politely, **without holding up the accept loop**.

### Check

```bash
hubbub serve --max-connections 1
```

Connect twice. Run the harness with `--stage limit`.

### Hints

<details>
<summary>Hint 1</summary>

A permit bound to `_` is dropped on that very line. Give it a name.
</details>

### Pitfalls

- Draining a refused client inside the accept loop: two seconds in which nobody else gets in.
- Spawning without bound to refuse. Think about what a flood of connections costs.

### Go further

Wait for a permit *before* calling `accept` instead. What does a client see then?

## Stage 12: Shut down cleanly (`shutdown`)

### Goal

On Ctrl-C everyone is told, every task ends, and the exit status is 0 (**R22**, **R24**).

### Concepts

- **[`tokio::signal::ctrl_c`](https://docs.rs/tokio/latest/tokio/signal/fn.ctrl_c.html)** is a future like any other.
- **Tell, wait, then force.** A token says "please finish"; a [`TaskTracker`](https://docs.rs/tokio-util/latest/tokio_util/task/task_tracker/struct.TaskTracker.html) lets you wait until all have; a timeout bounds the wait. Read [graceful shutdown](https://tokio.rs/tokio/topics/shutdown).
- **A dropped runtime drops every task** at its current `.await`. That is the last resort, not the plan.

### Steps

1. Create the server's token. Each connection gets a [`child_token`](https://docs.rs/tokio-util/latest/tokio_util/sync/struct.CancellationToken.html#method.child_token), so that removing one client and stopping all work the same way.
2. On Ctrl-C: stop both accept loops, cancel, and wait for the tracker, for less than 5 seconds.
3. A chat session that is told to stop writes what is already queued, then `BYE shutdown`. Keep this distinct from being removed as slow, which writes nothing.
4. Log joins and leaves with the address. Never log what people say.

### Check

Join with `nc`, press Ctrl-C in the server's terminal, and see `BYE shutdown`. Then:

```bash
echo $?
```

prints `0`. Run the harness with `--stage shutdown`.

### Hints

<details>
<summary>Hint 1</summary>

[`try_recv`](https://docs.rs/tokio/latest/tokio/sync/mpsc/struct.Receiver.html#method.try_recv) empties a queue without waiting.
</details>

<details>
<summary>Hint 2</summary>

The tracker's `wait` returns only after you `close` it and it is empty.
</details>

### Pitfalls

- A stuck write that ignores shutdown. Bound the last writes too.
- Announcing `LEFT` for everyone while shutting down.

### Go further

Handle SIGTERM too, with [`tokio::signal::unix`](https://docs.rs/tokio/latest/tokio/signal/unix/index.html).

## Stage 13: The echo client (`echo-client`)

### Goal

`hubbub echo` pipes standard input through an echo service (**R25**, **R32**).

### Concepts

- **Two directions at once.** If you send everything before reading, a large input fills every buffer and both ends wait for ever. Run sending and receiving concurrently: [`join!`](https://docs.rs/tokio/latest/tokio/macro.join.html), [`try_join!`](https://docs.rs/tokio/latest/tokio/macro.try_join.html), `select!` or two tasks.
- **`tokio::io::stdin` cannot be cancelled.** It reads on a helper thread, and the runtime waits for that thread when it shuts down. Read its [documentation](https://docs.rs/tokio/latest/tokio/io/fn.stdin.html), which says what to do instead.

Read [The echo client](SPEC.md#the-echo-client).

### Steps

1. Connect with a time limit.
2. Read standard input on a thread of your own and pass blocks to async code over a bounded channel.
3. Send, half-close at end of input, and copy the socket to standard output, flushing as you go.
4. Decide what ends the program, and with which status.

### Check

```console
$ echo 'over and back' | hubbub echo
over and back
```

```bash
head -c 50000000 /dev/urandom > /tmp/blob && hubbub echo < /tmp/blob | cmp - /tmp/blob && echo same
```

Run the harness with `--stage echo-client`.

### Hints

<details>
<summary>Hint 1</summary>

[`blocking_send`](https://docs.rs/tokio/latest/tokio/sync/mpsc/struct.Sender.html#method.blocking_send) is how an ordinary thread waits for room in a tokio channel.
</details>

### Pitfalls

- Never joining a thread that is blocked on standard input.
- The `--timeout` clock belongs only to the time after your input has ended.

### Go further

Compare the time for the file above with `nc`.

## Stage 14: The chat client, listening (`chat-client`)

### Goal

`hubbub chat` joins, prints everything safely, and exits with the right status (**R26** to **R29**, **R31**, **R32**).

### Concepts

- **One deadline for the handshake**, then none.
- **Never print a stranger's bytes to a terminal as they are.** Escape sequences can rewrite your screen.

Read [The chat client](SPEC.md#the-chat-client).

### Steps

1. Check the nickname before connecting.
2. Connect, expect `HELLO`, send `JOIN`, expect the answer, all within `--timeout`.
3. Reuse your line reader with the server's limit. Parse server lines into values, and format them in a function you can unit test.
4. Map each ending to an exit status, with a `thiserror` enum.

### Check

Run the server and `hubbub chat alice`, and talk to it from `nc`. Run the harness with `--stage chat-client`.

### Hints

<details>
<summary>Hint 1</summary>

[`String::from_utf8_lossy`](https://doc.rust-lang.org/std/string/struct.String.html#method.from_utf8_lossy) handles invalid bytes; you still have to replace the control characters.
</details>

### Pitfalls

- Printing each `USER` line as it comes instead of one line for the whole reply.
- Forgetting to flush standard output when it is a pipe.

### Go further

Show the time beside each line.

## Stage 15: The chat client, typing (`chat-input`)

### Goal

What you type becomes commands, and the connection stays alive (**R30**, **R33**).

### Concepts

- **The client is the server's session in reverse**: a `select!` over the socket, your keyboard's channel and a keepalive timer.

### Steps

1. Start the input thread only after `OK JOIN`.
2. Translate lines with a pure function, and test it against the table.
3. At end of input send `QUIT` and keep reading.
4. Send `PING` after `keepalive` seconds without sending.

### Check

Two `hubbub chat` sessions side by side. Run the harness with `--stage chat-input`.

### Hints

<details>
<summary>Hint 1</summary>

The keepalive is a deadline again: move it each time you send.
</details>

### Pitfalls

- Reading standard input without a limit on line length.
- A branch for a closed channel that is ready for ever. Disable it once input has ended.

### Go further

Add a `ratatui` screen with the room on top and your input below. Keep the plain mode for pipes.

## Stage 16: The load tool (`load`)

### Goal

`hubbub load` runs many echo exchanges with a bound on how many at once, and can be interrupted (**R34**, **R35**).

### Concepts

- **Structured concurrency.** Every task you start is in a set that you collect from. None is left running when you return.
- **Bounding concurrency**: either a semaphore, or never more than `concurrency` tasks in the set.

Read [The load tool](SPEC.md#the-load-tool).

### Steps

1. Write one exchange as an `async fn` that returns a result. Send and receive at the same time.
2. Put a time limit around the whole of it.
3. Run `connections` of them in a `JoinSet`, never more than `concurrency` at once, and count the outcomes. A task that panics is a failure too.
4. On Ctrl-C, abort what runs and print the summary.

### Check

With `hubbub serve` running:

```console
$ hubbub load --connections 1000 --concurrency 200
ok=1000 failed=0 unfinished=0 bytes=1024000 elapsed_ms=61
```

Your time will differ. Then run it with `--concurrency 1000` against the default server, and explain what you see. Run the harness with `--stage load`.

> Point the load tool only at a server you run, or one you have permission to test.

### Hints

<details>
<summary>Hint 1</summary>

`select!` between `join_next` and `ctrl_c`. Create the `ctrl_c` future once and [pin](https://docs.rs/tokio/latest/tokio/macro.pin.html) it, outside the loop.
</details>

<details>
<summary>Hint 2</summary>

If your system reports too many open files, check `ulimit -n`.
</details>

### Pitfalls

- Spawning all 10000 tasks at once and letting each wait for a permit, when a loop could spawn them as room appears.
- Counting an aborted task as a failure.

### Go further

Report the median and 99th percentile of exchange times. Compare `current_thread` with the multi-thread runtime, built with `--release`.

## Stage 17: Configuration file (`config`)

### Goal

Every setting can come from a flag, the environment or a TOML file (**R36**).

### Concepts

- **Know where a value came from.** If `clap` fills in the default, you cannot tell it from a flag that was given. Keep the settings optional until you have merged all the sources.

Read [Configuration](SPEC.md#configuration).

### Steps

1. Define the file with `serde`, refusing unknown keys.
2. Merge: flag or environment (both from `clap`), then file, then default.
3. Check ranges on the result, so the file obeys the same rules as the flags.
4. Every configuration problem is exit status 2.

### Check

```bash
printf '[server]\nmax_connections = 1\n' > hubbub.toml && hubbub serve --config hubbub.toml
```

A second connection is refused. Run the harness without `--stage`: everything passes.

### Hints

<details>
<summary>Hint 1</summary>

[`#[serde(deny_unknown_fields)]`](https://serde.rs/container-attrs.html#deny_unknown_fields) and [`#[serde(default)]`](https://serde.rs/field-attrs.html#default).
</details>

### Pitfalls

- Reading the file with `std::fs` inside the runtime is harmless at start-up, but do not make a habit of it.

### Go further

Reload the limits on SIGHUP.

## Finishing

Check your work against the [acceptance criteria](SPEC.md#acceptance-criteria), including the integration tests. Then try `hubbub load --connections 1000 --concurrency 200` against your own server while two people chat on it.
