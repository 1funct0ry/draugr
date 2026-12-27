# 43. SNMP agent and manager: guide

Twelve stages. Stages 1 to 3 teach your program to read BER, stages 4 to 8 make the agent, stages 9 and 10 the manager, stage 11 adds notifications and stage 12 finishes the program. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R15** refer to it.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new ratatosk
```

```bash
cd ratatosk
```

Add these dependencies to `Cargo.toml`:

```toml
[dependencies]
anyhow = "1.0.105"
clap = { version = "4.6.10", features = ["derive", "env"] }
ctrlc = { version = "3.5.4", features = ["termination"] }
env_logger = "0.11.13"
getrandom = "0.4.4"
log = "0.4.35"
serde = { version = "1.0.230", features = ["derive"] }
thiserror = "2.0.24"
toml = "1.2.3"
```

| Crate | Why |
|---|---|
| [`clap`](https://docs.rs/clap) | Command line parsing |
| [`thiserror`](https://docs.rs/thiserror), [`anyhow`](https://docs.rs/anyhow) | Library errors, and context in the binary |
| [`log`](https://docs.rs/log), [`env_logger`](https://docs.rs/env_logger) | Diagnostics on stderr |
| [`getrandom`](https://docs.rs/getrandom) | Request-ids (stage 9) |
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | The configuration file |
| [`ctrlc`](https://docs.rs/ctrlc) | Running your code on Ctrl-C (stage 12) |

There is no SNMP or ASN.1 crate. That is what you are writing.

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs       parse arguments, set up logging, call the library, choose the exit code
  lib.rs        declares the modules
  config.rs     settings, the configuration file and precedence
  ber.rs        tags, lengths and primitive values
  oid.rs        object identifiers
  message.rs    values, variable bindings, PDUs and the message around them
  mib.rs        the sorted instances, GetNext, the rules for Set
  agent.rs      the socket loop, communities, counters, traps
  manager.rs    one request and its reply, walk
  listener.rs   the notification receiver
```

To run the harness, stay in the Draugr repository and point it at your binary:

```bash
cargo run -p draugr-harness -- 43 --bin /path/to/ratatosk/target/debug/ratatosk --stage tlv
```

`--stage` runs every stage up to and including the one named, so earlier work stays checked. Run `cargo build` in your project first.

Run these in your project as you go, not only at the end:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

## Stage 1: Tags, lengths and simple values (`tlv`)

### Goal

`ratatosk decode` prints integers, strings, NULL and sequences, and rejects broken bytes (**R1** to **R3**, **R6**).

### Concepts

- **TLV.** Everything in SNMP is a tag, a length and contents. See [Message format](SPEC.md#message-format).
- **Short and long lengths.** One rule to write, two to read.
- **Two's complement.** The top bit of the first byte is the sign. See [Integers](SPEC.md#integers).
- **A parser over a hostile buffer.** Every length is a claim made by a stranger until you have checked it against what is left.

### Steps

1. Define the command line with `clap`. Only `decode` needs to work. It takes one or more strings; join them, drop spaces and `:`, and turn each pair of digits into a byte. Bad hex is a usage error, exit 2.
2. Write a reader that splits one TLV off the front of a slice. It is the foundation of the whole program.

   ```rust,ignore
   pub struct Tlv<'a> {
       pub tag: u8,
       pub contents: &'a [u8],
   }

   /// Returns the first value in `input` and the bytes after it.
   pub fn read_tlv(input: &[u8]) -> Result<(Tlv<'_>, &[u8]), BerError> {
       todo!()
   }
   ```

3. Make a `Value` enum for what a TLV can mean, and a function that builds it from a `Tlv`. A SEQUENCE holds a `Vec` of values.
4. Write the decoding of integer contents once, with the allowed range as arguments or in the caller. Stage 3 needs it for five more types.
5. Give `Value` a `Display`, or a function that writes lines with an indent level. Build the whole output before printing any of it.

### Check

```bash
ratatosk decode 30 08 02 01 01 30 03 04 01 78
```

```text
SEQUENCE
  INTEGER: 1
  SEQUENCE
    STRING: "x"
```

Run the harness with `--stage tlv`.

### Hints

<details>
<summary>Hint 1</summary>

[`split_first`](https://doc.rust-lang.org/std/primitive.slice.html#method.split_first) and [`split_at_checked`](https://doc.rust-lang.org/std/primitive.slice.html#method.split_at_checked) give you `None` where indexing would panic. You may never need `[..]` at all.
</details>

<details>
<summary>Hint 2</summary>

Decode into a type much wider than any value you will accept, such as `i128`, and check the range afterwards. What must the bits above the first byte be for a negative number to come out negative?
</details>

<details>
<summary>Hint 3</summary>

A long-form length can claim four billion bytes. Never allocate from a length; compare it with the length of the slice you have.
</details>

### Pitfalls

- `len as usize + header` overflowing. Use `checked_add`, or split the slice in steps so no addition is needed.
- Treating `0x80` as the long form with zero length bytes. It is the indefinite form, and it is forbidden.
- Printing half a sequence before finding the error in it.

### Go further

Write the encoder for lengths and integers now, with unit tests from the table in the spec, and a test that decoding what you encode gives the value back.

## Stage 2: Object identifiers (`oid`)

### Goal

`decode` reads OIDs, including large and unusual ones (**R4**, **R5**).

### Concepts

- **Base 128** with a continuation bit. See [Object identifiers](SPEC.md#object-identifiers).
- **The first two numbers share one sub-identifier**, which can itself be larger than one byte.
- **Lexicographic order** of number lists. You need it in stage 5, and it is why you should not store an OID as a string.

### Steps

1. Make an `Oid` type that owns its numbers as `u32`s. Its constructor enforces the rules, so that a value of the type is always valid.
2. Decode from contents bytes, and encode back.
3. Parse from text (the rules are under [the command line](SPEC.md#object-identifiers-on-the-command-line)) with [`FromStr`](https://doc.rust-lang.org/std/str/trait.FromStr.html), and print with `Display`.
4. Unit test the pairs in the spec, both directions.

### Check

```bash
ratatosk decode 06 03 88 37 03
```

```text
OID: 2.999.3
```

Run the harness with `--stage oid`.

### Hints

<details>
<summary>Hint 1</summary>

Gather one sub-identifier in a `u64`, and fail as soon as it passes `u32::MAX` plus 80. That is the largest the first one can legally be.
</details>

<details>
<summary>Hint 2</summary>

Look at what `#[derive(PartialOrd, Ord)]` does for a struct that holds a `Vec<u32>`.
</details>

### Pitfalls

- `40 * X + Y` computed in a `u32` overflows for the largest allowed `Y`.
- Forgetting the last check: contents that stop while the continuation bit is still set.

## Stage 3: The SNMP types and messages (`pdu`)

### Goal

`decode` knows every tag SNMP uses, so it can print a whole message, and it limits nesting (**R1**, **R6**).

### Concepts

- **Implicit tagging.** `IpAddress` is an OCTET STRING and `Counter32` an INTEGER wearing another tag. The contents are the same.
- **Exceptions** are values with no contents.
- **Recursion needs a limit.** A few kilobytes of `30 82 ...` can otherwise overflow your stack, which kills the whole process and cannot be caught.

### Steps

1. Extend `Value` with the application types, the exceptions and the PDU tags.
2. Pass a depth down your recursive decoder and refuse to go past 16.
3. Format `Hex:`, `Opaque:` and `IpAddress:` as in [Value output](SPEC.md#value-output).

### Check

Decode the annotated GetRequest in the spec:

```bash
ratatosk decode 30 27 02 01 01 04 06 70 75 62 6c 69 63 a0 1a 02 02 12 34 02 01 00 02 01 00 30 0e 30 0c 06 08 2b 06 01 02 01 01 01 00 05 00
```

```text
SEQUENCE
  INTEGER: 1
  STRING: "public"
  GetRequest
    INTEGER: 4660
    INTEGER: 0
    INTEGER: 0
    SEQUENCE
      SEQUENCE
        OID: 1.3.6.1.2.1.1.1.0
        NULL
```

Run the harness with `--stage pdu`.

### Hints

<details>
<summary>Hint 1</summary>

Bytes outside printable ASCII must never be written to the terminal as they are. Decide between `STRING` and `Hex` by looking at every byte.
</details>

### Pitfalls

- `String::from_utf8_lossy` for the output. A community or a string value is bytes, and escape sequences are valid UTF-8.

### Go further

Feed your decoder random bytes in a test loop. It should only ever return.

## Stage 4: Answer a GetRequest (`get`)

### Goal

`ratatosk agent` answers GetRequest for the `system` group, and silently drops what it does not accept (**R7** to **R13**).

### Concepts

- **The message** around the PDU: version, community, data. See [The message](SPEC.md#the-message).
- **Typed structure over a value tree.** A decoded SEQUENCE is just a list; a message is that list with a shape.
- **The order of checks** in [What the agent does with a datagram](SPEC.md#what-the-agent-does-with-a-datagram). Silence is the answer to everything that fails.
- **noSuchObject or noSuchInstance.** See [GetRequest](SPEC.md#getrequest).

### Steps

1. Add encoding for every value you decode. Build contents first, then you know the length.
2. Define the message and its conversion to and from your values.

   ```rust,ignore
   pub struct VarBind {
       pub name: Oid,
       pub value: Value,
   }

   pub struct Pdu {
       pub kind: PduKind,
       pub request_id: i32,
       /// error-status, or non-repeaters in a GetBulkRequest.
       pub first: i32,
       /// error-index, or max-repetitions.
       pub second: i32,
       pub bindings: Vec<VarBind>,
   }
   ```

3. Put the built-in instances in a [`BTreeMap`](https://doc.rust-lang.org/std/collections/struct.BTreeMap.html) keyed by `Oid`. `sysUpTime` and, later, the counters have values that change; decide how a map entry expresses that.
4. Bind the socket, log `listening on …`, and loop: receive, decode, check, answer.
5. A failed `recv_from` or `send_to` is logged, and the loop goes on.

### Check

```bash
snmpget -v2c -c public -On 127.0.0.1:1161 1.3.6.1.2.1.1.1.0 1.3.6.1.2.1.1.9.0
```

```text
.1.3.6.1.2.1.1.1.0 = STRING: "ratatosk SNMP agent"
.1.3.6.1.2.1.1.9.0 = No Such Object available on this agent at this OID
```

Run the harness with `--stage get`.

### Hints

<details>
<summary>Hint 1</summary>

For the exception, you need to know whether the map holds any instance of an object that is a prefix of the name. A scan over the map is fine at this size.
</details>

<details>
<summary>Hint 2</summary>

Put the decision "what do I send back for these bytes?" in a function that takes a slice and returns an `Option<Vec<u8>>`. You can then test the whole agent without a socket.
</details>

### Pitfalls

- A receive buffer of 1472 bytes. The system cuts longer datagrams without telling you.
- Replying to a `Response`. Two agents could then answer each other for ever.

## Stage 5: Walk the tree with GetNext (`getnext`)

### Goal

The agent answers GetNextRequest, and serves objects from the configuration file (**R14**, **R15**).

### Concepts

- **GetNext is a range query**: the first key strictly greater than the name. See [GetNextRequest](SPEC.md#getnextrequest).
- **Numeric order**: `.9` comes before `.10`.
- **Deserializing into your own types.** A TOML entry has a `type` that decides what `value` must be. See [Object entries](SPEC.md#object-entries).

### Steps

1. Add `--config` to `agent` and read `[agent]`: the four strings and `objects`.
2. Turn each entry into a `Value`, rejecting what the rules forbid, with a message that names the key.
3. Implement GetNext with [`BTreeMap::range`](https://doc.rust-lang.org/std/collections/struct.BTreeMap.html#method.range) and a lower bound that excludes the name itself.

### Check

```bash
snmpwalk -v2c -c public -On 127.0.0.1:1161 1.3.6.1.2.1.1
```

```text
.1.3.6.1.2.1.1.1.0 = STRING: "ratatosk SNMP agent"
.1.3.6.1.2.1.1.2.0 = OID: .1.3.6.1.4.1.32473.1
.1.3.6.1.2.1.1.3.0 = Timeticks: (512) 0:00:05.12
.1.3.6.1.2.1.1.4.0 = ""
.1.3.6.1.2.1.1.5.0 = STRING: "ratatosk"
.1.3.6.1.2.1.1.6.0 = ""
.1.3.6.1.2.1.1.7.0 = INTEGER: 72
```

Your uptime will differ. Run the harness with `--stage getnext`.

### Hints

<details>
<summary>Hint 1</summary>

[`std::ops::Bound`](https://doc.rust-lang.org/std/ops/enum.Bound.html) lets you say "excluded". A pair of bounds is a range.
</details>

<details>
<summary>Hint 2</summary>

[`#[serde(deny_unknown_fields)]`](https://serde.rs/container-attrs.html#deny_unknown_fields) covers misspelled keys. Read `value` as a [`toml::Value`](https://docs.rs/toml/latest/toml/enum.Value.html) and convert it after you have seen the type.
</details>

### Pitfalls

- Ordering by the printed text, where `"1.3.10"` sorts before `"1.3.9"`.

## Stage 6: GetBulk and the size of a reply (`getbulk`)

### Goal

The agent answers GetBulkRequest and never sends more than `max-message` bytes (**R16**, **R17**).

### Concepts

- **Non-repeaters and repeaters**, and the order of the reply. See [GetBulkRequest](SPEC.md#getbulkrequest).
- **The request chooses the amount of work.** `max-repetitions` can be two billion. Your loop must stop because of what you have produced, not only because of what was asked.
- **Encoded size is not count.** See [Size of a reply](SPEC.md#size-of-a-reply).

### Steps

1. Reuse your GetNext. Keep, for each repeater, the name it is at.
2. Add `--max-message`.
3. Stop when the next binding would make the message too large. Stop, too, after a round of nothing but `endOfMibView`.
4. For Get and GetNext, check the finished message and fall back to `tooBig`.

### Check

```bash
snmpbulkget -v2c -c public -On -Cn0 -Cr3 127.0.0.1:1161 1.3.6.1.2.1.1.3
```

Three bindings, starting at `sysUpTime.0`. Run the harness with `--stage getbulk`.

### Hints

<details>
<summary>Hint 1</summary>

The length of the outer headers changes as the reply grows: 127 bytes of contents need one length byte, 128 need two. The simplest correct test encodes the candidate message and looks at its length. A faster one keeps a running sum and adds the headers exactly; write the simple one first.
</details>

<details>
<summary>Hint 2</summary>

A reply can never hold more bindings than `max-message` divided by the smallest possible binding. That is an easy upper bound for your loop.
</details>

### Pitfalls

- `Vec::with_capacity(max_repetitions)`. The number came from the network.
- Looping over `M` rounds when `R` is 0, and spinning two billion times doing nothing.
- Re-encoding thousands of bindings after adding each one. It is quadratic; the bound above keeps it small.

## Stage 7: Change values with SetRequest (`set`)

### Goal

The agent applies SetRequest, all or nothing, for the write community (**R18** to **R20**).

### Concepts

- **Two communities, two rights.** See [SetRequest](SPEC.md#setrequest).
- **Validate, then commit.** If you change as you check, a failure in binding 3 leaves 1 and 2 applied.
- **The order of the rules** decides which error a manager sees.

### Steps

1. Add `--write-community`, and record for every instance whether it can be written.
2. Write the validation of one binding as a function that reads the map and returns an error-status.
3. Run it over all bindings; only if all pass, apply them.
4. Check the size of the reply **before** applying anything.

   ```rust,ignore
   pub fn check_set(&self, binding: &VarBind) -> Result<(), ErrorStatus> {
       todo!()
   }
   ```

### Check

```bash
snmpset -v2c -c private -On 127.0.0.1:1161 1.3.6.1.2.1.1.5.0 s lab
```

```text
.1.3.6.1.2.1.1.5.0 = STRING: "lab"
```

With `-c public` the same command reports `noAccess`. Run the harness with `--stage set`.

### Hints

<details>
<summary>Hint 1</summary>

[`std::mem::discriminant`](https://doc.rust-lang.org/std/mem/fn.discriminant.html) tells you whether two values are the same variant.
</details>

<details>
<summary>Hint 2</summary>

`&self` for checking and `&mut self` for applying lets the compiler enforce the two phases.
</details>

### Pitfalls

- An error-index counted from 0.
- Echoing the values from your store instead of the request's bindings.

## Stage 8: Count what goes wrong (`counters`)

### Goal

The `snmp` group reports what the agent has received and refused (**R21**).

### Concepts

- **Silence needs a witness.** You drop bad datagrams; counters are how an operator finds out.
- **Counters wrap.** A Counter32 is a count modulo 2^32, and managers subtract two readings.

### Steps

1. Add the five counters and their instances.
2. Count at the points in [What the agent does with a datagram](SPEC.md#what-the-agent-does-with-a-datagram) and in Set.
3. Log each drop at `debug`, with the sender and the reason.

### Check

```bash
printf 'hello' | nc -u -w1 127.0.0.1 1161
```

No reply. Then:

```bash
snmpget -v2c -c public -On 127.0.0.1:1161 1.3.6.1.2.1.11.6.0
```

```text
.1.3.6.1.2.1.11.6.0 = Counter32: 1
```

Run the harness with `--stage counters`.

### Hints

<details>
<summary>Hint 1</summary>

[`u32::wrapping_add`](https://doc.rust-lang.org/std/primitive.u32.html#method.wrapping_add). Plain `+` panics in a debug build when it overflows.
</details>

### Pitfalls

- Logging every bad datagram at `warn`. Anyone who can send you packets can then fill your disk.

## Stage 9: Ask an agent: get and next (`manager`)

### Goal

`ratatosk get` and `next` send a request, wait for the matching reply, retry, and print it (**R22** to **R25**).

### Concepts

- **The reply is untrusted.** Check the sender, the version, the community, the PDU type and the request-id. See [The manager](SPEC.md#the-manager).
- **A connected UDP socket** only receives from its peer.
- **One deadline per attempt.** A read timeout restarts with every datagram; a deadline does not.

### Steps

1. Add the client flags, shared between the commands with [`#[command(flatten)]`](https://docs.rs/clap/latest/clap/_derive/index.html).
2. Choose a request-id from random bytes, in the range that always takes 4 bytes.
3. Write one function that does the exchange and returns the reply's PDU. Everything in this stage and the next uses it.
4. Map failures to the [exit codes](SPEC.md#errors-and-exit-codes) with a `thiserror` enum that `main` can match on.

### Check

With your agent running:

```bash
ratatosk next 1.3.6.1.2.1.1.6.0
```

```text
1.3.6.1.2.1.1.7.0 = INTEGER: 72
```

Run the harness with `--stage manager`.

### Hints

<details>
<summary>Hint 1</summary>

Compute `Instant::now() + timeout` once. Before each `recv`, set the read timeout to what is left, and stop when nothing is left; [`set_read_timeout`](https://doc.rust-lang.org/std/net/struct.UdpSocket.html#method.set_read_timeout) rejects a zero duration.
</details>

<details>
<summary>Hint 2</summary>

A timed-out read is `WouldBlock` on some systems and `TimedOut` on others.
</details>

### Pitfalls

- A new request-id on a retransmission. A slow reply to the first attempt would then be thrown away.
- Printing bindings before looking at error-status.

## Stage 10: walk, bulk and set (`walk`)

### Goal

The manager can dump a subtree, ask in bulk and change values (**R25** to **R27**).

### Concepts

- **Walking** is GetNext in a loop, with a stopping rule.
- **An agent may be wrong.** If it returns a name that does not move forwards, a naive walk runs for ever. See [The manager](SPEC.md#the-manager).

### Steps

1. Add `bulk`. It is the exchange you have with two numbers instead of zeros.
2. Add `walk`. Check each binding in turn: end of view, inside the tree, strictly greater than the last.
3. Add `set`. Arguments come in threes; [`num_args`](https://docs.rs/clap/latest/clap/struct.Arg.html#method.num_args) collects them and you split them with [`chunks_exact`](https://doc.rust-lang.org/std/primitive.slice.html#method.chunks_exact). Reject a remainder, and bad values, before sending anything.

### Check

```bash
ratatosk walk --max-repetitions 10 1.3.6.1.2.1.1
```

The seven objects of the `system` group. Then compare the cost: read `1.3.6.1.2.1.11.1.0` (`snmpInPkts`), walk, and read it again, once without `--max-repetitions` and once with it.

Run the harness with `--stage walk`.

### Hints

<details>
<summary>Hint 1</summary>

"Under the root" is a prefix test on the numbers, plus being longer. [`starts_with`](https://doc.rust-lang.org/std/primitive.slice.html#method.starts_with) works on slices.
</details>

### Pitfalls

- Asking for the next name after `endOfMibView`.
- Comparing only with the root and not with the previous name.

## Stage 11: Send traps and listen for them (`traps`)

### Goal

The agent announces itself and reports bad communities, and `ratatosk listen` prints notifications (**R28** to **R31**).

### Concepts

- **Traps are fire and forget; informs are confirmed.** See [Notifications](SPEC.md#notifications).
- **The first two bindings** of every notification are fixed.
- **Rate limiting.** Whoever sends bad communities must not decide how many packets you send to your operator.

### Steps

1. Add `--trap`, `--trap-community` and `--auth-traps`. Resolve each receiver once, at startup, to an IPv4 address.
2. Send coldStart after binding, from the agent's socket.
3. Remember when you last sent authenticationFailure.
4. Add `listen`. It shares the decoding of messages with the agent; only what it does with them differs. Flush standard output after each notification.

### Check

In one terminal:

```bash
ratatosk listen
```

In another:

```bash
snmptrap -v2c -c public 127.0.0.1:1162 0 1.3.6.1.6.3.1.1.5.1
```

```text
TRAP from 127.0.0.1
1.3.6.1.2.1.1.3.0 = TimeTicks: 0
1.3.6.1.6.3.1.1.4.1.0 = OID: 1.3.6.1.6.3.1.1.5.1
```

`snmpinform`, with the same arguments, should report no error and exit 0. (Net-SNMP on macOS may print warnings about `/var/db/net-snmp`; they do no harm.) Run the harness with `--stage traps`.

### Hints

<details>
<summary>Hint 1</summary>

[`ToSocketAddrs`](https://doc.rust-lang.org/std/net/trait.ToSocketAddrs.html) can return IPv6 addresses first. Pick the first IPv4 one.
</details>

<details>
<summary>Hint 2</summary>

The acknowledgement of an inform is the message you received with one thing changed.
</details>

### Pitfalls

- A send error to one receiver stopping the others, or the agent.
- Standard output held in a buffer when it is a pipe.

## Stage 12: Configuration, shutdown and help (`finish`)

### Goal

Every setting follows the same precedence, bad settings are explained, and Ctrl-C ends the servers cleanly (**R32** to **R34**).

### Concepts

- **Four sources, one winner.** See [Configuration](SPEC.md#configuration).
- **A blocked `recv_from` does not notice a flag.** Give it a timeout and look at the flag each time round.

### Steps

1. Read all three tables. Keep flags as `Option`s so that you can tell "not given" from "given the default".
2. Validate the merged result, not each source separately, but name the key in the message.
3. Set a short read timeout on the server sockets and stop when an [`AtomicBool`](https://doc.rust-lang.org/std/sync/atomic/struct.AtomicBool.html) set by [`ctrlc`](https://docs.rs/ctrlc) says so.
4. Give every flag a help line.

### Check

```bash
ratatosk agent --port 0
```

An error that mentions the port, and exit status 2. Run the harness without `--stage`: everything should pass.

### Hints

<details>
<summary>Hint 1</summary>

clap's `env` handles the environment variable for you, so the merge is only "flag or environment" over "file" over "default": two calls to [`Option::or`](https://doc.rust-lang.org/std/option/enum.Option.html#method.or) and an `unwrap_or`.
</details>

### Pitfalls

- A `default_value` in clap on a flag that the file can also set. The file then never wins.

### Go further

- Give names to the OIDs you know, so that `get sysName.0` works.
- Let `listen` count retransmitted informs and print them once.
- Add an `interfaces` table (`1.3.6.1.2.1.2.2`) filled from made-up data, and walk it column by column.
- Read about SNMPv3's user-based security model ([RFC 3414](https://www.rfc-editor.org/rfc/rfc3414)) to see what communities are missing.
