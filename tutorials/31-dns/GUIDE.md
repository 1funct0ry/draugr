# 31. DNS resolver and server: guide

Fifteen stages. Stages 1 and 2 read queries, stages 3 to 8 make an authoritative server, stage 9 adds TCP, stage 10 writes the client, stages 11 to 14 turn the server into a caching resolver, and stage 15 finishes the program. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R14** refer to it.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new signpost
```

```bash
cd signpost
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
| [`getrandom`](https://docs.rs/getrandom) | Query IDs nobody can guess (stage 10) |
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | The configuration file (stage 15) |
| [`ctrlc`](https://docs.rs/ctrlc) | Running your code on Ctrl-C (stage 15) |

There is no DNS crate and no async runtime. Those are what you are writing.

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs       parse arguments, set up logging, call the library, choose the exit code
  lib.rs        declares the modules
  config.rs     settings, the configuration file and precedence
  name.rs       domain names: parsing, printing, comparing
  wire.rs       decoding and encoding messages
  zone.rs       zone files and authoritative lookup
  server.rs     UDP and TCP, deciding how to answer
  client.rs     one exchange with a server, over UDP or TCP
  resolver.rs   iterative resolution
  cache.rs      what the resolver remembers
  output.rs     printing records
```

To run the harness, stay in the Draugr repository and point it at your binary:

```bash
cargo run -p draugr-harness -- 31 --bin /path/to/signpost/target/debug/signpost --stage header
```

`--stage` runs every stage up to and including the one named, so earlier work stays checked. Run `cargo build` in your project first.

Run these in your project as you go, not only at the end:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

Keep a second tool at hand: `dig` shows you what a real client thinks of your bytes.

```bash
dig @127.0.0.1 -p 5300 www.example.com +noedns +norecurse
```

`+noedns` stops `dig` from adding an OPT record before you handle one (stage 8).

## Stage 1: Read the header (`header`)

### Goal

`signpost serve` receives datagrams and answers the ones whose header alone decides the reply (**R1** to **R4**).

### Concepts

- **Every message has a 12-byte header**, and you can already judge a lot from it. See [Header](SPEC.md#header) and the [order of rules](SPEC.md#queries-to-the-server).
- **Never answer a response.** Two servers that reply to each other's replies will do it until someone pulls a plug.
- **Binary fields** are big-endian. Flags are bits within a 16-bit number; you read them with `&` and set them with `|`.

### Steps

1. Define the command line with `clap`: `serve` and `query` (which may say "not yet"). The harness needs `--port` now and `--zone` from stage 3.
2. Bind a `UdpSocket` and log `listening on …` with the address you got.
3. Define a type for the header with a decode and an encode function. Make decoding fail, not panic, on short input.

   ```rust,ignore
   pub struct Header {
       pub id: u16,
       pub flags: u16,
       pub counts: [u16; 4],
   }
   ```

4. Apply rules 1 to 4. For now, anything that survives them may be ignored.
5. A failed `recv_from` or `send_to` is logged. It does not end the loop.

### Check

```bash
printf '\x12\x36\x10\x00\x00\x00\x00\x00\x00\x00\x00\x00' | nc -u -w1 127.0.0.1 5300 | xxd
```

```text
00000000: 1236 9004 0000 0000 0000 0000            .6..........
```

Run the harness with `--stage header`.

### Hints

<details>
<summary>Hint 1</summary>

[`u16::from_be_bytes`](https://doc.rust-lang.org/std/primitive.u16.html#method.from_be_bytes) wants an array of two bytes. [`slice::get`](https://doc.rust-lang.org/std/primitive.slice.html#method.get) with a range returns `None` instead of panicking.
</details>

<details>
<summary>Hint 2</summary>

The opcode is four bits in the middle of the flags. Mask first, then shift.
</details>

### Pitfalls

- Indexing with `buffer[12]` on data a stranger sent. One short datagram ends your server.
- A receive buffer of exactly 512 bytes. See the note under [Limits](SPEC.md#limits-and-timeouts).

### Go further

Write the header tests first, from the hex in the spec, before any socket code.

## Stage 2: Decode the question (`question`)

### Goal

The server parses the question, echoes it in a REFUSED reply, and answers FORMERR for anything broken (**R5** to **R7**).

### Concepts

- **Labels** and the 63 and 255 byte limits. See [Names](SPEC.md#names).
- **A parser over a hostile buffer** keeps a position and checks every step against the end. Returning an error is the normal way out.
- **Pointers** are read now, although a question has nothing sensible to point at. The rule that targets must move backwards is what stops loops.

### Steps

1. Make a name type that holds labels as bytes. A name is not text: a label may hold any byte.

   ```rust,ignore
   pub struct Name { /* your labels */ }

   /// Reads the name at `at`. Returns it with the offset just after it.
   pub fn read_name(message: &[u8], at: usize) -> Result<(Name, usize), WireError> {
       todo!()
   }
   ```

2. Note what "just after it" means when the name ends in a pointer: after the two pointer bytes, not after the target.
3. Decide how equality works. The spec compares names without regard to ASCII case, yet prints them as received. So keep the bytes and compare differently.
4. Build the reply: header, then the question written back. In this stage write names in full.
5. Unit test the reader: the root, a long name, every error in the [table](SPEC.md#error-and-edge-case-examples), and some random bytes in a loop.

### Check

```bash
dig @127.0.0.1 -p 5300 WwW.ExAmPlE.cOm +noedns +norecurse
```

The reply should say `status: REFUSED` and show the question with your capitals.

Run the harness with `--stage question`.

### Hints

<details>
<summary>Hint 1</summary>

A decoder type that owns a slice and a position, with methods such as `u8`, `u16`, `u32`, `bytes(n)` and `name`, pays for itself by stage 11.
</details>

<details>
<summary>Hint 2</summary>

For the backwards rule, remember the lowest position you have started reading at. Every pointer must aim below it, and then it becomes the new lowest.
</details>

<details>
<summary>Hint 3</summary>

If you implement `PartialEq` to ignore case, implement `Hash` to match, or a `HashMap` will lose names. See [`Hash` and `Eq`](https://doc.rust-lang.org/std/hash/trait.Hash.html#hash-and-eq).
</details>

### Pitfalls

- Counting the 255 limit only over the bytes before a pointer. It applies to the whole decoded name.
- Turning labels into `String`. Non UTF-8 labels are legal.

### Go further

Read about [case randomisation](https://datatracker.ietf.org/doc/html/draft-vixie-dnsext-dns0x20-00) and why keeping the spelling matters for it.

## Stage 3: Answer from a zone file (`zone`)

### Goal

`serve --zone example.zone` answers A queries authoritatively (**R8** to **R10**, **R13**'s simple case).

### Concepts

- **Zones, apex and owner names.** See [Zone files](SPEC.md#zone-files).
- **The AA bit** says the answer comes from the source, not from hearsay.
- **The first compression pointer.** An answer's owner is almost always the question name, written `c0 0c`.

### Steps

1. Parse the whole [file format](SPEC.md#zone-files), every record type included: the harness loads zones that use all of them from this stage on, although you only answer A queries yet. Report errors with a line number from the start; it is easier than adding it later.
2. Write the line tokenizer with care (words, quoted strings with two escapes, comments) and unit test it.
3. Accept several `--zone` flags. Store records so that you can ask "what does this name own?". Keep file order.
4. Find the zone for a name: the longest apex that is a suffix of it. Compare **labels**, not characters.
5. Model a record so that each type carries its own data:

   ```rust,ignore
   pub enum Data { A(Ipv4Addr), /* one variant for each kind of data */ }
   ```

6. Write records after the question. You need RDLENGTH before you know it: decide how to handle that.
7. Use the pointer for an owner that equals the question name. Stage 5 generalises it.

### Check

```bash
dig @127.0.0.1 -p 5300 www.example.com +noedns +norecurse +short
```

```text
192.0.2.10
192.0.2.11
```

Use the `example.zone` from the [spec](SPEC.md#zone-files). Run the harness with `--stage zone`.

### Hints

<details>
<summary>Hint 1</summary>

For RDLENGTH: write two zero bytes, remember where, write the data, then fill in the length.
</details>

<details>
<summary>Hint 2</summary>

`notexample.com.` ends with the characters `example.com.` but is not in that zone.
</details>

### Pitfalls

- Splitting zone lines on whitespace before handling quotes and comments. A `;` inside a TXT string is not a comment.

### Go further

Read [RFC 1035 section 5](https://www.rfc-editor.org/rfc/rfc1035#section-5) and list what your subset leaves out.

## Stage 4: More record types (`types`)

### Goal

AAAA and TXT records, `ANY`, and several zones (**R11** to **R13**).

### Concepts

- **TXT RDATA is a list of length-prefixed strings**, not one string.
- **RRset**: all records with one owner and one type. They travel together.

### Steps

1. Teach your encoder AAAA and TXT.
2. Answer `ANY` with everything the name owns. In this stage, "everything" is addresses and text.
3. When several loaded zones contain a name, choose the longest apex.

### Check

```bash
dig @127.0.0.1 -p 5300 txt.example.com TXT +noedns +norecurse +short
```

```text
"hello world; not a comment" "say \"hi\""
```

Run the harness with `--stage types`.

### Hints

<details>
<summary>Hint 1</summary>

[`Ipv6Addr`](https://doc.rust-lang.org/std/net/struct.Ipv6Addr.html) parses from text and gives you 16 bytes with `octets`.
</details>

### Pitfalls

- A TXT string longer than 255 bytes does not fit in its length byte. Refuse it when loading.

## Stage 5: Names inside records, and compression (`compression`)

### Goal

NS, MX, SOA and PTR records, names compressed by the spec's rule, and helpful addresses in the additional section (**R14**, **R15**). CNAME is parsed and served too, but not followed until stage 7.

### Concepts

- **Compression** saves space by pointing at earlier bytes. Read [the rule](SPEC.md#writing-compressed-names) twice: it is exact.
- **A writer remembers where it wrote each suffix.** `www.example.com.` contains `example.com.` and `com.`.
- **Additional records** save the client a second question.

### Steps

1. Make your encoder a type that owns the output buffer and a record of the suffixes written so far. All names go through one method.
2. Add the types with names in their data.
3. Add the SOA's five numbers.
4. After the answer, collect the targets of NS and MX records and add their addresses.
5. Unit test: decode what you encode and get the same records back.

### Check

```bash
dig @127.0.0.1 -p 5300 example.com MX +noedns +norecurse
```

You should see the MX answer and two records in the additional section. `dig` must not print a warning.

Run the harness with `--stage compression`.

### Hints

<details>
<summary>Hint 1</summary>

A map from "lower-cased suffix" to offset is enough. Only insert the first time.
</details>

<details>
<summary>Hint 2</summary>

When a comparison fails, dump both messages with `xxd` and walk them with the tables in the spec. The first differing byte is usually an RDLENGTH.
</details>

### Pitfalls

- Recording an offset of 16384 or more. It does not fit in a pointer.
- Compressing against bytes inside an unknown type's data.

### Go further

Measure how much compression saves on an NS reply from a root server.

## Stage 6: Say no properly (`negative`)

### Goal

NXDOMAIN, "no data", REFUSED classes and NOTIMP transfers (**R16** to **R19**).

### Concepts

- **"No such name" and "no such type" are different answers**, and resolvers cache them differently.
- **A name can exist without owning anything**: with `a.b.example.com.` in the zone, `b.example.com.` exists.
- **The SOA in a negative reply tells the asker how long to remember it.** Read [RFC 2308 section 3](https://www.rfc-editor.org/rfc/rfc2308#section-3).

### Steps

1. Write a function that says whether a name exists in a zone.
2. Choose between NXDOMAIN and no data, and put the SOA in the authority section with the reduced TTL.
3. Add rules 7 and 8.

### Check

```bash
dig @127.0.0.1 -p 5300 missing.example.com +noedns +norecurse
```

Expect `status: NXDOMAIN` and the SOA with TTL 60.

Run the harness with `--stage negative`.

### Hints

<details>
<summary>Hint 1</summary>

An enum for the outcome of a lookup (records, no data, no such name, …) keeps the network code free of zone logic. It grows one variant in stage 7.
</details>

### Pitfalls

- Answering NXDOMAIN for `b.example.com.` above. A caching resolver may then deny everything below it.

## Stage 7: Aliases and delegations (`chains`)

### Goal

CNAMEs are followed inside a zone, and delegated names get referrals (**R20** to **R22**).

### Concepts

- **A CNAME redirects the whole question** to another name.
- **Delegation** splits the tree. NS records below the apex mark the **cut**; what lies beneath is someone else's to answer.
- **Glue** is the address you must hand out so that the referral can be used at all. See [Authoritative answers](SPEC.md#authoritative-answers).

### Steps

1. Before looking a name up, check the names between it and the apex for a cut.
2. Follow CNAMEs in a loop that cannot run for ever.
3. Get the RCODE, the authority section and the AA bit right for the **end** of the chain.

### Check

```bash
dig @127.0.0.1 -p 5300 host.sub.example.com +noedns +norecurse
```

No `aa` flag, an empty answer, `sub.example.com. NS` in authority and `192.0.2.99` in additional.

Run the harness with `--stage chains`.

### Hints

<details>
<summary>Hint 1</summary>

Check for the cut from the apex downwards: the highest one wins.
</details>

<details>
<summary>Hint 2</summary>

Keep the set of targets you have visited. It also handles a CNAME that points at itself.
</details>

### Pitfalls

- Treating the apex's own NS records as a delegation.

### Go further

Add wildcard records from [RFC 4592](https://www.rfc-editor.org/rfc/rfc4592) behind a flag.

## Stage 8: EDNS and truncation (`edns`)

### Goal

OPT records, and UDP replies that respect the client's size (**R23** to **R26**).

### Concepts

- **512 bytes** was the limit from 1987. [EDNS](SPEC.md#edns) lets a client offer more without changing the header.
- **TC** means "ask again over TCP". It is better to send nothing than half a set of records. See [Truncation](SPEC.md#truncation).

### Steps

1. Parse the additional section of queries. You need to skip records you do not care about, so write a general record reader now; stage 10 needs it anyway.
2. Find the OPT. Apply rules 5 and 6.
3. Add your OPT to replies when the query had one, including REFUSED ones.
4. Encode first, then check the size, then encode a smaller reply if needed.

### Check

```bash
dig @127.0.0.1 -p 5300 big.example.com TXT +norecurse +noedns +ignore
```

With the `big` record (add three 200-byte strings to your zone), expect `flags: qr aa tc` and no answer.

Run the harness with `--stage edns`.

### Hints

<details>
<summary>Hint 1</summary>

The OPT's TTL field is four unrelated bytes. Read it as bytes.
</details>

### Pitfalls

- Building a truncated reply by cutting the byte buffer at 512. That leaves broken records and counts that lie.
- Setting TC because only additional records did not fit.

## Stage 9: TCP (`tcp`)

### Goal

The same service over TCP, with limits (**R27** to **R32**).

### Concepts

- **TCP is a stream**: the two length bytes are what recreate message boundaries. You did this in tutorial 07.
- **A deadline, not just a read timeout.** A client that sends one byte per second never trips a per-read timeout.
- **Bounded connections**, as in your earlier servers.

### Steps

1. Listen for TCP on the same address and port, in its own thread.
2. Turn "a query's bytes in, a reply's bytes out" into one function, so UDP and TCP share it. Only the size limit differs.
3. Read a length, then exactly that many bytes, all before the deadline.
4. Send length and reply in **one** write.
5. Add `--idle-timeout-ms` and `--max-tcp`. Count open connections; close new ones over the limit.

### Check

```bash
dig @127.0.0.1 -p 5300 big.example.com TXT +norecurse +tcp +short
```

All three strings arrive. Plain `dig` (without `+ignore`) should now retry over TCP by itself.

Run the harness with `--stage tcp`.

### Hints

<details>
<summary>Hint 1</summary>

[`set_read_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.set_read_timeout) can be set again before each read, to the time left until the deadline. A zero duration is an error.
</details>

<details>
<summary>Hint 2</summary>

A guard whose `Drop` decrements the connection counter cannot be forgotten on an early return.
</details>

### Pitfalls

- `read` returning fewer bytes than asked for. Loop, or use `read_exact` and keep the deadline in mind.

## Stage 10: The query client (`query`)

### Goal

`signpost query` asks a server and prints the reply (**R33** to **R41**).

### Concepts

- **A client must not trust the first datagram that arrives.** See [Accepting a reply](SPEC.md#accepting-a-reply).
- **Retransmission** is the client's job over UDP.
- **Printing untrusted bytes.** A label can hold a terminal escape sequence.

### Steps

1. Decode whole messages: you already have the parts. Reject records whose RDLENGTH does not match their content. A name inside RDATA may point anywhere earlier in the message.
2. Write one exchange function in `client.rs`: server address, question, flags, timeout, in; reply or error, out. The resolver will reuse it.
3. Keep waiting after a wrong datagram, with the time **remaining**, not a fresh timeout.
4. On TC, repeat over TCP.
5. Write `output.rs` for the [output format](SPEC.md#output-of-query), and `-x`.
6. Choose the exit status in `main.rs`.

### Check

```bash
signpost query alias.example.com
```

```text
;; status: NOERROR, flags: qr aa rd
;; ANSWER
alias.example.com. 300 IN CNAME www.example.com.
www.example.com. 300 IN A 192.0.2.10
www.example.com. 300 IN A 192.0.2.11
```

Then try it on a public resolver you are allowed to use, for example your router's. Run the harness with `--stage query`.

### Hints

<details>
<summary>Hint 1</summary>

[`UdpSocket::connect`](https://doc.rust-lang.org/std/net/struct.UdpSocket.html#method.connect) makes the system drop datagrams from other addresses for you. Bind to port 0 first.
</details>

<details>
<summary>Hint 2</summary>

[`TcpStream::connect_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.connect_timeout) takes a `SocketAddr`, so resolve a host name with [`ToSocketAddrs`](https://doc.rust-lang.org/std/net/trait.ToSocketAddrs.html) first.
</details>

<details>
<summary>Hint 3</summary>

[`std::fmt::Display`](https://doc.rust-lang.org/std/fmt/trait.Display.html) on your name type gives you the escaping in one place.
</details>

### Pitfalls

- A connected UDP socket may report "connection refused" from `recv`. That is one failed attempt, not a crash.
- Printing with `{:?}`. Its escapes are not the ones in the spec.

### Go further

Add `--short`, which prints only the rdata of the answers.

## Stage 11: Resolve from the root (`resolve`)

### Goal

With `--root`, the server answers any name by following referrals (**R42** to **R48**).

### Concepts

- **Iterative resolution**: see [Resolution](SPEC.md#resolution). Draw the walk for `www.example.org.` before writing anything.
- **Source port and ID** are what make a reply hard to forge.
- **A referral must go downwards**, or a broken server can keep you going round.

### Steps

1. Add `--root`, `--upstream-port` and the timeouts. RA is now set.
2. In `resolver.rs`, keep the current zone and its server list.
3. Send with your stage 10 exchange function, without RD.
4. Classify each reply with the numbered rules and write that classification as a function on a decoded message. Unit test it with messages you build by hand; no network needed.

   ```rust,ignore
   enum Outcome { /* answer, referral, no such name, no data, try another, ... */ }
   ```

5. Handle referrals with glue only, for now.
6. For the moment the server may block while resolving. Stage 14 fixes it.

### Check

Start with a real root address. Your network must allow outgoing port 53 and leave it alone. Many home and office networks intercept it, so check first:

```bash
dig @198.41.0.4 example.org +norecurse +noedns
```

A real root does not set the `ra` flag, and its authority section lists the servers of `org.`, not the root servers. If you see something else, you can still build and test everything with the harness.

```bash
signpost serve --root 198.41.0.4
```

```bash
RUST_LOG=debug signpost serve --root 198.41.0.4
```

With `debug` logging of each server you ask, `signpost query example.com` shows the walk: root, then `com.`, then the zone's own server. Many real domains need stage 13, so do not worry about failures yet.

Run the harness with `--stage resolve`.

### Hints

<details>
<summary>Hint 1</summary>

Think of the resolver as a loop over one value: "the name I am looking for, and the servers I will ask". Each reply either ends it or changes that value.
</details>

<details>
<summary>Hint 2</summary>

"At or below" is the same suffix test your zone lookup uses.
</details>

### Pitfalls

- Copying the client's ID upstream.
- Passing upstream bytes to the client. Compression offsets are only valid in the message they came from: decode, then encode again.

### Go further

`dig +trace example.com` does the same walk. Compare its steps with your log.

## Stage 12: Remember answers (`cache`)

### Goal

Repeated questions are answered without asking anyone (**R49** to **R55**).

### Concepts

- **TTL** is permission to reuse, and it shrinks as time passes.
- **Negative caching** stops a typo being asked a thousand times.
- **Delegation caching** is why real resolvers rarely talk to the root.

### Steps

1. Write the cache as its own type with no network code. It stores entries with the instant they were made and their lifetime.

   ```rust,ignore
   impl Cache {
       pub fn get(&mut self, key: &Key, now: Instant) -> Option<Hit> {
           todo!()
       }
   }
   ```

2. Taking `now` as a parameter lets unit tests move time without sleeping.
3. Look in the cache before each step of resolution: for the answer, for a CNAME, and for the closest delegation.
4. Add `--cache-size` and `--max-ttl`, and enforce the size bound on insert.

### Check

```bash
signpost query www.example.org
```

Run it twice with a few seconds between, against your resolver. The TTL goes down, and the debug log shows no upstream query the second time.

Run the harness with `--stage cache`.

### Hints

<details>
<summary>Hint 1</summary>

[`Instant`](https://doc.rust-lang.org/std/time/struct.Instant.html) is the right clock: it never jumps when the system time changes.
</details>

<details>
<summary>Hint 2</summary>

To find the closest delegation, try the name, then its parent, and so on.
</details>

<details>
<summary>Hint 3</summary>

A linear scan to find the entry that expires first is fine at this size. Say so in a comment, or use a [`BTreeSet`](https://doc.rust-lang.org/std/collections/struct.BTreeSet.html) as a second index.
</details>

### Pitfalls

- Storing the TTL you sent rather than the instant you learned it, so it never counts down.
- Caching SERVFAIL as "no such name".

### Go further

Apply [RFC 8020](https://www.rfc-editor.org/rfc/rfc8020): an NXDOMAIN also covers every name below it.

## Stage 13: The awkward parts (`chase`)

### Goal

CNAMEs across zones, name servers without glue, hostile replies, loops and truncated upstream replies (**R56** to **R60**).

### Concepts

- **Bailiwick**: a server is believed only about its own part of the tree. Without this, any server you ask can plant an address for any name. This was a real and serious attack.
- **Every loop needs a budget** shared by the whole client query, including the lookups it starts.

### Steps

1. Filter answer and glue records by zone before you use or store them.
2. Restart at the best known delegation when a chain leaves the zone.
3. Resolve name server addresses when there is no glue. It is the same function, called again, with the same budget.
4. Carry the limits in one value that is passed down.
5. Check that your TCP path from stage 10 is reached from the resolver.

### Check

```bash
signpost query www.rust-lang.org
```

A CNAME chain that crosses zones should now resolve.

Run the harness with `--stage chase`.

### Hints

<details>
<summary>Hint 1</summary>

A small struct with the remaining upstream queries, the CNAME count, the depth and the server names being looked up, passed as `&mut`, covers every limit.
</details>

### Pitfalls

- Giving a nested lookup its own fresh budget. Two zones that need each other then recurse until the stack ends.

### Go further

Randomise the order in which you try equal servers, and remember which ones answer fastest.

## Stage 14: Many clients at once (`busy`)

### Goal

Slow resolutions block nobody, within a limit (**R61** to **R63**).

### Concepts

- **What is cheap and what is slow**: an authoritative or cached answer takes microseconds; a resolution can take seconds.
- **Shared mutable state** is now real: the cache.
- **Admission control**: refusing early is kinder than queueing for ever.

### Steps

1. Answer what you can immediately on the receiving thread. Give the rest to another thread.
2. Count resolutions in progress and refuse beyond `--max-inflight`.
3. Share the cache. Hold its lock only while you read or write it, never while you wait for the network.
4. Send replies from the server's own socket, so they come from the address the client asked.

### Check

Play a root server that never answers, in one terminal:

```bash
nc -u -l 127.0.0.1 9999
```

Start the server with it as the root, and a zone:

```bash
signpost serve --zone example.zone --root 127.0.0.1:9999
```

Ask for `www.example.org` (it fails with SERVFAIL after a second or two); meanwhile `signpost query www.example.com` in another terminal answers at once.

Run the harness with `--stage busy`.

### Hints

<details>
<summary>Hint 1</summary>

[`Arc<UdpSocket>`](https://doc.rust-lang.org/std/sync/struct.Arc.html) can be shared between threads: `send_to` takes `&self`.
</details>

<details>
<summary>Hint 2</summary>

Split your "answer this query" function into a quick part that can say "this needs resolving" and a slow part that does it.
</details>

### Pitfalls

- A `MutexGuard` that lives longer than you think, for example in the head of an `if let` or `match`. Bind the value first.

### Go further

When two clients ask the same question at once, resolve it once.

## Stage 15: Finish it (`finish`)

### Goal

A configuration file, clear errors and a clean shutdown (**R64** to **R68**).

### Concepts

- **Precedence**: flag, environment, file, default.
- **Fail at start, not at the first query**: a bad zone should never be served.

### Steps

1. Add the configuration file with `serde`. Reject unknown keys and check ranges; the message names the key.
2. Finish the zone rules: SOA first, owners inside the zone, CNAME alone, equal TTLs.
3. Validate arguments so that usage errors exit with 2.
4. Handle Ctrl-C: stop accepting, log `shutting down`, return from `main` with 0.
5. Go through the "production grade" list: no `unwrap` on input or I/O, unit tests, clippy clean, a `--help` that helps.

### Check

```bash
signpost serve --zone broken.zone
```

```text
Error: broken.zone:4: ...
```

(Your wording may differ after the line number.)

Run the whole harness, without `--stage`.

### Hints

<details>
<summary>Hint 1</summary>

[`#[serde(deny_unknown_fields)]`](https://serde.rs/container-attrs.html#deny_unknown_fields) does the first half of the configuration check.
</details>

<details>
<summary>Hint 2</summary>

A blocked `recv_from` does not notice your flag. A read timeout on the socket, or letting the main thread wait for the signal while others serve, both work.
</details>

<details>
<summary>Hint 3</summary>

With `clap`, `value_parser!(u16).range(1..)` checks a port. See also [`ValueSource`](https://docs.rs/clap/latest/clap/parser/enum.ValueSource.html), or leave flags as `Option` and merge them with the file yourself.
</details>

### Pitfalls

- Exiting from inside the signal handler.

### Go further

- A `ratatui` view of queries per second, cache hit rate and slowest names, fed by counters in the server.
- Serve your zone to another resolver on your own machine and watch what it asks.
