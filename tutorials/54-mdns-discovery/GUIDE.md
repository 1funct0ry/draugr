# 54. mDNS service discovery: guide

Fourteen stages. Stages 1 to 5 build the browser, stage 6 the resolver, stages 7 to 13 the publisher, and stage 14 finishes. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R18** refer to it.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new lantern
```

```bash
cd lantern
```

Add these dependencies to `Cargo.toml`:

```toml
[dependencies]
anyhow = "1.0.105"
clap = { version = "4.6.10", features = ["derive", "env"] }
rand = "0.10.5"
serde = { version = "1.0.230", features = ["derive"] }
socket2 = { version = "0.6.7", features = ["all"] }
thiserror = "2.0.24"
tokio = { version = "1.55.0", features = ["rt", "macros", "net", "time", "signal"] }
toml = "1.2.3"
tracing = "0.1.45"
tracing-subscriber = { version = "0.3.24", features = ["env-filter"] }
```

| Crate | Why |
|---|---|
| [`tokio`](https://docs.rs/tokio) | Waiting for a datagram, a timer and Ctrl-C at once. One thread is enough |
| [`socket2`](https://docs.rs/socket2) | The socket options `std` and tokio lack: port reuse and multicast interface |
| [`rand`](https://docs.rs/rand) | The protocol's random delays |
| [`clap`](https://docs.rs/clap) | The command line, and environment variables |
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | The configuration file (stage 14) |
| [`thiserror`](https://docs.rs/thiserror), [`anyhow`](https://docs.rs/anyhow) | Error types in the library, context in the binary |
| [`tracing`](https://docs.rs/tracing) | Diagnostics on stderr |

Do not add a DNS or mDNS crate: that is the lesson.

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs      command line, logging, runtime, exit codes
  lib.rs       declares the modules
  dns.rs       names and messages: bytes to values and back; no I/O
  link.rs      the socket: opening it, sending, receiving, what to ignore
  browse.rs    the browse cache and its deadlines
  resolve.rs   collecting what one instance needs
  publish.rs   the publisher's state machine; no I/O
  config.rs    the configuration file and precedence
```

The idea that keeps this tutorial manageable is that **protocol logic does not touch sockets or clocks**. A publisher or a cache is a value that you feed "this message arrived at this time" or "it is now this time", and that tells you what to send, what to print, and when to wake it next. The async code is then one small loop, and everything interesting can be unit tested without waiting.

To run the harness, stay in the Draugr repository and point it at your binary:

```bash
cargo run -p draugr-harness -- 54 --bin /path/to/lantern/target/debug/lantern --stage query
```

`--stage` runs every stage up to and including the one named, so earlier work stays checked. Run `cargo build` in your project first. The harness plays the other hosts, on the loopback interface, on random ports.

Run these in your project as you go:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

## Stage 1: Ask for a service type (`query`)

### Goal

`lantern browse _http._tcp` sends one PTR query to the group (**R1** to **R3**, **R26**).

### Concepts

- **mDNS is DNS on a group.** The same message you built in tutorial 31, sent to 224.0.0.251. Read [Overview](SPEC.md#overview).
- **The port is part of your identity.** A full implementation sends *from* port 5353, not from a port the system picks. So you bind it, and because others on your machine also do, you ask to share it before binding.
- **Stay home.** You choose the interface for both joining and sending.

### Steps

1. Define the [command line](SPEC.md#command-line) with `clap`: all three subcommands and the common options. The two you have not built may say "not yet". Validate `TYPE` with a function of your own; make it return the type as a name, so that nothing unchecked can reach the wire.
2. In `dns.rs`, define a name and a question, and write a message with one question. Keep a name as a list of labels, each a `Vec<u8>`. A dotted string cannot hold `Ann's files v1.2`.
3. In `link.rs`, open the [socket](SPEC.md#overview) with `socket2`, make it non-blocking, and hand it to tokio.
4. In `main.rs`, build a current-thread runtime, send the query after its random delay, and wait for Ctrl-C.

### Check

Run the harness with `--stage query`.

### Hints

<details>
<summary>Hint 1</summary>

The order matters: [`set_reuse_address`](https://docs.rs/socket2/latest/socket2/struct.Socket.html#method.set_reuse_address) and `set_reuse_port` before `bind`. Then `join_multicast_v4`, `set_multicast_if_v4`, the two TTL setters, `set_nonblocking`.
</details>

<details>
<summary>Hint 2</summary>

[`tokio::net::UdpSocket::from_std`](https://docs.rs/tokio/latest/tokio/net/struct.UdpSocket.html#method.from_std) takes a `std` socket, which a `socket2::Socket` converts into. It must be called inside the runtime.
</details>

<details>
<summary>Hint 3</summary>

[`#[tokio::main(flavor = "current_thread")]`](https://docs.rs/tokio/latest/tokio/attr.main.html). `clap`'s [`global = true`](https://docs.rs/clap/latest/clap/struct.Arg.html#method.global) lets `--port` follow the subcommand.
</details>

### Pitfalls

- A tokio socket that is still in blocking mode stalls the whole runtime.
- Without `set_multicast_if_v4` your query leaves through your real network, and the harness never sees it.

### Go further

Run `sudo tcpdump -i lo0 -v udp port 5353` (`lo` on Linux) while you browse on the default port. Find your TTL of 255.

## Stage 2: Read the answers (`browse`)

### Goal

`browse` prints `+ name` for each instance (**R4**, **R14**).

### Concepts

- **Answers go to everyone.** You will see responses you never asked for, and records of types you do not care about. Take what is yours.
- **Compression again.** Read [Names and compression](SPEC.md#names-and-compression).
- **Names are data from strangers.** An instance name may contain an escape sequence that redraws your terminal.

### Steps

1. Parse a whole message: header, questions and the three record sections. Give each record type you know a variant, and one for "other".
2. Receive in a loop, and take [PTR records](SPEC.md#the-browse-cache) for your service name from answers and additionals.
3. Remember what you have printed. Compare names ignoring ASCII case.
4. Write an escaping function for [output](SPEC.md#output), and print each line at once.

A shape to aim at:

```rust,ignore
/// A DNS name as its labels, root not included.
#[derive(Debug, Clone)]
pub struct Name(Vec<Box<[u8]>>);

impl Name {
    /// Reads a name starting at `*at` in `message`, following pointers,
    /// and leaves `*at` after it.
    pub fn parse(message: &[u8], at: &mut usize) -> Result<Name, Malformed> {
        todo!()
    }
}
```

### Check

On macOS you can let the system publish something for you. In one terminal:

```bash
dns-sd -i lo0 -R Kettle _http._tcp local 80
```

and in another, on the default port:

```console
$ lantern browse _http._tcp
+ Kettle
```

Anywhere else, run the harness with `--stage browse`.

### Hints

<details>
<summary>Hint 1</summary>

[`eq_ignore_ascii_case`](https://doc.rust-lang.org/std/primitive.slice.html#method.eq_ignore_ascii_case) works on byte slices. Implement `PartialEq` for your name with it, once.
</details>

<details>
<summary>Hint 2</summary>

[`utf8_chunks`](https://doc.rust-lang.org/std/primitive.slice.html#method.utf8_chunks) splits bytes into valid text and invalid runs; [`char::is_control`](https://doc.rust-lang.org/std/primitive.char.html#method.is_control) covers both control ranges.
</details>

### Pitfalls

- After following a pointer, reading continues after the **pointer**, not after its target.
- `println!` panics if stdout is closed. `writeln!` to a locked stdout returns an error.

## Stage 3: Believe nothing (`strict`)

### Goal

Bad datagrams change nothing (**R5**).

### Concepts

Read [What is ignored](SPEC.md#what-is-ignored). Anyone on the link can send you anything, and your own queries come back to you.

### Steps

1. Make every read in your parser able to fail. No indexing that can panic.
2. Make pointers go strictly backwards, and bound a name's total length.
3. Reject leftovers and wrong RDLENGTHs.
4. In `link.rs`, check opcode, RCODE, source port and source address.
5. Unit test the parser with truncations of a good message: every prefix must be an error, not a panic.

### Check

Run the harness with `--stage strict`.

### Hints

<details>
<summary>Hint 1</summary>

[`slice::get`](https://doc.rust-lang.org/std/primitive.slice.html#method.get) with a range returns `None` rather than panicking. A small reader type with `take(n)`, `u16()` and `u32()` puts all the checks in one place.
</details>

<details>
<summary>Hint 2</summary>

Remember the lowest offset you have started from. Each pointer must aim below it, and then becomes it.
</details>

### Pitfalls

- A receive buffer that is too small truncates a datagram silently. Make it one byte larger than the limit, so that too long looks too long.
- The counts in a header are promises from a stranger. Do not allocate by them.

## Stage 4: Ask again (`repeat`)

### Goal

The query repeats with growing gaps, and lists what you already know (**R6**, **R7**).

### Concepts

- **Exponential backoff.** New services announce themselves, so an old browser can ask ever more rarely.
- **Known answers.** "Tell me who has this, apart from these." It is how a hundred printers avoid all replying forever. Read [`browse`](SPEC.md#browse).
- **Deadlines, not sleeps.** A `sleep(1s)` that restarts whenever a datagram arrives never fires on a busy network. Keep an [`Instant`](https://docs.rs/tokio/latest/tokio/time/struct.Instant.html) for the next query, and sleep *until* it.

### Steps

1. Give each cache entry its record, when it arrived and when it expires.
2. Loop with [`select!`](https://docs.rs/tokio/latest/tokio/macro.select.html) over: a message, the next deadline, Ctrl-C.
3. Build each query from the cache, following the half-life rule.
4. Writing records with compressed names starts here: the known answer's owner points at the question.

### Check

Run the harness with `--stage repeat`.

### Hints

<details>
<summary>Hint 1</summary>

[`sleep_until`](https://docs.rs/tokio/latest/tokio/time/fn.sleep_until.html). Compute the deadline afresh at the top of the loop.
</details>

<details>
<summary>Hint 2</summary>

For compression, keep in your writer a list of the suffixes written so far and the offset of each.
</details>

### Pitfalls

- `select!` drops the branches that lose. [`recv_from` is cancel safe](https://docs.rs/tokio/latest/tokio/net/struct.UdpSocket.html#cancel-safety-6); if your receive function does more than that, check that dropping it halfway loses nothing.

## Stage 5: Forget what has gone (`expire`)

### Goal

Instances disappear, are refreshed, and types can be listed (**R8** to **R11**).

### Concepts

- **Soft state.** Nothing is deleted on command for sure; everything expires unless renewed.
- **A goodbye is only nearly immediate**, so that another owner of the same record has a second to object. Read [The browse cache](SPEC.md#the-browse-cache).
- **Refreshing early** means a service that is still there never flickers.

### Steps

1. Give each entry its refresh times as well, with the random extra.
2. The next wake-up is now the earliest of: the next query, any expiry, any refresh.
3. Add goodbyes, expiry and the cache limit.
4. Accept `_services._dns-sd._udp`, where the data has two labels before `local.`.

Move the cache into a type that takes the time as an argument, and unit test a goodbye followed by a rescue with made-up instants.

### Check

```console
$ lantern browse _services._dns-sd._udp
+ _http._tcp
```

with the `dns-sd -R` of stage 2 running. Your machine may offer other types of its own, which are listed too. Then run the harness with `--stage expire`.

### Hints

<details>
<summary>Hint 1</summary>

[`Iterator::min`](https://doc.rust-lang.org/std/iter/trait.Iterator.html#method.min) over all deadlines is fast enough for a few hundred entries.
</details>

<details>
<summary>Hint 2</summary>

A goodbye changes only when the entry expires. A later record with a real TTL replaces the whole entry, which is why the rescue needs no special code.
</details>

### Pitfalls

- A refresh time that has passed but is not removed makes a busy loop.

## Stage 6: Turn a name into an address (`resolve`)

### Goal

`lantern resolve` prints where an instance is (**R12** to **R14**).

### Concepts

- **Three records, maybe one message.** A polite responder sends the address along with the SRV; you must not depend on it. Read [`resolve`](SPEC.md#resolve).
- **Ask for what is missing**, not for everything again.

### Steps

1. Parse SRV and TXT data. SRV's target is a name, and may be compressed.
2. Collect into one value: the best SRV, the TXT strings, the addresses of the target.
3. Ask that value what is still missing, and turn the answer into questions.
4. Retransmit with doubling gaps under one overall deadline, and print as the spec says.

### Check

With the `dns-sd -R Kettle` of stage 2 running:

```console
$ lantern resolve Kettle _http._tcp
name Kettle
host your-mac.local.
address 127.0.0.1
port 80
```

The host line shows your machine's name. Then `--stage resolve`.

### Hints

<details>
<summary>Hint 1</summary>

[`BTreeSet<Ipv4Addr>`](https://doc.rust-lang.org/std/collections/struct.BTreeSet.html) keeps addresses unique and in numeric order.
</details>

<details>
<summary>Hint 2</summary>

A function that returns the missing questions, empty when done, drives the first query, the extra A query and every retransmission.
</details>

### Pitfalls

- In one message the A record may come before the SRV that gives it meaning.
- A TXT record with one empty string means "no attributes".

## Stage 7: Claim your names (`probe`)

### Goal

`lantern publish` sends three probes (**R15**, **R2**).

### Concepts

- **No registry.** The only way to know a name is free is to ask and hear nothing. Read [Probing](SPEC.md#probing).
- **The authority section** says what you intend to claim.
- **Random starts.** Fifty devices switched on together should not all probe together.

### Steps

1. Validate the instance, port, TXT attributes and host label.
2. Model your five records as values built from the settings and the current names.
3. Write the publisher as a state machine. An interface to aim at:

   ```rust,ignore
   pub enum Action {
       Send(Message),
       SendTo(Message, SocketAddr),
       Published(String),
   }

   impl Publisher {
       pub fn on_message(&mut self, message: &Message, from: SocketAddr, now: Instant) -> Vec<Action> {
           todo!()
       }

       pub fn on_time(&mut self, now: Instant) -> Vec<Action> {
           todo!()
       }

       /// When `on_time` next has something to do, if ever.
       pub fn next_deadline(&self) -> Option<Instant> {
           todo!()
       }
   }
   ```

4. Drive it from a loop like the browser's. Log the `listening on` line once the socket is joined.

### Check

```bash
cargo run -p draugr-harness -- 54 --bin /path/to/lantern/target/debug/lantern --stage probe
```

### Hints

<details>
<summary>Hint 1</summary>

An `enum` of states, each carrying only what it needs (how many probes are out, when the next is due), keeps impossible states impossible.
</details>

<details>
<summary>Hint 2</summary>

[`std::future::pending`](https://doc.rust-lang.org/std/future/fn.pending.html) is a future that never completes: useful for the timer branch when there is no deadline.
</details>

### Pitfalls

- The cache-flush bit does not go into a probe.

## Stage 8: Announce, and say goodbye (`announce`)

### Goal

After probing, two announcements and the `published` line; on Ctrl-C, a goodbye (**R16**, **R17**).

### Concepts

- **Announcing** is an unasked-for response. Browsers hear it and need not wait for their next query.
- **Cache-flush** tells receivers that this is the whole set, so an old address does not linger. Shared PTRs never carry it: they are not yours alone.
- Writing NSEC can wait until stage 10.

### Steps

1. Write A, PTR, SRV and TXT data, with compression exactly as [specified](SPEC.md#names-and-compression). The harness compares bytes.
2. Add the announcing state.
3. Ctrl-C: if you have announced, send everything with TTL 0.

### Check

On macOS, start browsing first, with the system's tool:

```bash
dns-sd -i lo0 -B _http._tcp local
```

then publish in another terminal:

```bash
lantern publish Web _http._tcp 8080 path=/
```

The browser shows your service:

```text
Timestamp     A/R    Flags  if Domain               Service Type         Instance Name
23:57:31.829  Add        2   1 local.               _http._tcp.          Web
```

It learned that from your announcements alone: you do not answer questions yet. Press Ctrl-C at the publisher and a `Rmv` line follows. Then `--stage announce`.

### Hints

<details>
<summary>Hint 1</summary>

RDLENGTH is known only after the data is written. Leave two bytes, write, then fill them in.
</details>

<details>
<summary>Hint 2</summary>

[`tokio::signal::ctrl_c`](https://docs.rs/tokio/latest/tokio/signal/fn.ctrl_c.html) inside `select!`: create the future once, outside the loop, and [pin](https://docs.rs/tokio/latest/tokio/macro.pin.html) it.
</details>

### Pitfalls

- A new `ctrl_c()` future on every turn of the loop can miss a signal.

## Stage 9: Answer questions (`respond`)

### Goal

Published records are served, with their additional records (**R18**).

### Concepts

Read [Answering queries](SPEC.md#answering-queries). One response answers all the questions it can, and carries what the asker will want next.

### Steps

1. From a query, collect which of your records answer any question, each once, in order.
2. From the answers, collect the additional records.
3. Send by multicast. Delay responses that contain a PTR: your state machine now has pending responses with due times. Bound how many there can be.
4. Apply the one-second rule to answers, remembering when each record last went out, announcements included.

### Check

```bash
cargo run -p draugr-harness -- 54 --bin /path/to/lantern/target/debug/lantern --stage respond
```

### Hints

<details>
<summary>Hint 1</summary>

Number your five records. A set of numbers is easy to sort, deduplicate and subtract, and the table order comes free.
</details>

<details>
<summary>Hint 2</summary>

The additional table is small enough to be a `match` or a few `if`s on which numbers are in the answer set.
</details>

### Pitfalls

- A name matches in any case; answer with your spelling.
- The top bit of a question's class is not part of the class.

## Stage 10: Say what you lack, and do not repeat yourself (`negative`)

### Goal

NSEC answers, known-answer suppression (**R19**, **R20**).

### Concepts

- **"No" saves retries.** Without it, a querier waiting for an AAAA record asks again and again. Read the [NSEC layout](SPEC.md#record-data).
- **Silence for others.** On a multicast link you never say "no such name": it may be somebody else's.

### Steps

1. Encode the NSEC bitmap, and unit test it against the two examples.
2. Add NSEC answers and the NSEC additional.
3. Drop answers the query already knows with enough life left.

### Check

`--stage negative`.

### Hints

<details>
<summary>Hint 1</summary>

Work out on paper which byte and bit type 33 is, before writing code.
</details>

### Pitfalls

- Known answers arrive without the cache-flush bit and with their own TTL. Compare the data, not the whole record.

## Stage 11: Answer dig (`legacy`)

### Goal

Ordinary DNS tools get an ordinary reply (**R21**).

### Concepts

Read [Legacy unicast responses](SPEC.md#legacy-unicast-responses). A tool that asks from a random port does not listen to the group and expects the ID and question back.

### Steps

1. Branch on the source port.
2. Build the reply with the query's ID and questions, short TTLs and no cache-flush.
3. Give your writer a way to leave the SRV target uncompressed.
4. Make sure you skip `dig`'s OPT record instead of rejecting the query.

### Check

```bash
lantern publish Web _http._tcp 8080 path=/ --port 5399
```

```console
$ dig @127.0.0.1 -p 5399 _http._tcp.local PTR
...
;; flags: qr aa; QUERY: 1, ANSWER: 1, AUTHORITY: 0, ADDITIONAL: 3
...
;; ANSWER SECTION:
_http._tcp.local.	10	IN	PTR	Web._http._tcp.local.

;; ADDITIONAL SECTION:
Web._http._tcp.local.	10	IN	SRV	0 0 8080 lantern.local.
Web._http._tcp.local.	10	IN	TXT	"path=/"
lantern.local.		10	IN	A	127.0.0.1
```

`dig` warns that `.local` belongs to multicast DNS. It is right.

```console
$ dig @127.0.0.1 -p 5399 lantern.local AAAA
...
;; ANSWER SECTION:
lantern.local.		10	IN	NSEC	lantern.local. A

;; ADDITIONAL SECTION:
lantern.local.		10	IN	A	127.0.0.1
```

Then `--stage legacy`.

### Hints

<details>
<summary>Hint 1</summary>

You already keep the parsed questions. The reply is your usual response with three fields changed and each record adjusted.
</details>

### Pitfalls

- Use port 5399 or another private port here. On 5353 the system's responder shares the port, and a unicast query may reach it instead of you.

## Stage 12: Somebody else has that name (`conflict`)

### Goal

Conflicts rename you; you defend what is yours (**R22**, **R23**).

### Concepts

Read [Probing](SPEC.md#probing), [Conflicts after publishing](SPEC.md#conflicts-after-publishing) and [Defending a goodbye](SPEC.md#defending-a-goodbye). The question is always the same: is this record **identical** to one of mine? Then it is agreement, not conflict.

### Steps

1. While probing, look at responses. Decide which name collided, choose the next one, start over.
2. Cut long names at a character boundary.
3. While published, treat different data as doubt and go back to probing. Answer probes within the shorter rate limit.
4. Re-send records whose goodbye or low TTL you hear.

### Check

Run two publishers of one name on a private port:

```console
$ lantern publish Web _http._tcp 9090 --port 5399
published Web (2) on lantern.local.:9090
```

with the first already running. Both say `lantern.local.`, because their address records are identical. Then `--stage conflict`.

### Hints

<details>
<summary>Hint 1</summary>

Keep the name you were given and a counter, and derive the current name from them.
</details>

<details>
<summary>Hint 2</summary>

[`str::is_char_boundary`](https://doc.rust-lang.org/std/primitive.str.html#method.is_char_boundary).
</details>

### Pitfalls

- You hear your own announcements. If identical records counted as conflicts, you would rename yourself for ever.
- Pending delayed responses belong to the old name. Drop them when you go back to probing.

## Stage 13: Probing at the same moment (`tiebreak`)

### Goal

Simultaneous probes have one winner, and a storm slows down (**R24**).

### Concepts

Read [Simultaneous probes](SPEC.md#simultaneous-probes). Both sides see both proposals and apply the same ordering, so they agree without talking. The loser waits instead of renaming: the other probe might be a stale echo of itself.

### Steps

1. Produce each record's data as uncompressed bytes.
2. Compare the sorted lists for each name you are probing.
3. Remember recent conflict times, forget those older than 10 seconds, and lengthen the wait at 15.
4. Unit test the ordering with the cases in the spec, and with a byte above 127.

### Check

`--stage tiebreak`. The last test takes about ten seconds.

### Hints

<details>
<summary>Hint 1</summary>

Tuples and `Vec`s already compare lexicographically, and `u8` is unsigned. See what [`Ord` for slices](https://doc.rust-lang.org/std/primitive.slice.html#impl-Ord-for-%5BT%5D) gives you.
</details>

<details>
<summary>Hint 2</summary>

A [`VecDeque`](https://doc.rust-lang.org/std/collections/struct.VecDeque.html) of instants makes a sliding window.
</details>

### Pitfalls

- Compare names in their written-out form. Two compressed encodings of one name differ byte for byte.

### Go further

Draw what happens when two hosts with identical records but different TXT start together.

## Stage 14: Finish it (`finish`)

### Goal

Configuration, precedence, and the whole program together (**R25**, **R26**).

### Concepts

One precedence rule, applied in one place. Everything after it receives plain, checked values.

### Steps

1. Read the TOML file into a struct with every field optional, refusing unknown keys, and check all its values.
2. Merge flag and environment (clap does both) with the file and the default.
3. Turn library errors into messages that say what was being attempted, and exit statuses 1 and 2.
4. Read through your code for `unwrap`, `expect` and indexing on anything that came from the network. Check that no collection grows without a limit.
5. Run `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and your tests.

### Check

```bash
cargo run -p draugr-harness -- 54 --bin /path/to/lantern/target/debug/lantern
```

### Hints

<details>
<summary>Hint 1</summary>

[`#[serde(deny_unknown_fields)]`](https://serde.rs/container-attrs.html#deny_unknown_fields).
</details>

### Pitfalls

- `--config` errors are status 2, like any other bad input, not status 1.

### Go further

- Add `ratatui` to `browse`: a live table of instances that resolves the selected one.
- Publish on a real network you own with `--interface`, and look for your service from a phone.
- Read RFC 6762 section 7.2 and support known-answer lists that span several packets.
- Join `FF02::FB` too, and serve AAAA.
