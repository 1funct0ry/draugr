# 07. File transfer: guide

Eleven stages. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R14** refer to it.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new ferry
```

```bash
cd ferry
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

There is no checksum crate: you will write that yourself.

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs     parse arguments, set up logging, call the library, choose the exit code
  lib.rs      declares the modules
  crc.rs      CRC-32; no I/O
  frame.rs    reading and writing frames on any Read or Write
  name.rs     which file names are allowed
  client.rs   list, get, put
  server.rs   listening and serving
  config.rs   the configuration file and precedence
```

The `log` calls appear under your **crate** name. Keep the package name `ferry`, so that the logs read as in the spec.

To run the harness, stay in the Draugr repository and point it at your binary:

```bash
cargo run -p draugr-harness -- 7 --bin /path/to/ferry/target/debug/ferry --stage checksum
```

`--stage` runs every stage up to and including the one named, so earlier work stays checked. Run `cargo build` in your project first.

Run these in your project as you go, not only at the end:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

## Stage 1: Checksum a file (`checksum`)

### Goal

`ferry sum <FILE>` prints the file's CRC-32, size and name (**R1**, **R2**, **R3**). No networking yet.

### Concepts

- **Why a checksum.** TCP already checks its packets, but the check is weak, and it says nothing about your disk, your code or a transfer cut short. A checksum over the whole file, compared at the far end, catches damage from any of these.
- **What a CRC is.** Read [CRC-32](SPEC.md#crc-32). Work a few steps on paper first: take one byte, and for each of its eight bits decide whether the polynomial is subtracted (XORed) from the remainder. That decision, repeated, is the whole algorithm.
- **Reflected bit order.** Bits are taken from the low end, so the remainder shifts right.
- **Incremental computation.** You never need the whole file at once, only the 32-bit remainder so far. That points to a type that holds it.

### Steps

1. Define the command line with `clap`'s derive API: a top-level struct with `--version` and `--help`, and a subcommand enum with `sum`.
2. In `crc.rs`, design a type that you feed with slices and ask for the result at the end:

   ```rust,ignore
   pub struct Crc32 { /* the remainder so far */ }

   impl Crc32 {
       pub fn new() -> Self { todo!() }
       pub fn update(&mut self, data: &[u8]) { todo!() }
       pub fn finish(&self) -> u32 { todo!() }
   }
   ```

3. Unit test it against the [table of values](SPEC.md#crc-32), then check that feeding `123456789` in two pieces, at every possible split, gives the same result.
4. Read the file through a fixed-size buffer and count the bytes as you go. 65536 is a good size; you will meet it again.
5. Check that the path is a regular file, with [`metadata`](https://doc.rust-lang.org/std/fs/struct.File.html#method.metadata), before reading it.
6. Print with [`writeln!`](https://doc.rust-lang.org/std/macro.writeln.html) to stdout and return an [`ExitCode`](https://doc.rust-lang.org/std/process/struct.ExitCode.html).

### Check

```bash
printf 'hello\n' > hello.txt
```

```console
$ ferry sum hello.txt
363a3020 6 hello.txt
```

`gzip` uses the same CRC and stores it, little-endian, in the last eight bytes of its output, so you have a second opinion:

```console
$ gzip -c hello.txt | tail -c 8 | xxd
00000000: 2030 3a36 0600 0000                       0:6....
```

Then run the harness with `--stage checksum`.

### Hints

<details>
<summary>Hint 1</summary>

Do the long division by hand for a tiny case first, say a 4-bit remainder and polynomial. What tells you, at each step, whether the divisor is subtracted? Then ask where a reflected CRC keeps the bit that answers that question, and at which end of the remainder a new byte must therefore enter.
</details>

<details>
<summary>Hint 2</summary>

Where do the initial value and the final XOR belong: in `new` and `finish`, or in `update`? Only one choice survives being called twice.
</details>

<details>
<summary>Hint 3</summary>

[`{:08x}`](https://doc.rust-lang.org/std/fmt/index.html#width) pads with zeros to eight hexadecimal digits.
</details>

### Pitfalls

- Using `0x04C11DB7` with a right shift. The reflected form needs the reflected polynomial.
- Hashing the whole buffer instead of the part `read` filled.

### Go further

The bit-at-a-time version does eight steps per byte. Precompute the effect of each of the 256 byte values in a [`const fn`](https://doc.rust-lang.org/reference/const_eval.html) table and measure the difference with `cargo build --release`.

## Stage 2: Speak in frames (`list`)

### Goal

`ferry list` sends the preamble and a `LIST` frame, and prints the entries that come back (**R4** to **R10**).

### Concepts

- **A stream has no messages.** One `write` may arrive as three reads, and three writes as one. Tutorials so far ended a message by closing the connection, or with a newline. Neither works for several messages of arbitrary bytes.
- **Length prefixes.** Send the length first; then the receiver knows exactly how much to read. [`read_exact`](https://doc.rust-lang.org/std/io/trait.Read.html#method.read_exact) does that over any `Read`.
- **Never trust a length.** A peer can claim four gigabytes. Check it before you allocate.
- **Big-endian** integers: [`u32::from_be_bytes`](https://doc.rust-lang.org/std/primitive.u32.html#method.from_be_bytes) and [`to_be_bytes`](https://doc.rust-lang.org/std/primitive.u32.html#method.to_be_bytes).
- **Buffering.** [`BufReader`](https://doc.rust-lang.org/std/io/struct.BufReader.html) turns many small reads into few system calls, without changing what you read.

### Steps

1. Add `list` with `--host`, `--port` and `--timeout`. The later client commands share them; see [`#[command(flatten)]`](https://docs.rs/clap/latest/clap/_derive/index.html#flattening). Let `clap` reject values out of range.
2. In `frame.rs`, define the frames as an enum. Decide what a received `DATA` frame holds, and whether it can borrow from a buffer you reuse.

   ```rust,ignore
   pub enum Frame { /* one variant per type, holding its fields */ }

   pub fn write_frame<W: Write>(out: &mut W, frame: &Frame) -> Result<(), FrameError> { todo!() }
   pub fn read_frame<R: Read>(input: &mut R) -> Result<Frame, FrameError> { todo!() }
   ```

3. In `read_frame`, check the type and the length against [the table](SPEC.md#frames) before reading the payload.
4. Unit test with byte slices (which are `Read`), and with a reader of your own that returns one byte per call.
5. Connect with [`connect_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.connect_timeout), trying each address from [`to_socket_addrs`](https://doc.rust-lang.org/std/net/trait.ToSocketAddrs.html). Set read and write timeouts.
6. Make an error enum with `thiserror`. An early end of stream, a timeout, and a bad frame should each be a variant with a readable message.
7. Print the entries, cleaning each name as **R10** says.

### Check

Play the server with `nc` in one terminal:

```bash
printf '\x23\x00\x00\x00\x11\x00\x00\x00\x00\x00\x00\x00\x06hello.txt\x22\x00\x00\x00\x00' | nc -l 127.0.0.1 4747
```

and ask in another:

```console
$ ferry list
6 hello.txt
```

`nc` may show the bytes your client sent; the first are `FRY`. Then run the harness with `--stage list`.

### Hints

<details>
<summary>Hint 1</summary>

The header has a fixed size, so read it into an array of that size. It tells you how much to read next.
</details>

<details>
<summary>Hint 2</summary>

`read_exact` reports an early end of stream as [`ErrorKind::UnexpectedEof`](https://doc.rust-lang.org/std/io/enum.ErrorKind.html), and a timeout as `WouldBlock` on Unix or `TimedOut` on Windows. Translate them in one place.
</details>

<details>
<summary>Hint 3</summary>

[`String::from_utf8_lossy`](https://doc.rust-lang.org/std/string/struct.String.html#method.from_utf8_lossy) and [`char::is_control`](https://doc.rust-lang.org/std/primitive.char.html#method.is_control) do most of the cleaning. What does the lossy conversion put in place of a bad sequence?
</details>

### Pitfalls

- Calling `read` once and assuming it filled the buffer.
- Writing a frame with several small `write` calls on a bare socket. Build it first, or use a [`BufWriter`](https://doc.rust-lang.org/std/io/struct.BufWriter.html) and remember to `flush`.
- Treating end of stream as the end of the listing. Only `DONE` ends it.

### Go further

Add `-v` to log every frame sent and received at `debug`, without logging file contents.

## Stage 3: Download a file (`get`)

### Goal

`ferry get <NAME>` saves the file and prints its checksum, size and name (**R11**, **R12**).

### Concepts

- **The request is a small state machine:** `INFO`, then `DATA` any number of times, then `END`. Anything else is an error. A `match` on your enum makes each state explicit.
- **Streaming.** Write each `DATA` payload to the file as it arrives and feed it to the CRC. Memory stays at one frame.
- **Names come from the user, not the wire.** The server never tells you where to write.
- **An idle timeout** limits each wait, not the whole transfer: exactly what a socket read timeout already does.

### Steps

1. In `name.rs`, write one function that says whether a name is [valid](SPEC.md#file-names), and unit test it. The server will use the same one.
2. Add `get` with `NAME` and `-o`. Reject a bad name as a usage error before connecting. `clap`'s [`value_parser`](https://docs.rs/clap/latest/clap/_derive/_tutorial/index.html#validated-values) accepts a function of yours.
3. Send `GET`, expect `INFO`, then receive until `END`.
4. Write to the destination directly for now; the next stage fixes that.
5. Print the line.

### Check

```bash
printf '\x21\x00\x00\x00\x08\x00\x00\x00\x00\x00\x00\x00\x06\x10\x00\x00\x00\x06hello\n\x11\x00\x00\x00\x04\x36\x3a\x30\x20' | nc -l 127.0.0.1 4747
```

```console
$ ferry get hello.txt -o copy.txt
363a3020 6 hello.txt
$ cat copy.txt
hello
```

Run the harness with `--stage get`.

### Hints

<details>
<summary>Hint 1</summary>

The receiving half of this stage is needed again by the server, for uploads. Write a function that takes any `Read` of frames and any `Write` for the contents, and returns what it counted.
</details>

<details>
<summary>Hint 2</summary>

`name.len()` on a `str` counts bytes, which is what the limit counts.
</details>

### Pitfalls

- Collecting the whole file in a `Vec` first.
- Printing before the file is safely written.

### Go further

Show progress on stderr for large files, only when stderr is a terminal ([`IsTerminal`](https://doc.rust-lang.org/std/io/trait.IsTerminal.html)).

## Stage 4: Never leave a broken file (`verify`)

### Goal

A failed download leaves nothing new behind and destroys nothing old (**R13**, **R14**, **R15**).

### Concepts

- **Verify, then publish.** Write to a temporary file, check size and CRC, and only then move it to the real name. [`fs::rename`](https://doc.rust-lang.org/std/fs/fn.rename.html) within one folder is **atomic** on Unix: anyone looking sees the old file or the new one, never a mixture.
- **Same folder.** A rename cannot cross file systems, so the temporary file sits next to the destination.
- **Cleanup on every path.** There are many ways to fail. A value whose [`Drop`](https://doc.rust-lang.org/std/ops/trait.Drop.html) removes the file, unless you have told it that you succeeded, covers them all.
- **Fresh names.** [`create_new`](https://doc.rust-lang.org/std/fs/struct.OpenOptions.html#method.create_new) fails instead of opening a file that exists.

### Steps

1. Check size and CRC, with distinct errors. Stop as soon as more bytes arrive than were announced.
2. Write a temporary file type: it creates `.ferry-<something unique>.part` in a given folder, gives you the `File`, can be **committed** to a final path, and removes itself on drop otherwise. The server will need it too.
3. Add `--force`. Without it, refuse an existing destination before connecting.

### Check

Send a reply whose checksum is wrong:

```bash
printf '\x21\x00\x00\x00\x08\x00\x00\x00\x00\x00\x00\x00\x06\x10\x00\x00\x00\x06hello\n\x11\x00\x00\x00\x04\x00\x00\x00\x00' | nc -l 127.0.0.1 4747
```

```console
$ ferry get hello.txt -o bad.txt
error: checksum mismatch: expected 00000000, computed 363a3020
$ ls -a | grep -E 'bad|ferry-'
$
```

Your wording may differ. The second command prints nothing: there is no `bad.txt` and no `.ferry-` file. Run the harness with `--stage verify`.

### Hints

<details>
<summary>Hint 1</summary>

For a unique name, the [process id](https://doc.rust-lang.org/std/process/fn.id.html) and a shared [`AtomicU64`](https://doc.rust-lang.org/std/sync/atomic/struct.AtomicU64.html) counter are enough.
</details>

<details>
<summary>Hint 2</summary>

The parent of the path `copy.txt` is the empty string, not `.`. Check what [`Path::parent`](https://doc.rust-lang.org/std/path/struct.Path.html#method.parent) returns.
</details>

<details>
<summary>Hint 3</summary>

To put a file at a name **only if the name is free**, `rename` is wrong: it replaces. [`fs::hard_link`](https://doc.rust-lang.org/std/fs/fn.hard_link.html) fails when the destination exists, and afterwards you remove the temporary name. You need this without `--force`, and always on the server.
</details>

### Pitfalls

- Renaming before the last bytes have been flushed from your buffer. An unflushed [`BufWriter`](https://doc.rust-lang.org/std/io/struct.BufWriter.html) reports its errors to nobody when dropped.
- Deleting the destination first "to make room".

### Go further

A rename can reach the disk before the data does if the power fails. Read about [`File::sync_all`](https://doc.rust-lang.org/std/fs/struct.File.html#method.sync_all) and measure what it costs.

## Stage 5: Upload a file (`put`)

### Goal

`ferry put <FILE>` sends a file and succeeds only when the server says `DONE` (**R16**, **R17**).

### Concepts

- **Ask before you send.** `READY` lets the server refuse a gigabyte before it moves. Without it the server would have to read it all, or close with data unread and lose its own error message.
- **Announced size.** You send the size first, so send exactly that many bytes, even if the file grows while you read it. If it shrinks, fail.
- **Full frames.** A file read may return less than you asked for. [Framing](SPEC.md#framing) requires 65536 bytes in every `DATA` but the last.

### Steps

1. Add `put` with `FILE` and `--name`. Work out the remote name with [`Path::file_name`](https://doc.rust-lang.org/std/path/struct.Path.html#method.file_name), and validate it.
2. Open the file and take its size **before** connecting.
3. Send `PUT`, wait for `READY`, stream the contents, send `END`, wait for `DONE`.
4. If sending fails, the server may have sent an `ERROR` that explains why. Try to read it before reporting.

### Check

You have no server yet, so let `nc` play one. It sends `READY` and `DONE` at once, without waiting; your client reads them in order, so the conversation still works:

```bash
printf '\x20\x00\x00\x00\x00\x22\x00\x00\x00\x00' | nc -l 127.0.0.1 4747 | xxd
```

```console
$ ferry put hello.txt
363a3020 6 hello.txt
```

The `nc` terminal shows what you sent:

```text
00000000: 4652 5901 0300 0000 1100 0000 0000 0000  FRY.............
00000010: 0668 656c 6c6f 2e74 7874 1000 0000 0668  .hello.txt.....h
00000020: 656c 6c6f 0a11 0000 0004 363a 3020       ello......6:0
```

Run the harness with `--stage put`.

### Hints

<details>
<summary>Hint 1</summary>

To fill a buffer from a file, keep reading into its unfilled tail until it is full or `read` returns 0.
</details>

<details>
<summary>Hint 2</summary>

[`Read::take`](https://doc.rust-lang.org/std/io/trait.Read.html#method.take) puts a ceiling on how much you will read from the file.
</details>

### Pitfalls

- Sending a `DATA` frame of length 0 for an empty file, or when the size is a multiple of 65536.
- Reporting success after the last `write`. Bytes handed to the kernel are not a stored file.

### Go further

Accept several files and upload them one after another, over one connection each. What should the exit status be if the second one fails?

## Stage 6: Serve a listing (`serve-list`)

### Goal

`ferry serve` answers `LIST`, and turns away everything that is not FERRY (**R18** to **R21**, **R31**).

### Concepts

- **The server is the same protocol seen from the other end.** Your `frame.rs` already does the work.
- **Reading a folder:** [`fs::read_dir`](https://doc.rust-lang.org/std/fs/fn.read_dir.html). [`DirEntry::file_type`](https://doc.rust-lang.org/std/fs/struct.DirEntry.html#method.file_type) does **not** follow symbolic links, which is what you want.
- **File names are bytes** on Unix, not always UTF-8: [`OsString::into_string`](https://doc.rust-lang.org/std/ffi/struct.OsString.html#method.into_string) may fail. Skip those.
- **Drain before close.** As in tutorial 03, unread input at close causes a reset that can destroy your reply.

### Steps

1. Add `serve` with `--dir`, `--host`, `--port` and `--max-connections`, the last checked now and used in stage 9.
2. Separate binding from running, so that a test can bind port 0 and ask for the address:

   ```rust,ignore
   pub struct Server { /* listener and settings */ }

   impl Server {
       pub fn bind(/* settings */) -> Result<Self, ServerError> { todo!() }
       pub fn run(self) -> Result<(), ServerError> { todo!() }
   }
   ```

3. Spawn a thread per connection with [`thread::Builder`](https://doc.rust-lang.org/std/thread/struct.Builder.html).
4. Read the preamble, then one frame. On a protocol error, reply `ERROR 1`.
5. After the last frame, [shut down](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.shutdown) the sending side and discard input for at most 1 second.
6. Log each request at `info`, and each failed connection at `warn`.

### Check

```bash
mkdir shared && cp hello.txt shared/
```

```console
$ ferry serve --dir shared
[2026-12-25T09:00:00Z INFO  ferry::server] listening on 127.0.0.1:4747
```

```console
$ ferry list
6 hello.txt
$ printf 'FRY\x01\x01\x00\x00\x00\x00' | nc 127.0.0.1 4747 | xxd
00000000: 2300 0000 1100 0000 0000 0000 0668 656c  #............hel
00000010: 6c6f 2e74 7874 2200 0000 00              lo.txt"....
$ printf 'GET / HTTP/1.1\r\n\r\n' | nc 127.0.0.1 4747 | xxd
00000000: 7f00 0000 0f01 7072 6f74 6f63 6f6c 2065  ......protocol e
00000010: 7272 6f72                                rror
```

Run the harness with `--stage serve-list`.

### Hints

<details>
<summary>Hint 1</summary>

Let the function that handles a request return a `Result` whose error can say "tell the client this code" or "just close". One place then sends `ERROR`.
</details>

<details>
<summary>Hint 2</summary>

`std` orders `String`s by their bytes, which is the order the spec asks for.
</details>

### Pitfalls

- Sending the listing in the order `read_dir` returns it, which is not defined.
- One bad connection ending the accept loop.

### Go further

Keep the reply for a huge folder from using much memory. What has to give: the sorting, or the memory?

## Stage 7: Serve downloads (`serve-get`)

### Goal

`GET` sends the file, and no request can reach outside the folder (**R22**, **R23**).

### Concepts

- **Path traversal.** Joining a client's string to your folder is the classic server bug: `../../etc/passwd`, or an absolute path, which [`Path::join`](https://doc.rust-lang.org/std/path/struct.Path.html#method.join) uses **instead of** your folder. Validate the name before it becomes a path.
- **Symbolic links** leave the folder without a suspicious name. [`symlink_metadata`](https://doc.rust-lang.org/std/fs/fn.symlink_metadata.html) describes the link itself.
- **Errors mid-stream.** Once `INFO` has gone, a failure can still be reported: `ERROR` in place of the next frame.

### Steps

1. Decide between `bad name` and `not found` in that order, using your `name.rs`.
2. Refuse anything that is not a regular file.
3. Send `INFO`, `DATA`, `END`. The sending half of `put` already does the middle and the end.

### Check

With the server running:

```console
$ ferry get hello.txt -o got.txt
363a3020 6 hello.txt
$ printf 'FRY\x01\x02\x00\x00\x00\x09../secret' | nc 127.0.0.1 4747 | xxd
00000000: 7f00 0000 0902 6261 6420 6e61 6d65       ......bad name
```

Then the real test. Make a large file and compare the copy. Build with `cargo build --release` for this one, and use `target/release/ferry`: a CRC in a debug build is slow.

```bash
dd if=/dev/urandom of=shared/big.bin bs=1048576 count=300
```

```bash
ferry get big.bin -o big.copy && cmp shared/big.bin big.copy && echo same
```

Run the harness with `--stage serve-get`.

### Hints

<details>
<summary>Hint 1</summary>

The one function "send these bytes as `DATA` frames, then `END`" serves both `put` and `GET`. Give it any `Read` and any `Write`.
</details>

<details>
<summary>Hint 2</summary>

A name can be swapped for a link between your check and your open. That matters only if someone else can write in the folder; note it, and see Go further.
</details>

### Pitfalls

- Using `Path::exists` or `metadata`, both of which follow links.
- Putting the server's file path or OS error text in the reply. Send the fixed message; log the detail.

### Go further

Close the check-then-open gap on Unix by opening with the `O_NOFOLLOW` flag through [`OpenOptionsExt::custom_flags`](https://doc.rust-lang.org/std/os/unix/fs/trait.OpenOptionsExt.html#tymethod.custom_flags).

## Stage 8: Accept uploads (`serve-put`)

### Goal

`PUT` stores a file completely and correctly, or not at all (**R24** to **R27**).

### Concepts

- **Order of checks** (**R24**): cheapest and safest first, all before `READY`.
- **You have the parts.** The temporary file of stage 4, the receiver of stage 3, the name rule, the CRC.
- **Races.** Two clients can upload the same name at once. Checking "does it exist?" and later renaming leaves a gap between the two. The publish step itself must refuse.
- **Who fails how.** A lost connection, a timeout or a bad frame all have to remove the temporary file. If you wrote its `Drop`, they already do.

### Steps

1. Add `--max-size`.
2. Check name, size and existence. Send `READY` or `ERROR`.
3. Receive into a temporary file **in the served folder**. Verify, publish without replacing, then send `DONE`.
4. Map each failure to its code. Anything unexpected from the file system is 8.

### Check

```console
$ ferry put hello.txt --name greeting
363a3020 6 greeting
$ ferry put hello.txt --name greeting
error: server: already exists
$ ls -a shared
.  ..  big.bin  greeting  hello.txt
```

Upload `big.bin` under another name and `cmp` the result. Run the harness with `--stage serve-put`.

### Hints

<details>
<summary>Hint 1</summary>

[`symlink_metadata`](https://doc.rust-lang.org/std/fs/fn.symlink_metadata.html) succeeding means the name is taken, whatever is there.
</details>

<details>
<summary>Hint 2</summary>

[`ErrorKind::AlreadyExists`](https://doc.rust-lang.org/std/io/enum.ErrorKind.html#variant.AlreadyExists) from the publish step is code 4, not code 8.
</details>

### Pitfalls

- Sending `DONE` before the file is visible: a client that lists at once will not find it.
- Using the announced size to allocate a buffer.
- A temporary name built from the upload's name, so two uploads share it.

### Go further

Refuse an upload when the disk is nearly full. What can `std` tell you, and what can it not?

## Stage 9: Survive bad clients (`limits`)

### Goal

Slow, silent or numerous clients cannot stop the server from working (**R28**, **R29**, **R30**).

### Concepts

- **Two kinds of limit.** An idle timeout allows a long transfer that moves. It does **not** stop a client that sends one byte every few seconds forever, so the preamble and request get one **deadline** ([`Instant`](https://doc.rust-lang.org/std/time/struct.Instant.html)) for the lot.
- **A ceiling on threads**, held by a guard whose `Drop` gives the place back, as in tutorial 03.

### Steps

1. Add `--timeout` to `serve` and set both socket timeouts.
2. Make reading the preamble and request obey one deadline: before each read, set the read timeout to the time left. A small wrapper that implements [`Read`](https://doc.rust-lang.org/std/io/trait.Read.html) lets your frame code stay unchanged.
3. After the request, return to the idle timeout.
4. Count open connections and close those over the limit at once.

### Check

```console
$ ferry serve --dir shared --timeout 30 --max-connections 2
```

In three other terminals, run `nc 127.0.0.1 4747` and type nothing. The server closes the third at once, and the first two after 30 seconds. Your `nc` may need a press of Return to notice. Run the harness with `--stage limits`.

### Hints

<details>
<summary>Hint 1</summary>

[`saturating_duration_since`](https://doc.rust-lang.org/std/time/struct.Instant.html#method.saturating_duration_since) gives the time left. A socket timeout of zero is an error, so handle "nothing left" yourself.
</details>

<details>
<summary>Hint 2</summary>

A `BufReader` around your deadline wrapper may hold bytes that arrived after the request. Do not throw it away when you move to the next phase.
</details>

### Pitfalls

- Freeing the place only when the handler succeeds.
- Applying the request deadline to the whole upload.

### Go further

Also enforce a minimum transfer rate, so that a client cannot hold a place by sending one byte just inside each timeout.

## Stage 10: Configuration file (`config`)

### Goal

Settings can come from a flag, the environment or a TOML file, in that order (**R32**).

### Concepts

As in tutorial 03. Here `[server]` and `[client]` have different keys, and `--port` reads from whichever table the command uses.

### Steps

1. Attach environment variable names to your `clap` arguments, and make them `Option<T>` without clap defaults, so that the file can win.
2. Define the file structure with `serde` and reject unknown keys in every table.
3. Write the merge as a pure function and test it: command line or environment, else file, else default.
4. Check file values against the same ranges as the flags, naming the key in the message. Check that `dir` is a folder after merging.

### Check

```toml
[server]
dir = "shared"
max_size = 3
```

Save it as `ferry.toml`, then:

```console
$ ferry serve --config ferry.toml
```

```console
$ ferry put hello.txt --name small
error: server: too large
```

Run the harness with `--stage config`.

### Hints

<details>
<summary>Hint 1</summary>

[`Option::or`](https://doc.rust-lang.org/std/option/enum.Option.html#method.or) then [`unwrap_or`](https://doc.rust-lang.org/std/option/enum.Option.html#method.unwrap_or) is the whole precedence chain.
</details>

<details>
<summary>Hint 2</summary>

Keep `toml`'s error as the source of yours and print the chain (`{:#}` with `anyhow`): it names the key and the line.
</details>

### Pitfalls

- Reading a configuration file for `sum`, which has none.

### Go further

Add `--print-config` to show the effective settings.

## Stage 11: Stop cleanly on Ctrl-C (`shutdown`)

### Goal

Ctrl-C stops the accept loop, lets transfers finish, and exits with status 0 (**R33**).

### Concepts

Your main thread is blocked in `accept`. A shared [`AtomicBool`](https://doc.rust-lang.org/std/sync/atomic/struct.AtomicBool.html) helps only if the loop wakes to look at it: make the listener [non-blocking](https://doc.rust-lang.org/std/net/struct.TcpListener.html#method.set_nonblocking) and sleep briefly when there is nothing to accept.

### Steps

1. Let `main` install the `ctrlc` handler, for `serve` only, and hand the library the flag.
2. Leave the loop when it is set.
3. Wait until no connection is open, then return.

### Check

Start a large download, then press Ctrl-C in the server's terminal. The download completes and `echo $?` in the server's terminal prints `0`. Run the whole suite by leaving out `--stage`.

### Hints

<details>
<summary>Hint 1</summary>

[`thread::scope`](https://doc.rust-lang.org/std/thread/fn.scope.html) joins every thread it started before it returns.
</details>

<details>
<summary>Hint 2</summary>

On some systems an accepted stream inherits non-blocking mode. Set it back.
</details>

### Pitfalls

- [`std::process::exit`](https://doc.rust-lang.org/std/process/fn.exit.html) in the handler: transfers are cut and temporary files stay, because no destructor runs.

### Go further

Exit at once on a second Ctrl-C. Which files might be left, and how could the server clean them up at its next start without deleting another server's work?

## Finishing

Before you call it done, go through the [acceptance criteria](SPEC.md#acceptance-criteria):

```bash
cargo fmt --check
```

```bash
cargo clippy --all-targets -- -D warnings
```

```bash
cargo test
```

Then search your code for `unwrap`, `expect`, `[` indexing, `as` and `panic!`. For each, ask what input could reach it.
