# 40. STUN client and server: guide

Thirteen stages. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R6** refer to it.

The first four stages build a message reader you can test without a network. Two more make a server, three make a client and add TCP, two add credentials, and the last two probe your NAT and finish the tool.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new glimpse
```

```bash
cd glimpse
```

Add these dependencies to `Cargo.toml`:

```toml
[dependencies]
anyhow = "1.0.105"
clap = { version = "4.6.10", features = ["derive", "env"] }
crc32fast = "1.5.6"
ctrlc = { version = "3.5.4", features = ["termination"] }
env_logger = "0.11.13"
getrandom = "0.4.4"
hmac = "0.13.0"
log = "0.4.35"
serde = { version = "1.0.230", features = ["derive"] }
sha1 = "0.11.0"
sha2 = "0.11.3"
thiserror = "2.0.24"
toml = "1.2.3"
```

| Crate | Why |
|---|---|
| [`crc32fast`](https://docs.rs/crc32fast) | CRC-32, for `FINGERPRINT` (stage 4) |
| [`hmac`](https://docs.rs/hmac), [`sha1`](https://docs.rs/sha1), [`sha2`](https://docs.rs/sha2) | HMAC-SHA1 and HMAC-SHA256 (stage 10). Writing your own cryptography is not the lesson |
| [`getrandom`](https://docs.rs/getrandom) | Unpredictable transaction IDs from the operating system |
| [`clap`](https://docs.rs/clap) | Command line parsing; its `env` feature reads environment variables too |
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | The configuration file |
| [`thiserror`](https://docs.rs/thiserror), [`anyhow`](https://docs.rs/anyhow) | Error types in the library, context in the binary |
| [`log`](https://docs.rs/log), [`env_logger`](https://docs.rs/env_logger) | Diagnostics, on stderr |
| [`ctrlc`](https://docs.rs/ctrlc) | Running your code on Ctrl-C (stage 5) |

Do not add a STUN crate: it is the lesson.

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs       parse arguments, set up logging, call the library, choose the exit code
  lib.rs        declares the modules
  message.rs    bytes into a message and a message into bytes; no sockets
  integrity.rs  checksums and HMACs over encoded messages
  server.rs     what to answer (no sockets), then the UDP and TCP loops
  client.rs     transactions, retransmission, probe
  config.rs     settings and precedence
```

The most useful idea in this layout is that the server's decision is a function: **bytes and a source address in, either bytes to send back or nothing out**. UDP and TCP then differ only in how they get the bytes, and you can test every rule in the specification with no socket at all.

Run the harness from the Draugr repository, giving it the path to your program:

```bash
cargo run -p draugr-harness -- 40 --bin /path/to/glimpse/target/debug/glimpse --stage header
```

## Stage 1: Read the header (`header`)

### Goal

`glimpse decode` reads hex from standard input and prints the class, method and transaction ID, or says why the input is not a STUN message (**R1**, **R2**).

### Concepts

- The [message format](SPEC.md#message-format). The header is fixed at 20 bytes, so every check on it is cheap.
- **The type field's bit layout.** Method and class are interleaved. Pulling bits out is masking and shifting: decide which bits are class, which are method, and close the gaps the class bits leave.
- **The magic cookie** tells STUN apart from other traffic, and new clients from old ones.
- A decoder reads input from strangers. It must never index past the end.

### Steps

1. Create the CLI with `clap`'s derive macros and a `decode` subcommand. Add `#[command(version)]`.
2. Read all of standard input, but stop at a sensible limit; hex for 2048 bytes is not a gigabyte. Turn it into bytes, rejecting anything that is not hex pairs.
3. Define your message type and its error type (`thiserror`). This signature is a good boundary to aim for:

   ```rust
   pub fn decode(bytes: &[u8]) -> Result<Message, DecodeError> { todo!() }
   ```

4. Check the length rules of **R2** before reading anything else.
5. Give class an `enum`. Keep the method as a number, so that unknown methods can still be printed.
6. Print. On error print nothing on stdout, `glimpse: invalid message: <why>` on stderr, and exit 1.

### Check

```bash
printf '00 01 00 00 21 12 a4 42 00 01 02 03 04 05 06 07 08 09 0a 0b' | ./target/debug/glimpse decode
```

```text
Binding request
transaction 000102030405060708090a0b
```

```bash
cargo run -p draugr-harness -- 40 --bin /path/to/glimpse/target/debug/glimpse --stage header
```

### Hints

<details>
<summary>Hint 1</summary>

[`<[u8]>::first_chunk`](https://doc.rust-lang.org/std/primitive.slice.html#method.first_chunk) takes a fixed-size array off the front of a slice and returns `None` when the slice is too short, which fits `u16::from_be_bytes` and friends.

</details>

<details>
<summary>Hint 2</summary>

Work out the four type values in the specification's class table by hand from the bit diagram. If your masks reproduce `0x0001`, `0x0011`, `0x0101` and `0x0111`, and `0x0003` comes out as method 3, they are right.

</details>

### Pitfalls

- Trusting the length field. It is a claim; compare it with what you actually have.
- Checking the two top bits after you have already masked them off.

### Go further

Accept `0x` prefixes and colons in the input, so that you can paste from a packet analyzer.

## Stage 2: Walk the attributes (`attributes`)

### Goal

`decode` lists every attribute: text, error codes, lists of types, and unknown ones by number (**R2**, **R3**).

### Concepts

- [Type, length, value](SPEC.md#attributes). A reader that does not know a type can still step over it, which is how the protocol grows.
- **Padding** is not counted in an attribute's length but is counted in the message's.
- Comprehension-required and optional ranges (you use this in stage 6).

### Steps

1. After the header, loop: read four bytes, then the value, then skip the padding, until nothing is left.
2. Represent an attribute as an `enum` with a variant per kind you understand and one for the rest.
3. Parse `ERROR-CODE` and `UNKNOWN-ATTRIBUTES`, rejecting impossible sizes and numbers.
4. Keep the **offset** of each attribute as you go. Stages 4 and 10 need it.
5. Write the quoting function once, and use it for every piece of text that came from the network.

### Check

```bash
printf '00 01 00 0c 21 12 a4 42 00 01 02 03 04 05 06 07 08 09 0a 0b 80 22 00 07 67 6c 69 6d 70 73 65 00' | ./target/debug/glimpse decode
```

```text
Binding request
transaction 000102030405060708090a0b
SOFTWARE "glimpse"
```

```bash
cargo run -p draugr-harness -- 40 --bin /path/to/glimpse/target/debug/glimpse --stage attributes
```

### Hints

<details>
<summary>Hint 1</summary>

The space a value occupies is its length rounded up to a multiple of four. [`usize::next_multiple_of`](https://doc.rust-lang.org/std/primitive.usize.html#method.next_multiple_of) does the rounding.

</details>

<details>
<summary>Hint 2</summary>

[`<[u8]>::split_at_checked`](https://doc.rust-lang.org/std/primitive.slice.html#method.split_at_checked) returns `None` instead of panicking when there is not enough left.

</details>

### Pitfalls

- Printing network text as it is. An escape sequence in `SOFTWARE` can rewrite your terminal.
- Converting text with `String::from_utf8` and failing. Quote the bytes; do not reject them.

### Go further

Write a test that feeds your decoder every prefix of a valid message, and then random bytes. It must never panic.

## Stage 3: Decode addresses (`addresses`)

### Goal

`decode` shows `MAPPED-ADDRESS` and `XOR-MAPPED-ADDRESS`, IPv4 and IPv6 (**R2**, **R4**).

### Concepts

- [The address layout](SPEC.md#address-attributes), and why the XORed form exists.
- XOR is its own inverse, so one function both hides and reveals.
- [`SocketAddr`](https://doc.rust-lang.org/std/net/enum.SocketAddr.html) already prints both families the way the specification wants.

### Steps

1. Parse family and port, then an address whose size must match the family.
2. Write the XOR once. It needs the transaction ID, for IPv6.
3. Decide where to undo the XOR: while decoding, so that the rest of your program only sees real addresses.
4. While here, write the **encoder** for an address, both forms. The server needs it next.

### Check

The IPv6 attribute from RFC 5769:

```bash
printf '01 01 00 18 21 12 a4 42 b7 e7 a7 01 bc 34 d6 86 fa 87 df ae 00 20 00 14 00 02 a1 47 01 13 a9 fa a5 d3 f1 79 bc 25 f4 b5 be d2 b9 d9' | ./target/debug/glimpse decode
```

```text
Binding success response
transaction b7e7a701bc34d686fa87dfae
XOR-MAPPED-ADDRESS [2001:db8:1234:5678:11:2233:4455:6677]:32853
```

```bash
cargo run -p draugr-harness -- 40 --bin /path/to/glimpse/target/debug/glimpse --stage addresses
```

### Hints

<details>
<summary>Hint 1</summary>

`Ipv4Addr` and `Ipv6Addr` convert to and from fixed-size byte arrays with `octets` and `From`.

</details>

<details>
<summary>Hint 2</summary>

Make one 16-byte mask, cookie then transaction ID. IPv4 uses its first four bytes and the port its first two, so one loop with `zip` covers every case.

</details>

### Pitfalls

- XORing the port with the *low* half of the cookie.
- Testing only on 127.0.0.1, where several wrong answers look plausible. Use the RFC's vectors in unit tests.

### Go further

Read the addresses with `from_bits` and `to_bits` and compare the two styles.

## Stage 4: Check the fingerprint (`fingerprint`)

### Goal

`decode` says whether `FINGERPRINT` is right, and exits 1 when it is not (**R2**, **R5**).

### Concepts

- [`FINGERPRINT`](SPEC.md#fingerprint). A checksum finds accidents and tells STUN apart from other traffic; it stops no attacker.
- The CRC covers the header, so the length field must already include the attribute.

### Steps

1. Compute the checksum over the **original bytes** up to the attribute's offset. Do not re-encode the parsed message: someone else's padding may not be zero.
2. Require the attribute to be last.
3. Print every line first, then report the failure.
4. Write the matching append function for your encoder: given an encoded message, fix the length field and add a `FINGERPRINT`.

### Check

```bash
printf '00 01 00 14 21 12 a4 42 00 01 02 03 04 05 06 07 08 09 0a 0b 80 22 00 07 67 6c 69 6d 70 73 65 00 80 28 00 04 7a a8 c2 d7' | ./target/debug/glimpse decode
```

```text
Binding request
transaction 000102030405060708090a0b
SOFTWARE "glimpse"
FINGERPRINT ok
```

Change the last `d7` to `d6` and it prints `FINGERPRINT bad`, then `glimpse: check failed` on stderr.

```bash
cargo run -p draugr-harness -- 40 --bin /path/to/glimpse/target/debug/glimpse --stage fingerprint
```

### Hints

<details>
<summary>Hint 1</summary>

[`crc32fast::hash`](https://docs.rs/crc32fast/latest/crc32fast/fn.hash.html) is the whole checksum. The XOR constant is yours to apply.

</details>

### Pitfalls

- Forgetting the XOR with `0x5354554E`.
- Appending the attribute and computing before updating the length.

## Stage 5: Answer a Binding request (`server`)

### Goal

`glimpse serve` answers over UDP with the sender's address, and stops on Ctrl-C (**R7**, **R8**, **R14**).

### Concepts

- [What the server does](SPEC.md#what-the-server-does). Read the response contents table.
- A STUN server keeps **no state**. The answer comes entirely from the request and its source.
- [`UdpSocket::recv_from`](https://doc.rust-lang.org/std/net/struct.UdpSocket.html#method.recv_from) gives you the source; that is the whole trick of STUN.

### Steps

1. Add `serve` with `--host`, `--port` and `--software`.
2. Write the decision function:

   ```rust
   pub fn respond(request: &[u8], source: SocketAddr, settings: &Settings) -> Option<Vec<u8>> { todo!() }
   ```

3. Loop on the socket: receive, decide, send. Errors on one datagram are logged, never fatal.
4. Receive into a buffer **one byte larger** than your limit, so that you can tell a message that is too long from one that exactly fits.
5. Log `listening on <address>` once you are ready.
6. Stop on Ctrl-C. A thread blocked in `recv_from` does not notice a flag, so give the socket a short [read timeout](https://doc.rust-lang.org/std/net/struct.UdpSocket.html#method.set_read_timeout).

### Check

Start the server, then from another terminal send a bare request and dump the answer:

```bash
printf '000100002112a442000102030405060708090a0b' | xxd -r -p | nc -u -w1 127.0.0.1 3478 | xxd
```

```text
00000000: 0101 0018 2112 a442 0001 0203 0405 0607  ....!..B........
00000010: 0809 0a0b 0020 0008 0001 .... 5e12 a443  ..... ......^..C
00000020: 8022 0007 676c 696d 7073 6500            ."..glimpse.
```

The two bytes shown as `....` are `nc`'s port, XORed with `0x2112`.

```bash
cargo run -p draugr-harness -- 40 --bin /path/to/glimpse/target/debug/glimpse --stage server
```

### Hints

<details>
<summary>Hint 1</summary>

[`ctrlc::set_handler`](https://docs.rs/ctrlc/latest/ctrlc/fn.set_handler.html) with an `Arc<AtomicBool>` is enough. After a read timeout, the error kind is `WouldBlock` on some systems and `TimedOut` on others.

</details>

<details>
<summary>Hint 2</summary>

Build responses with an ordinary message value and your encoder, then append `FINGERPRINT` as the last step on the encoded bytes.

</details>

### Pitfalls

- Binding one socket and replying from another: the answer then comes from the wrong port and a NAT drops it.
- Reporting your own address instead of the source.

### Go further

Count requests per source and print the totals when the server stops.

## Stage 6: Discard, refuse and serve old clients (`rules`)

### Goal

The server is silent when it should be, answers 420 for attributes it does not know, and serves RFC 3489 clients (**R9**, **R10**, **R11**).

### Concepts

- [The order of the checks](SPEC.md#what-the-server-does). The order is the specification: a message can fail two of them.
- **Silence** is an answer. Replying to junk makes your server a tool for bouncing traffic at others, and replying to a response can start a loop between two servers.
- Comprehension-required attributes are how an old server says "I cannot do what you asked".

### Steps

1. Turn the table into early returns in your decision function, in order.
2. Collect unknown required types, without repeats, keeping their order.
3. Encode `ERROR-CODE` and `UNKNOWN-ATTRIBUTES`.
4. Handle a missing cookie: keep the four bytes you found, and choose the address attribute by which kind of client it is.
5. Write unit tests that call the decision function directly, one per row of the table.

### Check

```bash
printf '000100082112a442000102030405060708090a0b7fff000261620000' | xxd -r -p | nc -u -w1 127.0.0.1 3478 | xxd
```

```text
00000000: 0111 0030 2112 a442 0001 0203 0405 0607  ...0!..B........
00000010: 0809 0a0b 0009 0015 0000 0414 556e 6b6e  ............Unkn
00000020: 6f77 6e20 4174 7472 6962 7574 6500 0000  own Attribute...
00000030: 000a 0002 7fff 0000 8022 0007 676c 696d  ........."..glim
00000040: 7073 6500                                pse.
```

```bash
cargo run -p draugr-harness -- 40 --bin /path/to/glimpse/target/debug/glimpse --stage rules
```

### Hints

<details>
<summary>Hint 1</summary>

A message without the cookie has a 16-byte transaction ID. Storing "the four bytes at offset 4" as a field of the message makes both kinds the same type.

</details>

### Pitfalls

- Putting `XOR-MAPPED-ADDRESS` in a reply to an old client. It will not understand it.
- Answering an indication that has an unknown attribute.

## Stage 7: Ask a server (`client`)

### Goal

`glimpse query` sends a request and prints your reflexive address (**R16**, **R17**, **R18**, **R19**).

### Concepts

- [What the client does](SPEC.md#what-the-client-does).
- **The transaction ID** is how you know an answer is yours. It must be unpredictable, or anyone who can send you a datagram can lie about your address.
- A [connected UDP socket](https://doc.rust-lang.org/std/net/struct.UdpSocket.html#method.connect) receives only from the peer you named, and learns about ICMP errors.

### Steps

1. Add `query` with `--host`, `--port`, `--bind` and `--software`.
2. Fill a 12-byte ID with [`getrandom::fill`](https://docs.rs/getrandom/latest/getrandom/fn.fill.html).
3. Resolve the host with [`ToSocketAddrs`](https://doc.rust-lang.org/std/net/trait.ToSocketAddrs.html), then bind a socket of the same address family and connect it.
4. Receive until a datagram **counts**. Everything else is ignored, not an error.
5. Take the address out of the response, or turn an error response into your error type.
6. Put a timeout on the receive. For now, one send and one long wait will do; stage 8 fixes that.

### Check

With your server running:

```bash
./target/debug/glimpse query --bind 127.0.0.1:40000
```

```text
127.0.0.1:40000
```

```bash
cargo run -p draugr-harness -- 40 --bin /path/to/glimpse/target/debug/glimpse --stage client
```

### Hints

<details>
<summary>Hint 1</summary>

Write "does this datagram count?" as a function that returns `Option<Message>`. It is easy to test, and stages 9 and 11 reuse it.

</details>

<details>
<summary>Hint 2</summary>

An unspecified IPv4 socket cannot send to an IPv6 server. Match on the server address to choose what to bind.

</details>

### Pitfalls

- Treating a stray datagram as a failure. An attacker, or a late answer, should not end your transaction.
- Accepting your own request echoed back.

### Go further

Add `--verbose` logging of the local address next to the mapped one.

## Stage 8: Retransmit and give up (`retransmit`)

### Goal

A lost datagram no longer matters, and a silent server is reported on a fixed schedule (**R20**).

### Concepts

- [Timing and retransmission](SPEC.md#timing-and-retransmission). Work through the default schedule until you can derive 39.5 s.
- **Exponential backoff**: each wait is twice the last, so that a struggling network gets less traffic, not more.
- A deadline is different from a socket timeout: the socket timeout restarts with every datagram.

### Steps

1. Add `--rto`, `--rc` and `--rm`.
2. Compute the waits from them as a plain list and unit test it, with no socket.
3. For each wait: send, then receive until a counting response or until the deadline, setting the socket timeout to **the time left**.
4. Report *connection refused* at once.
5. Use overflow-safe arithmetic: `--rc 20` doubles a long way.

### Check

With nothing listening:

```bash
./target/debug/glimpse query --port 3999
```

```text
glimpse: cannot reach 127.0.0.1:3999: Connection refused (os error 61)
```

A listener that never answers shows the schedule. In one terminal:

```bash
nc -u -l 3999 > /dev/null
```

and in another:

```bash
./target/debug/glimpse query --port 3999 --rto 100 --rc 3 --rm 4
```

```text
glimpse: no response from 127.0.0.1:3999 after 3 requests
```

(That is the message on macOS. The wording of the *refused* message is yours; the harness checks only the `glimpse:` prefix.)

```bash
cargo run -p draugr-harness -- 40 --bin /path/to/glimpse/target/debug/glimpse --stage retransmit
```

### Hints

<details>
<summary>Hint 1</summary>

Take an [`Instant`](https://doc.rust-lang.org/std/time/struct.Instant.html) deadline and ask `checked_duration_since(Instant::now())` for the time left. `set_read_timeout` rejects a zero duration, so treat "no time left" separately.

</details>

### Pitfalls

- A new transaction ID on each retransmission. It is the same transaction: send the same bytes.
- Letting junk extend the wait.

### Go further

Measure the round trip time, but only for transactions that needed no retransmission (Karn's algorithm: otherwise you cannot tell which send was answered).

## Stage 9: STUN over TCP (`tcp`)

### Goal

The server answers over TCP on the same port, and `query --transport tcp` uses it (**R7**, **R12**, **R21**).

### Concepts

- [Framing](SPEC.md#framing). The length field you have been checking is now the only thing that separates messages.
- [`Read::read_exact`](https://doc.rust-lang.org/std/io/trait.Read.html#method.read_exact) gathers a message however it was split.
- A stream that has lost framing cannot be recovered. Close it.

### Steps

1. Write one function that reads one message from any `Read`. Both sides use it. Test it with a reader that returns one byte at a time.
2. Check the header **before** reading the body, so that a bad length cannot make you wait for or allocate anything.
3. Bind a `TcpListener` next to the UDP socket, and give each connection a thread.
4. Feed each message to the same decision function, with the peer address as the source.
5. Make the accept loop stop on Ctrl-C too.
6. In the client, add `--transport` and `--timeout`. The timeout covers connecting and reading.

### Check

```bash
./target/debug/glimpse query --transport tcp
```

```text
127.0.0.1:49877
```

(Your port will differ.)

```bash
cargo run -p draugr-harness -- 40 --bin /path/to/glimpse/target/debug/glimpse --stage tcp
```

### Hints

<details>
<summary>Hint 1</summary>

[`TcpListener::set_nonblocking`](https://doc.rust-lang.org/std/net/struct.TcpListener.html#method.set_nonblocking) with a short sleep is the simplest accept loop that can notice a flag. On some systems an accepted stream inherits the non-blocking mode, so set it back.

</details>

<details>
<summary>Hint 2</summary>

[`TcpStream::connect_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.connect_timeout) limits the connect.

</details>

### Pitfalls

- Assuming one `read` returns one message.
- Giving `read_exact` only a socket timeout: a sender that trickles one byte at a time resets it for ever. Stage 13 closes this.

## Stage 10: Check message integrity (`integrity`)

### Goal

`decode --password` verifies `MESSAGE-INTEGRITY` and `MESSAGE-INTEGRITY-SHA256` against the RFC's samples (**R2**, **R6**).

### Concepts

- [Integrity](SPEC.md#message-integrity-and-message-integrity-sha256). Read the table of length fields twice. This is where most implementations go wrong.
- **HMAC** is not the same as hashing the password together with the message.
- **Constant-time comparison**: comparing with `==` stops at the first wrong byte, and the time it takes tells an attacker how close a guess was.

### Steps

1. Write one function that produces the bytes to be hashed for an attribute at a given offset: a copy of everything before it, with the length field patched.
2. Compute HMAC-SHA1 or HMAC-SHA256 over that.
3. Verify with [`Mac::verify_slice`](https://docs.rs/hmac/latest/hmac/trait.Mac.html#tymethod.verify_slice), which compares in constant time.
4. Add `--password` to `decode`, read from `GLIMPSE_PASSWORD` too.
5. Write the matching append function for your encoder, and unit test that appending then verifying succeeds with `FINGERPRINT` added afterwards.

### Check

The request from RFC 5769 section 2.1:

```bash
printf '000100582112a442b7e7a701bc34d686fa87dfae802200105354554e207465737420636c69656e74002400046e0001ff80290008932ff9b151263b36000600096576746a3a68367659202020000800149aeaa70cbfd8cb56781ef2b5b2d3f249c1b571a280280004e57a3bcf' | ./target/debug/glimpse decode --password VOkJxbRl1RmTxUk/WvJxBt
```

```text
Binding request
transaction b7e7a701bc34d686fa87dfae
SOFTWARE "STUN test client"
0x0024 (4 bytes)
0x8029 (8 bytes)
USERNAME "evtj:h6vY"
MESSAGE-INTEGRITY ok
FINGERPRINT ok
```

```bash
cargo run -p draugr-harness -- 40 --bin /path/to/glimpse/target/debug/glimpse --stage integrity
```

### Hints

<details>
<summary>Hint 1</summary>

`Hmac<Sha1>` and `Hmac<Sha256>` share the [`Mac`](https://docs.rs/hmac/latest/hmac/trait.Mac.html) and `KeyInit` traits, so one generic helper serves both.

</details>

<details>
<summary>Hint 2</summary>

If the SHA-1 sample fails, print the length field of the bytes you hashed. In that message it should *not* count the eight bytes of `FINGERPRINT`.

</details>

### Pitfalls

- Patching the length in the original buffer and forgetting to put it back. Patch a copy.
- Zeroing the integrity value and hashing it too. Hashing stops **before** the attribute.

## Stage 11: Short-term credentials (`auth`)

### Goal

The server can require a user name and password, and the client can supply them and check the answer (**R8**, **R15**, **R19**, **R22**).

### Concepts

- [Authentication](SPEC.md#what-the-server-does) on the server and [integrity of responses](SPEC.md#what-the-client-does) on the client.
- **Mutual authentication**: the server proves it knows the password by signing its answer.
- The **ignore-after** rule: bytes past the integrity value are not covered by it, so they must not affect anything.

### Steps

1. Add `--username` and `--password` to `serve` and `query`, and `--integrity` to `query`.
2. In the decision function, add the checks between the fingerprint and unknown-attribute steps.
3. Drop the unprotected attributes after decoding, in one place, before anyone looks at them.
4. Sign successful and 420 responses with the kind you verified. Append in this order: attributes, integrity, fingerprint.
5. In the client, make the counting function check integrity. Remember that a response failed it, so that you can report that instead of a timeout.

### Check

```bash
./target/debug/glimpse serve --username alice --password secret
```

```bash
./target/debug/glimpse query --username alice --password wrong
```

```text
glimpse: error 401: Unauthenticated
```

```bash
cargo run -p draugr-harness -- 40 --bin /path/to/glimpse/target/debug/glimpse --stage auth
```

### Hints

<details>
<summary>Hint 1</summary>

"Which integrity did this message pass?" makes a good return type for the server's check: it tells you what to sign the response with.

</details>

### Pitfalls

- Signing a 400 or 401. You have not established which password to use.
- Accepting an unsigned *success* response because unsigned *401* is allowed.
- Logging the password, including with `{:?}` on a settings struct.

### Go further

Read about [long-term credentials](https://www.rfc-editor.org/rfc/rfc8489#section-9.2) and work out what the nonce adds.

## Stage 12: Probe how you are mapped (`probe`)

### Goal

`glimpse probe` asks two servers from one socket and names the mapping behavior (**R23**, **R24**).

### Concepts

- A NAT maps your socket to a public address. Whether it uses the **same** one for every destination decides whether peers can reach you: [RFC 4787 section 4.1](https://www.rfc-editor.org/rfc/rfc4787#section-4.1).
- It must be one socket. Two sockets are two mappings, and the test would mean nothing.
- A socket bound to "any address" does not know its own address until the system chooses a route.

### Steps

1. Change your transaction code so that it takes a socket, instead of making one. It now talks to an unconnected socket too, so check the source of each datagram yourself.
2. Bind once, run both transactions.
3. Find your local address: [connecting](https://doc.rust-lang.org/std/net/struct.UdpSocket.html#method.connect) a second, temporary UDP socket sends nothing, but makes the system pick a source address you can read with `local_addr`.
4. Put the verdict in a pure function of three addresses and test it.

### Check

Run two servers, on ports 3478 and 3479, then:

```bash
./target/debug/glimpse probe 127.0.0.1:3478 127.0.0.1:3479 --bind 127.0.0.1:40000
```

```text
local 127.0.0.1:40000
mapped 127.0.0.1:40000 from 127.0.0.1:3478
mapped 127.0.0.1:40000 from 127.0.0.1:3479
mapping: no NAT
```

```bash
cargo run -p draugr-harness -- 40 --bin /path/to/glimpse/target/debug/glimpse --stage probe
```

### Hints

<details>
<summary>Hint 1</summary>

The local address's port comes from the socket you use; only its IP address comes from the temporary one.

</details>

### Pitfalls

- Taking the first address of the second name. `localhost` may give `::1`, which an IPv4 socket cannot send to.
- Reading "endpoint-independent" as "reachable". The router's *filtering* can still drop a stranger's packets.

### Go further

Try two public STUN servers that you are allowed to use, from your home network and from a phone's hotspot, and compare.

## Stage 13: Configuration, limits and help (`finish`)

### Goal

A tool you could hand to someone else (**R13**, **R25**, **R26**).

### Concepts

- [Configuration precedence](SPEC.md#configuration).
- **Bounded work**: every connection costs a thread, so count them and time them out.
- A **deadline per message**, not per read, is what stops a slow sender.

### Steps

1. Define the settings as a struct of `Option`s for each layer and merge them: flag or environment (clap does both), then file, then default. Validate **after** merging, so that every source gets the same checks. Use `#[serde(deny_unknown_fields)]`.
2. Exit 2 for configuration errors and 1 for the rest.
3. Count connections and close the extra ones at once. Release the count however the thread ends, including by panic.
4. Give each message a deadline, and set the socket timeout to the time left before every read.
5. Read through the "production grade" list: no `unwrap` on input or I/O, clippy clean, tests for the parser and over loopback.

### Check

```bash
printf 'colour = 1\n' > bad.toml
```

```bash
./target/debug/glimpse serve --config bad.toml
```

It exits 2 and names the unknown key.

```bash
cargo run -p draugr-harness -- 40 --bin /path/to/glimpse/target/debug/glimpse
```

All stages pass.

```bash
cargo clippy --all-targets -- -D warnings
```

```bash
cargo test
```

### Hints

<details>
<summary>Hint 1</summary>

A guard value whose [`Drop`](https://doc.rust-lang.org/std/ops/trait.Drop.html) decrements an `AtomicUsize` releases the slot on every path.

</details>

<details>
<summary>Hint 2</summary>

Your message reader from stage 9 takes any `Read`. A small wrapper that implements `Read`, holds a deadline and adjusts the socket's timeout before each call gives you the deadline without changing the reader.

</details>

### Pitfalls

- Validating only the flags, so that a bad value in the file slips through.
- A spare thread per refused connection. Just drop it.

### Go further

- Listen on `::` and check that an IPv4 client is still reported as IPv4.
- Add `ALTERNATE-SERVER` ([section 10](https://www.rfc-editor.org/rfc/rfc8489#section-10)).
- Add a second public address and `CHANGE-REQUEST` from [RFC 5780](https://www.rfc-editor.org/rfc/rfc5780) to test filtering behavior.
