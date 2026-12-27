# 17. Chat server: guide

Fifteen stages. Stages 1 to 11 build the server, stages 12 to 14 the client, and the last adds the configuration file. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R9** refer to it.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new chatr
```

```bash
cd chatr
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
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | The configuration file (stage 15) |
| [`ctrlc`](https://docs.rs/ctrlc) | Running your code on Ctrl-C (stage 11) |

There is no chat crate and no async runtime. Threads and channels from `std` are enough.

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs       parse arguments, set up logging, call the library, choose the exit code
  lib.rs        declares the modules
  line.rs       reading bounded lines, used by server and client
  proto.rs      commands, replies, nicknames
  room.rs       who is here, and delivering to them; no sockets
  server.rs     accepting connections and running each one
  client.rs     the interactive session
  config.rs     the configuration file and precedence
```

Keep the package name `chatr`, so that log lines read as in the spec.

To run the harness, stay in the Draugr repository and point it at your binary:

```bash
cargo run -p draugr-harness -- 17 --bin /path/to/chatr/target/debug/chatr --stage greet
```

`--stage` runs every stage up to and including the one named, so earlier work stays checked. Run `cargo build` in your project first.

Run these in your project as you go, not only at the end:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

## Stage 1: Listen and greet (`greet`)

### Goal

`chatr serve` listens, logs its address and sends `HELLO chatr 1` to whoever connects (**R1** to **R3**).

### Concepts

- **The server speaks first.** A client learns at once that it has reached the right kind of server, or that there is no room.
- **Log the address you got**, not the one you asked for. With `--port 0` the system chooses.

Read [Protocol](SPEC.md#protocol) as far as "Framing".

### Steps

1. Define the command line with `clap`'s derive API: `--help`, `--version`, and two subcommands, `serve` and `join NICK`. `join` may report "not yet" for now.
2. Turn on `env_logger` in `main`, at `info` for `serve` when `RUST_LOG` is unset.
3. In the library, bind, log `listening on HOST:PORT`, and accept connections forever. Greet each one. You may close it straight away for now.
4. Make `main` return an [`ExitCode`](https://doc.rust-lang.org/std/process/struct.ExitCode.html): 1 if you cannot bind.

### Check

Start `chatr serve`, then in another terminal:

```bash
nc 127.0.0.1 7878
```

You see `HELLO chatr 1`. Then run the harness with `--stage greet`.

### Hints

<details>
<summary>Hint 1</summary>

[`TcpListener::local_addr`](https://doc.rust-lang.org/std/net/struct.TcpListener.html#method.local_addr) tells you where you are listening.
</details>

### Pitfalls

- Letting a failed `accept` or a failed greeting end the server. Log it and take the next client.
- Writing `\n` where the specification says CRLF.

### Go further

Run `chatr serve --port 0` twice. Which ports does your system pick?

## Stage 2: Read lines and answer them (`lines`)

### Goal

`PING` gets `PONG`, `QUIT` gets `BYE quit`, anything else gets `ERR unknown`, and a silent client delays nobody (**R4** to **R6**).

### Concepts

- **TCP has no lines.** One read may hold half a command, or five and a half. You need a buffer that lives as long as the connection.
- **Bytes first.** Split at LF on bytes; only then ask whether a line is UTF-8. A read can end in the middle of a two-byte character.
- **A thread per connection.** A `read` blocks its thread until that one client says something.

Read [Framing](SPEC.md#framing) and [Commands and replies](SPEC.md#commands-and-replies).

### Steps

1. Write a line reader that takes anything that implements [`Read`](https://doc.rust-lang.org/std/io/trait.Read.html), so that you can test it without a socket. It keeps at most 1024 bytes of an unfinished line; leave what happens beyond that for stage 7. A shape to aim at:

   ```rust,ignore
   pub enum Event { Line(Vec<u8>), TooLong, Eof }

   pub struct LineReader<R> { /* your fields */ }

   impl<R: std::io::Read> LineReader<R> {
       pub fn next_line(&mut self) -> std::io::Result<Event> {
           todo!()
       }
   }
   ```

2. In `proto.rs`, turn a line into a value that says which command it is. Handle `PING`, `QUIT` and the empty line now.
3. Give each accepted connection its own thread.
4. Unit test the reader with input that arrives one byte at a time.

### Check

```console
$ printf 'PING\r\nhello\r\nQUIT\r\nPING\r\n' | nc 127.0.0.1 7878
HELLO chatr 1
PONG
ERR unknown unknown command
BYE quit
```

Run the harness with `--stage lines`.

### Hints

<details>
<summary>Hint 1</summary>

[`std::thread::Builder::spawn`](https://doc.rust-lang.org/std/thread/struct.Builder.html#method.spawn) returns an error where `thread::spawn` would panic.
</details>

<details>
<summary>Hint 2</summary>

A reader for tests can be a small type of your own that hands out one byte of a slice per `read` call.
</details>

### Pitfalls

- Creating a new `BufReader` for each line: whatever it had read ahead is gone.
- [`read_line`](https://doc.rust-lang.org/std/io/trait.BufRead.html#method.read_line) has no limit on length, and fails on bytes that are not UTF-8.
- Forgetting that `read` can return `ErrorKind::Interrupted`, which means "try again".

### Go further

Send a command from `nc` with `-c`, so that lines end in CRLF. Then without. Your server should not care.

## Stage 3: Join the room (`join`)

### Goal

A client takes a nickname with `JOIN` and lists the room with `WHO`. Names are checked and unique (**R7**, **R8**).

### Concepts

- **Shared state.** Every connection's thread needs to see the same list of who is here. That is an [`Arc`](https://doc.rust-lang.org/std/sync/struct.Arc.html) around a [`Mutex`](https://doc.rust-lang.org/std/sync/struct.Mutex.html).
- **Check and insert under one lock.** If you lock to ask "is `bob` free?", unlock, and lock again to take it, two clients can both be told yes.
- **One key, one spelling.** Uniqueness ignores case, but `WHO` shows what the owner typed. A [`BTreeMap`](https://doc.rust-lang.org/std/collections/struct.BTreeMap.html) keyed by the lower-case name gives you both, already in order.
- **State per connection.** Some commands are allowed only before joining, some only after.

Read [Nicknames](SPEC.md#nicknames) and [Errors](SPEC.md#errors).

### Steps

1. In `proto.rs`, make a `Nick` type that can only be created from a valid name.
2. In `room.rs`, keep the registry: add a member, remove one, list them. Keep sockets out of this module.
3. Handle `JOIN` and `WHO`, and the errors `notjoined`, `joined`, `syntax`, `badnick` and `nickinuse`, in the order the specification gives.
4. Remove a member when its connection ends, whatever way it ends.

### Check

With the server running, join from two terminals with `nc` and type `WHO`:

```text
JOIN alice
OK JOIN alice
WHO
USERS 2
USER alice
USER bob
```

Run the harness with `--stage join`.

### Hints

<details>
<summary>Hint 1</summary>

A value whose [`Drop`](https://doc.rust-lang.org/std/ops/trait.Drop.html) removes the member runs on every way out of the thread, including the ones you have not thought of.
</details>

<details>
<summary>Hint 2</summary>

`lock` returns an error if another thread panicked while holding it. [`PoisonError::into_inner`](https://doc.rust-lang.org/std/sync/struct.PoisonError.html#method.into_inner) lets you carry on, which is sound if every change you make under the lock leaves the registry consistent.
</details>

### Pitfalls

- Using `char::is_alphabetic`, which accepts letters of every alphabet. The rule says ASCII.
- Holding the lock while writing to a socket. It works today and will stop every client in stage 9.

### Go further

Why does the specification forbid a nickname that starts with a digit?

## Stage 4: Send what one says to everyone else (`say`)

### Goal

`SAY` reaches every other member, and so does `JOINED` (**R9**, **R14**). This is the heart of the tutorial.

### Concepts

- **Two directions at once.** A connection's thread is blocked reading from its own client. Who writes to that client when somebody else speaks?
- **One writer per socket.** If several threads write to one stream, long lines can interleave. Instead, give each connection a second thread that alone writes, and a [channel](https://doc.rust-lang.org/std/sync/mpsc/index.html) that everyone else puts lines into.
- **The room holds senders, not sockets.** Delivering a message becomes "put a line in each member's channel", which never touches the network.
- **Order.** If two threads broadcast at once, can Carol see A then B while Dan sees B then A? Decide what you must hold while delivering one event to all members.
- **Bounded, from the start.** Use [`sync_channel`](https://doc.rust-lang.org/std/sync/mpsc/fn.sync_channel.html). What happens when it is full is stage 9.

Read [Ordering](SPEC.md#ordering).

### Steps

1. For each connection, make a channel, take a second handle to the stream with [`try_clone`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.try_clone), and start the writer thread.
2. Send **all** output through the channel, your own replies included. Why must `OK JOIN` not go around it?
3. Store each member's sender in the registry.
4. Add `SAY` and the `JOINED` notice. The sender of an event does not receive it.
5. Make sure the writer thread ends when its connection does, and that it writes what is still queued first.
6. Test `room.rs` with plain channels and no sockets.

### Check

Two `nc` sessions, joined as alice and bob. Type `SAY hi` in alice's: bob's shows `FROM alice hi`, and alice's shows nothing. Run the harness with `--stage say`.

### Hints

<details>
<summary>Hint 1</summary>

A receiver can be used as an iterator, which ends when every sender has been dropped. Think about who holds a clone of each sender.
</details>

<details>
<summary>Hint 2</summary>

One broadcast is the same bytes for everyone. [`Arc<str>`](https://doc.rust-lang.org/std/sync/struct.Arc.html) lets every queue share one copy.
</details>

<details>
<summary>Hint 3</summary>

Queue the `OK` and register the newcomer without letting go of the lock in between, or something said meanwhile can reach them before their `OK`.
</details>

### Pitfalls

- Using `send` on a `SyncSender`: it **blocks** when the channel is full, and if you hold the lock, everyone blocks with it. Look at [`try_send`](https://doc.rust-lang.org/std/sync/mpsc/struct.SyncSender.html#method.try_send).
- A writer thread that never ends, because the registry still holds a sender.
- Splitting `SAY` text at spaces and joining it again. The text is everything after one space.

### Go further

Could one thread for the whole room, receiving events from all readers, replace the mutex? What would guarantee the order then?

## Stage 5: Announce who leaves (`leave`)

### Goal

Others hear when somebody quits or disappears, and the name is free again (**R10**).

### Concepts

- **Many ways out, one announcement.** `QUIT`, EOF, a read error, and later two timeouts and a full queue all end a session. Each must announce it exactly once, with its reason.
- **A half line is not a line.** A client that vanishes mid-sentence said nothing.

Read [Leaving](SPEC.md#leaving).

### Steps

1. Make the end of a session a value: an enum of reasons.
2. Have one place remove the member and tell the others, given the reason.
3. Add the optional text of `QUIT`.
4. A client that never joined leaves without a word.

### Check

Join alice and bob, then press Ctrl-C in bob's `nc`. Alice sees `LEFT bob connection lost`. Run the harness with `--stage leave`.

### Hints

<details>
<summary>Hint 1</summary>

If removing a member returns whether it was still there, announcing twice becomes impossible.
</details>

### Pitfalls

- Treating a read error differently from EOF and forgetting to announce it.
- Removing by nickname when the name may by then belong to somebody else. An id per connection is safer than a name.

### Go further

Unplug a laptop from the network and nothing tells the server. Which stage deals with that?

## Stage 6: Private messages and new names (`private`)

### Goal

`MSG` reaches one member only, and `NICK` renames (**R11**, **R12**).

### Concepts

- **Unicast from the same registry.** Finding one member is the other half of broadcast.
- **A rename is a remove and an insert**, under one lock. Changing only the case of your own name must not collide with yourself.

### Steps

1. Add `MSG`. Look up the target without regard to case.
2. Add `NICK`, with `OK NICK` for the sender and `RENAMED` for the others.
3. Test the three kinds of "rename": a new name, a new case, the same name.

### Check

Run the harness with `--stage private`.

### Hints

<details>
<summary>Hint 1</summary>

[`str::split_once`](https://doc.rust-lang.org/std/primitive.str.html#method.split_once) takes a nickname off the front and leaves the text untouched.
</details>

### Pitfalls

- Keeping the old name in the connection thread's own state after a rename, so that `LEFT` announces the wrong one.

### Go further

Tab completion in a client needs to know who is here. Which lines would it have to watch?

## Stage 7: Refuse what a line must not hold (`guard`)

### Goal

Long lines, bad UTF-8 and control characters are refused, and the session goes on (**R13**).

### Concepts

- **What you relay, others' terminals obey.** An escape sequence in a chat message can clear a screen or retitle a window. Refuse it at the door.
- **A limit you enforce after reading is no limit.** A client can send gigabytes with no LF. Your reader must forget the bytes as they pass, then pick up at the next line.

### Steps

1. Make the line reader report `TooLong` once, discard up to and including the next LF, and continue. Its memory use must stay flat.
2. Reject lines that are not UTF-8.
3. Reject control characters in `text`, except TAB.
4. Unit test lines of 1023, 1024 and 1025 bytes, one byte at a time.

### Check

```console
$ printf 'JOIN a\r\nSAY \033[2J\r\nSAY \377\r\n' | nc 127.0.0.1 7878
HELLO chatr 1
OK JOIN a
ERR badtext text holds a control character
ERR utf8 not valid UTF-8
```

Press Ctrl-C to leave. Run the harness with `--stage guard`.

### Hints

<details>
<summary>Hint 1</summary>

[`char::is_control`](https://doc.rust-lang.org/std/primitive.char.html#method.is_control) covers both ranges the specification names.
</details>

<details>
<summary>Hint 2</summary>

The reader needs one more piece of state: whether it is currently throwing a line away.
</details>

### Pitfalls

- Counting characters where the limit is in bytes.
- Reporting `TooLong` again for every chunk of the same line.

### Go further

A zero-width space is not a control character. Could two different messages look the same on screen?

## Stage 8: Limit how many may connect (`full`)

### Goal

While `--max-clients` connections are open, a new one gets `ERR full server is full` (**R16**).

### Concepts

- **Count connections, not members.** A client that never joins still costs two threads and a socket.
- **Free the place on every exit.** The same idea as removing a member.

### Steps

1. Add `--max-clients`.
2. Count live connections and refuse beyond the limit, closing as in [Leaving](SPEC.md#leaving): a client may already have sent something.
3. Do the refusing off the accept loop, or prove that it cannot block.

### Check

Run `chatr serve --max-clients 1`, connect twice with `nc`, and see the second refused. Run the harness with `--stage full`.

### Hints

<details>
<summary>Hint 1</summary>

An [`AtomicUsize`](https://doc.rust-lang.org/std/sync/atomic/type.AtomicUsize.html) and a guard type that decrements on `Drop` are enough.
</details>

### Pitfalls

- Decrementing when the reader thread ends while the writer is still alive. What does the limit protect?

### Go further

Refusing also costs a little. What stops a flood of refused connections from piling up?

## Stage 9: Never wait for a client that does not read (`slow`)

### Goal

A client whose queue fills up is removed, and nobody else notices anything but `LEFT name too slow` (**R15**).

### Concepts

- **Backpressure has to end somewhere.** A client stops reading; the system's buffers fill; your writer blocks in `write`; the queue fills. Something must give: the sender waits, the message is dropped, or the client goes. Waiting lets one client silence the room. Dropping single messages leaves them with a conversation full of holes. So they go.
- **Removing someone while broadcasting.** You learn the queue is full in the middle of telling everyone about something else, and removing that member is itself news to broadcast.
- **Unblocking a blocked thread.** A writer stuck in `write` will not look at anything. [`shutdown`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.shutdown) on any clone of the stream wakes it, and the reader too.

Read [Slow clients](SPEC.md#slow-clients).

### Steps

1. Add `--queue`.
2. Let delivery report which members had a full queue, then remove them and announce each, which may find more.
3. Shut down the sockets of removed members.
4. Give the writer a write timeout of 10 seconds, and treat expiry the same way.

### Check

Start `chatr serve --queue 16`. In one terminal join with `JOIN sloth` and then suspend `nc` with Ctrl-Z, so that it stops reading. In another:

```bash
{ printf 'JOIN noisy\r\n'; yes "SAY $(printf 'x%.0s' $(seq 900))" | head -30000; sleep 3; } | nc 127.0.0.1 7878
```

The output ends with `LEFT sloth too slow`, if sloth was the name you joined with. Afterwards bring the suspended `nc` back with `fg`. Run the harness with `--stage slow`.

### Hints

<details>
<summary>Hint 1</summary>

Keep, beside each member's sender, whatever you need to shut its socket down.
</details>

<details>
<summary>Hint 2</summary>

A loop that works through a list of pending announcements is easier to get right than a function that calls itself.
</details>

<details>
<summary>Hint 3</summary>

After you shut its socket down, the removed client's reader sees EOF and tries to announce `connection lost`. It must find that the member is already gone.
</details>

### Pitfalls

- Testing with short messages. The system buffers hold megabytes, so it takes a lot of output before anything blocks.
- A reply to the client's own command (a `PONG`, say) that blocks because its queue is full.

### Go further

How much memory can `max_clients` full queues hold at most? Include the sharing from stage 4.

## Stage 10: Remove the silent, and say goodbye properly (`timeouts`)

### Goal

A client that does not join, or says nothing for too long, is sent `BYE` and removed. Every `BYE` arrives (**R17**, **R18**).

### Concepts

- **A deadline, not a read timeout.** [`set_read_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.set_read_timeout) limits one `read`. A client that sends a byte a second never trips it. Keep an [`Instant`](https://doc.rust-lang.org/std/time/struct.Instant.html) and give each read only what is left.
- **Two different clocks.** The join deadline never moves. The idle deadline moves with every complete line.
- **The last words.** Closing a socket with unread input resets the connection, and the `BYE` may be lost. Shut down your sending side first, then drain for a while.

### Steps

1. Add `--join-timeout` and `--idle-timeout`.
2. Let the line reader accept a deadline.
3. On expiry, queue the `BYE` and end the session with its reason.
4. After any `BYE`: wait for the writer to finish, shut down the sending side, then read and discard for at most 2 seconds.

### Check

```console
$ chatr serve --join-timeout 2
```

Connect with `nc` and wait. Run the harness with `--stage timeouts`.

### Hints

<details>
<summary>Hint 1</summary>

[`Instant::saturating_duration_since`](https://doc.rust-lang.org/std/time/struct.Instant.html#method.saturating_duration_since) gives the time left. Note that `set_read_timeout` refuses a zero duration.
</details>

<details>
<summary>Hint 2</summary>

A blocked read that times out reports `WouldBlock` on some systems and `TimedOut` on others.
</details>

<details>
<summary>Hint 3</summary>

A [`JoinHandle`](https://doc.rust-lang.org/std/thread/struct.JoinHandle.html) lets the reader thread know that everything queued has been written.
</details>

### Pitfalls

- Shutting down the sending side while the writer still has the `BYE` in its queue.
- Draining with a fresh 2 second timeout for every read, which a chatty client can stretch forever.

### Go further

Why does `chatr` need no heartbeat from server to client, if it wants only to protect the server?

## Stage 11: Tell everyone before stopping (`shutdown`)

### Goal

On Ctrl-C the server says `BYE server shutting down` to every connection and exits 0 within a few seconds, even if some clients are not reading (**R19** to **R21**).

### Concepts

- **Graceful shutdown is three steps**: stop taking new work, finish what is in hand, leave by a deadline. The third is what keeps one stuck client from holding the process.
- **Everyone, not only members.** The room knows who joined. Something else must know who is connected.
- **No `LEFT` lines.** Nobody needs to hear that the others are leaving too.
- **Waking a blocked accept loop.** A signal handler cannot interrupt `accept` for you in `std`.

### Steps

1. Install a handler with `ctrlc` that sets a shared flag.
2. Make the accept loop notice it.
3. Queue the `BYE` for every connection, behind what is already queued, and let their threads finish as in stage 10.
4. Wait for the connections to end, for a bounded time. Then shut down the sockets that remain and exit.
5. Log connects, joins and leaves with the client's address.

### Check

Join with two `nc` sessions and press Ctrl-C on the server. Both show `BYE server shutting down`, and `echo $?` in the server's terminal shows `0`. Then run the harness with `--stage shutdown`.

### Hints

<details>
<summary>Hint 1</summary>

Two ways to wake `accept`: a [non-blocking listener](https://doc.rust-lang.org/std/net/struct.TcpListener.html#method.set_nonblocking) polled with short sleeps, or a connection to yourself from the signal handler.
</details>

<details>
<summary>Hint 2</summary>

With a non-blocking listener, some systems make the accepted stream non-blocking too.
</details>

<details>
<summary>Hint 3</summary>

A registry of connections, separate from the registry of members, holds what shutdown needs: a way to queue one line and a way to close the socket.
</details>

### Pitfalls

- Joining writer threads one after another with no limit. One blocked writer and you never exit.
- `try_send` of the `BYE` to a full queue fails. That client is not going to read it anyway; do not wait for it.

### Go further

Add a second Ctrl-C that exits at once.

## Stage 12: Join a server from the client (`client`)

### Goal

`chatr join alice` joins, prints what happens in the room, and exits when the server says `BYE` (**R22** to **R25**).

### Concepts

- **A dialogue, then a stream.** Up to `OK JOIN` the client knows what comes next. After it, lines arrive whenever they like.
- **One deadline for the dialogue.** `--timeout` covers `HELLO` and the reply together.
- **Exit statuses carry meaning.** 3 says "the server would not have you", which a script can act on.

Read [The client](SPEC.md#the-client).

### Steps

1. Validate the nickname with the type from stage 3, before connecting.
2. Connect with a timeout, and name the address if it fails.
3. Do the greeting and `JOIN` exchange with your line reader. It now has to allow 1100 bytes.
4. Turn each server line into a value, and each value into the text to print. Keep printing out of the parser.
5. Collect the `USER` lines of a `WHO` reply before printing its one line.

### Check

With `chatr serve` running:

```console
$ chatr join alice
* joined as alice
```

In another terminal join with `nc` and say something: it appears under alice. Stop the server, and the client ends. Run the harness with `--stage client`.

### Hints

<details>
<summary>Hint 1</summary>

[`TcpStream::connect_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.connect_timeout) takes one [`SocketAddr`](https://doc.rust-lang.org/std/net/enum.SocketAddr.html); [`to_socket_addrs`](https://doc.rust-lang.org/std/net/trait.ToSocketAddrs.html) may give you several.
</details>

<details>
<summary>Hint 2</summary>

`println!` panics if stdout is closed. [`writeln!`](https://doc.rust-lang.org/std/macro.writeln.html) returns an error instead.
</details>

### Pitfalls

- Throwing away the line reader after the greeting. It may already hold the lines that follow.

### Go further

Point `chatr join` at tutorial 13's DICT server, or any other. What does it say?

## Stage 13: Turn what you type into commands (`talk`)

### Goal

You can talk: typed lines become commands, and the end of input quits (**R26**).

### Concepts

- **Two sources of events.** Lines from the server and lines from your keyboard, and either may come next. You know two ways to wait for both: a thread for each, or threads that feed one channel.
- **Standard input cannot be interrupted.** A thread blocked reading it stays blocked. When the session ends, your program has to end anyway.
- **Local errors stay local.** What the client can tell is wrong, it does not send.

Read [What you type](SPEC.md#what-you-type).

### Steps

1. Write a pure function from one input line to what should happen: send something, complain, or nothing. Test it with every row of the two tables.
2. Read standard input, with the same bounded line reader, only after `OK JOIN`.
3. At the end of input, send `QUIT` and carry on reading from the server.
4. Do not wait for the input thread when the session is over.

### Check

```console
$ printf 'hello\n/dance\n' | chatr join alice
* joined as alice
! unknown command: /dance
* disconnected: quit
```

Run the harness with `--stage talk`.

### Hints

<details>
<summary>Hint 1</summary>

If one thread does all the writing to stdout and to the socket, nothing needs a lock. Both readers can send it values of one enum.
</details>

<details>
<summary>Hint 2</summary>

Returning from `main` ends the whole process, threads and all. Do not `join` a thread that is waiting for the keyboard.
</details>

### Pitfalls

- Closing the connection as soon as input ends, and losing what was still on its way.
- Reading standard input with `lines()`, which has no length limit and fails on the first byte that is not UTF-8.

### Go further

A line that arrives while you are typing breaks up what you see. [`ratatui`](https://ratatui.rs) could give input a line of its own.

## Stage 14: End cleanly, whatever the server does (`endings`)

### Goal

A vanished server, a `BYE`, a hostile line and a long silence are all handled (**R27** to **R31**).

### Concepts

- **The server is a stranger too.** Bound its lines, and strip what would drive your terminal.
- **Ending is part of the protocol.** EOF without `BYE` is a failure; `BYE quit` is not.
- **Keepalive.** The server removes the silent. Someone who only listens must still say something, and "I have not sent anything for a while" is a timeout on waiting for input.

### Steps

1. Map each ending to its exit status and message.
2. Replace control characters and invalid UTF-8 before printing.
3. Fail on a server line over 1100 bytes.
4. Add `--keepalive`, and swallow the `PONG`.

### Check

Start the server with `--idle-timeout 5`, join with `--keepalive 0` and wait:

```console
$ chatr join alice --keepalive 0
* joined as alice
* disconnected: idle
```

The exit status is 1. With `--keepalive 2` you stay. Run the harness with `--stage endings`.

### Hints

<details>
<summary>Hint 1</summary>

[`Receiver::recv_timeout`](https://doc.rust-lang.org/std/sync/mpsc/struct.Receiver.html#method.recv_timeout) waits for an event or for time to pass. Is the time since the last event, or since the last thing you **sent**?
</details>

<details>
<summary>Hint 2</summary>

[`String::from_utf8_lossy`](https://doc.rust-lang.org/std/string/struct.String.html#method.from_utf8_lossy) marks bad bytes with U+FFFD. The specification wants `?`.
</details>

### Pitfalls

- A keepalive timer that restarts with every line received: in a busy room the listener never pings, and is removed.
- Leaving the handshake's read timeout on the socket, so that a quiet room ends the session.

### Go further

The client trusts TCP to report a dead server. How would you notice one that has merely stopped answering `PING`?

## Stage 15: Read a configuration file (`config`)

### Goal

Settings come from flags, the environment, a file or defaults, and a `motd` greets newcomers (**R32**, **R33**).

### Concepts

- **Layers.** Each setting is taken from the highest layer that has it. `clap` already merges flags and environment for you.
- **Validate the result, wherever it came from.** A bad value in the file must be refused like a bad flag.

Read [Configuration](SPEC.md#configuration).

### Steps

1. Give every optional flag its environment variable and no `clap` default, so that you can tell "not given" from "given".
2. Read the file with `serde`, rejecting unknown keys.
3. Merge, then validate, in one place. Unit test the precedence.
4. Send the `motd` as a `NOTICE` straight after `OK JOIN`.

### Check

```bash
cat > chatr.toml <<'EOF'
[server]
motd = "Be kind."
EOF
```

Run `chatr serve --config chatr.toml`, join, and read the second line. Then run the whole harness, without `--stage`:

```bash
cargo run -p draugr-harness -- 17 --bin /path/to/chatr/target/debug/chatr
```

### Hints

<details>
<summary>Hint 1</summary>

[`#[serde(deny_unknown_fields)]`](https://serde.rs/container-attrs.html#deny_unknown_fields) and `#[serde(default)]` do most of the work.
</details>

### Pitfalls

- A `motd` with a newline in it, which would put a line of your choosing into the protocol.
- Error messages from a bad file that do not say which file.

### Go further

Keep the last twenty room messages and replay them to newcomers. Where must they be stored for the order to hold?

## Finishing up

Check your program against the "production grade" points: no `unwrap` on input or I/O paths, logs on stderr, unit tests, integration tests that start the server on port 0 and join several clients, and a clean `cargo clippy --all-targets -- -D warnings`.

Then hold a conversation: two `chatr join` sessions and one `nc`, all in one room.
