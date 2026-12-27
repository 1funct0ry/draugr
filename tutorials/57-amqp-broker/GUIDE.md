# 57. AMQP broker: guide

Nineteen stages. Stages 1 to 4 get a client connected, 5 to 8 move messages, 9 to 13 make queues behave, 14 and 15 add routing, and the last four make the program fit to run. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R14** refer to it.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new warren
```

```bash
cd warren
```

Add these dependencies to `Cargo.toml`:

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

[dev-dependencies]
tokio = { version = "1.55.0", features = ["test-util"] }
```

| Crate | Why |
|---|---|
| [`tokio`](https://docs.rs/tokio) | Runtime, sockets, timers, channels and signals |
| [`tokio-util`](https://docs.rs/tokio-util) | [`CancellationToken`](https://docs.rs/tokio-util/latest/tokio_util/sync/struct.CancellationToken.html) and [`TaskTracker`](https://docs.rs/tokio-util/latest/tokio_util/task/task_tracker/struct.TaskTracker.html) |
| [`clap`](https://docs.rs/clap) | Command line and environment variables |
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | The configuration file (stage 18) |
| [`thiserror`](https://docs.rs/thiserror), [`anyhow`](https://docs.rs/anyhow) | Errors in the library, context in the binary |
| [`tracing`](https://docs.rs/tracing), [`tracing-subscriber`](https://docs.rs/tracing-subscriber) | Diagnostics on stderr |

No AMQP crate. Encoding and decoding the protocol is the subject.

For the checks, install the Python client library in a virtual environment, anywhere outside your project:

```bash
python3 -m venv ~/amqp-venv
```

```bash
~/amqp-venv/bin/pip install pika
```

Where a check shows a script, save it to a file and run it with `~/amqp-venv/bin/python`. Recent `pika` releases may print a deprecation warning about `BlockingConnection`; `-W ignore` hides it.

A shape to aim for. You do not need every file on day one.

```text
src/
  main.rs       arguments, logging, runtime, exit code
  lib.rs        declares the modules
  wire.rs       field types, frames, encoding and decoding; no I/O
  method.rs     one Rust type per method
  topic.rs      matching routing keys
  broker.rs     exchanges, queues, channels, consumers; no sockets
  server.rs     listener, shutdown, the broker task
  connection.rs handshake, reading and writing one socket
  config.rs     settings and precedence
```

The most important line on that list is **`broker.rs` has no sockets**. It takes "this connection sent this", changes its state, and produces "send these bytes to that connection". You can then test every delivery rule without a network.

Run the harness from the Draugr repository:

```bash
cargo run -p draugr-harness -- 57 --bin /path/to/warren/target/debug/warren --stage listen
```

`--stage` runs every stage up to and including the one named. Run `cargo build` first, and these as you go:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

## Stage 1: Command line, listener and protocol header (`listen`)

### Goal

`warren` binds its port, logs the address, and answers anything that is not AMQP 0-9-1 with its own header (**R1**, **R2**, **R3**).

### Concepts

- **The first bytes name the protocol.** Before any frame, the client says which version it speaks. A server that cannot speak it says which one it can, and leaves. Read [The protocol header](SPEC.md#the-protocol-header).
- **A close that keeps your last words.** Closing a socket that still has unread input can reset the connection, and the peer may lose what you just wrote. Shut down your sending side, then read and discard for a moment.

### Steps

1. Define `--host`, `--port`, `--help` and `--version` with `clap`'s derive API. The other flags can come with the stages that need them, but `--frame-max`, `--heartbeat` and friends must appear in `--help` for this stage's first test, so you may as well declare them all now.
2. Set up `tracing_subscriber` in `main`, writing to stderr.
3. Bind, log `listening on HOST:PORT` with the address you got, and accept in a loop, one task per connection.
4. In the task, read exactly 8 bytes and compare. If they are wrong, send the header and close politely.
5. Exit status 1 if you cannot bind, 2 for a bad flag (`clap` does that for you).

### Check

```console
$ printf 'HTTP/1.1' | nc 127.0.0.1 5672 | xxd
00000000: 414d 5150 0000 0901                      AMQP....
```

Then run the harness with `--stage listen`.

### Hints

<details>
<summary>Hint 1</summary>

[`read_exact`](https://docs.rs/tokio/latest/tokio/io/trait.AsyncReadExt.html#method.read_exact) reads exactly as many bytes as your array holds. [`AsyncWriteExt::shutdown`](https://docs.rs/tokio/latest/tokio/io/trait.AsyncWriteExt.html#method.shutdown) closes the sending side.
</details>

<details>
<summary>Hint 2</summary>

Bound the discard phase in time, or a client that keeps sending keeps your task.
</details>

### Pitfalls

- Using `read` once and hoping for 8 bytes. TCP promises no such thing.

### Go further

Point a web browser at the port and read your own log.

## Stage 2: Frames and `connection.start` (`start`)

### Goal

The right header is answered with `connection.start` (**R4**, **R5**).

### Concepts

- **Frames.** Type, channel, size, payload, end byte. Read [Frames](SPEC.md#frames) and [Method frames](SPEC.md#method-frames).
- **Field types.** Integers, two kinds of string and tables. Read [Field types](SPEC.md#field-types).
- **Encoding is the easy half.** An encoder that writes into a `Vec<u8>` cannot fail on I/O and needs no socket to test.

### Steps

1. In `wire.rs`, write functions that append each field type to a buffer: octet, short, long, longlong, shortstr, longstr, table.
2. Write one that wraps a payload into a frame.
3. After a correct header, send [`connection.start`](SPEC.md#connectionstart-1010-server) exactly as given. The order of the two server properties matters to the tests.
4. Unit test your encoder against the hex in the spec.

### Check

```console
$ printf 'AMQP\0\0\11\1' | nc -w 2 127.0.0.1 5672 | xxd
00000000: 0100 0000 0000 4100 0a00 0a00 0900 0000  ......A.........
00000010: 2507 7072 6f64 7563 7453 0000 0006 7761  %.productS....wa
00000020: 7272 656e 0776 6572 7369 6f6e 5300 0000  rren.versionS...
00000030: 0530 2e31 2e30 0000 0005 504c 4149 4e00  .0.1.0....PLAIN.
00000040: 0000 0565 6e5f 5553 ce                   ...en_US.
```

(`\11` is octal for 9.) Then run the harness with `--stage start`.

### Hints

<details>
<summary>Hint 1</summary>

[`u16::to_be_bytes`](https://doc.rust-lang.org/std/primitive.u16.html#method.to_be_bytes) and its siblings give you big-endian bytes.
</details>

<details>
<summary>Hint 2</summary>

A table's length counts bytes. Encode its contents into a second buffer first, then write the length and the buffer.
</details>

### Pitfalls

- Counting the frame header or end byte in `size`.

### Go further

Give your encoder a way to refuse a shortstr longer than 255 bytes, so no caller can write a corrupt frame.

## Stage 3: Login, tuning and open (`handshake`)

### Goal

A real client can connect (**R5**, **R7**).

### Concepts

- **Decoding is where the bugs live.** Every length came from a stranger. A decoder over a `&[u8]` that returns an error when the bytes run out, and never indexes blindly, cannot panic.
- **Recursion on input needs a limit.** A table may hold a table. So may that one.
- **The handshake is a state machine** with a fixed order. See [Connection states](SPEC.md#connection-states).

### Steps

1. Write the decoding half of `wire.rs`: a small cursor over a byte slice with one method per field type, and a `done` check for trailing bytes.
2. Read frames from the socket into a buffer you keep between reads, and take whole frames off the front. A frame may arrive in pieces and several may arrive together.
3. Decode [`start-ok`](SPEC.md#connectionstart-ok-1011-client), check the `PLAIN` response, and send [`tune`](SPEC.md#connectiontune-1030-server-and-tune-ok-1031-client). Apply the rules for `tune-ok`, then handle [`open`](SPEC.md#connectionopen-1040-client-and-open-ok-1041-server).
4. When something is wrong, you need to send `connection.close` with a code and the failing class and method. Make an error type that carries them, with one place that turns it into a frame.
5. Add the settings `--channel-max`, `--frame-max` and `--heartbeat` to what you offer. The tests also use `WARREN_USER` and `WARREN_PASSWORD` later.

Signatures that fix a useful interface:

```rust
pub struct Reader<'a> { /* the bytes not yet read */ }

impl<'a> Reader<'a> {
    pub fn take(&mut self, n: usize) -> Result<&'a [u8], Malformed> { todo!() }
    pub fn table(&mut self) -> Result<(), Malformed> { todo!() }
}
```

### Check

Save this as `connect.py` and run it while `warren` is running:

```python
import pika

conn = pika.BlockingConnection(pika.ConnectionParameters("127.0.0.1", 5672))
print(conn.is_open)
conn.close()
```

```console
True
```

`conn.close()` will hang or complain until stage 4. Then run the harness with `--stage handshake`.

### Hints

<details>
<summary>Hint 1</summary>

[`slice::split_at_checked`](https://doc.rust-lang.org/std/primitive.slice.html#method.split_at_checked) does the bounds check and the split in one step.
</details>

<details>
<summary>Hint 2</summary>

For the buffer, [`AsyncReadExt::read_buf`](https://docs.rs/tokio/latest/tokio/io/trait.AsyncReadExt.html#method.read_buf) appends to a `Vec<u8>` and is safe to cancel inside `select!`. `read_exact` is **not**: cancelled half way, it loses bytes.
</details>

<details>
<summary>Hint 3</summary>

A response of `\0guest\0guest` splits at NUL into three parts, the first empty.
</details>

### Pitfalls

- Allocating whatever a length field says before the bytes have arrived.
- Logging the password, or the whole `start-ok`.

### Go further

Feed your decoder random bytes in a loop, or use [`cargo fuzz`](https://rust-fuzz.github.io/book/cargo-fuzz.html). It must only ever return errors.

## Stage 4: Closing and bad frames (`close`)

### Goal

Both sides can close cleanly, and broken frames are handled as the spec says (**R4**, **R6**).

### Concepts

- **Three kinds of fault.** A frame you cannot trust (close silently), an oversized one (say why, then stop parsing), and a bad method (say why, then wait for `close-ok`). Read [Framing](SPEC.md#framing) and [Closing after an error](SPEC.md#closing-after-an-error).
- **Closing is a state.** Once you have sent `connection.close`, almost everything that arrives is noise.

### Steps

1. Answer `connection.close` with `close-ok` and close, in every state after the header.
2. Check the frame type, the end byte and the size. Judge the size as soon as you have 7 bytes. The limit is 4096 until `tune-ok`.
3. Accept heart-beat frames, and refuse those with a channel or a payload.
4. After sending `connection.close`, discard everything but `close` and `close-ok`, and give up after `--timeout` seconds.

### Check

```console
$ python connect.py
True
```

The script now ends at once. Then run the harness with `--stage close`.

### Hints

<details>
<summary>Hint 1</summary>

A function "take one frame from this buffer" has three outcomes: a frame, "not yet", and "broken". Express them in its return type.
</details>

<details>
<summary>Hint 2</summary>

The wait for `close-ok` is one deadline, set when you send `close`. Do not restart it each time noise arrives.
</details>

### Pitfalls

- Waiting for the payload of an oversized frame before refusing it. That is the attack.

### Go further

Log each close with its code, class and method at `info`. It will be your best debugging tool from here on.

## Stage 5: Channels (`channels`)

### Goal

Channels open and close independently, and unsupported or misplaced methods are refused (**R8**, **R9**).

### Concepts

- **Multiplexing.** One socket, many conversations, told apart by a number. Read [The channel class](SPEC.md#the-channel-class-20).
- **The broker begins here.** Channel state belongs to the broker, because a channel holds consumers and unacknowledged messages. Decide now who owns it.
- **A task that owns state** is an alternative to `Arc<Mutex<_>>`: every connection sends commands on an [`mpsc`](https://docs.rs/tokio/latest/tokio/sync/mpsc/index.html) channel, and one task applies them in turn. No lock can be held across an `.await`, because there is no lock. See [Actors with Tokio](https://ryhl.io/blog/actors-with-tokio/).

### Steps

1. Create the broker: a plain struct with methods, and a task that reads commands (new connection, frame from connection, connection gone) and calls them. Give the command channel a **bounded** capacity.
2. Give each connection a writer task with its own channel, so the broker never waits for a socket. It hands over bytes and moves on.
3. Implement the three channel states, `channel.open` and `channel.close`, and the order of checks in [Which check comes first](SPEC.md#which-check-comes-first).
4. Add [method decoding](SPEC.md#method-frames): an `enum` with a variant per method is a comfortable form, and unknown ids become `NOT_IMPLEMENTED`.

### Check

Run the harness with `--stage channels`.

### Hints

<details>
<summary>Hint 1</summary>

An error should say which scope it has. An `enum` with a channel variant and a connection variant lets every method return `Result` and use `?`.
</details>

<details>
<summary>Hint 2</summary>

A closed channel number needs no entry in your map. An open and a closing one do.
</details>

<details>
<summary>Hint 3</summary>

A broker method that "sends" pushes into an [`UnboundedSender`](https://docs.rs/tokio/latest/tokio/sync/mpsc/struct.UnboundedSender.html). Unbounded is only safe because stage 17 puts a limit on it. Write yourself a note.
</details>

### Pitfalls

- A broker task that awaits a send to a connection: one slow client now stops the whole server.

### Go further

Write your first broker tests: open a channel twice and assert on the bytes that come out, with no runtime.

## Stage 6: Declaring queues (`queues`)

### Goal

`queue.declare` works, including passive declares, generated names and `no-wait` (**R10**).

### Concepts

- **Declare means "make sure it exists".** Every client declares what it uses, so declaring again must be harmless, and declaring differently must not. Read [queue.declare](SPEC.md#queuedeclare-5010-and-declare-ok-5011).
- **Bits.** Five flags share one octet, the first in the lowest bit.

### Steps

1. Decode `declare`, including its argument table.
2. Store queues by name. Remember `durable`, `exclusive` and `auto-delete`.
3. Implement passive, mismatch, reserved names and empty names.
4. A channel error must release the channel and leave the others alone.

### Check

```python
import pika

conn = pika.BlockingConnection(pika.ConnectionParameters("127.0.0.1", 5672))
ch = conn.channel()
print(ch.queue_declare("jobs").method.queue)
try:
    ch.queue_declare("nope", passive=True)
except pika.exceptions.ChannelClosedByBroker as error:
    print(error)
print(conn.channel().queue_declare("jobs", passive=True).method.message_count)
conn.close()
```

```console
jobs
(404, 'NOT_FOUND')
0
```

Then run the harness with `--stage queues`.

### Hints

<details>
<summary>Hint 1</summary>

Give each queue a number that is never reused, and map names to numbers. From stage 10 on, something may still refer to a queue that has been deleted and declared again under the same name. It must not find the new one.
</details>

### Pitfalls

- Sending `declare-ok` when `no-wait` is set. The client's next reply is then the wrong one.

### Go further

Read [the errata](https://www.rabbitmq.com/amqp-0-9-1-errata) entries 6 to 8 and see which rules they settle.

## Stage 7: Publish and get (`publish-get`)

### Goal

A message goes into a queue through the default exchange and comes back out (**R10**, **R11**).

### Concepts

- **A message is several frames**: method, content header, body. Read [Content](SPEC.md#content-messages).
- **Opaque properties.** A broker forwards what it need not understand. Keep the property bytes as they came.
- **Shared, immutable data.** Soon one message will sit in several queues. [`Arc`](https://doc.rust-lang.org/std/sync/struct.Arc.html) lets them share it.

### Steps

1. After `basic.publish`, the channel expects a header and then a body. Store that expectation in the channel.
2. When the message is complete, route it: for now, to the queue named by the routing key, or nowhere.
3. Implement `get`, `get-ok` and `get-empty`, delivery tags included.
4. An empty queue name means the last one declared on the channel.

### Check

```python
import pika

conn = pika.BlockingConnection(pika.ConnectionParameters("127.0.0.1", 5672))
ch = conn.channel()
ch.queue_declare("jobs")
ch.basic_publish("", "jobs", b"hello", pika.BasicProperties(content_type="text/plain"))
method, props, body = ch.basic_get("jobs", auto_ack=True)
print(props.content_type, body)
print(ch.basic_get("jobs"))
conn.close()
```

```console
text/plain b'hello'
(None, None, None)
```

Then run the harness with `--stage publish-get`.

### Hints

<details>
<summary>Hint 1</summary>

An `Option` field "the publish in progress" on the channel is enough. [`Option::take`](https://doc.rust-lang.org/std/option/enum.Option.html#method.take) removes it when the message is complete.
</details>

<details>
<summary>Hint 2</summary>

Write one function that produces a method, its header and its bodies. `get-ok`, `deliver` and `return` all need it.
</details>

### Pitfalls

- Waiting for a body frame after a header that announced 0 bytes.

### Go further

Count how often a body is copied between the socket read and the socket write. Can you lose one copy?

## Stage 8: Large bodies, interleaving and content errors (`content`)

### Goal

Bodies of any size up to the limit cross the broker, split to suit the receiver, and malformed content is refused (**R12**).

### Concepts

- **The frame limit is per connection.** The publisher and the consumer may have agreed different sizes.
- **Interleaving.** Two channels may mix their frames. State per channel makes this free; state per connection makes it impossible.

### Steps

1. Gather body frames until the announced size is reached. Refuse more.
2. Split outgoing bodies to the receiving connection's `frame-max`, less the 8 bytes of framing.
3. Turn each row of the [content error table](SPEC.md#content-messages) into a check.

### Check

Run the harness with `--stage content`.

### Hints

<details>
<summary>Hint 1</summary>

[`slice::chunks`](https://doc.rust-lang.org/std/primitive.slice.html#method.chunks) yields pieces of at most a given size, and none for an empty slice.
</details>

<details>
<summary>Hint 2</summary>

Match on the pair (frame type, what the channel expects). The compiler then shows you the cases you forgot.
</details>

### Pitfalls

- Reserving memory for the announced size at once. Grow as bytes arrive.

### Go further

Unit test a 10 MB message split into frames of 4096 bytes.

## Stage 9: Consumers (`consume`)

### Goal

The broker pushes messages to consumers, in turns (**R13**).

### Concepts

- **Push instead of poll.** After `consume`, the server sends `deliver` whenever it has something. Read [basic.consume](SPEC.md#basicconsume-6020-and-consume-ok-6021) and [basic.deliver](SPEC.md#basicdeliver-6060-server).
- **One function moves messages.** A queue can become deliverable for many reasons: a publish, a new consumer, an ack, a requeue, a socket draining. Write "deliver what you can from this queue" once, and call it from all of them.

### Steps

1. Implement `consume`, `cancel`, generated tags, duplicate tags and `exclusive`.
2. Write the delivery function: while there is a message and a consumer able to take it, give it one.
3. Keep the consumers of a queue in an order, and move the one you used to the back.
4. Send `consume-ok` before the first delivery.

### Check

Run the harness with `--stage consume`.

### Hints

<details>
<summary>Hint 1</summary>

[`VecDeque`](https://doc.rust-lang.org/std/collections/struct.VecDeque.html) makes "take one out and put it at the back" cheap.
</details>

<details>
<summary>Hint 2</summary>

Make "can this consumer take a message now?" its own function. Stages 11 and 17 each add a reason to say no.
</details>

### Pitfalls

- A consumer identified by its tag alone. Tags repeat across channels and connections.

### Go further

Publish 1000 messages before consuming. What does your delivery loop do to the other clients meanwhile?

## Stage 10: Acknowledge, reject and recover (`ack`)

### Goal

Messages stay the broker's responsibility until the consumer says otherwise (**R14**).

### Concepts

- **Unacknowledged is a third place** for a message, besides waiting and gone. Read [basic.ack](SPEC.md#basicack-6080-client) and [Requeued messages](SPEC.md#requeued-messages).
- **Order after requeue.** A returned message goes back ahead of newer ones.

### Steps

1. Record each delivery that needs an acknowledgment, by tag, on its channel.
2. Implement `ack` with `multiple`, `reject` with both values of `requeue`, and `recover`.
3. Choose a queue structure that can put a message back in its original place.

### Check

Run the harness with `--stage ack`. A client script that exercises this stage also needs `qos` and `purge`, so it comes in stage 13.

### Hints

<details>
<summary>Hint 1</summary>

[`BTreeMap`](https://doc.rust-lang.org/std/collections/struct.BTreeMap.html) keeps its keys in order, so [`range`](https://doc.rust-lang.org/std/collections/struct.BTreeMap.html#method.range) answers "every tag up to this one" and [`pop_first`](https://doc.rust-lang.org/std/collections/struct.BTreeMap.html#method.pop_first) answers "the oldest".
</details>

<details>
<summary>Hint 2</summary>

Number the messages of a queue as they arrive, and keep the number with the message wherever it goes.
</details>

### Pitfalls

- Redelivering before `recover-ok` is sent.

### Go further

A consumer that rejects the same message for ever loops. How does RabbitMQ's [dead lettering](https://www.rabbitmq.com/docs/dlx) break the loop?

## Stage 11: Prefetch (`prefetch`)

### Goal

A consumer holds no more unacknowledged messages than it asked for (**R15**).

### Concepts

- **Flow control by acknowledgment.** Read [basic.qos](SPEC.md#basicqos-6010-and-qos-ok-6011), and note where it differs from the specification.

### Steps

1. Store the limit on the channel. Copy it into each consumer when it starts.
2. Count what each consumer holds. Lower the count on every way out: ack, reject, recover.
3. After the count drops, try delivering again.

### Check

Run the harness with `--stage prefetch`.

### Hints

<details>
<summary>Hint 1</summary>

One function that removes an unacknowledged entry and lowers the counter, used by all three methods, keeps them from disagreeing.
</details>

### Pitfalls

- A skipped consumer that keeps its place at the front, so every search starts with it. It is harmless here, but check your turn-taking still works.

### Go further

`prefetch-count` 0 means unlimited. What protects the server then? See stage 17.

## Stage 12: Cleaning up (`cleanup`)

### Goal

Whatever a channel or connection held is given back when it goes, however it goes (**R16**).

### Concepts

- **Ownership in a protocol.** Consumers and unacknowledged messages belong to a channel; exclusive queues belong to a connection. Read [Cleaning up](SPEC.md#cleaning-up).
- **One exit.** A polite close, a channel error, a crash of the peer and a protocol violation must all run the same code.

### Steps

1. Write "release this channel": cancel consumers, requeue, delete auto-delete queues that are now unused.
2. Write "release this connection": every channel, then its exclusive queues.
3. Call them from every way a channel or connection can end, **before** sending `close-ok`.
4. Enforce exclusivity wherever a queue is looked up.

### Check

Run the harness with `--stage cleanup`.

### Hints

<details>
<summary>Hint 1</summary>

One "look up a queue for this connection" function handles the empty name, `NOT_FOUND` and `RESOURCE_LOCKED` for every method that needs a queue.
</details>

<details>
<summary>Hint 2</summary>

When a connection dies, cancel **all** its consumers before you deliver any requeued message, or you may hand it straight back to the dead connection.
</details>

### Pitfalls

- A connection task that returns early with `?` and never tells the broker it has gone. Put the "gone" message after the session function, not inside it.

### Go further

Kill a client with `kill -9` while it holds messages and watch them come back.

## Stage 13: Purge and delete (`purge-delete`)

### Goal

Queues can be emptied and removed (**R17**).

### Concepts

- **Dangling references.** A deleted queue may still be named by consumers, unacknowledged messages and bindings.

### Steps

1. Implement [`queue.purge`](SPEC.md#queuepurge-5030-and-purge-ok-5031) and [`queue.delete`](SPEC.md#queuedelete-5040-and-delete-ok-5041).
2. Make sure one function removes a queue, and use it for `delete`, auto-delete and exclusive queues. It must forget the queue's consumers too.

### Check

Acknowledgments, prefetch and purge now work together. Save this as `work.py` and run it:

```python
import pika

conn = pika.BlockingConnection(pika.ConnectionParameters("127.0.0.1", 5672))
ch = conn.channel()
ch.queue_declare("work")
ch.queue_purge("work")
ch.basic_qos(prefetch_count=1)
for text in (b"one", b"two", b"three"):
    ch.basic_publish("", "work", text)
for method, props, body in ch.consume("work", inactivity_timeout=1):
    if method is None:
        break
    print(method.delivery_tag, body, method.redelivered)
    ch.basic_ack(method.delivery_tag)
ch.cancel()
conn.close()
```

```console
1 b'one' False
2 b'two' False
3 b'three' False
```

Then run the harness with `--stage purge-delete`.

### Hints

<details>
<summary>Hint 1</summary>

An unacknowledged message whose queue is gone has nowhere to return to. Drop it, and take it off your memory count if you have one by now.
</details>

### Pitfalls

- Requeueing into a new queue that happens to have the old name.

### Go further

RabbitMQ tells consumers their queue has gone with `basic.cancel`, an extension. Read how clients opt into it.

## Stage 14: Exchanges, direct and fanout (`exchanges`)

### Goal

Publishers name an exchange, and bindings decide where messages go (**R10**, **R18**).

### Concepts

- **The indirection that gives AMQP its shape.** A producer need not know which queues exist. Read [Routing](SPEC.md#routing) and [The exchange class](SPEC.md#the-exchange-class-40).

### Steps

1. Add the four built-in exchanges when the broker starts.
2. Implement `exchange.declare`, `exchange.delete` and `queue.bind`.
3. Route a publish by exchange type, and remove duplicate queues from the result before enqueuing.
4. Remove a queue's bindings when the queue goes.

### Check

Run the harness with `--stage exchanges`.

### Hints

<details>
<summary>Hint 1</summary>

[`sort_unstable`](https://doc.rust-lang.org/std/primitive.slice.html#method.sort_unstable) then [`dedup`](https://doc.rust-lang.org/std/vec/struct.Vec.html#method.dedup), or a [`BTreeSet`](https://doc.rust-lang.org/std/collections/struct.BTreeSet.html).
</details>

<details>
<summary>Hint 2</summary>

The default exchange need not have real bindings. It is a rule: the routing key is a queue name.
</details>

### Pitfalls

- Checking that the exchange exists when `publish` arrives, then forgetting the body frames that follow.

### Go further

A direct exchange with 10 000 bindings scans them all. What index would fix that?

## Stage 15: Topics, unbind and returns (`topics`)

### Goal

Pattern routing works and stays fast, bindings can be removed, and unroutable mandatory messages come back (**R19**).

### Concepts

- **Backtracking can explode.** Trying every split for every `#` costs exponential time on a hostile pattern. **Dynamic programming**, remembering which prefixes of the key can match the pattern so far, costs words × words.

### Steps

1. In `topic.rs`, write a pure function and test it with the table in the spec before wiring it in.

```rust
pub fn matches(binding: &str, key: &str) -> bool {
    todo!()
}
```

2. Add `queue.unbind`, `basic.return` and `immediate`.

### Check

```python
import pika

conn = pika.BlockingConnection(pika.ConnectionParameters("127.0.0.1", 5672))
ch = conn.channel()
ch.exchange_declare("logs", "topic")
queue = ch.queue_declare("", exclusive=True).method.queue
ch.queue_bind(queue, "logs", "disk.#")
for key in ("disk.sda.full", "net.eth0.down", "disk"):
    ch.basic_publish("logs", key, key.encode())
while True:
    method, props, body = ch.basic_get(queue, auto_ack=True)
    if method is None:
        break
    print(method.routing_key)
conn.close()
```

```console
disk.sda.full
disk
```

Then run the harness with `--stage topics`.

### Hints

<details>
<summary>Hint 1</summary>

Keep one row of booleans, one per prefix of the key (the empty one included). Each word of the pattern turns one row into the next.
</details>

<details>
<summary>Hint 2</summary>

Before writing code, fill in the rows by hand for `a.#.b` against `a.x.b`. Ask, for each kind of pattern word, which positions of the old row a position of the new row depends on.
</details>

### Pitfalls

- `"".split('.')` yields one empty word. The spec says an empty key has none.

### Go further

Store the bindings of a topic exchange as a tree of words and match them all in one walk.

## Stage 16: Heart-beats and timeouts (`heartbeats`)

### Goal

Dead peers are noticed, and no connection can wait for ever half way through something (**R20**, **R21**).

### Concepts

- **TCP does not tell you** that a peer's machine lost power. Traffic, or its absence, does. Read [Heart-beats](SPEC.md#heart-beats) and [Timing](SPEC.md#timing).
- **Several deadlines, one sleep.** Compute the earliest of those that apply, and wait for it beside the read.

### Steps

1. In the writer, send a heart-beat after H/2 seconds with nothing to write.
2. In the reader, track when a byte last arrived, when the current frame started, and when the handshake must be done.
3. `select!` between reading, the next deadline, and news from the writer.

### Check

Run the harness with `--stage heartbeats`. To watch heart-beats, connect `pika` with `heartbeat=2` and run your server with `RUST_LOG=debug`.

### Hints

<details>
<summary>Hint 1</summary>

[`sleep_until`](https://docs.rs/tokio/latest/tokio/time/fn.sleep_until.html) takes an instant. A `select!` branch can be switched off with `, if condition`.
</details>

<details>
<summary>Hint 2</summary>

A [`watch`](https://docs.rs/tokio/latest/tokio/sync/watch/index.html) channel is a good way to tell the writer the negotiated interval after it has started.
</details>

### Pitfalls

- A `sleep` created anew inside the loop for the idle time: every unrelated event pushes it back. Keep instants and compute from them.
- Not running a heart-beat of 0 through your arithmetic.

### Go further

Test the idle logic with [`tokio::time::pause`](https://docs.rs/tokio/latest/tokio/time/fn.pause.html), in no real time at all.

## Stage 17: Limits and slow consumers (`limits`)

### Goal

No client, however slow or greedy, can exhaust the server or hold up the others (**R21**, **R22**).

### Concepts

- **Backpressure must reach the queue.** If the broker pushes to a connection as fast as messages arrive, the queue for that socket grows without end. Count the bytes waiting to be written. Above a threshold, that connection's consumers cannot take more, so messages stay in their queues, where they are counted and limited.
- **And the reader.** A client that sends `get` for ever and reads nothing also fills the socket queue. Stop reading from it until there is room.
- **Waking up.** When the socket drains, someone must tell the broker to try again.

### Steps

1. Share a byte counter between the broker and each writer. Add on send, subtract when written.
2. Add the counter to "can this consumer take a message?".
3. When the count falls below the threshold, tell the broker.
4. Give each write a deadline for making progress.
5. Add the memory accounting of [Memory](SPEC.md#memory), `max-body`, the object limits and the connection limit.

### Check

Run the harness with `--stage limits`. While it runs, watch the memory use of your server.

### Hints

<details>
<summary>Hint 1</summary>

[`AtomicUsize`](https://doc.rust-lang.org/std/sync/atomic/struct.AtomicUsize.html) is enough for the counter, and [`Notify`](https://docs.rs/tokio/latest/tokio/sync/struct.Notify.html) wakes a reader that stopped.
</details>

<details>
<summary>Hint 2</summary>

Write in a loop with [`write`](https://docs.rs/tokio/latest/tokio/io/trait.AsyncWriteExt.html#method.write), each call under its own [`timeout`](https://docs.rs/tokio/latest/tokio/time/fn.timeout.html). One timeout around `write_all` punishes a slow but working client.
</details>

<details>
<summary>Hint 3</summary>

[`Semaphore::try_acquire_owned`](https://docs.rs/tokio/latest/tokio/sync/struct.Semaphore.html#method.try_acquire_owned) gives a permit that travels with the connection task and returns on drop.
</details>

### Pitfalls

- Waking the broker with a `try_send` that fails silently when the command channel is full. A lost wake-up means a queue that never moves again.
- A memory counter that drifts. Test that publishing and consuming many times returns it to zero.

### Go further

Give the server a `ratatui` or log summary of queue depths, and find your slowest consumer.

## Stage 18: Configuration (`config`)

### Goal

Every setting can come from a flag, the environment or a file, with validation (**R23**).

### Concepts

- **Precedence is a fold**: flag, else environment, else file, else default. `clap`'s `env` feature handles the first two if each flag is an `Option`.
- **Reject what you do not know.** A misspelled key that is silently ignored is a bug report waiting.

### Steps

1. Describe the file with `serde` structs that refuse unknown fields.
2. Merge, then validate ranges once, in one place, so a bad value is refused wherever it came from.
3. Read the user and password from the environment or the file only.
4. Exit with status 2 and a message naming the file or setting.

### Check

```console
$ printf '[server]\nprot = 1\n' > bad.toml
$ warren --config bad.toml; echo $?
```

You should see your error naming the unknown field, then `2`. Then run the harness with `--stage config`.

### Hints

<details>
<summary>Hint 1</summary>

[`#[serde(deny_unknown_fields)]`](https://serde.rs/container-attrs.html#deny_unknown_fields), on every table, with `default` so that all are optional.
</details>

### Pitfalls

- A `clap` default value. It looks like a flag was given, and the file never wins.

### Go further

Add `--check-config`, which validates and exits.

## Stage 19: Graceful shutdown (`shutdown`)

### Goal

Ctrl-C tells every client why, and the program exits promptly (**R24**).

### Concepts

- **Cancel, then wait.** A [`CancellationToken`](https://docs.rs/tokio-util/latest/tokio_util/sync/struct.CancellationToken.html) tells the tasks, a [`TaskTracker`](https://docs.rs/tokio-util/latest/tokio_util/task/task_tracker/struct.TaskTracker.html) waits for them.
- **Order in a queue.** The `close` must be the last thing sent, so it goes through the same path as everything else.

### Steps

1. Install the [`ctrl_c`](https://docs.rs/tokio/latest/tokio/signal/fn.ctrl_c.html) handler **before** you log that you are listening.
2. Stop accepting and cancel the token.
3. For each connection, have the broker release it and queue `connection.close`; wait up to 2 seconds for `close-ok`.
4. A connection still in the handshake is just closed.

### Check

Start `warren`, connect a `pika` consumer that waits in `start_consuming()`, and press Ctrl-C on the server. The client raises an error carrying `320` and `CONNECTION_FORCED`, and `warren` exits with status 0. Then run the whole harness:

```bash
cargo run -p draugr-harness -- 57 --bin /path/to/warren/target/debug/warren
```

### Hints

<details>
<summary>Hint 1</summary>

The future from `ctrl_c()` installs the handler when it is first polled, not when it is made.
</details>

### Pitfalls

- Waiting for a writer that is stuck on a client that does not read. Your write deadline from stage 17 is what frees it.

### Go further

Before closing, stop delivering but keep accepting acknowledgments for a few seconds, so consumers can finish.

## Where next

You have the core of a broker: routing, queues, acknowledgments and flow control. Real ones add disks. Read about RabbitMQ's [publisher confirms](https://www.rabbitmq.com/docs/confirms) and [quorum queues](https://www.rabbitmq.com/docs/quorum-queues), then ask what your `durable` flag would have to promise.
