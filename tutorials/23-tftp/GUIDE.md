# 23. TFTP client and server: guide

Eleven stages. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R9** refer to it.

The first six stages build the server, because `curl` can test it before you have a client of your own.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new tote
```

```bash
cd tote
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
| [`thiserror`](https://docs.rs/thiserror), [`anyhow`](https://docs.rs/anyhow) | Error types in the library, context in the binary |
| [`log`](https://docs.rs/log), [`env_logger`](https://docs.rs/env_logger) | Diagnostics on stderr |
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | The configuration file (stage 10) |
| [`ctrlc`](https://docs.rs/ctrlc) | Running your code on Ctrl-C (stage 11) |

Do not add a TFTP crate: the protocol is the lesson.

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs       parse arguments, set up logging, call the library, choose the exit code
  lib.rs        declares the modules
  packet.rs     the five packets; no I/O
  link.rs       one transfer's socket: timers, retransmission, strangers
  transfer.rs   sending a file and receiving one, for both client and server
  server.rs     requests, access rules, threads
  client.rs     get and put
  netascii.rs   the text translation
  config.rs     the configuration file and precedence
```

The most useful decision you can make early: **the client and the server move files with the same code**. After the request, one side sends DATA and the other sends ACK, and it does not matter which of them is called the server.

The `log` lines carry your **crate** name. Keep the package name `tote`, so that they read as in the spec.

To run the harness, stay in the Draugr repository and point it at your binary:

```bash
cargo run -p draugr-harness -- 23 --bin /path/to/tote/target/debug/tote --stage read
```

`--stage` runs every stage up to and including the one named, so earlier work stays checked. Run `cargo build` in your project first.

Run these in your project as you go, not only at the end:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

## Stage 1: Answer a read request (`read`)

### Goal

`tote serve` answers a read request for a small file (**R1**, **R2**, **R3**, **R5**).

### Concepts

- **Five packets.** Read [Message format](SPEC.md#message-format). An enum with data is a good fit: one variant per opcode, each holding only the fields that packet has.
- **Zero-terminated strings.** A filename has no length in front of it. It runs up to the next zero byte, and there may not be one.
- **Borrowing from a buffer.** A parsed packet can point into the bytes you received instead of copying them. Here is the idea on an unrelated record, a name, a colon and the rest:

  ```rust
  struct Entry<'a> {
      name: &'a str,
      rest: &'a str,
  }

  fn entry(line: &str) -> Option<Entry<'_>> {
      let (name, rest) = line.split_once(':')?;
      Some(Entry { name, rest })
  }

  fn main() {
      let parsed = entry("colour:teal").map(|e| (e.name, e.rest));
      assert_eq!(parsed, Some(("colour", "teal")));
  }
  ```

- **A second socket.** The reply does not come from port 6969. Read [Transfer identifiers](SPEC.md#transfer-identifiers). Binding port 0 gets you a fresh one.

### Steps

1. Define the command line with `clap`'s derive API: `--help`, `--version`, and `serve` with `--host`, `--port` and `--root`.
2. Turn on `env_logger` in `main`, at `info` when `RUST_LOG` is unset.
3. In `packet.rs`, define the packet type. These signatures are a starting point:

   ```rust,ignore
   pub enum Packet<'a> {
       // one variant for each opcode
   }

   impl<'a> Packet<'a> {
       pub fn parse(datagram: &'a [u8]) -> Result<Self, Malformed> {
           todo!()
       }

       pub fn encode(&self) -> Vec<u8> {
           todo!()
       }
   }
   ```

4. Unit test it against the hex dumps in the spec, and against the [malformed requests](SPEC.md#error-and-edge-case-examples). Do this before touching a socket.
5. Check that the root is a directory, bind, and log the address you actually got.
6. Receive a request. For an RRQ, open a new socket, read the file and send it as block 1. For now you may assume it fits in one block, and ignore what you cannot serve. Wait for the ACK, then go back for the next request.

### Check

```bash
mkdir files && printf 'Hello, TFTP!\n' > files/hello.txt
```

```bash
cargo run -- serve --root files
```

In a second terminal:

```console
$ curl -s tftp://127.0.0.1:6969/hello.txt
Hello, TFTP!
```

`curl` sends [options](SPEC.md#example-sessions) with its request. Your server ignores them, and `curl` carries on without. Then run the harness with `--stage read`.

### Hints

<details>
<summary>Hint 1</summary>

[`u16::from_be_bytes`](https://doc.rust-lang.org/std/primitive.u16.html#method.from_be_bytes) reads the opcode. [`first_chunk`](https://doc.rust-lang.org/std/primitive.slice.html#method.first_chunk) hands you two bytes and tells you whether they exist.
</details>

<details>
<summary>Hint 2</summary>

To take a zero-terminated string off the front of a slice, find the zero with [`position`](https://doc.rust-lang.org/std/iter/trait.Iterator.html#method.position), and return both the string and what follows it. You will need it twice.
</details>

<details>
<summary>Hint 3</summary>

A filename is bytes, not necessarily UTF-8. [`str::from_utf8`](https://doc.rust-lang.org/std/str/fn.from_utf8.html) tells you.
</details>

### Pitfalls

- Replying with `send_to` on the listening socket. Some clients will even accept it, until two transfers run at once.
- Comparing the mode with `==`. See [`eq_ignore_ascii_case`](https://doc.rust-lang.org/std/primitive.str.html#method.eq_ignore_ascii_case).

### Go further

Watch a real exchange with `sudo tcpdump -X -i lo0 udp` (`-i lo` on Linux) and match every byte to the spec.

## Stage 2: Send files of any size (`blocks`)

### Goal

Files are sent in blocks, one at a time (**R4**).

### Concepts

- **Lock step.** Send a block, wait for its ACK, send the next. Read the sender's rows of [States](SPEC.md#states).
- **The end is a short block.** Think about a file of exactly 1024 bytes before you write the loop, not after.
- **A `read` may return less than you asked for.** A single call to [`read`](https://doc.rust-lang.org/std/io/trait.Read.html#tymethod.read) that returns 100 bytes does not mean the file has ended. In TFTP a short block *does* mean that, so you must fill each block completely.

### Steps

1. Write a function that fills a 512-byte block from any reader, stopping only when the block is full or the reader is at its end.
2. Write the sender loop over any `impl Read`. It does not need to know it is reading a file: in stage 9 it will not be.
3. Count the blocks in a `u16` that wraps (**R27**). See [`wrapping_add`](https://doc.rust-lang.org/std/primitive.u16.html#method.wrapping_add).
4. Unit test the block filler with a reader that hands out a few bytes at a time.

### Check

```bash
head -c 1024 /dev/urandom > files/two.bin
```

```bash
curl -s -o copy.bin tftp://127.0.0.1:6969/two.bin && cmp files/two.bin copy.bin && echo same
```

It prints `same`. Run the harness with `--stage blocks`.

### Hints

<details>
<summary>Hint 1</summary>

[`Read::take`](https://doc.rust-lang.org/std/io/trait.Read.html#method.take) with [`read_to_end`](https://doc.rust-lang.org/std/io/trait.Read.html#method.read_to_end) reads at most so many bytes, and keeps trying until it has them or the input ends. Pass `by_ref()` if you want to use the reader again.
</details>

<details>
<summary>Hint 2</summary>

The loop's condition for stopping is about the block you have **just had acknowledged**, not about what the file has left.
</details>

### Pitfalls

- Reading the whole file into memory. It works, until someone asks for a disk image.
- Sending the next block when *any* datagram arrives.

### Go further

Work out the throughput lock step allows with 512-byte blocks and a round trip of 100 ms. That number is why [RFC 2348](https://www.rfc-editor.org/rfc/rfc2348) and [RFC 7440](https://www.rfc-editor.org/rfc/rfc7440) exist.

## Stage 3: Say no (`refuse`)

### Goal

Requests you cannot or must not serve get the right ERROR packet (**R6**, **R7**).

### Concepts

- **The filename comes from a stranger.** Read [Access rules](SPEC.md#access-rules). Joining it to the root with [`Path::join`](https://doc.rust-lang.org/std/path/struct.Path.html#method.join) alone is not enough: what does `join` do with an absolute path?
- **Two checks, two purposes.** One looks at the *text* of the name ([`Path::components`](https://doc.rust-lang.org/std/path/struct.Path.html#method.components)). The other asks the file system where it really leads ([`canonicalize`](https://doc.rust-lang.org/std/fs/fn.canonicalize.html), [`starts_with`](https://doc.rust-lang.org/std/path/struct.Path.html#method.starts_with)). A symbolic link passes the first.
- **Errors as data.** A refusal has a code and a message. A small enum for your refusals, with one place that turns each into a packet, keeps the two from drifting apart.

### Steps

1. Write the name check as a function from root and name to a path or a refusal. Unit test every rule.
2. Map [`io::ErrorKind`](https://doc.rust-lang.org/std/io/enum.ErrorKind.html) `NotFound` and `PermissionDenied` to their codes.
3. Refuse `mail` and unknown modes.
4. On the listening socket, answer malformed packets and non-requests with error 4. Answer nothing to ERROR packets and one-byte datagrams.
5. Make sure no failure leaves the request loop.

### Check

```console
$ curl -s tftp://127.0.0.1:6969/nope.txt; echo $?
68
```

68 is `curl`'s code for "TFTP: File Not Found". Run the harness with `--stage refuse`.

### Hints

<details>
<summary>Hint 1</summary>

Canonicalize the root **once**, when the server starts, and compare against that. On macOS the temporary directory is itself behind a symbolic link, so comparing a canonical path with a raw one always fails.
</details>

<details>
<summary>Hint 2</summary>

A receive buffer of exactly 512 bytes cannot tell a request of 512 bytes from a longer one that was cut off.
</details>

<details>
<summary>Hint 3</summary>

Opening a directory succeeds on Unix. Ask the [metadata](https://doc.rust-lang.org/std/fs/fn.metadata.html) whether it is a file.
</details>

### Pitfalls

- Rejecting any name that *contains* `..`. `notes..txt` is a fine filename.
- Answering an ERROR with an ERROR. Two programs doing that never stop.

### Go further

There is a gap between checking a path and opening it, during which a link could change. Who would be able to exploit it here?

## Stage 4: Survive lost packets (`retransmit`)

### Goal

Lost packets are sent again, repeated ones are harmless (**R8**, **R9**, **R14**).

### Concepts

- **Only the timer retransmits.** Read [the Sorcerer's Apprentice](SPEC.md#the-sorcerers-apprentice) until you can explain it to someone.
- **A deadline, not a read timeout.** [`set_read_timeout`](https://doc.rust-lang.org/std/net/struct.UdpSocket.html#method.set_read_timeout) starts again with every datagram, so a peer that repeats itself would keep you waiting for ever. Fix an [`Instant`](https://doc.rust-lang.org/std/time/struct.Instant.html) when you send, and give each receive only the time left.
- **Exponential backoff.** Each wait is twice the last, up to a limit, and progress puts it back to the start.

### Steps

1. Add `--timeout-ms` and `--retries`.
2. Move "send a packet and wait for the answer" into one place, owned by the transfer's socket. It retransmits on a timeout and gives up after the last retry. The *caller* decides whether a packet is the answer. A shape to consider:

   ```rust,ignore
   pub enum Verdict<T> {
       /// This is what we were waiting for.
       Done(T),
       /// Not interesting; keep waiting without restarting the timer.
       Ignore,
   }

   impl Link {
       pub fn exchange<T>(
           &mut self,
           packet: &[u8],
           judge: impl FnMut(Packet<'_>) -> Result<Verdict<T>, TransferError>,
       ) -> Result<T, TransferError> {
           todo!()
       }
   }
   ```

3. In the sender, judge each packet by the [state table](SPEC.md#states).
4. Write the backoff schedule as a plain function of the first wait and the attempt number, and unit test it.

### Check

A lost packet is hard to arrange on your own machine. A client that never acknowledges is easy. Send a bare request with `socat` and nothing more:

```bash
printf '\000\001hello.txt\000octet\000' | socat -t 3 - UDP4-DATAGRAM:127.0.0.1:6969 | xxd
```

Run the server with `RUST_LOG=debug` and log each retransmission. `UDP4-DATAGRAM` accepts replies from any port, which `nc -u` would silently drop. You should see block 1 arrive several times, and in the server's log the gaps between retransmissions double. Then run the harness with `--stage retransmit`.

### Hints

<details>
<summary>Hint 1</summary>

[`Instant::checked_duration_since`](https://doc.rust-lang.org/std/time/struct.Instant.html#method.checked_duration_since) gives `None` once the deadline has passed. A read timeout of zero is an error, so treat "nothing left" as a timeout.
</details>

<details>
<summary>Hint 2</summary>

A timed-out receive has kind `WouldBlock` on Unix and `TimedOut` on Windows.
</details>

<details>
<summary>Hint 3</summary>

Two loops: the outer one counts transmissions, the inner one receives until that transmission's deadline. `Ignore` continues the inner one.
</details>

### Pitfalls

- Restarting the timer for every datagram you ignore.
- Treating any ACK as progress. Compare the block number.
- `2u32.pow(attempt)` multiplied into a duration without a limit.

### Go further

RFC 1123 points to TCP's way of estimating the round-trip time. Read [RFC 6298](https://www.rfc-editor.org/rfc/rfc6298) and decide what you would measure here, and why a retransmitted packet's answer must not be measured.

## Stage 5: Many transfers, and strangers (`transfers`)

### Goal

Transfers run side by side, and nobody else can disturb them (**R10**, **R11**, **R12**, **R13**).

### Concepts

- **One thread per transfer.** The request loop only receives, checks and starts threads.
- **Who sent this?** [`recv_from`](https://doc.rust-lang.org/std/net/struct.UdpSocket.html#method.recv_from) gives the address. A [connected](https://doc.rust-lang.org/std/net/struct.UdpSocket.html#method.connect) UDP socket hides strangers from you, which is convenient and wrong here: the spec requires an answer to them.
- **Shared bookkeeping.** The request loop must know which clients have a transfer running, and a thread must take its entry out however it ends, by success, error or panic. A guard type with a [`Drop`](https://doc.rust-lang.org/std/ops/trait.Drop.html) implementation does that.

### Steps

1. Add `--max-transfers`.
2. Keep a set of active client addresses behind a `Mutex` in an `Arc`. Its size is your count.
3. Spawn a thread for each accepted request. Do the file checks inside it, so a slow disk never stalls the request loop.
4. In your wait, compare each sender with the peer. Answer anyone else with error 5 and carry on, without restarting the timer.

### Check

Start a download that never acknowledges, and while it is still being retransmitted, run a normal one:

```bash
printf '\000\001hello.txt\000octet\000' | socat -t 10 - UDP4-DATAGRAM:127.0.0.1:6969 > /dev/null
```

```bash
curl -s tftp://127.0.0.1:6969/hello.txt
```

The second answers at once. Run the harness with `--stage transfers`.

### Hints

<details>
<summary>Hint 1</summary>

[`HashSet::insert`](https://doc.rust-lang.org/std/collections/struct.HashSet.html#method.insert) tells you whether the address was already there, which is **R12**.
</details>

<details>
<summary>Hint 2</summary>

Claim the slot in the request loop, before spawning. Claiming it inside the thread lets a duplicate request slip in between.
</details>

### Pitfalls

- Holding the lock while doing anything slow.
- Comparing only the port, or only the address. A peer is both.

### Go further

Threads cost little, but `--max-transfers` still bounds them. What would an attacker with forged source addresses do with no bound?

## Stage 6: Accept uploads (`write`)

### Goal

`tote serve --writable` stores files (**R15** to **R19**).

### Concepts

- **The receiver's side.** Read its rows of [States](SPEC.md#states). ACK 0 answers the WRQ, so the same "send and wait" serves here too.
- **All or nothing.** Write to a temporary file in the same directory and [`rename`](https://doc.rust-lang.org/std/fs/fn.rename.html) it when complete. A rename within one directory is atomic on Unix. Remove the temporary file on **every** other way out, including ones you have not thought of: `Drop` again.
- **Dallying.** Your final ACK may be lost, and only you can answer the repeat.
- **The order of the last steps** matters: what must be true by the time the client hears the final ACK?

### Steps

1. Add `--writable`, `--overwrite` and `--max-size`.
2. Write a type for the unfinished file: it creates the temporary file, implements `Write`, has a method that puts it in place, and deletes it when dropped without that.
3. Write the receiver over any `impl Write`, and a way to finish: put the file in place, then send the last ACK and dally.
4. Extend the access rules for writing: the directory must be checked, since the file may not exist yet.

### Check

```bash
cargo run -- serve --root files --writable
```

```bash
head -c 3000000 /dev/urandom > big.bin
```

```bash
curl -s -T big.bin tftp://127.0.0.1:6969/big.bin && cmp big.bin files/big.bin && echo same
```

It prints `same`. Upload it again and `curl` exits with status 73, "File already exists". Run the harness with `--stage write`.

### Hints

<details>
<summary>Hint 1</summary>

[`OpenOptions::create_new`](https://doc.rust-lang.org/std/fs/struct.OpenOptions.html#method.create_new) fails if the name exists, so two uploads can never share a temporary file. Put your process id and a counter in the name.
</details>

<details>
<summary>Hint 2</summary>

`rename` replaces an existing file without asking. When overwriting is off, two uploads of one new name could both pass the check at the start. [`hard_link`](https://doc.rust-lang.org/std/fs/fn.hard_link.html) refuses to replace.
</details>

<details>
<summary>Hint 3</summary>

Dallying is one more wait with the same rules as any other: answer the last block, ignore the rest, and end on a timeout. Here the timeout is success.
</details>

### Pitfalls

- A receive buffer of 516 bytes. A longer datagram is silently cut to fit, and you accept what you should refuse.
- Writing a repeated block again. The file grows and nothing complains.
- Counting `--max-size` after writing rather than before.

### Go further

A successful rename is not yet safe against a power cut. Look up [`File::sync_all`](https://doc.rust-lang.org/std/fs/struct.File.html#method.sync_all).

## Stage 7: Fetch a file (`get`)

### Goal

`tote get` downloads (**R20**, **R21**, **R22**, **R23**).

### Concepts

- **You already have a receiver.** A client's `get` is the server's upload handling with a different first packet: the RRQ plays the part of ACK 0.
- **Learning the peer.** You send to port 6969 and hear from another port. Until then, your link knows only the address. An `Option` says so honestly.
- **Data to stdout.** With `-`, one stray `println!` corrupts the file.

### Steps

1. Add `get` with its arguments. Check the length of the request before anything else.
2. Resolve the host with [`ToSocketAddrs`](https://doc.rust-lang.org/std/net/trait.ToSocketAddrs.html), and bind a socket of the same address family.
3. Teach your link to fix its peer from the first datagram from the server's address.
4. Open the destination (your unfinished-file type, or standard output) before sending anything.
5. Define your errors with `thiserror`. An ERROR from the server is its own variant, holding the code and the message. Clean the message before printing it.

### Check

With the server running:

```console
$ cargo run -q -- get hello.txt copy.txt
received 13 bytes
$ cargo run -q -- get hello.txt -
Hello, TFTP!
$ cargo run -q -- get nope.txt
error: server error 1: File not found
```

Your wording may differ, as long as it contains `server error 1: File not found`. Run the harness with `--stage get`.

### Hints

<details>
<summary>Hint 1</summary>

[`Path::file_name`](https://doc.rust-lang.org/std/path/struct.Path.html#method.file_name) gives the last component, and `None` for names that have none.
</details>

<details>
<summary>Hint 2</summary>

[`Box<dyn Write>`](https://doc.rust-lang.org/std/boxed/struct.Box.html), or an enum of your own with two variants, lets one receiver write to a file or to standard output. Only one of them needs putting in place at the end.
</details>

<details>
<summary>Hint 3</summary>

[`char::is_control`](https://doc.rust-lang.org/std/primitive.char.html#method.is_control) finds what should not reach a terminal.
</details>

### Pitfalls

- Sending the ACKs to port 6969.
- Creating the local file only after the first DATA arrives, and destroying a good old copy when the transfer then fails.

### Go further

If your system has a TFTP server, try your client against it. On macOS, `man tftpd` explains how to start it.

## Stage 8: Send a file (`put`)

### Goal

`tote put` uploads (**R24**).

### Concepts

You already have a sender. A `put` is the server's download handling after one more step: send the WRQ and wait for ACK 0.

### Steps

1. Add `put`, with `-` for standard input.
2. Open the local file before anything goes on the network.
3. Count the bytes you read from the local file, for the `sent` line.

### Check

```console
$ echo 'from me' | cargo run -q -- put - mine.txt
sent 8 bytes
$ cargo run -q -- get mine.txt -
from me
```

Run the harness with `--stage put`.

### Hints

<details>
<summary>Hint 1</summary>

A small wrapper that implements `Read`, passes each call on and adds up what came back counts the bytes wherever the data goes next.
</details>

### Pitfalls

- Starting to send DATA after *any* first reply. Only ACK 0 says yes.
- Treating a `put` of `-` without a remote name as anything but a usage error.

### Go further

Print a progress line to stderr, only when stderr is a terminal ([`IsTerminal`](https://doc.rust-lang.org/std/io/trait.IsTerminal.html)).

## Stage 9: Translate text (`netascii`)

### Goal

`netascii` transfers translate line ends, in both directions and on both sides (**R25**, **R26**).

### Concepts

- Read [Transfer modes](SPEC.md#transfer-modes). The table is small; the difficulty is the **boundaries**.
- **Encoding grows.** One byte can become two, and the second may belong to the next block.
- **Decoding needs memory.** A CR at the end of a block means nothing until you have seen the next byte.
- **Adapters.** Your sender takes any `Read` and your receiver any `Write`. A translator that wraps one and *is* one fits in without either noticing. Here is a `Write` wrapper for an unrelated job, turning everything into capitals:

  ```rust
  use std::io::{self, Write};

  struct Shout<W>(W);

  impl<W: Write> Write for Shout<W> {
      fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
          self.0.write_all(&buf.to_ascii_uppercase())?;
          Ok(buf.len())
      }

      fn flush(&mut self) -> io::Result<()> {
          self.0.flush()
      }
  }

  fn main() -> io::Result<()> {
      let mut loud = Shout(Vec::new());
      write!(loud, "quiet")?;
      assert_eq!(loud.0, b"QUIET");
      Ok(())
  }
  ```

  It keeps no state between calls. Yours must.

### Steps

1. Add `--mode` to the client.
2. Write an encoding reader and a decoding writer in `netascii.rs`. The writer needs a way to say "that was the end".
3. Unit test both by feeding them **one byte at a time**, which puts a boundary everywhere.
4. Use them in all four places: server sending and receiving, client sending and receiving.

### Check

```bash
printf 'one\ntwo\n' > files/lines.txt
```

```console
$ curl -s 'tftp://127.0.0.1:6969/lines.txt;mode=netascii' | xxd
00000000: 6f6e 650d 0a74 776f 0d0a                 one..two..
```

`curl` writes the bytes as they arrive. Your own client translates them back:

```console
$ cargo run -q -- get --mode netascii lines.txt - | xxd
00000000: 6f6e 650a 7477 6f0a                      one.two.
```

Run the harness with `--stage netascii`.

### Hints

<details>
<summary>Hint 1</summary>

The encoder's state is at most one byte that has been promised and not yet handed out. The decoder's is one bit: was the last byte a CR?
</details>

<details>
<summary>Hint 2</summary>

A `BufReader` around the source makes reading it byte by byte cheap. See [`Read::bytes`](https://doc.rust-lang.org/std/io/trait.Read.html#method.bytes).
</details>

<details>
<summary>Hint 3</summary>

The `bytes` count in `received N bytes` and the `--max-size` limit are about the local file. Where must the counter sit, relative to the translator?
</details>

### Pitfalls

- Translating each block on its own.
- Forgetting a CR that was held back when the last block ends.

### Go further

What happens to a binary file sent as `netascii` and fetched as `netascii`? Is it always unchanged with these rules?

## Stage 10: Configuration file (`config`)

### Goal

Settings can come from a flag, the environment or a TOML file, in that order (**R28**).

### Concepts

The same rules as in earlier tutorials: merge first, then validate what you merged.

### Steps

1. Attach environment variable names to your `clap` arguments, and make them `Option<T>` without clap defaults, so that the file can win.
2. Define the file structure with `serde` and reject unknown keys in every table.
3. Write the merge as a pure function and test it.
4. Check values from the file against the same ranges as the flags, and name the key in the message.
5. Make every configuration error exit with status 2.

### Check

```toml
[server]
root = "files"
writable = true
timeout_ms = 1000
```

Save it as `tote.toml`; `cargo run -- serve --config tote.toml` accepts uploads. Run the harness with `--stage config`.

### Hints

<details>
<summary>Hint 1</summary>

[`Option::or`](https://doc.rust-lang.org/std/option/enum.Option.html#method.or) then [`unwrap_or`](https://doc.rust-lang.org/std/option/enum.Option.html#method.unwrap_or) is the whole precedence chain.
</details>

<details>
<summary>Hint 2</summary>

Keep `toml`'s error as the source of yours, and print the whole chain (`{:#}` with `anyhow`): it names the unknown key and the line.
</details>

### Pitfalls

- A file value of 10 for `timeout_ms` that slips through because only the flag was range checked.

### Go further

Let the file list several roots by name, so that `get boot/x` and `get logs/x` come from different places. Which rules in [Access rules](SPEC.md#access-rules) must hold for each?

## Stage 11: Stop cleanly on Ctrl-C (`shutdown`)

### Goal

Ctrl-C stops either side politely: the peer is told and nothing half-written stays behind (**R29**, **R30**).

### Concepts

- **Blocked threads cannot look at a flag.** A shared [`AtomicBool`](https://doc.rust-lang.org/std/sync/atomic/type.AtomicBool.html) works if every wait wakes up often enough to check it. Your one waiting place makes that a small change: no single receive needs to wait longer than a tenth of a second.
- **`std::process::exit` skips `Drop`.** Return errors up the stack instead, and your unfinished files clean themselves up.
- **A server must wait for its threads** before it returns, or they are cut off mid-goodbye. [`std::thread::scope`](https://doc.rust-lang.org/std/thread/fn.scope.html) or a list of [`JoinHandle`](https://doc.rust-lang.org/std/thread/struct.JoinHandle.html)s does it.

### Steps

1. Install the `ctrlc` handler in `main` and hand the library the flag.
2. Check it in the request loop and in the link's wait. A stopped wait is a new error variant.
3. On that error, send error 0 with the [right message](SPEC.md#error) before giving up.
4. In the server, join the transfer threads before returning.

### Check

```console
$ cargo run -q -- serve
[2026-12-26T09:00:00Z INFO  tote] listening on 127.0.0.1:6969
^C
$ echo $?
0
```

Start a large `get` with a server you stop halfway: the client reports `server error 0: Server shutting down` and leaves no file. Run the whole suite by leaving out `--stage`.

### Hints

<details>
<summary>Hint 1</summary>

The deadline stays where it is. Each receive gets the smaller of "time left" and your short slice, and a slice that times out is not yet a timeout.
</details>

<details>
<summary>Hint 2</summary>

A thread that has finished can be dropped from your list with [`JoinHandle::is_finished`](https://doc.rust-lang.org/std/thread/struct.JoinHandle.html#method.is_finished), so it does not grow for ever.
</details>

### Pitfalls

- A request loop that only notices the flag when a request arrives.
- Installing the handler and then never checking the flag in the client: Ctrl-C now does nothing at all.

### Go further

Write integration tests in `tests/` that bind port 0, run the server on a background thread and transfer files with your own client. Then put a small relay between them that drops every fifth datagram, and check that the file still arrives.
