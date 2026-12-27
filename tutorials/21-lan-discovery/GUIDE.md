# 21. LAN peer discovery: guide

Eleven stages. Stages 1 to 3 build the side that only asks, stages 4 to 9 build a peer, and stages 10 and 11 add broadcast and a configuration file. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R9** refer to it.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new muster
```

```bash
cd muster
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
socket2 = { version = "0.6.7", features = ["all"] }
thiserror = "2.0.24"
toml = "1.2.3"
```

| Crate | Why |
|---|---|
| [`clap`](https://docs.rs/clap) | Command line parsing; its `env` feature reads environment variables too |
| [`thiserror`](https://docs.rs/thiserror), [`anyhow`](https://docs.rs/anyhow) | Error types in the library, context in the binary |
| [`log`](https://docs.rs/log), [`env_logger`](https://docs.rs/env_logger) | Diagnostics on stderr |
| [`socket2`](https://docs.rs/socket2) | Socket options that `std` lacks: sharing a port, and choosing the interface for multicast |
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | The configuration file (stage 11) |
| [`ctrlc`](https://docs.rs/ctrlc) | Running your code on Ctrl-C (stage 9) |

`socket2` is a thin layer over the system's socket calls. You set options with it, then turn the socket into a [`std::net::UdpSocket`](https://doc.rust-lang.org/std/net/struct.UdpSocket.html) and use `std` for everything else. Do not add a discovery or mDNS crate: that is the lesson.

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs      parse arguments, set up logging, call the library, choose the exit code
  lib.rs       declares the modules
  message.rs   the three messages: text to value and back; no I/O
  net.rs       making the sockets
  who.rs       asking
  table.rs     who is there, and until when; no I/O
  peer.rs      being a peer
  config.rs    the configuration file and precedence
```

The log lines carry your **crate** name. Keep the package name `muster`.

To run the harness, stay in the Draugr repository and point it at your binary:

```bash
cargo run -p draugr-harness -- 21 --bin /path/to/muster/target/debug/muster --stage ask
```

`--stage` runs every stage up to and including the one named, so earlier work stays checked. Run `cargo build` in your project first. The harness plays the other peers, on the loopback interface.

Run these in your project as you go, not only at the end:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

## Stage 1: Ask who is there (`ask`)

### Goal

`muster who` sends one `WHO` to the multicast group, waits, and exits (**R1**, **R2**, **R3**, **R20**).

### Concepts

- **One send, many receivers.** A multicast address names a group, not a host. Anyone may send to it; those who joined receive. Read [Destinations](SPEC.md#destinations-unicast-multicast-broadcast).
- **Which way out?** A machine has several interfaces: loopback, Wi-Fi, a VPN. For multicast the system picks one unless you do. You pick: `IP_MULTICAST_IF`.
- **Stay home by default.** With `--interface 127.0.0.1`, nothing leaves your machine.
- **An id.** Every message says who sent it. You need 64 bits that differ between runs, not secrets. `std` has no random number generator, but [`RandomState`](https://doc.rust-lang.org/std/hash/struct.RandomState.html) is seeded randomly.

### Steps

1. Define the command line with `clap`'s derive API: `--help`, `--version`, and subcommands `who` and `join` with the [options](SPEC.md#command-line) they share. `join` may report "not yet" for now. Let `clap` check ranges.
2. Refuse a `--group` that is not multicast. [`Ipv4Addr`](https://doc.rust-lang.org/std/net/struct.Ipv4Addr.html) can tell you.
3. Turn on `env_logger` in `main`; for `who`, at `warn` when `RUST_LOG` is unset.
4. In `message.rs`, define the message type and turn it into bytes. A shape to aim at:

   ```rust,ignore
   #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
   pub struct Id(pub u64);

   pub enum Message {
       Here { id: Id, lifetime: u16, port: u16, name: Name },
       Who { id: Id },
       Bye { id: Id },
   }

   impl Message {
       /// The datagram, ending in LF.
       pub fn encode(&self) -> String {
           todo!()
       }
   }
   ```

   `Name` is yours too: a type that can only hold a valid name.

5. In `net.rs`, make the [own socket](SPEC.md#two-sockets): bound to the interface, port 0, multicast sent out of that interface.
6. Send the `WHO`, then stay for `--wait` milliseconds.

### Check

```console
$ muster who --wait 200
$ echo $?
0
```

Nothing is printed yet. Run the harness with `--stage ask`.

### Hints

<details>
<summary>Hint 1</summary>

[`Socket::new`](https://docs.rs/socket2/latest/socket2/struct.Socket.html#method.new), then `bind`, then [`set_multicast_if_v4`](https://docs.rs/socket2/latest/socket2/struct.Socket.html#method.set_multicast_if_v4). A `UdpSocket` can be made `from` a `Socket`.
</details>

<details>
<summary>Hint 2</summary>

`{:016x}` formats a `u64` as exactly the id the grammar wants.
</details>

<details>
<summary>Hint 3</summary>

clap's [`value_parser!`](https://docs.rs/clap/latest/clap/macro.value_parser.html) with a `range` checks numbers and exits with status 2 by itself.
</details>

### Pitfalls

- `std`'s `UdpSocket` has no way to choose the multicast interface. Without that option your datagram goes out through your real network, and the harness never sees it.

### Go further

Run `muster who --interface 0.0.0.0` while the peers use `127.0.0.1`. It finds none of them, or cannot even send. Explain why.

## Stage 2: Print the answers (`answers`)

### Goal

`muster who` prints the peers that answer (**R4**, **R15**).

### Concepts

- **Replies come to the sender.** Whoever hears your `WHO` answers to the address and port it came from: your own socket. You do not join anything to hear them.
- **The address is the envelope's.** [`recv_from`](https://doc.rust-lang.org/std/net/struct.UdpSocket.html#method.recv_from) tells you who sent a datagram. The message does not.
- **A deadline, not a timeout.** A read timeout restarts with every datagram. You want to stop `--wait` after you asked, however many arrive.

Read [Output](SPEC.md#output).

### Steps

1. In `message.rs`, parse a `HERE`. The simple case is enough here; the next stage makes it strict.
2. Until the deadline, receive and keep the latest answer for each id, up to `--max-peers`.
3. Sort by name, then id, and print.
4. If nobody answered, say so on stderr.

### Check

There is nobody to answer yet. Run the harness with `--stage answers`.

### Hints

<details>
<summary>Hint 1</summary>

[`Instant`](https://doc.rust-lang.org/std/time/struct.Instant.html) plus the wait gives the deadline; [`saturating_duration_since`](https://doc.rust-lang.org/std/time/struct.Instant.html#method.saturating_duration_since) gives what is left. What does `set_read_timeout` do with zero?
</details>

<details>
<summary>Hint 2</summary>

A [`BTreeMap`](https://doc.rust-lang.org/std/collections/struct.BTreeMap.html) keyed by id takes care of "one line per id". The order of output is by name, so sort again.
</details>

### Pitfalls

- A read timeout is reported as `WouldBlock` on some systems and `TimedOut` on others.
- `println!` panics when stdout is closed, for example by `muster who | head -1`. [`writeln!`](https://doc.rust-lang.org/std/macro.writeln.html) returns the error instead (**R19**).

### Go further

A single lost datagram makes a peer invisible to `who`. Ask again halfway through the wait, and check that nothing is listed twice.

## Stage 3: Believe nothing (`strict`)

### Goal

Anything that is not exactly a message is ignored (**R5**).

### Concepts

- **Anyone can send you anything.** A port that listens to a group hears every program on the network, the broken and the hostile.
- **Names end up on a terminal.** Allowing only the characters the grammar lists means an escape sequence can never reach your screen.
- **Truncation is silent.** Receive 200 bytes into a buffer of 128 and you get 128, with no error. How large must the buffer be to notice?

Read [Framing](SPEC.md#framing) and [Error and edge-case examples](SPEC.md#error-and-edge-case-examples).

### Steps

1. Parse from `&[u8]`, not from a string, and return why a datagram was refused.
2. Check the length, the final LF, the version, the type and each field. Refuse what is left over.
3. Log refusals at `debug`. A noisy network should not fill your terminal.
4. Unit test the parser with every row of the error table, and check that encoding and parsing are inverses.

### Check

```bash
cargo test
```

Run the harness with `--stage strict`.

### Hints

<details>
<summary>Hint 1</summary>

Compare [`split(' ')`](https://doc.rust-lang.org/std/primitive.str.html#method.split) with [`split_whitespace`](https://doc.rust-lang.org/std/primitive.str.html#method.split_whitespace) on two spaces in a row. Only one of them lets you refuse it.
</details>

<details>
<summary>Hint 2</summary>

`"+15".parse::<u16>()` succeeds, and so does `u64::from_str_radix("+FF", 16)`. The grammar allows neither a sign nor capitals.
</details>

<details>
<summary>Hint 3</summary>

A [slice pattern](https://doc.rust-lang.org/reference/patterns.html#slice-patterns) over the collected fields checks the type and the number of fields at once.
</details>

### Pitfalls

- [`trim`](https://doc.rust-lang.org/std/primitive.str.html#method.trim) removes the very things you are meant to refuse.

### Go further

Fuzz your parser: feed it random bytes in a loop and see that it never panics.

## Stage 4: Announce yourself (`announce`)

### Goal

`muster join` sends `HERE` and `WHO` when it starts, and says on stderr where it is (**R6**, **R7**).

### Concepts

- **Speak first.** A newcomer announces itself, so that others learn of it at once, then asks, so that it learns of them without waiting.
- **Lifetime.** Each announcement says how long to believe it. The sender chooses, because only the sender knows how often it will speak.

Read [Overview](SPEC.md#overview) and [Timing](SPEC.md#timing).

### Steps

1. Add the `join` options. A name not given is `peer-` and part of the id.
2. The default lifetime depends on the interval, and must be more than it. Check this after you know both.
3. Send `HERE`, then `WHO`, from the own socket. A failure here ends the program.
4. Log the line of **R7** at `info`, just before sending.
5. For now, wait for ever.

### Check

```console
$ muster join --name alice
[2026-12-26T09:00:00Z INFO  muster::peer] joined 239.255.77.77:7021 on 127.0.0.1 as alice (8d21c4f07a9e3b15)
```

Stop it with Ctrl-C. Run the harness with `--stage announce`.

### Hints

<details>
<summary>Hint 1</summary>

`let lifetime = lifetime.unwrap_or(...)` is fine: this `Option` is a setting not given, not an error being hidden.
</details>

<details>
<summary>Hint 2</summary>

To wait for ever for now, [`std::thread::park`](https://doc.rust-lang.org/std/thread/fn.park.html) in a loop. Stage 6 replaces it.
</details>

### Pitfalls

- Two different ids in one run. The id is chosen once, at the start.

### Go further

Use the machine's host name as the default name. Where can you get it without `unsafe`?

## Stage 5: Keep announcing (`heartbeat`)

### Goal

`join` sends `HERE` again every `--interval` seconds (**R8**).

### Concepts

- **Silence means gone.** Nothing tells you that a machine was unplugged. So everyone keeps saying "still here", and whoever stops is forgotten.
- **Do not drift.** You will soon do other work between announcements. Keep the **time of the next one**, and wait until then, rather than sleeping a whole interval after each piece of work.

### Steps

1. Keep the instant at which the next `HERE` is due.
2. Wait until it, send, and move it one interval on.
3. A send that fails now is logged, and you carry on (**R20**): a network can come back.

### Check

Run the harness with `--stage heartbeat`.

### Hints

<details>
<summary>Hint 1</summary>

[`thread::sleep`](https://doc.rust-lang.org/std/thread/fn.sleep.html) with the time left is enough in this stage.
</details>

<details>
<summary>Hint 2</summary>

A laptop that slept for an hour wakes with hundreds of announcements "due". Send one, and count the next from now.
</details>

### Pitfalls

- Sleeping the full interval again after something else woke you.

### Go further

Vary each interval by a small random amount, so that peers started together do not all speak at the same moment.

## Stage 6: Answer a question (`answer`)

### Goal

A running peer answers `WHO`, and several peers can run on one machine (**R9**, **R10**, **R12**).

### Concepts

- **Joining.** To receive a group's datagrams, a socket binds the group's port and [joins](https://doc.rust-lang.org/std/net/struct.UdpSocket.html#method.join_multicast_v4) the group on an interface.
- **Sharing a port.** Normally the second `bind` to a port fails. [`SO_REUSEADDR`](https://docs.rs/socket2/latest/socket2/struct.Socket.html#method.set_reuse_address) and [`SO_REUSEPORT`](https://docs.rs/socket2/latest/socket2/struct.Socket.html#method.set_reuse_port), set **before** binding, allow it.
- **Why two sockets.** A multicast datagram reaches every socket sharing the port. A unicast one reaches **one of them**. Read [Two sockets](SPEC.md#two-sockets) until you can say why a reply must never be sent to the shared port.
- **One owner for the state.** You now have two sockets to read and a clock to watch. Give each socket a thread that only receives, and send what arrives down one channel. One loop takes events from it, and is the only code that changes anything, so there is no `Mutex`.

  Here is the shape, for an egg timer that can be told to stop:

  ```rust
  use std::sync::mpsc::{self, RecvTimeoutError};
  use std::thread;
  use std::time::Duration;

  enum Command {
      Stop,
  }

  fn main() {
      let (sender, commands) = mpsc::sync_channel(1);
      thread::spawn(move || {
          thread::sleep(Duration::from_millis(200));
          // Nothing to do if the timer has already finished.
          let _ = sender.send(Command::Stop);
      });
      match commands.recv_timeout(Duration::from_secs(1)) {
          Ok(Command::Stop) => println!("stopped early"),
          Err(RecvTimeoutError::Timeout) => println!("the egg is done"),
          Err(RecvTimeoutError::Disconnected) => println!("nobody can stop it now"),
      }
  }
  ```

### Steps

1. In `net.rs`, make the group socket: shared, bound to the port, joined on `--interface`.
2. Define the event type: a datagram that arrived, with its source. Keep the channel **bounded**.
3. Start a receiving thread for **each** socket. Both send the same kind of event.
4. In the loop, wait with a timeout until the next announcement is due, and handle what arrives.
5. Parse. Ignore your own id. Answer a `WHO` with a `HERE` to its source, unless the source port is below 1024.

### Check

In one terminal:

```bash
muster join --name alice
```

In another:

```console
$ muster who
alice 8d21c4f07a9e3b15 127.0.0.1 0
```

Start a second peer, `muster join --name bob`, and ask again. Run the harness with `--stage answer`.

### Hints

<details>
<summary>Hint 1</summary>

What should the group socket bind: `0.0.0.0`, or the group address? On macOS and Linux either receives the group. Bound to the group address, it receives **only** that group.
</details>

<details>
<summary>Hint 2</summary>

[`UdpSocket::try_clone`](https://doc.rust-lang.org/std/net/struct.UdpSocket.html#method.try_clone) lets one thread receive on the own socket while the main loop sends on it. An [`Arc`](https://doc.rust-lang.org/std/sync/struct.Arc.html) does too.
</details>

<details>
<summary>Hint 3</summary>

Multicast loopback is on by default, so you hear yourself. That is also how two peers on one machine hear each other: do not turn it off.
</details>

### Pitfalls

- Setting a reuse option after `bind`. It has no effect.
- Sending from the group socket. The reply to it would go to a port that several programs share.
- A receiving thread that ends at the first error, silently. Log it and go on; if it must end, tell the loop.
- A receive error that repeats at once, in a loop that then uses a whole processor. Pause briefly after one.

### Go further

A `WHO` of 30 bytes gets an answer of up to 80 from every peer. With a forged source address, who receives all of that? What could a peer do about it?

## Stage 7: Keep a table (`table`)

### Goal

`join` prints `joined` and `changed` as it learns about others (**R11**, **R12**, **R15**).

### Concepts

- **State from messages that may be lost, repeated or late.** Each `HERE` states everything about its sender, so applying one twice does no harm, and a missed one is repaired by the next.
- **Identity.** The id says who; name, address and port are what is currently true of them.
- **Time as an argument.** A table that is *given* the time, instead of reading the clock, can be tested for an hour of expiry in a microsecond.

Read [States](SPEC.md#states).

### Steps

1. In `table.rs`, write the table with no I/O. A shape to aim at:

   ```rust,ignore
   pub struct Table { /* yours */ }

   pub enum Change { Joined(Id), Changed(Id), Nothing, Full }

   impl Table {
       pub fn here(&mut self, id: Id, details: Details, lifetime: Duration, now: Instant) -> Change {
           todo!()
       }
   }
   ```

2. In the loop, give it every `HERE` from another id, from either socket.
3. Print what changed. Say once, in the log, that the table is full.
4. Unit test each row of the state table that does not need expiry.

### Check

With `muster join --name alice` running, start `muster join --name bob` in another terminal. Each prints a `joined` line for the other. Run the harness with `--stage table`.

### Hints

<details>
<summary>Hint 1</summary>

The [`Entry`](https://doc.rust-lang.org/std/collections/hash_map/enum.Entry.html) of a map distinguishes new from known in one lookup. Check the size limit only for the new.
</details>

<details>
<summary>Hint 2</summary>

Derive `PartialEq` for the details, and "did anything change?" is one comparison.
</details>

### Pitfalls

- Comparing the whole `SocketAddr`. The source port is not part of who a peer is.
- A renewal refused because the table is full.

### Go further

Two machines can report different addresses for the same peer if it has two interfaces in the group. What would you keep?

## Stage 8: Forget who has gone (`leave`)

### Goal

`join` prints `left` for a `BYE`, and `expired` for a peer that fell silent (**R13**, **R14**).

### Concepts

- **Two ways out.** A goodbye is fast and can be lost or never sent. Expiry is slow and always happens.
- **The next deadline.** The loop must wake for whichever comes first: the next announcement, or the earliest expiry. There is no need to wake every few milliseconds to look.

### Steps

1. Give the table a way to remove a peer, one to take out all that have expired at a given time, and one to say when the next expiry is.
2. Make the loop's timeout the nearer of the two deadlines.
3. After every wake-up, whatever woke it, expire what is due.
4. Unit test expiry by passing in times you calculate.

### Check

Start `muster join --name alice`, then `muster join --name bob --interval 1` in another terminal. Stop bob with Ctrl-C (your program sends no `BYE` yet). About three seconds later alice prints `expired bob`. Run the harness with `--stage leave`.

### Hints

<details>
<summary>Hint 1</summary>

With at most 4096 entries, looking through all of them for the earliest is cheap. A second, sorted structure is more code to keep right.
</details>

<details>
<summary>Hint 2</summary>

[`Iterator::min`](https://doc.rust-lang.org/std/iter/trait.Iterator.html#method.min) of the expiry times is an `Option`: an empty table has no next expiry.
</details>

### Pitfalls

- Expiring only when the wait times out. In a busy group it never does.

### Go further

Send `muster join` a `HERE`, then a `BYE`, then the same `HERE` delayed. What does it show, and for how long?

## Stage 9: Say goodbye (`goodbye`)

### Goal

Ctrl-C makes `join` send `BYE` and exit with status 0 (**R16**).

### Concepts

- **A signal is another event.** The handler does nothing but put an event in the channel. The loop, which owns the sockets and the id, sends the goodbye.

### Steps

1. Add a shutdown event.
2. Install the handler with [`ctrlc::set_handler`](https://docs.rs/ctrlc/latest/ctrlc/fn.set_handler.html), before the first message is sent.
3. On the event, send `BYE` and return from the loop.
4. Do not wait for the receiving threads: they are blocked in `recv_from`, and end with the process.

### Check

With two peers running, stop one. The other prints `left` at once. Run the harness with `--stage goodbye`.

### Hints

<details>
<summary>Hint 1</summary>

Returning from `main` ends every thread. There is nothing to join.
</details>

### Pitfalls

- [`std::process::exit`](https://doc.rust-lang.org/std/process/fn.exit.html) inside the handler: the goodbye is never sent.

### Go further

`BYE` is sent once and may be lost. Would sending it three times be worth it?

## Stage 10: Broadcast instead (`broadcast`)

### Goal

`--broadcast ADDRESS` uses broadcasting in place of a group (**R2**, **R17**).

### Concepts

- **Everybody, wanted or not.** A broadcast reaches every host on the network. No joining, and no choosing.
- **Permission to shout.** Sending to a broadcast address needs [`SO_BROADCAST`](https://doc.rust-lang.org/std/net/struct.UdpSocket.html#method.set_broadcast), or the system refuses.
- **Which address.** `192.168.1.255` is every host of the subnet `192.168.1.0/24`. `255.255.255.255` is "this network", and not every system lets you send to it without more setup.

### Steps

1. Add `--broadcast`, in conflict with `--group`, and refuse multicast and `0.0.0.0`.
2. Make the destination a type with two cases, and let `net.rs` be the only code that cares which.
3. In broadcast mode, bind the group socket to `0.0.0.0` and join nothing.

### Check

Loopback has no broadcast address you can rely on, but the option accepts a unicast one, so you can watch the bytes. In one terminal:

```bash
nc -u -l 127.0.0.1 7021
```

In another:

```bash
muster who --broadcast 127.0.0.1
```

The first terminal shows one line, `MUSTER/1 WHO` and an id. Stop `nc` with Ctrl-C. Now start `muster join --broadcast 127.0.0.1` and play a peer yourself:

```bash
printf 'MUSTER/1 HERE 00000000000000b2 15 8000 bob\n' | nc -u -w1 127.0.0.1 7021
```

The peer prints `joined bob 00000000000000b2 127.0.0.1 8000`, and 15 seconds later `expired bob 00000000000000b2`. Run the harness with `--stage broadcast`.

**On your own network only:** run two peers on two machines with `--interface` set to each machine's LAN address and `--broadcast` set to the subnet's broadcast address (`ifconfig` or `ip addr` shows both). Then try the same without `--broadcast`, using multicast. A firewall or privacy setting may ask you to allow your program, and some Wi-Fi networks block traffic between clients.

### Hints

<details>
<summary>Hint 1</summary>

clap's [`conflicts_with`](https://docs.rs/clap/latest/clap/struct.Arg.html#method.conflicts_with) handles the two flags. Stage 11 needs a check of your own as well.
</details>

### Pitfalls

- A broadcast from `127.0.0.1` to a LAN address fails. That is the system's doing: say which addresses you used in the error.

### Go further

Work out the broadcast address of a subnet from an address and a netmask, with two bit operations.

## Stage 11: Read a configuration file (`config`)

### Goal

Settings come from flags, the environment, a file or defaults (**R18**).

### Concepts

- **Layers.** Each setting is taken from the highest layer that has it. `clap` already merges flags and environment for you.
- **Two keys, one setting.** `group` and `broadcast` choose one thing between them. Merge them as one.
- **Validate the result, wherever it came from.** A bad value in the file is refused even if it is overridden.

Read [Configuration](SPEC.md#configuration).

### Steps

1. Give optional flags no `clap` default, so that you can tell "not given" from "given".
2. Read the file with `serde`, rejecting unknown keys, and check its values.
3. Merge in one place, then check what depends on more than one setting.
4. Unit test the precedence, and the destination rule in both directions.

### Check

```bash
cat > muster.toml <<'EOF'
name = "kitchen"
service_port = 8000
EOF
```

Run `muster join --config muster.toml`, and `muster who` in another terminal:

```console
$ muster who
kitchen 8d21c4f07a9e3b15 127.0.0.1 8000
```

Then run the whole harness, without `--stage`:

```bash
cargo run -p draugr-harness -- 21 --bin /path/to/muster/target/debug/muster
```

### Hints

<details>
<summary>Hint 1</summary>

[`#[serde(deny_unknown_fields)]`](https://serde.rs/container-attrs.html#deny_unknown_fields) and fields of type `Option` do most of the work.
</details>

<details>
<summary>Hint 2</summary>

If clap's `conflicts_with` sees one value from a flag and one from the environment, it refuses both, as the specification asks. It knows nothing of the file.
</details>

### Pitfalls

- A default in `clap` that silently beats the file.
- Error messages about a bad file that do not name it.

### Go further

Let a `join` reread its file while running and announce a new name. What do the others print?

## Finishing up

Check your program against the "production grade" points: no `unwrap` on input or I/O paths, only peer lines on stdout, unit tests for the parser and the table, integration tests that run peers on a port of their own, and a clean `cargo clippy --all-targets -- -D warnings`.

A multicast test on loopback needs no network. If on Linux nothing arrives on the loopback interface at all, look at `ip link show lo`: the flag `MULTICAST` can be added with `sudo ip link set lo multicast on`.

Then leave three peers running, ask `muster who`, kill one with `kill -9`, and watch the others notice.
