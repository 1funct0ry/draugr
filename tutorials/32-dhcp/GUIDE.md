# 32. DHCP server and test client: guide

Thirteen stages. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R6** refer to it.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new lessor
```

```bash
cd lessor
```

Add these dependencies to `Cargo.toml`:

```toml
[dependencies]
anyhow = "1.0.105"
clap = { version = "4.6.10", features = ["derive", "env"] }
ctrlc = { version = "3.5.4", features = ["termination"] }
env_logger = "0.11.13"
fastrand = "2.5.0"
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
| [`fastrand`](https://docs.rs/fastrand) | Transaction IDs and retransmission jitter. These need to differ, not to be secret |
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | The configuration file (stage 12) |
| [`ctrlc`](https://docs.rs/ctrlc) | Running your code on Ctrl-C (stage 13) |

Do not add a DHCP crate: the message is the lesson.

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs     parse arguments, set up logging, call the library, choose the exit code
  lib.rs      declares the modules
  packet.rs   messages and options; bytes in, bytes out, no I/O
  client.rs   building requests, waiting for replies
  leases.rs   records, the lease file and choosing addresses; no sockets
  server.rs   the receive loop and the answer to each message type
  config.rs   the configuration file and precedence
```

Keep `packet.rs` and `leases.rs` free of sockets. Almost every hard rule in this tutorial lives in them, and you can test them with plain unit tests.

The `log` lines carry your **crate** name. Keep the package name `lessor`.

To run the harness, stay in the Draugr repository and point it at your binary:

```bash
cargo run -p draugr-harness -- 32 --bin /path/to/lessor/target/debug/lessor --stage discover
```

`--stage` runs every stage up to and including the one named, so earlier work stays checked. Run `cargo build` in your project first. In a failure, `00*8` in a test means eight zero bytes, and a wrong message is shown in hex from just before the first byte that differs.

Run these in your project as you go, not only at the end:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

## Stage 1: Send a DHCPDISCOVER (`discover`)

### Goal

`lessor discover` sends one well-formed `DHCPDISCOVER` and waits (**R1**, **R3**).

### Concepts

- **The layout.** Study the [message format](SPEC.md#message-format) and draw the offsets yourself. Most of the 236 bytes are zero in a client message.
- **Big-endian.** [`to_be_bytes`](https://doc.rust-lang.org/std/primitive.u32.html#method.to_be_bytes) on integers, [`Ipv4Addr::octets`](https://doc.rust-lang.org/std/net/struct.Ipv4Addr.html#method.octets) on addresses, which are already in network order.
- **Tagged options.** A code, a length, a value. A reader that meets a code it does not know can still step over it, which is why DHCP has been extended for decades without breaking old programs. See [Options](SPEC.md#options), and note the two codes that have no length.

### Steps

1. Define the command line with `clap`'s derive API. Declare `serve` now, even though it does nothing yet, and give `discover` the [client flags](SPEC.md#client-flags). Parse the MAC address into six bytes with your own type that implements [`FromStr`](https://doc.rust-lang.org/std/str/trait.FromStr.html), so that `clap` rejects a bad one. Have `clap` check the ranges.
2. Turn on `env_logger` in `main`, at `info` when `RUST_LOG` is unset.
3. In `packet.rs`, define a message as a type: the header fields, and the options as a list of code and value. Writing and, later, reading it belong to this type. These signatures are a starting point:

   ```rust,ignore
   pub struct Message {
       // the header fields you need, then:
       pub options: Options,
   }

   impl Message {
       pub fn encode(&self) -> Vec<u8> {
           todo!()
       }

       pub fn parse(datagram: &[u8]) -> Result<Self, ParseError> {
           todo!()
       }
   }
   ```

4. Make `Options` keep its insertion order. The order on the wire is part of the [client's format](SPEC.md#what-the-client-sends).
5. Unit test `encode` against the `DISCOVER` [dump in the spec](SPEC.md#a-first-lease).
6. In `client.rs`, bind a UDP socket to `--bind` and `--bind-port`, send to `--server` and `--port`, and wait `--timeout-ms` for something to arrive. For now, whatever happens next, end with `error: no reply from <address>` and exit code 1.

### Check

In one terminal, catch one datagram and show it:

```bash
socat -u UDP4-RECVFROM:6767,bind=127.0.0.1 - | xxd
```

In another:

```bash
cargo run -q -- discover --hostname laptop --timeout-ms 200 --retries 0
```

The first terminal shows the spec's `DISCOVER`, with your own random bytes at offsets 4 to 7. The client prints `error: no reply from 127.0.0.1:6767`.

### Hints

<details>
<summary>Hint 1</summary>

[`Vec::resize`](https://doc.rust-lang.org/std/vec/struct.Vec.html#method.resize) pads to a length with a byte of your choice. It also shortens, so check which case you are in.
</details>

<details>
<summary>Hint 2</summary>

[`fastrand::u32`](https://docs.rs/fastrand/latest/fastrand/fn.u32.html) takes a range; `..` means all of it.
</details>

### Pitfalls

- Padding before the end option instead of after it.
- Connecting the socket with `connect`. A broadcast reply later comes from an address other than the one you sent to, and a connected socket would discard it.

### Go further

Capture your own computer's DHCP traffic with `sudo tcpdump -n -vv -i <interface> port 67 or port 68` while it reconnects, and match each option to RFC 2132.

## Stage 2: Read the offer (`offer`)

### Goal

`discover` prints the offer it receives, and ignores everything else (**R4**, **R5**, **R8**).

### Concepts

- **Never trust a length.** Every option tells you how long it is, and it may lie. Slices have checked access for this: [`get`](https://doc.rust-lang.org/std/primitive.slice.html#method.get), [`split_first`](https://doc.rust-lang.org/std/primitive.slice.html#method.split_first) and [`split_at_checked`](https://doc.rust-lang.org/std/primitive.slice.html#method.split_at_checked) return `None` instead of panicking.
- **Who can send you a datagram?** Anyone. The `xid` and `chaddr` tell your conversation from another's. See [which replies the client accepts](SPEC.md#which-replies-the-client-accepts).
- **Remote text is hostile.** A domain name with escape sequences in it can rewrite your terminal.

### Steps

1. Write `Message::parse`, following [Reading options](SPEC.md#reading-options), including overload and repeated codes. Give each way of failing its own variant of a `thiserror` error: the server will log them.
2. Unit test it: every example dump, then truncations of a good message at every length. No input may panic it.
3. Write the acceptance rules as a function of the reply and your request. Returning `None` for "not for me" keeps the loop simple.
4. Receive in a loop until a reply is accepted or the deadline passes. The deadline is for the whole wait.
5. Print the reply in the [output order](SPEC.md#output). Turn each option into its printed form in one place; `lease`, `renew` and `inform` will print through it too.

### Check

```bash
cargo run -p draugr-harness -- 32 --bin /path/to/lessor/target/debug/lessor --stage offer
```

A canned reply cannot know your `xid`, so the harness is the stand-in server here. From stage 3 your own server answers.

### Hints

<details>
<summary>Hint 1</summary>

Reading one region of options is one function: bytes in, entries appended. Call it for the options field, then for `file` and `sname` if option 52 says so.
</details>

<details>
<summary>Hint 2</summary>

Joining repeated options is easiest while you collect them: before adding a code, see whether you already hold it.
</details>

<details>
<summary>Hint 3</summary>

An [`Instant`](https://doc.rust-lang.org/std/time/struct.Instant.html) for the deadline and [`saturating_duration_since`](https://doc.rust-lang.org/std/time/struct.Instant.html#method.saturating_duration_since) for the time left. [`set_read_timeout`](https://doc.rust-lang.org/std/net/struct.UdpSocket.html#method.set_read_timeout) rejects a zero duration.
</details>

### Pitfalls

- A read timeout that starts again with every ignored datagram, so a chatty neighbor keeps you waiting for ever.
- Treating a timeout as only [`ErrorKind::TimedOut`](https://doc.rust-lang.org/std/io/enum.ErrorKind.html). On Unix it is `WouldBlock`.

### Go further

Try [`cargo fuzz`](https://rust-fuzz.github.io/book/) on `Message::parse`. It needs a nightly toolchain.

## Stage 3: Answer a DISCOVER (`serve`)

### Goal

`lessor serve` offers an address to anyone who asks (**R2**, **R6**, **R7**, **R8**).

### Concepts

- **A server drops what it does not understand.** On a shared wire, silence is the safe answer. Read [Dropped datagrams](SPEC.md#dropped-datagrams) and [What the server sends](SPEC.md#what-the-server-sends).
- **One thread is enough.** Every request is one datagram and one short answer. There is nobody to wait for.

### Steps

1. Add the `serve` flags you need now: `--host`, `--port`, `--server-id`, `--lease-time`.
2. Bind, log `listening on ...`, and loop on [`recv_from`](https://doc.rust-lang.org/std/net/struct.UdpSocket.html#method.recv_from). A receive or send error is logged; it does not end the loop.
3. Validate the request: everything in the spec's table of dropped datagrams. Think about which checks belong in `parse` (is it a DHCP message?) and which in the server (is it one I accept?).
4. Build the `OFFER`. For now the address is always the first of the default pool, `192.168.50.100`. Reply to the address the request came from.
5. Echo the client identifier if there is one.

### Check

```bash
cargo run -q -- serve
```

In another terminal:

```bash
cargo run -q -- discover
```

```console
address: 192.168.50.100
server: 127.0.0.1
subnet-mask: 255.255.255.0
lease-time: 3600
renew-after: 1800
rebind-after: 3150
```

Your two halves now test each other. They can also share a mistake, which is why the harness compares bytes.

### Hints

<details>
<summary>Hint 1</summary>

To notice a datagram that is too long, the buffer must be able to hold more than the limit. Otherwise UDP cuts it off silently on Unix.
</details>

<details>
<summary>Hint 2</summary>

A constructor such as "a reply to this request, of this type" copies the fields every reply shares, so that no handler can forget one.
</details>

### Pitfalls

- Reading the message type as `options[0]`. Options come in any order.
- Using `?` inside the loop on an error that one bad datagram can cause.

## Stage 4: Send the settings the client asks for (`settings`)

### Goal

The offer carries the router, DNS servers and domain, in the order the client asked for (**R9**, **R10**, **R13**).

### Concepts

- **The parameter request list** is the client saying what it can use. See *Which settings, in which order* under [What the server sends](SPEC.md#what-the-server-sends).
- **Why the mask goes first.** A client that configures a router must already know its subnet to check that the router is on it.

### Steps

1. Add `--subnet-mask`, `--router`, `--dns` and `--domain`. `clap` collects a repeated flag into a `Vec`. Keep all of these in one settings type, separate from the socket flags.
2. Check that the mask is contiguous and the other limits hold, and exit with code 2 if not.
3. Build the settings part of a reply from the request list. Unit test it: empty list, reversed list, duplicates, unknown codes, mask after router.
4. Add the lease time rule with its two limits, and T1 and T2.

### Check

```bash
cargo run -q -- serve --router 192.168.50.1 --dns 192.168.50.1 --dns 1.1.1.1 --domain lab.test
```

```console
$ cargo run -q -- discover
address: 192.168.50.100
server: 127.0.0.1
subnet-mask: 255.255.255.0
router: 192.168.50.1
dns: 192.168.50.1 1.1.1.1
domain: lab.test
lease-time: 3600
renew-after: 1800
rebind-after: 3150
```

### Hints

<details>
<summary>Hint 1</summary>

[`Ipv4Addr::to_bits`](https://doc.rust-lang.org/std/net/struct.Ipv4Addr.html#method.to_bits) gives a `u32`. In a contiguous mask, the count of [`leading_ones`](https://doc.rust-lang.org/std/primitive.u32.html#method.leading_ones) plus the count of [`trailing_zeros`](https://doc.rust-lang.org/std/primitive.u32.html#method.trailing_zeros) says something.
</details>

<details>
<summary>Hint 2</summary>

First turn the request list into the list of codes you will send, then reorder that list if needed, and only then produce values.
</details>

### Pitfalls

- Computing seven eighths as `lease / 8 * 7`, which is wrong for short leases, or `lease * 7 / 8` in a type that overflows for long ones.

## Stage 5: Hand out addresses from the pool (`pool`)

### Goal

Different clients get different addresses, and the same client gets the same one (**R10**, **R11**).

### Concepts

- **Identity.** The option 61 bytes, or else the hardware address. One type with two variants keeps them apart: see [Identifying a client](SPEC.md#identifying-a-client).
- **An offer is a soft reservation.** It stops two clients being offered one address, but it costs nothing if the client never answers. Read [Choosing an address](SPEC.md#choosing-an-address).

### Steps

1. Add `--pool-start`, `--pool-end` and `--offer-time`, and the pool checks.
2. In `leases.rs`, make a type that owns the records (none yet) and the offers. It answers "which address for this client?" without touching a socket.
3. Pass the current time into it instead of reading the clock inside. Then your tests can move time as they like.
4. Implement the choice order, and log `no free address` when there is none.
5. Unit test it with a pool of two or three addresses.

### Check

```bash
cargo run -q -- serve --pool-start 192.168.50.10 --pool-end 192.168.50.11
```

```bash
cargo run -q -- discover
```

```bash
cargo run -q -- discover --mac 02:00:00:00:00:02
```

```bash
cargo run -q -- discover --mac 02:00:00:00:00:03 --timeout-ms 200 --retries 0
```

The first two are offered `.10` and `.11`. The third gets no reply, and the server logs `no free address`.

### Hints

<details>
<summary>Hint 1</summary>

A [`BTreeMap`](https://doc.rust-lang.org/std/collections/struct.BTreeMap.html) from address to what is known about it keeps the records sorted, which the lease file wants anyway.
</details>

<details>
<summary>Hint 2</summary>

`Ipv4Addr` is ordered and converts to `u32` and back, so a pool is a range of integers. [`Iterator::find`](https://doc.rust-lang.org/std/iter/trait.Iterator.html#method.find) over it reads well.
</details>

<details>
<summary>Hint 3</summary>

Drop lapsed offers before you look for a free address. Then "on offer" is simply "in the offer table".
</details>

### Pitfalls

- An offer table keyed by anything a stranger can choose freely and that has no limit. Yours is bounded by the pool: check that it really is.

## Stage 6: Commit a lease with DHCPREQUEST (`request`)

### Goal

The server acknowledges or refuses a request for the offered address (**R12**, **R13**).

### Concepts

- **One message type, four meanings.** Which fields are present says why the client is asking. Study [Handling `DHCPREQUEST`](SPEC.md#handling-dhcprequest); this stage is its first two rows.
- **Enums carry what each case needs.** Decide once which case you have, and give each variant exactly its data:

  ```rust
  enum Knock {
      Delivery { parcel: u32 },
      Visitor { name: String },
  }

  fn answer(knock: Knock) -> String {
      match knock {
          Knock::Delivery { parcel } => format!("sign for {parcel}"),
          Knock::Visitor { name } => format!("hello, {name}"),
      }
  }
  ```

### Steps

1. Write a function from a message to the kind of request it is, or "invalid". Unit test all rows of the table, though only the selecting ones are handled now.
2. Handle selecting: your server identifier or another, free or not.
3. Build the `NAK`, which carries much less than an `ACK`.
4. On an `ACK`, turn the offer into a record with an expiry time, in memory.

### Check

```bash
cargo run -p draugr-harness -- 32 --bin /path/to/lessor/target/debug/lessor --stage request
```

Run your server with `RUST_LOG=debug` beside it when a test fails. A good log line says which message arrived, from whom and what you decided.

### Hints

<details>
<summary>Hint 1</summary>

"Free for this client" is the same question as in stage 5. Ask the same function.
</details>

<details>
<summary>Hint 2</summary>

Store the expiry as a Unix time in seconds: [`SystemTime::duration_since`](https://doc.rust-lang.org/std/time/struct.SystemTime.html#method.duration_since) with [`UNIX_EPOCH`](https://doc.rust-lang.org/std/time/constant.UNIX_EPOCH.html). Read the spec on which way to round.
</details>

### Pitfalls

- Refusing a client that repeats its `REQUEST` because the address is now "taken", by itself. A lost `ACK` makes this an everyday event.

## Stage 7: Keep the leases on disk (`leases`)

### Goal

Leases survive a restart, expire on time, and `lessor leases` shows them (**R11**, **R14**, **R15**).

### Concepts

- **Write before you promise.** Once the client has the `ACK` it uses the address. A server that then forgets may give it to someone else.
- **Atomic replacement.** A crash in the middle of writing must not destroy the old database. See [The lease file](SPEC.md#the-lease-file).

### Steps

1. Give a record a way to print itself as a line and be parsed from one ([`Display`](https://doc.rust-lang.org/std/fmt/trait.Display.html) and `FromStr`). Round-trip test them.
2. Load the file when `serve` starts. Report the line number of a bad line or a duplicate.
3. Save after every change to the records: temporary file, [`write_all`](https://doc.rust-lang.org/std/io/trait.Write.html#method.write_all), [`sync_all`](https://doc.rust-lang.org/std/fs/struct.File.html#method.sync_all), [`rename`](https://doc.rust-lang.org/std/fs/fn.rename.html). Only then send the reply.
4. Add the `leases` command, with the computed `expired` state.
5. Keep the host name from option 12 if it is safe to write into the file.

### Check

```bash
cargo run -p draugr-harness -- 32 --bin /path/to/lessor/target/debug/lessor --stage leases
```

Your client cannot yet send a `REQUEST`, so the harness drives this stage. To see your `leases` command at work yourself, make a file by hand:

```bash
printf '192.168.50.100 mac:02:00:00:00:00:01 bound 4102444800 laptop\n192.168.50.101 id:00616263 released 1 -\n' > demo.leases
```

```console
$ cargo run -q -- leases --lease-file demo.leases
192.168.50.100 mac:02:00:00:00:00:01 bound laptop 2304168304
192.168.50.101 id:00616263 released - 0
```

The last number on the first line is the seconds left until the year 2100, so yours is a little different.

### Hints

<details>
<summary>Hint 1</summary>

[`split(' ')`](https://doc.rust-lang.org/std/primitive.str.html#method.split) and a slice pattern on the collected parts accept exactly five fields and nothing else.
</details>

<details>
<summary>Hint 2</summary>

[`std::fs::read_to_string`](https://doc.rust-lang.org/std/fs/fn.read_to_string.html) returns [`ErrorKind::NotFound`](https://doc.rust-lang.org/std/io/enum.ErrorKind.html#variant.NotFound) for a missing file, which is not an error here.
</details>

<details>
<summary>Hint 3</summary>

A client has at most one record. When you insert one, what else must leave the map?
</details>

### Pitfalls

- A temporary file in `/tmp`. A rename across file systems fails; put it beside the lease file.
- Writing offers to the file.

### Go further

Sync the directory after the rename and find out what that protects against.

## Stage 8: Do all four steps in the client (`lease`)

### Goal

`lessor lease` gets an address and prints it (**R16**, **R18**).

### Concepts

- **One conversation, one `xid`.** And one chosen server: in the second half, answers from other servers are not yours.
- **Exit codes are an interface.** A script must be able to tell "nobody answered" from "I was refused".

### Steps

1. Split the client into "send this request and return the first accepted reply" and the commands built on it. `discover` is one call; `lease` is two.
2. Build the `REQUEST` from the offer.
3. Turn a `NAK` into its own error variant, carrying the text from option 56, made safe to print. Map errors to exit codes in `main`.

### Check

```bash
cargo run -q -- serve --domain lab.test
```

```console
$ cargo run -q -- lease --hostname laptop
address: 192.168.50.100
server: 127.0.0.1
subnet-mask: 255.255.255.0
domain: lab.test
lease-time: 3600
renew-after: 1800
rebind-after: 3150
$ cargo run -q -- leases
192.168.50.100 mac:02:00:00:00:00:01 bound laptop 3601
```

The last number is one more than the lease time because the expiry is rounded up to a whole second.

### Hints

<details>
<summary>Hint 1</summary>

Let the exchange function take the request message and a test for "is this reply acceptable". The two halves of `lease` differ only in those.
</details>

### Pitfalls

- A new `xid` for the `REQUEST`.

## Stage 9: Renew and verify a lease (`renew`)

### Goal

A client can extend its lease, or check it after a reboot (**R12**, **R17**).

### Concepts

- **T1 and T2.** At T1 a real client asks its own server to extend the lease; at T2 it asks any server. Read [section 4.4.5](https://www.rfc-editor.org/rfc/rfc2131#section-4.4.5).
- **Silence is an answer.** A server that knows nothing about a client says nothing, so that two servers on one wire do not contradict each other.

### Steps

1. Add the `renew` and `verify` commands. They differ from the `REQUEST` of `lease` only in which fields are present.
2. Handle the rebooting and renewing cases in the server, in the order the spec gives.
3. Copy `ciaddr` into the `ACK` where the spec says so.

### Check

With the server running and a lease taken:

```bash
cargo run -q -- renew 192.168.50.100
```

```bash
cargo run -q -- verify 10.0.0.5
```

The first prints the lease again. The second prints `server refused: wrong network` and exits with code 3.

```bash
cargo run -q -- verify 192.168.50.100 --mac 02:00:00:00:00:09 --timeout-ms 200 --retries 0
```

No record, so no reply.

### Hints

<details>
<summary>Hint 1</summary>

"Is this address in my subnet?" is two addresses, each masked, then compared.
</details>

### Pitfalls

- Answering `NAK` to every client you do not know.

## Stage 10: Release, decline and inform (`goodbye`)

### Goal

The remaining three message types work at both ends (**R19**, **R20**).

### Concepts

- **Messages nobody answers.** A lost `RELEASE` costs little, because the lease expires anyway. That is the point of leases.
- **Declined addresses.** Someone on the wire holds the address without the server's knowledge, so the server keeps away from it for a day.
- **Inform** is DHCP without the lending.

### Steps

1. Add the three commands and `--server-id`.
2. Handle the three types in the server, with the [conditions](SPEC.md#handling-the-other-messages) under which each is dropped. A release that does not match must change nothing.
3. Save the lease file after a release or decline.

### Check

```console
$ cargo run -q -- release 192.168.50.100
released 192.168.50.100
$ cargo run -q -- leases
192.168.50.100 mac:02:00:00:00:00:01 released - 0
$ cargo run -q -- inform 192.168.50.7
server: 127.0.0.1
subnet-mask: 255.255.255.0
domain: lab.test
```

### Hints

<details>
<summary>Hint 1</summary>

A declined record has no client. What does that make the client field of your record type?
</details>

### Pitfalls

- Letting anyone release anyone's lease: the client, the address and the server must all match.

## Stage 11: Retransmit and give up (`retry`)

### Goal

A lost datagram costs time, not the whole exchange (**R21**).

### Concepts

- **The client carries all the reliability.** The server keeps no timers for it.
- **Backoff and jitter.** Doubling the wait spares a struggling network. The random part stops a roomful of machines, all powered on together, from retrying in step. Read [Timing](SPEC.md#timing).

### Steps

1. Make the schedule of waits its own small function, without the random part, and unit test it including the ceiling.
2. Wrap the receive loop of stage 2 in the retransmission loop. Send the same bytes each time.
3. Add the jitter when you use a wait.

### Check

With no server running:

```bash
RUST_LOG=debug cargo run -q -- lease --timeout-ms 500 --retries 2
```

Three attempts, spaced about 0.5, 1 and 2 seconds, then `error: no reply from 127.0.0.1:6767`.

### Hints

<details>
<summary>Hint 1</summary>

[`std::iter::successors`](https://doc.rust-lang.org/std/iter/fn.successors.html) produces each value from the one before it.
</details>

### Pitfalls

- On Linux, sending to a local port with no listener can make a *connected* UDP socket report `ConnectionRefused` on the next receive. An unconnected one does not.

## Stage 12: Read a configuration file (`config`)

### Goal

Flags, environment, file and defaults work together, and nonsense is rejected (**R22**).

### Concepts

- **Precedence by layers.** Each source gives an `Option` for each setting; [`Option::or`](https://doc.rust-lang.org/std/option/enum.Option.html#method.or) picks the first present. `clap` already merges flags with environment variables, so take the defaults out of `clap` and apply them last.
- **Validate after merging.** A value is just as wrong from a file as from a flag.

### Steps

1. Describe the file with `serde` types. Reject unknown keys with [`deny_unknown_fields`](https://serde.rs/container-attrs.html#deny_unknown_fields). `Ipv4Addr` already deserializes from a string.
2. Merge, then validate everything in one place, naming the key in each message.
3. Give configuration errors exit code 2.

### Check

```bash
printf '[server]\nlease_time = 90\ndns = ["192.168.50.1"]\n' > lessor.toml
```

```bash
cargo run -q -- serve --config lessor.toml
```

```console
$ cargo run -q -- discover
address: 192.168.50.100
server: 127.0.0.1
subnet-mask: 255.255.255.0
dns: 192.168.50.1
lease-time: 90
renew-after: 45
rebind-after: 78
```

### Hints

<details>
<summary>Hint 1</summary>

A flag that is a list is absent when empty, so an empty `Vec` means "look further".
</details>

### Pitfalls

- A `default_value` in `clap`, which makes the flag always present and the file never read.

## Stage 13: Address the replies, and stop cleanly (`deliver`)

### Goal

Replies go where a real client can receive them, and Ctrl-C ends the server with code 0 (**R23**, **R24**).

### Concepts

- **The chicken and the egg.** The client has no address, so what can the server send to? Read [Where the reply goes](SPEC.md#where-the-reply-goes) and [section 4.1](https://www.rfc-editor.org/rfc/rfc2131#section-4.1).
- **Broadcast is opt-in.** A socket must ask for it with [`set_broadcast`](https://doc.rust-lang.org/std/net/struct.UdpSocket.html#method.set_broadcast).

### Steps

1. Add `--client-port`. Write the destination rule as a function of the source, the reply type and `ciaddr`, and unit test all four cases.
2. Turn broadcasting on: in the server always, in the client when the server address is the broadcast address.
3. Install the `ctrlc` handler in `main`, share an [`AtomicBool`](https://doc.rust-lang.org/std/sync/atomic/type.AtomicBool.html) with the server, and give the server's receive a short timeout so that it looks at the flag.
4. Finish: read your logs at `info` and at `debug`, remove any `unwrap` on input paths, and write integration tests in `tests/` that run your server on a thread and your client against it.

### Check

```console
$ cargo run -q -- serve
[2026-12-26T09:00:00Z INFO  lessor] listening on 127.0.0.1:6767
^C
$ echo $?
0
```

Then run the whole suite by leaving out `--stage`.

### Hints

<details>
<summary>Hint 1</summary>

Sending a broadcast from a socket bound to `127.0.0.1` fails on many systems. That is an error to log, not to die of.
</details>

### Pitfalls

- A receive loop that looks at the flag only when a datagram arrives.

### Go further

With two virtual machines on a host-only network that you control, run `sudo lessor serve --host 0.0.0.0 --server-id <its address> --port 67 --client-port 68` on one, and on the other `sudo lessor lease --bind 0.0.0.0 --bind-port 68 --server 255.255.255.255 --port 67 --broadcast --mac <its MAC>`. Turn off the virtual network's own DHCP server first. **Never do this on a network you share with others.** On Linux, [`SO_BINDTODEVICE`](https://man7.org/linux/man-pages/man7/socket.7.html) through [`socket2`](https://docs.rs/socket2) picks the interface.
