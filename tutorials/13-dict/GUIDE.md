# 13. DICT: guide

Sixteen stages. Each adds one behavior and leaves you with a program that compiles and runs. You build the server first, talking to it with `nc`, and then the client. The [specification](SPEC.md) is the authority; requirement ids such as **R6** refer to it.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new dictr
```

```bash
cd dictr
```

Add these dependencies to `Cargo.toml`:

```toml
[dependencies]
anyhow = "1.0.105"
clap = { version = "4.6.10", features = ["derive", "env"] }
ctrlc = { version = "3.5.4", features = ["termination"] }
env_logger = "0.11.13"
log = "0.4.35"
serde = { version = "1.0.230", features = ["derive"] }
thiserror = "2.0.24"
toml = "1.2.3"
```

| Crate | Why |
|---|---|
| [`clap`](https://docs.rs/clap) | Command line parsing; its `env` feature reads environment variables too |
| [`thiserror`](https://docs.rs/thiserror) | Error types for your library |
| [`anyhow`](https://docs.rs/anyhow) | Adding context to errors in the binary |
| [`log`](https://docs.rs/log), [`env_logger`](https://docs.rs/env_logger) | Diagnostics on stderr |
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | Dictionary files (stage 4) and the configuration file (stage 15) |
| [`ctrlc`](https://docs.rs/ctrlc) | Running your code on Ctrl-C (stage 16) |

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs       parse arguments, set up logging, call the library, choose the exit code
  lib.rs        declares the modules
  words.rs      splitting a line into words, used by server and client
  wire.rs       reading lines, writing and reading text bodies
  dictionary.rs loading databases and searching them
  command.rs    what a command line means
  session.rs    one client's conversation
  server.rs     listening and accepting
  client.rs     asking a question
  config.rs     the configuration file and precedence
```

Keep the package name `dictr`, so that log lines read as in the spec.

To run the harness, stay in the Draugr repository and point it at your binary:

```bash
cargo run -p draugr-harness -- 13 --bin /path/to/dictr/target/debug/dictr --stage greet
```

`--stage` runs every stage up to and including the one named, so earlier work stays checked. Run `cargo build` in your project first.

Run these in your project as you go, not only at the end:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

## Stage 1: Greet, and say goodbye (`greet`)

### Goal

`dictr serve` greets each client with `220` and obeys `QUIT` (**R1** to **R3**, **R36**).

### Concepts

- **The server speaks first.** The client waits to learn whether it is welcome.
- **Status codes.** A program reads the three digits; a person reads the rest. Look at the table of first digits in [Message format](SPEC.md#message-format).
- **A session.** In Finger, one connection carried one question. Here it stays open, so your code needs a loop: read a command, reply, repeat.
- **Replies are a closed set.** An enum with one variant per reply, or one function that owns all the status texts, keeps spelling in one place.

Read [The greeting](SPEC.md#the-greeting).

### Steps

1. Define the command line with `clap`'s derive API: `--version`, `--help`, and a subcommand `serve` with `--dicts`, `--host` and `--port` (0 allowed). Accept `--dicts` now; you will read it in stage 4.
2. Turn on `env_logger` in `main`, at `info` when `RUST_LOG` is unset.
3. Make `main` return an [`ExitCode`](https://doc.rust-lang.org/std/process/struct.ExitCode.html) and print errors to stderr.
4. Split binding from running, so a test can learn the port in between. Log `listening on HOST:PORT` with the bound address.
5. For each connection, one at a time for now: send the greeting, then read lines until `QUIT` in any mix of case, answer `221` and close. [`BufReader`](https://doc.rust-lang.org/std/io/struct.BufReader.html) is enough for this stage.
6. Build the message identifier from a connection counter and [`std::process::id`](https://doc.rust-lang.org/std/process/fn.id.html).

### Check

```bash
dictr serve --dicts dicts
```

In another terminal, run `nc 127.0.0.1 2628`, type `quit` and press Return:

```console
$ nc 127.0.0.1 2628
220 dictr server ready <mime> <1.4821@dictr>
quit
221 closing connection
```

Your process ID will differ from `4821`. `nc` sends a bare LF, which the spec accepts.

Run the harness with `--stage greet`.

### Hints

<details>
<summary>Hint 1</summary>

[`str::eq_ignore_ascii_case`](https://doc.rust-lang.org/std/primitive.str.html#method.eq_ignore_ascii_case) compares command words without allocating.
</details>

<details>
<summary>Hint 2</summary>

Format a whole reply, CRLF included, into one `String` and write it with one `write_all`.
</details>

### Pitfalls

- `writeln!` sends LF only. Status lines end in CRLF.
- Treating a read of 0 bytes as an empty line. It means the client has gone.

### Go further

Watch the greeting with `sudo tcpdump -i lo0 -X port 2628` (`-i lo` on Linux), on your own machine only.

## Stage 2: Command lines and status codes (`lines`)

### Goal

Lines are framed and limited correctly, and `STATUS`, `CLIENT` and `HELP` work (**R4** to **R6**, **R22**).

### Concepts

- **The buffer outlives the line.** One read may hold two and a half commands. What follows the first LF is the start of the next command, and RFC 2229 [section 4](https://www.rfc-editor.org/rfc/rfc2229#section-4) says you must not lose it.
- **Two limits.** One is about the protocol (1024 characters: refuse the command, carry on). The other protects your memory (6144 bytes with no end in sight: give up).
- **Characters are not bytes.** In UTF-8, `é` is two bytes and one character.
- **Know what is wrong before you say so.** `500` means no such command, `501` that you know the command and its parameters are wrong, `502` that you know it and do not do it.

Read [Framing](SPEC.md#framing) and [Commands and replies](SPEC.md#commands-and-replies).

### Steps

1. Replace `BufReader::lines` with a line reader of your own that holds a byte buffer between calls. A shape to aim at:

   ```rust,ignore
   pub enum Line { /* a line, one that is too long, a hopeless one, the end */ }

   pub struct LineReader<R> { /* private */ }

   impl<R: std::io::Read> LineReader<R> {
       pub fn next_line(&mut self) -> std::io::Result<Line> {
           todo!()
       }
   }
   ```

   Because it is generic over [`Read`](https://doc.rust-lang.org/std/io/trait.Read.html), you can test it with no socket, using a reader of your own that returns one byte per call.
2. Parse each line into a `Command` enum. For now, split it at white space. Stage 3 does it properly.
3. Answer `STATUS`, `CLIENT`, `HELP`, unknown and unimplemented commands.
4. After `500 line too long` for a hopeless line, and after `221`, shut down your sending side and drain for at most two seconds, as in tutorial 03.
5. Log each command at `info`, with control characters escaped.

### Check

```bash
printf 'STATUS\r\nFROB\r\nSTATUS now\r\nQUIT\r\n' | nc 127.0.0.1 2628
```

After the greeting:

```text
210 ok
500 unknown command
501 illegal parameters
221 closing connection
```

Run the harness with `--stage lines`.

### Hints

<details>
<summary>Hint 1</summary>

Look for an LF in what you already hold **before** reading more.
</details>

<details>
<summary>Hint 2</summary>

[`Vec::drain`](https://doc.rust-lang.org/std/vec/struct.Vec.html#method.drain) takes the first line out and keeps the rest.
</details>

<details>
<summary>Hint 3</summary>

The `Debug` format of a string, `{:?}`, escapes control characters.
</details>

### Pitfalls

- Creating a new buffer for every line, which throws pipelined commands away.
- Refusing exactly 1024 characters, or counting without the CRLF.

### Go further

Count how many `read` calls your server makes when you pipe 10,000 commands into it at once.

## Stage 3: Split a line into words (`words`)

### Goal

Quotes and backslashes work, and illegal lines get `501` (**R7**).

### Concepts

- **Quoting** lets one parameter contain spaces: `MATCH * exact "sea lion"` has four words.
- **A word is made of pieces.** `ab"c d"ef` is one word. So the splitter is not "find the quotes first"; it is a small **state machine** that reads one character at a time and knows whether it is between words, in a word, or inside one kind of quote.
- **An empty word exists.** `""` is a word; three spaces are not.

Read [Message format](SPEC.md#message-format).

### Steps

1. In `words.rs`, write a function from text to words, with no I/O:

   ```rust,ignore
   pub fn split(line: &str) -> Result<Vec<String>, WordError> {
       todo!()
   }
   ```

2. Turn bytes into `&str` first; a line that is not UTF-8 is illegal.
3. Make your command parser use it.
4. Unit test every line in [Error and edge-case examples](SPEC.md#error-and-edge-case-examples).

The client will use this function too, in stages 10 and 11, to read the parameters of status lines.

### Check

```bash
printf 'CLIENT "a b" c\\"d\r\nCLIENT "open\r\nQUIT\r\n' | nc 127.0.0.1 2628
```

After the greeting:

```text
250 ok
501 illegal parameters
221 closing connection
```

Run the harness with `--stage words`.

### Hints

<details>
<summary>Hint 1</summary>

Iterate with [`str::chars`](https://doc.rust-lang.org/std/primitive.str.html#method.chars). After a backslash, take the next item from the same iterator.
</details>

<details>
<summary>Hint 2</summary>

"No word yet" and "an empty word so far" are different states. An `Option<String>` expresses that.
</details>

<details>
<summary>Hint 3</summary>

[`char::is_control`](https://doc.rust-lang.org/std/primitive.char.html#method.is_control) covers exactly the controls in the spec. TAB is one, so decide about it first.
</details>

### Pitfalls

- [`split_whitespace`](https://doc.rust-lang.org/std/primitive.str.html#method.split_whitespace) treats far more than space and TAB as separators.
- Forgetting the word in progress when the line ends.

### Go further

Feed your splitter random strings and check that it never panics. Then look at [`cargo-fuzz`](https://rust-fuzz.github.io/book/cargo-fuzz.html).

## Stage 4: Load dictionaries (`databases`)

### Goal

`dictr check` counts what it loaded, and clients can list the databases (**R8** to **R10**).

### Concepts

- **Load once, share for ever.** Unlike Finger, `dictr` reads its files at startup. Data that never changes needs no lock: an [`Arc`](https://doc.rust-lang.org/std/sync/struct.Arc.html) is enough.
- **Validate at the edge.** If every text is checked when it is loaded, the code that sends it cannot produce a line that breaks the protocol.
- **Names from the network are keys, not paths.** `SHOW INFO ../../etc/passwd` is harmless if you only ever look the name up among what you loaded.
- **A text body** is lines followed by a line holding only `.`. A line of the text that starts with `.` gets another in front.

Read [Dictionaries](SPEC.md#dictionaries).

### Steps

1. Create a sample directory to work with:

   ```bash
   mkdir -p dicts
   ```

   ```bash
   printf 'description = "Animals"\n\n[[entry]]\nword = "penguin"\ntext = "penguin\\n  A bird that swims instead of flying."\n\n[[entry]]\nword = "emu"\ntext = "emu\\n  A large bird that runs."\n' > dicts/animals.toml
   ```

2. Define the file's shape with `serde`, refusing unknown fields, then convert it into your own checked types.
3. Load the directory in database order. Skip what is not a database.
4. Add the `check` subcommand. Make `serve` load before it listens. Problems are exit status 2.
5. Write **one** function that sends a text body, taking a list of lines. It adds the stuffing and the final `.`. Every body in this program goes through it.
6. Answer `SHOW DB`, `SHOW INFO` and the `SHOW` errors. Quote descriptions.

### Check

```console
$ dictr check --dicts dicts
databases: 1
entries: 2
```

```bash
printf 'SHOW DB\r\nQUIT\r\n' | nc 127.0.0.1 2628
```

After the greeting:

```text
110 1 databases present
animals "Animals"
.
250 ok
221 closing connection
```

Run the harness with `--stage databases`.

### Hints

<details>
<summary>Hint 1</summary>

[`BTreeMap`](https://doc.rust-lang.org/std/collections/struct.BTreeMap.html) keeps its keys in byte order. So does sorting a `Vec`.
</details>

<details>
<summary>Hint 2</summary>

[`std::fs::metadata`](https://doc.rust-lang.org/std/fs/fn.metadata.html) follows links and says whether the result is a regular file. Opening a named pipe would block for ever.
</details>

<details>
<summary>Hint 3</summary>

To find out that a file is over the limit, ask [`Read::take`](https://doc.rust-lang.org/std/io/trait.Read.html#method.take) for one byte more than the limit.
</details>

<details>
<summary>Hint 4</summary>

[`str::lines`](https://doc.rust-lang.org/std/primitive.str.html#method.lines) removes `\n` and `\r\n`. Read its documentation on the final line ending.
</details>

### Pitfalls

- [`read_dir`](https://doc.rust-lang.org/std/fs/fn.read_dir.html) returns entries in no particular order.
- Losing the file's path from the error. Add it where you still know it.

### Go further

Add a `--strict` option to `check` that also refuses `.toml` files with invalid names.

## Stage 5: Define a word (`define`)

### Goal

`DEFINE animals penguin` returns the definitions (**R11**, **R12**).

### Concepts

- **The key.** People do not type words the way dictionaries store them. Compare a normal form of both, and keep the original for display.
- **Compute once.** A headword's key never changes, so compute it at load time.
- **A reply can have several bodies.** `150` announces how many, each `151` introduces one, and `250` says there are no more. You must know the count before you send the first line.

Read [Word keys](SPEC.md#word-keys) and [`DEFINE`](SPEC.md#define-database-word).

### Steps

1. Write the key function and unit test each row of the table.
2. Give each entry its key when loading, and refuse an entry whose key is empty.
3. Write the search: from database name and word to a list of matches. It returns data, not wire text.
4. Turn the matches into `150`, `151`, bodies and `250`, or `552`.

### Check

```bash
curl dict://127.0.0.1:2628/d:PENGUIN:animals
```

`curl` sends `CLIENT`, `DEFINE` and `QUIT`, and prints everything the server says:

```text
220 dictr server ready <mime> <1.4821@dictr>
250 ok
150 1 definitions retrieved
151 "penguin" animals "Animals"
penguin
  A bird that swims instead of flying.
.
250 ok
221 closing connection
```

Run the harness with `--stage define`.

### Hints

<details>
<summary>Hint 1</summary>

[`char::is_alphanumeric`](https://doc.rust-lang.org/std/primitive.char.html#method.is_alphanumeric) and [`char::to_lowercase`](https://doc.rust-lang.org/std/primitive.char.html#method.to_lowercase). The second returns an iterator: one character can lower to more than one.
</details>

<details>
<summary>Hint 2</summary>

Splitting on white space and joining with single spaces does steps 2 and 4 at once.
</details>

<details>
<summary>Hint 3</summary>

Quoting a string for the wire is two replacements. Their order matters.
</details>

### Pitfalls

- Sending the client's spelling in `151` instead of the stored one.
- Stuffing only lines that are exactly `.`. Every line that starts with `.` needs it.

### Go further

Compute the reply into memory first, or stream it through a [`BufWriter`](https://doc.rust-lang.org/std/io/struct.BufWriter.html)? Measure both with a dictionary of 10,000 entries.

## Stage 6: Search every database (`search`)

### Goal

`*` and `!` work (**R13**).

### Concepts

- These are **virtual databases**: names that stand for a way of searching the real ones.
- `!` means "the first database that has an answer", which is not the same as "the first answer".

### Steps

1. Represent what the client asked for as a type, not a string: one database, all, or first match.
2. Extend the search. `DEFINE` should need no other change.
3. Unit test `!` with a word that only the second database has.

### Check

Add a second database, `dicts/plants.toml`, with a word of your choice and an entry for `Penguin`. Restart the server, then:

```bash
curl 'dict://127.0.0.1:2628/d:penguin:*'
```

prints two definitions, `animals` first. With `!` in place of `*` it prints one.

Run the harness with `--stage search`.

### Hints

<details>
<summary>Hint 1</summary>

[`Iterator::find`](https://doc.rust-lang.org/std/iter/trait.Iterator.html#method.find) over the per-database results stops at the first non-empty one without searching the rest.
</details>

### Pitfalls

- A database that is really called `all`. The special names are `*` and `!`, which your name rule cannot produce.

### Go further

Define a virtual database in the configuration that groups some of your real ones, as in RFC 2229 [section 3.4](https://www.rfc-editor.org/rfc/rfc2229#section-3.4).

## Stage 7: Match words (`match`)

### Goal

`MATCH` lists headwords by `exact`, `prefix` and `substring` (**R14**).

### Concepts

- **`MATCH` and `DEFINE` are a pair.** Each `MATCH` line holds a database and a word, ready to be used in a `DEFINE`.
- **A strategy is a function** from a query key and a headword key to yes or no. Everything else about `MATCH` is shared.

Read [`MATCH`](SPEC.md#match-database-strategy-word).

### Steps

1. Define a `Strategy` enum with a method that does the comparison.
2. Generalize your search so that `DEFINE` is the `exact` case.
3. Remove repeated spellings within a database.
4. Check parameters in the order the spec gives.

### Check

```bash
curl 'dict://127.0.0.1:2628/m:pen:*:prefix'
```

```text
152 2 matches found
animals "penguin"
plants "Penguin"
.
```

(with the greeting and other status lines around it). Run the harness with `--stage match`.

### Hints

<details>
<summary>Hint 1</summary>

`str` has a method for each of the three strategies.
</details>

<details>
<summary>Hint 2</summary>

[`HashSet::insert`](https://doc.rust-lang.org/std/collections/struct.HashSet.html#method.insert) tells you whether the value was new, and iterating the entries in order keeps the file's order.
</details>

### Pitfalls

- Every string starts with the empty string. An empty query key must match nothing.

### Go further

Add `suffix`. What else has to change? (`SHOW STRAT`, its count, and the harness will tell you.)

## Stage 8: Did you mean? (`fuzzy`)

### Goal

`lev` and `.` suggest words one edit away, and `SHOW STRAT` lists all four strategies (**R14**, **R15**).

### Concepts

- **Edit distance** (Levenshtein distance) is the fewest single-character insertions, deletions and replacements that turn one string into another.
- You do not need the general algorithm. "Is it at most 1?" has a much simpler answer: think about what the two strings look like before and after the place where they differ, for each of the three kinds of edit.
- **Cheap rejection first.** If the lengths differ by two or more, you need not compare anything.

### Steps

1. Write `within_one_edit(a, b) -> bool` over characters.
2. Unit test it hard: empty strings, edits at the start and end, two edits, a swap, multi-byte characters.
3. Add `lev`, make `.` mean it, and add `SHOW STRAT`.

### Check

```bash
curl 'dict://127.0.0.1:2628/m:pengin:animals:lev'
```

finds `animals "penguin"`. Run the harness with `--stage fuzzy`.

### Hints

<details>
<summary>Hint 1</summary>

Collect each string into a `Vec<char>`; then you can index and take slices safely with [`get`](https://doc.rust-lang.org/std/primitive.slice.html#method.get).
</details>

<details>
<summary>Hint 2</summary>

Find how long the common beginning is. What must be true of what is left?
</details>

### Pitfalls

- Using `str::len`, which counts bytes.

### Go further

Count a swap of neighbouring letters as one edit (the Damerau variant). Then index your headwords so that a search does not have to look at every one; a [BK-tree](https://en.wikipedia.org/wiki/BK-tree) is one way.

## Stage 9: Options and server information (`mime`)

### Goal

`OPTION MIME` and `SHOW SERVER` work (**R16**, **R17**).

### Concepts

- **Session state.** Until now every command meant the same thing whenever it was sent. An option changes what later replies look like, on that connection only.
- **MIME headers** label content, with a blank line between header and body. An empty header means "plain UTF-8 text", so for you it is one blank line.

### Steps

1. Keep the flag in your per-connection session, not in anything shared.
2. Make your one body-writing function take it into account.
3. Add `--info` with its default, split it into lines like a dictionary text, and answer `SHOW SERVER`.

### Check

```bash
printf 'OPTION MIME\r\nSHOW SERVER\r\nQUIT\r\n' | nc 127.0.0.1 2628
```

After the greeting, note the empty line:

```text
250 ok
114 server information follows

dictr dictionary server
.
250 ok
221 closing connection
```

Run the harness with `--stage mime`.

### Hints

<details>
<summary>Hint 1</summary>

If adding the flag means changing many places, your bodies are not all going through one function yet.
</details>

### Pitfalls

- Adding the blank line to replies that have no body, such as `210` or `552`.

### Go further

Send real headers (`Content-type`, `Content-transfer-encoding`) and give a database an HTML variant.

## Stage 10: Ask a server (`client`)

### Goal

`dictr define penguin` prints the definitions (**R24**, **R25**).

### Concepts

- **Pipelining.** The three commands go in one write; the three replies come back in order. It saves two round trips.
- **Parsing a reply** is driven by the code: after `150`, expect `151`s until `250`; after a `151`, read a body. Parameters are words, so stage 3's splitter reads them.
- **Injection.** A word containing CRLF would become two commands. Check it before you connect.

Read [What the client sends](SPEC.md#what-the-client-sends) and [What the client prints](SPEC.md#what-the-client-prints).

### Steps

1. Add `define` with `WORD`, `-d`, `--host` and `--port`.
2. Validate the word and database, and build the command line. Bad input is exit status 2.
3. Connect, read the greeting, send the three lines with one `write_all`.
4. Read the replies with a line reader. The one from stage 2 has a server's limits built in; make the limit a parameter, or write a second small one.
5. Parse into types, then print. Keep parsing apart from the socket so you can test it with a byte string:

   ```rust,ignore
   pub struct Definition { /* word, database, description, lines */ }
   ```

For now, assume a friendly server.

### Check

```console
$ dictr define penguin
From Animals (animals):
penguin
  A bird that swims instead of flying.
```

Play the server with `nc` to see exactly what you send. In one terminal:

```bash
nc -l 127.0.0.1 2629
```

In another, run `dictr define 'say "hi"' --port 2629`. Type `220 hi` in the `nc` terminal and press Return; `nc` shows:

```text
CLIENT dictr
DEFINE ! "say \"hi\""
QUIT
```

Press Ctrl-C in the `nc` terminal. Run the harness with `--stage client`.

### Hints

<details>
<summary>Hint 1</summary>

A status line splits at the first space into a code and the rest. Only the code is three digits you can rely on.
</details>

<details>
<summary>Hint 2</summary>

For `151`, split the rest into words and take the first three. There is free text after them on many servers, and it may not be valid words.
</details>

### Pitfalls

- Reading a fixed number of lines after `150` instead of following the codes.
- Sending before the greeting arrives. It works with your server and fails the check.

### Go further

Accept several words and pipeline one `DEFINE` for each.

## Stage 11: Un-stuff, sanitize, report (`client-text`)

### Goal

Text prints as it was written, safely, and every refusal is explained (**R26**, **R28**, **R29**).

### Concepts

- **Un-stuffing** is the reverse of stage 4: a line that is only `.` ends the body; any other line starting with `.` loses one period.
- **The server is a stranger.** Its text goes to your terminal. Tutorial 11 explains why control characters must not.
- **Status codes are for programs.** Turn them into your own error type, and turn the error type into an exit status in one place.

### Steps

1. Remove stuffed periods in the body reader.
2. Make every value from the server safe before printing, and the status line before it goes into an error message.
3. Define a `ClientError` with `thiserror`. `552`, `554` and `555` are status 3.
4. Handle `420` and `421` in place of a greeting.
5. Write with [`write_all`](https://doc.rust-lang.org/std/io/trait.Write.html#method.write_all) on [`stdout`](https://doc.rust-lang.org/std/io/fn.stdout.html). `println!` panics if stdout is closed.

### Check

```console
$ dictr define dodo
dictr: error: no match
$ echo $?
3
```

Run the harness with `--stage client-text`.

### Hints

<details>
<summary>Hint 1</summary>

[`str::strip_prefix`](https://doc.rust-lang.org/std/primitive.str.html#method.strip_prefix) removes exactly one.
</details>

<details>
<summary>Hint 2</summary>

[`String::from_utf8_lossy`](https://doc.rust-lang.org/std/string/struct.String.html#method.from_utf8_lossy) replaces each invalid sequence with U+FFFD. The spec wants `?`, so look at [`slice::utf8_chunks`](https://doc.rust-lang.org/std/primitive.slice.html#method.utf8_chunks).
</details>

### Pitfalls

- Removing the period before checking whether the line is the terminator.
- Treating any line that looks like a status code inside a body as a status line.

### Go further

Color the `From` lines when stdout is a terminal ([`IsTerminal`](https://doc.rust-lang.org/std/io/trait.IsTerminal.html)).

## Stage 12: Match and show (`client-more`)

### Goal

`dictr match` and `dictr show` work (**R27**, **R28**).

### Concepts

All your replies now come in three shapes: a status alone, a status with a list of `name "description"` pairs or `db "word"` pairs, and a status with free text. Three readers cover every command.

### Steps

1. Add `match` with `-d` and `-s`, and `show` with its own subcommands.
2. Parse list lines with your word splitter.
3. Format as the [table](SPEC.md#what-the-client-prints) says.

### Check

```console
$ dictr match pengin -d '*'
animals: penguin
plants: Penguin
$ dictr show db
animals: Animals
plants: Plants
```

Your second database's description and words will differ. Run the harness with `--stage client-more`.

### Hints

<details>
<summary>Hint 1</summary>

`clap` supports a [`Subcommand`](https://docs.rs/clap/latest/clap/_derive/index.html#subcommands) nested inside another.
</details>

### Pitfalls

- Assuming the description is quoted. An atom is allowed.

### Go further

`dictr show server` against a public server such as `dict.org`, if your network allows port 2628. Send only what you would be happy for its operator to log.

## Stage 13: Survive a bad server (`client-limits`)

### Goal

The client never hangs, never uses unbounded memory, and says what went wrong (**R30** to **R34**).

### Concepts

You built this in tutorial 11: a connect timeout for each resolved address, one deadline for the whole exchange, and a ceiling on the bytes accepted. What is new is that the reply arrives in pieces you parse as you go, so the limits belong underneath the line reader.

### Steps

1. Add `--timeout` and `--max-size`. Let `clap` reject values out of range, and port 0.
2. Connect with [`connect_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.connect_timeout), trying each address.
3. Write a type that wraps the stream, implements [`Read`](https://doc.rust-lang.org/std/io/trait.Read.html), and fails when the deadline passes or the byte count goes over. Put your line reader on top of it.
4. EOF before the reply is complete is an error, and nothing is printed.

### Check

```console
$ dictr define a --port 9
dictr: error: cannot connect to 127.0.0.1:9: Connection refused (os error 61)
```

The wording and error number are yours and your system's; the address must be there. Run the harness with `--stage client-limits`.

### Hints

<details>
<summary>Hint 1</summary>

[`set_read_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.set_read_timeout) limits one `read`. Set it to the time left before each one; zero is an error, so test for it first.
</details>

<details>
<summary>Hint 2</summary>

Your `Read` wrapper can report its own reasons with [`io::Error::other`](https://doc.rust-lang.org/std/io/struct.Error.html#method.other) or a distinct [`ErrorKind`](https://doc.rust-lang.org/std/io/enum.ErrorKind.html).
</details>

### Pitfalls

- A line with no end. The byte ceiling must stop it even though no line is ever produced.
- Printing definitions as they arrive, then failing halfway.

### Go further

Test the reader with your own `Read` type that returns one byte per call.

## Stage 14: Many clients, within limits (`concurrency`)

### Goal

A quiet client delays nobody, idle ones are dropped, and no number of clients exhausts your server (**R18** to **R21**).

### Concepts

- As in tutorial 03: a thread per connection, a count of open connections, and a guard whose [`Drop`](https://doc.rust-lang.org/std/ops/trait.Drop.html) gives the place back on every path.
- **Sessions are long.** A dictionary client may hold its connection open between words, so the limit and the timeout matter more than they did.
- **Refuse in the protocol.** A client over the limit is told `420`, so it knows to try later.
- **A deadline per command**, not per read: bytes that drip in must not keep a place for ever.

### Steps

1. Spawn with [`thread::Builder`](https://doc.rust-lang.org/std/thread/struct.Builder.html), which returns an error instead of panicking.
2. Count open sessions with an [`AtomicUsize`](https://doc.rust-lang.org/std/sync/atomic/struct.AtomicUsize.html). Add `--max-connections`.
3. Add `--timeout` to `serve`. When your line reader starts waiting, set a deadline; before each read, set the socket's timeout to what is left. Set a write timeout too.
4. Sending `420` must not block the accept loop.

### Check

With `dictr serve --dicts dicts --max-connections 1`, hold one `nc 127.0.0.1 2628` open and start another:

```console
$ nc 127.0.0.1 2628
420 server temporarily unavailable
```

Run the harness with `--stage concurrency`.

### Hints

<details>
<summary>Hint 1</summary>

Create the guard in the accept loop and **move** it into the thread.
</details>

<details>
<summary>Hint 2</summary>

Your server's line reader can sit on the same kind of deadline-keeping `Read` wrapper as the client's, if the deadline can be moved.
</details>

### Pitfalls

- Starting the next command's deadline while bytes from a pipeline are already waiting: those need no read at all.

### Go further

Write an integration test in `tests/` that binds port 0, holds one connection open and queries on another.

## Stage 15: Configuration file and environment (`config`)

### Goal

Every setting comes from a flag, the environment, the file or a default, in that order (**R35**).

### Concepts

The pattern from tutorial 03: clap arguments are `Option<T>` with `env` attached and **no** clap default; a `serde` struct mirrors the file with [`deny_unknown_fields`](https://serde.rs/container-attrs.html#deny_unknown_fields) on every level; one pure function merges them.

### Steps

1. Attach the environment variables.
2. Define the file structure in `config.rs`.
3. Write the merge, and unit test it.
4. Apply the same ranges to file values as to flags, and name the key in the message.
5. All configuration problems are exit status 2.

### Check

```bash
printf '[server]\ndicts = "dicts"\n' > dictr.toml
```

```console
$ dictr check --config dictr.toml
databases: 2
entries: 4
```

Your counts depend on your dictionaries. Run the harness with `--stage config`.

### Hints

<details>
<summary>Hint 1</summary>

[`Option::or`](https://doc.rust-lang.org/std/option/enum.Option.html#method.or) then [`unwrap_or`](https://doc.rust-lang.org/std/option/enum.Option.html#method.unwrap_or) reads like the precedence rule.
</details>

<details>
<summary>Hint 2</summary>

`clap` can flatten one set of arguments into several subcommands with [`#[command(flatten)]`](https://docs.rs/clap/latest/clap/_derive/index.html#flattening), so the client flags are written once.
</details>

### Pitfalls

- Printing only the outer error. With `anyhow`, `{:#}` shows the causes.

### Go further

Let `[client]` set a default database and strategy.

## Stage 16: Stop cleanly on Ctrl-C (`shutdown`)

### Goal

Ctrl-C tells every session `421` and exits with status 0 (**R23**).

### Concepts

- The accept loop has to notice a shared [`AtomicBool`](https://doc.rust-lang.org/std/sync/atomic/struct.AtomicBool.html) while it would otherwise be blocked. You solved that in tutorials 01 and 03.
- **Sessions are waiting too.** Each sits in a `read` that may last a minute. It has to wake now and then to look at the flag, or something has to wake it.
- A protocol with status codes lets you say *why* you are leaving.

### Steps

1. Install the handler in `main`, for `serve` only, and pass the flag to the library.
2. In the session's wait for a line, read in short slices until the command's deadline, checking the flag between them.
3. When the flag is set, finish the command in progress, send `421`, and drain.
4. End the accept loop, close the listener, and wait for the sessions.

### Check

Start the server, connect with `nc`, press Ctrl-C in the server's terminal. `nc` shows:

```text
421 server shutting down
```

and the server's `echo $?` prints `0`. Run the whole suite by leaving out `--stage`.

### Hints

<details>
<summary>Hint 1</summary>

A read that times out reports [`ErrorKind`](https://doc.rust-lang.org/std/io/enum.ErrorKind.html) `WouldBlock` on Unix and `TimedOut` on Windows. It is not the command's deadline until the deadline has passed.
</details>

<details>
<summary>Hint 2</summary>

With a non-blocking listener, the accepted stream inherits non-blocking mode on some systems. Set it back explicitly.
</details>

<details>
<summary>Hint 3</summary>

A client that pipelines for ever never lets you reach the read. Where else should you check the flag?
</details>

### Pitfalls

- [`std::process::exit`](https://doc.rust-lang.org/std/process/fn.exit.html) in the handler cuts off replies in flight.
- Losing a partly received line when a slice times out.

### Go further

Make a second Ctrl-C exit at once.

## Finishing

Go through the [acceptance criteria](SPEC.md#acceptance-criteria):

```bash
cargo fmt --check
```

```bash
cargo clippy --all-targets -- -D warnings
```

```bash
cargo test
```

Then search your code for `unwrap`, `expect`, `[` indexing and `panic!`. For each, ask what input could reach it.

Finally, let a program you did not write talk to yours:

```bash
curl dict://127.0.0.1:2628/d:penguin
```
