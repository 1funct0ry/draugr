# 38. STOMP message broker: guide

Seventeen stages. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R9** refer to it.

The first three stages speak the wire format. The next four move messages. The five after that make delivery reliable. The last five bound the broker, watch for dead peers and finish it.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new courier
```

```bash
cd courier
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
| [`ctrlc`](https://docs.rs/ctrlc) | Running your code on Ctrl-C (stage 17) |

Do not add a STOMP or message queue crate: they are the lesson.

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs        parse arguments, set up logging, call the library, choose the exit code
  lib.rs         declares the modules
  frame.rs       reading and writing frames; no sockets
  broker.rs      destinations, subscriptions, delivery; no sockets
  outbox.rs      what waits to be written to one connection
  session.rs     one connection: reading, the handshake, calling the broker
  server.rs      listening, accepting, shutdown
  config.rs      the configuration file and precedence
```

Two rules will save you a rewrite:

- **`frame.rs` reads from any [`BufRead`](https://doc.rust-lang.org/std/io/trait.BufRead.html)** and writes into any buffer. A unit test can hand it a byte slice.
- **`broker.rs` never touches a socket.** It is told what happened ("connection 4 sent this", "connection 2 has gone") and leaves frames in the outboxes of the connections concerned. A unit test can play ten clients without a network.

To run the harness, stay in the Draugr repository and point it at your binary:

```bash
cargo run -p draugr-harness -- 38 --bin /path/to/courier/target/debug/courier --stage listen
```

`--stage` runs every stage up to and including the one named, so earlier work stays checked. Run `cargo build` in your project first.

The checks below type frames with `printf`, where `\0` is the NUL that ends a frame. `cat -v` shows that NUL as `^@`, which is also how the specification writes it. The server sends nothing after a NUL, so the next frame starts on the same line. Most checks end with `DISCONNECT` or provoke an `ERROR`, so that the server closes the connection; where `nc` stays open, press Ctrl-C.

Run these in your project as you go, not only at the end:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

## Stage 1: Command line and listening (`listen`)

### Goal

`courier` has its command line, listens, and accepts connections (**R1**, **R2**).

### Concepts

- **Exit codes.** A mistake in what the user typed (2) differs from the system saying no (1). See [Errors and exit codes](SPEC.md#errors-and-exit-codes).
- **Logs are not output.** Everything `courier` says about itself goes to standard error.

### Steps

1. Define the command line with `clap`'s derive, with every flag of [Command line](SPEC.md#command-line), its range and its environment variable.
2. Set up `env_logger` with `info` as the default level.
3. Bind, log `listening on HOST:PORT` with the address you actually got, and accept in a loop. Do nothing with a connection yet.
4. Make a failed bind exit with status 1 and name the address.

### Check

```bash
cargo run -- --port 0
```

The log line shows the port the system chose. Stop with Ctrl-C, then:

```bash
cargo run -p draugr-harness -- 38 --bin /path/to/courier/target/debug/courier --stage listen
```

### Hints

<details>
<summary>Hint 1</summary>

[`TcpListener::local_addr`](https://doc.rust-lang.org/std/net/struct.TcpListener.html#method.local_addr) tells you the port after binding to 0.
</details>

<details>
<summary>Hint 2</summary>

`clap` can check a numeric range for you: look for `value_parser!` with `range`.
</details>

### Pitfalls

- Logging the address you asked for instead of the one you got.

### Go further

Write help text that a stranger could act on, including the units.

## Stage 2: CONNECT, CONNECTED and DISCONNECT (`connect`)

### Goal

A client can open a session and close it, and is told why when it cannot (**R3**, part of **R6**).

### Concepts

- **A frame** is a command, headers, a blank line, a body and a NUL. See [Message format](SPEC.md#message-format).
- **Version negotiation**: the client offers, the server picks.
- **States**: what is allowed depends on whether `CONNECT` has happened. See [States](SPEC.md#states).

### Steps

1. In `frame.rs`, make a frame type: command, a list of headers, a body of bytes. A list keeps the order; a lookup returns the first match.
2. Read one frame in the simple case: lines up to a blank one, then bytes up to NUL. Make writing a frame the mirror image.
3. Handle `CONNECT` and `STOMP` with the checks in [the order given](SPEC.md#connect-stomp-and-connected). Skip heart-beats and login for now, but send `heart-beat:10000,10000`.
4. Give every connection a session number.
5. Handle `DISCONNECT`, with and without `receipt`, and send `ERROR` for anything else.
6. Close politely after `ERROR` and `RECEIPT`: see the last paragraph of [`ERROR`](SPEC.md#error).
7. Serve one connection at a time.

### Check

```bash
printf 'CONNECT\naccept-version:1.2\nhost:localhost\n\n\0DISCONNECT\nreceipt:bye\n\n\0' | nc 127.0.0.1 61613 | cat -v
```

```text
CONNECTED
version:1.2
heart-beat:10000,10000
session:1
server:courier/0.1.0

^@RECEIPT
receipt-id:bye

^@
```

Then run the harness with `--stage connect`.

### Hints

<details>
<summary>Hint 1</summary>

[`BufRead::read_until`](https://doc.rust-lang.org/std/io/trait.BufRead.html#method.read_until) works for LF and for NUL.
</details>

<details>
<summary>Hint 2</summary>

A half-close is [`TcpStream::shutdown`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.shutdown) with `Shutdown::Write`. Give the reading that follows a deadline.
</details>

<details>
<summary>Hint 3</summary>

An `enum` of the faults, with a method that gives the exact `message` text, keeps the strings of [Errors](SPEC.md#errors) in one place.
</details>

### Pitfalls

- Trimming header values. STOMP 1.2 forbids it.
- Closing the socket with input unread: the client may get a reset instead of your `ERROR`.

### Go further

Sketch the state table as a `match` on state and command, and let the compiler find the gaps.

## Stage 3: Framing, escaping and errors (`frames`)

### Goal

The frame reader copes with everything a client can throw at it, and `SEND` is accepted (**R4**, **R5**, **R6**).

### Concepts

- **Two ways to end a body**: a count, or a terminator. See [Framing](SPEC.md#framing).
- **Escaping** lets a delimiter appear inside data. `CONNECT` is the exception. See [Header escaping](SPEC.md#header-escaping).
- **TCP has no message boundaries**, so one `read` is never "one frame".

### Steps

1. Skip EOLs before a command line. Accept CR LF and LF.
2. Decode escapes for every command but `CONNECT` and `STOMP`; encode on the way out for every frame but `CONNECTED`. Reject the faults listed under `malformed frame`.
3. Read a `content-length` body exactly, then require the NUL.
4. Accept `SEND`: check the destination, give the message a number, and honour `receipt`. Nobody can subscribe yet.
5. Unit test the reader with byte slices: every fault, and a reader that returns one byte per call.

### Check

```bash
printf 'CONNECT\naccept-version:1.2\nhost:x\n\n\0SEND\ndestination:/topic/t\nreceipt:a\\cb\n\nhi\0SEND\ndestination:/elsewhere\n\n\0' | nc 127.0.0.1 61613 | cat -v
```

```text
CONNECTED
version:1.2
heart-beat:10000,10000
session:1
server:courier/0.1.0

^@RECEIPT
receipt-id:a\cb

^@ERROR
message:invalid destination
content-type:text/plain
content-length:0

^@
```

Your `ERROR` may have a body and a different `content-length`. Run the harness with `--stage frames`.

### Hints

<details>
<summary>Hint 1</summary>

[`BufReader::with_capacity`](https://doc.rust-lang.org/std/io/struct.BufReader.html#method.with_capacity) with a capacity of 1 gives you the awkward delivery in a test.
</details>

<details>
<summary>Hint 2</summary>

Split the line at the colon **before** decoding escapes. Otherwise a decoded `:` looks like a separator.
</details>

<details>
<summary>Hint 3</summary>

Read bytes, then turn each header piece into a `String` with [`String::from_utf8`](https://doc.rust-lang.org/std/string/struct.String.html#method.from_utf8). The body stays bytes.
</details>

### Pitfalls

- Using `read_line`: it fails on bytes that are not UTF-8 and hides what went wrong.
- A `\` as the last character of a value.

### Go further

Feed your parser random bytes in a loop and check that it never panics.

## Stage 4: Publish and subscribe (`topics`)

### Goal

Many clients at once. A message sent to a topic reaches every subscriber (**R7**).

### Concepts

- **A reader and a writer for each connection.** A subscriber is busy waiting for its own input when a message for it appears, so somebody else has to do the writing.
- **Never write to a socket while holding the broker's lock.** One slow client would freeze everyone. Under the lock you only put frames into queues.
- **Who knows whom.** The broker needs to reach a connection's outbox; the connection needs to call the broker.

### Steps

1. Give each accepted connection a thread for reading and one for writing.
2. Make an outbox: the reader and the broker put frames in, the writer takes them out. All of a connection's frames go through it, so two threads never write at once.
3. Make the broker: connections with their outboxes, and the subscriptions of each topic. Share it behind a `Mutex`.
4. Implement `SUBSCRIBE` (only topics, only `auto`) and topic fan-out. Put the `RECEIPT` into the outbox before the messages the frame causes.
5. When a connection ends, for whatever reason, remove everything it had. Do this in one place.

### Check

In one terminal, subscribe and stay:

```bash
(printf 'CONNECT\naccept-version:1.2\nhost:x\n\n\0SUBSCRIBE\nid:0\ndestination:/topic/news\n\n\0'; sleep 30) | nc 127.0.0.1 61613 | cat -v
```

In another, publish:

```bash
printf 'CONNECT\naccept-version:1.2\nhost:x\n\n\0SEND\ndestination:/topic/news\n\nrain at noon\0DISCONNECT\n\n\0' | nc 127.0.0.1 61613 | cat -v
```

The first terminal shows, after `CONNECTED`:

```text
^@MESSAGE
destination:/topic/news
message-id:1
subscription:0
content-length:12

rain at noon^@
```

Run the harness with `--stage topics`.

### Hints

<details>
<summary>Hint 1</summary>

[`mpsc::channel`](https://doc.rust-lang.org/std/sync/mpsc/fn.channel.html) is a ready-made outbox. You will want to replace it with your own later, built from a [`VecDeque`](https://doc.rust-lang.org/std/collections/struct.VecDeque.html), a `Mutex` and a [`Condvar`](https://doc.rust-lang.org/std/sync/struct.Condvar.html), so hide it behind your own type now.
</details>

<details>
<summary>Hint 2</summary>

[`TcpStream::try_clone`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.try_clone) gives the writer its own handle on the same socket.
</details>

<details>
<summary>Hint 3</summary>

A body sent to a hundred subscribers need not be copied a hundred times. Look at [`Arc`](https://doc.rust-lang.org/std/sync/struct.Arc.html).
</details>

### Pitfalls

- A writer thread that never ends because someone still holds the sending side.
- Forgetting to remove a dead connection's subscriptions.

### Go further

Count your threads with `ps -M` while clients come and go, and check none are left behind.

## Stage 5: Subscription ids and UNSUBSCRIBE (`subscriptions`)

### Goal

Subscriptions are managed by id, and every mistake with them is caught (**R8**).

### Concepts

- **Scope of a name.** An `id` means something only on its own connection. What, then, identifies a subscription inside the broker?

### Steps

1. Key each subscription by connection and id.
2. Implement `UNSUBSCRIBE`.
3. Add the checks in [`SUBSCRIBE`](SPEC.md#subscribe): duplicate id, empty id, `ack` value. Store the mode; you use it in stage 8.

### Check

```bash
printf 'CONNECT\naccept-version:1.2\nhost:x\n\n\0SUBSCRIBE\nid:0\ndestination:/topic/a\n\n\0SUBSCRIBE\nid:0\ndestination:/topic/b\n\n\0' | nc 127.0.0.1 61613 | cat -v
```

The last frame shown is an `ERROR` with `message:duplicate subscription`. Run the harness with `--stage subscriptions`.

### Hints

<details>
<summary>Hint 1</summary>

A tuple or a small struct can be a [`HashMap`](https://doc.rust-lang.org/std/collections/struct.HashMap.html) key.
</details>

### Pitfalls

- Using the client's `id` alone as a key. Almost every client numbers its subscriptions from 0.

### Go further

Which structure answers both "who listens to this destination?" and "what does this connection have?" without searching everything?

## Stage 6: What a MESSAGE carries (`headers`)

### Goal

Headers and bodies travel unchanged from sender to receiver, except where the server must own them (**R10**, **R5**).

### Concepts

- **The message is more than the body.** See [`SEND` and `MESSAGE`](SPEC.md#send-and-message).
- **Never trust a client with your own headers.** What would a consumer do with a forged `message-id`?

### Steps

1. When a `SEND` is accepted, build a message value once: destination, copied headers, body, number.
2. Build a `MESSAGE` frame from a message and a subscription.
3. Drop the headers that must not be copied, and repeated ones.

### Check

Subscribe as in stage 4, then send a frame with `priority:high` and a forged `message-id:999`. The subscriber sees `priority:high` and the real number. Run the harness with `--stage headers`.

### Hints

<details>
<summary>Hint 1</summary>

[`Vec::retain`](https://doc.rust-lang.org/std/vec/struct.Vec.html#method.retain) with a [`HashSet`](https://doc.rust-lang.org/std/collections/struct.HashSet.html) of names already seen is one way.
</details>

### Pitfalls

- Keeping headers in a `HashMap` and losing their order and their duplicates before you have chosen the first.

### Go further

Send a small image through a topic and compare the files with `cmp`. You need `content-length`: why?

## Stage 7: Queues (`queues`)

### Goal

Queues keep messages and share them among consumers (**R9**).

### Concepts

- **Point to point** and **publish/subscribe** are different promises. Compare them under [Destinations](SPEC.md#destinations).
- **Dispatch** is one question asked again and again: is there a waiting message, and someone who can take it? See [Sharing a queue](SPEC.md#sharing-a-queue).

### Steps

1. Give each queue a store of waiting messages, ordered by number, and its subscriptions in a line.
2. Write one `dispatch` operation for a queue. Call it from everywhere that could change the answer: a `SEND`, a `SUBSCRIBE`, and later several more.
3. Forget a queue that has neither messages nor subscribers.
4. Unit test the turns.

### Check

```bash
printf 'CONNECT\naccept-version:1.2\nhost:x\n\n\0SEND\ndestination:/queue/jobs\n\nfirst\0SEND\ndestination:/queue/jobs\n\nsecond\0SUBSCRIBE\nid:w\ndestination:/queue/jobs\n\n\0DISCONNECT\n\n\0' | nc 127.0.0.1 61613 | cat -v
```

Two `MESSAGE` frames follow `CONNECTED`, `first` then `second`. Run the harness with `--stage queues`.

### Hints

<details>
<summary>Hint 1</summary>

A [`BTreeMap`](https://doc.rust-lang.org/std/collections/struct.BTreeMap.html) keyed by the message number keeps the order by itself, including when a message comes back later.
</details>

<details>
<summary>Hint 2</summary>

For the line of subscribers, see what [`VecDeque`](https://doc.rust-lang.org/std/collections/struct.VecDeque.html) offers for moving an entry from where it is to the back.
</details>

### Pitfalls

- Giving a new subscriber nothing until the next `SEND`.
- A queue that keeps a subscription of a connection that has gone, and hands it messages.

### Go further

What would "give it to the one with the least work" change? When would it be better than taking turns?

## Stage 8: client-individual acknowledgment (`ack`)

### Goal

A message is kept until the consumer says it is done, and goes to someone else if the consumer disappears (**R11**).

### Concepts

- **At-least-once delivery.** Keeping the message until `ACK` means it can arrive twice, never zero times. See [Acknowledging](SPEC.md#acknowledging-ack-and-nack).
- **The delivery and the message are different things**, with different numbers.

### Steps

1. Give each acknowledging subscription a list of deliveries it has not acknowledged, in delivery order.
2. Add the `ack` header, from its own counter.
3. Implement `ACK` and `NACK` for `client-individual`; find the delivery among this connection's only.
4. When a subscription ends, put its queue messages back, marked as delivered before, and dispatch.

### Check

Run the harness with `--stage ack`. By hand, open a worker that never acknowledges:

```bash
(printf 'CONNECT\naccept-version:1.2\nhost:x\n\n\0SUBSCRIBE\nid:0\ndestination:/queue/jobs\nack:client-individual\n\n\0'; sleep 60) | nc 127.0.0.1 61613 | cat -v
```

Send a job from another terminal, stop the worker with Ctrl-C, and start it again. The job returns with `redelivered:true` and a new `ack`.

### Hints

<details>
<summary>Hint 1</summary>

Make "this subscription ends" a single function, used by `UNSUBSCRIBE`, `DISCONNECT`, errors and lost connections.
</details>

### Pitfalls

- Letting one connection acknowledge another's delivery by guessing numbers.
- Delivering a returned message to the very subscription that is being removed.

### Go further

Where would a message be lost if the broker itself crashed now? What would it take to prevent that?

## Stage 9: client mode: cumulative ACK and NACK (`cumulative`)

### Goal

In `client` mode one frame settles everything up to a point (**R12**).

### Concepts

- **Cumulative acknowledgment**, as TCP does with bytes. "Up to" means delivery order.

### Steps

1. For `client` mode, act on the named delivery and all before it in that subscription.
2. Settle them all **first**, then dispatch once, so redelivery comes in the right order.
3. `NACK` of a topic message throws it away.

### Check

Run the harness with `--stage cumulative`.

### Hints

<details>
<summary>Hint 1</summary>

[`VecDeque::drain`](https://doc.rust-lang.org/std/collections/struct.VecDeque.html#method.drain) takes a range off the front.
</details>

### Pitfalls

- Using message numbers to decide what is "earlier". After a redelivery they are out of step.

### Go further

Which workers are better served by `client`, and which by `client-individual`?

## Stage 10: Dead letters (`dead-letter`)

### Goal

A message that keeps being refused stops going round (**R13**).

### Concepts

- **Poison messages.** One bad job can keep every worker busy for ever.

### Steps

1. Count the `NACK`s with the message.
2. When the count passes the limit, move the message as [Dead letters](SPEC.md#dead-letters) says. It is now an ordinary queue message somewhere else.
3. Dispatch both queues.

### Check

Run the harness with `--stage dead-letter`.

### Hints

<details>
<summary>Hint 1</summary>

The body and headers never change after `SEND`, but the destination, the count and the redelivery mark do. Which part of your message type can be shared?
</details>

### Pitfalls

- A loop when the message is already in `/queue/dead-letter`.

### Go further

Write a few lines of shell that move every dead letter back to where it came from.

## Stage 11: Prefetch (`prefetch`)

### Goal

A subscriber is given only as much as it can hold (**R14**).

### Concepts

- **Flow control at the message level.** TCP slows a sender down when bytes pile up; it knows nothing about unfinished jobs. See [Prefetch](SPEC.md#prefetch).
- **In flight** means something different in `auto` mode: queued but not written.

### Steps

1. Count in-flight messages for each subscription, and have `dispatch` pass over one that is full.
2. Dispatch again whenever room appears: an `ACK`, a `NACK`, or, in `auto` mode, the writer finishing a message. So the writer has to tell the broker.
3. For topics, skip a full subscription.

### Check

```bash
cargo run -- --prefetch 1
```

Send two jobs, then run the worker from stage 8. Only the first arrives. Run the harness with `--stage prefetch`.

### Hints

<details>
<summary>Hint 1</summary>

Let each entry in the outbox carry a note saying which subscription it counts against, if any. The writer hands the note back after the write.
</details>

<details>
<summary>Hint 2</summary>

The subscription may have ended, and a new one taken the same id, by the time the note arrives. A number that is never reused helps.
</details>

### Pitfalls

- An `auto` consumer that stops after `prefetch` messages because nothing gives the room back.
- A deadlock: taking the broker's lock while holding the outbox's, and elsewhere the other way round. Pick an order.

### Go further

Measure the time to drain 10000 jobs with `--prefetch 1` and `--prefetch 1000`.

## Stage 12: Transactions (`transactions`)

### Goal

Several sends and acknowledgments happen together or not at all (**R15**).

### Concepts

- **Atomicity.** "Consume the order, and send the invoice" must not half happen. See [Transactions](SPEC.md#transactions-begin-commit-abort).
- **Check early, apply late.**

### Steps

1. Keep each connection's open transactions: a list of held actions.
2. Check a held frame on arrival, then store the action instead of doing it.
3. On `COMMIT`, apply them all while holding the lock once, then dispatch.
4. Add the limits, and abort everything when the connection ends.

### Check

Run the harness with `--stage transactions`.

### Hints

<details>
<summary>Hint 1</summary>

If "do a send", "do an ack" and "do a nack" are functions that do not dispatch, then a plain frame is one of them followed by a dispatch, and a commit is several followed by one.
</details>

### Pitfalls

- Numbering a message when it is held instead of when it is committed.

### Go further

What should `COMMIT` do if the fifth action fails? Why does `courier` check all the room first?

## Stage 13: Limits (`limits`)

### Goal

No client can make the broker grow without end (**R16**).

### Concepts

- **Every buffer needs a bound**: a line, a header list, a body, a queue, a table of subscriptions, a set of threads. See [Limits and timeouts](SPEC.md#limits-and-timeouts).
- **Refuse early.** A declared length of 100 GB must be refused before any memory is set aside for it.

### Steps

1. Enforce the three framing limits **while** reading.
2. Count the [size](SPEC.md#memory) of queue messages: add on accept, subtract on the three ways of letting go. Check a commit as a whole.
3. Limit subscriptions and connections.
4. Make the reader wait while too many of its own replies are unwritten.

### Check

```bash
cargo run -- --max-body 4
```

```bash
printf 'CONNECT\naccept-version:1.2\nhost:x\n\n\0SEND\ndestination:/topic/t\n\ntoolong\0' | nc 127.0.0.1 61613 | cat -v
```

The answer is `ERROR` with `message:frame too large`. Run the harness with `--stage limits`.

### Hints

<details>
<summary>Hint 1</summary>

[`Read::take`](https://doc.rust-lang.org/std/io/trait.Read.html#method.take) limits how much one `read_until` may collect.
</details>

<details>
<summary>Hint 2</summary>

A connection count that goes down when a value is dropped cannot be forgotten on an error path: see [`Drop`](https://doc.rust-lang.org/std/ops/trait.Drop.html).
</details>

### Pitfalls

- `Vec::with_capacity` on a number the client sent.
- A total that drifts because one way of dropping a message forgets to subtract.

### Go further

Add a test that sends, acknowledges, rejects and disconnects at random, then checks the total is zero.

## Stage 14: Heart-beats (`heartbeat`)

### Goal

Both sides learn that the other is alive (**R17**).

### Concepts

- **Negotiation** of two independent directions. See [Heart-beats](SPEC.md#heart-beats).
- **A dead peer is often silent**, not closed: a pulled cable sends nothing.

### Steps

1. Parse `heart-beat` and work out both intervals. Write this as a pure function and test the table.
2. Sending: the writer waits for the next frame only as long as the interval, and writes LF if none came.
3. Receiving: the reader sets its read timeout to twice the interval while it waits between frames, and any byte counts.

### Check

```bash
cargo run -- --heartbeat-send 1000
```

```bash
(printf 'CONNECT\naccept-version:1.2\nhost:x\nheart-beat:0,1000\n\n\0'; sleep 5) | nc 127.0.0.1 61613 | od -c
```

`od` prints when the command ends: after the `\0` of `CONNECTED` there is one `\n` for roughly every second that passed. Run the harness with `--stage heartbeat`.

### Hints

<details>
<summary>Hint 1</summary>

[`Condvar::wait_timeout`](https://doc.rust-lang.org/std/sync/struct.Condvar.html#method.wait_timeout) (or `recv_timeout` on a channel) is a wait with a deadline. A condition variable may wake for no reason: loop.
</details>

<details>
<summary>Hint 2</summary>

[`TcpStream::set_read_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.set_read_timeout) applies to each read. Which [`ErrorKind`](https://doc.rust-lang.org/std/io/enum.ErrorKind.html)s can a timeout produce on your system?
</details>

### Pitfalls

- A zero `Duration` as a socket timeout is an error.
- A heart-beat written from a third thread, into the middle of a frame.

### Go further

Why does the specification allow twice the interval and not exactly the interval?

## Stage 15: Timeouts and slow clients (`timeouts`)

### Goal

A client that stalls is cut off, and nobody else notices it (**R18**).

### Concepts

- **A read timeout is not a deadline.** A client that sends one byte every second never trips a per-read timeout. See [Timing](SPEC.md#timing).
- **Three states of waiting**: for the first frame, inside a frame, between frames. Each has its own rule.

### Steps

1. Give the first frame one deadline, from the moment of accepting.
2. Once a frame's first byte arrives, give the whole frame one deadline.
3. Set a write timeout.
4. Check again that no socket is written under the broker's lock.

### Check

```bash
cargo run -- --timeout 2
```

```bash
(printf 'CONNECT\naccept-version:1.2\nhost:x\n\n\0SEND\n'; sleep 5) | nc 127.0.0.1 61613 | cat -v
```

After two seconds, `ERROR` with `message:frame timeout`. Run the harness with `--stage timeouts`.

### Hints

<details>
<summary>Hint 1</summary>

You can wrap the socket in your own type that implements [`Read`](https://doc.rust-lang.org/std/io/trait.Read.html), holds a deadline, and sets the remaining time as the socket timeout before each read. The frame reader never needs to know.
</details>

<details>
<summary>Hint 2</summary>

[`BufRead::fill_buf`](https://doc.rust-lang.org/std/io/trait.BufRead.html#tymethod.fill_buf) lets you wait for the first byte of a frame without consuming it.
</details>

### Pitfalls

- `set_write_timeout` alone does not stop a writer blocked for good from being noticed by the reader. When the writer gives up, make sure the reader wakes too.

### Go further

Write a slow client with `sleep` between single bytes and watch your deadline work.

## Stage 16: Login and configuration (`config`)

### Goal

Clients can be made to log in, and every setting can come from a file (**R19**, **R20**).

### Concepts

- **Precedence**: flag, environment, file, default. To merge them you must know whether a flag was given, not just its value.
- **Secrets** stay off the command line and out of the logs.

### Steps

1. Make every flag optional in `clap`, read the file with `serde` into a struct of optional fields that rejects unknown keys, and merge.
2. Check ranges on the merged values, wherever they came from.
3. Take the login and passcode from the environment or the file, and check them in `CONNECT`.
4. Give your secret type a `Debug` that does not show it.

### Check

```bash
COURIER_LOGIN=worker COURIER_PASSCODE=sesame cargo run
```

```bash
printf 'CONNECT\naccept-version:1.2\nhost:x\nlogin:worker\npasscode:nope\n\n\0' | nc 127.0.0.1 61613 | cat -v
```

`ERROR` with `message:authentication failed`. Run the harness with `--stage config`.

### Hints

<details>
<summary>Hint 1</summary>

`#[serde(deny_unknown_fields, default)]` does two of the jobs.
</details>

<details>
<summary>Hint 2</summary>

`clap` treats an environment variable like a flag, which is exactly the order you want between those two.
</details>

### Pitfalls

- A default in `clap` that silently beats the file.
- Logging the whole `CONNECT` frame at debug level.

### Go further

Comparing strings with `==` can leak, by timing, how much of a passcode was right. Read about constant-time comparison.

## Stage 17: Stopping on Ctrl-C (`shutdown`)

### Goal

`courier` says goodbye and exits with status 0 (**R21**).

### Concepts

- **Blocked threads need a reason to wake**: an `accept`, a read and a condition wait each need their own.
- **A deadline for leaving.** Politeness must not let one client hold the exit for ever.

### Steps

1. Install a handler with `ctrlc`.
2. Wake the accept loop and stop it.
3. Put the `ERROR` at the end of every outbox, after what is already there, and end the readers.
4. Wait for the connections, but not for ever.

### Check

Start a subscriber as in stage 4, then press Ctrl-C in the broker's terminal. The subscriber receives `ERROR` with `message:server shutting down`, and:

```bash
echo $?
```

prints `0` in the broker's terminal. Then run the whole suite:

```bash
cargo run -p draugr-harness -- 38 --bin /path/to/courier/target/debug/courier
```

### Hints

<details>
<summary>Hint 1</summary>

A connection to your own listener wakes `accept`. `shutdown(Shutdown::Read)` on a socket makes a blocked read return 0.
</details>

<details>
<summary>Hint 2</summary>

Threads cannot be joined with a timeout. A count of live connections and a `Condvar` can be waited on with one.
</details>

### Pitfalls

- Exiting from the signal handler, losing what was queued.

### Go further

Write a client: `courier send` and `courier listen`, reusing your frame module. Then try a real STOMP library such as [`stomp.py`](https://github.com/jasonrbriggs/stomp.py) against your broker.
