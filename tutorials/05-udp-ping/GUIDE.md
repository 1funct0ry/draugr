# 05. UDP ping: guide

Nine stages. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R6** refer to it.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new udping
```

```bash
cd udping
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
| [`log`](https://docs.rs/log), [`env_logger`](https://docs.rs/env_logger) | Diagnostics on stderr |
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | The configuration file (stage 8) |
| [`ctrlc`](https://docs.rs/ctrlc) | Running your code on Ctrl-C (stage 9) |

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs     parse arguments, set up logging, call the library, choose the exit code
  lib.rs      declares the modules
  probe.rs    building and recognizing probes; no I/O
  tracker.rs  what happened to each probe; no I/O
  stats.rs    round-trip statistics; no I/O
  server.rs   the echo server
  client.rs   the socket and the schedule
  config.rs   the configuration file and precedence
```

Three of these files never touch a socket. That is deliberate: loss, duplicates and reordering are hard to produce on demand with a real network, and trivial to produce in a unit test that just calls your functions.

Keep the package name `udping`, so that the log lines read as in the spec.

To run the harness, stay in the Draugr repository and point it at your binary:

```bash
cargo run -p draugr-harness -- 5 --bin /path/to/udping/target/debug/udping --stage serve
```

`--stage` runs every stage up to and including the one named, so earlier work stays checked. Run `cargo build` in your project first.

Run these in your project as you go, not only at the end:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

## Stage 1: Echo datagrams (`serve`)

### Goal

`udping serve` returns every datagram to whoever sent it (**R1**, **R2**, **R3**, **R7**, **R8**).

### Concepts

- **No connections.** One [`UdpSocket`](https://doc.rust-lang.org/std/net/struct.UdpSocket.html) hears every client. [`recv_from`](https://doc.rust-lang.org/std/net/struct.UdpSocket.html#method.recv_from) tells you who sent each datagram, and [`send_to`](https://doc.rust-lang.org/std/net/struct.UdpSocket.html#method.send_to) answers that address. Do not `connect` a server socket.
- **No threads.** Answering takes microseconds and never waits for the client, so one loop on one thread serves everybody.
- **The log is a signal.** The harness waits for your `listening on` line before it sends anything, so write it only after the socket is bound.

### Steps

1. Define the command line with `clap`'s derive API: a top-level struct with `--version` and `--help`, and a subcommand enum with `serve`, taking `--host` and `--port`. Let both be set from the environment.
2. Turn on `env_logger` in `main`, at `info` when `RUST_LOG` is unset.
3. In the library, separate binding from running, so that a test can bind port 0 and ask which port it got:

   ```rust,ignore
   pub struct Server { /* the socket and settings */ }

   impl Server {
       pub fn bind(/* settings */) -> Result<Self, ServerError> {
           todo!()
       }

       pub fn run(self) -> Result<(), ServerError> {
           todo!()
       }
   }
   ```

4. Make bind errors carry the address, with `thiserror`.
5. In the loop, send back exactly the bytes you received.

### Check

```console
$ udping serve
[2026-12-25T09:00:00Z INFO  udping::server] listening on 127.0.0.1:7007
```

In another terminal:

```console
$ echo hello | nc -u -w1 127.0.0.1 7007
hello
```

Then run the harness with `--stage serve`.

### Hints

<details>
<summary>Hint 1</summary>

`recv_from` returns the length of the datagram. Only that much of your buffer is meaningful.
</details>

<details>
<summary>Hint 2</summary>

[`local_addr`](https://doc.rust-lang.org/std/net/struct.UdpSocket.html#method.local_addr) says where you are really bound, which matters when the port asked for was 0.
</details>

### Pitfalls

- Sending the whole buffer back instead of the received part.
- Treating a length of 0 as end of file. UDP has no end of file; an empty datagram is a message.

### Go further

Run two clients at once with `nc -u`. Why can one thread serve both, when tutorial 03 needed a thread per TCP client?

## Stage 2: Limits, and loss on purpose (`server-limits`)

### Goal

The server echoes up to 8192 bytes, never a shortened datagram, distrusts low source ports, survives errors, and can drop every Nth datagram (**R4**, **R5**, **R6**, **R9**).

### Concepts

- **Silent truncation.** A datagram that does not fit your buffer is cut, and on Linux and macOS you are not told. You must be able to tell "exactly 8192" from "more than 8192".
- **Reflection.** A UDP source address can be forged. An echo server that answers another echo server can then be trapped in an endless exchange. Automatic services usually live on ports below 1024, so ignore those sources.
- **Fault injection.** Your own computer never loses a datagram, so code that handles loss is never run unless you make the loss. A rule that drops every Nth datagram is crude but **deterministic**: the same input gives the same result, which a test needs.

### Steps

1. Choose a receive buffer size that lets you detect a datagram that is too long, and drop such datagrams.
2. Decide whether to answer with a small function of the source address and the length, and unit test it. The harness cannot send from a port below 1024.
3. Add `--drop-every`. Count only datagrams that you would otherwise answer.
4. Log a receive or send error and continue. Log deliberate drops at `debug`.

### Check

```console
$ udping serve --drop-every 2
```

```console
$ echo first | nc -u -w1 127.0.0.1 7007
first
$ echo second | nc -u -w1 127.0.0.1 7007
$
```

Run the harness with `--stage server-limits`.

### Hints

<details>
<summary>Hint 1</summary>

If a buffer is one byte larger than the largest datagram you accept, what does a full buffer tell you?
</details>

<details>
<summary>Hint 2</summary>

The `%` operator tells you every Nth. Be careful when N is 0: a remainder by zero panics. [`checked_rem`](https://doc.rust-lang.org/std/primitive.u64.html#method.checked_rem) returns `None` instead.
</details>

<details>
<summary>Hint 3</summary>

On Windows, `recv_from` reports an oversized datagram as an error instead of cutting it, and a "port unreachable" from an earlier reply can surface there too. Treating receive errors as non-fatal covers both.
</details>

### Pitfalls

- Returning from the loop on the first error, which turns the service off.
- A buffer on the stack is fine here; allocating a new one for every datagram is waste.

### Go further

Drop at random with a given probability, using a seed you can set so that a run can be repeated.

## Stage 3: Send a probe and time it (`probe`)

### Goal

`udping ping` sends one probe, prints the round-trip time of the reply or reports a timeout, and exits with the right status (**R10**, **R11**, **R14**, **R15**, **R20**).

### Concepts

- **A monotonic clock.** To measure a duration use [`Instant`](https://doc.rust-lang.org/std/time/struct.Instant.html), never [`SystemTime`](https://doc.rust-lang.org/std/time/struct.SystemTime.html): the system clock can jump while you are waiting.
- **What to put in a packet.** You will need to tell replies apart, so each probe carries an identity: a magic number, a session and a sequence number. Fixed offsets and big-endian numbers make it trivial to read back; see [`u32::to_be_bytes`](https://doc.rust-lang.org/std/primitive.u32.html#method.to_be_bytes).
- **What not to put in it.** The send time stays in your memory. An `Instant` cannot be turned into bytes anyway, and a time read back from the network would be a time somebody else can change.
- **A connected UDP socket** (see [`connect`](https://doc.rust-lang.org/std/net/struct.UdpSocket.html#method.connect)) sends nothing to establish anything. It records the peer, so that `send` and `recv` work, strangers are filtered out, and most systems tell you when the port is unreachable.

### Steps

1. Add the `ping` subcommand with `--host`, `--port`, `--count`, `--timeout` and `--size`, and let `clap` enforce the ranges (see `value_parser`). Use `--count` from stage 5; for now always send one probe.
2. Write `probe.rs`: build a probe from its session, sequence number and size. Something like:

   ```rust,ignore
   pub fn encode(session: u32, seq: u32, size: usize) -> Vec<u8> {
       todo!()
   }
   ```

3. Pick a session number that differs from run to run.
4. Resolve the host with [`ToSocketAddrs`](https://doc.rust-lang.org/std/net/trait.ToSocketAddrs.html), preferring an IPv4 address. Bind a socket of the same family to port 0 and connect it.
5. Print the header, send, set a read timeout, receive, print the reply line. Write with [`writeln!`](https://doc.rust-lang.org/std/macro.writeln.html) to a locked stdout: `println!` panics if the pipe closes.
6. For now, any datagram from the server counts as the reply. The next stage fixes that.

### Check

With `udping serve` running:

```console
$ udping ping --count 1
PING 127.0.0.1:7007: 56 bytes
56 bytes from 127.0.0.1:7007: seq=1 time=0.128 ms
```

Your time will differ. To look at a probe byte by byte, stop your server, listen with `nc`, and ping it:

```bash
nc -u -l 127.0.0.1 7007 | xxd -l 20
```

```console
$ udping ping --count 1 --size 20
```

`xxd` prints your 20 bytes: the magic, then your session, then `0000 0001`, then `0c0d 0e0f 1011 1213`. Stop `nc` with Ctrl-C. Run the harness with `--stage probe`.

### Hints

<details>
<summary>Hint 1</summary>

The padding byte at offset *i* is *i* mod 256. An iterator over offsets, with a cast that is allowed to drop bits, produces it.
</details>

<details>
<summary>Hint 2</summary>

For a session number you do not need a random number crate. [`std::process::id`](https://doc.rust-lang.org/std/process/fn.id.html) mixed with the current time will do; so will hashing with [`RandomState`](https://doc.rust-lang.org/std/hash/struct.RandomState.html).
</details>

<details>
<summary>Hint 3</summary>

A timed-out read has [`ErrorKind`](https://doc.rust-lang.org/std/io/enum.ErrorKind.html) `WouldBlock` on Unix and `TimedOut` on Windows. [`as_secs_f64`](https://doc.rust-lang.org/std/time/struct.Duration.html#method.as_secs_f64) helps with the milliseconds.
</details>

### Pitfalls

- Binding an IPv4 socket and sending to an IPv6 address, or the reverse.
- Starting the clock after `send` has returned is fine; starting it before building the probe measures your own code.

### Go further

Run `sudo tcpdump -i lo0 -X udp port 7007` (`-i lo` on Linux) while you ping, and find your fields.

## Stage 4: Accept only your own replies (`match`)

### Goal

Only a datagram identical to a probe you sent counts (**R13**).

### Concepts

- **Anything can arrive.** A late reply to an earlier run, a stray packet, a damaged one, or a forged one. A client that counts whatever comes in reports a network that does not exist.
- **Keep waiting.** Noise is not a failure and not a reply. After it you still have the rest of your timeout, not a fresh one.
- **Verify by rebuilding.** You know exactly what each probe looked like. Comparing is simpler and stricter than checking fields one by one.

### Steps

1. In `probe.rs`, write a function that says which probe, if any, a datagram answers:

   ```rust,ignore
   pub fn recognize(datagram: &[u8], session: u32, size: usize) -> Option<u32> {
       todo!()
   }
   ```

2. Unit test it with every row of the table in [Error and edge-case examples](SPEC.md#error-and-edge-case-examples).
3. Make sure a too long datagram cannot pass for a good one, as in stage 2.
4. Turn your single receive into a loop with a deadline: each wait gets only the time that is left.

### Check

With `udping serve` stopped, play a server that answers with the wrong thing:

```bash
echo nonsense | nc -u -l 127.0.0.1 7007
```

```console
$ udping ping --count 1
PING 127.0.0.1:7007: 56 bytes
seq=1 timeout
```

`nc` may exit or stay; stop it with Ctrl-C. Run the harness with `--stage match`.

### Hints

<details>
<summary>Hint 1</summary>

Read the sequence number from the fixed offset, build the probe it should be, and compare the two slices. [`get`](https://doc.rust-lang.org/std/primitive.slice.html#method.get) returns `None` instead of panicking on a short datagram.
</details>

<details>
<summary>Hint 2</summary>

A sequence number you have not sent yet must not be accepted. Where will you remember which ones you have?
</details>

<details>
<summary>Hint 3</summary>

A read timeout of zero is an error. Treat "no time left" as timed out before you set it.
</details>

### Pitfalls

- Indexing a slice with a range that a short datagram does not have.
- Restarting the full timeout after each piece of noise, so that steady noise makes you wait for ever.

### Go further

The session is 32 bits. Could somebody who cannot see your traffic forge a reply? Somebody who can?

## Stage 5: A stream of probes (`schedule`)

### Goal

`--count` probes go out every `--interval`, whether or not replies arrive, and a summary line counts them (**R12**, **R15**, **R18**, **R19**).

### Concepts

- **Stop-and-wait distorts.** If you send, then wait, then send, one lost probe stalls the run for a whole timeout and the schedule drifts. Probes must leave on time, so several can be outstanding at once.
- **One thread, several deadlines.** At any moment the next thing to happen is one of: a datagram arrives, the next probe is due, or the oldest pending probe times out. Wait for a datagram, but no longer than the nearest of the two times. Then see what is due. No second thread, no shared state.
- **Schedule from the start, not from now.** The time of probe *n* is a property of the start time. "Sleep for the interval" after each send adds up every delay.
- **State apart from I/O.** A `Tracker` that is told what happened and when can be tested without waiting, because the test invents the `Instant`s.

### Steps

1. Add `--interval`. Make `--count` work, including 0 for "no limit".
2. Write `tracker.rs`. An interface you might use:

   ```rust,ignore
   pub enum Arrival {
       First { rtt: Duration },
       Ignored,
   }

   impl Tracker {
       pub fn sent(&mut self, seq: u32, at: Instant) {
           todo!()
       }

       pub fn reply(&mut self, seq: u32, at: Instant) -> Arrival {
           todo!()
       }

       /// The probes that have just been given up on.
       pub fn expire(&mut self, now: Instant) -> Vec<u32> {
           todo!()
       }

       pub fn next_deadline(&self) -> Option<Instant> {
           todo!()
       }
   }
   ```

3. Unit test it: an answer, a timeout, several pending at once.
4. Write the loop in `client.rs` around it: send what is due, report what has expired, wait for at most the time until the next event, handle what arrived. Decide when it ends.
5. Keep only a bounded history: at least the last 8192 probes.
6. Print the `--- ... ping statistics ---` line and the `sent=... loss=...%` line.
7. When a send or receive fails because the port is unreachable, log it and carry on (**R19**).

### Check

```console
$ udping serve --drop-every 3
```

```console
$ udping ping --count 4 --interval 200 --timeout 500
PING 127.0.0.1:7007: 56 bytes
56 bytes from 127.0.0.1:7007: seq=1 time=0.142 ms
56 bytes from 127.0.0.1:7007: seq=2 time=0.125 ms
56 bytes from 127.0.0.1:7007: seq=4 time=0.105 ms
seq=3 timeout
--- 127.0.0.1:7007 ping statistics ---
sent=4 received=3 lost=1 duplicates=0 loss=25.0%
```

The server counts every datagram since it started, so restart it to get the same result again. Run the harness with `--stage schedule`.

### Hints

<details>
<summary>Hint 1</summary>

A [`VecDeque`](https://doc.rust-lang.org/std/collections/struct.VecDeque.html) of records in sequence order works well: new probes go on the back, old ones leave the front, and a sequence number minus the front's gives the position.
</details>

<details>
<summary>Hint 2</summary>

Every probe has the same timeout, so the pending probe sent first is always the first to expire.
</details>

<details>
<summary>Hint 3</summary>

The run is over when there is nothing left to send **and** nothing pending.
</details>

### Pitfalls

- A reply that arrives after its deadline, but before you called `expire`, is still late.
- [`Instant`](https://doc.rust-lang.org/std/time/struct.Instant.html#method.saturating_duration_since) subtraction: a deadline that has already passed means "do not wait", not a panic.
- Dividing by zero when you compute the loss of a run that sent nothing.

### Go further

Do the same with two threads, one sending and one receiving. What must they share, and what did one thread give you for free?

## Stage 6: Late, duplicated and reordered (`disorder`)

### Goal

Every reply is classified correctly (**R15**, **R16**, **R17**).

### Concepts

UDP may deliver a datagram twice, or in another order than you sent it. Neither happens on your own machine, so your unit tests and the harness have to create it.

- A **duplicate** is a second reply to an answered probe. It must not inflate `received`, or loss could be negative.
- A **late** reply is one for a probe already counted as lost. You reported it lost; do not take that back.
- A reply is **out of order** if a probe sent after it has already been answered. One number is enough to detect it.

### Steps

1. Extend `Arrival` with what you need to tell a duplicate and an out of order reply.
2. Count duplicates.
3. Write the unit tests first: deliver 3, 1, 2; deliver 1 twice; deliver 1 after it expired.
4. Print the marks.

### Check

The harness plays this server for you: run it with `--stage disorder`. Then confirm that an ordinary run against your own server shows no marks.

### Hints

<details>
<summary>Hint 1</summary>

A probe is in one of three states: pending, answered or lost. Make that an enum, and the four transitions in the [state table](SPEC.md#states) become a `match`.
</details>

<details>
<summary>Hint 2</summary>

[`Option::max`](https://doc.rust-lang.org/std/cmp/trait.Ord.html#method.max) works on the highest sequence number answered so far, since `None` sorts before any `Some`.
</details>

### Pitfalls

- Marking a duplicate as out of order as well.
- Removing a probe from your records as soon as it is answered: you can then no longer recognise its duplicate.

### Go further

Write a tiny UDP relay between client and server that duplicates and delays datagrams at random, and point `udping ping` at it.

## Stage 7: Round-trip statistics (`stats`)

### Goal

The `rtt` line reports the minimum, mean, maximum and standard deviation (**R18**).

### Concepts

- **The mean hides things.** A network with a 10 ms mean may be 10 ms every time, or 1 ms mostly and 200 ms now and then. The deviation tells them apart.
- **Constant memory.** An endless ping cannot keep every sample. Minimum and maximum are easy. Mean and variance can also be updated one sample at a time: look up [Welford's online algorithm](https://en.wikipedia.org/wiki/Algorithms_for_calculating_variance#Welford's_online_algorithm).
- **Population, not sample.** The spec divides by the number of replies, not by one less.

### Steps

1. Write `stats.rs`: a type you add durations to, one at a time, and ask for the four numbers. It must be able to say "I have none".
2. Unit test it against a few values you work out by hand, including a single value.
3. Feed it first replies only.
4. Print the `rtt` line when there is something to print.

### Check

```console
$ udping ping --count 3 --interval 100
PING 127.0.0.1:7007: 56 bytes
56 bytes from 127.0.0.1:7007: seq=1 time=0.122 ms
56 bytes from 127.0.0.1:7007: seq=2 time=0.141 ms
56 bytes from 127.0.0.1:7007: seq=3 time=0.130 ms
--- 127.0.0.1:7007 ping statistics ---
sent=3 received=3 lost=0 duplicates=0 loss=0.0%
rtt min=0.122 avg=0.131 max=0.141 stddev=0.008 ms
```

Run the harness with `--stage stats`.

### Hints

<details>
<summary>Hint 1</summary>

Keep the numbers as `f64` milliseconds. For comparing and keeping minima, [`f64::min`](https://doc.rust-lang.org/std/primitive.f64.html#method.min) and `max` exist because floats are not `Ord`.
</details>

<details>
<summary>Hint 2</summary>

The textbook formula "mean of the squares minus the square of the mean" can come out slightly negative through rounding, and the square root of that is `NaN`. Welford's method does not have this problem.
</details>

### Pitfalls

- Testing floats with `==`. Compare the difference with a small tolerance.

### Go further

Add the median and 99th percentile. What does that cost in memory, and how do histograms avoid it?

## Stage 8: Configuration file (`config`)

### Goal

Settings can come from a flag, the environment or a TOML file, in that order (**R21**).

### Concepts

As in tutorials 03 and 04: merge once, early, so the rest of the program sees plain values.

### Steps

1. Attach environment variable names to every `clap` argument, and make them `Option<T>` without clap defaults, so that the file can win.
2. Define the file structure with `serde` and reject unknown keys in every table.
3. Write the merge as a pure function and test it.
4. Check file values against the same ranges as the flags, and name the key in the message.

### Check

Save this as `udping.toml`:

```toml
[client]
count = 2
interval = 100
size = 100
```

```console
$ udping ping --config udping.toml
PING 127.0.0.1:7007: 100 bytes
100 bytes from 127.0.0.1:7007: seq=1 time=0.131 ms
100 bytes from 127.0.0.1:7007: seq=2 time=0.133 ms
--- 127.0.0.1:7007 ping statistics ---
sent=2 received=2 lost=0 duplicates=0 loss=0.0%
rtt min=0.131 avg=0.132 max=0.133 stddev=0.001 ms
```

Run the harness with `--stage config`.

### Hints

<details>
<summary>Hint 1</summary>

[`Option::or`](https://doc.rust-lang.org/std/option/enum.Option.html#method.or) then [`unwrap_or`](https://doc.rust-lang.org/std/option/enum.Option.html#method.unwrap_or) is the whole precedence chain.
</details>

<details>
<summary>Hint 2</summary>

Keep `toml`'s error as the source of yours, and print the whole chain (`{:#}` with `anyhow`): it names the unknown key and the line.
</details>

### Pitfalls

- A range written twice, once for `clap` and once for the file, that drifts apart. Name the bounds as constants.

### Go further

Add `--print-config` to show the effective settings.

## Stage 9: Stop cleanly on Ctrl-C (`shutdown`)

### Goal

Ctrl-C ends `ping` with its summary, and ends `serve` with status 0 (**R22**).

### Concepts

An endless `ping` is only useful if stopping it gives you the result. The handler should do no work itself: it sets a shared [`AtomicBool`](https://doc.rust-lang.org/std/sync/atomic/type.AtomicBool.html), and your loops look at it. A loop only looks when it wakes up, so no wait may be long.

### Steps

1. Let `main` install the `ctrlc` handler and hand the library the flag.
2. Give the server a short read timeout and check the flag in its loop.
3. In the client, limit every wait so that the flag is noticed promptly.
4. On stopping, count pending probes as lost and print the summary as usual.

### Check

```console
$ udping ping --count 0
PING 127.0.0.1:7007: 56 bytes
56 bytes from 127.0.0.1:7007: seq=1 time=0.129 ms
56 bytes from 127.0.0.1:7007: seq=2 time=0.416 ms
^C--- 127.0.0.1:7007 ping statistics ---
sent=2 received=2 lost=0 duplicates=0 loss=0.0%
rtt min=0.129 avg=0.273 max=0.416 stddev=0.143 ms
$ echo $?
0
```

Run the whole suite by leaving out `--stage`.

### Hints

<details>
<summary>Hint 1</summary>

Your client already computes "how long may I wait". Cap that at something like 100 ms.
</details>

<details>
<summary>Hint 2</summary>

A read that returns [`Interrupted`](https://doc.rust-lang.org/std/io/enum.ErrorKind.html#variant.Interrupted) is not an error either.
</details>

### Pitfalls

- [`std::process::exit`](https://doc.rust-lang.org/std/process/fn.exit.html) in the handler skips the summary.
- A timeout from the server's read is now normal, not worth a log line.

## Finishing

Before you call it done, go through the [acceptance criteria](SPEC.md#acceptance-criteria):

```bash
cargo fmt --check
```

```bash
cargo clippy --all-targets -- -D warnings
```

```bash
cargo test
```

Then search your code for `unwrap`, `expect`, `[` indexing, `as` and `panic!`. For each, ask what input could reach it.
