# 59. SIP registrar and RTP sender: guide

Fourteen stages. Stages 1 to 6 build the registrar, stages 7 and 8 a client that registers with it, stages 9 to 11 the audio path, and stages 12 to 14 put a phone call together. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R6** refer to it.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new switchboard
```

```bash
cd switchboard
```

Add these dependencies to `Cargo.toml`:

```toml
[dependencies]
anyhow = "1.0.105"
clap = { version = "4.6.10", features = ["derive", "env"] }
env_logger = "0.11.13"
log = "0.4.35"
md-5 = "0.11.0"
rand = "0.10.5"
serde = { version = "1.0.230", features = ["derive"] }
thiserror = "2.0.24"
tokio = { version = "1.55.0", features = ["rt-multi-thread", "macros", "net", "time", "signal"] }
toml = "1.2.3"
```

| Crate | Why |
|---|---|
| [`tokio`](https://docs.rs/tokio) | UDP sockets, timers and signals |
| [`md-5`](https://docs.rs/md-5) | The hash digest authentication uses |
| [`rand`](https://docs.rs/rand) | Tags, branches, nonces, first sequence numbers |
| [`clap`](https://docs.rs/clap) | Command line; its `env` feature reads environment variables |
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | The configuration file (stage 5) |
| [`thiserror`](https://docs.rs/thiserror), [`anyhow`](https://docs.rs/anyhow) | Error types in the library, context in the binary |
| [`log`](https://docs.rs/log), [`env_logger`](https://docs.rs/env_logger) | Diagnostics, on stderr |

Do not add a SIP, SDP or RTP crate: they are the lesson.

A layout to grow into:

```text
src/
  main.rs       arguments, logging, exit codes
  lib.rs        declares the modules
  sip.rs        bytes into a message and back; no sockets
  registrar.rs  a request in, a response out: the binding table
  digest.rs     the hashes
  ua.rs         sending a request and waiting for its answer
  call.rs       the caller
  answer.rs     the one who is called
  sdp.rs        offer and answer
  media.rs      RTP, RTCP, statistics
  config.rs     the configuration file
```

The registrar is easiest to test when `registrar.rs` never sees a socket: give it a parsed request and get back a status and headers.

To run the harness, stay in the Draugr repository and point it at your binary:

```bash
cargo run -p draugr-harness -- 59 --bin /path/to/switchboard/target/debug/switchboard --stage options
```

`--stage` runs every stage up to and including the one named. Run `cargo build` in your project first. Also keep these clean as you go:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

## Stage 1: Answer `OPTIONS` (`options`)

### Goal

`switchboard serve --no-auth` listens on UDP and answers `OPTIONS` (**R1** to **R3**).

### Concepts

- [Message format](SPEC.md#message-format) and [building a response](SPEC.md#building-a-response-section-826).
- A UDP server has no connections: one socket, and each datagram says where it came from.
- `rport`: why the server writes the sender's real address into `Via`.

### Steps

1. Set up `clap` with a `serve` subcommand taking `--listen` and `--no-auth`, plus `--help` and `--version`.
2. Bind a [`tokio::net::UdpSocket`](https://docs.rs/tokio/latest/tokio/net/struct.UdpSocket.html) and log `listening on <address>`.
3. Parse a datagram into start line, headers and body. A type such as this is enough:

   ```rust,ignore
   pub fn parse(datagram: &[u8]) -> Option<Message> { todo!() }
   ```

4. Build the response: copy the headers the spec names, add a `To` tag, adjust the first `Via`.
5. Send it to the address the [routing rules](SPEC.md#where-a-response-goes-section-182-and-rfc-3581) give.
6. Stop cleanly on Ctrl-C ([`tokio::signal::ctrl_c`](https://docs.rs/tokio/latest/tokio/signal/fn.ctrl_c.html) inside `select!`).

### Check

With `switchboard serve --no-auth` running, in another terminal:

```bash
printf 'OPTIONS sip:127.0.0.1 SIP/2.0\r\nVia: SIP/2.0/UDP 127.0.0.1:5999;branch=z9hG4bKprobe1;rport\r\nFrom: <sip:probe@127.0.0.1>;tag=p1\r\nTo: <sip:127.0.0.1>\r\nCall-ID: probe-1\r\nCSeq: 1 OPTIONS\r\nContent-Length: 0\r\n\r\n' | nc -u -w1 127.0.0.1 5060
```

Your `rport` and `tag` differ:

```text
SIP/2.0 200 OK
Via: SIP/2.0/UDP 127.0.0.1:5999;branch=z9hG4bKprobe1;rport=61392;received=127.0.0.1
From: <sip:probe@127.0.0.1>;tag=p1
To: <sip:127.0.0.1>;tag=7a940ae7
Call-ID: probe-1
CSeq: 1 OPTIONS
Allow: INVITE, ACK, BYE, OPTIONS, REGISTER
Content-Length: 0
```

Then run the harness with `--stage options`.

### Hints

<details>
<summary>Hint 1: splitting the message</summary>

Find the first empty line in the **bytes**; only the head needs to be text. [`str::split_once`](https://doc.rust-lang.org/std/primitive.str.html#method.split_once) does most of the header work.
</details>

<details>
<summary>Hint 2: the Via value</summary>

Treat it as three things: the protocol word, `host:port`, and a list of parameters with optional values. Parse it into that shape, change it, and write it out again.
</details>

### Pitfalls

- A `send_to` or `recv_from` error must be logged, not end the server.
- Do not add a `To` tag to one that already has one.

### Go further

Watch the exchange with `tcpdump -A -i lo0 udp port 5060` (`lo` on Linux).

## Stage 2: Survive anything (`robust`)

### Goal

Compact and folded headers work; bad requests get the right status; noise gets silence (**R4**, **R5**).

### Concepts

- [Framing](SPEC.md#framing), [other requests](SPEC.md#other-requests-at-the-registrar) and the [error examples](SPEC.md#error-and-edge-case-examples).
- Over UDP anyone can send you anything. A parser must return "no" and never panic.

### Steps

1. Normalise header names while parsing: compact forms and any case become the long form.
2. Join folded lines before splitting names from values.
3. Honour `Content-Length`, both ways.
4. Decide, in order: drop silently, answer with an error, or handle. `ACK` and responses are never answered.
5. Limit the datagram size. To notice a long datagram you need a buffer one byte bigger than the limit.
6. Write unit tests that feed your parser empty input, lone `CR LF`, random bytes and half messages.

### Check

```bash
printf 'FROB sip:127.0.0.1 SIP/2.0\r\nv: SIP/2.0/UDP 127.0.0.1:5999;branch=z9hG4bKprobe2;rport\r\nf: <sip:probe@127.0.0.1>;tag=p1\r\nt: <sip:127.0.0.1>\r\ni: probe-2\r\nCSeq: 1 FROB\r\nl: 0\r\n\r\n' | nc -u -w1 127.0.0.1 5060
```

The first line of the reply is `SIP/2.0 501 Not Implemented`. Then `--stage robust`.

### Hints

<details>
<summary>Hint 1</summary>

A request can fail for several reasons at once. Write the checks as one function that returns early, in the order the spec's table implies, and test that function without a socket.
</details>

### Pitfalls

- A buffer read with `recv_from` that is too small silently **truncates** the datagram.
- Slicing a `str` at a byte index can panic inside a multi-byte character.

### Go further

Fuzz the parser with [`cargo fuzz`](https://rust-fuzz.github.io/book/).

## Stage 3: Keep bindings (`bindings`)

### Goal

`REGISTER` adds, updates, lists and removes bindings, and they expire (**R6**).

### Concepts

- [`REGISTER`](SPEC.md#register-sections-102-and-103).
- Name-addresses: a parameter inside `<>` belongs to the URI, outside to the header.
- Expiry as a deadline ([`std::time::Instant`](https://doc.rust-lang.org/std/time/struct.Instant.html)), not a countdown: nothing needs to tick.

### Steps

1. Add `--domain`, defaulting to the host of `--listen`.
2. Parse `sip:` URIs and name-addresses. Unit test the odd ones: display names with commas, parameters on both sides of `>`.
3. Split `Contact` values on commas that are not inside quotes or brackets.
4. Keep a map from user name to a list of bindings, oldest first.
5. When reading a list, ignore or drop entries whose deadline has passed.
6. Reply with each binding and its remaining whole seconds, rounded up.

### Check

`--stage bindings`. To watch expiry yourself, run with `--min-expires` once stage 4 exists.

### Hints

<details>
<summary>Hint 1: splitting on commas</summary>

Walk the characters keeping two flags, "inside quotes" and "inside angle brackets". Only a comma with both off separates.
</details>

<details>
<summary>Hint 2: equality of contacts</summary>

Compare a parsed form (user, host in lower case, port, the rest), and keep the original text for writing back.
</details>

### Pitfalls

- Updating a binding must not move it to the end of the list.
- A netcat test that sends the same `branch` twice within half a minute will, after stage 4, get the reply sent to the **first** sender's port. Use a new branch each time.

## Stage 4: Rules and retransmissions (`rules`)

### Goal

Lifetime limits, `Contact: *`, the `CSeq` order rule, the binding cap, and identical replies to retransmissions (**R7**, **R8**).

### Concepts

- The order of checks in [`REGISTER`](SPEC.md#register-sections-102-and-103), and "a request that fails changes nothing".
- [Timing](SPEC.md#timing): a **server transaction** remembers its answer. UDP may deliver a request twice, or your reply may be lost and the client asks again.

### Steps

1. Add `--min-expires`, `--max-expires`, `--default-expires`, and reject combinations that make no sense at startup.
2. Work out every change **first**, check them all, then apply them.
3. Store the `Call-ID` and `CSeq` number with each binding.
4. Before handling a request, look for it among remembered responses. After handling it, remember the response and where it went.
5. Bound the memory: by age and by count.

### Check

`--stage rules`.

### Hints

<details>
<summary>Hint 1: atomic updates</summary>

The simplest way to change nothing on failure is to work on a copy of the user's list and put it back only at the end.
</details>

<details>
<summary>Hint 2: the response cache</summary>

A `HashMap` gives lookup; a [`VecDeque`](https://doc.rust-lang.org/std/collections/struct.VecDeque.html) of keys in arrival order tells you which to forget first.
</details>

### Pitfalls

- Without the cache, a retransmitted `REGISTER` fails the `CSeq` check and gets `500`: the client believes a successful registration failed.
- A huge `Expires` must not overflow your deadline arithmetic.

## Stage 5: Ask for a password (`auth`)

### Goal

Registrations need a digest; users come from a configuration file (**R9**).

### Concepts

- [Authentication](SPEC.md#authentication) and [configuration](SPEC.md#configuration).
- A **nonce** makes each answer usable only for a while, so a captured one soon becomes useless.

### Steps

1. Read the TOML file with `serde` and `toml`; refuse unknown keys (`#[serde(deny_unknown_fields)]`). Apply flags over environment over file over defaults.
2. Refuse to start with authentication on and no users.
3. Challenge with a random nonce, remembered with its creation time and bounded in number. `--nonce` replaces this.
4. Parse the `Authorization` parameters. Signatures that fit:

   ```rust,ignore
   fn parse_digest(value: &str) -> Option<std::collections::HashMap<String, String>> { todo!() }
   fn expected_response(/* what goes into the hash */) -> String { todo!() }
   ```

5. Check the digest first, then whether the nonce is yours: only a correct digest earns `stale=true`.
6. Make the authenticated user name match the user in `To`.

### Check

The spec's worked example has all its values. Confirm the hash in Python before blaming your Rust:

```console
$ python3 -c 'import hashlib as h;m=lambda s:h.md5(s.encode()).hexdigest();print(m(m("alice:127.0.0.1:wonderland")+":testnonce:00000001:0a4f113b:auth:"+m("REGISTER:sip:127.0.0.1")))'
7cb27c9e6f06468414360ef54e68a551
```

Then `--stage auth`.

### Hints

<details>
<summary>Hint 1: MD5 as text</summary>

[`Md5::digest`](https://docs.rs/md-5) returns 16 bytes. Format each as two lower-case hex digits.
</details>

<details>
<summary>Hint 2: parsing the parameters</summary>

The same comma splitter as for `Contact` works, after you take off the word `Digest`.
</details>

### Pitfalls

- Never log the password, or the whole configuration with `{:?}`.
- The `uri` parameter is hashed as written; do not rebuild it from your parsed URI.

### Go further

Add `algorithm=SHA-256` as a second challenge ([RFC 8760](https://www.rfc-editor.org/rfc/rfc8760)).

## Stage 6: Redirect calls (`redirect`)

### Goal

An `INVITE` to the registrar gets `302`, `404` or `480`, and `ACK` gets nothing (**R10**).

### Concepts

- [`INVITE` at the registrar](SPEC.md#invite-at-the-registrar). A **redirect server** tells the caller where to go and steps out of the way.

### Steps

1. Take the user from the Request-URI, not from `To`.
2. Answer according to the table, one `Contact` line per binding.

### Check

`--stage redirect`.

### Pitfalls

- Your retransmission cache must tell an `INVITE` from the `ACK` that shares its branch: the method is part of the key.

## Stage 7: Register as a client (`register`)

### Goal

`switchboard register <aor>` sends a `REGISTER`, waits for its answer and prints the bindings (**R11**, **R13**).

### Concepts

- You are now on the other side: you choose `branch`, tag and `Call-ID` ([headers](SPEC.md#message-format)).
- A **client transaction** accepts only the response whose branch and `CSeq` method match.

### Steps

1. Add the subcommand with `--server`, `--listen`, `--expires`, `--fetch`, `--remove-all`. Let `clap` enforce the conflicts.
2. Bind your own socket; its real address goes into `Via` and `Contact`. Resolve `--server` with [`lookup_host`](https://docs.rs/tokio/latest/tokio/net/fn.lookup_host.html).
3. Write the request. Keep "a registration" (its `Call-ID`, tag and `CSeq`) as a value you can send from more than once: stages 8 and 13 need that.
4. Read responses until one matches and its status is 200 or more.
5. Print, and map outcomes to [exit codes](SPEC.md#errors-and-exit-codes).

### Check

With your server running (`--no-auth` for now):

```console
$ switchboard register sip:alice@127.0.0.1 --listen 127.0.0.1:7000 --expires 600
sip:alice@127.0.0.1:7000 expires=600
```

Then `--stage register`.

### Hints

<details>
<summary>Hint 1: random text</summary>

`rand::random::<u8>()` several times, formatted as hex, is enough for branches, tags and call ids.
</details>

### Pitfalls

- A `100 Trying` is not the answer.
- A port of 0 in `--listen` must become the real port before you write it: ask the socket for its `local_addr`.

## Stage 8: Passwords and lost packets (`retry`)

### Goal

`register` answers challenges, retries `423`, retransmits and gives up (**R12**, **R14**).

### Concepts

- The client's side of [authentication](SPEC.md#authentication).
- [Timing](SPEC.md#timing): timers E and F.

### Steps

1. Take the password from `SWITCHBOARD_PASSWORD` or the config file.
2. On `401`, send again: same `Call-ID` and tag, `CSeq` + 1, new branch, with `Authorization`. Handle a challenge with and without `qop`.
3. Allow one retry, one more for `stale=true`, one for `423`.
4. Add `--t1`. Around the wait for a response, run two clocks: one for the next retransmission, one for giving up.

### Check

`--stage retry`. Then, against your own server with users configured:

```console
$ SWITCHBOARD_PASSWORD=nope switchboard register sip:alice@127.0.0.1; echo $?
[2026-12-27T03:45:36Z ERROR switchboard] 401 Unauthorized
3
```

With nothing listening, `--server 127.0.0.1:5999 --t1 20` ends in exit code 4 in under two seconds.

### Hints

<details>
<summary>Hint 1: three things at once</summary>

[`tokio::select!`](https://docs.rs/tokio/latest/tokio/macro.select.html) over: a socket read, [`sleep_until`](https://docs.rs/tokio/latest/tokio/time/fn.sleep_until.html) the next resend, and `sleep_until` the deadline. A tiny unrelated example:

```rust,ignore
let kettle = sleep_until(boils_at);
let guest = doorbell.recv();
tokio::select! {
    () = kettle => pour(),
    Some(_) = guest => open_door(),
}
```
</details>

<details>
<summary>Hint 2</summary>

Keep the deadlines as `Instant`s outside the loop. A `sleep(duration)` written inside `select!` starts again from zero each time round.
</details>

### Pitfalls

- A retransmission is the **same bytes**. Build once, send many times.
- A port that is closed may make `recv_from` return an error on some systems. It is not the end of the wait.

## Stage 9: Send RTP (`rtp`)

### Goal

`switchboard send <addr>` streams a file or silence on a steady clock (**R20**).

### Concepts

- [RTP](SPEC.md#rtp): the header, and the difference between sequence number and timestamp.
- **Drift**: sleeping 20 ms after each send adds the cost of sending every time round.

### Steps

1. Add `send` with `--file` or `--silence` (one is required: a `clap` argument group), `--ptime` with validation, and the test flags.
2. Load the audio, with a size limit.
3. Write a function that makes one packet from the current state and advances it. Use `to_be_bytes` and `wrapping_add`.
4. Send packet `n` at `start + n * ptime`.
5. Print the summary.

### Check

In one terminal `nc -u -l 127.0.0.1 4000 | xxd` (stop it with Ctrl-C afterwards), in another:

```console
$ switchboard send 127.0.0.1:4000 --silence 60 --ssrc 42 --seq 1000 --timestamp 8000
sent 3 packets, 480 bytes
```

The dump begins with the twelve bytes from the [spec's example](SPEC.md#header-section-51). Then `--stage rtp`.

### Hints

<details>
<summary>Hint 1</summary>

Either compute each deadline yourself, or use [`tokio::time::interval`](https://docs.rs/tokio/latest/tokio/time/fn.interval.html) and read about its `MissedTickBehavior`.
</details>

<details>
<summary>Hint 2: design for later</summary>

`call` will need to send audio **while** listening for SIP. Make the sender a value with an async "send the next packet when due" method, usable as a `select!` branch.
</details>

### Pitfalls

- A future dropped by `select!` must not lose state. Change your counters only after the sleep has finished.
- The last packet may be short; the timestamp advances by what you actually sent.

## Stage 10: RTCP (`rtcp`)

### Goal

Reports every 5 seconds and a goodbye at the end, on the next port (**R21**).

### Concepts

- [RTCP](SPEC.md#rtcp-section-6): compound packets, lengths in words, padding.
- **NTP time** counts from 1900 and splits a second into 2^32 parts.

### Steps

1. Write builders for SR, SDES and BYE that each return bytes, and join them.
2. Count packets and payload bytes in your sender.
3. Send SR and SDES when 5 seconds have passed; after the last packet's `ptime`, send all three.
4. Unit test the SDES padding for names of several lengths.

### Check

`--stage rtcp`.

### Hints

<details>
<summary>Hint 1</summary>

Build the body of each packet first; then the length field is `bytes / 4 - 1`, header included.
</details>

### Pitfalls

- The SDES item list **must** end in at least one zero byte, even if the text already ends on a boundary.

## Stage 11: Receive and measure (`recv`)

### Goal

`switchboard recv` collects a stream, reports loss and jitter, and writes the audio (**R22**, **R23**).

### Concepts

- [Receiving and measuring](SPEC.md#receiving-and-measuring).
- Why the file position comes from the **timestamp** and not the arrival order.

### Steps

1. Bind the RTP port and the next one.
2. Parse packets defensively: every length from the wire is checked before use.
3. Keep all per-stream state in one type, fed with `(bytes, arrival time)`. Unit test it with no sockets, including wrap, duplicates and huge jumps.
4. Walk compound RTCP packets looking for your source's BYE.
5. End on BYE (after a short drain), idleness, or Ctrl-C.

### Check

```console
$ switchboard recv
[2026-12-27T03:45:38Z INFO  switchboard::media] listening on 127.0.0.1:4000
received 150 packets, lost 0, out of order 0, jitter 0.3 ms
```

with `switchboard send 127.0.0.1:4000 --silence 3000` in another terminal. Then `--stage recv`.

To hear a transfer, make a file that holds real sound. An audio editor that imports raw data (in Audacity: File, Import, Raw Data; U-Law, mono, 8000 Hz) opens `.ul` files.

### Hints

<details>
<summary>Hint 1: wrapping arithmetic</summary>

`u16::wrapping_sub` gives `d` from the spec's table directly. For timestamps, the wrapping difference read as `i32` tells you whether one is before or after another.
</details>

<details>
<summary>Hint 2: jitter</summary>

Measure arrivals from an `Instant` and convert to sample units as a floating point number.
</details>

### Pitfalls

- A packet with a wild timestamp must not make you allocate gigabytes.
- The gap byte is `FF`. Zero is **loud** in mu-law.

### Go further

Send receiver reports back to the sender ([section 6.4.2](https://www.rfc-editor.org/rfc/rfc3550#section-6.4.2)), or show the live statistics with `ratatui`.

## Stage 12: Place a call (`call`)

### Goal

`switchboard call` sends an `INVITE`, follows the redirect, streams audio and hangs up (**R15**, **R16**, **R19**).

### Concepts

- [Calls between user agents](SPEC.md#calls-between-user-agents) and the caller's [state diagram](SPEC.md#states).
- The two kinds of `ACK`.
- `INVITE` retransmits differently from other requests: timers A and B.

### Steps

1. Write the SDP offer and a reader for the answer. Unit test the reader with `c=` in both places.
2. Extend your client transaction for `INVITE`: stop retransmitting on a `1xx`, then wait up to `--ring-timeout`.
3. On `3xx` to `6xx`, send the `ACK` with the same branch. Follow one redirect.
4. On `2xx`, send the other `ACK` and remember it.
5. Run your sender from stage 9 while **also** reading the SIP socket: a repeated `200` wants the `ACK` again; a `BYE` wants `200` and ends the call.
6. Finish with RTCP BYE, then SIP `BYE`. Ctrl-C does the same early.

### Check

`--stage call`. The harness plays both the registrar and the person called.

### Hints

<details>
<summary>Hint 1: the RTP address</summary>

You must bind the RTP socket **before** writing the offer, to know its port.
</details>

<details>
<summary>Hint 2: structure</summary>

Keep three phases apart: get a final answer, stream, hang up. Only the middle one needs to watch two things at once.
</details>

### Pitfalls

- After the redirect, `To` and `Call-ID` stay, `CSeq` goes up and the branch is new.
- The `200` of the `INVITE` may arrive again while you wait for the `BYE`'s answer. Do not take it for that answer.

## Stage 13: Answer the phone (`answer`)

### Goal

`switchboard answer` registers, takes calls one at a time and records them (**R17**, **R18**, **R19**).

### Concepts

- [What `answer` replies](SPEC.md#what-answer-replies).
- Why the user agent, not the transaction, retransmits the `200`: it needs to know the **whole path** to the caller got the message.

### Steps

1. Register with the code from stages 7 and 8, print `registered`, and plan a refresh at half the lifetime granted.
2. Model the call as an `Option` of a struct: ids and tags, the stored `200`, its resend timer, and a receiver from stage 11.
3. Loop with `select!` over: SIP, RTP, the `200` timer, the refresh timer, Ctrl-C.
4. Remember your responses by transaction, as the registrar does: a repeated `INVITE` or `BYE` gets the same reply.
5. On `BYE`, reply, drain the RTP socket, print and write.
6. With `--once` or Ctrl-C, register again with `Expires: 0` before leaving.

### Check

`--stage answer`.

### Hints

<details>
<summary>Hint 1: a timer that may not exist</summary>

A `select!` branch takes a condition: `..., if pending.is_some() => ...`. Give the future some harmless value when there is none, since it is still evaluated.
</details>

<details>
<summary>Hint 2: matching a dialog</summary>

A `BYE` belongs to the call when `Call-ID`, its `From` tag (the caller's) and its `To` tag (yours) all match.
</details>

### Pitfalls

- A `200` to a request within a dialog must keep the `To` tag it already has.
- While refreshing, you are not reading calls. A lost datagram is retransmitted by the caller, but keep the refresh short.

### Go further

Let `answer` send the `BYE` after `--max-duration`, with `From` and `To` swapped.

## Stage 14: The whole phone system (`call-home`)

### Goal

Your registrar, your answerer and your caller work together, and a file arrives intact.

### Steps

Nothing new to build. Run the three commands from the [README](README.md) and compare the files:

```bash
head -c 16000 /dev/urandom > hello.ul
```

```bash
cmp hello.ul heard.ul && echo same
```

It will be noise if you play it, and it should be the **same** noise.

### Check

```bash
cargo run -p draugr-harness -- 59 --bin /path/to/switchboard/target/debug/switchboard
```

Every stage passes. Then finish the [acceptance criteria](SPEC.md#acceptance-criteria): tests, `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`.

### Go further

- Register a real softphone against your registrar, on your own machine.
- Simulate loss: add a hidden flag that drops every n-th RTP packet, and watch the statistics.
- Add `CANCEL` (RFC 3261 section 9), so that Ctrl-C while ringing stops the other phone.
