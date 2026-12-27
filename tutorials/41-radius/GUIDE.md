# 41. RADIUS server and test client: guide

Twelve stages. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R7** refer to it.

You build the server first, because a server's replies are completely determined by the request: the harness can check every byte. The client comes in the second half.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new warden
```

```bash
cd warden
```

Add these dependencies to `Cargo.toml`:

```toml
[dependencies]
anyhow = "1.0.105"
clap = { version = "4.6.10", features = ["derive", "env"] }
ctrlc = { version = "3.5.4", features = ["termination"] }
env_logger = "0.11.13"
getrandom = "0.4.4"
hmac = "0.13.0"
log = "0.4.35"
md-5 = "0.11.0"
serde = { version = "1.0.230", features = ["derive"] }
subtle = "2.6.1"
thiserror = "2.0.24"
toml = "1.2.3"
```

| Crate | Why |
|---|---|
| [`clap`](https://docs.rs/clap) | Command line parsing; its `env` feature reads environment variables too |
| [`thiserror`](https://docs.rs/thiserror), [`anyhow`](https://docs.rs/anyhow) | Error types in the library, context in the binary |
| [`log`](https://docs.rs/log), [`env_logger`](https://docs.rs/env_logger) | Diagnostics on stderr |
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | The configuration file |
| [`md-5`](https://docs.rs/md-5), [`hmac`](https://docs.rs/hmac) | The hash functions the protocol is built on. The crate is named `md-5`; you write `use md5::...` |
| [`subtle`](https://docs.rs/subtle) | Comparing secrets without leaking them through timing |
| [`getrandom`](https://docs.rs/getrandom) | Random bytes from the operating system, fit for security |
| [`ctrlc`](https://docs.rs/ctrlc) | Running your code on Ctrl-C (stage 12) |

Do not add a RADIUS crate: the packet is the lesson. Writing MD5 yourself is not the lesson, so take that from a crate.

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs     parse arguments, set up logging, call the library, choose the exit code
  lib.rs      declares the modules
  packet.rs   packets and attributes; bytes in, bytes out, no I/O
  crypto.rs   the digests, password hiding and CHAP; pure functions
  server.rs   the receive loop and the decision for each request
  cache.rs    stored replies and waiting challenges
  client.rs   building requests, waiting, checking replies
  config.rs   the configuration file and precedence
```

Keep `packet.rs` and `crypto.rs` free of sockets. You can then unit test the hard parts against the [byte dumps in the spec](SPEC.md#example-sessions).

To run the harness, stay in the Draugr repository and point it at your binary:

```bash
cargo run -p draugr-harness -- 41 --bin /path/to/warden/target/debug/warden --stage cli
```

`--stage` runs every stage up to and including the one named, so earlier work stays checked. Run `cargo build` in your project first. In a failure, packets are shown in hex; keep the [field table](SPEC.md#message-format) next to you.

Run these in your project as you go, not only at the end:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

## Stage 1: Command line and configuration (`cli`)

### Goal

`warden serve --config <file>` loads a checked configuration, binds its UDP port and says so (**R1**, **R2**, **R3**). It reads datagrams and throws them away.

### Concepts

- **Parse, don't validate.** Turn the file into types that cannot hold nonsense: an [`Ipv4Addr`](https://doc.rust-lang.org/std/net/struct.Ipv4Addr.html) rather than a string, a map keyed by address rather than a list you search and hope is unique.
- **Precedence** is easiest when each source produces optional values: flags and environment from `clap`, then the file, then defaults.

### Steps

1. Define the [command line](SPEC.md#command-line) with `clap`'s derive API, both subcommands. `auth` may do nothing yet, but give it all its flags.
2. Load the [configuration](SPEC.md#configuration) with `serde`. Reject unknown keys, at every level. Both `[[client]]` and `[[user.vendor]]` are arrays of tables.
3. Check what `serde` cannot: empty secrets, duplicates, lengths, at least one client. Every message names the offending thing.
4. Turn on `env_logger` in `main`, at `info` when `RUST_LOG` is unset.
5. Bind a [`UdpSocket`](https://doc.rust-lang.org/std/net/struct.UdpSocket.html), log `listening on ...` with the address the socket reports, and loop on `recv_from`.

### Check

```bash
cargo run -p draugr-harness -- 41 --bin /path/to/warden/target/debug/warden --stage cli
```

### Hints

<details>
<summary>Hint 1</summary>

[`#[serde(deny_unknown_fields)]`](https://serde.rs/container-attrs.html#deny_unknown_fields) and `#[serde(default)]` do most of the work. An error from `toml` already names the unknown key.
</details>

<details>
<summary>Hint 2</summary>

To give an error context in the binary without losing the cause, use [`anyhow::Context`](https://docs.rs/anyhow/latest/anyhow/trait.Context.html). Print the chain with the `{:#}` format.
</details>

### Pitfalls

- Deriving `Debug` on a struct that holds passwords, then logging the whole configuration. See **R26**; fix it now, not at the end.
- `deny_unknown_fields` on the outer struct only.

### Go further

Accept host names in `[[client]]` and resolve them at start. What should happen when a name has several addresses?

## Stage 2: Read a request and answer it (`answer`)

### Goal

Every well-formed `Access-Request` from a known client is answered with a correctly signed `Access-Reject` (**R4**, **R5**, **R6**, **R9**). Refusing everybody is a fine first policy.

### Concepts

- **Length is a claim.** The datagram may be longer (padding) or shorter (truncated) than the field says. Each attribute makes the same kind of claim.
- **The two digests** of a reply, and the order they are computed in: [authenticators](SPEC.md#the-two-authenticators) and [Message-Authenticator](SPEC.md#message-authenticator).
- **HMAC** is a way to key a hash that stays sound even where the plain hash has weaknesses. [RFC 2104, section 2](https://www.rfc-editor.org/rfc/rfc2104#section-2) is short.

### Steps

1. In `packet.rs`, define a packet and an attribute as types, with parsing and encoding. Give each way of failing its own `thiserror` variant. These signatures are a starting point:

   ```rust,ignore
   pub struct Packet {
       // code, identifier, authenticator, attributes
   }

   impl Packet {
       pub fn parse(datagram: &[u8]) -> Result<Self, ParseError> {
           todo!()
       }

       pub fn encode(&self) -> Result<Vec<u8>, EncodeError> {
           todo!()
       }
   }
   ```

2. Unit test parsing on the spec's dumps, then on every truncation of one of them. Nothing may panic.
3. In the server, look the source address up among the clients. Unknown: drop, and log why.
4. Write one function that turns a reply's code and attributes, the request and the secret into the bytes to send. Follow the spec's order of computation exactly. Unit test it against the `Access-Reject` dump.
5. Answer every surviving request with it.

### Check

```bash
cargo run -p draugr-harness -- 41 --bin /path/to/warden/target/debug/warden --stage answer
```

You can also send the spec's first request by hand. Start the server with the sample configuration, then:

```bash
echo "01010046000102030405060708090a0b0c0d0e0f5012029ba661217bc83e5ef0788b72e8b5fb01066e656d6f0212f79c6abe15931d7f7e3207240014828b200877617264656e" | xxd -r -p | nc -u -w1 127.0.0.1 1812 | xxd
```

It prints the `Access-Reject` dump from the spec.

### Hints

<details>
<summary>Hint 1</summary>

[`slice::get`](https://doc.rust-lang.org/std/primitive.slice.html#method.get) and [`split_at_checked`](https://doc.rust-lang.org/std/primitive.slice.html#method.split_at_checked) return `None` where indexing would panic. A parser can be a loop that shortens a slice until it is empty.
</details>

<details>
<summary>Hint 2</summary>

A digest over several pieces needs no concatenation: call [`update`](https://docs.rs/md-5/latest/md5/) once for each. For example, `Md5::new()`, two calls to `update`, then `finalize()`. For the HMAC, the methods you need come from the `KeyInit` and `Mac` traits of [`hmac`](https://docs.rs/hmac).
</details>

<details>
<summary>Hint 3</summary>

You need to know where in the encoded bytes the `Message-Authenticator` value sits. Because you always put it first, the answer is a constant.
</details>

### Pitfalls

- A receive buffer of exactly the size you expect. `recv_from` silently cuts a longer datagram.
- Computing the Response Authenticator first. It covers the `Message-Authenticator`, so it comes last.
- Returning from the receive loop on a bad packet. Nothing from the network may end the server.

### Go further

Count dropped packets by reason and log the totals every minute, only when they changed.

## Stage 3: Check the Message-Authenticator (`integrity`)

### Goal

Forged, altered and unsigned requests are dropped (**R7**, **R8**), and `Proxy-State` comes back (**R10**).

### Concepts

- **What the attack did.** [BlastRADIUS](https://www.blastradius.fail/) let someone between NAS and server turn a reject into an accept without knowing the secret, by crafting data that ended up in an unsigned request and was echoed in the reply. An HMAC on the request stops the crafting.
- **Verifying a signature that is inside the signed data**: compute over a copy with that part zeroed.
- **Secure defaults.** The exemption for old devices exists, but has to be asked for.

### Steps

1. Keep the received bytes. Verify against them, not against a re-encoding of what you parsed.
2. Find the attribute wherever it is. More than one, or the wrong size, drops the packet.
3. Compare in constant time.
4. Apply the client's `require_message_authenticator` rule, including its [`Proxy-State` condition](SPEC.md#requests-the-server-accepts).
5. Copy every `Proxy-State` into the reply, in order.

### Check

```bash
cargo run -p draugr-harness -- 41 --bin /path/to/warden/target/debug/warden --stage integrity
```

### Hints

<details>
<summary>Hint 1</summary>

[`Mac::verify_slice`](https://docs.rs/hmac/latest/hmac/) compares in constant time for you.
</details>

<details>
<summary>Hint 2</summary>

Let your parser record, for each attribute, the offset where its value begins. Zeroing is then a [`fill`](https://doc.rust-lang.org/std/primitive.slice.html#method.fill) on a copy.
</details>

### Pitfalls

- Including padding bytes, past `Length`, in the HMAC.
- Comparing with `==`. It stops at the first wrong byte, and the time taken tells an attacker how far they got.

### Go further

Read [section 4 of the draft](https://datatracker.ietf.org/doc/draft-ietf-radext-deprecating-radius/) and explain to yourself why the position of the attribute matters in replies but not in requests.

## Stage 4: Verify a PAP password (`pap`)

### Goal

The right password gets an `Access-Accept` (**R11**, **R12**, **R14**).

### Concepts

- [**Password hiding**](SPEC.md#user-password-pap): a chain of MD5 blocks XORed over the password. XOR is its own undo, but notice which bytes feed the next hash on each side.
- **Say nothing extra.** A server that answers "no such user" and "wrong password" differently tells an attacker which names exist.

### Steps

1. In `crypto.rs`, write the revealing function and, while you are there, the hiding one; the client needs it in stage 7:

   ```rust,ignore
   pub fn hide_password(password: &[u8], secret: &[u8], authenticator: &[u8; 16]) -> Vec<u8> {
       todo!()
   }

   pub fn reveal_password(hidden: &[u8], secret: &[u8], authenticator: &[u8; 16]) -> Option<Vec<u8>> {
       todo!()
   }
   ```

2. Unit test that one undoes the other for lengths 0, 1, 15, 16, 17 and 128, and that your hidden bytes match the spec's dump.
3. In the server, write the [checks](SPEC.md#requests-the-server-accepts) 6 to 9 as one function that returns a decision, separate from building the reply.
4. Compare passwords in constant time.

### Check

```bash
cargo run -p draugr-harness -- 41 --bin /path/to/warden/target/debug/warden --stage pap
```

### Hints

<details>
<summary>Hint 1</summary>

[`chunks`](https://doc.rust-lang.org/std/primitive.slice.html#method.chunks) walks 16 bytes at a time, and [`zip`](https://doc.rust-lang.org/std/iter/trait.Iterator.html#method.zip) pairs two byte sequences for XOR.
</details>

<details>
<summary>Hint 2</summary>

See [`ConstantTimeEq`](https://docs.rs/subtle/latest/subtle/trait.ConstantTimeEq.html). Slices of different lengths are simply unequal.
</details>

### Pitfalls

- Chaining on the revealed block where the hidden one is meant. A password of 16 bytes or fewer still works, so only the longer test catches it.
- Accepting a `User-Password` of 15 or 144 bytes.
- Treating the password as a `String`. It is bytes.

### Go further

Store a salted slow hash instead of the password, using a crate such as [`argon2`](https://docs.rs/argon2). Then read stage 6 and see what you lose.

## Stage 5: Send reply attributes (`attributes`)

### Goal

An `Access-Accept` carries what the user is entitled to (**R10**, **R15**).

### Concepts

- **Typed values** share one wire shape. An `enum` of value kinds keeps the encoding in one place. See [value types](SPEC.md#attribute-value-types).
- **Nesting**: [`Vendor-Specific`](SPEC.md#attributes) is a little attribute list inside an attribute, behind a vendor number.

### Steps

1. Turn a user's configured values into attributes, in the [spec's order](SPEC.md#replies).
2. Encode `Vendor-Specific`. Check its lengths against the 253-byte limit where the configuration is loaded, not while serving.
3. Make encoding fail, rather than truncate, when a packet would pass 4096 bytes or a value 253. Do not send such a reply.

### Check

```bash
cargo run -p draugr-harness -- 41 --bin /path/to/warden/target/debug/warden --stage attributes
```

### Hints

<details>
<summary>Hint 1</summary>

[`u8::try_from`](https://doc.rust-lang.org/std/convert/trait.TryFrom.html) makes an oversized length an error you must handle. `as u8` would wrap around silently.
</details>

### Pitfalls

- Sending user attributes with a reject.
- Writing the vendor number as three bytes. The field is four; the first is zero.

### Go further

Add `Class` (code 25) and `Filter-Id` (code 11) to the configuration.

## Stage 6: Verify a CHAP response (`chap`)

### Goal

Users can log in with CHAP (**R13**).

### Concepts

[CHAP](SPEC.md#chap) turns the question around: instead of receiving the password and checking it, you compute what a holder of the password would have answered.

### Steps

1. Add a function in `crypto.rs` for the response digest, and test it against the CHAP dump.
2. Choose the challenge: the attribute if present, else the Request Authenticator.
3. Extend your decision function. Both kinds of password, or neither, is a reject.

### Check

```bash
cargo run -p draugr-harness -- 41 --bin /path/to/warden/target/debug/warden --stage chap
```

### Hints

<details>
<summary>Hint 1</summary>

An `enum` with one variant per credential, built from the attributes, lets `match` make sure you handle each.
</details>

### Pitfalls

- Using the packet's Identifier in place of the first byte of `CHAP-Password`. They may differ.
- Doing less work for an unknown user than for a wrong password. How much would that reveal here?

### Go further

Why does a NAS that uses the Request Authenticator as the challenge depend on a proxy leaving that field alone? [RFC 2865, section 2.3](https://www.rfc-editor.org/rfc/rfc2865#section-2.3).

## Stage 7: Build an Access-Request (`request`)

### Goal

`warden auth` sends a correct request (**R19**, **R20**).

### Concepts

- **Unpredictable numbers.** The spec explains why the [Request Authenticator](SPEC.md#the-two-authenticators) must be random in the cryptographic sense.
- **Test seams.** `--id` and `--authenticator` make a random protocol reproducible. Keep such seams narrow and obvious.

### Steps

1. Give `clap` a parser for the 32 hex digits and range checks for the rest.
2. Get the password from the flag, the environment or standard input, and the secret from flag, environment or file.
3. Build the packet with your types, for both `--method` values, in the [order of **R19**](SPEC.md#behavior). The `Message-Authenticator` is computed over the finished request.
4. Bind a UDP socket to a port the system chooses, [`connect`](https://doc.rust-lang.org/std/net/struct.UdpSocket.html#method.connect) it to the server, and send. For now, then report `no reply` and exit 1.

### Check

Catch one datagram in a file:

```bash
nc -u -l 127.0.0.1 1812 > request.bin
```

In another terminal:

```bash
cargo run -q -- auth nemo --secret testing123 --password arctangent --id 1 --authenticator 000102030405060708090a0b0c0d0e0f
```

It reports `error: no reply from 127.0.0.1:1812`. Stop `nc` with Ctrl-C, then:

```bash
xxd request.bin
```

It shows the spec's [PAP request](SPEC.md#a-pap-login). Then:

```bash
cargo run -p draugr-harness -- 41 --bin /path/to/warden/target/debug/warden --stage request
```

### Hints

<details>
<summary>Hint 1</summary>

[`getrandom::fill`](https://docs.rs/getrandom/latest/getrandom/fn.fill.html) fills a byte array. [`u8::from_str_radix`](https://doc.rust-lang.org/std/primitive.u8.html#method.from_str_radix) reads two hex digits, but check that the string is ASCII before you slice it.
</details>

<details>
<summary>Hint 2</summary>

[`BufRead::read_line`](https://doc.rust-lang.org/std/io/trait.BufRead.html#method.read_line) returns 0 at end of input, and keeps the line ending.
</details>

### Pitfalls

- `trim()` on a password: spaces may be part of it. Remove only the line ending.
- Slicing a `&str` by byte index when it may hold non-ASCII text.

### Go further

Prompt for the password on a terminal without echoing it.

## Stage 8: Check and print the reply (`replies`)

### Goal

`auth` believes only real replies, prints them, and exits with a useful code (**R21**, **R22**).

### Concepts

- **A UDP socket is open to anyone.** Read [what the client accepts](SPEC.md#what-the-client-accepts). Ignoring a bad datagram is different from failing on it: a forger must not be able to end your login.
- **Remote text is hostile.** Escape sequences in a `Reply-Message` can rewrite your terminal.

### Steps

1. Write a function from datagram, request and secret to "a verified reply" or "not for me". Reuse your parsing.
2. Receive until one is accepted or your time is up. The deadline is for the whole wait, however many bad packets arrive.
3. Print as the spec's [output table](SPEC.md#client-output) says.
4. Return the outcome to `main`, and let `main` choose the [exit code](SPEC.md#errors-and-exit-codes).

### Check

With your server running on the sample configuration:

```bash
cargo run -q -- auth nemo --secret testing123 --password arctangent
```

```text
Access-Accept
```

```bash
cargo run -p draugr-harness -- 41 --bin /path/to/warden/target/debug/warden --stage replies
```

### Hints

<details>
<summary>Hint 1</summary>

[`Instant`](https://doc.rust-lang.org/std/time/struct.Instant.html) for the deadline, and [`set_read_timeout`](https://doc.rust-lang.org/std/net/struct.UdpSocket.html#method.set_read_timeout) with what is left before each receive. A timeout of zero is an error.
</details>

<details>
<summary>Hint 2</summary>

[`String::from_utf8_lossy`](https://doc.rust-lang.org/std/string/struct.String.html#method.from_utf8_lossy) and [`char::is_control`](https://doc.rust-lang.org/std/primitive.char.html#method.is_control).
</details>

### Pitfalls

- Restarting the full timeout after each ignored datagram.
- Calling [`std::process::exit`](https://doc.rust-lang.org/std/process/fn.exit.html) deep in the library. Destructors do not run, and tests cannot call the function.

### Go further

Add `--json` output.

## Stage 9: Retransmit (`retransmit`)

### Goal

A lost packet no longer fails the login (**R23**).

### Concepts

- **The same request, not a new one.** Same bytes, same source port: that is how the server can tell it is a repeat.
- **Backoff and jitter** keep a thousand devices from retrying in lockstep after a power cut. [RFC 5080, section 2.2.1](https://www.rfc-editor.org/rfc/rfc5080#section-2.2.1).

### Steps

1. Encode once. Send that buffer on each attempt, on the same socket.
2. Double the wait, cap it, and add the random variation. Keep the schedule in a function of its own so that you can unit test it.
3. A "port unreachable" from the system is one more reason to keep waiting and retry, not to give up at once.

### Check

With no server running:

```bash
time cargo run -q -- auth nemo --secret testing123 --password arctangent --timeout-ms 200 --retries 2
```

```text
error: no reply from 127.0.0.1:1812
```

It takes about 1.4 seconds (200 + 400 + 800 ms), plus start-up.

```bash
cargo run -p draugr-harness -- 41 --bin /path/to/warden/target/debug/warden --stage retransmit
```

### Hints

<details>
<summary>Hint 1</summary>

[`Duration::mul_f64`](https://doc.rust-lang.org/std/time/struct.Duration.html#method.mul_f64) scales a wait by a factor near 1.
</details>

<details>
<summary>Hint 2</summary>

On a connected UDP socket, an ICMP error surfaces as an `Err` from `recv` or `send` with kind [`ConnectionRefused`](https://doc.rust-lang.org/std/io/enum.ErrorKind.html). It may come at once, so make sure it cannot turn your loop into a busy one.
</details>

### Pitfalls

- Choosing a new authenticator for each attempt.
- Waiting `retries` times instead of `retries + 1`.

### Go further

Add a second server to fail over to, and decide whether the Identifier and authenticator may be kept.

## Stage 10: Challenge and response (`challenge`)

### Goal

Users with a `code` are asked for it, and `auth` can answer (**R16**, **R17**, **R24**).

### Concepts

- **State without a connection.** The server must remember between two unrelated datagrams that the password was already right. See [challenge and response](SPEC.md#challenge-and-response).
- **A token is a capability.** Whoever presents it skips the password, so it must be unguessable, bound to one user and device, short-lived and single-use.

### Steps

1. In `cache.rs`, keep waiting challenges: from `State` to who it belongs to and when it expires. Bound the number. Pass the current time in as an argument, so that expiry can be tested without sleeping.
2. Make your decision function able to say "challenge", and handle requests that carry a `State` on their own path.
3. In the client, on a challenge, print it, get the answer, build a second request and run it through the same send-and-wait code.

### Check

With a user that has a `code`:

```bash
cargo run -q -- auth flopsy --secret testing123 --password arctangent --answer 246810
```

The output is as in the [README](README.md). Then:

```bash
cargo run -p draugr-harness -- 41 --bin /path/to/warden/target/debug/warden --stage challenge
```

### Hints

<details>
<summary>Hint 1</summary>

A [`HashMap`](https://doc.rust-lang.org/std/collections/struct.HashMap.html) gives lookup and a [`VecDeque`](https://doc.rust-lang.org/std/collections/struct.VecDeque.html) of keys in arrival order gives you the oldest. The single-threaded server needs no lock.
</details>

<details>
<summary>Hint 2</summary>

[`HashMap::remove`](https://doc.rust-lang.org/std/collections/struct.HashMap.html#method.remove) both looks up and uses up.
</details>

<details>
<summary>Hint 3</summary>

In the client, one function that does "build, send, wait, verify" for a given credential makes the challenge loop a few lines long.
</details>

### Pitfalls

- Removing the `State` only when the answer is right. That allows unlimited guesses at the code.
- Sending the second request with the first one's authenticator.
- A server that keeps challenging can loop a client forever. The spec sets a limit.

### Go further

Replace the fixed code with a real time-based one ([RFC 6238](https://www.rfc-editor.org/rfc/rfc6238)).

## Stage 11: Answer a retransmission once (`duplicates`)

### Goal

A repeated request gets the stored reply and nothing happens twice (**R18**).

### Concepts

Your client now repeats requests. Suppose an `Access-Accept` to a challenge answer is lost: the retransmission carries a `State` you have already used up. Without memory, the user who typed everything correctly is rejected. See [timing](SPEC.md#timing).

### Steps

1. Add the reply cache: key from the address, port and Identifier; value with the Request Authenticator, the reply bytes and an expiry.
2. Consult it after checks 1 to 5 and before any decision.
3. Store what you sent.

### Check

```bash
cargo run -p draugr-harness -- 41 --bin /path/to/warden/target/debug/warden --stage duplicates
```

### Hints

<details>
<summary>Hint 1</summary>

The full [`SocketAddr`](https://doc.rust-lang.org/std/net/enum.SocketAddr.html) holds address and port, and is hashable.
</details>

<details>
<summary>Hint 2</summary>

This cache and the challenge store have the same needs: expiry and a size limit. A small generic type serves both.
</details>

### Pitfalls

- Consulting the cache before verifying the packet. A forger could then replace or read entries.
- Keying by address alone, or forgetting the authenticator, so that the client's 257th request gets the first one's answer.

### Go further

Handle requests on a pool of threads. What must happen to a duplicate that arrives while the original is still being processed?

## Stage 12: Shutdown and secrets (`finish`)

### Goal

Ctrl-C stops the server cleanly, settings work from every source, and no log holds a secret (**R2**, **R25**, **R26**).

### Concepts

A blocking `recv_from` does not notice that you want to stop. A read timeout lets the loop look at a flag now and then.

### Steps

1. Set a shared flag from the Ctrl-C handler and check it in the receive loop.
2. Check each setting for [precedence](SPEC.md#configuration) from flag, environment, file and default.
3. Run the server with `RUST_LOG=trace`, log in, fail, and read every line it wrote.
4. Warn about short secrets, without printing them.
5. Run `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test`. Add integration tests that run your server on port 0 and your client against it, in one process.

### Check

```bash
cargo run -p draugr-harness -- 41 --bin /path/to/warden/target/debug/warden
```

### Hints

<details>
<summary>Hint 1</summary>

[`ctrlc::set_handler`](https://docs.rs/ctrlc/latest/ctrlc/fn.set_handler.html) and an [`AtomicBool`](https://doc.rust-lang.org/std/sync/atomic/struct.AtomicBool.html) in an `Arc`. A timed-out read fails with `WouldBlock` or `TimedOut`, depending on the system.
</details>

<details>
<summary>Hint 2</summary>

For types that hold secrets, write `Debug` by hand, or wrap the secret in a newtype whose `Debug` prints nothing useful. For example, a `struct Pin(u32)` whose implementation writes only `Pin(***)`.
</details>

### Pitfalls

- Logging a whole packet at `trace`. It holds hidden passwords, which anyone with the secret can reveal.
- A flag checked only after a packet arrives.

### Go further

- Add **Accounting** ([RFC 2866](https://www.rfc-editor.org/rfc/rfc2866)) on port 1813. Its Request Authenticator is computed differently.
- If you have [FreeRADIUS](https://www.freeradius.org/)'s `radclient`, log in to `warden` with it.
- Read [RFC 6614](https://www.rfc-editor.org/rfc/rfc6614) (RADIUS over TLS) and list which parts of your program would disappear.
- Make the server reload its configuration without forgetting waiting challenges.
