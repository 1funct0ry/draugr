# 19. SNTP client and server: guide

Ten stages. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R6** refer to it.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new skew
```

```bash
cd skew
```

Add these dependencies to `Cargo.toml`:

```toml
[dependencies]
anyhow = "1.0.105"
clap = { version = "4.6.10", features = ["derive", "env"] }
ctrlc = { version = "3.5.4", features = ["termination"] }
env_logger = "0.11.13"
jiff = "1.1.1"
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
| [`jiff`](https://docs.rs/jiff) | Turning a time into a calendar date for printing. Calendars are not what this tutorial teaches |
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | The configuration file (stage 9) |
| [`ctrlc`](https://docs.rs/ctrlc) | Running your code on Ctrl-C (stage 10) |

Do not add an NTP crate: the packet is the lesson.

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs     parse arguments, set up logging, call the library, choose the exit code
  lib.rs      declares the modules
  packet.rs   the 48 bytes and the timestamps; no I/O
  client.rs   asking, checking and measuring
  server.rs   answering
  config.rs   the configuration file and precedence
```

The `log` lines carry your **crate** name. Keep the package name `skew`, so that they read as in the spec.

To run the harness, stay in the Draugr repository and point it at your binary:

```bash
cargo run -p draugr-harness -- 19 --bin /path/to/skew/target/debug/skew --stage request
```

`--stage` runs every stage up to and including the one named, so earlier work stays checked. Run `cargo build` in your project first.

Run these in your project as you go, not only at the end:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

## Stage 1: Ask a server (`request`)

### Goal

`skew query` sends a request and prints who answered (**R1**, **R2**, **R3**, **R14**).

### Concepts

- **One packet, both ways.** Request and reply share the [48-byte layout](SPEC.md#message-format). Write it down once, as a type that can turn itself into bytes and be read from bytes.
- **Fields smaller than a byte.** The first byte holds three numbers. You take them apart with shifts and masks, and put them together with shifts and `|`. Here is the idea in another setting, a byte that describes a made-up playing card: two bits of suit and four bits of rank.

  ```rust
  fn main() {
      let card: u8 = 0b10_1011;
      let suit = card >> 4;       // 0b10
      let rank = card & 0b1111;   // 0b1011
      assert_eq!((suit << 4) | rank, card);
  }
  ```

- **Big-endian again.** [`u32::from_be_bytes`](https://doc.rust-lang.org/std/primitive.u32.html#method.from_be_bytes) and [`u64::from_be_bytes`](https://doc.rust-lang.org/std/primitive.u64.html#method.from_be_bytes), as in tutorial 04.
- **Timestamps.** Read [Timestamp format](SPEC.md#timestamp-format). The lower half is a binary fraction: what number means half a second?

### Steps

1. Define the command line with `clap`'s derive API: `--help`, `--version`, and a `query` subcommand with `--host` and `--port`.
2. Turn on `env_logger` in `main`, at `info` when `RUST_LOG` is unset.
3. In `packet.rs`, define the timestamp and the packet. These signatures are a starting point:

   ```rust,ignore
   #[derive(Debug, Clone, Copy, PartialEq, Eq)]
   pub struct NtpTimestamp(pub u64);

   impl NtpTimestamp {
       /// From the time elapsed since the Unix epoch.
       pub fn from_unix(since_epoch: Duration) -> Self {
           todo!()
       }
   }

   impl Packet {
       pub fn encode(&self) -> [u8; 48] {
           todo!()
       }

       pub fn parse(bytes: &[u8]) -> Option<Self> {
           todo!()
       }
   }
   ```

4. Unit test the timestamp against the table in the spec, and the packet against the request and reply hex dumps. Do this before touching a socket.
5. In `client.rs`, bind a UDP socket, connect it to the server, send a request with your clock in the transmit timestamp, and receive one datagram.
6. Print the three lines. The reference ID prints differently depending on the stratum.

### Check

`socat` can play a server with a canned reply. Make one:

```bash
printf '2401 00ec 0000 0000 0000 0000 4750 5300 eed8 af10 0000 0000 eed8 af10 0000 0000 eed8 af10 0000 0000 eed8 af10 0000 0000' | xxd -r -p > reply.bin
```

```bash
socat UDP4-RECVFROM:1123,bind=127.0.0.1,fork SYSTEM:'cat reply.bin'
```

```console
$ skew query
server: 127.0.0.1:1123
stratum: 1
refid: GPS
```

Your request is not being checked here, and the canned reply's origin timestamp cannot match it. That is fine until the next stage, where this stand-in stops working, as it should. Stop `socat` with Ctrl-C and run the harness with `--stage request`.

### Hints

<details>
<summary>Hint 1</summary>

[`SystemTime::duration_since`](https://doc.rust-lang.org/std/time/struct.SystemTime.html#method.duration_since) with [`UNIX_EPOCH`](https://doc.rust-lang.org/std/time/constant.UNIX_EPOCH.html) gives the value `from_unix` wants. A clock set before 1970 is an error, not a panic.
</details>

<details>
<summary>Hint 2</summary>

To turn nanoseconds into units of 2⁻³² second, ask how many such units make one second, and do the multiplication in a type wide enough to hold it.
</details>

<details>
<summary>Hint 3</summary>

[`first_chunk`](https://doc.rust-lang.org/std/primitive.slice.html#method.first_chunk) turns the front of a slice into a fixed-size array, or tells you there is not enough.
</details>

### Pitfalls

- Using nanoseconds as the fraction. It is wrong by a factor of about four and never fails loudly.
- A receive buffer of exactly 48 bytes is enough here, since the rest is ignored. On Windows a longer datagram is an error instead, so a larger buffer is kinder.
- Binding an IPv4 socket for an IPv6 server.

### Go further

Capture a request from your system's own time client with `sudo tcpdump -X udp port 123` and decode it by hand.

## Stage 2: Believe nothing (`validate`)

### Goal

Only a genuine, usable reply is accepted; everything else is ignored or reported (**R4**, **R5**, **R6**, **R10**).

### Concepts

- **Anyone can send you a datagram.** A connected socket filters by address, but addresses can be forged. The **origin timestamp** is your protection: only someone who saw your request knows what you put in it.
- **Ignore or fail?** Read the client table under [States](SPEC.md#states). A packet that is not an answer to you must not be able to stop you. A packet that *is* an answer, and says "no", ends the attempt.
- **A deadline, not a read timeout.** A read timeout starts again with every datagram. To bound the whole wait, work from an [`Instant`](https://doc.rust-lang.org/std/time/struct.Instant.html) and give each receive only the time left.

### Steps

1. Add `--timeout`, with its range.
2. Keep T1 after sending. Receive in a loop until a reply passes or the deadline does.
3. Write the checks as a function from a received datagram and T1 to one of three outcomes: ignore it, fail, or accept it. An enum or a `Result<Option<_>, _>` both work. Unit test every row of the table.
4. Define your errors with `thiserror`, and put the server's address in the network ones.

### Check

The canned reply from stage 1 is now refused:

```console
$ skew query --timeout 1
error: timed out waiting for 127.0.0.1:1123
```

Your wording may differ, as long as it says `timed out` and names the server. Run it with `RUST_LOG=debug` if you log why each datagram was ignored. Then run the harness with `--stage validate`.

### Hints

<details>
<summary>Hint 1</summary>

Compare the whole 64 bits of the origin timestamp. There is no need to convert it to a time.
</details>

<details>
<summary>Hint 2</summary>

A timed-out receive has [`ErrorKind`](https://doc.rust-lang.org/std/io/enum.ErrorKind.html) `WouldBlock` on Unix and `TimedOut` on Windows. A read timeout of zero is an error, so handle "no time left" before you set it.
</details>

### Pitfalls

- Testing for unsynchronized before testing for stratum 0. A Kiss-o'-Death usually has LI 3 as well, and you would lose its code.
- Printing a kiss code straight to the terminal: those four bytes come from a stranger.

### Go further

RFC 4330 suggests also refusing a root delay or root dispersion of a second or more. What would that protect you from?

## Stage 3: Measure the offset (`offset`)

### Goal

`query` prints `offset`, `delay` and `time` (**R7**, **R8**, **R9**).

### Concepts

- Read [Offset and delay](SPEC.md#offset-and-delay) and work through the [example](SPEC.md#example-sessions) on paper.
- **Wrapping subtraction.** Timestamps live on a circle: after `ff ff ff ff` comes zero. The difference between two nearby points is still small if you subtract with wrapping and read the result as signed. Here is the same trick on a 12-hour dial shrunk to one byte, the angle from one compass heading to another in 256ths of a turn:

  ```rust
  fn main() {
      let (from, to): (u8, u8) = (250, 4);
      let turn = to.wrapping_sub(from) as i8;
      assert_eq!(turn, 10); // ten steps forward, not 246 back
  }
  ```

- **Two clocks on your own machine.** [`SystemTime`](https://doc.rust-lang.org/std/time/struct.SystemTime.html) is the wall clock: it can be set, and can jump, even backwards. [`Instant`](https://doc.rust-lang.org/std/time/struct.Instant.html) only moves forward. T1 must be a wall clock time, but the time between sending and receiving is best measured with the other one.

### Steps

1. Give your timestamp type a signed difference:

   ```rust,ignore
   impl NtpTimestamp {
       /// Seconds from `earlier` to `self`, as signed 32.32 fixed point.
       pub fn since(self, earlier: Self) -> i64 {
           todo!()
       }
   }
   ```

2. Note T4 as soon as the datagram arrives, before you parse or log anything.
3. Write offset and delay as a pure function of T1 to T4. Test it with the example from the spec, with a server behind you, and with timestamps on both sides of the 2036 wrap.
4. Print the three lines. For `time`, [`jiff::Timestamp`](https://docs.rs/jiff/latest/jiff/struct.Timestamp.html) accepts a number of nanoseconds since the Unix epoch, and its `Display` honors a precision such as `{:.6}`.

### Check

Public servers answer on port 123. One request is all you need:

```console
$ skew query --host pool.ntp.org --port 123
server: 203.0.113.5:123
stratum: 2
refid: 192.0.2.7
offset: -0.004211 s
delay: 0.031870 s
time: 2026-12-25T09:00:00.118204Z
```

Your numbers will differ. If your network blocks NTP you will get a timeout; the harness does not need the internet. Run it with `--stage offset`.

### Hints

<details>
<summary>Hint 1</summary>

T4 = T1 + the [`elapsed`](https://doc.rust-lang.org/std/time/struct.Instant.html#method.elapsed) time of an `Instant` taken when you sent. Then a clock being set in the middle of the exchange cannot produce a nonsense delay.
</details>

<details>
<summary>Hint 2</summary>

The sum of two large `i64` differences can overflow. [`i128`](https://doc.rust-lang.org/std/primitive.i128.html) cannot here.
</details>

<details>
<summary>Hint 3</summary>

A signed 32.32 value divided by 2³² as a floating point number is a count of seconds. The `{:+.6}` format prints a sign.
</details>

### Pitfalls

- Converting each timestamp to seconds since 1900 and then subtracting: the 2036 wrap ruins it, and an `f64` of that size has lost the microseconds.
- Swapping the order in `T3 - T4`. A server ahead of you must give a positive offset.

### Go further

The error in the offset is at most half the delay. Print it. Can you see why from the diagram?

## Stage 4: Cope with loss (`retries`)

### Goal

A lost packet is asked for again, and a refusal is not argued with (**R11**, **R13**).

### Concepts

You built retries in tutorials 04 and 05. One thing is different: each attempt carries a **new** timestamp. A late reply to the first attempt would now describe an exchange whose T1 you have replaced, so it must be ignored, which your origin check already does if you keep the latest T1.

### Steps

1. Add `--retries`.
2. Loop over attempts. Only a timeout leads to another one.
3. Log each retry at `warn` or `debug`.

### Check

A server that receives and never answers, and reports what it gets:

```bash
socat -u -d -d UDP4-RECV:1123,bind=127.0.0.1 /dev/null
```

`skew query --timeout 1` should give up after about three seconds, and `socat` should log three datagrams of 48 bytes. Run the harness with `--stage retries`.

### Hints

<details>
<summary>Hint 1</summary>

If one function does "one exchange: build, send, wait, check", retries are a loop around it, and so is the next stage.
</details>

### Pitfalls

- Building the request once outside the loop.
- Retrying after a Kiss-o'-Death: the server has just asked you to stop.

### Go further

Fill the low bits of the fraction, which your clock cannot resolve, with random bits. [Section 6](https://www.rfc-editor.org/rfc/rfc5905#section-6) asks for this. What does it make harder for an attacker?

## Stage 5: Take several samples (`samples`)

### Goal

`--samples` makes several exchanges and reports the best (**R12**, **R13**).

### Concepts

- **Noise is one-sided.** A packet can be held up but cannot arrive early. The exchange with the smallest delay was disturbed least, so its offset is the best one. NTP's [clock filter](https://www.rfc-editor.org/rfc/rfc5905#section-10) starts from the same idea. Averaging would mix the bad samples in.
- **Partial success.** Three good answers out of four are still an answer.

### Steps

1. Add `--samples` and `--interval`.
2. Collect the successful measurements and pick the one with the smallest delay. [`min_by`](https://doc.rust-lang.org/std/iter/trait.Iterator.html#method.min_by) with [`f64::total_cmp`](https://doc.rust-lang.org/std/primitive.f64.html#method.total_cmp) orders floating point numbers.
3. Stop at a Kiss-o'-Death. Keep what you have.
4. Sleep between samples, not after the last.
5. Print `samples: K of N` when more than one was asked for.

### Check

```console
$ skew query --host pool.ntp.org --port 123 --samples 4
```

It takes about six seconds and ends with `samples: 4 of 4`. Run the harness with `--stage samples`.

### Hints

<details>
<summary>Hint 1</summary>

Keep the last error. If no sample succeeds, it is what you return.
</details>

### Pitfalls

- Sending all the samples at once. That is a burst, which public servers punish.
- Treating one lost sample as failure of the whole command.

### Go further

Also print the spread of the offsets. What does a large one tell you about your network?

## Stage 6: Answer requests (`serve`)

### Goal

`skew serve` replies with its clock, which may be skewed or stopped (**R15**, **R16**, **R17**).

### Concepts

- **One socket, one thread.** A reply takes microseconds and never waits for the client. There is nothing to be concurrent about.
- **[`recv_from`](https://doc.rust-lang.org/std/net/struct.UdpSocket.html#method.recv_from) and [`send_to`](https://doc.rust-lang.org/std/net/struct.UdpSocket.html#method.send_to).** Do not `connect` a server socket.
- **A clock you can replace.** To test a time server you must be able to say what time it is. Ask your own type for "now", and let it be the system clock plus an offset, or a fixed instant.
- **Two timestamps.** Take the receive time the moment a datagram arrives and the transmit time just before you send.

### Steps

1. Add the `serve` subcommand with `--host`, `--port`, `--offset`, `--clock` and `--refid`. Negative values are written `--offset=-5`; give each number a range.
2. Refuse `--clock` together with a non-zero `--offset`, with exit status 2.
3. Define the clock:

   ```rust,ignore
   #[derive(Debug, Clone, Copy)]
   pub enum Clock {
       Skewed { offset_secs: i64 },
       Fixed { unix_secs: i64 },
   }
   ```

4. Separate creating the server from running it, so that a test can bind port 0 and ask which port it got.
5. Build the reply from the request: see [Server reply](SPEC.md#server-reply-mode-4). Make this a function of the request and the times, with no socket, and test it against the hex dump.
6. Log `listening on HOST:PORT`.

### Check

```console
$ skew serve --offset 100
```

and in another terminal `skew query` reports an offset within a few milliseconds of +100. Look at a raw reply too:

```bash
printf '23%094d' 0 | xxd -r -p | socat -t1 - UDP4:127.0.0.1:1123 | xxd
```

That sends `23` followed by 47 zero bytes. Compare what comes back with the field table. Run the harness with `--stage serve`.

### Hints

<details>
<summary>Hint 1</summary>

The origin timestamp is the request's transmit timestamp, copied as a `u64`. Do not convert it.
</details>

<details>
<summary>Hint 2</summary>

A negative `--clock` or a skew into the past means your "now" is signed. Work in seconds since 1900 as `i128` or `i64`, and keep the low 32 bits only at the end, on purpose, with a comment.
</details>

### Pitfalls

- Reading the clock once and serving that value forever.
- A `from_unix` that cannot take a time before 1970, when `--clock` can.

### Go further

Serve `--clock 2500000000`, which is after the 2036 wrap, and query it. Which parts of your program had to be right for the date to come out?

## Stage 7: Handle every request (`server-rules`)

### Goal

The server answers what it should, ignores what it should not, and can admit that it does not know the time (**R18**, **R19**, **R20**).

### Concepts

- **Silence is an answer.** Replying to junk invites abuse. Read the server table under [States](SPEC.md#states).
- **Loops.** A server that answered replies could be made to talk to another server for ever, started by one forged packet. The mode field is what prevents it.
- **Say when you do not know.** A wrong time is worse than none.

### Steps

1. Check length, version and mode before anything else.
2. Answer mode 1 with mode 2.
3. Add `--unsynchronized`.

### Check

```console
$ skew serve --unsynchronized
```

```console
$ skew query
error: kiss-o'-death INIT from 127.0.0.1:1123
```

Run the harness with `--stage server-rules`.

### Hints

<details>
<summary>Hint 1</summary>

A match on the mode that yields `Some(reply_mode)` or `None` holds the whole mode rule.
</details>

### Pitfalls

- Copying your own version number instead of the request's.
- Returning from the receive loop on a bad packet or a failed send, which turns the server off (**R23**).

### Go further

A real server answers a request with a bad MAC with a *crypto-NAK*. Read [section 9.2](https://www.rfc-editor.org/rfc/rfc5905#section-9.2) to see how it differs from a Kiss-o'-Death.

## Stage 8: Push back (`rate-limit`)

### Goal

A client that asks too often is told so (**R21**, **R22**).

### Concepts

- **Key by address, not by port.** A client can use a new port for each request.
- **State from strangers must be bounded.** A table with one entry per source address grows as fast as anyone cares to forge addresses. Decide what happens when it is full.
- **Measure intervals with `Instant`.** Your served clock may be stopped or skewed; the rate limit must not care.

### Steps

1. Add `--min-interval`.
2. Write the limiter as its own type, with the current time passed in, so that a test needs no sleeping:

   ```rust,ignore
   impl RateLimiter {
       /// Whether this address may be answered at `now`. Records it if so.
       pub fn allow(&mut self, address: IpAddr, now: Instant) -> bool {
           todo!()
       }
   }
   ```

3. Unit test the interval and the 1024-entry bound.
4. Send the `RATE` packet when it says no.

### Check

```console
$ skew serve --min-interval 10
```

The first `skew query` succeeds. A second one within ten seconds fails with `kiss-o'-death RATE`. Run the harness with `--stage rate-limit`.

### Hints

<details>
<summary>Hint 1</summary>

[`HashMap::retain`](https://doc.rust-lang.org/std/collections/struct.HashMap.html#method.retain) drops the expired entries. When do you need to call it?
</details>

<details>
<summary>Hint 2</summary>

[`Instant::duration_since`](https://doc.rust-lang.org/std/time/struct.Instant.html#method.duration_since) compares an entry with `now`. Finding the oldest entry by looking at all 1024 is cheap enough here.
</details>

### Pitfalls

- Recording refused requests too. A client that keeps trying would then never be served again.

### Go further

Allow short bursts with a *token bucket*, and compare it with a fixed interval.

## Stage 9: Configuration file (`config`)

### Goal

Settings can come from a flag, the environment or a TOML file, in that order (**R24**).

### Concepts

The same rules as in earlier tutorials: merge first, then validate what you merged.

### Steps

1. Attach environment variable names to your `clap` arguments, and make them `Option<T>` without clap defaults, so that the file can win.
2. Define the file structure with `serde` and reject unknown keys in every table.
3. Write the merge as a pure function and test it.
4. Check file values against the same ranges as the flags, and name the key in the message.
5. Apply the `--clock` and `--offset` conflict after merging.

### Check

```toml
[client]
samples = 2
interval_ms = 100
```

Save it as `skew.toml`; `skew query --config skew.toml` now ends with `samples: 2 of 2`. Run the harness with `--stage config`.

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

- A file value of 0 for `timeout` that slips through because only the flag was range checked.

### Go further

Accept several `--host` values, query each, and report which clock disagrees with the rest. That is the start of NTP's [selection algorithm](https://www.rfc-editor.org/rfc/rfc5905#section-11.2.1).

## Stage 10: Stop cleanly on Ctrl-C (`shutdown`)

### Goal

Ctrl-C stops the server with status 0 (**R25**).

### Concepts

Your loop is blocked in `recv_from`. A shared [`AtomicBool`](https://doc.rust-lang.org/std/sync/atomic/type.AtomicBool.html) only helps if the loop wakes often enough to look at it, which a short [read timeout](https://doc.rust-lang.org/std/net/struct.UdpSocket.html#method.set_read_timeout) arranges.

### Steps

1. Let `main` install the `ctrlc` handler and hand the library the flag.
2. Check it in the loop. A receive timeout is now normal and not worth a log line.
3. Log how many requests you answered, then return.

### Check

```console
$ skew serve
[2026-12-25T09:00:00Z INFO  skew] listening on 127.0.0.1:1123
^C
$ echo $?
0
```

Run the whole suite by leaving out `--stage`.

### Hints

<details>
<summary>Hint 1</summary>

A tenth or a quarter of a second is short enough that nobody notices the wait.
</details>

### Pitfalls

- Testing the flag only when a datagram arrives.

### Go further

Write integration tests in `tests/` that bind port 0, run the server on a background thread and query it with your own client.
