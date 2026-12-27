# 48. BGP speaker: guide

Eighteen stages. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R14** refer to it.

Stages 1 to 8 build the session. Stages 9 to 12 learn routes. Stages 13 to 16 give routes away and choose between them. The last two make it something you can operate.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new marcher
```

```bash
cd marcher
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
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | The configuration file |
| [`ctrlc`](https://docs.rs/ctrlc) | Running your code on Ctrl-C and SIGTERM (stage 6) |

Do not add a BGP crate: it is the lesson.

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs        parse arguments, set up logging, call the library, choose the exit code
  lib.rs         declares the modules
  config.rs      the file, its checks, and precedence
  prefix.rs      prefixes and prefix lists
  message.rs     header, OPEN, KEEPALIVE, NOTIFICATION: bytes in, values out, and back
  update.rs      UPDATE and path attributes; no sockets
  net.rs         accepting, connecting, one reader and one writer per connection
  speaker.rs     the state machines and timers
  rib.rs         what was learned, what is best, what was told to whom; no sockets
```

The modules marked "no sockets" are where your unit tests will live. BGP's hard parts are decisions, and decisions are easy to test when they do not read from the network.

## The design, before you write any of it

A speaker holds state that every connection touches: an `UPDATE` from one peer changes what you must send to all the others, and a new connection can close an old one. Threads sharing that state behind locks will hurt. Instead:

```text
 listener ──┐
 connector ─┤
 reader ────┤── events ──> core thread ── messages ──> writer (one per connection) ──> socket
 stdin ─────┤              owns every state machine,
 signal ────┘              route table and timer
```

Only the core decides anything. It waits for the next event **or** the next deadline, whichever comes first: look up [`recv_timeout`](https://doc.rust-lang.org/std/sync/mpsc/struct.Receiver.html#method.recv_timeout). Each event carries the number of the connection it came from, so that a late event from a connection you already closed can be thrown away.

You can reach this shape gradually, but be there by stage 5.

## Stage 1: Listen and send OPEN (`open`)

### Goal

`marcher run --config <file>` listens, and greets a configured peer with its `OPEN` (**R1** to **R3**).

### Concepts

- [Overview](SPEC.md#overview): two peers, one connection, both speak at once.
- [Message format](SPEC.md#message-format): 19 octets of header in front of everything.
- [`OPEN`](SPEC.md#open), [capabilities](SPEC.md#open), and [incoming connections](SPEC.md#incoming-connections).

### Steps

1. Define the CLI with `clap`: subcommands `run` and `check`. Only `--config` matters today.
2. Define serde types for the **whole** [configuration file](SPEC.md#configuration) now, rejecting unknown keys, even though most keys do nothing yet. The harness writes files that use them.
3. Listen, and log `listening on <address>`.
4. Write a function that encodes a message: type and body in, bytes out. Then the `OPEN` body.
5. On accept, decide: no peer at that address, too many unidentified connections from it, or send your `OPEN`.
6. Keep reading each accepted connection (and ignoring what arrives) until it closes, then free its place.

### Check

Put the [sample configuration](SPEC.md#configuration) in `marcher.toml`, with `passive = true`, and run:

```bash
marcher run --config marcher.toml
```

In another terminal:

```bash
sleep 1 | nc 127.0.0.1 1179 | xxd
```

```text
00000000: ffff ffff ffff ffff ffff ffff ffff ffff  ................
00000010: 0025 0104 fde8 005a 0a00 0001 0802 0641  .%.....Z.......A
00000020: 0400 00fd e8                             .....
```

```bash
cargo run -p draugr-harness -- 48 --bin /path/to/marcher --stage open
```

### Hints

<details>
<summary>Hint 1</summary>

[`u16::to_be_bytes`](https://doc.rust-lang.org/std/primitive.u16.html#method.to_be_bytes) and [`Ipv4Addr::octets`](https://doc.rust-lang.org/std/net/struct.Ipv4Addr.html#method.octets) give you the bytes of every field. Build the body first; its length then gives you the header.

</details>

<details>
<summary>Hint 2</summary>

`4200000000 as u16` compiles and is wrong. Which conversion can fail instead, and what does the specification say to send when it does?

</details>

### Pitfalls

- `TcpListener::bind` on port 0 chooses a port. Log the address you got, not the one you asked for.

### Go further

- Give each message type a `Display` form and log every message at `debug` level. You will thank yourself in stage 7.

## Stage 2: Read the message header (`header`)

### Goal

`marcher` cuts the byte stream into messages and refuses bad headers (**R4**, **R6**).

### Concepts

- [Framing](SPEC.md#framing): the length is in the header, and it is not to be trusted.
- [`NOTIFICATION`](SPEC.md#notification), and closing gently.

### Steps

1. Read exactly 19 octets. Judge them in the order of the table, before reading further.
2. Read the body, which you now know is at most 4077 octets.
3. Make an error type that carries a notification's code, subcode and data, so that every check from now on can simply return it.
4. Write one place that sends a `NOTIFICATION` and closes.

### Check

A header that claims 4097 octets:

```bash
(printf '\377\377\377\377\377\377\377\377\377\377\377\377\377\377\377\377\020\001\002'; sleep 1) | nc 127.0.0.1 1179 | xxd
```

After your 37-octet `OPEN`:

```text
00000020: 0400 00fd e8ff ffff ffff ffff ffff ffff  ................
00000030: ffff ffff ff00 1703 0102 1001            ............
```

```bash
cargo run -p draugr-harness -- 48 --bin /path/to/marcher --stage header
```

### Hints

<details>
<summary>Hint 1</summary>

[`Read::read_exact`](https://doc.rust-lang.org/std/io/trait.Read.html#method.read_exact) already copes with split delivery. It reports a connection closed part way as `UnexpectedEof`.

</details>

<details>
<summary>Hint 2</summary>

To close gently, look at [`TcpStream::shutdown`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.shutdown) with `Shutdown::Write`, then read with a timeout until end of stream.

</details>

### Pitfalls

- Waiting for the whole body before judging the length means a bad length can keep you waiting for ever.

### Go further

- Feed your decoder random bytes in a unit test. It may return errors; it must never panic.

## Stage 3: Check the peer's OPEN (`open-check`)

### Goal

A good `OPEN` is answered with `KEEPALIVE`; a bad one with the right `NOTIFICATION` (**R5**).

### Concepts

- The checking table in [`OPEN`](SPEC.md#open). Order matters.
- Nested type, length, value lists: a parameter holds capabilities, and each length must be believed only as far as its container goes.

### Steps

1. Decode the fixed fields, then walk the parameters, then the capabilities inside them.
2. Return the peer's AS (from the capability), identifier and hold time, or a notification error.
3. Identify the peer by source address and AS.
4. On success, send `KEEPALIVE` and remember the session's hold time.

Write the decoder as a pure function and give it a unit test per table row.

### Check

```bash
cargo run -p draugr-harness -- 48 --bin /path/to/marcher --stage open-check
```

### Hints

<details>
<summary>Hint 1</summary>

[`split_at_checked`](https://doc.rust-lang.org/std/primitive.slice.html#method.split_at_checked) takes a piece off the front of a slice and tells you, without panicking, when there is not enough.

</details>

### Pitfalls

- Indexing a slice with a length from the network is a panic waiting for a hostile peer.
- A version 3 `OPEN` has a different layout for all you know. Check the version first.

### Go further

- Log the codes of the capabilities a peer offers that you ignore.

## Stage 4: Reach Established and end a session (`established`)

### Goal

The `KEEPALIVE` establishes the session; wrong messages and endings are handled (**R7** to **R9**).

### Concepts

- [States](SPEC.md#states): the table says what every message means in every state.
- [End-of-RIB](SPEC.md#update).

### Steps

1. Give each connection a state, as an `enum`. Let the data that only exists in some states live inside those variants.
2. Handle a message by matching on state and message together. The compiler will then tell you which pair you forgot.
3. On Established, print `peer <name> up` and send the End-of-RIB marker.
4. On any ending, print `down` if it was up, and forget the connection so the peer can return.

This is a good moment to move to the [one-owner design](#the-design-before-you-write-any-of-it): readers send decoded messages as events; the core replies through the connection's writer.

### Check

```bash
cargo run -p draugr-harness -- 48 --bin /path/to/marcher --stage established
```

Now let two copies of your program talk. Make `a.toml`:

```toml
[speaker]
asn = 65000
router_id = "10.0.0.1"

[[peer]]
name = "beta"
asn = 65001
address = "127.0.0.1"
port = 1180
passive = true
```

and `b.toml`:

```toml
[speaker]
asn = 65001
router_id = "10.0.0.2"
port = 1180

[[peer]]
name = "alpha"
asn = 65000
address = "127.0.0.1"
port = 1179
passive = true
```

For now neither dials the other, so they cannot meet. Stage 7 fixes that; keep the files.

### Hints

<details>
<summary>Hint 1</summary>

A `match (state, message)` with a last arm for "unexpected" turns the table into the state machine error codes in a few lines. Which subcode depends only on the state.

</details>

### Pitfalls

- Stdout is line-buffered, but check it: a test that reads your output through a pipe must see each line at once. `println!` also panics if the reader has gone; [`writeln!`](https://doc.rust-lang.org/std/macro.writeln.html) returns an error.

### Go further

- Draw your state machine from the code and compare it with the one in the specification.

## Stage 5: Keepalives, hold timer and open timeout (`timers`)

### Goal

Quiet sessions stay alive, dead ones are torn down (**R10**).

### Concepts

- [Timing](SPEC.md#timing).
- A timer in a single-threaded core is only an [`Instant`](https://doc.rust-lang.org/std/time/struct.Instant.html) to compare with. No thread needs to sleep on it.

### Steps

1. Keep a deadline per timer in the connection's state.
2. Before waiting for an event, find the earliest deadline. Wait that long at most.
3. After every wake-up, act on each deadline that has passed.
4. Negotiate the hold time, and derive the keepalive interval. Handle zero.
5. Add the open timeout.

### Check

```bash
cargo run -p draugr-harness -- 48 --bin /path/to/marcher --stage timers
```

To watch keepalives yourself, set `hold_time = 3` and complete a handshake by hand, or wait for stage 7.

### Hints

<details>
<summary>Hint 1</summary>

`Option<Instant>` says "no timer" without a magic value. [`Iterator::min`](https://doc.rust-lang.org/std/iter/trait.Iterator.html#method.min) over the set ones gives the next wake-up.

</details>

### Pitfalls

- Restarting the hold timer on every *byte* lets a peer that dribbles one octet a second live for ever.
- A core that only checks timers when its wait times out starves them when events never stop.

### Go further

- Add the jitter of RFC 4271 section 10 without adding a dependency: what cheap, unpredictable number does `std` already offer?

## Stage 6: Shut down cleanly (`shutdown`)

### Goal

Ctrl-C tells every peer why you are leaving, and theirs is logged (**R11**).

### Concepts

- [`Cease`](SPEC.md#notification) and the shutdown communication.

### Steps

1. Make the signal one more event. The core does the rest.
2. Send `Cease` to every connection that has had your `OPEN`, wait for the writers to finish, and return from the library so that `main` exits 0.
3. Add `shutdown_message`.
4. When a `NOTIFICATION` arrives with a communication, decode and log it safely.

### Check

With a handshake open (for instance `nc` from stage 1, with `sleep 30`), press Ctrl-C in the speaker's terminal. `xxd` shows a `NOTIFICATION` ending in `0015 0306 02`.

```bash
cargo run -p draugr-harness -- 48 --bin /path/to/marcher --stage shutdown
```

### Hints

<details>
<summary>Hint 1</summary>

[`ctrlc::set_handler`](https://docs.rs/ctrlc/latest/ctrlc/fn.set_handler.html) takes a closure; give it a clone of your event sender.

</details>

<details>
<summary>Hint 2</summary>

A program that ends while a writer thread still holds the message never sends it. Writers that stop when their channel closes can be `join`ed.

</details>

### Pitfalls

- Peer text written straight to your terminal can contain escape sequences. Look at [`str::escape_default`](https://doc.rust-lang.org/std/primitive.str.html#method.escape_default), and at [`std::str::from_utf8`](https://doc.rust-lang.org/std/str/fn.from_utf8.html).

### Go further

- Treat SIGHUP as "reload the configuration" and end only the sessions that changed.

## Stage 7: Connect to peers (`connect`)

### Goal

`marcher` dials peers that are not passive, and tries again (**R12**).

### Concepts

- [States](SPEC.md#states): `connect`, `active`, `idle`.
- Connecting blocks, so it cannot happen on the core.

### Steps

1. For each peer that is not passive, start an attempt on a short-lived thread, with a time limit. Its result is an event.
2. On success, treat the connection like an accepted one, except that you already know the peer. Check that its `OPEN` agrees.
3. On failure, or when a session ends, set a retry deadline.
4. Do not dial a peer that already has a connection.

### Check

Remove `passive = true` from `b.toml` (stage 4), then run each in its own terminal:

```bash
marcher run --config a.toml
```

```bash
marcher run --config b.toml
```

```text
peer beta up
```

```bash
cargo run -p draugr-harness -- 48 --bin /path/to/marcher --stage connect
```

### Hints

<details>
<summary>Hint 1</summary>

[`TcpStream::connect_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.connect_timeout) takes one `SocketAddr`, which your configuration already gives you.

</details>

### Pitfalls

- Retrying at once after a failure spins a CPU and floods the peer's log.

### Go further

- Make the retry wait grow after repeated failures, with a ceiling.

## Stage 8: Resolve connection collisions (`collision`)

### Goal

Two peers that dial each other end up with exactly one session (**R13**).

### Concepts

- [Connection collision](SPEC.md#connection-collision). Read it twice: the rule is about **who opened** the connection, not about which `OPEN` came first.

### Steps

1. Record for each connection whether you opened it.
2. Let a peer have up to two connections until an `OPEN` decides between them.
3. When a good `OPEN` arrives, look at the peer's other connection before you answer, and apply the rule.
4. Write the rule as a small pure function and test all its cases, including equal identifiers.

### Check

Remove `passive` from both files so that both dial. Start them many times, together and apart. You should end with one session, `up` on each side. Once in a while a side prints `up`, `down` and then, five seconds later, `up` again: that is the race described at the end of [Connection collision](SPEC.md#connection-collision). Can you explain it from your debug log?

```bash
cargo run -p draugr-harness -- 48 --bin /path/to/marcher --stage collision
```

### Hints

<details>
<summary>Hint 1</summary>

There are two inputs that matter: did I open the *new* connection, and is my identifier the higher one? Write out the four cases.

</details>

### Pitfalls

- Closing the loser must not print `down` or start a retry while the winner lives.
- Events from the closed connection may still be in your queue.

### Go further

- Add `CollisionDetectEstablishedState` (RFC 4271 section 8.1.1) as a per-peer option.

## Stage 9: Learn and forget routes (`update`)

### Goal

Good `UPDATE` messages change the routes, and you print what changed (**R14**).

### Concepts

- [`UPDATE`](SPEC.md#update): three parts, two of them with lengths.
- [Routes](SPEC.md#routes): the Adj-RIB-In, one per peer.

### Steps

1. Define a prefix type that cannot hold stray bits, with `Display`, parsing from text, and decoding from the wire. Give it an ordering: address, then length.
2. Decode the attributes into a structure with one field for each attribute you understand.
3. Store per peer: prefix to attributes.
4. Keep a second map of the best route per prefix (only one source for now). After an `UPDATE` or a lost session, recompute **the prefixes that changed** and print only real differences.
5. For eBGP peers, honour `import`. Full filtering is stage 12; an absent list must already mean nothing.

### Check

Fix `import = ["0.0.0.0/0"]` in one of your files. You cannot see routes yet, since neither side has any to send until stage 13.

```bash
cargo run -p draugr-harness -- 48 --bin /path/to/marcher --stage update
```

### Hints

<details>
<summary>Hint 1</summary>

[`BTreeMap`](https://doc.rust-lang.org/std/collections/struct.BTreeMap.html) and [`BTreeSet`](https://doc.rust-lang.org/std/collections/struct.BTreeSet.html) keep prefixes in the order the specification prints them.

</details>

<details>
<summary>Hint 2</summary>

A prefix is a `u32` and a length. Building the mask for length 0 by shifting is an overflow: look at [`checked_shl`](https://doc.rust-lang.org/std/primitive.u32.html#method.checked_shl).

</details>

### Pitfalls

- Many prefixes share one set of attributes. Cloning them for each is fine to start; [`Arc`](https://doc.rust-lang.org/std/sync/struct.Arc.html) is cheap when you need it.

### Go further

- Print a count of prefixes per peer with `show peers` output at `debug` level.

## Stage 10: Reset on an unreadable UPDATE (`errors`)

### Goal

Messages whose structure cannot be trusted end the session with the right code (**R15**).

### Concepts

- [Errors in an `UPDATE`](SPEC.md#errors-in-an-update): the "reset" rows.

### Steps

1. Make your decoder return the notification error type from stage 2.
2. Check both length fields against the message before using them.
3. Treat an unknown attribute with the Optional bit clear as fatal, returning its bytes.

### Check

```bash
cargo run -p draugr-harness -- 48 --bin /path/to/marcher --stage errors
```

### Hints

<details>
<summary>Hint 1</summary>

To return "the whole attribute", remember where it started while you walk the list.

</details>

### Pitfalls

- A panic in the core takes every session with it. There must be no unchecked index in your decoder.

### Go further

- Write a test that flips every octet of a good `UPDATE` in turn and decodes the result.

## Stage 11: Withdraw or discard instead of resetting (`revised`)

### Goal

One broken attribute costs a route, not a session (**R16**).

### Concepts

- [Errors in an `UPDATE`](SPEC.md#errors-in-an-update): treat-as-withdraw and attribute discard, and why RFC 7606 was written.

### Steps

1. Change the decoder's result: it now has three outcomes. Model them so that a caller cannot use the attributes of a message that must be treated as a withdrawal.
2. Walk the whole attribute list even after finding an error; a stronger one may follow.
3. Apply each row of the table. Which checks need to know whether the peer is internal?
4. Apply the no-NLRI exception last.
5. Log every error with the peer's name.

### Check

```bash
cargo run -p draugr-harness -- 48 --bin /path/to/marcher --stage revised
```

### Hints

<details>
<summary>Hint 1</summary>

An `enum` of actions that derives `Ord`, listed from mildest to strongest, lets "the strongest wins" be a call to `max`.

</details>

### Pitfalls

- "Treat as withdraw" is not "ignore the message". Ignoring it would leave the old route in place.

### Go further

- Keep a counter per peer of each kind of error.

## Stage 12: Refuse unusable routes (`policy`)

### Goal

Policy, loops, impossible next hops and the prefix limit (**R17**).

### Concepts

- [Routes](SPEC.md#routes): stored is not the same as usable.
- RFC 8212: why the safe default is to accept nothing.

### Steps

1. Write "does this list permit this prefix" and test its edges: equal, inside, outside, shorter than the entry, `/0` and `/32`.
2. Decide usability where you choose routes, not where you store them.
3. Check the limit after applying each `UPDATE`.

### Check

```bash
cargo run -p draugr-harness -- 48 --bin /path/to/marcher --stage policy
```

### Hints

<details>
<summary>Hint 1</summary>

[`Ipv4Addr`](https://doc.rust-lang.org/std/net/struct.Ipv4Addr.html) knows whether it is multicast or unspecified. "Your own address" is [`local_addr`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.local_addr) of that connection.

</details>

### Pitfalls

- A looped or filtered announcement **replaces** the peer's earlier, good route. Dropping it on the floor keeps a route the peer no longer has.

### Go further

- Extend prefix lists with a maximum length, so that `10.0.0.0/8` can mean "up to /24".

## Stage 13: Announce your own prefixes (`originate`)

### Goal

Configured networks are sent to the peers allowed to hear them (**R18**).

### Concepts

- [Advertising routes](SPEC.md#advertising-routes): the Adj-RIB-Out.
- The order in the attribute table is the order on the wire.

### Steps

1. Put your own networks into the best-route choice as routes that always win. Print them at start-up.
2. Write the encoder for `UPDATE`: attributes to bytes. Round-trip it through your decoder in a unit test.
3. Per peer, remember the attribute bytes sent for each prefix.
4. Write one "bring this peer up to date for these prefixes" operation that compares *should* with *sent*. Use it for new sessions (all prefixes) and for changes.
5. Keep End-of-RIB after the initial batch.

### Check

Add to `a.toml` an `export = ["0.0.0.0/0"]` line for the peer and a network:

```toml
[[network]]
prefix = "198.51.100.0/24"
```

Give `b.toml`'s peer `import = ["0.0.0.0/0"]`. Start both; `b` prints:

```text
peer alpha up
best 198.51.100.0/24 via 127.0.0.1 from alpha path 65000 origin igp med - pref 100
```

```bash
cargo run -p draugr-harness -- 48 --bin /path/to/marcher --stage originate
```

### Hints

<details>
<summary>Hint 1</summary>

Storing the encoded attributes, not a structure, makes "did it change?" a comparison of two `Vec<u8>`.

</details>

### Pitfalls

- Forgetting to clear the Adj-RIB-Out when a session ends means the next one is told nothing.

### Go further

- Pack several prefixes with identical attributes into one `UPDATE`, within 4096 octets. The harness expects one per message, so put it behind an option.

## Stage 14: Pass routes on to other peers (`propagate`)

### Goal

Learned routes reach your other peers, correctly changed, and leave them when lost (**R19**).

### Concepts

- The attribute table in [Advertising routes](SPEC.md#advertising-routes): changed, kept or dropped.
- Unknown transitive attributes: how BGP grows without upgrading every router at once.

### Steps

1. Keep unknown optional transitive attributes, bytes and all, when you decode.
2. Prepend your AS and set the next hop when the peer is external.
3. Never send a route back to where it came from.
4. Make sure changes and lost sessions go through your "bring up to date" operation for every established peer.

### Check

```bash
cargo run -p draugr-harness -- 48 --bin /path/to/marcher --stage propagate
```

### Hints

<details>
<summary>Hint 1</summary>

When the path already begins with a sequence, what must change besides adding four octets?

</details>

### Pitfalls

- A peer that is slow to read must not stall the core: the core hands a message to a writer and moves on. Use a bounded [`sync_channel`](https://doc.rust-lang.org/std/sync/mpsc/fn.sync_channel.html) and [`try_send`](https://doc.rust-lang.org/std/sync/mpsc/struct.SyncSender.html#method.try_send), and give the socket a write timeout.

### Go further

- Add a per-peer option to prepend your AS more than once on export, and watch what it does to another speaker's choice after stage 16.

## Stage 15: Sessions inside your own AS (`ibgp`)

### Goal

Peers with your AS number are treated as internal (**R21**).

### Concepts

- [iBGP and eBGP](SPEC.md#scope), and the two columns of the [attribute table](SPEC.md#advertising-routes).
- Why an iBGP speaker does not repeat iBGP routes: the path does not grow inside an AS, so nothing would stop a loop.

### Steps

1. Derive "internal" from the AS numbers, once.
2. Change the default policy, the preference, the attributes sent and the split horizon rule.
3. Revisit the `UPDATE` checks that differ for internal peers, and the identifier check.

### Check

```bash
cargo run -p draugr-harness -- 48 --bin /path/to/marcher --stage ibgp
```

### Hints

<details>
<summary>Hint 1</summary>

List every place the word "external" or "internal" appears in the specification, and tick each off.

</details>

### Pitfalls

- `LOCAL_PREF` sent to an external peer makes it discard the attribute and log an error every time.

### Go further

- Read RFC 4456. What would turn your speaker into a route reflector, and which two attributes would stop its loops?

## Stage 16: Choose the best route (`bestpath`)

### Goal

Several routes to one prefix are decided by the listed rules, whatever their order of arrival (**R20**).

### Concepts

- [Choosing the best route](SPEC.md#choosing-the-best-route).
- MED is only comparable within a neighbouring AS, so "better than" is **not transitive** across all candidates.

### Steps

1. Gather the candidates for a prefix from every peer.
2. Apply the steps as successive filters over the whole set.
3. Test each step alone, then feed the same candidates in every order and require the same winner.

### Check

```bash
cargo run -p draugr-harness -- 48 --bin /path/to/marcher --stage bestpath
```

### Hints

<details>
<summary>Hint 1</summary>

[`Vec::retain`](https://doc.rust-lang.org/std/vec/struct.Vec.html#method.retain) expresses "remove every route that ...".

</details>

<details>
<summary>Hint 2</summary>

Find three routes, two from one neighbouring AS, where comparing them two at a time gives a winner that depends on which pair you start with. That is why `max_by` with a single comparison function is not enough here.

</details>

### Pitfalls

- Iterating a [`HashMap`](https://doc.rust-lang.org/std/collections/struct.HashMap.html) gives a different order each run, and turns an ordering bug into a test that fails one time in five.

### Go further

- Log at `debug` which step decided each prefix. It is the first question anyone asks a router.

## Stage 17: Control it from the keyboard (`control`)

### Goal

Show state and change what you originate while running (**R22**).

### Concepts

- [Standard input](SPEC.md#standard-input). The console is one more source of events.

### Steps

1. Read lines on their own thread, with a bound on their length, and parse each into a command type.
2. Send commands to the core as events.
3. `announce` and `withdraw` change your networks, then use the same recompute-and-advertise path as everything else.
4. At end of input, let the thread finish; nothing else should notice.

### Check

With both speakers running, type into `a`:

```text
show peers
announce 10.20.0.0/16
```

```text
peer beta established
end
best 10.20.0.0/16 via self from local path - origin igp med - pref 100
```

```bash
cargo run -p draugr-harness -- 48 --bin /path/to/marcher --stage control
```

### Hints

<details>
<summary>Hint 1</summary>

[`BufRead::read_line`](https://doc.rust-lang.org/std/io/trait.BufRead.html#method.read_line) will buffer an endless line. [`Read::take`](https://doc.rust-lang.org/std/io/trait.Read.html#method.take) in front of it sets a limit; then skip the rest of an overlong line.

</details>

### Pitfalls

- A closed standard input returns 0 for ever. A loop that does not notice spins.

### Go further

- Add `show route <prefix>` listing every candidate and marking the best.

## Stage 18: Configuration and its errors (`config`)

### Goal

Flags, environment and file in the right order, with clear errors and exit codes (**R23**).

### Concepts

- [Configuration](SPEC.md#configuration) and [exit codes](SPEC.md#errors-and-exit-codes).

### Steps

1. Make every speaker setting optional in both the CLI and the file type, then merge them in one function that also applies defaults and checks ranges.
2. Check what serde cannot: duplicates, prefix bits, reserved AS numbers, the peer count.
3. Finish `check`.
4. Map errors to exit status 1 or 2 in `main`, each message naming the file, key or address.

### Check

```bash
marcher check --config marcher.toml
```

```text
configuration ok: 1 peer, 1 network
```

Then run every stage:

```bash
cargo run -p draugr-harness -- 48 --bin /path/to/marcher
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

### Hints

<details>
<summary>Hint 1</summary>

With `env` set on a clap argument, a value from the variable and one from the flag arrive in the same `Option`. You then only merge "given" with "file" with "default".

</details>

<details>
<summary>Hint 2</summary>

Use [`TryFrom`](https://doc.rust-lang.org/std/convert/trait.TryFrom.html) from the raw file types to validated ones. After that, the rest of the program cannot be handed an invalid setting.

</details>

### Pitfalls

- A check only done by clap does not protect a value that came from the file.

### Go further

- Add [integration tests](https://doc.rust-lang.org/book/ch11-03-test-organization.html) that run two speakers in one process on port 0 and wait for routes to cross.

## Meet a real router

This section is optional and, unlike the rest of the guide, has not been tried against a real BIRD. Expect to adjust it, and check the [BIRD documentation](https://bird.network.cz/doc/bird.html) if it refuses a line.

`marcher` should hold a session with BIRD. This needs two addresses, so that next hops are not your own: run BIRD in a container or virtual machine, and `marcher` with `--host 0.0.0.0` **only** on an isolated network you control. A minimal `bird.conf`, where `192.0.2.10` stands for the machine running `marcher`:

```text
router id 10.0.0.2;
protocol device {}
protocol static {
  ipv4;
  route 203.0.113.0/24 blackhole;
}
protocol bgp marcher {
  local as 65001;
  neighbor 192.0.2.10 port 1179 as 65000;
  multihop;
  ipv4 { import all; export all; };
}
```

Then compare `birdc show protocols all marcher` with `show peers` and `show routes`.

## What you have built

A speaker that keeps its sessions honest, holds its own view of the world, and changes it one `UPDATE` at a time. What separates it from a production router is scale and policy: the ideas are the same.
