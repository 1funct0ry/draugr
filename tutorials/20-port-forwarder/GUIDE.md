# 20. TCP port forwarder: guide

Thirteen stages. Stages 1 and 2 set up the program, stages 3 to 8 build the relay, and stages 9 to 13 make it something you could leave running. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R9** refer to it.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new portfwd
```

```bash
cd portfwd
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
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | The configuration file (stage 13) |
| [`ctrlc`](https://docs.rs/ctrlc) | Running your code on Ctrl-C (stage 12) |

There is no proxy crate and no async runtime. Threads from `std` are enough.

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs       parse arguments, set up logging, call the library, choose the exit code
  lib.rs        declares the modules
  forward.rs    addresses, forward rules and their validation
  config.rs     the configuration file and precedence
  server.rs     listening, accepting and connecting
  relay.rs      copying between two connections
  limit.rs      counting open sessions
```

Keep the package name `portfwd`, so that log lines read as in the spec.

To run the harness, stay in the Draugr repository and point it at your binary:

```bash
cargo run -p draugr-harness -- 20 --bin /path/to/portfwd/target/debug/portfwd --stage check
```

`--stage` runs every stage up to and including the one named, so earlier work stays checked. Run `cargo build` in your project first.

Run these in your project as you go, not only at the end:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

For a target to forward to, you will often use a second terminal running one of these:

```bash
nc -l 127.0.0.1 8000
```

```bash
python3 -m http.server 8000 --bind 127.0.0.1
```

(Some versions of `nc` want `nc -l -p 8000 127.0.0.1`.)

## Stage 1: Read the settings and print them (`check`)

### Goal

`portfwd check` reads forwards and limits from flags and the environment, refuses bad ones, and prints the result (**R1** to **R3**).

### Concepts

- **Parse once, at the edge.** Turn each string into a type that can only hold a valid value. Code further in never has to ask again.
- **A dry run.** A way to see what a program *would* do is cheap to build and saves guessing, both for you now and for whoever runs it later.
- **IPv6 and colons.** `::1:80` is ambiguous, which is why an IPv6 address goes in brackets when a port follows it.

Read [Command line](SPEC.md#command-line) and [`check` output](SPEC.md#check-output).

### Steps

1. Define the command line with `clap`'s derive API: `--help`, `--version`, and two subcommands, `run` and `check`, that share their options. `run` may report "not yet" for now.
2. In `forward.rs`, parse an address and a forward from text. Return your own error type, saying what is wrong. A shape to aim at:

   ```rust,ignore
   pub struct Address { pub host: String, pub port: u16 }
   pub struct Forward { pub name: String, pub listen: Address, pub target: Address }

   impl std::str::FromStr for Address {
       type Err = AddressError; // yours, with `thiserror`
       fn from_str(text: &str) -> Result<Self, Self::Err> {
           todo!()
       }
   }
   ```

3. Check the limits of each number, the count of forwards, and [forwarding to yourself](SPEC.md#forwarding-to-yourself).
4. Print the settings. Implement [`Display`](https://doc.rust-lang.org/std/fmt/trait.Display.html) for an address, brackets and all.
5. Make `main` return an [`ExitCode`](https://doc.rust-lang.org/std/process/struct.ExitCode.html): 2 for anything wrong with what was typed.
6. Unit test the parser with every row of the [examples table](SPEC.md#forward-syntax).

### Check

```console
$ portfwd check -f 8080=127.0.0.1:8000
max_connections 64
connect_timeout 10
idle_timeout 600
grace 10
forward 1 127.0.0.1:8080 -> 127.0.0.1:8000
```

Run the harness with `--stage check`.

### Hints

<details>
<summary>Hint 1</summary>

[`str::rsplit_once`](https://doc.rust-lang.org/std/primitive.str.html#method.rsplit_once) finds the last colon. Then look at what is left of it: brackets or not?
</details>

<details>
<summary>Hint 2</summary>

`"+80".parse::<u16>()` succeeds. The grammar allows digits only.
</details>

<details>
<summary>Hint 3</summary>

clap's [`value_delimiter`](https://docs.rs/clap/latest/clap/struct.Arg.html#method.value_delimiter) splits one value into several, for flags and environment variables alike.
</details>

<details>
<summary>Hint 4</summary>

[`IpAddr`](https://doc.rust-lang.org/std/net/enum.IpAddr.html) has `is_loopback` and `is_unspecified`, and comparing parsed addresses catches what comparing text would miss.
</details>

### Pitfalls

- Letting `clap` supply the default values. In stage 13 you must tell "not given" from "given as the default".
- Looking up names in `check`. It must work with no network.

### Go further

Parse the forward syntax of `ssh -L`, `8080:host:80`, as well. What becomes ambiguous?

## Stage 2: Listen on every forward (`listen`)

### Goal

`portfwd run` binds each listen address and logs it, or exits if any cannot be had (**R4**).

### Concepts

- **All or nothing at startup.** A forwarder with half its ports is a surprise waiting to happen. Bind everything first, then serve.
- **`accept` blocks.** One loop cannot wait on two listeners with `std` alone, so each listener needs its own thread.
- **Log the address you got**, not the one you asked for. With port 0 the system chooses.

### Steps

1. Turn on `env_logger` in `main`, at `info` for `run` when `RUST_LOG` is unset.
2. In `server.rs`, bind every listener, then log `listening on ADDRESS -> TARGET` for each.
3. Start one accept loop per listener. For now, close each connection as it arrives. Keep the main thread waiting on the others.
4. A failed bind is exit status 1, with a message naming the address.

### Check

```console
$ portfwd run -f 8080=127.0.0.1:8000 -f 8081=127.0.0.1:8000
[... INFO  portfwd::server] listening on 127.0.0.1:8080 -> 127.0.0.1:8000
[... INFO  portfwd::server] listening on 127.0.0.1:8081 -> 127.0.0.1:8000
```

Run the harness with `--stage listen`.

### Hints

<details>
<summary>Hint 1</summary>

[`TcpListener::local_addr`](https://doc.rust-lang.org/std/net/struct.TcpListener.html#method.local_addr) tells you where you are listening.
</details>

<details>
<summary>Hint 2</summary>

[`TcpListener::bind`](https://doc.rust-lang.org/std/net/struct.TcpListener.html#method.bind) accepts a `(&str, u16)` pair, with the host **without** brackets.
</details>

### Pitfalls

- Ending the program because one `accept` failed. Log it, wait a moment, and carry on. An immediate retry after "too many open files" spins a whole CPU core.

### Go further

`localhost` can mean two addresses. `bind` takes the first that works. What would it take to listen on both?

## Stage 3: Pass the client's bytes to the target (`oneway`)

### Goal

A connection to the forwarder opens a connection to the target, and what the client sends arrives there (**R5**, and **R6** in one direction).

### Concepts

- **Server and client at once.** You have spent nineteen tutorials on one side or the other. A relay is both, per session.
- **A name is several addresses.** [`to_socket_addrs`](https://doc.rust-lang.org/std/net/trait.ToSocketAddrs.html) returns them all. Trying only the first fails on many machines, where `localhost` is `::1` first and the server listens on `127.0.0.1`.
- **A copy loop.** Read some, write all of what you read, repeat until `read` returns 0. Nothing waits for a line, because there may never be one.

Read [Protocol](SPEC.md#protocol) as far as "Framing", and [Connecting to the target](SPEC.md#connecting-to-the-target).

### Steps

1. Look up the target when a session starts, and try each address with [`connect_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.connect_timeout). Use the last error if all fail.
2. Write the copy loop in `relay.rs` over anything that implements `Read` and `Write`, so that you can test it without sockets. Count the bytes; you will want the number in stage 11:

   ```rust,ignore
   pub fn copy<R: std::io::Read, W: std::io::Write>(
       from: &mut R,
       to: &mut W,
       total: &mut u64,
   ) -> std::io::Result<()> {
       todo!()
   }
   ```

3. Give each accepted connection its own thread, which connects and then copies client to target. Close both when the copy ends.
4. Unit test `copy` with a reader that hands out a few bytes at a time and sometimes returns `Interrupted`.

### Check

Terminal 1: `nc -l 127.0.0.1 8000`. Terminal 2: `portfwd run -f 8080=127.0.0.1:8000`. Terminal 3:

```bash
nc 127.0.0.1 8080
```

What you type in terminal 3 appears in terminal 1. Run the harness with `--stage oneway`.

### Hints

<details>
<summary>Hint 1</summary>

[`Write::write_all`](https://doc.rust-lang.org/std/io/trait.Write.html#method.write_all) handles short writes. A bare `write` may send only part of your buffer and tell you so in its return value.
</details>

<details>
<summary>Hint 2</summary>

`&TcpStream` implements both [`Read` and `Write`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#impl-Read-for-%26TcpStream).
</details>

<details>
<summary>Hint 3</summary>

[`std::io::copy`](https://doc.rust-lang.org/std/io/fn.copy.html) exists and works. Writing your own shows you where the counting, the errors and, later, the idle timer must go.
</details>

### Pitfalls

- Connecting to the target inside the accept loop. It works until one target is slow, and then nobody gets in.
- Sending the whole buffer instead of the part that `read` filled.

### Go further

Add a log line at `debug` for each chunk, with its length only. Watch how one large `curl` upload is cut up.

## Stage 4: Copy in both directions (`duplex`)

### Goal

The target's bytes reach the client, at the same time and whoever speaks first (**R6**).

### Concepts

- **Two blocking reads need two threads.** While one thread waits for the client, the target may already be talking.
- **Sharing a socket.** A `TcpStream` can be read in one thread and written in another. You do not need a `Mutex`, and using one would deadlock: the reader would hold it while it waits.
- **Small writes.** By default TCP may hold back a small packet in the hope of more ([Nagle's algorithm](https://www.rfc-editor.org/rfc/rfc9293#section-3.7.4)). A forwarder should not add delay of its own.

### Steps

1. Run a second copy, target to client, at the same time as the first.
2. Wait for **both** before the session ends.
3. Turn Nagle's algorithm off on both sockets with [`set_nodelay`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.set_nodelay).

### Check

As in stage 3, but type in terminals 1 and 3 in any order. Each sees the other. Run the harness with `--stage duplex`.

### Hints

<details>
<summary>Hint 1</summary>

[`std::thread::scope`](https://doc.rust-lang.org/std/thread/fn.scope.html) lets both threads borrow the two streams, with no `Arc` and no `try_clone`.
</details>

<details>
<summary>Hint 2</summary>

The session's own thread can do one of the two copies itself. One extra thread per session is enough.
</details>

### Pitfalls

- Using `scope.spawn`, which panics if the system will not start a thread. [`std::thread::Builder`](https://doc.rust-lang.org/std/thread/struct.Builder.html#method.spawn_scoped) returns an error instead.

### Go further

How many threads does your process have with ten sessions open? `ps -M <pid>` on macOS, or `ps -L <pid>` on Linux, shows them.

## Stage 5: Pass on a half-close (`halfclose`)

### Goal

When one side stops sending, the other side is told, and the opposite direction goes on working (**R7**, **R8**).

### Concepts

- **`read` returning 0 is half an ending.** The other direction may have the whole answer still to come.
- **A forwarder relays the end of a stream just as it relays bytes.** After the last byte comes the `FIN`, on the other side too.
- **Errors are different.** A `FIN` closes one direction on purpose. A failed read or write means the session is broken.

Read [Half-close](SPEC.md#half-close) and [States](SPEC.md#states).

### Steps

1. When a copy finishes because `read` returned 0, shut down the **write** side of the destination with [`shutdown`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.shutdown).
2. When a copy finishes because of an error, shut down **both** directions of **both** sockets. Why does the other thread need that?
3. Let the sockets close when both copies have returned.

### Check

With a target that answers only when its input ends:

```bash
python3 -c 'import socket
s = socket.create_server(("127.0.0.1", 8000))
c, _ = s.accept()
data = c.makefile("rb").read()
c.sendall(b"got %d bytes\n" % len(data))
c.close()'
```

then, through the forwarder (where `nc` needs an option to half-close, as `-N` on some Linux versions, use it):

```console
$ echo hello | nc 127.0.0.1 8080
got 6 bytes
```

Run the harness with `--stage halfclose`.

### Hints

<details>
<summary>Hint 1</summary>

A `read` that is blocked in one thread returns when another thread shuts that socket's read side down.
</details>

<details>
<summary>Hint 2</summary>

`shutdown` can fail with `NotConnected` when the peer has already gone. There is nothing left to do in that case.
</details>

### Pitfalls

- Using `Shutdown::Both` on the first end of stream. The simple tests pass and every request that is followed by a half-close loses its reply.
- Waiting for only one copy, then returning and cutting off the other.

### Go further

A target half-closes and the client never does. What keeps the session open, and what will end it after stage 10?

## Stage 6: Serve many sessions and forwards (`concurrent`)

### Goal

Sessions and forwards run independently of each other (**R11**, **R17**).

### Concepts

- **A thread per session** already gives you this, if nothing in the accept loop can block.
- **What is shared, and what is owned.** Each session owns its sockets. The settings are read by all and changed by none.

### Steps

1. Check that the accept loop does nothing but accept and start a thread.
2. Give each session the forward it belongs to, shared with [`Arc`](https://doc.rust-lang.org/std/sync/struct.Arc.html) or borrowed from a scope that outlives it.
3. If a thread cannot be started, drop that one connection, log it, and continue.

### Check

```bash
portfwd run -f 8080=127.0.0.1:8000 -f 8081=127.0.0.1:9000
```

with a different `nc -l` on each of 8000 and 9000. Run the harness with `--stage concurrent`.

### Hints

<details>
<summary>Hint 1</summary>

Passing each session an `Arc<Forward>` costs one atomic increment and saves you from lifetime puzzles.
</details>

### Pitfalls

- Collecting every `JoinHandle` in a list that only grows. A forwarder may see millions of sessions.

### Go further

Each thread reserves a stack. Look at [`Builder::stack_size`](https://doc.rust-lang.org/std/thread/struct.Builder.html#method.stack_size). How small can yours be, and how would you know?

## Stage 7: Survive failing targets and broken connections (`failures`)

### Goal

A target that refuses, does not answer or does not exist closes that one client and no more. A reset on either side ends the session cleanly (**R9**, **R10**).

### Concepts

- **Errors belong to sessions.** Nothing that happens to one connection should be able to end the program.
- **Silence is the slow failure.** A firewall that drops packets gives no error at all until your timeout does.
- **The client learns little.** A forwarder does not know the protocol, so it can only close the connection. The reason goes in your log.

Read [What TCP tells you](SPEC.md#what-tcp-tells-you).

### Steps

1. On a failed connection, log `connect to TARGET failed:` and the reason, as a warning.
2. Make sure `--connect-timeout` reaches the call, per address.
3. Force each case and watch: nothing listening; a name ending in `.invalid`; a client killed while the target has sent it data.

### Check

With nothing listening on port 8000:

```console
$ nc 127.0.0.1 8080
$
```

and the forwarder logs something like:

```text
connect to 127.0.0.1:8000 failed: Connection refused (os error 61)
```

Start `nc -l 127.0.0.1 8000` and try again: it works. Run the harness with `--stage failures`.

### Hints

<details>
<summary>Hint 1</summary>

To see a timeout without a firewall, connect to an address in `192.0.2.0/24`, reserved for documentation: on most networks nothing answers.
</details>

### Pitfalls

- `?` on a per-connection error in the accept loop, which turns one bad client into the end of the server.
- A lookup that yields no addresses at all. That is a failure too, and needs a message.

### Go further

Should the forwarder remember that a target failed, and refuse at once for a while? Load balancers do; tutorial 51 builds one.

## Stage 8: Move a lot of data to a slow reader (`bulk`)

### Goal

Large transfers arrive whole, even when the receiver is slow, and the forwarder's memory use stays flat (**R12**).

### Concepts

- **Backpressure comes free, if you do not fight it.** When the receiver stops reading, its buffers fill, your `write` blocks, you stop calling `read`, the sender's window closes and the sender stops. No data is lost, and nobody had to do anything.
- **The thing that would break it** is putting a queue without a bound between your reader and your writer.
- **One direction blocked does not block the other**, because each has its own thread.

Read [Backpressure](SPEC.md#backpressure).

### Steps

1. Check the size of your buffer: something between 4 and 64 KiB.
2. Check that there is no `Vec` that grows with the amount transferred, and no unbounded channel.
3. Push a large file through and watch the process's memory.

### Check

```bash
head -c 500000000 /dev/zero | nc 127.0.0.1 8080
```

with `nc -l 127.0.0.1 8000 >/dev/null` as the target. While it runs, `ps -o rss= -p <pid>` of the forwarder should stay at a few megabytes. Run the harness with `--stage bulk`.

### Hints

<details>
<summary>Hint 1</summary>

If you wrote stage 3 as a plain read and `write_all` loop, this stage is likely to pass as it stands. Understanding why is the work.
</details>

### Pitfalls

- A debug build copying slowly is not a bug. Measure with `cargo build --release` if speed matters to you.

### Go further

Try buffers of 1 KiB, 16 KiB and 1 MiB and time the transfer in a release build. Where does it stop mattering?

## Stage 9: Limit the number of sessions (`limit`)

### Goal

No more than `max_connections` sessions exist at once. A client over the limit is closed at once (**R13**).

### Concepts

- **Every session costs** two sockets, two threads and two buffers. Without a limit, whoever connects decides how much you spend.
- **Count, check and take in one step.** Two accept loops share the total limit. If one reads the count and then adds to it, both can pass with one place left.
- **Give it back on every way out**: a failed connect, a reset, a thread that did not start. A permit that returns itself when dropped cannot be forgotten.

Read [Limits on connections](SPEC.md#limits-on-connections).

### Steps

1. In `limit.rs`, make a counter with a maximum, and a guard that holds one place:

   ```rust,ignore
   pub struct Limit { /* your fields */ }
   pub struct Permit { /* your fields */ }

   impl Limit {
       pub fn try_acquire(self: &std::sync::Arc<Self>) -> Option<Permit> {
           todo!()
       }
   }

   impl Drop for Permit {
       fn drop(&mut self) {
           todo!()
       }
   }
   ```

2. Take a permit in the accept loop, **before** starting the session's thread, and move it into the thread.
3. Without one, drop the connection and log `refused PEER: limit of N connections`.
4. Unit test that a dropped permit can be taken again.

### Check

With `--max-connections 1`, open one `nc` through the forwarder, then a second: the second ends at once. Close the first and try again. Run the harness with `--stage limit`.

### Hints

<details>
<summary>Hint 1</summary>

[`AtomicUsize::fetch_update`](https://doc.rust-lang.org/std/sync/atomic/struct.AtomicUsize.html#method.fetch_update) reads, decides and writes as one step. A `Mutex<usize>` does the same job and is just as good here.
</details>

<details>
<summary>Hint 2</summary>

`std::net` has no way to leave a particular client unaccepted. To refuse one, you accept and drop.
</details>

### Pitfalls

- Counting in the session thread: a thousand clients can be accepted before the first has counted itself.
- Releasing when the first direction ends. A half-closed session still holds two sockets.

### Go further

Instead of refusing, stop calling `accept` while full, and let clients wait in the system's queue. What does a client see then, and how long can the queue get?

## Stage 10: Close idle sessions (`idle`)

### Goal

A session with no traffic for `--idle-timeout` seconds is closed. Traffic in either direction counts (**R15**).

### Concepts

- **A limit needs a time limit.** Sixty-four places held by silent connections are as good as a dead server.
- **Idle is a property of the session, not of one direction.** A download sends nothing upwards for minutes. A read timeout alone on each socket would cut it off.
- **So a timed-out read is a question**, not an answer: has *anything* happened on this session lately?

Read [Timing](SPEC.md#timing).

### Steps

1. Keep, for each session, the time of the last byte read from or written to either side. Both threads update it. Why do writes count? Think of a large download to a slow client.
2. Set a read timeout on both sockets. When a read times out, compare with that time: go on reading, or end the session.
3. Set a write timeout too, so that a receiver that has stopped reading cannot hold the session for ever.
4. Treat `0` as no timeouts at all.
5. Record *why* the session ended. Stage 11 prints it.

### Check

```bash
portfwd run -f 8080=127.0.0.1:8000 --idle-timeout 3
```

Connect and wait: both `nc` sessions end after about three seconds. Connect again and type a line every second from one side only: the session stays. Run the harness with `--stage idle`.

### Hints

<details>
<summary>Hint 1</summary>

A timed-out read gives `ErrorKind::WouldBlock` on some systems and `TimedOut` on others. Handle both.
</details>

<details>
<summary>Hint 2</summary>

An [`Instant`](https://doc.rust-lang.org/std/time/struct.Instant.html) cannot go in an atomic, but "milliseconds since the session began" fits an `AtomicU64`.
</details>

<details>
<summary>Hint 3</summary>

How long should a read wait? If it waits the full timeout each time, how late can the close be? Think about waiting only for the time that is left.
</details>

<details>
<summary>Hint 4</summary>

[`set_read_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.set_read_timeout) rejects a zero duration with an error.
</details>

### Pitfalls

- One thread deciding the session is idle and returning, while the other stays blocked. Ending a session always means shutting down both sockets.
- Forgetting a half-closed session, where only one thread is left.
- Treating a failure of `set_read_timeout` as a broken connection. On macOS it fails with "invalid argument" once a socket is finished in **both** directions, even while data is still waiting to be read. A forwarder that gives up there cuts off the end of a reply. Such a socket cannot block a `read` any more, so what should you do?

### Go further

The system has a timer for dead peers too, TCP keepalive ([RFC 9293 section 3.8.4](https://www.rfc-editor.org/rfc/rfc9293#section-3.8.4)). How does it differ from an idle timeout, and why can you not set it with `std`?

## Stage 11: Count bytes and say how sessions end (`report`)

### Goal

Each session that reached its target logs one line: its forward, the client, the bytes each way and why it ended (**R16**).

### Concepts

- **One line per session** is what an operator can search and sum. A line per chunk is noise.
- **Count what was delivered.** Add to the total after the write succeeds.
- **The first cause is the reason.** Once you shut both sockets down, the other thread sees errors and ends of stream that you caused yourself.

### Steps

1. Keep a count per direction, and add it up even when the copy ends in an error.
2. Define the four reasons as an `enum`. Record the first one only.
3. Log `closed NAME PEER: U bytes up, D bytes down, REASON` at `info`, after both threads have finished.

### Check

```console
$ curl -s -o /dev/null http://127.0.0.1:8080/
```

and the forwarder logs a line such as:

```text
closed 1 127.0.0.1:52744: 78 bytes up, 700 bytes down, done
```

Run the harness with `--stage report`.

### Hints

<details>
<summary>Hint 1</summary>

[`OnceLock::set`](https://doc.rust-lang.org/std/sync/struct.OnceLock.html#method.set) keeps the first value and ignores later ones, from any thread.
</details>

### Pitfalls

- Returning a count only on success. Errors are exactly when you want to know how far it got.
- Logging the bytes themselves. They may be passwords.

### Go further

Add the duration of the session and the rate. Which clock must you not use for it?

## Stage 12: Stop cleanly on Ctrl-C (`shutdown`)

### Goal

Ctrl-C stops new connections, gives open sessions `--grace` seconds, closes the rest and exits with status 0 (**R18**).

### Concepts

- **Draining.** Restarting a forwarder should not cut off the download that is nearly done.
- **Waking a blocked thread.** `accept` and `read` do not notice a flag. `read` wakes when its socket is shut down; `accept` needs another trick.
- **A registry of open sessions**, so that one place can reach every socket. Sessions add themselves and remove themselves.

### Steps

1. Install a handler with [`ctrlc`](https://docs.rs/ctrlc) that sets a flag or sends on a channel. Install it **before** you log that you are listening.
2. Make the accept loops stop, and drop the listeners.
3. Wait until no session is left or the grace period passes, whichever comes first.
4. Then shut down every remaining session's sockets, with the reason `shutdown`, and give their threads a moment to log.
5. Return from `main`. A thread still connecting to a silent target ends with the process.

### Check

Open a session through `portfwd run -f 8080=127.0.0.1:8000 --grace 15`, then press Ctrl-C in the forwarder's terminal:

```text
INFO  portfwd::server] shutting down
```

The session still works, a new `nc 127.0.0.1 8080` is refused, and the forwarder exits when you end the session or after fifteen seconds. Run the harness with `--stage shutdown`.

### Hints

<details>
<summary>Hint 1</summary>

[`set_nonblocking`](https://doc.rust-lang.org/std/net/struct.TcpListener.html#method.set_nonblocking) on the listener lets the loop check the flag between attempts, with a short sleep. Another way is to connect to your own port to wake `accept`.
</details>

<details>
<summary>Hint 2</summary>

[`TcpStream::try_clone`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.try_clone) gives the registry its own handle to shut down. Each clone is another file descriptor, open until it is dropped: a clone left in the registry means a connection that never closes. Sharing the streams in an `Arc` avoids the clone.
</details>

<details>
<summary>Hint 3</summary>

To wait for "empty or time's up", see [`Condvar::wait_timeout_while`](https://doc.rust-lang.org/std/sync/struct.Condvar.html#method.wait_timeout_while). Your permits from stage 9 already know when a session ends.
</details>

### Pitfalls

- On macOS a socket accepted from a non-blocking listener is non-blocking too. Call `set_nonblocking(false)` on it, or your reads fail at once.
- Keeping the listeners alive during the grace period. The system goes on completing connections that you will never accept.

### Go further

Make a second Ctrl-C skip the rest of the grace period.

## Stage 13: Read a configuration file (`config`)

### Goal

Settings and forwards come from a TOML file under flags and environment, and each forward can have a limit of its own (**R14**, **R19**).

### Concepts

- **Precedence in one place.** Gather three optional sources, then fill each setting from the first that has it.
- **A list is one setting.** Mixing forwards from the file with forwards from flags would leave no way to remove one.
- **Refuse what you do not understand.** A misspelled key that is silently ignored is a limit that is silently missing.

Read [Configuration](SPEC.md#configuration).

### Steps

1. In `config.rs`, define types for the file with [`serde`](https://serde.rs/derive.html), using [`deny_unknown_fields`](https://serde.rs/container-attrs.html#deny_unknown_fields).
2. Validate everything in the file, even what a flag will override. Then merge.
3. Check names and listen addresses for clashes across the file.
4. Give each forward with `max_connections` its own `Limit`. A session needs a permit from both: take them so that a refusal by one does not leak the other.
5. Unit test the precedence with plain values, without touching the real environment.

### Check

Write this as `portfwd.toml`:

```toml
max_connections = 8

[[forward]]
name = "web"
listen = "8080"
target = "127.0.0.1:8000"
max_connections = 2
```

```console
$ portfwd check --config portfwd.toml
max_connections 8
connect_timeout 10
idle_timeout 600
grace 10
forward web 127.0.0.1:8080 -> 127.0.0.1:8000 max_connections 2
```

Run the harness with `--stage config`, which is every stage.

### Hints

<details>
<summary>Hint 1</summary>

`[[forward]]` in TOML is an array of tables: a `Vec` of a struct in Rust.
</details>

<details>
<summary>Hint 2</summary>

[`Option::or`](https://doc.rust-lang.org/std/option/enum.Option.html#method.or) chains two sources; `unwrap_or` with a constant ends the chain.
</details>

### Pitfalls

- A config error that does not name the file and the key.
- Accepting `max_connections = 0` for one forward, which makes a port that refuses everyone.

### Go further

Reload the file on `SIGHUP`, adding and removing listeners while sessions continue. Which of your shared values would have to become changeable?

## Where next

Before you call it done:

- Read your code for `unwrap`, `expect` and indexing that input could reach.
- Write an integration test in `tests/` that starts a target and your forwarder on port 0 and sends a megabyte through with a half-close.
- Put it in front of something real on your own machine and use it for a day.

Ideas beyond the tutorial: a `ratatui` view of live sessions and their rates, several targets per forward taken in turn, or a `--allow` list of client addresses.
