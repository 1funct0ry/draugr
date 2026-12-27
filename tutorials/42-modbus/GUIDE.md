# 42. Modbus TCP simulator and client: guide

Twelve stages. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R8** refer to it.

The first six stages build a device that understands every function. The next three make it behave under several clients and give it values that move. The last three build the client.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new sluice
```

```bash
cd sluice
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
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | The configuration file that describes your device |
| [`thiserror`](https://docs.rs/thiserror), [`anyhow`](https://docs.rs/anyhow) | Error types in the library, context in the binary |
| [`log`](https://docs.rs/log), [`env_logger`](https://docs.rs/env_logger) | Diagnostics, on stderr |
| [`ctrlc`](https://docs.rs/ctrlc) | Running your code on Ctrl-C |

Do not add a Modbus crate: it is the lesson.

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs       parse arguments, set up logging, call the library, choose the exit code
  lib.rs        declares the modules
  frame.rs      the MBAP header: reading and writing one ADU
  pdu.rs        requests, responses and exceptions, to and from bytes; no sockets
  model.rs      the four tables; knows nothing about bytes on the wire
  values.rs     i16, u32, f32 and word order, to and from registers
  config.rs     the file, and precedence
  server.rs     listening, connections, eviction, shutdown
  signals.rs    the values that move
  client.rs     one connection, one request at a time; read, write, watch
```

`frame.rs`, `pdu.rs` and `values.rs` are used by **both** the server and the client, and can be tested with byte arrays, without a socket.

Run the harness from the Draugr repository, giving it the path to your program:

```bash
cargo run -p draugr-harness -- 42 --bin /path/to/sluice/target/debug/sluice --stage frame
```

## Stage 1: Read holding registers (`frame`)

### Goal

`sluice serve` listens and answers function `03` from a table of 1000 zeros. (R1, R2, R3, R4)

### Concepts

Modbus is binary. There are no lines and no delimiters: a 7-byte header says how long the message is, and every field after it is at a fixed place. Read [Message format](SPEC.md#message-format) and [Framing](SPEC.md#framing), and decode the annotated example by hand before you write anything.

**Big-endian** means the most significant byte comes first: the number 300 travels as `01 2c`.

The **length** counts the unit identifier and the PDU, so it is one more than the PDU's size. Getting this wrong by one is the classic mistake.

### Steps

1. Define the command line with `clap` derive: a subcommand `serve` with `--listen`. Add `--help` and `--version`.
2. Listen, log the address as SPEC says, and give each connection its own thread. If you cannot listen, report it and exit 1.
3. Write the function that reads one ADU from anything that implements `Read`. It has two different "no more data" outcomes to report: a clean end between messages, and an end in the middle of one.
4. Write the function that builds an ADU from a transaction, a unit and a PDU, and send it with one `write_all`.
5. For now, assume every request is a good function `03`. Build the response from a `Vec<u16>` of 1000 zeros.

A shape to start from:

```rust
pub struct Adu {
    pub transaction: u16,
    pub protocol: u16,
    pub unit: u8,
    pub pdu: Vec<u8>,
}

/// `Ok(None)` means the peer closed between messages.
pub fn read_adu(reader: &mut impl std::io::Read) -> Result<Option<Adu>, FrameError> {
    todo!()
}
```

### Check

Read two registers, and look at the reply in hex:

```bash
printf '\x00\x01\x00\x00\x00\x06\x01\x03\x00\x00\x00\x02' | nc -w 1 127.0.0.1 1502 | xxd
```

```text
00000000: 0001 0000 0007 0103 0400 0000 00         .............
```

`-w 1` makes `nc` give up after a second of quiet; the server keeps the connection open.

```bash
cargo run -p draugr-harness -- 42 --bin /path/to/sluice/target/debug/sluice --stage frame
```

### Hints

<details>
<summary>Hint 1</summary>

[`Read::read_exact`](https://doc.rust-lang.org/std/io/trait.Read.html#method.read_exact) deals with split delivery for you. It cannot tell you whether *zero* bytes or *some* bytes arrived before the end, though. How could you read the first byte differently?
</details>

<details>
<summary>Hint 2</summary>

[`u16::from_be_bytes`](https://doc.rust-lang.org/std/primitive.u16.html#method.from_be_bytes) and `to_be_bytes` convert in both directions. You need nothing else.
</details>

### Pitfalls

- A single `read` call is not a message. It will seem to work on your machine until it does not.
- Writing the header and the PDU with two `write` calls can leave the second one waiting for an acknowledgement. Build the whole ADU first.
- Never use the length field to size a buffer before you have checked its range (stage 7).

### Go further

Write a unit test that feeds `read_adu` a reader returning one byte at a time.

## Stage 2: Say what is wrong (`exceptions`)

### Goal

Bad requests get exception `01`, `03` or `02`, and the connection keeps working. (R8)

### Concepts

An exception is a normal response that says no: the function code with its top bit set, and one byte of reason. It is not a reason to hang up.

The **order of checks** is part of the protocol. Two devices given the same doubly wrong request should give the same answer. Read [Exceptions](SPEC.md#exceptions).

### Steps

1. In `pdu.rs`, turn the PDU bytes into a typed request or an exception code. After this function, the rest of the server never looks at raw bytes.
2. Check the function code, then the PDU's length, then the quantity.
3. Check the addresses where the tables are, not in the parser: the parser does not know how big they are.
4. Unit test with every row of the [error table](SPEC.md#error-and-edge-case-examples) that applies.

```rust
pub enum Exception {
    IllegalFunction,
    IllegalDataAddress,
    IllegalDataValue,
    GatewayTargetFailed,
}

pub enum Request {
    ReadHoldingRegisters { address: u16, quantity: u16 },
    // more variants as you go
}

pub fn parse_request(pdu: &[u8]) -> Result<Request, Exception> {
    todo!()
}
```

### Check

```bash
printf '\x00\x02\x00\x00\x00\x06\x01\x03\x03\xe8\x00\x01' | nc -w 1 127.0.0.1 1502 | xxd
```

```text
00000000: 0002 0000 0003 0183 02                   .........
```

### Hints

<details>
<summary>Hint 1</summary>

Address 65535 with quantity 2 reaches address 65536. What does `u16` addition do with that, in a debug build and in a release build? Do the arithmetic in a wider type.
</details>

<details>
<summary>Hint 2</summary>

[Slice patterns](https://doc.rust-lang.org/reference/patterns.html#slice-patterns) such as `[a, b, rest @ ..]` check a length and name the bytes at once, with no indexing that could panic.
</details>

### Pitfalls

- Indexing `pdu[3]` on a short PDU panics. A network peer chooses how short.
- [`slice::get`](https://doc.rust-lang.org/std/primitive.slice.html#method.get) with a range is the address check and the data access in one.

## Stage 3: Load a device from a file (`config`)

### Goal

A TOML file sets table sizes and starting values, including 32-bit ones. Function `04` reads the input registers. Settings follow the precedence rules. (R4, R13, R24)

### Concepts

The **data model** is four tables, and it is worth a type of its own. Read [Data model](SPEC.md#data-model) and [32-bit values](SPEC.md#32-bit-values).

A 32-bit number has two independent orderings: the bytes within a register, which the protocol fixes, and which register holds the high half, which it does not. Real devices disagree, and a wrong guess gives wildly wrong numbers rather than an error.

### Steps

1. Write `model.rs`: the four tables, built from sizes, with methods that read a range and report a bad one.
2. Write `values.rs`: a number and a word order to one or two registers. You will want the reverse for the client.
3. Define the file's shape with `serde`, refusing unknown keys. Validate everything in [Configuration](SPEC.md#configuration) before you bind.
4. Merge flag, environment, file and default. Keep "not given" (`None`) apart from the default until the very end.
5. Add `--unit`, `--max-connections`, `--idle-timeout` and `--config`. The limits come into force later.
6. Exit 2 for a bad setting. `clap` already does for bad flags.

```rust
pub enum DataType { U16, I16, U32, I32, F32 }
pub enum WordOrder { HighFirst, LowFirst }
```

### Check

Save this as `pump.toml`, then run `sluice serve --config pump.toml`:

```toml
[[init]]
table = "holding"
address = 107
values = [555, 0, 100]

[[init]]
table = "input"
address = 10
type = "f32"
values = [21.5]
```

```bash
printf '\x00\x03\x00\x00\x00\x06\x01\x04\x00\x0a\x00\x02' | nc -w 1 127.0.0.1 1502 | xxd
```

```text
00000000: 0003 0000 0007 0104 0441 ac00 00         .........A...
```

### Hints

<details>
<summary>Hint 1</summary>

A `values` array holds integers for some types and floats for others. Deserialize it as [`toml::Value`](https://docs.rs/toml/latest/toml/value/enum.Value.html) items and convert once you know the type.
</details>

<details>
<summary>Hint 2</summary>

[`f32::to_bits`](https://doc.rust-lang.org/std/primitive.f32.html#method.to_bits) and `from_bits` give you the 32 bits of a float. [`u16::try_from`](https://doc.rust-lang.org/std/convert/trait.TryFrom.html) refuses a value that does not fit, where `as` silently cuts it.
</details>

### Pitfalls

- A `clap` default value would beat the configuration file, because `clap` cannot know the file exists. Leave the option empty instead.
- `#[serde(deny_unknown_fields)]` is needed on every struct, nested ones too.

### Go further

Add an optional `name` to each `init` entry and log the device's map at startup.

## Stage 4: Coils and discrete inputs (`bits`)

### Goal

Functions `01` and `02` work. (R5)

### Concepts

Bits are packed eight to a byte, **lowest bit first**. So the byte you see written `1100 1101` carries its first coil at the right-hand end. Work through the [example](SPEC.md#read-bits-01-read-coils-02-read-discrete-inputs) on paper.

A read need not start on a multiple of eight. Packing is relative to the requested address.

### Steps

1. Store bits as `Vec<bool>`. Packing is a wire concern, so it belongs in `pdu.rs`.
2. Write the packing function and its reverse; you need the reverse in stage 5 and in the client.
3. Unit test with quantities 1, 8, 9 and 16, and a round trip.

```rust
pub fn pack_bits(bits: &[bool]) -> Vec<u8> {
    todo!()
}
```

### Check

Add to `pump.toml`:

```toml
[[init]]
table = "coil"
address = 19
values = [1, 0, 1, 1, 0, 0, 1, 1, 1, 0]
```

```bash
printf '\x00\x04\x00\x00\x00\x06\x01\x01\x00\x13\x00\x0a' | nc -w 1 127.0.0.1 1502 | xxd
```

```text
00000000: 0004 0000 0005 0101 02cd 01              ...........
```

### Hints

<details>
<summary>Hint 1</summary>

[`slice::chunks`](https://doc.rust-lang.org/std/primitive.slice.html#method.chunks) cuts the bits into groups of at most eight. [`u8::div_ceil`](https://doc.rust-lang.org/std/primitive.u8.html#method.div_ceil) rounds a division up.
</details>

### Pitfalls

- A quantity of 2000 gives a byte count of 250. It fits in a `u8`; 2040 bits would not, which is one reason for the limit.

## Stage 5: Write coils and registers (`writes`)

### Goal

Functions `05`, `06`, `0f` and `10` change the tables, for every connection. (R6, R8)

### Concepts

Now threads share data that changes. A **write** of several items should appear all at once: a client reading two registers that hold one 32-bit number must never see half of the old value and half of the new.

A refused request changes **nothing**. Check everything, then act.

### Steps

1. Share the model between connection threads with `Arc` and a lock. Think about how long each request holds it, and why it must not be held while writing to the socket.
2. Add the four request variants. For the multiple writes, check the quantity, the byte count and the number of bytes that are really there.
3. Single writes echo the request; multiple writes echo the address and quantity.

### Check

```bash
printf '\x00\x05\x00\x00\x00\x0b\x01\x10\x00\x01\x00\x02\x04\x00\x0a\x01\x02\x00\x06\x00\x00\x00\x06\x01\x03\x00\x01\x00\x02' | nc -w 1 127.0.0.1 1502 | xxd
```

```text
00000000: 0005 0000 0006 0110 0001 0002 0006 0000  ................
00000010: 0007 0103 0400 0a01 02                   .........
```

That was two requests in one write, and two responses.

### Hints

<details>
<summary>Hint 1</summary>

[`RwLock`](https://doc.rust-lang.org/std/sync/struct.RwLock.html) lets readers overlap; [`Mutex`](https://doc.rust-lang.org/std/sync/struct.Mutex.html) is simpler. With requests this short either is fine. Have one function that takes a request and the locked model and returns the response PDU, and the lock is released when it returns.
</details>

<details>
<summary>Hint 2</summary>

A poisoned lock is an error value, not something to `unwrap`. [`PoisonError::into_inner`](https://doc.rust-lang.org/std/sync/struct.PoisonError.html#method.into_inner) recovers the guard.
</details>

### Pitfalls

- The illegal coil value check comes before the address check.
- `[[u8; 2]]` pairs must be exact: an odd number of data bytes is exception `03`, not a silently shorter write.

## Stage 6: Change and exchange registers (`masks`)

### Goal

Functions `16` and `17` work. (R7)

### Concepts

To set one bit of a register with functions `03` and `06`, a client must read, change and write. Another client can write in between, and its change is lost. **Mask write** does all three inside the server. **Read/write** does the same for "send new set points, give me the current state".

Both are only worth anything if they are atomic.

### Steps

1. Add function `16`. The formula is in the [specification](SPEC.md#16-mask-write-register).
2. Add function `17`. Validate both ranges first, then write, then read, all under one lock.

### Check

```bash
printf '\x00\x06\x00\x00\x00\x08\x01\x16\x00\x04\x00\xf2\x00\x25\x00\x07\x00\x00\x00\x06\x01\x03\x00\x04\x00\x01' | nc -w 1 127.0.0.1 1502 | xxd
```

```text
00000000: 0006 0000 0008 0116 0004 00f2 0025 0007  .............%..
00000010: 0000 0005 0103 0200 05                   .........
```

The register started at 0, so only the OR mask's bits that the AND mask does not keep are set: `0025 AND NOT 00f2` = `0005`.

### Pitfalls

- Taking the lock once to write and again to read lets another client in between.
- The write quantity limit of function `17` is 121, not 123.

## Stage 7: Guard the frame (`framing`)

### Goal

Unit identifiers are checked, foreign and impossible frames are handled, and silent connections are closed. (R2, R9, R10, R11)

### Concepts

With a length-prefixed protocol there are two kinds of bad input. If the length is believable, you can **skip** the message and stay in step. If it is not, you have lost your place in the stream for good, and the only safe move is to close.

A TCP connection can stay open for hours after the other side has vanished. Only a timer of your own finds that out.

### Steps

1. Reject a length outside 2 to 254 as soon as the first six bytes are in.
2. Discard an ADU whose protocol identifier is not 0.
3. Answer `0b` for a unit that is not yours, `0` or `255`, before looking at the function.
4. Set a read timeout of `--idle-timeout`, and a write timeout of 10 seconds.

### Check

A length of 255 gets no reply, and `nc` exits as soon as the server closes:

```bash
printf '\x00\x09\x00\x00\x00\xff' | nc 127.0.0.1 1502 | xxd
```

That prints nothing. Unit 9 on a server running as unit 1:

```bash
printf '\x00\x08\x00\x00\x00\x06\x09\x03\x00\x00\x00\x01' | nc -w 1 127.0.0.1 1502 | xxd
```

```text
00000000: 0008 0000 0003 0983 0b                   .........
```

### Hints

<details>
<summary>Hint 1</summary>

[`TcpStream::set_read_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.set_read_timeout) makes a blocked read return an error. Its [kind](https://doc.rust-lang.org/std/io/enum.ErrorKind.html) is `WouldBlock` or `TimedOut`, depending on the platform.
</details>

### Pitfalls

- A timed-out read in the middle of `read_exact` loses track of how much was read. Here that is fine, because you close; do not try to resume.
- Exit paths matter: log why a connection ended, at `debug` level.

## Stage 8: Many clients, and a clean stop (`connections`)

### Goal

The server keeps at most `--max-connections`, closing the longest-unused one for a newcomer, and stops cleanly on Ctrl-C. (R12, R25)

### Concepts

Small devices have room for only a handful of connections. A crashed operator panel can leave dead ones behind, and if the device refused newcomers, nobody could get in until they timed out. So the Modbus guide says to **close the oldest unused connection** instead.

That means one thread must be able to end a connection another thread is blocked reading.

Every request is a small message with someone waiting, so turn off Nagle's algorithm.

### Steps

1. Keep a shared table of open connections: an id, a handle that can shut the socket down, and when it last completed a request.
2. A connection removes itself when it ends, however it ends.
3. On accept, if the table is full, remove the entry with the oldest time and shut its socket down.
4. Call `set_nodelay` on every connection.
5. On Ctrl-C, stop accepting, shut down the reading side of every connection, wait briefly for their threads, and exit 0.

### Check

```bash
sluice serve --max-connections 1
```

In a second terminal run `nc 127.0.0.1 1502` and leave it. In a third, run the same. The second terminal's `nc` exits.

### Hints

<details>
<summary>Hint 1</summary>

[`TcpStream::try_clone`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.try_clone) gives a second handle to the same socket, and [`shutdown`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.shutdown) through it wakes a blocked read with end of stream.
</details>

<details>
<summary>Hint 2</summary>

`accept` blocks, and Ctrl-C does not interrupt it. Two ways out: make the listener non-blocking and check a flag between short sleeps, or have the Ctrl-C handler connect to your own listener to wake it.
</details>

<details>
<summary>Hint 3</summary>

A small type whose [`Drop`](https://doc.rust-lang.org/std/ops/trait.Drop.html) removes the table entry handles every exit from the connection thread, panics included.
</details>

### Pitfalls

- On some platforms a stream accepted from a non-blocking listener is non-blocking too.
- Do not hold the table's lock while doing anything that can block.

## Stage 9: Values that move (`signals`)

### Goal

Ramps and toggles from the configuration file change registers and bits over time. (R14, R24)

### Concepts

A device is not a database: its sensors change whether or not anyone is looking. A **simulator** is only useful for testing a client if something moves.

Signals are a third writer on your model, next to the clients, and use the same lock.

### Steps

1. Add `[[signal]]` to the configuration, validated as SPEC says.
2. Set each ramp to its `min` before you start listening.
3. Run the signals on their own thread, sleeping until whichever is due next.
4. Make that sleep end early when the server stops.

```rust
pub struct Signal {
    // your fields
}

impl Signal {
    /// Applies one tick to the model.
    pub fn tick(&mut self, model: &mut Model) {
        todo!()
    }
}
```

### Check

Add to `pump.toml`, restart, and run the request twice, a few seconds apart:

```toml
[[signal]]
table = "input"
address = 0
kind = "ramp"
min = 200
max = 260
step = 5
every_ms = 1000
```

```bash
printf '\x00\x09\x00\x00\x00\x06\x01\x04\x00\x00\x00\x01' | nc -w 1 127.0.0.1 1502 | xxd
```

The last two bytes go up by 5 a second, from `00c8` (200) to at most `0104` (260), then start again.

### Hints

<details>
<summary>Hint 1</summary>

[`Receiver::recv_timeout`](https://doc.rust-lang.org/std/sync/mpsc/struct.Receiver.html#method.recv_timeout) is a sleep that a message, or a dropped sender, cuts short.
</details>

<details>
<summary>Hint 2</summary>

Remember when each signal is next due as an [`Instant`](https://doc.rust-lang.org/std/time/struct.Instant.html), and add the period to *that*, not to "now". Otherwise every tick drifts a little later.
</details>

### Pitfalls

- `value + step` can pass 65535.

### Go further

Add a `sine` or `random` signal. Add a `fault` table that makes chosen addresses answer exception `04`, to test how clients cope with a broken sensor.

## Stage 10: The client reads (`read`)

### Goal

`sluice read` prints values from any table, in any type. (R15, R16, R17, R21, R23)

### Concepts

The client is the other half of your codec, with the trust reversed: now the **server** may be wrong, or hostile, or simply a different vendor's idea of the protocol.

The transaction identifier exists so that a late answer to an old question is not taken for the answer to a new one. Discard what you did not ask for, but do not let it reset your clock.

A request can only carry so much, so a long read becomes several. Think about where a 32-bit value may not be cut.

### Steps

1. Add the `read` subcommand. Check arguments before connecting: ranges past 65535, a type on a bit table.
2. In `client.rs`, make a connection type that hands out transaction identifiers and turns one request PDU into one response PDU.
3. Connect with a timeout. Give each response a **deadline**, and recompute the read timeout from what is left before every read.
4. Check the response as R21 lists. Keep "the device said no" (exit 3) apart from "the device talked nonsense" (exit 1) in your error type.
5. Split long reads. Collect every part before printing.
6. Format values with `values.rs`, in reverse.

```rust
pub struct Connection {
    // stream, unit, next transaction, timeout
}

impl Connection {
    pub fn exchange(&mut self, request: &[u8]) -> Result<Vec<u8>, ClientError> {
        todo!()
    }
}
```

### Check

With the server running on `pump.toml`:

```bash
sluice read holding 107 3
```

```text
107 555
108 0
109 100
```

```bash
sluice read input 10 --type f32
```

```text
10 21.5
```

```bash
sluice read holding 5000
```

```text
sluice: exception 02 (illegal data address)
```

### Hints

<details>
<summary>Hint 1</summary>

[`TcpStream::connect_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.connect_timeout) needs a `SocketAddr`; [`ToSocketAddrs`](https://doc.rust-lang.org/std/net/trait.ToSocketAddrs.html) turns `host:port` into a list of them.
</details>

<details>
<summary>Hint 2</summary>

A wrapper around the stream that implements [`Read`](https://doc.rust-lang.org/std/io/trait.Read.html), and sets the timeout from the deadline on each call, lets your `read_adu` work unchanged.
</details>

<details>
<summary>Hint 3</summary>

[`std::process::ExitCode`](https://doc.rust-lang.org/std/process/struct.ExitCode.html) lets `main` return a status without calling `exit`.
</details>

### Pitfalls

- `set_read_timeout(Some(Duration::ZERO))` is an error, not "no waiting".
- `println!` panics if stdout is closed, as in `sluice read holding 0 1000 | head -1`. Use `writeln!` and handle the error it returns.

## Stage 11: The client writes (`write`)

### Goal

`write`, `mask`, `readwrite` and `raw`. (R18, R19, R20, R21)

### Concepts

The command line decides which function to send: one value or several, bits or registers, one register per value or two. The device's echo is your proof that it did what you asked, so compare it.

`raw` sends whatever you type. It is the tool for seeing how a device treats requests that the other subcommands would never make.

### Steps

1. Parse values according to the table and type. Refuse what does not fit, before connecting.
2. Choose between functions `05`, `06`, `0f` and `10`.
3. Check the response against the request.
4. Add `mask`, `readwrite` and `raw`.

### Check

```bash
sluice write holding 10 -- -3.25 80
```

```bash
sluice write holding 20 21.5 --type f32
```

```bash
sluice raw 03 00 14 00 02
```

The first command is refused, because `-3.25` is not a `u16`. The second prints nothing. The third prints:

```text
03 04 41 ac 00 00
```

### Hints

<details>
<summary>Hint 1</summary>

`clap` takes `-2` for a flag. Look at [`allow_negative_numbers`](https://docs.rs/clap/latest/clap/struct.Arg.html#method.allow_negative_numbers).
</details>

<details>
<summary>Hint 2</summary>

[`u16::from_str_radix`](https://doc.rust-lang.org/std/primitive.u16.html#method.from_str_radix) parses the digits after `0x`.
</details>

### Pitfalls

- A 32-bit value takes two registers, so one value means function `10`, and the limit of 123 counts registers.

## Stage 12: Watch a device (`watch`)

### Goal

`sluice watch` polls and prints what changes, survives a dropped connection, and stops on Ctrl-C. (R22)

### Concepts

Modbus has no way for a device to announce a change. Control systems **poll**: ask, wait, ask again, and report differences.

Your own server closes quiet and crowded connections, so a long-running client must expect it, and open a new one. Retrying forever hides real faults, so SPEC allows one retry.

### Steps

1. Reuse the read path, keeping the previous values.
2. Print all of them the first time, then only differences. Flush after each poll.
3. On a lost connection, connect again and repeat the poll once. An exception is an answer, not a lost connection.
4. Make Ctrl-C end the wait between polls at once.

### Check

```bash
sluice watch input 0 --interval 500 --polls 4
```

```text
0 200
0 205
```

Your numbers depend on when you start; a line appears each time the ramp has moved.

### Hints

<details>
<summary>Hint 1</summary>

The same channel trick as the signals: the Ctrl-C handler sends, and the wait between polls is a `recv_timeout`.
</details>

### Pitfalls

- Output to a pipe is buffered. Without a flush, `sluice watch ... | tee log` looks dead.
- A connection you have not written to for a while may look fine until you use it.

### Go further

- Draw the watched values as a live table or sparkline with [`ratatui`](https://ratatui.rs).
- Pipeline the parts of a split read, using the transaction identifiers to put them back in order.
- Add device identification (function `2b` / `0e`).

## You are done

Run the whole harness, then the quality checks in your project:

```bash
cargo run -p draugr-harness -- 42 --bin /path/to/sluice/target/debug/sluice
```

```bash
cargo fmt --check
```

```bash
cargo clippy --all-targets -- -D warnings
```

```bash
cargo test
```
