# 18. Syslog sender and collector: guide

Twelve stages. Stages 1 to 3 build the sender over UDP, stages 4 to 6 the collector, stages 7 and 8 add TCP to both, and the last four make it hold up. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R9** refer to it.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new syslogr
```

```bash
cd syslogr
```

Add these dependencies to `Cargo.toml`:

```toml
[dependencies]
anyhow = "1.0.105"
clap = { version = "4.6.10", features = ["derive", "env"] }
ctrlc = { version = "3.5.4", features = ["termination"] }
env_logger = "0.11.13"
gethostname = "1.1.0"
jiff = "1.1.1"
log = "0.4.35"
serde = { version = "1.0.230", features = ["derive"] }
serde_json = "1.0.157"
thiserror = "2.0.24"
toml = "1.2.3"
```

| Crate | Why |
|---|---|
| [`clap`](https://docs.rs/clap) | Command line parsing; its `env` feature reads environment variables too |
| [`thiserror`](https://docs.rs/thiserror), [`anyhow`](https://docs.rs/anyhow) | Error types in the library, context in the binary |
| [`log`](https://docs.rs/log), [`env_logger`](https://docs.rs/env_logger) | Your program's own diagnostics, on stderr |
| [`jiff`](https://docs.rs/jiff) | The current time, and calendar rules. Calendars are not what this tutorial teaches |
| [`gethostname`](https://docs.rs/gethostname) | The system's host name, which `std` does not give |
| [`serde`](https://serde.rs), [`serde_json`](https://docs.rs/serde_json) | JSON output (stage 6) |
| [`toml`](https://docs.rs/toml) | The configuration file (stage 12) |
| [`ctrlc`](https://docs.rs/ctrlc) | Running your code on Ctrl-C (stage 11) |

There is no syslog crate and no async runtime: the format and the transports are what you are here to write.

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs       parse arguments, set up logging, call the library, choose the exit code
  lib.rs        declares the modules
  message.rs    the message: its parts, encoding, parsing; no sockets
  send.rs       the sender
  frame.rs      finding messages in a TCP stream
  collect.rs    the collector's sockets and threads
  output.rs     turning a message into one output line
  config.rs     the configuration file and precedence
```

Keep the package name `syslogr`, so that log lines and defaults read as in the spec.

To run the harness, stay in the Draugr repository and point it at your binary:

```bash
cargo run -p draugr-harness -- 18 --bin /path/to/syslogr/target/debug/syslogr --stage send
```

`--stage` runs every stage up to and including the one named, so earlier work stays checked. Run `cargo build` in your project first.

Run these in your project as you go, not only at the end:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

## Stage 1: Send one message in a datagram (`send`)

### Goal

`syslogr send hello` sends one well-formed message over UDP (**R1**, **R2**).

### Concepts

- **The message is one line of fields** with exactly one space between them, and `-` where there is nothing to say.
- **A datagram is the message.** No length, no newline: the edges of the datagram are the edges of the message.
- **The byte order mark.** Three bytes, `EF BB BF`, that say "what follows is UTF-8". They are one `char`, `'\u{FEFF}'`.
- **UDP sends and forgets.** Success means your system accepted the datagram, not that anyone received it.

Read [Protocol](SPEC.md#protocol) as far as "Framing".

### Steps

1. Define the command line with `clap`'s derive API: `--help`, `--version`, and the subcommands `send` and `collect`. `collect` may report "not yet".
2. Give `send` the flags `--host`, `--port`, `--hostname`, `--app-name`, `--procid`, `--msgid` and `--timestamp`, and a `MESSAGE`. For now, put `-` where a flag is absent, and `<13>1` at the front of every message.
3. In `message.rs`, make a type that holds the parts of a message, and write a function that turns it into bytes. Test it without a socket.
4. Resolve the address, bind a socket on any port, and send.

### Check

In one terminal, watch what arrives:

```bash
nc -u -l 127.0.0.1 5514
```

In another:

```bash
syslogr send --hostname web1 --app-name shop --procid 7 --timestamp - hello
```

The first shows `<13>1 - web1 shop 7 - - hello`, with the mark invisible before `hello` and no newline after it. Stop `nc` with Ctrl-C, then run the harness with `--stage send`.

### Hints

<details>
<summary>Hint 1</summary>

A socket bound to an IPv4 address cannot send to an IPv6 one. Resolve first with [`ToSocketAddrs`](https://doc.rust-lang.org/std/net/trait.ToSocketAddrs.html), then choose what to bind.
</details>

<details>
<summary>Hint 2</summary>

Compare [`UdpSocket::send_to`](https://doc.rust-lang.org/std/net/struct.UdpSocket.html#method.send_to) with `connect` followed by `send`. On a connected socket, a later send can fail because of an earlier datagram that nobody wanted. The specification wants no such surprises.
</details>

### Pitfalls

- Building the message as a `String` only. Later, `MSG` may hold bytes that are not UTF-8.
- `println!` in `send`. It writes nothing to stdout.

### Go further

Send a second message without restarting `nc`. Many versions of `nc -u -l` show nothing: they `connect` to the first sender they hear from. What does that do to a UDP socket?

## Stage 2: Fill in and check the header (`header`)

### Goal

Every header field has a flag or a sensible default, and a bad value is refused before anything is sent (**R3** to **R5**).

### Concepts

- **Priority** packs two numbers into one: `facility * 8 + severity`.
- **Make invalid values impossible.** If a `Severity` or a header field can only be built from a good string, the encoder never needs to check.
- **A grammar is stricter than a date library.** Libraries accept many spellings of a time. This format accepts one shape.

Read [Priority](SPEC.md#priority), [Timestamp](SPEC.md#timestamp) and [Header fields](SPEC.md#header-fields).

### Steps

1. Make enums for facility and severity, with their names and codes in both directions.
2. Make a type for a header field that is checked against a maximum length when built.
3. Write a function that accepts a timestamp only in the specification's shape, with a real date. The collector will use the same one, so give it bytes or a `&str` and keep it free of the command line.
4. Fill in the defaults: the time now, the host name, `syslogr`, your process id.
5. Make `main` return an [`ExitCode`](https://doc.rust-lang.org/std/process/struct.ExitCode.html): 2 for what the user gave you, 1 for what went wrong later.

### Check

```bash
syslogr send --facility local4 --severity notice hello
```

`nc -u -l 127.0.0.1 5514` shows a message starting `<165>1 `, with a time ending in six digits and `Z`. `--severity error` is refused with status 2. Run the harness with `--stage header`.

### Hints

<details>
<summary>Hint 1</summary>

[`jiff::Timestamp`](https://docs.rs/jiff/latest/jiff/struct.Timestamp.html) prints itself in UTC. Look at how a precision in the format string changes the digits after the point.
</details>

<details>
<summary>Hint 2</summary>

[`jiff::civil::Date::new`](https://docs.rs/jiff/latest/jiff/civil/struct.Date.html#method.new) knows which years have a 29 February. [`std::process::id`](https://doc.rust-lang.org/std/process/fn.id.html) gives your process id.
</details>

<details>
<summary>Hint 3</summary>

[`u8::is_ascii_graphic`](https://doc.rust-lang.org/std/primitive.u8.html#method.is_ascii_graphic) is exactly the grammar's "visible ASCII".
</details>

### Pitfalls

- Slicing a `&str` at fixed positions to pick out the digits of a timestamp. A multi-byte character there is a panic. Work on bytes.
- Using a host name you did not check. It is input like any other.

### Go further

Accept severities as numbers too. What does `--help` need to say then?

## Stage 3: Add structured data (`structured`)

### Goal

`--sd` attaches named values to a message, escaped correctly (**R6**).

### Concepts

- **Structured data is for programs.** `id="1017"` can be searched and counted; "order 1017 failed" has to be guessed at.
- **Escaping is the sender's job**, so that the receiver can find where a value ends. Three characters need it here.
- **Order and grouping.** An SD-ID appears once; its parameters may repeat.

Read [Structured data](SPEC.md#structured-data) and [Structured data on the command line](SPEC.md#structured-data-on-the-command-line).

### Steps

1. Model an element as an identifier and a list of name and value pairs, and a message as holding a list of elements.
2. Parse each `--sd` argument, checking both names.
3. Merge arguments with the same identifier, keeping first-appearance order.
4. Extend your encoder, escaping values as you go.

### Check

```bash
syslogr send --sd 'order@32473 id=1017' --sd 'order@32473 note=a "b" [c]' paid
```

The datagram holds `[order@32473 id="1017" note="a \"b\" [c\]"]`. Run the harness with `--stage structured`.

### Hints

<details>
<summary>Hint 1</summary>

[`str::split_once`](https://doc.rust-lang.org/std/primitive.str.html#method.split_once) cuts at the first match only, which is what both cuts here want.
</details>

<details>
<summary>Hint 2</summary>

A map would lose the order. There are few elements in a message: a `Vec` that you search is enough.
</details>

### Pitfalls

- Escaping by replacing `"` first and `\` second, which escapes the backslashes you just added.

### Go further

RFC 5424 section 7.3 defines `meta` with a `sequenceId`. Add it to every message of a run. What can a collector learn from it over UDP?

## Stage 4: Receive datagrams and write them safely (`collect`)

### Goal

`syslogr collect --format raw` writes each datagram as one line, with nothing in it that can harm a terminal or forge a line (**R7**, **R8**).

### Concepts

- **Log injection.** If a user name holds a line feed, and you write it as it is, the user writes the next line of your log.
- **A buffer has a size.** A datagram larger than the buffer you receive it into loses its end, and on most systems nothing tells you.
- **Output is buffered.** A pipe holds your line until the buffer fills, unless you flush.

Read [What the collector writes](SPEC.md#what-the-collector-writes) as far as "Escaping".

### Steps

1. Give `collect` the flags `--host`, `--port`, `--transport` and `--format`. Only UDP and `raw` need to work yet.
2. Bind, log `listening on udp HOST:PORT` with the address you got, and receive in a loop.
3. In `output.rs`, write a pure function from bytes to an escaped string. It is the most important thing in this stage to unit test, with invalid UTF-8 in the middle, at the end, and next to a multi-byte character.
4. Write each line to standard output and flush.

### Check

```console
$ syslogr collect --format raw
```

Then, in another terminal:

```bash
printf 'a\nb\033[2J' | nc -u -w1 127.0.0.1 5514
```

The collector shows `a#012b#033[2J`. Run the harness with `--stage collect`.

### Hints

<details>
<summary>Hint 1</summary>

[`<[u8]>::utf8_chunks`](https://doc.rust-lang.org/std/primitive.slice.html#method.utf8_chunks) splits any bytes into valid text and the invalid bytes that follow it.
</details>

<details>
<summary>Hint 2</summary>

[`char::is_control`](https://doc.rust-lang.org/std/primitive.char.html#method.is_control) covers both control ranges in the specification. `{:03o}` formats a number as three octal digits.
</details>

### Pitfalls

- [`String::from_utf8_lossy`](https://doc.rust-lang.org/std/string/struct.String.html#method.from_utf8_lossy), which throws away which bytes were wrong.
- [`char::escape_default`](https://doc.rust-lang.org/std/primitive.char.html#method.escape_default), which also escapes every letter outside ASCII.

### Go further

Try `printf '\342\200\256abc'` (a right-to-left override). It is not a control character. What does your terminal do, and what would you add to the rule?

## Stage 5: Take the header apart (`parse`)

### Goal

The default `text` format shows the priority as names and each field in its place; anything that breaks the rules is `invalid` (**R9**, **R10**).

### Concepts

- **Parse, don't poke.** Turn the bytes into your message type once, and let everything afterwards work with that.
- **Strict about structure, open about text.** A bad header means you cannot trust your reading of it. A strange `MSG` is just text.
- **Errors with reasons.** The output says `invalid`; your log says why.

Read [Message format](SPEC.md#message-format) again, and the [invalid examples](SPEC.md#error-and-edge-case-examples).

### Steps

1. Write a parser from `&[u8]` to your message type, with a `thiserror` error naming each way it can fail. `msg` stays bytes. A shape to aim at:

   ```rust,ignore
   pub fn parse(input: &[u8]) -> Result<Message, ParseError> {
       todo!()
   }
   ```

2. Leave structured data for the next stage; accept `-` there for now.
3. Format a parsed message as the `text` line, and an error as `invalid`.
4. Unit test every row of the two example tables that does not need structured data. Add one that encodes a message and parses it back.

### Check

```bash
printf '<34>1 2026-12-26T09:00:00Z web1 su - ID47 - failed' | nc -u -w1 127.0.0.1 5514
```

```text
auth.crit 2026-12-26T09:00:00Z web1 su - ID47 - failed
```

Run the harness with `--stage parse`.

### Hints

<details>
<summary>Hint 1</summary>

A small type that holds the input and a position, with methods such as "take up to the next space" and "expect this byte", keeps the parser flat and free of index arithmetic.
</details>

<details>
<summary>Hint 2</summary>

`splitn` on spaces works for the header, but not for what comes after it: values in structured data hold spaces.
</details>

<details>
<summary>Hint 3</summary>

`"013".parse::<u8>()` succeeds. The grammar does not allow it.
</details>

### Pitfalls

- Indexing `input[0]` without knowing there is one. Feed your parser every prefix of a good message in a test: none may panic.

### Go further

Many devices still send the RFC 3164 format. Recognize it and show what you can. Where does it leave you guessing?

## Stage 6: Parse structured data and write JSON (`json`)

### Goal

The collector understands structured data, and `--format json` gives programs every part of a message (**R11**).

### Concepts

- **A value can hold the closing characters.** You cannot find the end of an element by searching for `]`.
- **Two forms of one value.** `text` output shows it as it arrived, escapes and all; JSON shows what it means.
- **Unknown escapes are kept.** `\n` inside a value is a backslash and an `n`, not a line feed.

Read [Structured data](SPEC.md#structured-data) and [`json`](SPEC.md#json).

### Steps

1. Extend the parser to elements and parameters, unescaping values. Keep the original bytes of the structured data too, for `text` output.
2. Check that values are UTF-8 and that no identifier repeats.
3. Make serializable types for the JSON object and let `serde_json` write it. Do not build JSON with `format!`.

### Check

With `collect --format json` running:

```bash
syslogr send --sd 'order@32473 id=1017' --hostname web1 paid
```

One line of JSON with a `structured_data` array appears. Run the harness with `--stage json`.

### Hints

<details>
<summary>Hint 1</summary>

Keys come out in the order of your struct's fields. An `Option` field that is `None` is written as `null`.
</details>

<details>
<summary>Hint 2</summary>

Three states of `msg` (absent, empty, text) fit in an `Option` of bytes.
</details>

### Pitfalls

- Collecting a value into a `String` one byte at a time with `as char`, which mangles everything outside ASCII.

### Go further

Feed the parser random bytes with [`cargo fuzz`](https://rust-fuzz.github.io/book/). What should be true of every input?

## Stage 7: Send over TCP, one message or a stream of lines (`tcp-send`)

### Goal

`--transport tcp` sends framed messages, and without `MESSAGE` every line of input becomes a message (**R12**, **R13**, **R22**).

### Concepts

- **A stream has no edges.** Say how long each message is, or mark its end.
- **A delimiter cannot carry itself.** That is why counting is the default, and why `lf` framing must refuse some messages.
- **Fail early.** A message that cannot be framed is found before you connect.
- **Send as you read.** `tail -f app.log | syslogr send` must deliver each line when it appears, not at the end.

Read [TCP](SPEC.md#tcp).

### Steps

1. Add `--transport`, `--framing` and `--timeout`.
2. Connect with a timeout, set a write timeout, and name the address in every error.
3. Frame each message both ways.
4. When there is no `MESSAGE`, read standard input one line at a time. Each line is bytes, not necessarily UTF-8, and may be any length: keep no more than you could send.

### Check

```bash
nc -l 127.0.0.1 5514
```

```bash
printf 'one\ntwo\n' | syslogr send --transport tcp --hostname h --timestamp -
```

`nc` shows two counted messages run together, like `32 <13>1 - h syslogr 812 - - one32 <13>1 - h syslogr 812 - - two`. The three bytes of the mark are counted but invisible, and your process id, so perhaps the counts, will differ. Run the harness with `--stage tcp-send`.

### Hints

<details>
<summary>Hint 1</summary>

[`TcpStream::connect_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.connect_timeout) takes one address; a name may resolve to several. Its error kind tells you whether time ran out.
</details>

<details>
<summary>Hint 2</summary>

[`BufRead::read_until`](https://doc.rust-lang.org/std/io/trait.BufRead.html#method.read_until) has no limit of its own. [`Read::take`](https://doc.rust-lang.org/std/io/trait.Read.html#method.take) can give it one, or work with `fill_buf` and `consume`.
</details>

<details>
<summary>Hint 3</summary>

Write the count and the message with one `write_all`. Two small writes can become two small packets.
</details>

### Pitfalls

- Counting characters instead of bytes.
- Using `lines()`, which fails on the first byte that is not UTF-8.

### Go further

Stop the collector while a long `send` is running. How many writes succeed before you hear about it? This is why RFC 6587 offers no delivery guarantee.

## Stage 8: Collect from TCP connections (`tcp-collect`)

### Goal

The collector listens on both transports and finds the messages in each stream, however they are split (**R14** to **R16**).

### Concepts

- **One read is not one message.** It may hold a third of one, or ten.
- **Look at the first byte** of each frame to learn which framing it uses.
- **Threads that share an output.** One thread per connection, one for UDP, and lines that must not interleave. Sending values over a channel to a single writer solves this without a lock.
- **A broken stream stays broken.** After a bad count you do not know where anything starts, so the only safe answer is to close.

Read [TCP](SPEC.md#tcp) and [States](SPEC.md#states).

### Steps

1. In `frame.rs`, write a reader over anything that implements [`BufRead`](https://doc.rust-lang.org/std/io/trait.BufRead.html), returning one message at a time. A shape to aim at:

   ```rust,ignore
   pub struct Frame { pub message: Vec<u8> }

   pub fn next_frame<R: std::io::BufRead>(reader: &mut R) -> Result<Option<Frame>, FrameError> {
       todo!()
   }
   ```

2. Unit test it with a reader that hands out one byte at a time.
3. Start a writer thread fed by a [`sync_channel`](https://doc.rust-lang.org/std/sync/mpsc/fn.sync_channel.html). Move your output code into it.
4. Bind both sockets before logging either, then give UDP a thread and each accepted connection another. Log each connection with its address.

### Check

With `collect` running:

```bash
printf '19 <13>1 - - - - - - a<13>1 - - - - - - b\n' | nc -w1 127.0.0.1 5514
```

```text
user.notice - - - - - - a
user.notice - - - - - - b
```

Run the harness with `--stage tcp-collect`.

### Hints

<details>
<summary>Hint 1</summary>

[`BufReader::with_capacity`](https://doc.rust-lang.org/std/io/struct.BufReader.html#method.with_capacity) around a slice reader with capacity 1 is an easy way to force tiny reads in a test.
</details>

<details>
<summary>Hint 2</summary>

[`read_exact`](https://doc.rust-lang.org/std/io/trait.Read.html#method.read_exact) returns `UnexpectedEof` if the stream ends first. That is the unfinished frame.
</details>

<details>
<summary>Hint 3</summary>

[`std::thread::Builder::spawn`](https://doc.rust-lang.org/std/thread/struct.Builder.html#method.spawn) returns an error where `thread::spawn` would panic.
</details>

### Pitfalls

- Parsing the count with no limit on its digits.
- Creating a new `BufReader` for each frame: whatever it had read ahead is gone.
- Logging received bytes with `{}`. Your own log is a log too.

### Go further

Point tutorial 6's netcat clone at the collector and type messages by hand.

## Stage 9: Bound every message and every connection (`limits`)

### Goal

Nothing a peer sends can make your program use unbounded memory, and nobody can hold connections forever (**R17**, **R18**).

### Concepts

- **A count is a claim, not a reason to allocate.** `999999999 ` costs a peer ten bytes.
- **Truncate and resynchronize.** The rest of a long frame must still be read, or the next count is lost in the middle of it.
- **Idle means no progress.** A read timeout restarts with every byte; a peer that sends one byte now and then never trips it.

Read [Message size](SPEC.md#message-size) and [Timing](SPEC.md#timing).

### Steps

1. Add `--max-size` to both commands. In the sender, cut long messages, without splitting a character of UTF-8 text, and refuse one whose header does not fit.
2. In the frame reader, keep at most `max-size` bytes and discard the rest, for both framings.
3. Receive datagrams so that a long one is noticed and cut.
4. Add `--max-clients`, freeing the place however the thread ends.
5. Add `--idle-timeout`, measured from the last complete message.

### Check

```bash
syslogr collect --max-size 480 --format raw
```

```bash
printf '%0.s.' {1..600} | syslogr send --transport tcp --hostname h
```

The collector writes one line of 480 bytes and logs a warning. Run the harness with `--stage limits`.

### Hints

<details>
<summary>Hint 1</summary>

[`str::is_char_boundary`](https://doc.rust-lang.org/std/primitive.str.html#method.is_char_boundary) tells you where you may cut.
</details>

<details>
<summary>Hint 2</summary>

`io::copy` from a `take` into [`io::sink`](https://doc.rust-lang.org/std/io/fn.sink.html) discards bytes without keeping them.
</details>

<details>
<summary>Hint 3</summary>

A reader of your own that wraps the `TcpStream` and knows a deadline can set the read timeout to the time that remains before each read. The frame reader need not know.
</details>

<details>
<summary>Hint 4</summary>

A value whose [`Drop`](https://doc.rust-lang.org/std/ops/trait.Drop.html) gives back a place in an `AtomicUsize` count runs on every way out.
</details>

### Pitfalls

- `set_read_timeout` with a zero duration is an error.
- A datagram of exactly `max-size` bytes is not truncated. How do you tell it from a longer one?

### Go further

Add a limit on connections from one address. Why is that not possible for UDP senders in the same way?

## Stage 10: Many senders, a file and a filter (`many`)

### Goal

Slow senders delay nobody, output can go to a file, and unwanted severities can be left out (**R19**, **R20**).

### Concepts

- **Backpressure.** When the writer falls behind, a bounded channel makes TCP readers wait, and TCP makes their senders wait. UDP has no such thing: the system drops datagrams.
- **Flush when idle.** Flushing every line is slow under load; never flushing hides the last lines. Flush when nothing is waiting.
- **Fail at startup.** A file that cannot be opened should be reported before you claim to be listening.

### Steps

1. Add `--output`, opened for appending.
2. Make the writer drain what is waiting, then flush.
3. Add `--min-severity`. Remember which way the numbers run.
4. Decide what happens when writing fails: the collector ends with status 1.

### Check

```bash
syslogr collect --output collected.log --min-severity warning
```

```bash
syslogr send --severity info quiet
```

```bash
syslogr send --severity err loud
```

`collected.log` holds only the second. Run the harness with `--stage many`.

### Hints

<details>
<summary>Hint 1</summary>

[`Receiver::try_recv`](https://doc.rust-lang.org/std/sync/mpsc/struct.Receiver.html#method.try_recv) says whether anything is waiting, without blocking.
</details>

<details>
<summary>Hint 2</summary>

A `Box<dyn Write + Send>` lets one writer serve both a file and standard output.
</details>

### Pitfalls

- Filtering away invalid messages. They are the ones worth seeing.

### Go further

Count the datagrams you received and print the total every minute. Send ten thousand in a loop. How many arrive?

## Stage 11: Stop on Ctrl-C without losing anything (`shutdown`)

### Goal

Ctrl-C ends the collector promptly, with everything it had received already written (**R21**).

### Concepts

- **Three things block**: `accept`, `recv_from` and each connection's `read`. A flag alone wakes none of them.
- **Drain before leaving.** When every sender of a channel is gone, the receiver gets what is left and then an error. That is your signal that nothing more is coming.
- **Still leave on time.** If whatever reads your output has stopped, the writer blocks. Wait for it only so long.

### Steps

1. Install a handler with `ctrlc` that sets a shared flag.
2. Make each blocking call notice it.
3. Stop the producers, let the writer empty the channel and flush, and exit with status 0.
4. Give the whole shutdown a deadline.

### Check

Start the collector, connect with `nc 127.0.0.1 5514`, send half a line, and press Ctrl-C in the collector's terminal. It exits at once. Run the harness with `--stage shutdown`.

### Hints

<details>
<summary>Hint 1</summary>

For UDP, a read timeout and a loop are enough. For TCP accept, use a [non-blocking listener](https://doc.rust-lang.org/std/net/struct.TcpListener.html#method.set_nonblocking) polled with short sleeps, or connect to yourself from the handler.
</details>

<details>
<summary>Hint 2</summary>

[`TcpStream::shutdown`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.shutdown) on a clone of a connection makes a `read` blocked in another thread return.
</details>

<details>
<summary>Hint 3</summary>

A channel that the writer sends on when it finishes, with [`recv_timeout`](https://doc.rust-lang.org/std/sync/mpsc/struct.Receiver.html#method.recv_timeout) on the other end, is a join with a deadline.
</details>

### Pitfalls

- Keeping a spare `SyncSender` in the main thread, so that the writer never sees the channel close.
- On some systems an accepted socket inherits the listener's non-blocking mode. Set it back.

### Go further

Reopen the output file on SIGHUP, so that the log can be rotated. Which crate or feature do you need that `ctrlc` does not give?

## Stage 12: Read a configuration file (`config`)

### Goal

Settings come from flags, the environment, a file or defaults (**R23**, **R24**).

### Concepts

- **Layers.** Each setting is taken from the highest layer that has it. `clap` already merges flags and environment for you.
- **Validate the result, wherever it came from.** A bad value in the file must be refused like a bad flag.

Read [Configuration](SPEC.md#configuration).

### Steps

1. Give every optional flag its environment variable and no `clap` default, so that you can tell "not given" from "given".
2. Read the file with `serde`, rejecting unknown keys and tables.
3. Merge, then validate, in one place. Unit test the precedence.

### Check

```bash
cat > syslogr.toml <<'EOF'
[send]
facility = "local0"
app_name = "shop"
EOF
```

`syslogr send --config syslogr.toml hello` sends a message starting `<133>1` from `shop`. Then run the whole harness, without `--stage`:

```bash
cargo run -p draugr-harness -- 18 --bin /path/to/syslogr/target/debug/syslogr
```

### Hints

<details>
<summary>Hint 1</summary>

[`#[serde(deny_unknown_fields)]`](https://serde.rs/container-attrs.html#deny_unknown_fields) and `#[serde(default)]` do most of the work.
</details>

### Pitfalls

- Error messages from a bad file that do not say which file.

### Go further

Let the collector's table name several listeners, each with its own output file.

## Finishing up

Check your program against the "production grade" points: no `unwrap` on input or I/O paths, logs on stderr, unit tests for the parser and the frame reader, integration tests that run the collector on port 0, and a clean `cargo clippy --all-targets -- -D warnings`.

Then use it for something: pipe a real program's output through `syslogr send`, and keep what matters with `--min-severity`.
