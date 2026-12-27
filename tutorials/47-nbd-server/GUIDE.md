# 47. Network block device server: guide

Eighteen stages. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R14** refer to it.

The first six stages are the handshake. The next six make a disk. The last six make it a server you could trust with data.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new slab
```

```bash
cd slab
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
| [`log`](https://docs.rs/log), [`env_logger`](https://docs.rs/env_logger) | Diagnostics, on stderr |
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | The configuration file (stage 17) |
| [`ctrlc`](https://docs.rs/ctrlc) | Running your code on Ctrl-C and SIGTERM (stage 18) |

Do not add an NBD crate: it is the lesson.

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs        parse arguments, set up logging, call the library, choose the exit code
  lib.rs         declares the modules
  protocol.rs    constants, headers, the request checks; no sockets, no files
  export.rs      one disk image: open, lock, read, write, zero, sync; no sockets
  handshake.rs   greeting and options
  session.rs     transmission on one connection
  server.rs      listening, connection limit, shutdown
  config.rs      the configuration file and precedence
```

Three rules will save you rewrites:

- **Deciding and doing are separate.** "Is this request allowed?" needs only a header, a size and a read-only flag. Keep it in a function without I/O and you can test every edge in microseconds.
- **One place reads the socket with a deadline.** Handshake and transmission both need "fill this buffer by that time".
- **A reply is built whole, then written by one thread at a time.** Decide this early and interleaved replies can never happen.

To run the harness, stay in the Draugr repository and point it at your binary:

```bash
cargo run -p draugr-harness -- 47 --bin /path/to/slab/target/debug/slab --stage cli
```

`--stage` runs every stage up to and including the one named, so earlier work stays checked. Run `cargo build` in your project first. The harness uses temporary folders and files up to 32 MiB.

Run these in your project as you go:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

## Stage 1: A command line that makes disk images (`cli`)

### Goal

`slab create disk.img 64M` makes an empty disk. `slab serve` parses its flags, and does nothing with them yet (**R1**, **R2**).

### Concepts

- A **disk image** is an ordinary file whose bytes stand for the bytes of a disk.
- A **sparse file** has a length but no blocks allocated where nothing was written. Reading those parts gives zeros.

### Steps

1. Declare the two subcommands with `clap`'s derive API, and all the `serve` flags from the [specification](SPEC.md#command-line).
2. Write a parser for sizes such as `64M`. Think about what happens for a number that fits `u64` but overflows after multiplying.
3. Create the file so that an existing one is **never** truncated, even if it appears between your check and your open. There is one call that does both.
4. Give the file its length without writing zeros.

### Check

```bash
cargo run -- create disk.img 64M
```

```bash
du -k disk.img
```

```text
0	disk.img
```

The file is 64 MiB long and takes no space. Run `create` again: it fails with `File exists` and status 1.

```bash
cargo run -p draugr-harness -- 47 --bin /path/to/slab --stage cli
```

### Hints

<details>
<summary>Hint 1</summary>

Look at [`File::create_new`](https://doc.rust-lang.org/std/fs/struct.File.html#method.create_new) and [`File::set_len`](https://doc.rust-lang.org/std/fs/struct.File.html#method.set_len).

</details>

<details>
<summary>Hint 2</summary>

[`checked_mul`](https://doc.rust-lang.org/std/primitive.u64.html#method.checked_mul) returns `None` on overflow. A `clap` [value parser](https://docs.rs/clap/latest/clap/struct.Arg.html#method.value_parser) may be your own function, and its errors exit with status 2 for free.

</details>

### Pitfalls

- If sizing fails after the file was created, remove it again.

### Go further

- Print sizes in your log messages in the unit a person would use.

## Stage 2: Open the images and greet the client (`listen`)

### Goal

`slab serve --export disk=disk.img` opens the image, listens, and sends the 18-byte greeting (**R3**, **R4**).

### Concepts

- [The greeting](SPEC.md#handshake-the-greeting). In NBD the **server speaks first**.
- An **export** is what the client sees: a name, a size, and whether it can be written.

### Steps

1. Turn each `NAME=PATH` into a name and a path, and reject the bad ones as usage errors.
2. Open every image **before** listening, so that a mistake is reported at startup. Keep the open file and its length for the life of the server.
3. Refuse what is not a regular file, and what is empty.
4. Bind, log `listening on` with the address you really bound, and accept in a loop with a thread per client.
5. Send the greeting. For now, hold the connection open after that until the client closes it.

### Check

```bash
cargo run -- serve --export disk=disk.img
```

```bash
printf '' | nc -w 1 127.0.0.1 10809 | xxd
```

```text
00000000: 4e42 444d 4147 4943 4948 4156 454f 5054  NBDMAGICIHAVEOPT
00000010: 0003                                     ..
```

```bash
cargo run -p draugr-harness -- 47 --bin /path/to/slab --stage listen
```

### Hints

<details>
<summary>Hint 1</summary>

`std::fs::metadata(path)?.is_file()` answers the "regular file" question. Opening a directory for reading succeeds on Unix, so do not rely on the open to fail.

</details>

<details>
<summary>Hint 2</summary>

[`TcpListener::local_addr`](https://doc.rust-lang.org/std/net/struct.TcpListener.html#method.local_addr) is what to log: with `--port 0` it is the only way to learn the port.

</details>

### Pitfalls

- A usage error (status 2) and a failure of the system (status 1) are different. Decide where the difference is made: your error types are a good place.

### Go further

- Log each connection with the peer's address.

## Stage 3: Read client flags and options (`options`)

### Goal

`slab` reads the client flags, then options: it acknowledges `ABORT` and says "unsupported" to everything else (**R5**, **R6**, **R12**).

### Concepts

- [Options and their replies](SPEC.md#handshake-options).
- **Length-prefixed reading**: read a fixed header, learn the length, read exactly that much. TCP may give you one byte at a time.
- Reading data you do not care about is not optional. It is how you find the next message.

### Steps

1. Read 4 bytes of client flags and judge them.
2. In a loop: read the whole 16-byte option header, **then** check magic and length, then read the data.
3. Write one function that sends an option reply, given the option, the reply type and the data.
4. Answer `ABORT`, and answer anything else with `ERR_UNSUP`.

### Check

```bash
printf '\x00\x00\x00\x03IHAVEOPT\x00\x00\x00\x02\x00\x00\x00\x00' | nc -w 2 127.0.0.1 10809 | xxd
```

```text
00000000: 4e42 444d 4147 4943 4948 4156 454f 5054  NBDMAGICIHAVEOPT
00000010: 0003 0003 e889 0455 65a9 0000 0002 0000  .......Ue.......
00000020: 0001 0000 0000                           ......
```

After the greeting comes the reply magic, option 2, type 1 (`ACK`), length 0.

```bash
cargo run -p draugr-harness -- 47 --bin /path/to/slab --stage options
```

### Hints

<details>
<summary>Hint 1</summary>

[`read_exact`](https://doc.rust-lang.org/std/io/trait.Read.html#method.read_exact) handles short reads. [`u32::from_be_bytes`](https://doc.rust-lang.org/std/primitive.u32.html#method.from_be_bytes) takes an array; [`split_first_chunk`](https://doc.rust-lang.org/std/primitive.slice.html#method.split_first_chunk) gets arrays out of a slice without `unwrap`.

</details>

<details>
<summary>Hint 2</summary>

`std::io::Read` and `Write` are implemented for `&TcpStream` as well as for `TcpStream`. That will matter when two threads share a connection.

</details>

### Pitfalls

- Allocating `length` bytes before checking it lets anyone ask for 4 GiB.
- If you close a socket that still has unread input, many systems send a reset instead of a clean end. Read the full header before you judge it.

### Go further

- Run `slab` with `RUST_LOG=debug` and log each option by name.

## Stage 4: List the exports (`list`)

### Goal

`NBD_OPT_LIST` names every export (**R7**).

### Concepts

- [`NBD_OPT_LIST`](SPEC.md#nbd_opt_list-3): one request, several replies, ended by `ACK`.
- Order matters: the first export is the default, so keep them in a list, not only in a hash map.

### Steps

1. Give the handshake access to the list of exports.
2. Send one `SERVER` reply per export, then `ACK`.
3. Refuse a `LIST` that carries data.

### Check

```bash
cargo run -- serve --export disk=disk.img --export golden=golden.img
```

```bash
printf '\x00\x00\x00\x03IHAVEOPT\x00\x00\x00\x03\x00\x00\x00\x00IHAVEOPT\x00\x00\x00\x02\x00\x00\x00\x00' | nc -w 2 127.0.0.1 10809 | xxd
```

```text
00000000: 4e42 444d 4147 4943 4948 4156 454f 5054  NBDMAGICIHAVEOPT
00000010: 0003 0003 e889 0455 65a9 0000 0003 0000  .......Ue.......
00000020: 0002 0000 0008 0000 0004 6469 736b 0003  ..........disk..
00000030: e889 0455 65a9 0000 0003 0000 0002 0000  ...Ue...........
00000040: 000a 0000 0006 676f 6c64 656e 0003 e889  ......golden....
00000050: 0455 65a9 0000 0003 0000 0001 0000 0000  .Ue.............
00000060: 0003 e889 0455 65a9 0000 0002 0000 0001  .....Ue.........
00000070: 0000 0000                                ....
```

```bash
cargo run -p draugr-harness -- 47 --bin /path/to/slab --stage list
```

### Hints

<details>
<summary>Hint 1</summary>

The reply data is a length **and** a name, both counted in the reply's own length field.

</details>

### Pitfalls

- `String::len` is the length in bytes, which is what the protocol wants.

### Go further

- A `SERVER` reply may carry a description after the name. Add an optional one, and check that your tests still say what the specification says.

## Stage 5: Describe an export and start transmission (`go`)

### Goal

`INFO` and `GO` report size, flags and block sizes. After `GO`, the connection enters transmission (**R8**, **R9**).

### Concepts

- [`INFO` and `GO`](SPEC.md#nbd_opt_info-6-and-nbd_opt_go-7).
- [Transmission flags](SPEC.md#transmission-flags): a bit set. Send the final value now; the commands behind the bits come in later stages.
- **Never trust a length inside a message.** The name length must fit inside the data you already have.

### Steps

1. Parse the option data into a name, checking that all the lengths add up exactly. No indexing that can panic.
2. Look the name up; empty means the first export.
3. Send the two `INFO` replies and `ACK`.
4. After `GO`, leave the option loop and hand the chosen export to the next phase. For now it may just wait for the client to close.

### Check

```bash
qemu-nbd -L -b 127.0.0.1
```

```text
exports available: 2
 export: 'disk'
  size:  67108864
  flags: 0x16d ( flush fua trim zeroes multi )
  min block: 1
  opt block: 4096
  max block: 33554432
  transaction size: 32-bit
 export: 'golden'
  size:  1048576
...
```

`qemu-nbd -L` is only a client here: it lists what your server offers. Without QEMU, rely on the harness.

```bash
cargo run -p draugr-harness -- 47 --bin /path/to/slab --stage go
```

### Hints

<details>
<summary>Hint 1</summary>

Write the parser as a function from `&[u8]` to `Option` of the name, and unit test it with every kind of wrong length. [`slice::get`](https://doc.rust-lang.org/std/primitive.slice.html#method.get) returns `None` instead of panicking.

</details>

<details>
<summary>Hint 2</summary>

The function that runs the handshake can return "here is the export" or "the session is over". Which type says that?

</details>

### Pitfalls

- `4 + name_len + 2` can overflow `usize` on a 32-bit target when `name_len` comes from the network. Take slices step by step instead of adding.

### Go further

- Read about `NBD_INFO_NAME` and `NBD_INFO_DESCRIPTION` in the protocol document.

## Stage 6: The older way to choose an export (`export-name`)

### Goal

`NBD_OPT_EXPORT_NAME` works, with and without the 124 zeros (**R10**).

### Concepts

- [`EXPORT_NAME`](SPEC.md#nbd_opt_export_name-1). It has no reply header and no error: a design mistake that `GO` was added to fix, and that servers still have to support.

### Steps

1. Keep the client's `NO_ZEROES` flag from stage 3.
2. Answer `EXPORT_NAME` with size and flags, padded or not, and go to transmission.
3. Close on an unknown name.

### Check

```bash
printf '\x00\x00\x00\x03IHAVEOPT\x00\x00\x00\x01\x00\x00\x00\x04disk' | nc -w 1 127.0.0.1 10809 | xxd
```

```text
00000000: 4e42 444d 4147 4943 4948 4156 454f 5054  NBDMAGICIHAVEOPT
00000010: 0003 0000 0000 0400 0000 016d            ...........m
```

Eight bytes of size (`0x4000000` is 64 MiB) and two of flags.

```bash
cargo run -p draugr-harness -- 47 --bin /path/to/slab --stage export-name
```

### Hints

<details>
<summary>Hint 1</summary>

Both ways into transmission should end in the same place. Do not let them grow two copies of anything.

</details>

### Pitfalls

- Sending an option reply header here confuses every client: they read your magic number as the export size.

### Go further

- Make a unit test that runs your handshake over a loopback connection and tries both ways in.

## Stage 7: Answer reads and disconnect (`read`)

### Goal

`slab` answers `READ` and obeys `DISC` (**R11**, **R12**).

### Concepts

- [Requests and replies](SPEC.md#requests-and-replies): 28 bytes in, 16 bytes and maybe data out.
- **Cookie**: the client's label for a request.
- **Positional I/O**: reading "at offset N" in one call, without moving a cursor that other threads share.

### Steps

1. Define a type for the request header and a function that builds it from 28 bytes, or says the magic is wrong.
2. Loop: read a header, act, reply.
3. For `READ`, read the range from the image **first**, then send header and data. If the disk fails, you can still report it.
4. For `DISC`, leave the loop.
5. Answer any command you do not handle yet with error 22, so that no client waits for ever. Real clients may send a `FLUSH` because your flags offer it.

For now, one request at a time. Stage 14 changes that, so keep "receive a request" and "carry it out" as two functions.

### Check

```bash
qemu-io -r -f raw nbd://127.0.0.1:10809/disk -c 'read -v 0 16'
```

```text
00000000:  00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00  ................
read 16/16 bytes at offset 0
...
```

Write something into the image with another tool and read it back.

```bash
cargo run -p draugr-harness -- 47 --bin /path/to/slab --stage read
```

### Hints

<details>
<summary>Hint 1</summary>

[`std::os::unix::fs::FileExt`](https://doc.rust-lang.org/std/os/unix/fs/trait.FileExt.html) has `read_exact_at`. It takes `&File`, so many threads can use one file.

</details>

<details>
<summary>Hint 2</summary>

Sending the 16-byte header and the data as two small writes is slower than one. Build one buffer, and set [`set_nodelay`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.set_nodelay).

</details>

### Pitfalls

- A `length` from the network decides how much you allocate. The full check is stage 9; do not leave the door open longer than that.

### Go further

- Try [`write_vectored`](https://doc.rust-lang.org/std/io/trait.Write.html#method.write_vectored) for header and data, and handle the short writes it can return.

## Stage 8: Store data (`write`)

### Goal

`WRITE` changes the image, completely or not at all (**R13**).

### Concepts

- [`WRITE`](SPEC.md#write): the only request with data.
- **All or nothing**: if the client vanishes halfway, the disk must not hold half a write. What must you have in hand before you touch the file?

### Steps

1. When the header says `WRITE`, read all `length` bytes before doing anything else.
2. Cap `length` at 32 MiB **before** allocating.
3. Write the data at the offset, then reply.

### Check

```bash
qemu-io -f raw nbd://127.0.0.1:10809/disk -c 'write -P 0xab 4096 64k' -c 'read -P 0xab 4096 64k'
```

```text
wrote 65536/65536 bytes at offset 4096
64 KiB, 1 ops; 00.00 sec (15.871 MiB/sec and 253.9360 ops/sec)
read 65536/65536 bytes at offset 4096
64 KiB, 1 ops; 00.00 sec (443.262 MiB/sec and 7092.1986 ops/sec)
```

```bash
xxd -s 4096 -l 16 disk.img
```

```text
00001000: abab abab abab abab abab abab abab abab  ................
```

```bash
cargo run -p draugr-harness -- 47 --bin /path/to/slab --stage write
```

### Hints

<details>
<summary>Hint 1</summary>

`write_all_at`, from the same `FileExt` trait. Open the file for writing in stage 2's code.

</details>

### Pitfalls

- Writing to the file as the data trickles in looks efficient and breaks **R13**.

### Go further

- Reuse data buffers between requests instead of allocating each time. Measure before and after.

## Stage 9: Refuse bad requests without losing the stream (`bounds`)

### Goal

Every bad request gets the right error, or ends the connection, and changes nothing (**R14**).

### Concepts

- [Checking a request](SPEC.md#checking-a-request). The order of the checks is part of the behavior.
- **Integer overflow**: `offset + length` with `offset` near 2⁶⁴ wraps around to a small number that looks fine.
- A recoverable error (bad range) leaves the stream in step. An unrecoverable one (bad magic) does not.

### Steps

1. Write one pure function: header, export size and read-only flag in; a command or an error number out. Make the command an `enum`, so that the code that carries it out cannot meet an unknown number.
2. Add the errors to your reply path. A failed `READ` has no data.
3. Make sure a refused `WRITE` still had its data read.
4. Unit test the function at every boundary: last byte, one past, zero length, `u64::MAX`.
5. Map disk errors to `EIO` or `ENOSPC`, and log them.

### Check

`qemu-io` checks ranges itself and never sends a bad one, so the harness is your client here:

```bash
cargo run -p draugr-harness -- 47 --bin /path/to/slab --stage bounds
```

### Hints

<details>
<summary>Hint 1</summary>

[`checked_add`](https://doc.rust-lang.org/std/primitive.u64.html#method.checked_add) makes overflow a value you have to deal with. `Result<Command, u32>` is a reasonable shape for the answer, though you can do better than a bare `u32`.

</details>

<details>
<summary>Hint 2</summary>

[`ErrorKind::StorageFull`](https://doc.rust-lang.org/std/io/enum.ErrorKind.html#variant.StorageFull) is how `std` spells "no space left".

</details>

### Pitfalls

- A sparse image can run out of real disk space on a write that is well inside its size.
- Never let a write make the file longer. `write_all_at` happily would.

### Go further

- Feed your checking function random headers in a test and assert that nothing it accepts falls outside the export.

## Stage 10: Make writes durable (`flush`)

### Goal

`FLUSH` and the `FUA` flag put data on permanent storage before replying (**R15**).

### Concepts

- The **page cache**: a write that "succeeded" is usually still in memory.
- [`FLUSH` and `FUA`](SPEC.md#flush-and-fua): exactly what each promises.
- File data and file metadata, and why `sync_data` is often enough for an image whose length never changes.

### Steps

1. Give your export a `sync` operation.
2. `FLUSH` calls it. A write with `FUA` calls it after writing and before replying.
3. If syncing fails, the reply is `EIO`, never success.

### Check

```bash
qemu-io -f raw nbd://127.0.0.1:10809/disk -c 'write -f -P 1 0 512' -c flush
```

```text
wrote 512/512 bytes at offset 0
512 bytes, 1 ops; 00.00 sec (169.434 KiB/sec and 338.8682 ops/sec)
```

No test can tell from outside whether your data would survive a power cut. This one is on you: read your code and check that no success reply for a flush can be sent before the sync returns.

```bash
cargo run -p draugr-harness -- 47 --bin /path/to/slab --stage flush
```

### Hints

<details>
<summary>Hint 1</summary>

[`File::sync_data`](https://doc.rust-lang.org/std/fs/struct.File.html#method.sync_data). On macOS it asks the drive to empty its cache too, so it is noticeably slow there.

</details>

### Pitfalls

- Ignoring the result of a sync with `let _ =` turns data loss into a success message.

### Go further

- Time 1000 small writes with and without `-f`.

## Stage 11: Zero and trim ranges (`zeroes`)

### Goal

`WRITE_ZEROES` zeros a range and `TRIM` is accepted (**R16**).

### Concepts

- [`WRITE_ZEROES` and `TRIM`](SPEC.md#write_zeroes-and-trim).
- A request with a length but no data: it can ask for gigabytes of work in 28 bytes, so the memory you use must not grow with `length`.

### Steps

1. Zero the range in pieces from one modest buffer. Get the last, shorter piece right.
2. Honour `FUA`, and accept `NO_HOLE` on this command only.
3. Answer `TRIM` with success after the usual checks.

### Check

```bash
qemu-io -f raw nbd://127.0.0.1:10809/disk -c 'write -z 4096 64k' -c 'read -P 0 4096 64k' -c 'discard 0 4k'
```

```text
wrote 65536/65536 bytes at offset 4096
64 KiB, 1 ops; 00.00 sec (17.284 MiB/sec and 276.5487 ops/sec)
read 65536/65536 bytes at offset 4096
64 KiB, 1 ops; 00.00 sec (393.082 MiB/sec and 6289.3082 ops/sec)
discard 4096/4096 bytes at offset 0
4 KiB, 1 ops; 00.00 sec (59.186 MiB/sec and 15151.5152 ops/sec)
```

```bash
cargo run -p draugr-harness -- 47 --bin /path/to/slab --stage zeroes
```

### Hints

<details>
<summary>Hint 1</summary>

A fixed array of zeros and a loop that counts down the remaining length. [`u64::min`](https://doc.rust-lang.org/std/cmp/trait.Ord.html#method.min) picks the size of each step.

</details>

### Pitfalls

- A buffer "as long as the request" passes the tests and falls over on a large disk.

### Go further

- On Linux, `fallocate` can zero or punch holes without writing. It needs the `libc` crate and `unsafe`; keep the loop as the portable fallback.

## Stage 12: Protect an export from writes (`read-only`)

### Goal

`--read-only` exports say so in their flags and refuse every change (**R17**).

### Concepts

- Defence in two layers: the server refuses the request, **and** the file is not even opened for writing.

### Steps

1. Store read-only on the export.
2. Derive the transmission flags from it, in one place.
3. Return `EPERM` from your checking function.
4. Open read-only images without write access.

### Check

```bash
cargo run -- serve --read-only --export golden=golden.img
```

```bash
qemu-nbd -L -b 127.0.0.1
```

```text
exports available: 1
 export: 'golden'
  size:  1048576
  flags: 0x10f ( readonly flush fua multi )
...
```

```bash
qemu-io -f raw nbd://127.0.0.1:10809/golden -c 'write 0 512'
```

```text
qemu-io: can't open device nbd://127.0.0.1:10809/golden: Could not open image: Permission denied
```

The client believed your flags. Add `-r` to open it read-only.

```bash
cargo run -p draugr-harness -- 47 --bin /path/to/slab --stage read-only
```

### Hints

<details>
<summary>Hint 1</summary>

[`File::options`](https://doc.rust-lang.org/std/fs/struct.File.html#method.options) lets you ask for read without write.

</details>

### Pitfalls

- A client may ignore the flag and write anyway. The flag is information; the check is protection.

### Go further

- Offer a **copy-on-write** export: reads come from the image, writes go somewhere else and vanish on disconnect.

## Stage 13: Serve several clients (`connections`)

### Goal

Several clients use the server at once, see each other's writes, and are limited in number (**R18**).

### Concepts

- One open file shared by many threads: [`Arc`](https://doc.rust-lang.org/std/sync/struct.Arc.html).
- Why `CAN_MULTI_CONN` is honest here: every connection goes through the same file, so one sync covers them all.
- A **connection limit** and why the count must go down however a connection ends.

### Steps

1. If your accept loop already spawns a thread per client, check that no lock is held while waiting on a socket.
2. Count the open connections. Over the limit, drop the new socket at once, before greeting.
3. Release the count with a value whose `Drop` does it, so that an early return cannot forget.

### Check

```bash
cargo run -p draugr-harness -- 47 --bin /path/to/slab --stage connections
```

### Hints

<details>
<summary>Hint 1</summary>

An [`AtomicUsize`](https://doc.rust-lang.org/std/sync/atomic/struct.AtomicUsize.html) is enough to count. You will want a list of the open sockets in stage 18; a map from an id to a socket counts too.

</details>

### Pitfalls

- A `Mutex<File>` around the image makes every client wait for the slowest. With positional I/O you do not need one.

### Go further

- Log each disconnection with the bytes read and written.

## Stage 14: Work on many requests at once (`pipeline`)

### Goal

A connection keeps receiving while it works and replies, up to `max_inflight` requests (**R19**, **R20**).

### Concepts

- The **deadlock** of a one-at-a-time server: it is blocked writing a large reply that the client is not reading, because the client is blocked writing a large request that the server is not reading.
- [Order, whole replies and backpressure](SPEC.md#timing-and-concurrency).
- **Reader, workers, writer**: one thread owns reading; others carry requests out; replies go out one at a time.
- **In flight**: received and not yet answered. A count of these, with a way to wait until it drops, is what bounds your memory.

This is the heart of the tutorial. Draw it before you write it: who reads, who executes, who writes, what each waits for, and how each learns that it is time to stop.

### Steps

1. Choose how to run requests: a few worker threads per connection fed by a channel, or a thread per request. Either works.
2. Make sure two threads can never write parts of two replies in turn.
3. Before reading the next request, wait until fewer than `max_inflight` are outstanding. An answer lowers the count and wakes the reader.
4. On `DISC`, stop reading, let everything already received finish, then close.
5. If writing fails, the reader must find out. It is probably blocked in a read.
6. Check the reverse: if the reader stops, no worker is left waiting for ever.

### Check

```bash
qemu-img bench -f raw -c 20000 -d 64 -s 4k nbd://127.0.0.1:10809/disk
```

It sends 20000 reads, up to 64 at a time, and prints how long they took:

```text
Sending 20000 read requests, 4096 bytes each, 64 in parallel (starting at offset 0, step size 4096)
Run completed in 0.132 seconds.
```

Compare `--max-inflight 1` with the default. On a page-cached file the difference may be small: why? Which requests would gain the most?

```bash
cargo run -p draugr-harness -- 47 --bin /path/to/slab --stage pipeline
```

### Hints

<details>
<summary>Hint 1</summary>

[`thread::scope`](https://doc.rust-lang.org/std/thread/fn.scope.html) lets workers borrow the socket, the export and your counters without `Arc`, and waits for them when the scope ends.

</details>

<details>
<summary>Hint 2</summary>

A [`Condvar`](https://doc.rust-lang.org/std/sync/struct.Condvar.html) with a counter in a `Mutex` makes the limit; see `wait_while`. An [`mpsc`](https://doc.rust-lang.org/std/sync/mpsc/index.html) receiver can be shared by several workers only behind a `Mutex`. Closing the channel, by dropping the sender, tells them to finish.

</details>

<details>
<summary>Hint 3</summary>

[`TcpStream::shutdown`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.shutdown) wakes a thread blocked on the same socket.

</details>

### Pitfalls

- A worker that holds the lock on the job queue while it executes a job makes the workers take turns.
- A worker that holds the socket's write lock while reading from disk does the same.
- A panicking worker must not leave the count high for ever.

### Go further

- Let `FLUSH` wait for every write received before it. The protocol does not require it. What would it cost?

## Stage 15: Give up on stalled clients (`timeouts`)

### Goal

No client can hold a slot for ever by doing nothing, except an idle one in transmission (**R21**).

### Concepts

- A **deadline** (an instant) against a **timeout** (a duration). `set_read_timeout` limits one read; a client sending a byte every 9 seconds never trips it.
- [Which deadline applies when](SPEC.md#timing-and-concurrency).

### Steps

1. Write "fill this buffer before this instant": before each read, set the timeout to the time that is left.
2. Give the whole handshake one deadline.
3. In transmission, wait for the first byte of a request under the idle timeout (or none), then give the rest one deadline.
4. Set a write timeout, and treat its expiry as the end of the connection.

### Check

```bash
cargo run -- serve --export disk=disk.img --timeout 2
```

```bash
time nc 127.0.0.1 10809 | xxd
```

Type nothing. The server closes after about two seconds.

```bash
cargo run -p draugr-harness -- 47 --bin /path/to/slab --stage timeouts
```

### Hints

<details>
<summary>Hint 1</summary>

[`set_read_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.set_read_timeout) rejects a zero `Duration` with an error, so check for "no time left" first. [`Instant::saturating_duration_since`](https://doc.rust-lang.org/std/time/struct.Instant.html#method.saturating_duration_since) never panics.

</details>

<details>
<summary>Hint 2</summary>

A timed-out read reports `WouldBlock` on some systems and `TimedOut` on others.

</details>

### Pitfalls

- The last read timeout you set stays on the socket. Reset it when you start waiting for something else.

### Go further

- Turn on TCP keepalive with the `socket2` crate, so that a vanished machine is noticed even with no idle timeout.

## Stage 16: Never serve one image twice (`locking`)

### Goal

A second server, or a second export of the same file, is refused when either could write (**R22**).

### Concepts

- Two servers writing one image, each with its own idea of what is on it, destroy file systems.
- **Advisory locks**: they stop only programs that ask. **Shared** locks can be held by many; an **exclusive** lock by one.

### Steps

1. After opening an image, try to lock it: exclusively if writable, shared if not.
2. Do not wait for the lock. Report that the image is in use and exit with status 1.
3. Keep the `File` open for as long as you serve it. Closing releases the lock.

### Check

With one server running:

```bash
cargo run -- serve --export disk=disk.img --port 10810
```

```text
slab: image disk.img is already in use
```

```bash
cargo run -p draugr-harness -- 47 --bin /path/to/slab --stage locking
```

### Hints

<details>
<summary>Hint 1</summary>

[`File::try_lock`](https://doc.rust-lang.org/std/fs/struct.File.html#method.try_lock) and `try_lock_shared`, stable since Rust 1.89. Their error type tells "someone has it" apart from "it went wrong".

</details>

### Pitfalls

- Do not assume another program locks the same way. QEMU, for one, uses a different kind of lock, so do not point it at an image file that `slab` is serving.

### Go further

- Is there still a way to reach one file under two names? Try a hard link, and see what the lock says.

## Stage 17: Configuration file and precedence (`config`)

### Goal

`--config` reads a TOML file; flags and environment variables override it (**R23**).

### Concepts

- [Configuration](SPEC.md#configuration): four sources, one order.
- `Option` as "this source said nothing", which is different from a default.

### Steps

1. Model the file with `serde`, rejecting unknown keys. An `[[export]]` table is an element of a list.
2. Keep the flags as `Option`s, without `clap` defaults, so that you can tell whether they were given.
3. Merge: flag or environment, else file, else default. Exports are replaced as a whole.
4. Validate file values and export names with the same rules as the flags.

### Check

Write `slab.toml` as in the [specification](SPEC.md#configuration), then:

```bash
cargo run -- serve --config slab.toml
```

```bash
cargo run -p draugr-harness -- 47 --bin /path/to/slab --stage config
```

### Hints

<details>
<summary>Hint 1</summary>

`#[serde(deny_unknown_fields)]`, `#[serde(default)]` and `#[serde(rename = "export")]` cover the shape. With the `env` feature, `clap` already merges flags and environment for you.

</details>

<details>
<summary>Hint 2</summary>

A `bool` flag cannot say "not given", but it does not need to: `--read-only` only ever adds restrictions.

</details>

### Pitfalls

- A `clap` `default_value` makes a flag look given and silently beats the file.

### Go further

- Add `--check-config`, which validates everything, opens nothing and exits.

## Stage 18: Stop cleanly (`shutdown`)

### Goal

On Ctrl-C or SIGTERM, `slab` answers what it has received, syncs every image and exits with status 0 (**R24**).

### Concepts

- **Drain**: stop taking new work, finish the old.
- Threads blocked in `accept` or `read` do not look at flags. Something has to wake them.

### Steps

1. Set a flag from the signal handler, and do the work elsewhere.
2. Make the accept loop notice the flag.
3. Keep a handle to every open connection, and shut down its **reading** side only. Replies must still go out.
4. Wait for all connections to finish. A half-received request is thrown away.
5. Sync every export, then return from `main`.

### Check

Start the server, connect with `nc 127.0.0.1 10809`, press Ctrl-C in the server's terminal:

```text
[2026-12-26T16:40:37Z INFO  slab] listening on 127.0.0.1:10809
[2026-12-26T16:40:38Z INFO  slab] stopped
```

`nc` ends too.

```bash
cargo run -p draugr-harness -- 47 --bin /path/to/slab
```

With no `--stage`, this runs everything.

### Hints

<details>
<summary>Hint 1</summary>

[`ctrlc::set_handler`](https://docs.rs/ctrlc/latest/ctrlc/fn.set_handler.html) and an `AtomicBool`. A listener set [non-blocking](https://doc.rust-lang.org/std/net/struct.TcpListener.html#method.set_nonblocking) can be polled; on some systems the accepted sockets inherit that setting, so set it back.

</details>

<details>
<summary>Hint 2</summary>

`Shutdown::Read` makes a blocked read return 0, which your session already treats as the end. If threads are scoped, leaving the scope is the waiting.

</details>

### Pitfalls

- `std::process::exit` skips destructors and kills threads in the middle of a write.
- A client that never reads its reply must not keep you from exiting. You already have the tool for that.

### Go further

- Answer requests that arrive during shutdown with `NBD_ESHUTDOWN` (108) instead of ignoring them, and see what `qemu-io` does.

## Done

Check the [acceptance criteria](SPEC.md#acceptance-criteria): unit tests for parsing and checks, an integration test that runs the server on port 0, and a clean `clippy`.

Then put your disk to work. `qemu-img convert -n` can copy any raw image onto an export. On a Linux machine of your own, with `nbd-client` and root, you can attach an export as `/dev/nbd0`, make a file system on it and mount it. Use a throwaway image and a throwaway virtual machine: a server bug at this level can hang the kernel's file system.
