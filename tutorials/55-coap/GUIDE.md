# 55. CoAP server and client: guide

Seventeen stages. Stages 1 and 2 build a decoder you can test without a network, stages 3 to 12 the server, stages 13 to 16 the client, and the last adds the configuration file. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R15** refer to it.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new mote
```

```bash
cd mote
```

Add these dependencies to `Cargo.toml`:

```toml
[dependencies]
anyhow = "1.0.105"
clap = { version = "4.6.10", features = ["derive", "env"] }
getrandom = "0.4.4"
serde = { version = "1.0.230", features = ["derive"] }
thiserror = "2.0.24"
tokio = { version = "1.55.0", features = ["rt-multi-thread", "macros", "net", "time", "sync", "signal"] }
toml = "1.2.3"
tracing = "0.1.45"
tracing-subscriber = { version = "0.3.24", features = ["env-filter"] }

[dev-dependencies]
tokio = { version = "1.55.0", features = ["test-util"] }
```

| Crate | Why |
|---|---|
| [`tokio`](https://docs.rs/tokio) | UDP sockets, tasks, timers, channels and signals |
| [`getrandom`](https://docs.rs/getrandom) | Unpredictable tokens, Message IDs and timeouts from the operating system |
| [`clap`](https://docs.rs/clap) | Command line parsing; its `env` feature reads environment variables too |
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | The configuration file (stage 17) |
| [`thiserror`](https://docs.rs/thiserror), [`anyhow`](https://docs.rs/anyhow) | Error types in the library, context in the binary |
| [`tracing`](https://docs.rs/tracing), [`tracing-subscriber`](https://docs.rs/tracing-subscriber) | Diagnostics, on stderr |

Do not add a CoAP crate: it is the lesson.

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs       parse arguments, set up logging, build the runtime, choose the exit code
  lib.rs        declares the modules
  message.rs    bytes into a message and back; no sockets
  option.rs     option numbers, their lengths and value formats
  store.rs      resources, versions, link format; no sockets
  service.rs    a request message in, a response out; no sockets
  server.rs     the socket, deduplication, delayed responses, shutdown
  client.rs     one exchange: send, retransmit, match
  uri.rs        a coap:// URI into an address and options
  config.rs     the configuration file and precedence
```

The most useful idea in this layout is that `service.rs` knows nothing about datagrams, timers or addresses. It takes a decoded request and the store, and returns a code, options and payload. Everything in [section 5 of the RFC](https://www.rfc-editor.org/rfc/rfc7252#section-5) can then be unit tested, and `server.rs` is left with section 4.

To run the harness, stay in the Draugr repository and point it at your binary:

```bash
cargo run -p draugr-harness -- 55 --bin /path/to/mote/target/debug/mote --stage header
```

`--stage` runs every stage up to and including the one named, so earlier work stays checked. Run `cargo build` in your project first.

Run these in your project as you go:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

## Stage 1: Read the header (`header`)

### Goal

`mote decode` reads hex from standard input and prints the type, code, Message ID and token, or says why the input is not a CoAP message (**R1**, **R3**).

### Concepts

- The [message format](SPEC.md#message-format). Four fixed bytes, then a token of up to 8.
- **Bit fields.** The first byte holds three numbers. Taking them out is shifting and masking.
- **Codes are written `c.dd`.** Byte `0x45` is class 2, detail 5: `2.05`, not 69.
- A decoder reads input from strangers. It must never index past the end.

### Steps

1. Create the command line with `clap`'s derive API, with a `decode` subcommand, `--help` and `--version`.
2. Read all of standard input, with a limit. Turn hex pairs into bytes.
3. Define your message type and its error type (`thiserror`). This signature is a good boundary:

   ```rust,ignore
   pub fn decode(bytes: &[u8]) -> Result<Message, DecodeError> { todo!() }
   ```

4. Give the message type an `enum`. Keep the code as one byte with methods for class and detail, so unknown codes survive.
5. Check the version, the token length, and the [rules for Empty messages](SPEC.md#format-errors).
6. Print as [`decode`](SPEC.md#decode) says. On failure print nothing on stdout, `mote: invalid message: <why>` on stderr, and exit 1.

### Check

```console
$ echo '44 01 7d 34 a1 b2 c3 d4' | mote decode
CON 0.01 GET mid=32052 token=a1b2c3d4
```

Run the harness with `--stage header`.

### Hints

<details>
<summary>Hint 1</summary>

[`slice::split_at_checked`](https://doc.rust-lang.org/std/primitive.slice.html#method.split_at_checked) and [`first_chunk`](https://doc.rust-lang.org/std/primitive.slice.html#method.first_chunk) let you consume a slice from the front without ever indexing.

</details>

<details>
<summary>Hint 2</summary>

[`u16::from_be_bytes`](https://doc.rust-lang.org/std/primitive.u16.html#method.from_be_bytes) reads the Message ID. For the hex, check that every non-space run has an even length before converting.

</details>

### Pitfalls

- Trusting TKL. Nine to fifteen are errors, and even 8 may be more than what is left.
- Printing part of the output before you know the whole message is valid.

### Go further

Accept `0x` prefixes and colons, so you can paste from a packet analyzer.

## Stage 2: Options and payload (`options`)

### Goal

`decode` also prints each option and the payload (**R2**, **R3**).

### Concepts

- **Delta encoding**: a message never says "option 11", only "3 more than the last one". Read [Options](SPEC.md#options).
- **The extended forms** 13 and 14 let a four-bit field reach large numbers.
- **The payload marker** is only a marker where an option could start.
- **Number decides format.** `decode` learns how to print a value from its option number.

### Steps

1. After the token, loop: stop at the end; stop and take the payload at `0xff`; otherwise read one option.
2. Write one function that turns a nibble plus the following bytes into a number, and use it for both delta and length.
3. Keep the running option number in a type wide enough to notice when it passes 65535.
4. Put the table of options (number, name, format, length range, repeatable) in one place. You will need it again in stage 6.
5. Store values as bytes. Interpret them only when you print or act.
6. Write the **encoder** now too, and test that decoding what you encode gives the same message. The server needs it next.

### Check

```console
$ echo '64 45 00 02 01 02 03 04 44 00 00 00 01 80 ff 32 32 2e 35' | mote decode
ACK 2.05 Content mid=2 token=01020304
option 4 ETag 00000001
option 12 Content-Format 0
payload 32322e35
```

Run the harness with `--stage options`.

### Hints

<details>
<summary>Hint 1</summary>

The order on the wire is: first byte, extended delta, extended length, value. Both extensions come before the value.

</details>

<details>
<summary>Hint 2</summary>

An encoder can write options in any order you collected them if it sorts by number first. The sort must be **stable**: repeated `Uri-Path` options keep their order. See [`sort_by_key`](https://doc.rust-lang.org/std/primitive.slice.html#method.sort_by_key).

</details>

### Pitfalls

- Searching the datagram for `0xff` to find the payload.
- A `u16` running number that overflows, which panics in a debug build.

### Go further

Run your decoder on random bytes in a loop. It may reject them, but it may never panic.

## Stage 3: A server that answers pings (`ping`)

### Goal

`mote serve` listens on UDP, resets Empty and broken CON messages, and ignores the rest (**R4**, **R5**, **R6**).

### Concepts

- **One socket serves everyone.** [`UdpSocket`](https://docs.rs/tokio/latest/tokio/net/struct.UdpSocket.html) has no `accept`; each `recv_from` tells you who sent the datagram.
- **RST** means "I cannot do anything with this". It is how a CoAP ping works.
- **Never answer an ACK or an RST.** Two endpoints that do would talk for ever.

Read [Server rules](SPEC.md#server-rules).

### Steps

1. Add `serve` with `--listen`. Set up `tracing_subscriber` to write to stderr, at `info` when `RUST_LOG` is unset.
2. Bind, and log `listening on HOST:PORT` with the address you actually got.
3. Loop: receive, decide, maybe send. Put the decision in a function that takes bytes and returns an optional reply, and unit test it against the rows of the table.
4. For a malformed message you still need its type and MID, to reset it. Arrange for your decoder, or a tiny function beside it, to give you those.
5. A receive or send error is logged; the loop goes on.

### Check

```console
$ printf '\x40\x00\x30\x39' | nc -u -w1 127.0.0.1 5683 | xxd -p
70003039
```

Run the harness with `--stage ping`.

### Hints

<details>
<summary>Hint 1</summary>

The type and MID are in the first four bytes, which can be read even when everything after them is nonsense.

</details>

<details>
<summary>Hint 2</summary>

Give `recv_from` a buffer of 65535 bytes. A smaller one silently cuts large datagrams, and you would then answer a message the sender did not send.

</details>

### Pitfalls

- Exiting the loop on an error from `recv_from`. On some systems a previous send to a closed port is reported there.

### Go further

Send your server a ping from a second terminal while you watch it with `RUST_LOG=debug`.

## Stage 4: GET a resource (`get`)

### Goal

Resources given with `--resource` can be read (**R7**, **R8**).

### Concepts

- **Piggybacked response**: the ACK carries the answer. Same MID, same token.
- **A path is a list of segments**, one `Uri-Path` option each. There is no `/` on the wire.
- **ETag**: a name for one version of a representation. Read [Versions and ETags](SPEC.md#versions-and-etags).

### Steps

1. In `store.rs`, keep resources by path, each with content, an optional Content-Format and a version. Keep the version counter in the store.
2. Parse `--resource PATH=TEXT` and check the [path rules](SPEC.md#configuration).
3. In `service.rs`, turn a request into a response: GET, 4.04, 4.05, and 4.00 for `.` and `..`.
4. In the server, wrap the response in an ACK with the request's MID and token.
5. A `uint` value is encoded with no leading zeros. Write one function for that.

### Check

```console
$ printf '\x44\x01\x00\x02\x22\x22\x22\x22\xb7sensors\x04temp' | nc -u -w1 127.0.0.1 5683 | xxd -p
64450002222222224400000001 80ff32322e35
```

(`xxd` prints this as one run of digits; the space here only helps you see where the ETag ends.) The server was started with `--resource sensors/temp=22.5`. Run the harness with `--stage get`.

### Hints

<details>
<summary>Hint 1</summary>

A [`BTreeMap`](https://doc.rust-lang.org/std/collections/struct.BTreeMap.html) keyed by `Vec<Vec<u8>>` compares segments exactly, which is what the specification asks.

</details>

<details>
<summary>Hint 2</summary>

[`split_once`](https://doc.rust-lang.org/std/primitive.str.html#method.split_once) divides `PATH=TEXT` at the first `=`, so the text may contain more.

</details>

### Pitfalls

- Joining the segments with `/` and comparing strings: `a%2Fb` as one segment would then equal two segments.
- Sending `Content-Format: 0` as one zero byte. Zero is the empty value.

### Go further

Log one line per request: peer, method, path and response code.

## Stage 5: PUT, POST and DELETE (`methods`)

### Goal

Resources can be created, replaced and removed, up to a limit (**R9**, **R10**, **R11**).

### Concepts

- **Safe and idempotent.** GET changes nothing. Doing PUT or DELETE twice is the same as once. Doing POST twice is not. Remember this for stage 8.
- **Location-Path** tells the client where the thing it posted ended up.

Read [PUT](SPEC.md#put), [POST](SPEC.md#post) and [DELETE](SPEC.md#delete).

### Steps

1. Add `--max-resources`.
2. PUT: 2.01 or 2.04, and remember the request's Content-Format, or that there was none.
3. POST: pick the next free child number and return the new path as options.
4. DELETE: always 2.02.
5. Handle the root and the full store as the specification says.
6. Unit test `service.rs` for each of these. No sockets are needed.

### Check

Send the PUT from the [specification](SPEC.md#put) with `printf`, then GET the resource again. Run the harness with `--stage methods`.

### Hints

<details>
<summary>Hint 1</summary>

The [entry API](https://doc.rust-lang.org/std/collections/struct.BTreeMap.html#method.entry) of the map tells you whether the key was there, but check the limit before you insert.

</details>

<details>
<summary>Hint 2</summary>

The child counter is state of the store, separate from the version counter.

</details>

### Pitfalls

- Refusing to replace a resource because the store is full.

### Go further

Add `--read-only` to refuse the three changing methods with 4.05.

## Stage 6: Options you cannot honour (`checks`)

### Goal

The server rejects what it must, ignores what it may, and applies the limits (**R12**, **R13**).

### Concepts

- **Critical and elective.** An odd option number says "do not proceed if you do not understand me". This is how a protocol grows without breaking old servers. Read [Options used](SPEC.md#options-used).
- **Unrecognized** covers more than unknown numbers: also a bad length, and an unwanted repeat.
- **Order matters.** The [processing rules](SPEC.md#server-rules) say which error wins.

### Steps

1. Before acting, walk the request's options against your table and drop, or reject, the unrecognized ones.
2. Return 4.02 to a CON; drop a NON.
3. Add 5.05 for the proxy options, 4.06 for `Accept`, and 4.13 with `Size1` for a payload over 1024 bytes.

### Check

```console
$ printf '\x44\x01\x00\x08\x01\x02\x03\x04\x90\x21a' | nc -u -w1 127.0.0.1 5683 | xxd -p
6482000801020304
```

A diagnostic payload, if you add one, follows as `ff` and text. Run the harness with `--stage checks`.

### Hints

<details>
<summary>Hint 1</summary>

A response-only option in a request, such as `Location-Path`, is unrecognized too. It is even, so it is simply ignored.

</details>

<details>
<summary>Hint 2</summary>

If the step that filters options produces a clean typed request (path, accept, conditions and so on), the rest of `service.rs` never sees the raw list.

</details>

### Pitfalls

- Treating the second copy of a non-repeatable option as the one that counts.

### Go further

Read section 5.4.6 of the RFC: two more bits of the number tell a proxy what to do. Print them in `decode` behind a flag.

## Stage 7: Non-confirmable requests (`non`)

### Goal

A NON request gets a NON response (**R14**).

### Concepts

- **NON is not "unimportant"**: a sensor reading sent every second does not need retransmitting, because the next one replaces it.
- **Your own Message IDs.** Now the server starts a message, so it needs a counter with a random start.
- The **token** is what ties the response to the request now; the MIDs are unrelated.

### Steps

1. Give the server a MID counter, started from [`getrandom`](https://docs.rs/getrandom).
2. Choose the response's type and MID from the request's type.
3. Check that stage 6's "ignore" still holds for NON.

### Check

```console
$ printf '\x54\x01\x00\x02\x22\x22\x22\x22\xb7sensors\x04temp' | nc -u -w1 127.0.0.1 5683 | xxd -p | mote decode
NON 2.05 Content mid=40961 token=22222222
option 4 ETag 00000001
option 12 Content-Format 0
payload 32322e35
```

Your MID will differ, and it changes each time you restart. Run the harness with `--stage non`.

### Hints

<details>
<summary>Hint 1</summary>

[`u16::wrapping_add`](https://doc.rust-lang.org/std/primitive.u16.html#method.wrapping_add) is the counter's step.

</details>

### Pitfalls

- A counter that starts at 0 on every run makes old and new messages collide in a peer's memory.

### Go further

Turn `xxd -p | mote decode` into a shell function. You will use it often.

## Stage 8: Duplicates (`dedup`)

### Goal

A repeated datagram is answered the same way and acted on once (**R15**).

### Concepts

- **The lost ACK.** Your server changed something, and its answer vanished. The client, knowing nothing, sends the request again. A second POST would create a second resource.
- **The identity of a message** is the pair of source address and MID.
- **Remember the reply, not the request.** What you must repeat is the bytes.
- **Memory has to be bounded**, in time and in number.

Read [Deduplication](SPEC.md#deduplication).

### Steps

1. Before processing a request, look up `(peer, MID)`. If found, resend what is stored, if anything.
2. After processing, store the reply bytes, with the time.
3. Expire entries after 247 seconds, and cap them at 1024.
4. Unit test expiry with time passed in as a parameter, not read inside.

### Check

Send the specification's POST twice. Both answers are the same, and `GET /.well-known/core` (stage 10) or a GET of `log/2` shows that only one resource was made. Run the harness with `--stage dedup`.

### Hints

<details>
<summary>Hint 1</summary>

A [`HashMap`](https://doc.rust-lang.org/std/collections/struct.HashMap.html) finds an entry; a [`VecDeque`](https://doc.rust-lang.org/std/collections/struct.VecDeque.html) of keys in arrival order tells you which is oldest.

</details>

<details>
<summary>Hint 2</summary>

Use [`tokio::time::Instant`](https://docs.rs/tokio/latest/tokio/time/struct.Instant.html) and a paused test clock can move it.

</details>

### Pitfalls

- Keying by MID alone. Two clients will use the same one.
- Processing a duplicate NON because there is no reply to resend.

### Go further

The RFC lets a server skip this for idempotent requests. What would you save, and what would a client notice?

## Stage 9: ETags and preconditions (`conditional`)

### Goal

A client can validate its copy, and protect an update against someone else's (**R16**).

### Concepts

- **Validation**: "I have version 7. Still good?" The answer 2.03 costs a dozen bytes.
- **The lost update**: two clients read, both write, one change disappears. `If-Match` stops it.
- Read [Preconditions](SPEC.md#preconditions).

### Steps

1. For GET, compare the request's `ETag` options with the current version.
2. Check `If-Match` and `If-None-Match` for every method, before the method runs.
3. Unit test the combinations: missing resource, empty `If-Match`, several values.

### Check

PUT to `a` with `If-Match` set to an old version, and see 4.12. Run the harness with `--stage conditional`.

### Hints

<details>
<summary>Hint 1</summary>

[`Iterator::any`](https://doc.rust-lang.org/std/iter/trait.Iterator.html#method.any) over the values says whether one of them matches. "There are none" is a different case from "none match".

</details>

### Pitfalls

- Sending content with 2.03.

### Go further

Make the ETag a hash of the content, so that it survives a restart.

## Stage 10: Resource discovery (`discovery`)

### Goal

`GET /.well-known/core` lists the resources (**R17**).

### Concepts

- **Machines need to find things.** There is no human to read the manual of a light switch.
- **Link format** is a small text format: `<target>;attribute=value`, separated by commas.
- **Percent-encoding** keeps `>` and `,` in a segment from breaking the syntax.

Read [Discovery](SPEC.md#discovery-well-knowncore).

### Steps

1. Write the list builder in `store.rs`. It is a pure function of the store.
2. Sort by the joined path, which may not be the order of your map.
3. Route the reserved path before the store lookup, and apply the size limit.

### Check

```console
$ printf '\x44\x01\x00\x09\x01\x02\x03\x04\xbb.well-known\x04core' | nc -u -w1 127.0.0.1 5683 | xxd -p | mote decode
```

`Content-Format 40` and your links, in hex, in the payload. Run the harness with `--stage discovery`.

### Hints

<details>
<summary>Hint 1</summary>

Compare `["a", "b"]` with `["a-"]` as segment lists and as joined strings. They sort differently.

</details>

### Pitfalls

- Percent-encoding the `/` between segments.

### Go further

Filter by `?rt=`, as in RFC 6690 section 4.1.

## Stage 11: Separate responses (`separate`)

### Goal

`/delay/N` answers later, with an Empty ACK first when that is long (**R18**).

### Concepts

- **The client is retransmitting.** If you say nothing for two seconds it sends the request again. The Empty ACK says "got it, wait".
- **A separate response is a new message**, yours, with your MID. Only the token links it to the question.
- **Do not block the receive loop.** The wait belongs in its own task: [`tokio::spawn`](https://docs.rs/tokio/latest/tokio/task/fn.spawn.html).

Read [Three ways to answer](SPEC.md#three-ways-to-answer) and [Delayed responses](SPEC.md#delayed-responses-delayn).

### Steps

1. Route `delay/N`. Let `service.rs` say "answer after this long" instead of sleeping there.
2. Share the socket between the loop and the tasks with an [`Arc`](https://doc.rust-lang.org/std/sync/struct.Arc.html). `send_to` takes `&self`.
3. For `N` ≤ 500, wait and piggyback. Otherwise send the Empty ACK now, and remember it as the reply to that MID.
4. A duplicate that arrives while waiting gets the Empty ACK, or nothing.
5. The MID counter is now used from several places.

### Check

```console
$ printf '\x44\x01\x00\x0a\x01\x02\x03\x04\xb5delay\x041200' | nc -u -w3 127.0.0.1 5683 | xxd -p
6000000a4445....01020304c0ff646f6e65
```

`....` is your MID. From stage 12 on, `nc` may print the response a second time, because you never acknowledge it. Run the harness with `--stage separate`.

### Hints

<details>
<summary>Hint 1</summary>

The short wait must not block the loop either: a 400 ms delay is still a task.

</details>

<details>
<summary>Hint 2</summary>

A task for a short delay has to record its reply for deduplication when it finishes. Either put the memory behind a [`Mutex`](https://doc.rust-lang.org/std/sync/struct.Mutex.html), or have tasks send the result back to the loop over an [`mpsc`](https://docs.rs/tokio/latest/tokio/sync/mpsc/fn.channel.html) channel. The second keeps all state in one place.

</details>

### Pitfalls

- A lock guard held across `.await`.

### Go further

Make the piggyback window configurable and watch what a client does when it is longer than ACK_TIMEOUT.

## Stage 12: Retransmit, limit and shut down (`reliable`)

### Goal

Separate responses are retransmitted until acknowledged, pending work is limited, and Ctrl-C finishes it (**R19**, **R20**, **R21**).

### Concepts

- **Exponential back-off with a random start** stops a room full of devices from retrying in step.
- **Routing an ACK**: the loop receives it, but a task is waiting for it. Keep a table from `(peer, MID)` to a way of telling that task.
- **A waiting task has three events**: the ACK, the RST, and the timer.
- **Graceful shutdown** means: no new work, finish the old, but not for ever.

Read [Retransmission](SPEC.md#retransmission) and [Shutdown](SPEC.md#shutdown).

### Steps

1. Add `--ack-timeout` and `--max-retransmit`.
2. Write the schedule of timeouts as a pure function of the parameters and a random number, and unit test it. The client uses it too.
3. For each separate CON, register a [`oneshot`](https://docs.rs/tokio/latest/tokio/sync/oneshot/index.html) sender under `(peer, MID)`; the loop uses it when an ACK or RST arrives.
4. Remove the entry however the exchange ends.
5. Count pending requests and refuse with 5.03 over the limit.
6. Handle SIGINT and SIGTERM: enter a draining state, and leave the loop when nothing is pending or after 3 seconds.

### Check

Send the `delay` request from stage 11 with `nc -u -w30` and do not acknowledge: piped through `xxd`, you see the same response five times, at growing gaps, over about a minute. Run the harness with `--stage reliable`.

### Hints

<details>
<summary>Hint 1</summary>

[`tokio::time::timeout`](https://docs.rs/tokio/latest/tokio/time/fn.timeout.html) around `&mut` a oneshot receiver lets you wait, give up, send again and wait once more on the same receiver.

</details>

<details>
<summary>Hint 2</summary>

To know when the last task is done, a [`JoinSet`](https://docs.rs/tokio/latest/tokio/task/struct.JoinSet.html) can be watched in the same [`select!`](https://docs.rs/tokio/latest/tokio/macro.select.html) as the socket and [`signal`](https://docs.rs/tokio/latest/tokio/signal/index.html).

</details>

### Pitfalls

- Stopping the receive loop as soon as Ctrl-C arrives: the ACKs you are waiting for can no longer reach you.
- Doubling after adding the randomness each time. Pick the random factor once per message.

### Go further

Test the retransmission task with `#[tokio::test(start_paused = true)]`: minutes of back-off run in no time. See [`tokio::time::pause`](https://docs.rs/tokio/latest/tokio/time/fn.pause.html).

## Stage 13: The client: GET (`client-get`)

### Goal

`mote get coap://...` prints the resource (**R22**).

### Concepts

- **A URI is taken apart by the client.** The server only ever sees options. Read [URIs](SPEC.md#uris).
- **Split first, decode second**, or `%2F` becomes a separator.
- **stdout is data, stderr is commentary.**

### Steps

1. Write `uri.rs` by hand: it is a small parser and a good place for table-driven tests.
2. Resolve the host with [`tokio::net::lookup_host`](https://docs.rs/tokio/latest/tokio/net/fn.lookup_host.html), pick the address as [URIs](SPEC.md#uris) says, and bind a socket of the matching address family.
3. Build the request with a random MID and a 4-byte random token.
4. Send, wait for the ACK whose MID and token match, and print as [Output](SPEC.md#output) says.
5. Map outcomes to [exit codes](SPEC.md#errors-and-exit-codes) with one error `enum` in the library; `main` alone decides the number.

### Check

```console
$ mote get coap://127.0.0.1:5683/sensors/temp
22.52.05 Content
etag 00000001
```

Run the harness with `--stage client-get`.

### Hints

<details>
<summary>Hint 1</summary>

[`std::net::Ipv6Addr`](https://doc.rust-lang.org/std/net/struct.Ipv6Addr.html) and `Ipv4Addr` implement `FromStr`; a host that parses as neither is a name.

</details>

<details>
<summary>Hint 2</summary>

[`Write::write_all`](https://doc.rust-lang.org/std/io/trait.Write.html#method.write_all) on [`stdout`](https://doc.rust-lang.org/std/io/fn.stdout.html) writes raw bytes. `println!` would add a newline and require UTF-8. Flush before you exit.

</details>

### Pitfalls

- [`std::process::exit`](https://doc.rust-lang.org/std/process/fn.exit.html) skips destructors and can lose buffered output. Return an [`ExitCode`](https://doc.rust-lang.org/std/process/struct.ExitCode.html).

### Go further

Print `text`, `json` or a hex dump depending on the response's Content-Format and whether stdout is a terminal.

## Stage 14: Retransmission (`client-retry`)

### Goal

The client retries, and knows when to stop (**R23**).

### Concepts

- The same [rules](SPEC.md#retransmission) as the server's, from the other side.
- **The same bytes.** A new MID would make the server see a new request.
- **Connected or not?** A connected UDP socket reports "port unreachable" as an error; the specification wants you to keep trying. Read [Sending](SPEC.md#sending).

### Steps

1. Reuse your schedule function. For each timeout: send, then receive until the deadline.
2. A datagram that does not end the exchange must not restart the timer.
3. An RST with your MID ends it at once.

### Check

```console
$ mote get coap://127.0.0.1:9/a --ack-timeout 500 --max-retransmit 2
mote: no response
```

It takes about 3.5 to 5 seconds, and the exit code is 3. Run the harness with `--stage client-retry`.

### Hints

<details>
<summary>Hint 1</summary>

[`tokio::time::timeout_at`](https://docs.rs/tokio/latest/tokio/time/fn.timeout_at.html) takes a deadline, so an unrelated datagram does not move it.

</details>

### Pitfalls

- Waiting MAX_RETRANSMIT times instead of MAX_RETRANSMIT + 1: there is one wait after the last send.

### Go further

Log each retransmission with its delay under `RUST_LOG=debug`.

## Stage 15: Separate, NON and stray datagrams (`client-separate`)

### Goal

The client accepts every legal form of answer and shrugs off the rest (**R24**, **R25**).

### Concepts

- **The exchange is a state machine**: [States](SPEC.md#states).
- **UDP is open to anyone.** A datagram from the wrong address, or with the wrong token, is not your answer.
- **The token is the proof.** It is why it must be unpredictable.

Read [Matching a response](SPEC.md#matching-a-response).

### Steps

1. Model the exchange as SENT and ACKED, and write one function: given the state and an incoming message, what to send, and whether it is done. Unit test it row by row.
2. Add `--non` and `--timeout`.
3. Acknowledge a separate CON response; reset the unexpected ones.

### Check

```console
$ mote get coap://127.0.0.1/delay/2000
done2.05 Content
```

The server's log shows no retransmission: your ACK arrived. Run the harness with `--stage client-separate`.

### Hints

<details>
<summary>Hint 1</summary>

The function from step 1 needs no socket if it returns an `enum` such as "ignore", "send this and go on", "finished with this response".

</details>

### Pitfalls

- Exiting before the ACK is sent.
- Accepting a response because its MID matches, without looking at the token.

### Go further

After a separate response, stay half a second to acknowledge a retransmission in case your ACK was lost.

## Stage 16: The rest of the client (`client-methods`)

### Goal

`put`, `post`, `delete`, `discover` and `ping` work (**R26**, **R27**).

### Concepts

- One exchange function serves every command; they differ in the request and in how they print.
- **Parsing link format** needs a little care: commas hide inside `<...>` and quotes.

### Steps

1. Add the commands and flags of the [command line](SPEC.md#command-line).
2. Print `location` for the `Location-Path` options.
3. `ping` is an Empty CON where RST is success.
4. Split the link list with a small scanner, and test it on the awkward cases.

### Check

Run the session from the [README](README.md). Run the harness with `--stage client-methods`.

### Hints

<details>
<summary>Hint 1</summary>

clap's [`value_parser`](https://docs.rs/clap/latest/clap/_derive/_cookbook/typed_derive/index.html) turns `--if-match 0a0b` into bytes and refuses bad hex with exit 2, before any network traffic.

</details>

<details>
<summary>Hint 2</summary>

`#[command(flatten)]` shares the common arguments between commands.

</details>

### Pitfalls

- Treating `--if-match ""` as "no If-Match". It is an option of length zero.

### Go further

If you have libcoap or [aiocoap](https://aiocoap.readthedocs.io), point its client at your server and your client at its server.

## Stage 17: Configuration (`config`)

### Goal

A TOML file sets resources and parameters, with the usual precedence (**R28**, **R29**).

### Concepts

- **Precedence**: flags, then environment, then file, then defaults. Read [Configuration](SPEC.md#configuration).
- **A flag you did not give** must not override the file, so it cannot have a clap default.
- **Validate once**, after merging, so a bad value is refused wherever it came from.

### Steps

1. Define the file's shape with `serde` and `#[serde(deny_unknown_fields)]`.
2. Make the flags `Option`s, with `env` where the specification names a variable.
3. Merge into one settings struct and check the ranges and paths.
4. Exit 2 with a message that names the file and the key.

### Check

```console
$ printf 'colour = 1\n' > bad.toml
$ mote serve --config bad.toml
mote: bad.toml: unknown field `colour`, ...
```

Your wording of the rest of the message may differ. Run the harness with `--stage config`.

### Hints

<details>
<summary>Hint 1</summary>

[`Option::or`](https://doc.rust-lang.org/std/option/enum.Option.html#method.or) chains the sources in order.

</details>

<details>
<summary>Hint 2</summary>

An array of tables, `[[resource]]`, deserializes into a `Vec` of structs.

</details>

### Pitfalls

- Reading `MOTE_CONFIG` but not accepting `--config` after the subcommand. Look at clap's `global` arguments.

### Go further

Reload the resources from the file on SIGHUP.

## Where next

You built reliability on top of datagrams: timers, duplicates and two layers of identifiers. [RFC 7959](https://www.rfc-editor.org/rfc/rfc7959) adds block-wise transfer for large representations, and [RFC 7641](https://www.rfc-editor.org/rfc/rfc7641) lets a client observe a resource and be told when it changes. Both are good next projects on your own `mote`.
