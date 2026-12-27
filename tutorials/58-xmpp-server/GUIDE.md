# 58. XMPP server: guide

Sixteen stages. Stages 1 and 2 build the XML reader with no network, 3 to 6 take a client from connecting to being signed in, 7 to 12 move stanzas between clients, 13 adds encryption, and the last three make the program fit to run. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R14** refer to it.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new palaver
```

```bash
cd palaver
```

Add these dependencies to `Cargo.toml`:

```toml
[dependencies]
anyhow = "1.0.105"
base64 = "0.23.1"
clap = { version = "4.6.10", features = ["derive", "env"] }
getrandom = "0.4.4"
serde = { version = "1.0.230", features = ["derive"] }
subtle = "2.6.1"
thiserror = "2.0.24"
tokio = { version = "1.55.0", features = ["rt-multi-thread", "macros", "net", "io-util", "time", "sync", "signal"] }
tokio-rustls = "0.26.6"
tokio-util = { version = "0.7.20", features = ["rt"] }
toml = "1.2.3"
tracing = "0.1.45"
tracing-subscriber = { version = "0.3.24", features = ["env-filter"] }
```

| Crate | Why |
|---|---|
| [`tokio`](https://docs.rs/tokio), [`tokio-util`](https://docs.rs/tokio-util) | Runtime, sockets, timers, channels, `CancellationToken`, `TaskTracker` |
| [`tokio-rustls`](https://docs.rs/tokio-rustls) | TLS; it re-exports [`rustls`](https://docs.rs/rustls) |
| [`base64`](https://docs.rs/base64) | SASL messages are base64 |
| [`getrandom`](https://docs.rs/getrandom) | Stream ids and resource names that cannot be guessed |
| [`subtle`](https://docs.rs/subtle) | Comparing passwords without leaking where they differ |
| [`clap`](https://docs.rs/clap), [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | Command line and configuration |
| [`thiserror`](https://docs.rs/thiserror), [`anyhow`](https://docs.rs/anyhow) | Errors in the library, context in the binary |
| [`tracing`](https://docs.rs/tracing), [`tracing-subscriber`](https://docs.rs/tracing-subscriber) | Diagnostics on stderr |

No XML crate and no XMPP crate. Reading a stream of XML is the subject.

A shape to aim for. You do not need every file on day one.

```text
src/
  main.rs       arguments, logging, runtime, exit code
  lib.rs        declares the modules
  xml.rs        the element tree, the incremental parser and the writer; no I/O
  jid.rs        addresses
  stanza.rs     building stream headers, errors and replies
  sasl.rs       decoding PLAIN and checking it
  router.rs     sessions, presence, delivery; no sockets
  connection.rs one client: states, reading, writing, TLS
  server.rs     listener, limits, shutdown
  config.rs     settings and precedence
```

The two lines that matter: **`xml.rs` and `router.rs` know nothing about sockets**. You can test both completely without a network.

Run the harness from the Draugr repository:

```bash
cargo run -p draugr-harness -- 58 --bin /path/to/palaver/target/debug/palaver --stage parse
```

`--stage` runs every stage up to and including the one named. Run `cargo build` first, and these as you go:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

## Stage 1: Parse and write a stream (`parse`)

### Goal

`palaver parse` turns XML on standard input into `OPEN`, `STANZA` and `CLOSE` lines in canonical form (**R1**).

### Concepts

- **A stream is a document you never finish.** You cannot wait for the closing tag of the root before acting. You act when a *child* of the root closes.
- **Push parsing.** A parser that *reads* from a source blocks, or needs to be async all the way down. A parser that you *feed* bytes, and that hands back whatever is now complete, works with any source and is easy to test.
- **State that survives the gap.** When input runs out in the middle of `<mess`, the parser must remember where it was. Two common designs: a state machine that consumes one character at a time, or buffering until a whole *token* (a tag, or a run of text) is present.

Read [XML rules](SPEC.md#xml-rules) and [Canonical form](SPEC.md#canonical-form). This stage needs elements, attributes and text; references and the rest come next.

### Steps

1. Define an element: name, attributes in order, children (each an element or text). Give it a method that writes the canonical form, and test that on values you build by hand.
2. Design the parser's interface so that feeding it is separate from asking it for events. A sketch:

```rust
pub enum Event {
    Open(Element),
    Stanza(Element),
    Close,
}

impl Parser {
    pub fn push(&mut self, bytes: &[u8]) { todo!() }

    /// The next complete event, or `None` when more bytes are needed.
    pub fn next(&mut self) -> Result<Option<Event>, XmlError> { todo!() }
}
```

3. Keep a stack of the elements that are still open. A tag either pushes one, pops one, or is complete by itself. What you do when the stack gets back to the root tells you which event to produce.
4. Add the `parse` subcommand: read standard input in chunks, push, drain the events.

### Check

```console
$ printf '<a x="1"><b>hi</b> <c></c></a>' | cargo run -q -- parse
OPEN <a x='1'>
STANZA <b>hi</b>
STANZA <c/>
CLOSE
```

Then run the harness with `--stage parse`.

### Hints

<details>
<summary>Hint 1</summary>

The only hard question about a tag is where it ends, because `>` may appear inside a quoted attribute value. Find the end with quotes in mind first; then take the complete tag apart at leisure.
</details>

<details>
<summary>Hint 2</summary>

Scanning from the start of the buffer on every call is quadratic when bytes arrive one at a time. Remember how far you have looked, and inside which quote you were.
</details>

<details>
<summary>Hint 3</summary>

`<`, `>`, quotes and `&` are ASCII, and no byte of a multi-byte UTF-8 character is ASCII. So you may search the raw bytes, and convert each complete token with [`std::str::from_utf8`](https://doc.rust-lang.org/std/str/fn.from_utf8.html).
</details>

### Pitfalls

- Converting each chunk to a `String` as it arrives. A chunk can end in the middle of a character.
- Recursion per level of nesting, without a limit.

### Go further

Write a test that takes a sample stream and, for every position, feeds it in two pieces and compares the events. Then feed it one byte at a time.

## Stage 2: References, limits and restricted XML (`xml-rules`)

### Goal

`parse` handles references, CDATA and the declaration, and refuses the rest with the right condition (**R2**, **R3**, **R4**).

### Concepts

- **A restricted profile is a security decision.** Entity definitions have been used to make a few bytes expand into gigabytes (the "billion laughs" attack) and to read local files. XMPP simply forbids them.
- **Limits must apply to what is incomplete.** A sender who never closes a tag must be stopped by the size limit, not by your memory.

### Steps

1. Decode the five predefined references and character references, in text and in attribute values. A code point that is not allowed is an error: [`char::from_u32`](https://doc.rust-lang.org/std/primitive.char.html#method.from_u32) rejects some, not all.
2. Recognize `<!`, `<?` and `<![CDATA[`. Note that you may have only `<!` so far, and cannot yet tell a comment from CDATA.
3. Handle attribute white space, the declaration, and each error in [XML rules](SPEC.md#xml-rules). Give your error type one variant per condition.
4. Track the size of the current first-level element and the depth.

### Check

```console
$ printf '<a><!-- no --></a>' | cargo run -q -- parse
OPEN <a>
error: restricted-xml: a comment is not allowed
```

The text after the second colon is yours. The exit status is 1.

### Hints

<details>
<summary>Hint 1</summary>

For each kind of markup ask: given only a prefix of it, am I already sure it is wrong? If yes, fail now; if not, wait for more.
</details>

<details>
<summary>Hint 2</summary>

A reference never spans two text tokens if you only finish a text token when you see the next `<`.
</details>

### Pitfalls

- Applying attribute white space normalization *after* decoding references: `&#10;` must survive.
- Checking the size only when an element completes.

### Go further

Feed your parser random bytes in a loop and make sure it never panics. [`cargo-fuzz`](https://rust-fuzz.github.io/book/cargo-fuzz.html) does this properly.

## Stage 3: Open and close a stream (`stream`)

### Goal

`palaver --plaintext` listens, answers a stream header with its own header and features, and closes politely (**R5**).

### Concepts

- **Both sides speak XML at each other.** The reply header is not a whole element: you write a start tag and leave it open.
- **Features are the server's menu.** After every header the server says what may be done next.

Read [Stream header](SPEC.md#stream-header), [Features](SPEC.md#features) and [Closing](SPEC.md#closing).

### Steps

1. Add the server arguments. For now accept `--plaintext`, `--host`, `--port`, `--domain` and `--config`, and read `[users]` from the configuration file; the server needs it from stage 5, and the tests pass it from here on.
2. Bind, log `listening on HOST:PORT` with the address you got, and accept in a loop, one task per connection.
3. In the task, read into a buffer, push it into the parser, and act on events. `Open` gets your header and features; `Close` gets `</stream:stream>`.
4. Make the stream id from random bytes.

At this stage the features may be empty (`<stream:features/>`).

### Check

```bash
printf "<stream:stream to='localhost' version='1.0' xmlns='jabber:client' xmlns:stream='http://etherx.jabber.org/streams'></stream:stream>" | nc 127.0.0.1 5222
```

You should see your header, the features and `</stream:stream>`.

### Hints

<details>
<summary>Hint 1</summary>

[`getrandom::fill`](https://docs.rs/getrandom/latest/getrandom/fn.fill.html) fills a byte array; print it as hex.
</details>

### Pitfalls

- Writing one value into an attribute without escaping it. The client's `from` comes back in your header.
- Closing the socket while unread input is waiting, which can reset the connection and lose your last bytes. Shut down your sending side and drain briefly.

## Stage 4: Stream errors (`stream-errors`)

### Goal

A bad header, broken XML or an oversized element ends the stream with the right error (**R6**, **R7**, **R4**).

### Concepts

- **Errors are part of the stream.** An error is a child element followed by the end tag, so the client's parser can read it.
- **There must be a stream to put it in.** If you have not sent your header yet, send it first.

### Steps

1. Make one type for the stream error conditions, and one function that writes the error and closes. Your XML error type converts into it.
2. Check the header attributes in the order of the table in [Stream header](SPEC.md#stream-header). To check namespaces you only need the root's attributes.
3. Route the parser's errors to that function.

### Check

```bash
printf "<stream:stream to='example.org' version='1.0' xmlns='jabber:client' xmlns:stream='http://etherx.jabber.org/streams'>" | nc 127.0.0.1 5222
```

The reply ends in `<host-unknown .../></stream:error></stream:stream>`.

### Pitfalls

- A connection task that returns an error without telling the client why. Decide in one place what every error means on the wire.

## Stage 5: Sign in with SASL PLAIN (`sasl`)

### Goal

A client authenticates, and the stream starts over (**R8**, part of **R9**).

### Concepts

- **SASL** ([RFC 4422](https://www.rfc-editor.org/rfc/rfc4422)) separates *how you prove who you are* (the mechanism) from the protocol carrying the messages. XMPP carries them as base64 in XML elements.
- **A restart** throws away the XML document, not the connection. Whatever you know from the old stream that the client could have changed must be forgotten.
- **Do not say which half was wrong**, and do not let timing say it either.

### Steps

1. In `sasl.rs`, write a pure function from the element's text to user and password, or to a failure condition.
2. Add a connection state: an enum is the natural choice, so that each state can carry what it knows.
3. Compare passwords with [`ConstantTimeEq`](https://docs.rs/subtle/latest/subtle/trait.ConstantTimeEq.html).
4. After success, replace the parser with a new one. Count failures.
5. In the SASL state, refuse stanzas with `not-authorized` and unknown elements with `unsupported-stanza-type`. A `starttls` you cannot honor has its own reply; see [States](SPEC.md#states).

### Check

The base64 for `alice` is:

```bash
printf '\0alice\0wonderland' | base64
```

```text
AGFsaWNlAHdvbmRlcmxhbmQ=
```

Run `nc 127.0.0.1 5222`, paste the header, then the `<auth>` from [SASL PLAIN](SPEC.md#sasl-plain), then the header again.

### Hints

<details>
<summary>Hint 1</summary>

The client may send its new header in the same packet as `<auth>` in theory. Keep the bytes your parser has not used when you replace it, or decide deliberately to drop them.
</details>

<details>
<summary>Hint 2</summary>

[`slice::split`](https://doc.rust-lang.org/std/primitive.slice.html#method.split) on the zero byte gives the three fields. Count them.
</details>

### Pitfalls

- Logging the `<auth>` element at debug level. That is the password.

## Stage 6: Bind a resource (`bind`)

### Goal

A signed-in client gets a full address (**R10**, **R9**).

### Concepts

- **One account, several sessions.** The resource tells your phone from your laptop.
- **Shared state enters here.** Which resources are taken is something all connections must agree on.

### Steps

1. Create the router: the owner of all sessions. Decide how connections talk to it. A `Mutex` held only for short, non-blocking work is fine, and so is a task that owns the state and receives messages; see [shared state](https://tokio.rs/tokio/tutorial/shared-state).
2. Give each connection a bounded channel for what must be written to it, and register its sending half when it binds.
3. Implement the bind rules and their errors. Unregister when the connection ends, however it ends.
4. Put the stanza error reply in one function; you will use it constantly.

### Check

Continue the `nc` session with a bind request from [Resource binding](SPEC.md#resource-binding).

### Hints

<details>
<summary>Hint 1</summary>

A guard type whose [`Drop`](https://doc.rust-lang.org/std/ops/trait.Drop.html) unregisters the session covers every exit path at once.
</details>

### Pitfalls

- Checking that a resource is free in one lock and taking it in another.

## Stage 7: Answer requests (`iq`)

### Goal

`palaver` answers ping, refuses what it does not offer, and forwards requests between sessions (**R11**).

### Concepts

- **Every request gets exactly one answer.** A `get` or `set` without a reply leaves the client waiting. A `result` or `error` never gets one, or two servers could bounce errors for ever.
- **The server is also an endpoint.** A request without `to` is addressed to it.

### Steps

1. Decide where an `iq` goes from its `to` and `type`, as in [iq](SPEC.md#iq).
2. Validate the request, then answer or forward. Forwarding adds `from`.
3. Reject unknown first-level elements in the active state.

For now `to` can be compared as text; stage 8 adds proper addresses.

### Check

```text
<iq type='get' id='p1'><ping xmlns='urn:xmpp:ping'/></iq>
```

answers `<iq type='result' id='p1' to='alice@localhost/...'/>`.

### Pitfalls

- Reading while not writing. Your connection task must wait for *either* bytes from the client or something in its outgoing channel. Look at [`select!`](https://docs.rs/tokio/latest/tokio/macro.select.html), and at which of its branches is cancel safe.

## Stage 8: Forward between sessions (`stanzas`)

### Goal

Stanzas are forwarded with the true sender, bad addresses are answered, and foreign domains refused (**R12**, **R13**).

### Concepts

- **Never trust a sender field.** The server knows who is on the connection, so it writes `from` itself. This is what makes XMPP addresses believable.
- **Parse, then re-write.** Because you forward the tree and not the bytes, a hostile client cannot smuggle a second element, or a broken one, into someone else's stream.
- **Federation** starts with one comparison: is the domain mine? Read [Federation](SPEC.md#federation).

### Steps

1. In `jid.rs`, write parsing with [`FromStr`](https://doc.rust-lang.org/std/str/trait.FromStr.html), following [Addresses](SPEC.md#addresses). Test it well.
2. Check `from`, check namespace prefixes (walk the tree, carrying the set of declared prefixes), then route.
3. Forward `message` to full addresses only for now. A full address that nobody is connected as is answered with `service-unavailable`.

### Check

Sign in as `alice` and as `bob` in two `nc` sessions, and send a message from one to the other's full address.

### Pitfalls

- Lower-casing the resource.
- `split` where you mean [`split_once`](https://doc.rust-lang.org/std/primitive.str.html#method.split_once): a resource may contain `/` and `@`.

## Stage 9: Deliver messages (`message`)

### Goal

Messages follow the delivery table (**R14**).

### Concepts

- **Delivery is a decision table**, not a chain of `if`s. Write it as a `match` on what `to` points to and the message type, and the compiler checks that you covered every case.

### Steps

1. Make the router answer: what does this address point to? Nothing, the server, a list of sessions, or one session.
2. Write the delivery rules as a pure function from (target, type) to an action, and unit test each row. Bare addresses with presence priority are completed in the next stage; until then nothing is available.

### Check

A message to `carol@localhost`, who is not signed in, comes back with `service-unavailable`.

## Stage 10: Presence (`presence`)

### Goal

Everyone learns who is there, and messages to a bare address find them (**R15**, rest of **R14**).

### Concepts

- **Presence is state the server keeps**, so that late arrivals can be told. You store the last stanza of each available session.
- **Fan-out.** One presence becomes many stanzas. All of them must be queued in the same order for everybody, or two clients can end up believing different things.

### Steps

1. Store presence and priority per session.
2. Broadcast. Then, for a session that just became available, send it everyone else's.
3. Add directed presence, the types that are ignored, and priority validation.
4. Make bare-address delivery use availability and priority.

### Check

Two `nc` sessions, each sending `<presence/>`. The first sees the second arrive.

### Pitfalls

- Sending the broadcast and the list of others in two separate critical sections. Another change can slip between them.

## Stage 11: Sessions that end (`leaving`)

### Goal

A session that goes away, for any reason, is announced (**R16**).

### Concepts

- **The goodbye is the server's job.** Phones lose signal without saying anything.
- **Half-close**: a client may stop sending and still be reading. What it already asked deserves its answer.

### Steps

1. Put the "unavailable" broadcast where the session is unregistered, so that no exit path can miss it.
2. On end of input, flush the outgoing queue before closing.

### Check

Kill one of two `nc` sessions with Ctrl-C and watch the other.

### Hints

<details>
<summary>Hint 1</summary>

A channel receiver yields what is still queued after all senders are dropped, then `None`. That is your flush.
</details>

### Pitfalls

- A panic or an early `?` return that skips the clean-up. The guard from stage 6 covers both.

## Stage 12: The roster (`roster`)

### Goal

A client can ask for its contact list (**R17**).

### Concepts

- In XMPP the contact list lives on the server, so every device sees the same one. Real servers store subscriptions per contact; yours derives the list from the accounts.

### Steps

1. Answer the roster query from the list of accounts, without the asker, in order. A [`BTreeMap`](https://doc.rust-lang.org/std/collections/struct.BTreeMap.html) keeps them sorted for you.
2. Refuse a `set`.

### Check

Now try a real client library. Real clients use TLS by default, so keep this check for the next stage.

## Stage 13: STARTTLS (`starttls`)

### Goal

With a certificate, clients encrypt before they sign in (**R18**).

### Concepts

- **STARTTLS** upgrades an open connection. It keeps one port, and it needs care: the client must not fall back to plaintext, and the server must not treat bytes sent before the handshake as protected. Several mail servers had exactly that bug ([CVE-2011-0411](https://nvd.nist.gov/vuln/detail/CVE-2011-0411)).
- **Generic I/O.** Your connection code should not care whether it reads from a `TcpStream` or a TLS stream. Write it against [`AsyncRead`](https://docs.rs/tokio/latest/tokio/io/trait.AsyncRead.html) and [`AsyncWrite`](https://docs.rs/tokio/latest/tokio/io/trait.AsyncWrite.html).

### Steps

1. Load the certificate and key at start, with [`CertificateDer::pem_file_iter`](https://docs.rs/rustls-pki-types/latest/rustls_pki_types/pem/trait.PemObject.html) (re-exported as `tokio_rustls::rustls::pki_types`), and build a [`ServerConfig`](https://docs.rs/rustls/latest/rustls/server/struct.ServerConfig.html) (start from [`builder_with_provider`](https://docs.rs/rustls/latest/rustls/server/struct.ServerConfig.html#method.builder_with_provider) with `rustls::crypto::aws_lc_rs::default_provider()`; the plain `builder` is deprecated) and a [`TlsAcceptor`](https://docs.rs/tokio-rustls/latest/tokio_rustls/struct.TlsAcceptor.html).
2. Offer only STARTTLS until encrypted, and answer `auth` with `encryption-required`.
3. On `<starttls/>`, check that nothing else is waiting, write `<proceed/>`, and hand the plain socket to the acceptor. Then start a new parser.
4. Require one of the two modes, and enforce the loopback rule for plaintext.

### Check

Make a certificate for your own machine:

```bash
openssl req -x509 -newkey rsa:2048 -nodes -keyout key.pem -out cert.pem -days 30 -subj /CN=localhost -addext "subjectAltName=DNS:localhost" -addext "basicConstraints=critical,CA:FALSE"
```

Start the server with it, and let `openssl` do the STARTTLS part of XMPP for you:

```bash
openssl s_client -connect 127.0.0.1:5222 -starttls xmpp -xmpphost localhost -CAfile cert.pem -verify_return_error -brief
```

It prints `Verification: OK`.

Then try a real client. Install [`slixmpp`](https://slixmpp.readthedocs.io) in a virtual environment outside your project:

```bash
python3 -m venv ~/xmpp-venv
```

```bash
~/xmpp-venv/bin/pip install slixmpp
```

Save the script from the [README](README.md) as `echo.py`, next to `cert.pem`, and run it:

```bash
~/xmpp-venv/bin/python echo.py
```

It prints `ready`. Make a copy called `alice.py` that signs in as `alice@localhost` with `wonderland`, calls `self.send_message(mto="bob@localhost", mbody="hello", mtype="chat")` after `ready`, and **has its `msg.reply(...)` line removed** (two echoing clients would answer each other for ever). Run it while the first is running. `echo.py` prints `alice@localhost: hello`, and `alice.py` prints `ready` and then `bob@localhost: you said: hello`.

### Hints

<details>
<summary>Hint 1</summary>

A function that runs the stream protocol until it ends *or asks for TLS*, and hands the socket back in the second case, avoids a stream type that changes under your feet.
</details>

<details>
<summary>Hint 2</summary>

Run your loop with the plain stream; on the STARTTLS outcome, pass it to [`accept`](https://docs.rs/tokio-rustls/latest/tokio_rustls/struct.TlsAcceptor.html#method.accept) and run the same generic loop on the result.
</details>

### Pitfalls

- Buffered bytes. If you wrap the socket in a `BufReader`, the handshake bytes can be sitting in the buffer you are about to throw away.

## Stage 14: Limits and slow clients (`limits`)

### Goal

No client can use unlimited memory or time, or delay the others (**R19**).

### Concepts

- **Backpressure or eviction.** A full queue can make the sender wait, or remove the slow receiver. In a chat server, one stuck phone must not freeze a room, so you evict.
- **Several deadlines, one sleep.** Which deadline applies depends on the state: handshake, a started element, or idleness.

### Steps

1. Count connections and refuse extra ones. A [`Semaphore`](https://docs.rs/tokio/latest/tokio/sync/struct.Semaphore.html) with [`try_acquire_owned`](https://docs.rs/tokio/latest/tokio/sync/struct.Semaphore.html#method.try_acquire_owned) does it.
2. Queue with [`try_send`](https://docs.rs/tokio/latest/tokio/sync/mpsc/struct.Sender.html#method.try_send). On a full queue, tell that connection to stop. Think about how it hears that when it is busy writing.
3. Add the timeouts of [Timing](SPEC.md#timing). Your parser has to tell you whether an element has started.

### Check

Start with `--idle-timeout 5`, sign in by hand and wait.

### Hints

<details>
<summary>Hint 1</summary>

A [`CancellationToken`](https://docs.rs/tokio-util/latest/tokio_util/sync/struct.CancellationToken.html) per session can be cancelled by the router while the task is stuck in a write, if the write is one arm of a `select!` with the token.
</details>

<details>
<summary>Hint 2</summary>

Writing in a separate task from reading keeps a slow write from stopping your timers. [`tokio::io::split`](https://docs.rs/tokio/latest/tokio/io/fn.split.html) works for TLS streams too.
</details>

### Pitfalls

- A deadline restarted on every byte, which a client can hold open for ever by sending slowly.

## Stage 15: Configuration (`config`)

### Goal

The whole configuration file, the environment and the flags work together, and mistakes are refused (**R20**).

### Concepts

- **Validate everything before you bind.** A server that starts and then fails on the first connection is worse than one that will not start.

### Steps

1. Read the file into structs with [`deny_unknown_fields`](https://serde.rs/container-attrs.html#deny_unknown_fields).
2. Merge: `clap` gives you flag-or-environment as an `Option`; fill the rest from the file, then the default.
3. Validate ranges, user names (with your JID code) and the mode. Exit status 2 for all of these.

### Check

```console
$ palaver --plaintext
error: no accounts: add a [users] table to the configuration file
$ echo $?
2
```

The wording is yours.

## Stage 16: Graceful shutdown (`shutdown`)

### Goal

Ctrl-C tells every client, then exits 0 (**R21**).

### Concepts

- [Graceful shutdown](https://tokio.rs/tokio/topics/shutdown): signal, stop accepting, tell the tasks, wait for them with a limit.

### Steps

1. A `CancellationToken` for the server, with a child per connection.
2. On cancel, each stream gets `system-shutdown`. Connections that have not sent a header get one first.
3. Wait with a [`TaskTracker`](https://docs.rs/tokio-util/latest/tokio_util/task/task_tracker/struct.TaskTracker.html), bounded by `timeout`.

### Check

Connect two clients, press Ctrl-C in the server, and read what they got. Then run the whole harness without `--stage`.

### Go further

- Add `SCRAM-SHA-1` ([RFC 5802](https://www.rfc-editor.org/rfc/rfc5802)), so the server never needs the password in the clear.
- Store messages for people who are offline ([XEP-0160](https://xmpp.org/extensions/xep-0160.html)).
- Server-to-server with [Server Dialback](https://xmpp.org/extensions/xep-0220.html): run two instances with two domains on your own machine and let them talk.
- Multi-user chat ([XEP-0045](https://xmpp.org/extensions/xep-0045.html)).
