# 42. Modbus TCP simulator and client: specification

## Scope

You build `sluice`: a simulated industrial device that speaks Modbus TCP, and a client that reads, writes and watches it.

Two documents from the [Modbus Organization](https://www.modbus.org/modbus-specifications) define the protocol:

- *MODBUS Application Protocol Specification V1.1b3*: the data model, the function codes and the exceptions. Called **APP** below.
- *MODBUS Messaging on TCP/IP Implementation Guide V1.0b*: the TCP header and connection handling. Called **TCP** below.

This page restates everything you need. Section numbers are for further reading.

**Implemented** (APP §6):

| Code | Hex | Name |
|---|---|---|
| 1 | `01` | Read Coils |
| 2 | `02` | Read Discrete Inputs |
| 3 | `03` | Read Holding Registers |
| 4 | `04` | Read Input Registers |
| 5 | `05` | Write Single Coil |
| 6 | `06` | Write Single Register |
| 15 | `0f` | Write Multiple Coils |
| 16 | `10` | Write Multiple Registers |
| 22 | `16` | Mask Write Register |
| 23 | `17` | Read/Write Multiple Registers |

Exception codes `01`, `02`, `03` and `0b` (APP §7).

**Left out:** the serial-line functions (7, 8, 11, 12, 17), file records (20, 21), FIFO queue (24) and device identification (43); exception `04`, which a simulator with its tables in memory has no honest reason to send, and `05`, `06`, `08` and `0a`; serial Modbus (RTU and ASCII); acting as a gateway; Modbus Security over TLS; and the priority connection pool and address access control of TCP §4.2.

> **Modbus has no authentication and no encryption.** Anyone who can reach the port can switch every output. Keep `sluice` on `127.0.0.1`. Point the client only at your own simulator, or at equipment you are explicitly authorised to test: a write to real equipment moves real things.

## Command line

```text
sluice serve     [--listen <ADDR>] [--unit <N>] [--max-connections <N>]
                 [--idle-timeout <SECS>] [--config <FILE>]

sluice read      <TABLE> <ADDRESS> [COUNT] [--type <T>] [--word-order <O>]
sluice write     <coil|holding> <ADDRESS> <VALUE>... [--type <T>] [--word-order <O>]
sluice mask      <ADDRESS> <AND> <OR>
sluice readwrite <READ_ADDRESS> <READ_COUNT> <WRITE_ADDRESS> <VALUE>...
sluice raw       <BYTE>...
sluice watch     <TABLE> <ADDRESS> [COUNT] [--type <T>] [--word-order <O>]
                 [--interval <MS>] [--polls <N>]

Every client subcommand also takes:
                 [--server <ADDR>] [--unit <N>] [--timeout <SECS>] [--config <FILE>]
```

`TABLE` is `coil`, `discrete`, `holding` or `input`. `coils` is accepted for `coil`.

| Flag | Default | Allowed | Meaning |
|---|---|---|---|
| `--listen` | `127.0.0.1:1502` | host and port | Where the server listens |
| `--server` | `127.0.0.1:1502` | host and port | Where the client connects |
| `--unit` | `1` | server: 1 to 247; client: 0 to 255 | Unit identifier |
| `--max-connections` | `16` | 1 to 1000 | Connections kept open at once |
| `--idle-timeout` | `60` | 1 to 3600 | Seconds of silence before the server closes a connection |
| `--timeout` | `3` | 1 to 3600 | Seconds the client waits to connect, and for each response |
| `--type` | `u16` | `u16`, `i16`, `u32`, `i32`, `f32` | How registers are read as numbers |
| `--word-order` | `high-first` | `high-first`, `low-first` | Which register of a 32-bit value comes first |
| `--interval` | `1000` | 10 to 3600000 | Milliseconds between polls |
| `--polls` | until Ctrl-C | 1 or more | Stop after this many polls |

`sluice --help`, `sluice --version` and `sluice <subcommand> --help` work and exit 0.

`ADDRESS` is the **protocol address**, 0 to 65535, exactly as it is sent. `AND`, `OR` and register values of type `u16` may be written in decimal or as hex with `0x`. Values may be negative for `i16`, `i32` and `f32`. Bit values are `0` or `1`. `BYTE` is two hex digits.

`--type` and `--word-order` apply to the `holding` and `input` tables only. Giving either of them with a bit table is a usage error.

## Configuration

`--config <FILE>` (or `SLUICE_CONFIG`) names a TOML file. No file is read unless one is named. All keys are optional. Unknown keys are an error. One file serves both sides: the server ignores `server` and `timeout`; the client ignores `listen`, `max_connections`, `idle_timeout`, `sizes`, `init` and `signal`, but their names and types are still checked.

```toml
listen = "127.0.0.1:1502"
server = "127.0.0.1:1502"
unit = 1
max_connections = 16
idle_timeout = 60
timeout = 3

# How many addresses each table has: 0 to 65536. Default 1000.
[sizes]
coils = 1000
discrete_inputs = 1000
holding_registers = 1000
input_registers = 1000

# Starting values. Everything not listed starts at 0.
[[init]]
table = "holding"
address = 107
values = [555, 0, 100]

[[init]]
table = "input"
address = 20
type = "f32"             # default "u16"
word_order = "low-first" # default "high-first"
values = [21.5]

[[init]]
table = "coil"
address = 0
values = [1, 0, 1, 1]

# Values that change by themselves, as a sensor would.
[[signal]]
table = "input"          # "input" or "holding" for a ramp
address = 0
kind = "ramp"
min = 200                # 0 to 65535
max = 260                # min to 65535
step = 5                 # 1 to 65535
every_ms = 500           # 10 to 3600000

[[signal]]
table = "discrete"       # "discrete" or "coil" for a toggle
address = 0
kind = "toggle"
every_ms = 2000
```

`unit` in a file is checked against the range of the side that reads it.

The keys `listen`, `server`, `unit`, `max_connections`, `idle_timeout` and `timeout` can also be set by environment variables: `SLUICE_` followed by the key in capitals, such as `SLUICE_LISTEN`.

Precedence, highest first: **flag, environment variable, configuration file, default**.

An `init` or `signal` entry that reaches past the end of its table, a `type` on a bit table, a value that does not fit its type, or a signal of the wrong kind for its table is a configuration error. Later `init` entries overwrite earlier ones.

A **ramp** register holds `min` when the server starts. Every `every_ms` it goes up by `step`; if the result would be above `max`, it becomes `min` again. A **toggle** bit keeps its starting value when the server starts and flips every `every_ms`. A client may write a signal's holding register or coil: the ramp's next tick overwrites it with the ramp's own next value, and a toggle's next tick flips whatever is there.

## Protocol

### Overview

Modbus is request and response. The **client** (in older texts, the master) connects over TCP and sends a request. The **server** (the device, once called the slave) answers it. The server never speaks first.

The registered port is **502** (TCP §4.2.1). Ports below 1024 usually need privileges, so `sluice` defaults to **1502**.

A connection carries any number of requests. Neither side has a goodbye message: either may close the TCP connection.

### Data model

A device holds four separate **tables** (APP §4.3):

| Table | Item | Over the network |
|---|---|---|
| Coils | 1 bit | read and write |
| Discrete inputs | 1 bit | read only |
| Holding registers | 16 bits | read and write |
| Input registers | 16 bits | read only |

A **coil** is named after a relay coil: an output you switch. A **discrete input** is an on/off sensor. A **holding register** is a setting you change; an **input register** is a measurement.

Each table has its own addresses, starting at 0. Holding register 5 and input register 5 are unrelated. "Read only" describes the protocol: the device itself changes its inputs.

Many manuals number items from 1, and prefix the table: `40001` means holding register number 1, which travels as **address 0** (APP §4.4). `sluice` always uses the address that travels.

### Message format

Every message is an **ADU** (application data unit): a 7-byte **MBAP header** followed by a **PDU** (protocol data unit). All multi-byte integers are big-endian (APP §4.2, TCP §3.1.3).

```text
 0             2             4             6      7        8
 +------+------+------+------+------+------+------+--------+---------------+
 | transaction |  protocol   |   length    | unit | func.  | data ...      |
 +------+------+------+------+------+------+------+--------+---------------+
 |<------------------- MBAP header ---------------->|<------- PDU -------->|
```

| Offset | Size | Field | Values |
|---|---|---|---|
| 0 | 2 | Transaction identifier | Chosen by the client. The server copies it into the response |
| 2 | 2 | Protocol identifier | `0` means Modbus |
| 4 | 2 | Length | Number of bytes **after** this field: the unit identifier plus the PDU. 2 to 254 |
| 6 | 1 | Unit identifier | Which device behind this address. Copied into the response |
| 7 | 1 | Function code | 1 to 127 in a request |
| 8 | 0 to 252 | Data | Depends on the function code |

A PDU is at most 253 bytes, so an ADU is at most 260 (APP §4.1).

An annotated request for holding registers 107 to 109:

```text
00 01   transaction 1
00 00   protocol: Modbus
00 06   6 bytes follow
01      unit 1
03      function: read holding registers
00 6b   starting address 107
00 03   quantity 3
```

and its response:

```text
00 01   transaction 1, copied
00 00   protocol: Modbus
00 09   9 bytes follow
01      unit 1, copied
03      function: read holding registers
06      byte count
02 2b   register 107 = 555
00 00   register 108 = 0
00 64   register 109 = 100
```

### Framing

The length field is the only thing that says where an ADU ends. Read the first 6 bytes, then exactly `length` more. TCP may deliver one ADU in several pieces, or several ADUs in one piece.

- A length **below 2 or above 254** cannot belong to a Modbus message. There is no way to find the next one, so close the connection without replying. Do this as soon as the 6 bytes are in; do not wait for the body. If bytes you never read are still waiting, the peer may see a connection reset instead of a clean end; either is a close.
- A protocol identifier **other than 0** with a good length: read the whole ADU, **discard it** without a reply, and carry on (TCP §4.4.2.2).
- A connection that ends partway through an ADU: ignore the fragment.

The server writes each response with a single write. TCP §4.2.1 advises one ADU per TCP segment; receivers must not rely on it.

### Unit identifier

On a serial line many devices share one wire, and each has a number from 1 to 247. A gateway between TCP and a serial line uses the unit identifier to pick the device. A device reached directly over TCP does not need it: clients should then send 255, and 0 is also accepted (TCP §4.4.1.2).

The `sluice` server answers requests for its own `--unit`, for `0` and for `255`. A request for any other unit gets exception `0b` (gateway target device failed to respond), whatever its function code.

### Functions

Each request and response below is a **PDU**. `u16` is a 2-byte big-endian number.

#### Read bits: `01` Read Coils, `02` Read Discrete Inputs

```text
request   01 | address u16 | quantity u16          quantity 1 to 2000
response  01 | byte count u8 | bits
```

The byte count is the quantity divided by 8, rounded up. The bit at the starting address is the **lowest** bit of the first byte; the ninth is the lowest bit of the second byte. Unused high bits of the last byte are 0.

```text
C: 01 00 13 00 13            coils 19 to 37
S: 01 03 cd 6b 05
```

`cd` is `1100 1101`: coil 19 is on (bit 0), 20 off, 21 on, 22 on, 23 off, 24 off, 25 on, 26 on.

```text
C: 02 00 c4 00 16            discrete inputs 196 to 217
S: 02 03 ac db 35
```

#### Read registers: `03` Read Holding Registers, `04` Read Input Registers

```text
request   03 | address u16 | quantity u16          quantity 1 to 125
response  03 | byte count u8 | register u16 ...     byte count = 2 * quantity
```

```text
C: 03 00 6b 00 03            holding registers 107 to 109
S: 03 06 02 2b 00 00 00 64

C: 04 00 08 00 01            input register 8
S: 04 02 00 0a
```

#### `05` Write Single Coil

```text
request   05 | address u16 | value u16             ff00 = on, 0000 = off
response  the request, unchanged
```

Any other value is illegal and changes nothing.

```text
C: 05 00 ac ff 00            coil 172 on
S: 05 00 ac ff 00
```

#### `06` Write Single Register

```text
request   06 | address u16 | value u16
response  the request, unchanged
```

```text
C: 06 00 01 00 03            holding register 1 = 3
S: 06 00 01 00 03
```

#### `0f` Write Multiple Coils

```text
request   0f | address u16 | quantity u16 | byte count u8 | bits
response  0f | address u16 | quantity u16
```

Quantity 1 to 1968 (`07b0`). Bits are packed as in a read, and the byte count is the quantity divided by 8, rounded up. Ignore the unused bits of the last byte.

```text
C: 0f 00 13 00 0a 02 cd 01   10 coils from 19
S: 0f 00 13 00 0a
```

#### `10` Write Multiple Registers

```text
request   10 | address u16 | quantity u16 | byte count u8 | register u16 ...
response  10 | address u16 | quantity u16
```

Quantity 1 to 123 (`007b`); byte count twice the quantity.

```text
C: 10 00 01 00 02 04 00 0a 01 02     registers 1 and 2 = 10, 258
S: 10 00 01 00 02
```

#### `16` Mask Write Register

```text
request   16 | address u16 | and mask u16 | or mask u16
response  the request, unchanged
```

Changes chosen bits of one holding register in a single step:

```text
result = (current AND and_mask) OR (or_mask AND (NOT and_mask))
```

Where the AND mask has a 1, the old bit stays; where it has a 0, the bit comes from the OR mask. With the register at `0012`:

```text
C: 16 00 04 00 f2 00 25      and = 00f2, or = 0025
S: 16 00 04 00 f2 00 25      register 4 is now 0017
```

#### `17` Read/Write Multiple Registers

```text
request   17 | read address u16 | read quantity u16
             | write address u16 | write quantity u16 | byte count u8 | register u16 ...
response  17 | byte count u8 | register u16 ...          the registers read
```

Read quantity 1 to 125; write quantity 1 to 121 (`0079`); byte count twice the write quantity. **The write happens first**, so a read that overlaps it sees the new values.

```text
C: 17 00 03 00 06 00 0e 00 03 06 00 ff 00 ff 00 ff
                             read 6 from 3, write 3 values from 14
S: 17 0c 00 fe 0a cd 00 01 00 03 00 0d 00 ff
```

### Exceptions

A request the server cannot carry out gets an **exception response** (APP §7): the function code with its top bit set, then one byte of exception code.

```text
C: 01 04 a1 00 01            coil 1185, in a table of 1000
S: 81 02
```

| Code | Name | `sluice` sends it when |
|---|---|---|
| `01` | Illegal function | The function code is not in the table under [Scope](#scope) |
| `02` | Illegal data address | Any address the request touches is at or past the end of its table |
| `03` | Illegal data value | A quantity is out of range, a byte count is wrong, a coil value is not `0000` or `ff00`, or the PDU is longer or shorter than its fields require |
| `0b` | Gateway target device failed to respond | The unit identifier is not one the server answers |

The checks run **in this order, and the first failure wins** (APP §6, the state diagram of each function):

1. unit identifier (`0b`)
2. function code (`01`)
3. PDU length, quantities, byte counts and coil value (`03`)
4. addresses (`02`)

A request that gets an exception **changes nothing**. For function `17`, both the read range and the write range are checked before anything is written.

A function code of 128 or more, or 0, is simply unsupported. The response's function code is the request's with the top bit set, so `83` is answered with `83 01`, and `00` with `80 01`.

### 32-bit values

Registers are 16 bits. Devices store larger numbers in two neighbouring registers, and the protocol does not say which comes first. Both conventions are common, so your client must let you choose.

`f32` is IEEE 754 single precision. 21.5 is `41ac 0000`:

| `--word-order` | register at `n` | register at `n + 1` |
|---|---|---|
| `high-first` | `41ac` | `0000` |
| `low-first` | `0000` | `41ac` |

Within one register the high byte always comes first. `i16` and `i32` are two's complement.

### States

The server keeps no session state. Every request stands alone, and requests on one connection are answered **in the order they arrive**. Only the tables persist, and all connections share them.

A client may send several requests before reading any response, and tells them apart by transaction identifier (TCP §4.2.1).

### Timing

There are no keepalive messages and no retransmissions: TCP handles loss. The protocol sets no response time (TCP §4.4.1.4), so the limits are yours:

- The server closes a connection that sends no bytes for `--idle-timeout` seconds, even partway through a request.
- The client allows `--timeout` seconds to connect, and `--timeout` seconds from sending a request to receiving **its** response. Unrelated messages do not extend the deadline.

Both sides set `TCP_NODELAY`, because every message is small and someone is waiting for it (TCP §4.3.2).

### Example session

`C:` is the client, `S:` the server. Bytes in hex; spaces group the fields `transaction protocol length unit | PDU`.

```text
(client connects to 127.0.0.1:1502)
C: 0001 0000 0006 01 | 06 0001 0003           write 3 to holding register 1
S: 0001 0000 0006 01 | 06 0001 0003
C: 0002 0000 0006 01 | 03 0000 0002           read holding registers 0 and 1
S: 0002 0000 0007 01 | 03 04 0000 0003
C: 0003 0000 0006 01 | 05 00ac ff00           coil 172 on
S: 0003 0000 0006 01 | 05 00ac ff00
C: 0004 0000 0006 01 | 01 00ac 0001           read coil 172
S: 0004 0000 0004 01 | 01 01 01
C: 0005 0000 0006 01 | 04 03e8 0001           input register 1000: past the end
S: 0005 0000 0003 01 | 84 02
(client closes)
```

### Error and edge-case examples

Whole ADUs.

| Case | Sent | Server does |
|---|---|---|
| Unsupported function 7 | `0001 0000 0002 01 07` | replies `0001 0000 0003 01 87 01` |
| Quantity 0 | `0002 0000 0006 01 03 0000 0000` | replies `0002 0000 0003 01 83 03` |
| 126 registers | `0003 0000 0006 01 03 0000 007e` | replies `0003 0000 0003 01 83 03` |
| Truncated PDU | `0004 0000 0004 01 03 0000` | replies `0004 0000 0003 01 83 03` |
| Bad quantity **and** address | `0005 0000 0006 01 03 ffff 0000` | replies `0005 0000 0003 01 83 03` |
| Unit 9 on a server with `--unit 1` | `0006 0000 0006 09 03 0000 0001` | replies `0006 0000 0003 09 83 0b` |
| Protocol identifier 1 | `0007 0001 0006 01 03 0000 0001` | nothing; the connection stays open |
| Length 1 | `0008 0000 0001 01` | closes |
| Length 255 | `0009 0000 00ff` | closes |

**Split delivery.** `00 01 00 00 00`, a pause, then `06 01 03 00 00 00 01` is one request and gets one response.

**Several in one read.** Two ADUs written together get two responses, in order.

## Behavior

### Server

- **R1** `serve` listens on `--listen`, logs `listening on <address>` to stderr once it accepts connections, and serves connections independently. A silent connection does not delay others.
- **R2** ADUs are framed by the length field, as in [Framing](#framing): split and joined delivery work, and responses come in request order.
- **R3** The response copies the transaction and unit identifiers and carries a correct length.
- **R4** Functions `03` and `04` read the holding and input register tables.
- **R5** Functions `01` and `02` read coils and discrete inputs, packed as described, with unused bits zero.
- **R6** Functions `05`, `06`, `0f` and `10` write, respond as described, and the new values are visible to every connection.
- **R7** Functions `16` and `17` behave as described; `17` writes before it reads.
- **R8** Exceptions `01`, `02` and `03` are sent as described and in the stated order, and the connection stays usable. A request that gets an exception changes nothing.
- **R9** The server answers its `--unit`, `0` and `255`; other units get `0b`.
- **R10** An ADU with a protocol identifier other than 0 is discarded. A length below 2 or above 254 closes the connection.
- **R11** A connection that sends nothing for `--idle-timeout` seconds is closed.
- **R12** When a new connection would exceed `--max-connections`, the server closes the connection that has gone longest without completing a request (counting from when it connected if it never has), and serves the new one (TCP §4.2.1).
- **R13** Table sizes and starting values come from the configuration file, including 32-bit values in either word order.
- **R14** Signals change their register or bit as described under [Configuration](#configuration).

### Client

- **R15** Every client subcommand uses one connection (`watch` may replace it, R22). The first request a process sends has transaction identifier 1, and each later one the next number, wrapping from 65535 to 0.
- **R16** `read` prints one line per value, `<address> <value>`, where `<address>` is the value's first address. Bits print as `0` or `1`. `f32` prints as Rust's `{}` formats it. `COUNT` counts values, so a 32-bit type reads two registers for each.
- **R17** A read too large for one request is split into several, sent one after another, each as large as possible without splitting a value: 2000 bits, 125 registers, or 124 registers for a 32-bit type.
- **R18** `write` sends one request: `05` or `06` for one bit or one 16-bit value, otherwise `0f` or `10`. It prints nothing on success. More than 1968 bits or 123 registers is a usage error.
- **R19** `mask` sends function `16` and prints nothing. `readwrite` sends function `17` with `u16` values and prints the registers read, as `read` does.
- **R20** `raw` sends the given bytes as a PDU (1 to 253 of them) and prints the response PDU as lower-case hex pairs separated by spaces. An exception response is printed the same way, and the exit status is 3.
- **R21** A response must match its request. A message with a different transaction identifier is discarded. One with the right identifier but a protocol identifier other than 0, a different unit, a length outside 2 to 254, a function code other than the request's or its exception form, or data that does not fit the request (a wrong byte count or length, or a write echo that differs) is a failure. So are a timeout and an early close. Except for `raw`, which only checks the header and the function code, all of this applies.
- **R22** `watch` reads the values every `--interval` milliseconds. The first poll prints every value as `read` does; later polls print only the lines whose value changed. Output is flushed after each poll. After `--polls` polls, or on Ctrl-C, it exits 0. If the server has closed the connection, `watch` connects again and repeats that poll, once; if the repeat also fails, it exits 1.

### Errors, configuration and shutdown

- **R23** An exception response prints `sluice: exception <code> (<name>)` to stderr, with the code as two hex digits and the name in lower case, such as `sluice: exception 02 (illegal data address)`, and exits 3. An unknown code has the name `unknown`. Nothing is printed to stdout for a `read` that gets an exception, even if earlier parts of a split read succeeded.
- **R24** Settings come from flags, environment, file and defaults, in that order of precedence. A bad value, an unknown key, an unreadable file, or an address range that runs past 65535 is reported on stderr with exit 2, before anything is bound or connected.
- **R25** On Ctrl-C the server stops accepting, finishes the response it is writing, closes its connections and exits 0.

## Limits and timeouts

| Limit | Value |
|---|---|
| ADU | 260 bytes |
| Connections | `--max-connections`, 16 |
| Table size | 65536 |
| Server idle time | `--idle-timeout`, 60 s |
| Server write stall | 10 s |
| Client connect and response | `--timeout`, 3 s |

## Errors and exit codes

| Code | Meaning |
|---|---|
| 0 | Success; a server or `watch` stopped by Ctrl-C |
| 1 | Runtime failure: cannot bind or connect, timeout, lost connection, bad response |
| 2 | Usage or configuration error |
| 3 | The server answered with an exception |

Errors and logs go to stderr. Stdout holds only results.

## Acceptance criteria

- The harness passes every stage.
- Another Modbus TCP client, pointed at your server, reads and writes the values you expect.
- No bytes from the network can make the server or the client panic.
- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test` are clean.
