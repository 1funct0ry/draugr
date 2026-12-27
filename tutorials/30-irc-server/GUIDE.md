# 30. IRC server: guide

Fourteen stages. Stages 1 to 4 get a client connected and welcomed. Stages 5 to 11 are the chat itself: messages, channels, operators and queries. Stages 12 to 14 make it survive the real world. Every stage leaves your program compiling and runnable. Ids such as **R12** refer to the [specification](SPEC.md).

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new parley
cd parley
```

```toml
[dependencies]
anyhow = "1.0.105"
clap = { version = "4.6.10", features = ["derive", "env"] }
ctrlc = { version = "3.5.4", features = ["termination"] }
env_logger = "0.11.13"
jiff = "1.1.1"
log = "0.4.35"
serde = { version = "1.0.230", features = ["derive"] }
subtle = "2.6.1"
thiserror = "2.0.24"
toml = "1.2.3"
```

| Crate | Why |
|---|---|
| [`clap`](https://docs.rs/clap) | Command line; `env` reads environment variables |
| [`thiserror`](https://docs.rs/thiserror), [`anyhow`](https://docs.rs/anyhow) | Typed errors in the library, context in `main.rs` |
| [`log`](https://docs.rs/log), [`env_logger`](https://docs.rs/env_logger) | Diagnostics on stderr |
| [`jiff`](https://docs.rs/jiff) | The date in numeric `003` (stage 3) |
| [`subtle`](https://docs.rs/subtle) | Comparing the server password in constant time (stage 3) |
| [`ctrlc`](https://docs.rs/ctrlc) | Ctrl-C (stage 14) |
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | Configuration file (stage 14) |

There is no IRC crate and no async runtime.

A layout to grow into:

```text
src/
  main.rs       parse the CLI, start logging, map errors to exit codes
  lib.rs        module declarations
  config.rs     settings and precedence
  line.rs       bytes in, lines out (no I/O)
  message.rs    one line into prefix, command and parameters (no I/O)
  names.rs      casemapping, name rules, ban masks (no I/O)
  state.rs      users, channels and commands (no socket reads or writes)
  server.rs     listener, threads, timers, shutdown
```

The line between `state.rs` and `server.rs` is the one to defend. `state.rs` decides *who gets which bytes*; `server.rs` moves bytes. That keeps the whole chat logic testable without a network.

To run the harness, `cargo build` your project, then from the Draugr repository:

```bash
cargo run -p draugr-harness -- 30 --bin /path/to/parley/target/debug/parley --stage listen
```

`--stage` runs every stage up to and including the one named. Keep these clean as you go:

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
```

For manual sessions use `nc -c 127.0.0.1 6667` on macOS or `nc -C 127.0.0.1 6667` on Linux, so that Enter sends CR LF. Flags that later stages use must at least be accepted by your command line from the start, so define them all in stage 1.

## Stage 1: Listen, `PING` and `QUIT` (`listen`)

### Goal

`parley serve` listens, serves several clients at once, answers `PING` and says goodbye to `QUIT` (**R1**, **R2**, **R6**).

### Concepts

- **The client speaks first.** Unlike most servers you have written, this one sends no greeting.
- **The last words of a connection.** After `ERROR` the server shuts down its sending side and reads until the client closes. [Replies from the server](SPEC.md#replies-from-the-server) says why.

### Steps

1. Define the `clap` command line: a `serve` subcommand with every flag in [Command line](SPEC.md#command-line). Only `--host`, `--port` and `--name` need to work yet. Note that there is no `--password` flag.
2. Keep `main.rs` small: parse, start the logger with a default level of `info`, call the library, turn errors into exit statuses.
3. Bind, then log the address from [`local_addr`](https://doc.rust-lang.org/std/net/struct.TcpListener.html#method.local_addr), not from your settings.
4. Give each connection its own thread. Read lines ending in CR LF for now.
5. Answer `PING` with a token, and `QUIT` with or without a message. Close politely.

### Check

```console
$ parley serve
[2026-12-26T09:00:00Z INFO  parley::server] listening on 127.0.0.1:6667
```

```console
$ printf 'PING abc123\r\nQUIT :gone to lunch\r\n' | nc 127.0.0.1 6667
:irc.localhost PONG irc.localhost :abc123
ERROR :Closing Link: 127.0.0.1 (Quit: gone to lunch)
```

Run the harness with `--stage listen`.

### Hints

<details>
<summary>Hint 1</summary>

A colon in front of a parameter is not part of its value: `QUIT :a b` has one parameter, `a b`. A quick version is enough now; stage 2 does it properly.
</details>

<details>
<summary>Hint 2</summary>

[`TcpStream::shutdown`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.shutdown) with `Shutdown::Write`, then a read loop with a timeout and an overall deadline.
</details>

<details>
<summary>Hint 3</summary>

Spawn with [`std::thread::Builder`](https://doc.rust-lang.org/std/thread/struct.Builder.html), which returns an error instead of panicking when the system cannot make a thread.
</details>

### Pitfalls

- Sending a welcome on connect. The harness checks that you stay silent.
- Printing the log to stdout.

### Go further

Accept `localhost` as `--host` as well as an address. [`ToSocketAddrs`](https://doc.rust-lang.org/std/net/trait.ToSocketAddrs.html) does it for you.

## Stage 2: Lines and messages (`lines`)

### Goal

Frame and parse anything a client can send, and refuse what it may not yet do (**R3** to **R6**).

### Concepts

- **Framing** has two rules here: CR or LF ends a line, and empty lines are ignored. Together they cover CR LF, bare LF and bare CR.
- **Drain, don't store.** An over-long line is read to its end so that the next one starts in the right place, but you keep none of it.
- **Bytes, not `String`.** Read [Message format](SPEC.md#message-format). People send Latin-1, UTF-8 and garbage; all of it must be relayed unchanged.

### Steps

1. In `line.rs`, write a type that is fed bytes and hands out either a line or "too long". It owns the buffer and does no I/O. Something like:

   ```rust,ignore
   pub enum Line { Text(Vec<u8>), TooLong }
   impl LineBuffer {
       pub fn push(&mut self, bytes: &[u8]) { todo!() }
       pub fn next_line(&mut self) -> Option<Line> { todo!() }
   }
   ```

2. Unit test it by feeding one byte at a time, and with a line far longer than the limit.
3. In `message.rs`, split a line into an optional prefix, a command and at most 15 parameters. Handle runs of spaces and the trailing parameter. Unit test the awkward cases in the [examples](SPEC.md#error-and-edge-case-examples).
4. Upper-case the command. Ignore lines with a foreign prefix or a NUL byte.
5. Reply `451` to commands before registration and `421` to `CAP`, and handle `409`. Since nobody can register yet, everyone is unregistered.

### Check

```console
$ printf 'CAP LS\r\nJOIN #x\r\nPING\r\nping   :two  words\r\n' | nc 127.0.0.1 6667
:irc.localhost 421 * CAP :Unknown command
:irc.localhost 451 * :You have not registered
:irc.localhost 409 * :No origin specified
:irc.localhost PONG irc.localhost :two  words
```

(Press Ctrl-C to leave `nc`.) Run the harness with `--stage lines`.

### Hints

<details>
<summary>Hint 1</summary>

After reporting "too long" you need one bit of memory: that you are still throwing bytes away until the next CR or LF.
</details>

<details>
<summary>Hint 2</summary>

The limit is on what comes before the ending: 510 bytes. Test 510 and 511.
</details>

<details>
<summary>Hint 3</summary>

Methods on byte slices that help: [`strip_prefix`](https://doc.rust-lang.org/std/primitive.slice.html#method.strip_prefix), [`split_at`](https://doc.rust-lang.org/std/primitive.slice.html#method.split_at), `iter().position`.
</details>

### Pitfalls

- Searching only the newly read bytes for a line ending.
- Splitting on spaces everywhere, which destroys the trailing parameter.
- Indexing into `params` without checking the length. Every parameter is optional until you have looked.

### Go further

Make the parser borrow from the line instead of copying each parameter.

## Stage 3: Registration (`register`)

### Goal

`NICK`, `USER` and `PASS` turn a connection into a user, who gets numerics `001` to `004` (**R7** to **R9**).

### Concepts

- **State.** A connection is unregistered or registered, and the same command can mean different things in each. See [Registration](SPEC.md#registration) and [States](SPEC.md#states).
- **The first shared state.** Two users must never hold the same nickname, so the check and the claim have to happen under one lock. Checking, unlocking and then claiming is a race.
- **Casemapping.** `Nick[1]` and `nick{1}` are one name. Keep the spelling people chose for display, and a folded form for lookups.

### Steps

1. In `names.rs`, write the folding function and the nickname rule. Unit test both.
2. Make one `State` struct, shared as `Arc<Mutex<State>>`, holding every connection by a numeric id, and a map from folded nickname to id. Never use the nickname as the identity of a user: it changes.
3. Handle `NICK`, then `USER`, then "both are present now". Release the nickname when the connection ends, however it ends.
4. Format numerics in one function, so that the server name, the target and the 512-byte limit are dealt with once.
5. Add the server password from `PARLEY_PASSWORD`. Compare it with [`ct_eq`](https://docs.rs/subtle/latest/subtle/trait.ConstantTimeEq.html).

### Check

```console
$ printf 'NICK alice\r\nUSER al 0 * :Alice\r\nQUIT\r\n' | nc 127.0.0.1 6667
:irc.localhost 001 alice :Welcome to the Internet Relay Network alice!al@127.0.0.1
:irc.localhost 002 alice :Your host is irc.localhost, running version parley-1
:irc.localhost 003 alice :This server was created 2026-12-26T09:00:00Z
:irc.localhost 004 alice irc.localhost parley-1 i biklmnotv
ERROR :Closing Link: 127.0.0.1 (Client Quit)
```

The date is the moment your server started. Run the harness with `--stage register`.

### Hints

<details>
<summary>Hint 1</summary>

[`u8::to_ascii_lowercase`](https://doc.rust-lang.org/std/primitive.u8.html#method.to_ascii_lowercase) covers the letters. Four more pairs are yours.
</details>

<details>
<summary>Hint 2</summary>

Have each command append its replies to a buffer and send that once. It is less code, and it gives you the "one command, one queue entry" rule of [Slow clients](SPEC.md#slow-clients) for free.
</details>

<details>
<summary>Hint 3</summary>

A whole-second timestamp: build one from [`Timestamp::now().as_second()`](https://docs.rs/jiff/latest/jiff/struct.Timestamp.html).
</details>

### Pitfalls

- Holding the lock while writing to a socket. One slow client would stop everyone. Stage 5 fixes this for good; for now, build the reply, unlock, then write.
- Forgetting to free a nickname claimed by a connection that never registered.
- `PoisonError`: do not `unwrap` the lock. Decide what your server should do if a thread panicked while holding it.

### Go further

Write a test that registers two clients from two threads with the same nickname, many times over. Exactly one must win each time.

## Stage 4: The rest of the welcome (`welcome`)

### Goal

Finish the burst with `005`, `LUSERS` and the message of the day, and make `LUSERS` and `MOTD` commands (**R10**).

### Concepts

- **`005`** is not in the RFC. It tells clients what this server's rules are, so that they need not guess. See [modern.ircdocs.horse](https://modern.ircdocs.horse/#rplisupport-005).
- **Fail at start, not at request.** A message of the day file that cannot be read should stop the server before it listens.

### Steps

1. Add `005`, exactly as in [the welcome burst](SPEC.md#the-welcome-burst), with `--max-channels` in `CHANLIMIT`.
2. Read `--motd-file` once at start. A typed error for this belongs in your library.
3. Write `LUSERS` and `MOTD` as functions that append to a reply, and call them both from registration and from the dispatcher.

### Check

```console
$ printf 'Be kind.\n' > motd.txt
$ parley serve --motd-file motd.txt
```

```console
$ printf 'NICK alice\r\nUSER al 0 * :Alice\r\nQUIT\r\n' | nc 127.0.0.1 6667
...
:irc.localhost 251 alice :There are 1 users and 0 services on 1 servers
:irc.localhost 255 alice :I have 1 clients and 0 servers
:irc.localhost 375 alice :- irc.localhost Message of the day - 
:irc.localhost 372 alice :- Be kind.
:irc.localhost 376 alice :End of MOTD command
ERROR :Closing Link: 127.0.0.1 (Client Quit)
```

Run the harness with `--stage welcome`.

### Hints

<details>
<summary>Hint 1</summary>

"Cut to 80 characters" is about characters. `chars().take(n)` is safe where slicing a `str` by bytes can panic.
</details>

<details>
<summary>Hint 2</summary>

Unregistered connections are those in your map that have not completed registration. No second counter is needed.
</details>

### Pitfalls

- Writing a `253` or `254` line with a count of 0.

### Go further

Connect with `irssi` (`/connect 127.0.0.1`). It works already. Watch your `debug` log to see what a real client sends.

## Stage 5: Messages between users (`privmsg`)

### Goal

`PRIVMSG`, `NOTICE` and `AWAY` (**R11**, **R12**, **R34**).

### Concepts

- **Routing.** A line from one thread now has to come out of another's socket.
- **A writer thread and a bounded queue for each connection**, as in [tutorial 17](https://github.com/1funct0ry/draugr/blob/main/tutorials/17-chat/README.md). The state holds the sending half; nobody else writes to the socket. This also gives you an order that everyone agrees on: the order in which you held the lock.
- **Errors go back to the sender, except for `NOTICE`.**

### Steps

1. For each connection create a [`sync_channel`](https://doc.rust-lang.org/std/sync/mpsc/fn.sync_channel.html) with `--sendq` places, and a thread that writes what arrives. Make your queue item able to say "this is the last thing to write, then close".
2. From now on use [`try_send`](https://doc.rust-lang.org/std/sync/mpsc/struct.SyncSender.html#method.try_send) under the lock, never `send`. For now a failed `try_send` may be ignored; stage 13 deals with it.
3. Build the user's prefix in one place. Read the host rules under [Replies from the server](SPEC.md#replies-from-the-server).
4. Cut every outgoing line to 510 bytes plus CR LF, in one place.
5. Handle several targets, the errors in order, and the away message.

### Check

In two terminals, register `alice` and `bob` with `nc`, then type:

```text
alice> PRIVMSG bob :lunch at one?
bob>   AWAY :in a meeting
alice> PRIVMSG bob :hello?
```

Bob sees:

```text
:alice!al@127.0.0.1 PRIVMSG bob :lunch at one?
:irc.localhost 306 bob :You have been marked as being away
:alice!al@127.0.0.1 PRIVMSG bob :hello?
```

and Alice sees:

```text
:irc.localhost 301 alice bob :in a meeting
```

Run the harness with `--stage privmsg`.

### Hints

<details>
<summary>Hint 1</summary>

For `NOTICE`, do not scatter `if` through the error paths. Collect errors separately from deliveries, and decide at the end whether to include them.
</details>

<details>
<summary>Hint 2</summary>

The writer thread ends when every sender is dropped. So removing a user from the state is what stops their writer, after it has written what was queued.
</details>

<details>
<summary>Hint 3</summary>

The reader thread must notice that its user has been removed, for example by someone else. A read timeout lets it look now and then. You will need that timeout in stage 12 anyway.
</details>

### Pitfalls

- Messaging a nickname that is claimed but not registered. It does not exist yet (`401`).
- Converting message text with `from_utf8_lossy` on the way through. The harness sends bytes that are not UTF-8.
- Closing the socket before the writer has finished, which loses the `ERROR` line.

### Go further

Log at `debug` how many connections each message was routed to. Never log its text (**R35**).

## Stage 6: Channels (`join`)

### Goal

`JOIN` creates and joins channels; messages to a channel reach its members (**R13**, **R14**).

### Concepts

- **Membership is a relation** between users and channels, asked from both sides: who is in this channel, and which channels is this user in. Whatever you store, the two answers must never disagree.
- **A channel is created by joining it** and has no existence without members.
- [Channels](SPEC.md#channels) and [Names replies](SPEC.md#names-replies-353-366).

### Steps

1. Add the channel rules to `names.rs`.
2. Store channels by folded name, with their original spelling, members and each member's operator and voice flags. Give new channels the flags `+nt` even though nothing enforces `t` yet.
3. Write one function that sends a line to every member of a channel, with the option to leave one out. Almost everything from here on uses it.
4. Write `353` so that it splits a long list without cutting a name.
5. Route `PRIVMSG` to channels, and enforce `+n`.

### Check

With `alice` in one terminal and `bob` in another, both registered:

```text
alice> JOIN #Rust
bob>   JOIN #rust
bob>   PRIVMSG #rust :hi all
```

Alice sees:

```text
:alice!al@127.0.0.1 JOIN #Rust
:irc.localhost 353 alice = #Rust :@alice
:irc.localhost 366 alice #Rust :End of NAMES list
:bob!b@127.0.0.1 JOIN #Rust
:bob!b@127.0.0.1 PRIVMSG #Rust :hi all
```

Bob sees only:

```text
:bob!b@127.0.0.1 JOIN #Rust
:irc.localhost 353 bob = #Rust :@alice bob
:irc.localhost 366 bob #Rust :End of NAMES list
```

Run the harness with `--stage join`.

### Hints

<details>
<summary>Hint 1</summary>

Sorting by nickname means looking up each member's nickname. Members are stored by id so that a change of nickname touches no channel.
</details>

<details>
<summary>Hint 2</summary>

A [`BTreeMap`](https://doc.rust-lang.org/std/collections/struct.BTreeMap.html) keyed by folded name gives you sorted channels for nothing, which stage 8 wants.
</details>

<details>
<summary>Hint 3</summary>

To split the names, compute how much room is left after the fixed part of the `353` line. That part's length depends on the server name, your nickname and the channel.
</details>

### Pitfalls

- The joiner not receiving their own `JOIN`. Clients wait for it before they open the channel window.
- The order within the sender's replies: `JOIN`, then `353`, then `366`.

### Go further

Unit test `State` directly: give it fake connections whose queues you read in the test.

## Stage 7: Leaving, renaming, quitting (`leave`)

### Goal

`PART`, `JOIN 0`, `NICK` after registration, and announcing every way out (**R15** to **R17**).

### Concepts

- **Once per person, not once per channel.** A user who shares three channels with you gets one `QUIT` and one `NICK`. What you want is a set.
- **One way out.** `QUIT`, a closed socket, an I/O error and, later, a timeout all have to remove the same things: nickname, memberships, empty channels. Write that once and pass in the reason.

### Steps

1. Implement `PART`, destroying a channel that becomes empty.
2. Make `JOIN 0` use the same code.
3. Compute the set of users who share a channel with someone, and use it for `NICK` and `QUIT`.
4. Write the single removal function and make every exit use it. It must be harmless to call twice.
5. Check what happens to a half-received line when the client closes.

### Check

Alice and Bob are both in `#rust`, and in `#two`. Bob types `NICK robert` and then `QUIT :night`. Alice sees exactly:

```text
:bob!b@127.0.0.1 NICK robert
:robert!b@127.0.0.1 QUIT :Quit: night
```

Run the harness with `--stage leave`.

### Hints

<details>
<summary>Hint 1</summary>

Build the `QUIT` line and the set of recipients *before* you remove the user; afterwards you have neither the prefix nor the memberships.
</details>

<details>
<summary>Hint 2</summary>

A [`BTreeSet`](https://doc.rust-lang.org/std/collections/struct.BTreeSet.html) of ids removes duplicates and gives a stable order.
</details>

### Pitfalls

- A thread that panics or returns early with `?` before removing its user leaves a ghost holding a nickname for ever. A type with a `Drop` implementation is one way to be sure.
- Announcing the `QUIT` of a connection that never registered.
- Using the new nickname in the prefix of the `NICK` line.

### Go further

Write a test that joins, parts and quits in random order and then checks that the two views of membership agree.

## Stage 8: Topics and lists (`topic`)

### Goal

`TOPIC`, `NAMES` and `LIST` (**R18**, **R19**).

### Concepts

- **One command, two meanings**: `TOPIC #x` asks, `TOPIC #x :` removes the topic. An absent parameter and an empty one are different things.

### Steps

1. Store a topic for each channel, and send `332` to joiners when there is one.
2. Enforce the refusals in the [table](SPEC.md#topic-channel-topic) in order, including `+t`.
3. `NAMES` reuses your `353` code. `LIST` walks the channels.

### Check

```text
JOIN #rust
TOPIC #rust :All about Rust
TOPIC #rust
LIST
```

```text
:alice!al@127.0.0.1 JOIN #rust
:irc.localhost 353 alice = #rust :@alice
:irc.localhost 366 alice #rust :End of NAMES list
:alice!al@127.0.0.1 TOPIC #rust :All about Rust
:irc.localhost 332 alice #rust :All about Rust
:irc.localhost 322 alice #rust 1 :All about Rust
:irc.localhost 323 alice :End of LIST
```

Run the harness with `--stage topic`.

### Hints

<details>
<summary>Hint 1</summary>

If your parser gives you `params.len()`, the difference between asking and removing is already there.
</details>

### Pitfalls

- A long `NAMES` list: the harness fills a channel with many long nicknames.

### Go further

Store who set the topic and when, and send numeric `333` after `332`. It is not in the RFC, so leave it behind a flag if you want the harness to keep passing.

## Stage 9: Operators, voice and `KICK` (`ops`)

### Goal

Channel `MODE` for `o`, `v`, `m`, `n`, `t`, and `KICK` (**R20**, **R21**).

### Concepts

- **The mode string** is a small language: signs, letters, and parameters consumed in order. [Channel `MODE`](SPEC.md#channel-mode).
- **Say what changed, not what was asked.** Every client keeps its own picture of the channel from your announcements. An announcement of a change that did not happen corrupts it.

### Steps

1. Separate the work: walk the letters, decide for each whether it takes a parameter, apply it, and record it *only if something changed*.
2. Build the announcement from that record, at the end.
3. Add `+m` to your "may this user speak" check, and give that check a single home.
4. Implement `KICK` with its two list shapes.

### Check

Alice created `#rust` and Bob is in it. Alice types:

```text
MODE #rust +ov-t+n bob bob
```

Both see:

```text
:alice!al@127.0.0.1 MODE #rust +ov-t bob bob
```

(`+n` was already set.) Then Alice types `KICK #rust bob :enough`, and both see:

```text
:alice!al@127.0.0.1 KICK #rust bob :enough
```

Run the harness with `--stage ops`.

### Hints

<details>
<summary>Hint 1</summary>

A list of `(adding, letter, optional parameter)` is all the record you need. Writing it out means remembering the last sign you wrote.
</details>

<details>
<summary>Hint 2</summary>

A parameter iterator, such as `params[2..].iter()`, lets each letter take the next one without index arithmetic.
</details>

<details>
<summary>Hint 3</summary>

The borrow checker will object if you hold a mutable channel while asking the state for a nickname. Look up what you need first, then borrow mutably.
</details>

### Pitfalls

- A skipped letter (fourth parameter, unknown letter) must not shift the parameters of the letters that follow in a surprising way. Follow the specification exactly.
- Checking operator status for a *query*. `MODE #rust` is open to all.
- Removing a kicked user before sending them the `KICK`.

### Go further

Give the mode parser its own type and unit tests, with no channel involved.

## Stage 10: Keys, limits, invitations and bans (`access`)

### Goal

Channel modes `k`, `l`, `i`, `b` and `INVITE` (**R22**, **R23**).

### Concepts

- **Admission checks happen in a fixed order**, so a user gets one clear reason.
- **Invitations are state about a user** stored on a channel. Store the id, and think about when it must disappear.
- **Glob matching.** `*` and `?` against `nick!user@host`. The obvious recursive solution can take exponential time, and a mask is something a stranger types.

### Steps

1. Add `k` and `l` to your mode code. The key is hidden from non-members.
2. Add `i` and `INVITE`. An invitation is used up by joining, and dies with the user or the channel.
3. In `names.rs`, write mask completion and matching, with unit tests including a mask of many stars against a long non-matching string.
4. Add the ban list, the list query, and the effect of a ban on speaking.

### Check

Alice types:

```text
JOIN #club
MODE #club +k sesame
MODE #club +b eve
MODE #club b
```

```text
...
:alice!al@127.0.0.1 MODE #club +k sesame
:alice!al@127.0.0.1 MODE #club +b eve!*@*
:irc.localhost 367 alice #club eve!*@*
:irc.localhost 368 alice #club :End of channel ban list
```

Bob then types `JOIN #club` and is told:

```text
:irc.localhost 475 bob #club :Cannot join channel (+k)
```

Run the harness with `--stage access`.

### Hints

<details>
<summary>Hint 1</summary>

A matcher needs no recursion and no stack: when a mismatch happens, only the **most recent** `*` ever needs to be given one more byte.
</details>

<details>
<summary>Hint 2</summary>

Bans compare with casemapping, so fold both sides, or compare byte by byte through your folding function.
</details>

### Pitfalls

- Keys are matched to channels by position in `JOIN #a,#b key1,key2`. Splitting both lists and dropping empty items shifts them.
- Leaving an id in an invite list after that user disconnects.
- Unbounded ban lists or mask lengths.

### Go further

Add ban exceptions, mode `e` ([RFC 2811 section 4.3.2](https://www.rfc-editor.org/rfc/rfc2811#section-4.3.2)).

## Stage 11: Who is who (`query`)

### Goal

`WHO`, `WHOIS` and user modes (**R24** to **R26**).

### Concepts

- **Visibility.** `+i` hides you from `WHO` run by people outside the channel.
- Clients send `WHO` and `MODE` by themselves after joining. Watch `irssi` do it.

### Steps

1. User `MODE` first: it gives you the invisible flag.
2. `WHO` for a channel and for a nickname.
3. `WHOIS`, including the optional first parameter and the list of channels, split if long.

### Check

```console
$ printf 'NICK alice\r\nUSER al 0 * :Alice Liddell\r\nMODE alice +i\r\nMODE alice\r\nWHOIS alice\r\nQUIT\r\n' | nc 127.0.0.1 6667
...
:alice!al@127.0.0.1 MODE alice :+i
:irc.localhost 221 alice +i
:irc.localhost 311 alice alice al 127.0.0.1 * :Alice Liddell
:irc.localhost 312 alice alice irc.localhost :parley
:irc.localhost 318 alice alice :End of WHOIS list
ERROR :Closing Link: 127.0.0.1 (Client Quit)
```

Run the harness with `--stage query`.

### Hints

<details>
<summary>Hint 1</summary>

The wrapping you wrote for `353` can serve `319` too, if it takes a list of words and a width.
</details>

### Pitfalls

- A `WHO` with no parameters must not index out of bounds.
- `502` for another user's mode, even if that user does not exist: do not reveal who is online.

### Go further

Keep a short history of who has left and implement `WHOWAS`.

## Stage 12: Keepalive and registration deadline (`keepalive`)

### Goal

Ping quiet clients, drop the dead, and close connections that never register (**R27**, **R28**).

### Concepts

- **A dead connection can look exactly like a quiet one.** If a laptop lid closes, no packet says so. Only asking, and waiting a limited time for an answer, finds out.
- **Deadlines from one loop.** Your reader already wakes up regularly. Each time, compare [`Instant`](https://doc.rust-lang.org/std/time/struct.Instant.html)s; no timer threads are needed.
- [Timing](SPEC.md#timing).

### Steps

1. Keep, for each connection: when it was accepted, when the last complete line arrived, and whether a `PING` is outstanding.
2. Before each read, decide: registration overdue, ping overdue, or ping due.
3. Route the removal through the function from stage 7, with the right reason.

### Check

```console
$ parley serve --ping-interval 5 --ping-timeout 5
```

Register with `nc` and type nothing. After 5 seconds you see `PING :irc.localhost`. Ignore it, and 5 seconds later:

```text
ERROR :Closing Link: 127.0.0.1 (Ping timeout: 10 seconds)
```

Run the harness with `--stage keepalive`.

### Hints

<details>
<summary>Hint 1</summary>

`Option<Instant>` says both whether a ping is outstanding and since when. A complete line sets it back to `None`.
</details>

<details>
<summary>Hint 2</summary>

A read that times out returns an error of kind `WouldBlock` or `TimedOut`, depending on the system. Treat both as "nothing yet".
</details>

### Pitfalls

- Restarting the clock on any bytes. A client that trickles one byte now and then would never time out.
- A registration deadline implemented as a read timeout, which every byte restarts.
- Read timeouts so long that deadlines are late, or so short that an idle server spins.

### Go further

Measure the time from `PING` to `PONG` and log it at `debug`.

## Stage 13: Floods, slow readers and full house (`limits`)

### Goal

Flood control, removal of clients that do not read, and the client and channel limits (**R29** to **R31**, **R13**).

### Concepts

- **Token bucket.** An allowance that refills with time permits short bursts and limits the long-run rate. [RFC 2813 section 5.8](https://www.rfc-editor.org/rfc/rfc2813#section-5.8) describes IRC's version of the idea.
- **Backpressure.** If you stop reading, TCP eventually stops the sender. A flooding client is slowed by its own connection, and you store nothing.
- **A full queue is a decision.** Blocking would let one client freeze the room; growing the queue would let it exhaust your memory. So it goes.

### Steps

1. Before processing each line, spend from the allowance; when it is empty, wait. Waiting happens in the connection's own thread and **without the lock**.
2. When `try_send` fails, remember who it was. After the current command has finished, remove them with `SendQ exceeded`.
3. A writer may be blocked inside a write to that client. Shutting down the socket releases it, so keep a [`try_clone`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.try_clone) in the state. Set a write timeout too.
4. Count connections and refuse the one too many with `ERROR`, without giving it a user or letting it delay the accept loop. Free the place when a connection is really gone.

### Check

```console
$ parley serve --flood-burst 3 --flood-rate 1
```

```console
$ printf 'PING 1\r\nPING 2\r\nPING 3\r\nPING 4\r\nPING 5\r\n' | nc 127.0.0.1 6667
```

Three replies come at once, then one each second. Run the harness with `--stage limits`.

### Hints

<details>
<summary>Hint 1</summary>

No refill thread is needed. When you look at the allowance, add `elapsed × rate`, cap it at the burst, and remember when you looked.
</details>

<details>
<summary>Hint 2</summary>

Removing a slow client sends `QUIT` to others, whose queues might be full too. A list of users still to be removed, worked off in a loop, avoids recursion.
</details>

<details>
<summary>Hint 3</summary>

A decrement that happens in `Drop` happens even if the thread ends unexpectedly.
</details>

### Pitfalls

- Sleeping while holding the lock: one flooder stops the server.
- A throttled thread that never notices its user was removed or that the server is stopping.
- Removing a member while iterating over the channel's members.

### Go further

Make expensive commands, such as `LIST` and `WHO`, cost more than one line.

## Stage 14: Configuration and shutdown (`production`)

### Goal

The configuration file with full precedence and validation, a clean Ctrl-C, and careful logs (**R32**, **R33**, **R35**).

### Concepts

- **Precedence**: flag, environment, file, default. `clap`'s `env` feature settles the first two for you.
- **Validate where the value comes from and where it lands.** A bad value in the file is an error even when a flag overrides it.
- **Graceful shutdown** is telling everyone and still leaving on time.

### Steps

1. Parse the file into a struct of `Option`s with [`deny_unknown_fields`](https://serde.rs/container-attrs.html#deny_unknown_fields), then combine it with what `clap` gave you into a final settings struct with no `Option` it does not need.
2. Make a configuration error its own type, so that `main` can give it exit status 2.
3. On Ctrl-C set a flag. Let the accept loop see it ([`set_nonblocking`](https://doc.rust-lang.org/std/net/struct.TcpListener.html#method.set_nonblocking) helps).
4. Queue the `ERROR` line to every connection, with no `QUIT`s, then wait a limited time for the connections to finish.
5. Review your logs: connects, registrations and departures with addresses; never a password or a message.
6. Finish the unit and integration tests listed under [Acceptance criteria](SPEC.md#acceptance-criteria).

### Check

```console
$ printf 'name = "chat.example.org"\n' > parley.toml
$ parley serve --config parley.toml
```

Connect, register, then press Ctrl-C in the server's terminal. The client sees:

```text
ERROR :Closing Link: 127.0.0.1 (Server shutting down)
```

and `echo $?` in the server's terminal prints `0`. Run the whole harness:

```bash
cargo run -p draugr-harness -- 30 --bin /path/to/parley/target/debug/parley
```

Then have the party you built this for: two IRC clients, one channel. In `weechat`:

```text
/server add home 127.0.0.1/6667 -notls
/connect home
/join #rust
```

### Hints

<details>
<summary>Hint 1</summary>

One small generic function can take the flag, the file value, the default and the allowed range for every numeric setting.
</details>

<details>
<summary>Hint 2</summary>

`Option<T>` fields in the `clap` struct, without `default_value`, let you tell "not given" from "given the default".
</details>

### Pitfalls

- Joining connection threads with no time limit: a client that does not read would keep the server alive.
- Printing the whole settings struct at start, password included.
- `clap` reading `PARLEY_PASSWORD` into a flag. There must be no `--password`.

### Go further

- Reload the message of the day without restarting.
- TLS on port 6697. Tutorial 52 builds a TLS terminating proxy that could sit in front of `parley` unchanged.
- Read [RFC 2813](https://www.rfc-editor.org/rfc/rfc2813) and think about what would have to change for two servers to share one network.
