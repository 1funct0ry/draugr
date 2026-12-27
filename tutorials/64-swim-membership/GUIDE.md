# 64. Cluster membership agent: guide

Fifteen stages. Stages 1 to 5 get members talking and knowing each other, 6 and 7 build the table and the gossip, 8 to 12 are SWIM itself, and 13 to 15 make it fit to run. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R5** refer to it.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new murmur
```

```bash
cd murmur
```

Add these dependencies to `Cargo.toml`:

```toml
[dependencies]
anyhow = "1.0.105"
clap = { version = "4.6.10", features = ["derive", "env"] }
rand = "0.10.5"
serde = { version = "1.0.230", features = ["derive"] }
thiserror = "2.0.24"
tokio = { version = "1.55.0", features = ["rt-multi-thread", "macros", "net", "time", "signal"] }
toml = "1.2.3"
tracing = "0.1.45"
tracing-subscriber = { version = "0.3.24", features = ["env-filter"] }
```

| Crate | Why |
|---|---|
| [`tokio`](https://docs.rs/tokio) | The UDP socket, timers and signals |
| [`rand`](https://docs.rs/rand) | Choosing helpers, shuffling the probe order |
| [`clap`](https://docs.rs/clap) | Command line and environment variables |
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | The configuration file |
| [`thiserror`](https://docs.rs/thiserror), [`anyhow`](https://docs.rs/anyhow) | Errors in the library, context in the binary |
| [`tracing`](https://docs.rs/tracing), [`tracing-subscriber`](https://docs.rs/tracing-subscriber) | Diagnostics on stderr |

No SWIM or gossip crate. The protocol is the subject.

A shape to aim for. You do not need every file on day one.

```text
src/
  main.rs         arguments, logging, exit code
  lib.rs          declares the modules
  wire.rs         bytes to messages and back; no sockets
  membership.rs   records, merge rules, gossip queue, probe order; no sockets
  agent.rs        the socket, the timers, the failure detector
  query.rs        the members command
  config.rs       settings and precedence
```

One boundary pays for itself many times over: **`membership.rs` neither sends nor sleeps.** It is told what happened and when, and it answers with the events to print and the updates to send. Every rule in the specification can then be unit tested with made-up addresses and made-up instants.

Run the harness from the Draugr repository:

```bash
cargo run -p draugr-harness -- 64 --bin /path/to/murmur/target/debug/murmur --stage listen
```

`--stage` runs every stage up to and including the one named. Run `cargo build` first, and these as you go:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

Most checks below send a datagram with `printf` and `nc -u`, and show the reply with `xxd`. Run your agent with `--period-ms 60000` for these, so that it does not start probing you in the middle.

## Stage 1: Command line, socket and shutdown (`listen`)

### Goal

`murmur agent` binds its address, logs it, and stops cleanly on Ctrl-C (**R1** to **R3**).

### Concepts

- **Your address is your name.** Other members will record the source address of your datagrams. That is why `0.0.0.0` is refused.
- **stdout is for events, stderr for logs.** Set this up now; the tests read both.

### Steps

1. Define the `agent` and `members` subcommands with `clap`, with every flag from the [command line](SPEC.md#command-line) section. `members` can do nothing yet.
2. Parse addresses with [`SocketAddrV4`](https://doc.rust-lang.org/std/net/struct.SocketAddrV4.html) and reject those the specification forbids. Check the number ranges, and the rule that ties the probe timeout to the period.
3. Set up [`tracing_subscriber`](https://docs.rs/tracing-subscriber) to write to stderr.
4. Install handlers for SIGINT and SIGTERM, **then** bind a [`tokio::net::UdpSocket`](https://docs.rs/tokio/latest/tokio/net/struct.UdpSocket.html), then log `listening on IP:PORT`.
5. Wait for a signal and return.

### Check

```console
$ murmur agent --period-ms 300
murmur: timeout_ms (a third of the period at most) is out of range
$ echo $?
2
```

Your wording may differ; the status may not. Then run the harness with `--stage listen`.

### Hints

<details>
<summary>Hint 1</summary>

[`tokio::signal::unix::signal`](https://docs.rs/tokio/latest/tokio/signal/unix/fn.signal.html) returns a stream you can wait on repeatedly, inside `select!` later.
</details>

<details>
<summary>Hint 2</summary>

`clap` exits with 2 by itself for what it can check. For the rest, give your configuration errors their own type, and let `main` pick the status from it.
</details>

### Pitfalls

- Logging "listening" before the signal handlers exist: a quick Ctrl-C then kills you.

### Go further

Read about [`SO_RCVBUF`](https://man7.org/linux/man-pages/man7/socket.7.html): what happens to datagrams that arrive faster than you read them?

## Stage 2: Answer a ping (`ping`)

### Goal

A `PING` is answered with an `ACK`; anything malformed is dropped (**R4**, **R5**).

### Concepts

- **A fixed header, then a counted list.** See [Message format](SPEC.md#message-format). The length of a valid datagram follows exactly from its type and count.
- **One datagram, one message.** There is no stream to reassemble, so a parser gets all of it or nothing.

### Steps

1. Write the types for a message, a type-specific body and an update. A `match` on the body should make a `PING` with a target impossible to build.
2. Write `decode` and `encode` for all seven types. An interface to aim for:

   ```rust,ignore
   pub fn decode(bytes: &[u8]) -> Result<Message, WireError> {
       todo!()
   }

   pub fn encode(message: &Message) -> Vec<u8> {
       todo!()
   }
   ```

3. Unit test both: every type survives a round trip, and **every** prefix of a valid datagram is refused.
4. In the agent, receive in a loop together with the signals, using [`tokio::select!`](https://docs.rs/tokio/latest/tokio/macro.select.html). Answer pings.

### Check

With the agent running:

```console
$ printf '\x53\x57\x01\x01\x00\x00\x00\x07\x00\x00\x00\x00\x00' | nc -u -w 1 127.0.0.1 7946 | xxd
00000000: 5357 0102 0000 0007 0000 0000 7f00 0001  SW..............
00000010: 1f0a 00                                  ...
```

### Hints

<details>
<summary>Hint 1</summary>

[`split_first_chunk`](https://doc.rust-lang.org/std/primitive.slice.html#method.split_first_chunk) takes a fixed number of bytes off the front of a slice and returns `None` when there are too few. No indexing, no panics.
</details>

<details>
<summary>Hint 2</summary>

Make the receive buffer comfortably larger than the largest legal datagram. A datagram too big for the buffer is silently cut short.
</details>

### Pitfalls

- Stopping the agent because a receive returned an error. On some systems one unreachable peer causes that.
- Allocating or looping according to `count` before checking it against the length.

### Go further

Fuzz your decoder with [`cargo-fuzz`](https://rust-fuzz.github.io/book/cargo-fuzz.html).

## Stage 3: Let others join (`join`)

### Goal

A `JOIN` is answered with the list, and new members are printed (**R6** to **R8**).

### Concepts

- **The member table** is a map from address to record: state and incarnation.
- **Hearing is believing.** See [What every message tells you](SPEC.md#what-every-message-tells-you).

### Steps

1. Create `membership.rs` with the table. For now it only needs to add members that are new.
2. Add the sender of every `PING`, `ACK`, `PING-REQ` and `JOIN`, with the incarnation from the header. Return the event lines rather than printing them from inside.
3. Print events in the agent, and flush.
4. Answer `JOIN` with `WELCOME`: everyone you know, and yourself, 100 to a datagram.

### Check

```console
$ printf '\x53\x57\x01\x04\x00\x00\x00\x01\x00\x00\x00\x00\x00' | nc -u -w 1 127.0.0.1 7946 | xxd
00000000: 5357 0105 0000 0001 0000 0000 0201 7f00  SW..............
00000010: 0001 c25a 0000 0000 017f 0000 011f 0a00  ...Z............
00000020: 0000 00                                  ...
```

The `c25a` is the port `nc` happened to use; yours differs. The agent prints a `join` line for it. The order of the two updates is free.

### Hints

<details>
<summary>Hint 1</summary>

[`chunks`](https://doc.rust-lang.org/std/primitive.slice.html#method.chunks) does the splitting.
</details>

<details>
<summary>Hint 2</summary>

`println!` panics if stdout is closed. Use [`writeln!`](https://doc.rust-lang.org/std/macro.writeln.html) and handle the result.
</details>

### Pitfalls

- Adding a member before you know the whole datagram is valid.

### Go further

Why does the paper consider a well-known coordinator acceptable for joining, but not for detecting failures?

## Stage 4: Ask an agent for its list (`members`)

### Goal

`murmur members` prints what an agent knows (**R9** to **R11**).

### Concepts

- **Request and reply over UDP**: nothing tells you the reply is lost except your own timeout.
- **An answer in pieces** needs a way to know it is complete: the `total` field.

### Steps

1. In the agent, answer `QUERY` with `STATUS`. It adds nobody.
2. In `query.rs`, bind a socket on port 0, send the query with a random `seq`, and collect replies until you have `total` members.
3. Put [`tokio::time::timeout`](https://docs.rs/tokio/latest/tokio/time/fn.timeout.html) around the **whole** collection, not each receive.
4. Sort and print.

### Check

With the agent from stage 3, after the `JOIN` above:

```console
$ murmur members
127.0.0.1:7946 alive 0
127.0.0.1:49754 alive 0
```

### Hints

<details>
<summary>Hint 1</summary>

A [`BTreeMap`](https://doc.rust-lang.org/std/collections/struct.BTreeMap.html) keyed by address removes duplicates and sorts. See how `SocketAddrV4` orders itself.
</details>

### Pitfalls

- Accepting a reply from another address or with another `seq`.

### Go further

A `QUERY` is 13 bytes and its answer may be thousands. How would you stop a forger using your agent to flood somebody else?

## Stage 5: Join through a seed (`seed`)

### Goal

`--join` brings an agent into a cluster (**R12**). Two agents now find each other.

### Concepts

- **Retry without a connection.** The `JOIN` or the `WELCOME` may be lost, so you repeat until welcomed.
- **Your first timer.** The protocol period.

### Steps

1. Send `JOIN` to every seed at start, then on each tick until a `WELCOME` arrives. Skip your own address.
2. Make the first tick one period after the start, and add it to your `select!`.
3. Accept `WELCOME` only from a seed, and apply its updates in order. Until stage 6, applying means: add those you do not have.

### Check

Listen where the seed would be, then start an agent pointed at it:

```console
$ nc -u -l 127.0.0.1 7947 | xxd
00000000: 5357 0104 253c f5be 0000 0000 00         SW..%<.......
```

```bash
murmur agent --join 127.0.0.1:7947 --period-ms 60000
```

The four bytes after `5357 0104` are your `seq`. (`xxd` prints a short line only when `nc` exits: press Ctrl-C in its terminal.) Then run two real agents and watch each print the other.

### Hints

<details>
<summary>Hint 1</summary>

[`interval_at`](https://docs.rs/tokio/latest/tokio/time/fn.interval_at.html) lets you choose the first tick. Or keep the next deadline yourself with [`sleep_until`](https://docs.rs/tokio/latest/tokio/time/fn.sleep_until.html), which you will want for the other timers anyway.
</details>

### Pitfalls

- A `sleep(period)` created afresh inside `select!` restarts every time another branch wins: under traffic it never fires. Remember the deadline, not the duration.

### Go further

Accept host names as seeds with [`lookup_host`](https://docs.rs/tokio/latest/tokio/net/fn.lookup_host.html).

## Stage 6: Which update wins (`merge`)

### Goal

Updates carried by messages change your table according to the precedence rules, with the right events (**R18**).

### Concepts

- **Messages arrive late, twice and out of order.** The rules in [Which update wins](SPEC.md#which-update-wins) give the same result whatever the order. Convince yourself of that with two updates and a piece of paper: it is why the protocol works at all.
- **Tombstones.** A failed member stays in the table, so that older news cannot resurrect it.

### Steps

1. Write one function through which **every** change to the table goes: header, `WELCOME` and piggybacked updates alike.
2. Implement the precedence table. Then the [events table](SPEC.md#events), which depends only on the old and new states.
3. Apply the updates in `PING`, `ACK`, `PING-REQ` and `JOIN` after the header. Ignore those in `QUERY` and `STATUS`.
4. Ignore updates about yourself for now.
5. Unit test all sixteen pairs of states, at lower, equal and higher incarnations. A loop over a table is better than forty-eight functions.

### Check

```bash
cargo run -p draugr-harness -- 64 --bin /path/to/murmur/target/debug/murmur --stage merge
```

### Hints

<details>
<summary>Hint 1</summary>

Look at the table in the specification row by row. Is there one ordering on (incarnation, state) that produces all of it?
</details>

<details>
<summary>Hint 2</summary>

`match` on the pair (old state, new state) for the events, with "no record" as `None`.
</details>

### Pitfalls

- A `_ =>` arm that hides a pair you never thought about.

### Go further

Write a property test with [`proptest`](https://docs.rs/proptest): applying the same updates in any order leaves the same record.

## Stage 7: Spread the news (`gossip`)

### Goal

Changes are piggybacked on pings and acks, a limited number of times (**R20**).

### Concepts

- **Infection-style dissemination** (paper, section 4.1). Each member repeats a piece of news a few times to whoever it happens to be talking to. About `log n` repetitions each are enough for it to reach everyone with high probability.
- **A bounded message.** However much happens, a ping stays small; what does not fit waits.

### Steps

1. Add a queue to the membership: the pending update for each member, and how often it has been sent.
2. Put an entry in whenever a record is created or changed, replacing the old one.
3. Write the function that hands out the updates for one outgoing message: at most 8, least sent first, counting each as sent, removing those that reached the limit.
4. Use it for every `PING`, `ACK` and `PING-REQ`. Not for `WELCOME` or `STATUS`.

### Check

With `--retransmit-mult 1` and two members, the news of a newcomer goes out twice: the first two acks to it carry an update and the third has a count of 0. Each `nc` run has a new port, and so is a new member, which makes this awkward to see by hand. The harness holds one socket open and checks it:

```bash
cargo run -p draugr-harness -- 64 --bin /path/to/murmur/target/debug/murmur --stage gossip
```

### Hints

<details>
<summary>Hint 1</summary>

The logarithm is of `n + 1`, rounded **up**. The integer methods on `usize`, such as [`next_power_of_two`](https://doc.rust-lang.org/std/primitive.usize.html#method.next_power_of_two) and [`ilog2`](https://doc.rust-lang.org/std/primitive.usize.html#method.ilog2), can do this without floating point. Test 1, 2, 3, 4 and 7.
</details>

<details>
<summary>Hint 2</summary>

At most `--max-members` entries can be queued. Sorting them for each message is cheap.
</details>

### Pitfalls

- Letting the queue keep two updates about one member: the receiver copes, but you waste the space.
- Computing the limit when the entry is queued. `n` changes.

### Go further

The paper keeps separate buffers for news of the living and of the failed. When would one queue starve one of them?

## Stage 8: Ping a member every period (`probe`)

### Goal

Each period one member is pinged, round-robin, and its acknowledgement is recorded (**R13**).

### Concepts

- **Constant load** (section 3.1). One ping per member per period, however large the cluster, so on average each member also receives one.
- **Why not choose at random** (section 4.3). Independent random choice leaves a chance of not probing someone for a very long time. A shuffled round gives a hard bound.

### Steps

1. Keep the probe order in the membership. Insert newcomers at random positions, take departed members out, and shuffle at the end of each round.
2. On each tick take the next target, send a `PING` with a fresh `seq`, and remember the probe: `seq`, target, whether it was answered.
3. On an `ACK` that matches both `seq` and target, mark it answered.
4. Unit test the order: in any `n` consecutive picks from a fresh round, each of `n` members appears once.

### Check

Run two agents with `RUST_LOG=debug`, and log each ping and ack at that level.

```bash
RUST_LOG=debug murmur agent
```

```bash
RUST_LOG=debug murmur agent --bind 127.0.0.1:7947 --join 127.0.0.1:7946
```

### Hints

<details>
<summary>Hint 1</summary>

[`SliceRandom::shuffle`](https://docs.rs/rand/latest/rand/seq/trait.SliceRandom.html) and [`RngExt::random_range`](https://docs.rs/rand/latest/rand/trait.RngExt.html).
</details>

<details>
<summary>Hint 2</summary>

A list and a position. Think about what an insertion or removal **before** the position does to it.
</details>

### Pitfalls

- Matching on `seq` alone.
- Building the order from a `HashMap` iteration and calling it random.

### Go further

Record each round-trip time and log the average. What would you need to set `--timeout-ms` from it?

## Stage 9: Suspicion and failure (`suspect`)

### Goal

A silent member becomes `suspect`, and later `failed` (**R14**, **R15**).

### Concepts

- **Suspicion** (section 4.2). One lost datagram should not throw a healthy member out. Suspicion buys time to hear from it.
- **The timeout grows with the cluster**, because the news of the suspicion, and the reply to it, take longer to travel.

### Steps

1. At each tick, **before** choosing the new target, judge the previous probe.
2. When a record becomes suspect, store a deadline in it. A higher incarnation that is also suspect starts over.
3. Add a timer for the earliest deadline to your `select!`, and apply `failed` to every record whose deadline has passed. This goes through your merge function like any other update.
4. Keep suspects in the probe order.

### Check

Start two agents, then kill the second with `kill -9`. The first prints:

```console
join 127.0.0.1:7947
suspect 127.0.0.1:7947
failed 127.0.0.1:7947
```

How long is there between the last two lines with default settings? Work it out from the [formula](SPEC.md#suspicion) before you watch.

### Hints

<details>
<summary>Hint 1</summary>

With no suspect there is no deadline. `select!` branches take an [`if` precondition](https://docs.rs/tokio/latest/tokio/macro.select.html).
</details>

<details>
<summary>Hint 2</summary>

Pass the current [`Instant`](https://docs.rs/tokio/latest/tokio/time/struct.Instant.html) into the membership functions. Tests can then add durations to it instead of sleeping.
</details>

### Pitfalls

- A timer that outlives its suspicion: the member recovered, and you fail it anyway. Keeping the deadline **in the record** makes that impossible.

### Go further

The [Lifeguard paper](https://arxiv.org/abs/1707.00788) lets a member that is itself slow lengthen its timeouts. Why does that help others?

## Stage 10: Answer rumours about yourself (`refute`)

### Goal

A falsely accused member clears its name, and you make sure the accused hears of the charge (**R19**, **R21**).

### Concepts

- **Incarnation numbers.** Only you can raise yours. An `alive` with a higher number therefore proves you were running **after** the suspicion was formed.
- **Why the sender's header is not enough.** It arrives with the same incarnation as the accusation, and loses the tie.

### Steps

1. In the merge function, handle updates about your own address: see [Refuting](SPEC.md#refuting).
2. Make sure the reply you are about to send carries the new incarnation, in the header and in the queue.
3. When handing out updates for a destination you hold as anything but alive, put its record first.

### Check

Tell an agent that it is suspected (`02`, then its own address):

```console
$ printf '\x53\x57\x01\x01\x00\x00\x00\x07\x00\x00\x00\x00\x01\x02\x7f\x00\x00\x01\x1f\x0a\x00\x00\x00\x00' | nc -u -w 1 127.0.0.1 7946 | xxd
00000000: 5357 0102 0000 0007 0000 0001 7f00 0001  SW..............
00000010: 1f0a 0201 7f00 0001 1f0a 0000 0001 017f  ................
00000020: 0000 01ed c000 0000 00                   .........
```

The header now says incarnation 1, and the first update is `alive` at 1. Now kill an agent, wait for `failed`, and start it again: the others print `join`.

### Hints

<details>
<summary>Hint 1</summary>

[`saturating_add`](https://doc.rust-lang.org/std/primitive.u32.html#method.saturating_add). Someone will send you 4294967295.
</details>

### Pitfalls

- Refuting a rumour older than your current incarnation, so that one stale datagram makes the number climb.
- Sending the accused's record twice in one message.

### Go further

Suspend an agent with `kill -STOP`, and resume it with `kill -CONT` before the others give up on it. Follow the debug logs.

## Stage 11: Ask others to try (`indirect`)

### Goal

Before suspecting a member, others are asked to reach it (**R16**, **R17**).

### Concepts

- **Is it dead, or is the path broken?** (section 3.1). A second route tells the difference. The relay also carries the answer back, so the broken path is avoided in both directions.

### Steps

1. Add a second timer for the current probe, `--timeout-ms` after it started.
2. If it fires with no answer, choose up to `--indirect` alive members other than the target and send each a `PING-REQ` with the probe's `seq`.
3. As a relay: ping the target under a `seq` of your own, and remember who asked, their `seq`, the target and when to forget. Bound that table.
4. On an `ACK` that matches a remembered request, pass it on. The same `ACK` handling serves both roles.

### Check

```bash
cargo run -p draugr-harness -- 64 --bin /path/to/murmur/target/debug/murmur --stage indirect
```

### Hints

<details>
<summary>Hint 1</summary>

[`IndexedRandom::sample`](https://docs.rs/rand/latest/rand/seq/trait.IndexedRandom.html) picks several distinct elements of a slice.
</details>

<details>
<summary>Hint 2</summary>

A map keyed by your own `seq` finds the request when the ack comes in. Purge old entries on each tick.
</details>

### Pitfalls

- Awaiting the relayed answer inside your receive handling. There is one loop: record what you are waiting for and go back to it.
- Forwarding the requester's `seq` to the target: two requesters may use the same number.

### Go further

Simulate a broken path: add a debug-only flag that drops datagrams from one address, and watch the cluster shrug it off.

## Stage 12: Say goodbye (`leave`)

### Goal

Ctrl-C tells the others, who report `left` (**R22**).

### Concepts

- **Leaving is not failing.** Saying so saves everyone the probing and the suspicion timer.

### Steps

1. On a signal, send every live member a `PING` whose first update says you have left.
2. Do not refute that rumour when it comes back, and do not wait for acks.
3. Return from the loop, so that the program ends with status 0.

### Check

Press Ctrl-C in one of two agents. The other prints `left`, at once.

### Hints

<details>
<summary>Hint 1</summary>

`break` out of the loop and do the farewells after it.
</details>

### Pitfalls

- Relying on the goodbye: it is one datagram each. If it is lost, failure detection still works.

### Go further

The leaver sends to everyone. How would you leave a cluster of a thousand?

## Stage 13: Bound the table and forget the dead (`limits`)

### Goal

The table cannot grow without limit, and tombstones expire (**R23**).

### Concepts

- **Anyone can send you a datagram**, so everything you keep because of one needs a bound.
- **How long to remember the dead**: longer than stale news can still be travelling.

### Steps

1. Refuse or evict as [Forgetting](SPEC.md#forgetting) says when a new member does not fit. A refused `JOIN` gets no `WELCOME`.
2. Delete records that have been `failed` or `left` for `--forget-ms`, with their queue entries and place in the probe order.
3. Look for every other collection you keep, and name its bound.

### Check

```bash
cargo run -p draugr-harness -- 64 --bin /path/to/murmur/target/debug/murmur --stage limits
```

### Hints

<details>
<summary>Hint 1</summary>

The record needs to know when it entered its current state.
</details>

### Pitfalls

- Restarting the tombstone's age each time the same news arrives again.

### Go further

What goes wrong with `--forget-ms 0` in a cluster of ten? Try it.

## Stage 14: Configuration file and environment (`config`)

### Goal

Every setting can come from a flag, the environment or a TOML file (**R2**, **R24**).

### Concepts

- **Precedence**, as in earlier tutorials. See [Configuration](SPEC.md#configuration).

### Steps

1. Deserialize the file with `serde`, rejecting unknown keys.
2. Merge the sources, then validate the **result**. The timeout rule can be broken by a combination of two sources.

### Check

```console
$ printf 'perod_ms = 500\n' > bad.toml
$ murmur agent --config bad.toml; echo $?
```

It must name the unknown key and print 2.

### Hints

<details>
<summary>Hint 1</summary>

[`#[serde(deny_unknown_fields)]`](https://serde.rs/container-attrs.html#deny_unknown_fields). `clap`'s [`env`](https://docs.rs/clap/latest/clap/_derive/index.html#arg-attributes) feature already puts flags before the environment.
</details>

### Pitfalls

- Giving `clap` default values: you can then no longer tell whether a flag was given.

### Go further

Reload the seed list on SIGHUP.

## Stage 15: A real cluster (`cluster`)

### Goal

Several of your agents, together, do what the README promised.

### Concepts

- **Weakly consistent.** For a few periods the members disagree. What the protocol promises is that they converge.

### Steps

1. Run three agents. Kill one with `kill -9`, watch, restart it, watch, stop it with Ctrl-C, watch.
2. Read your debug log for one failure from the first missed ack to the last member's `failed` line.
3. Finish your unit tests, and write an integration test that runs a few agents on loopback in one process. Make your agent's entry point take a shutdown future, so that a test can stop it without a signal.
4. Run the whole harness.

### Check

```bash
cargo run -p draugr-harness -- 64 --bin /path/to/murmur/target/debug/murmur
```

### Hints

<details>
<summary>Hint 1</summary>

Ask the system for a free port by binding port 0, and use [`timeout`](https://docs.rs/tokio/latest/tokio/time/fn.timeout.html) around anything a test waits for.
</details>

### Pitfalls

- Tests that sleep a fixed time and hope. Poll until the condition holds or a deadline passes.

### Go further

- Add `murmur members --watch`, or a live view with [`ratatui`](https://ratatui.rs) showing states and incarnations.
- Authenticate every datagram with an HMAC under a shared key, and count how many bytes that costs.
- Run twenty agents, drop 10% of datagrams, and measure false failures with and without indirect probes.
- Carry a small piece of data about each member, such as its role. What must happen to the incarnation when it changes?
