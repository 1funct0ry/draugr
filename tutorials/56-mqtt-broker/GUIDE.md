# 56. MQTT broker: guide

Seventeen stages. Stages 1 to 3 build the codec, which you can test without a network. Stages 4 to 13 build the broker, 14 and 15 the publisher and subscriber, 16 and 17 the monitoring. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; ids such as **R19** refer to it.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new herald
```

```bash
cd herald
```

Add these dependencies to `Cargo.toml`:

```toml
[dependencies]
anyhow = "1.0.105"
bytes = "1.12.2"
clap = { version = "4.6.10", features = ["derive", "env"] }
ratatui = "0.30.2"
serde = { version = "1.0.230", features = ["derive"] }
thiserror = "2.0.24"
tokio = { version = "1.55.0", features = ["rt-multi-thread", "macros", "net", "io-util", "sync", "time", "signal"] }
tokio-util = { version = "0.7.20", features = ["rt"] }
toml = "1.2.3"
tracing = "0.1.45"
tracing-subscriber = { version = "0.3.24", features = ["env-filter"] }

[dev-dependencies]
tokio = { version = "1.55.0", features = ["test-util"] }
```

| Crate | Why |
|---|---|
| [`tokio`](https://docs.rs/tokio) | Sockets, tasks, channels, timers and signals |
| [`tokio-util`](https://docs.rs/tokio-util) | `CancellationToken` and `TaskTracker` for shutdown |
| [`bytes`](https://docs.rs/bytes) | Buffers you can split and share: one payload goes to many subscribers without copying |
| [`clap`](https://docs.rs/clap) | The command line, and its `env` feature for environment variables |
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | The configuration file |
| [`thiserror`](https://docs.rs/thiserror), [`anyhow`](https://docs.rs/anyhow) | Error types in the library, context in the binary |
| [`tracing`](https://docs.rs/tracing), [`tracing-subscriber`](https://docs.rs/tracing-subscriber) | Logs, on stderr |
| [`ratatui`](https://docs.rs/ratatui) | The dashboard (stage 17) |

Do not add an MQTT crate: it is the lesson.

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs       arguments, logging, runtime, exit codes
  lib.rs        declares the modules
  packet.rs     bytes into packets and back; no sockets
  topic.rs      validating and matching names and filters
  framed.rs     reading and writing whole packets on a stream
  broker.rs     sessions, routing, retained; no sockets
  server.rs     accept loop, one task per connection, shutdown
  client.rs     connect, publish, subscribe
  dashboard.rs  the terminal view
  config.rs     file, environment and flags into settings
```

The most important boundary is `broker.rs`. It takes events ("client 7 sent this packet", "client 7 is gone") and says what to send to whom. It never touches a socket, so you can unit test every rule about sessions by calling it.

To run the harness, stay in the Draugr repository and point it at your binary:

```bash
cargo run -p draugr-harness -- 56 --bin /path/to/herald/target/debug/herald --stage frame
```

`--stage` runs every stage up to and including the one named. Run `cargo build` in your project first. Run these as you go:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

## Stage 1: Split packets (`frame`)

### Goal

`herald decode` reads hex and prints `PINGREQ`, `PINGRESP` and `DISCONNECT`, splitting a run of packets correctly and rejecting bad headers (**R1**, **R4**).

### Concepts

- The [fixed header](SPEC.md#fixed-header), and its **variable length integer**: 7 bits of value per byte, and a flag that says "more".
- "Not enough bytes yet" and "these bytes are wrong" are **different results**. On a socket the first means read again; the second means hang up. Design for that now.

### Steps

1. Create the command line with `clap`'s derive API: a `decode` subcommand, `--help`, `--version`.
2. Read standard input up to the limit, turn hex pairs into bytes.
3. In `packet.rs`, define a packet `enum` and an error type. A signature that serves both the decoder and, later, the sockets:

   ```rust,ignore
   /// `Ok(None)`: the buffer does not hold a whole packet yet.
   pub fn decode(buf: &mut BytesMut, max_len: usize) -> Result<Option<Packet>, DecodeError> { todo!() }
   ```

4. Consume bytes from the buffer only when a whole packet is there.
5. Print lines as [`decode`](SPEC.md#decode) says. Bytes left over at the end of input mean an incomplete packet.

### Check

```console
$ echo 'c0 00 d0 00' | herald decode
PINGREQ
PINGRESP
```

Run the harness with `--stage frame`.

### Hints

<details>
<summary>Hint 1</summary>

Write the length integer as its own small function that returns the value and how many bytes it used, and unit test it with the table in the specification.

</details>

<details>
<summary>Hint 2</summary>

[`BytesMut::split_to`](https://docs.rs/bytes/latest/bytes/struct.BytesMut.html#method.split_to) takes a finished packet off the front, and [`freeze`](https://docs.rs/bytes/latest/bytes/struct.BytesMut.html#method.freeze) makes it cheap to share.

</details>

### Pitfalls

- Refusing a fifth length byte only after reading it, instead of when the fourth says "more".
- Waiting for a body that exceeds the limit. Refuse it from the header.

### Go further

Write a `proptest` that any `u32` below the maximum survives encoding and decoding.

## Stage 2: Decode CONNECT and CONNACK (`connect-codec`)

### Goal

`decode` prints both, and rejects every malformed CONNECT (**R2**, **R4**).

### Concepts

- [Strings and binary data](SPEC.md#strings-and-numbers), and what UTF-8 forbids here.
- [CONNECT](SPEC.md#connect): the flags byte decides which fields follow.

### Steps

1. Write a small reader over a packet body with methods for a byte, a 16-bit number, a string and binary data. Each returns an error instead of running past the end.
2. Model the flags' optional fields with `Option`: a will is one struct or nothing, so it cannot be half there.
3. Keep the protocol level in the error for a level that is not 4; the broker will need to tell it apart from other errors.
4. Require that the body is used up exactly.

### Check

```console
$ echo '10 0e 00 04 4d 51 54 54 04 02 00 3c 00 02 63 31' | herald decode
CONNECT id=c1 clean=1 keepalive=60
```

### Hints

<details>
<summary>Hint 1</summary>

[`str::from_utf8`](https://doc.rust-lang.org/std/str/fn.from_utf8.html) already rejects surrogates. You must still look for U+0000 yourself.

</details>

### Pitfalls

- Checking the level after the flags. A level 5 CONNECT has extra fields, and the answer for it is code 1, not "malformed".

## Stage 3: Decode the rest (`codec`)

### Goal

All fourteen packets decode (**R3**, **R4**). You also write the encoder, which the next stage needs.

### Concepts

- [PUBLISH](SPEC.md#publish), whose flags carry meaning, and the [others](SPEC.md#commands-and-replies).
- [Topic names and filters](SPEC.md#topics-and-filters): two different kinds of string.

### Steps

1. Add the variants. A good PUBLISH has an identifier exactly when its QoS is above 0; can your types say so?
2. Put validation of names and filters in `topic.rs`, with unit tests from the table.
3. Write the encoder for every packet, and a test that decoding an encoded packet gives the packet back.

### Check

```console
$ echo '82 08 00 01 00 03 61 2f 62 01' | herald decode
SUBSCRIBE id=1 a/b:1
```

### Hints

<details>
<summary>Hint 1</summary>

An `enum` with variants "at most once", "at least once with this id", "exactly once with this id" makes a QoS 1 publish without an identifier impossible to build.

</details>

<details>
<summary>Hint 2</summary>

[`NonZeroU16`](https://doc.rust-lang.org/std/num/type.NonZeroU16.html) is a ready-made packet identifier.

</details>

### Pitfalls

- The flags of SUBSCRIBE, UNSUBSCRIBE and PUBREL are `0010`, not zero.

## Stage 4: Accept clients (`connect`)

### Goal

`herald serve` answers CONNECT and PINGREQ, closes on DISCONNECT and on rule breaking, and serves many clients at once (**R5** to **R8**).

### Concepts

- TCP has no message boundaries. You read into a growing buffer and decode as many packets as it holds.
- [States](SPEC.md#states) and the [order of CONNECT checks](SPEC.md#connack).
- A task per connection, as in tutorial 50.

### Steps

1. Add `serve` with `--listen`, `--max-packet` and clap range checks. Log the bound address.
2. In `framed.rs`, write the reading side: a function that returns the next packet from a stream and its buffer, reading more when needed, and reporting a clean end of stream separately.
3. For each connection: read CONNECT, decide the return code, answer, then loop.
4. Treat packets a client may never send as violations. For the packets you do not handle yet, ignore them.
5. A decode error for one client must end that task only.

### Check

```console
$ printf '\x10\x0e\x00\x04MQTT\x04\x02\x00\x3c\x00\x02c1\xc0\x00\xe0\x00' | nc 127.0.0.1 1883 | xxd
00000000: 2002 0000 d000                            .....
```

### Hints

<details>
<summary>Hint 1</summary>

[`AsyncReadExt::read_buf`](https://docs.rs/tokio/latest/tokio/io/trait.AsyncReadExt.html#method.read_buf) appends to a `BytesMut`. Zero bytes read means the peer closed.

</details>

<details>
<summary>Hint 2</summary>

[`TcpStream::into_split`](https://docs.rs/tokio/latest/tokio/net/struct.TcpStream.html#method.into_split) gives the two halves to two owners. You will want that very soon.

</details>

### Pitfalls

- Reading once and assuming one packet. The split and joined tests exist for this.
- Decoding again only after another read, while the buffer still holds a packet.

## Stage 5: Timeouts, limits and shutdown (`liveness`)

### Goal

Silent connections are closed, clients are limited, and Ctrl-C ends the broker cleanly (**R9** to **R12**).

### Concepts

- [Keep Alive](SPEC.md#timing) is how a broker notices a device that lost power: TCP alone may never say.
- Cooperative cancellation: every task watches one token.

### Steps

1. Put a deadline on waiting for CONNECT (`--connect-timeout`).
2. After CONNECT, wrap each wait for the next packet in the Keep Alive limit, when there is one.
3. Count clients and refuse with code 3 over `--max-clients`. Also bound raw connections.
4. On SIGINT or SIGTERM cancel the token, stop accepting, wait for the tasks, exit 0.

### Check

```bash
bash -c 'exec 3<>/dev/tcp/127.0.0.1/1883; printf "\x10\x0e\x00\x04MQTT\x04\x02\x00\x01\x00\x02c1" >&3; time xxd <&3'
```

It prints the CONNACK, `2002 0000`, and after about a second and a half `xxd` sees the broker close the connection, so `time` reports `real 0m1.5s` or so.

### Hints

<details>
<summary>Hint 1</summary>

[`tokio::time::timeout`](https://docs.rs/tokio/latest/tokio/time/fn.timeout.html) around "read the next packet" restarts itself at every packet.

</details>

<details>
<summary>Hint 2</summary>

[`CancellationToken`](https://docs.rs/tokio-util/latest/tokio_util/sync/struct.CancellationToken.html), [`TaskTracker`](https://docs.rs/tokio-util/latest/tokio_util/task/task_tracker/struct.TaskTracker.html) and [`Semaphore::try_acquire_owned`](https://docs.rs/tokio/latest/tokio/sync/struct.Semaphore.html#method.try_acquire_owned).

</details>

### Pitfalls

- Putting the timeout around a single `read`, so that a client dribbling one byte at a time is never dropped: only complete packets count.

## Stage 6: Publish and subscribe (`pubsub`)

### Goal

Messages travel from publishers to subscribers of exactly that topic, at QoS 0 (**R13** to **R15**).

### Concepts

This is the architectural step. Many connection tasks need one shared picture of who subscribed to what. Instead of a lock around a map, give the map to **one task** and send it messages:

```text
connection task ──events──▶ broker task ──packets──▶ that client's writer task
   (reads socket)          (owns all state)             (writes socket)
```

- Every client has a bounded channel to its writer. The broker must **never `await`** on it: one stuck client would stop everyone.

### Steps

1. Define the events (new client with its sender, packet received, gone) and the broker's state.
2. Make `broker.rs` a type with a method per event that does no I/O. Unit test it with channels.
3. Split each connection into a reader and a writer. The reader forwards packets to the broker.
4. Handle SUBSCRIBE, UNSUBSCRIBE and PUBLISH (QoS 0), matching names exactly for now.
5. Deliver with [`try_send`](https://docs.rs/tokio/latest/tokio/sync/mpsc/struct.Sender.html#method.try_send) and decide what a full channel means for each kind of packet. PINGRESP can go through the same channel.
6. When a connection is to be closed, make sure what was already queued is written first.

### Check

In two terminals (they need the `mosquitto` clients; or wait for stages 14 and 15):

```bash
mosquitto_sub -t news -v
```

```bash
mosquitto_pub -t news -m hello
```

### Hints

<details>
<summary>Hint 1</summary>

Give each connection a number, and name clients by it in events. Identifiers chosen by clients can collide, and a late "gone" from an old connection must not remove its successor.

</details>

<details>
<summary>Hint 2</summary>

When the broker drops a client's sender, the writer's `recv` returns `None` after the queued packets. That is a whole "close this connection" mechanism.

</details>

### Pitfalls

- An unbounded channel. It works until one subscriber stalls, then your memory fills.
- A writer stuck forever in `write_all` on a dead peer. Give writes a timeout or make them cancellable.

### Go further

Encode each PUBLISH once and give all QoS 0 subscribers the same `Bytes`.

## Stage 7: Wildcards and limits (`wildcards`)

### Goal

`+` and `#` work, `$` topics are protected, overlapping filters give one copy, and subscriptions are limited (**R16** to **R18**).

### Concepts

- [Topic filters](SPEC.md#topics-and-filters), level by level.

### Steps

1. In `topic.rs`, write matching as a pure function. Turn the whole table into unit tests first.

   ```rust,ignore
   pub fn matches(filter: &str, name: &str) -> bool { todo!() }
   ```

2. Route by session, not by filter: collect who matches, then send once each.
3. Discard publications to `$` names, after acknowledging what needs it.
4. Enforce `--max-subscriptions` with return code `80`.

### Check

```bash
mosquitto_sub -t 'home/+/temp' -v
```

```bash
mosquitto_pub -t home/kitchen/temp -m 21.5
```

### Hints

<details>
<summary>Hint 1</summary>

[`str::split`](https://doc.rust-lang.org/std/primitive.str.html#method.split) on `/` keeps empty levels, which you want. Compare two iterators of levels, and think carefully about who runs out first.

</details>

### Pitfalls

- `a/#` must match `a`.

### Go further

A list of filters is checked one by one for every message. Build a trie of levels and measure the difference with ten thousand subscriptions.

## Stage 8: At least once (`qos1`)

### Goal

QoS 1 in both directions (**R19**).

### Concepts

- [Delivery and quality of service](SPEC.md#delivery-and-quality-of-service). The two legs of a message's journey are independent.
- "In flight": sent and not yet acknowledged. The broker must remember it.

### Steps

1. Answer an incoming QoS 1 PUBLISH with PUBACK, before routing.
2. Give each client state the next packet identifier and an ordered record of what is in flight, including the message itself.
3. Deliver at the lower of the two QoS values, taking the highest grant among matching filters.
4. Remove on PUBACK; ignore unknown ones.

### Check

```bash
mosquitto_sub -t q -q 1 -d
```

```bash
mosquitto_pub -t q -q 1 -m once
```

The `-d` output shows the PUBLISH with `m1` and the PUBACK going back.

### Hints

<details>
<summary>Hint 1</summary>

A `VecDeque` of in-flight entries keeps sending order, which stage 12 needs. A search by identifier is fine while the window is small.

</details>

### Pitfalls

- Using the publisher's packet identifier for the subscriber.
- Handing out an identifier that is still in flight after wrapping around.

## Stage 9: Exactly once (`qos2`)

### Goal

QoS 2 in both directions (**R20**, **R21**).

### Concepts

- Why four packets: PUBREC says "I have it, stop sending the message"; PUBREL says "I will never send that identifier again, you may forget it". See [the rules](SPEC.md#delivery-and-quality-of-service).

### Steps

1. Keep, per client, the set of QoS 2 identifiers received and not released.
2. Extend the in-flight entry with a stage: waiting for PUBREC, or for PUBCOMP.
3. Answer every case in the specification, unknown identifiers included.

### Check

```bash
mosquitto_pub -t q -q 2 -m once -d
```

With a QoS 2 subscriber running, the output shows PUBREC, PUBREL and PUBCOMP.

### Hints

<details>
<summary>Hint 1</summary>

After PUBREC you no longer need the payload, only the identifier. A state `enum` can express that.

</details>

### Pitfalls

- Routing on PUBREL *and* on PUBLISH. Pick the one the specification names.

## Stage 10: Retained messages (`retained`)

### Goal

A newcomer learns the last value of a topic at once (**R22**).

### Concepts

- [Retained messages](SPEC.md#retained-messages): the RETAIN flag means "store this" going in and "this is old news" coming out.

### Steps

1. Keep a sorted map from topic name to stored message.
2. Store, replace or remove on PUBLISH, within `--max-retained`.
3. After the SUBACK, send the matches, filter by filter.

### Check

```bash
mosquitto_pub -t lamp -m on -r
```

```bash
mosquitto_sub -t lamp -F '%r %p' -C 1
```

It prints `1 on`.

### Hints

<details>
<summary>Hint 1</summary>

[`BTreeMap`](https://doc.rust-lang.org/std/collections/struct.BTreeMap.html) iterates in key order, which for strings is byte order.

</details>

### Pitfalls

- Forwarding the incoming RETAIN flag to current subscribers.

## Stage 11: Wills and takeover (`wills`)

### Goal

The broker announces a client's death, and a returning client replaces its ghost (**R23**, **R24**).

### Concepts

- [Will messages](SPEC.md#will-messages): every ending except DISCONNECT and shutdown.
- A device that lost power reconnects long before its old connection times out. [Takeover](SPEC.md#sessions) handles it.

### Steps

1. Store the will with the connection. Discard it on DISCONNECT.
2. When a connection ends any other way, publish it through the same code as a PUBLISH.
3. Keep a map from client identifier to connection. On a new CONNECT with a known one, close the old.
4. Make sure shutdown publishes nothing.

### Check

```bash
mosquitto_sub -t 'dead/#' -v
```

```bash
mosquitto_sub -t x --will-topic dead/me --will-payload gone
```

Kill the second with `kill -9`: the first prints `dead/me gone`.

### Hints

<details>
<summary>Hint 1</summary>

One function "this connection ended, cleanly or not" in the broker, called from every path, keeps you from forgetting one.

</details>

### Pitfalls

- The old connection's task reporting "gone" after the takeover, and removing the new client. Your connection numbers prevent this.

## Stage 12: Persistent sessions (`sessions`)

### Goal

A client that asks for CleanSession 0 loses nothing while it is away (**R25** to **R27**).

### Concepts

- [Sessions](SPEC.md#sessions). The session and the connection are now two things with two lifetimes.
- [Window and queue](SPEC.md#delivery-and-quality-of-service).

### Steps

1. Split the broker's state: a session (subscriptions, queue, in flight, counters, received QoS 2 identifiers) with an optional live connection.
2. Implement the CONNECT table and Session Present.
3. While absent, queue QoS 1 and 2 messages up to `--max-queued`; count what you drop.
4. With `--max-inflight`, send only as acknowledgements free the window.
5. On resuming, resend in order: DUP PUBLISH or PUBREL. Then drain the queue.
6. Enforce `--max-sessions`.

Write unit tests against `broker.rs`: this stage is easy to test there and fiddly to debug over a socket.

### Check

```bash
mosquitto_sub -t q -q 1 -i keeper -c -C 1 -W 1
```

```bash
mosquitto_pub -t q -q 1 -m waiting
```

```bash
mosquitto_sub -t q -q 1 -i keeper -c -C 1
```

The first gives up after a second, leaving the session. The last prints `waiting`.

### Hints

<details>
<summary>Hint 1</summary>

One "pump" function that moves messages from the queue into the window while there is room, called after anything that frees a place or adds a message, covers all the cases.

</details>

<details>
<summary>Hint 2</summary>

Assign the packet identifier when a message enters the window, not when it is queued.

</details>

### Pitfalls

- A connected client with a full channel: a QoS 1 packet must not silently vanish from the window. Think about what [Timing](SPEC.md#timing) requires, and how large the channel must be.

## Stage 13: Users and configuration (`auth`)

### Goal

A TOML file sets limits and users; flags and environment override it (**R28** to **R30**).

### Concepts

- [Configuration](SPEC.md#configuration) and its precedence.
- Comparing secrets: `==` may stop at the first different byte.

### Steps

1. Deserialize the file with `#[serde(deny_unknown_fields)]`.
2. Make each flag an `Option`, and merge: flag or environment, else file, else default. Validate the merged result, so a bad value is rejected wherever it came from.
3. Map every configuration error to exit code 2.
4. Check credentials in the order the [CONNACK section](SPEC.md#connack) gives. Warn when listening beyond loopback without users.

### Check

```console
$ mosquitto_pub -u ann -P wrong -t x -m y
Connection error: Connection Refused: bad user name or password
Error: The connection was refused
```

### Hints

<details>
<summary>Hint 1</summary>

clap's [`env`](https://docs.rs/clap/latest/clap/struct.Arg.html#method.env) attribute gives you "flags over environment" for free.

</details>

### Pitfalls

- A password in a `Debug`-printed settings struct ends up in your logs.

### Go further

Store password hashes with `argon2`, and verify them on [`spawn_blocking`](https://docs.rs/tokio/latest/tokio/task/fn.spawn_blocking.html) so hashing cannot stall the runtime.

## Stage 14: The publisher (`pub`)

### Goal

`herald pub` delivers one message at any QoS and exits (**R31**, **R32**).

### Concepts

- The client's side of each [exchange](SPEC.md#delivery-and-quality-of-service).
- "Success" means the broker took responsibility, so wait for it.

### Steps

1. In `client.rs`, write `connect`: open, send CONNECT, expect CONNACK. Reuse your codec and reader.
2. Publish, complete the exchange, DISCONNECT, then flush before exiting.
3. Put `--timeout` around every wait, and give each failure a clear message.

### Check

```console
$ herald pub -t x -m y -q 2; echo $?
0
$ herald pub --server 127.0.0.1:9 -t x -m y; echo $?
herald: cannot connect to 127.0.0.1:9: Connection refused (os error 61)
1
```

The system's error text differs between platforms.

### Hints

<details>
<summary>Hint 1</summary>

[`ArgGroup`](https://docs.rs/clap/latest/clap/struct.ArgGroup.html) expresses "exactly one of `-m` and `--stdin`".

</details>

### Pitfalls

- Exiting right after `write_all` of a QoS 0 message and DISCONNECT without shutting the stream down.

## Stage 15: The subscriber (`sub`)

### Goal

`herald sub` prints messages until told to stop, keeping the connection alive (**R32** to **R34**).

### Concepts

- A client that does three things at once: read packets, send pings, watch for Ctrl-C.
- **Cancel safety**: what happens to a half-read packet when another `select!` branch wins.

### Steps

1. Subscribe, check the SUBACK codes, and handle PUBLISH even before it.
2. Acknowledge by QoS; remember received QoS 2 identifiers.
3. Track when you last sent, and when a ping is outstanding.
4. Handle `--count`, `--persist` and the will flags.

### Check

```console
$ herald sub -t t -v --count 1
t hello
```

with `herald pub -t t -m hello` in another terminal.

### Hints

<details>
<summary>Hint 1</summary>

A reader that keeps its partial data in a buffer it owns, not in a local of the future, is safe to drop and call again.

</details>

<details>
<summary>Hint 2</summary>

[`tokio::time::sleep_until`](https://docs.rs/tokio/latest/tokio/time/fn.sleep_until.html) with a deadline you move, one for the next ping and one for the reply.

</details>

### Pitfalls

- Restarting a relative `sleep` in every loop turn: incoming messages then postpone your ping forever, and the broker drops you.
- `println!` panics when the pipe closes. Write to a locked stdout and handle the error.

## Stage 16: Counters and stats (`sys`)

### Goal

The broker reports on itself as ordinary MQTT messages, and `herald stats` prints them (**R35**, **R36**).

### Concepts

- [`$SYS` topics](SPEC.md#sys-topics): monitoring needs no second protocol and no second port.

### Steps

1. Count in the broker, where the events already are.
2. Produce the values as a list of name and value. Use it twice: on SUBSCRIBE, and on a timer.
3. Add the timer as another branch of the broker task's `select!`.
4. Write `stats` with your client.

### Check

```bash
herald stats
```

```bash
mosquitto_sub -t '$SYS/broker/#' -v -C 9
```

### Hints

<details>
<summary>Hint 1</summary>

[`tokio::time::interval`](https://docs.rs/tokio/latest/tokio/time/fn.interval.html) fires immediately the first time. [`interval_at`](https://docs.rs/tokio/latest/tokio/time/fn.interval_at.html) does not. An interval of 0 means no timer at all.

</details>

### Pitfalls

- Counting `$SYS` publications as messages sent, so the numbers grow by being read.

## Stage 17: The dashboard (`dashboard`)

### Goal

A live terminal view of the broker (**R37**).

### Concepts

- `ratatui` draws the whole screen from your state each time; you keep the state.
- Raw mode and the alternate screen must be undone on **every** exit, errors and panics included.
- Rates come from differences: you only receive totals.

### Steps

1. Refuse to start unless stdout is a terminal.
2. Keep a model (latest values, a bounded history of rates) with a method to apply a message. Keep drawing a pure function of the model.

   ```rust,ignore
   pub fn draw(frame: &mut ratatui::Frame, model: &Model) { todo!() }
   ```

3. Show the values in a table and the two message rates as sparklines.
4. Run one loop over three sources: MQTT messages, key presses, and Ctrl-C.
5. Unit test `draw` with [`TestBackend`](https://docs.rs/ratatui/latest/ratatui/backend/struct.TestBackend.html): render, then look for the text you expect.

### Check

The harness can only check the refusal. Try it yourself, with a broker started with `--sys-interval 1` and some publishing going on:

```bash
herald dashboard
```

Press `q`; your shell must be as you left it. Run the unit tests with `cargo test`.

### Hints

<details>
<summary>Hint 1</summary>

[`ratatui::init` and `ratatui::restore`](https://docs.rs/ratatui/latest/ratatui/fn.init.html) do the terminal setup, with a panic hook. `std` has [`IsTerminal`](https://doc.rust-lang.org/std/io/trait.IsTerminal.html).

</details>

<details>
<summary>Hint 2</summary>

`ratatui::crossterm::event::read` blocks. Give it a thread of its own that sends what it reads into a channel. In raw mode, Ctrl-C arrives as a key press, not a signal.

</details>

### Pitfalls

- Logging to the terminal while the dashboard owns it.
- A history that grows forever.

### Go further

Keep a count per topic in the broker, publish the ten busiest under `$SYS`, and show them.

## You are done

```bash
cargo run -p draugr-harness -- 56 --bin /path/to/herald/target/debug/herald
```

Then point something real at it: `mosquitto` clients, or a microcontroller on your own network, with users configured. You have built what sits in the middle of a great many sensor networks. Tutorial 57, AMQP, shows a broker with far richer routing.
