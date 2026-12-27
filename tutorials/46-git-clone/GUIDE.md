# 46. Git clone client: guide

Twelve stages. Stages 1 to 3 teach your program what Git objects are, stages 4 and 5 talk to a server, stages 6 to 8 take apart packs, and stages 9 to 11 put it together into a clone that real `git` accepts. Stage 12 finishes the program. Each adds one behavior and leaves you with something that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R15** refer to it.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new sprig
```

```bash
cd sprig
```

Add these dependencies to `Cargo.toml`:

```toml
[dependencies]
anyhow = "1.0.105"
clap = { version = "4.6.10", features = ["derive", "env"] }
ctrlc = { version = "3.5.4", features = ["termination"] }
env_logger = "0.11.13"
flate2 = "1.1.11"
log = "0.4.35"
serde = { version = "1.0.230", features = ["derive"] }
sha1 = "0.11.0"
thiserror = "2.0.24"
toml = "1.2.3"
```

| Crate | Why |
|---|---|
| [`clap`](https://docs.rs/clap) | Command line parsing |
| [`thiserror`](https://docs.rs/thiserror), [`anyhow`](https://docs.rs/anyhow) | Library errors, and context in the binary |
| [`log`](https://docs.rs/log), [`env_logger`](https://docs.rs/env_logger) | Diagnostics on stderr |
| [`flate2`](https://docs.rs/flate2) | zlib compression. Writing DEFLATE is not what this tutorial teaches |
| [`sha1`](https://docs.rs/sha1) | Object ids and checksums |
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | The configuration file |
| [`ctrlc`](https://docs.rs/ctrlc) | Running your code on Ctrl-C (stage 12) |

There is no Git crate. `git2` and `gix` are what you are writing.

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs       parse arguments, set up logging, call the library, choose the exit code
  lib.rs        declares the modules
  config.rs     settings, the configuration file and precedence
  object.rs     object types, ids, trees, commits
  store.rs      .git/objects: read and write loose objects
  pktline.rs    reading and writing packet lines
  remote.rs     URLs, the advertisement, wants, side-band
  pack.rs       pack entries
  delta.rs      applying delta instructions
  refs.rs       ref names, refs, HEAD, config
  checkout.rs   working tree and index
```

To run the harness, stay in the Draugr repository and point it at your binary:

```bash
cargo run -p draugr-harness -- 46 --bin /path/to/sprig/target/debug/sprig --stage ids
```

`--stage` runs every stage up to and including the one named, so earlier work stays checked. Run `cargo build` in your project first.

Run these in your project as you go, not only at the end:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

Keep real `git` at hand. It is a perfect second opinion: whatever `sprig` prints or writes, `git` can produce the same or check it.

## Stage 1: Name an object (`ids`)

### Goal

`sprig init` makes an empty repository and `sprig hash-object` prints the same id as `git hash-object` (**R1**, **R2**).

### Concepts

- **Content addressing.** An object's name is computed from what it holds. Identical files are stored once, and damage is always detectable. See [Object ids](SPEC.md#object-ids).
- **The header is part of the name.** A blob and a tree with the same bytes have different ids.
- **Library and binary.** Set up the split and the error types now; retrofitting them is dull work.

### Steps

1. Define the whole command line from the [spec](SPEC.md#command-line) with `clap`'s derive. Commands you have not written yet can return an "unimplemented" error. Make the flags for every command global.
2. Make two small types you will use everywhere: an object id (20 bytes, printed as 40 hex digits, parsed from either case) and an object type.

   ```rust,ignore
   #[derive(Clone, Copy, PartialEq, Eq, Hash)]
   pub struct Oid(pub [u8; 20]);

   #[derive(Clone, Copy, PartialEq, Eq)]
   pub enum Kind { Commit, Tree, Blob, Tag }

   pub fn object_id(kind: Kind, contents: &[u8]) -> Oid {
       todo!()
   }
   ```

3. Implement `FromStr` and `Display` for both. `clap` can then parse them straight from arguments, and a bad one becomes exit 2 for free.
4. Write `init`. Ask yourself what should happen if `.git` is already there.
5. Write `hash-object` without `-w`.

### Check

```bash
printf 'hello\n' > hello.txt
sprig hash-object hello.txt
git hash-object hello.txt
```

Both print `ce013625030ba8dba906f756967f9e9ca394464a`.

### Hints

<details>
<summary>Hint 1</summary>

[`Digest::update`](https://docs.rs/sha1/latest/sha1/trait.Digest.html) can be called several times, so the header and the contents need not be joined into one buffer first.
</details>

<details>
<summary>Hint 2</summary>

[`create_dir`](https://doc.rust-lang.org/std/fs/fn.create_dir.html) fails if the directory exists, which `create_dir_all` does not. That difference is your "already exists" check, with no gap between asking and doing.
</details>

### Pitfalls

- Reading the file with `read_to_string` works until the first binary file.
- The length in the header is in bytes, in decimal.

### Go further

- Hash a large file without holding it all in memory. What do you need to know before the first `update`?

## Stage 2: Store and read loose objects (`loose`)

### Goal

`hash-object -w` stores a blob that `git cat-file` can read, and `sprig cat-file` reads blobs that `git` stored (**R3** to **R6**).

### Concepts

- **Loose objects** are one zlib stream per file. See [Loose objects](SPEC.md#loose-objects).
- **Atomic publication.** A half-written object has a full, trusted name. Write to a temporary file in the same directory, then rename.
- **Distrust your own disk.** Reading an object means verifying it.
- **Decompression bombs.** A few kilobytes of zlib can inflate to gigabytes. Never inflate without a limit.

### Steps

1. Make a `Store` type that holds the path of `.git`. Opening it fails when there is no repository.

   ```rust,ignore
   impl Store {
       pub fn contains(&self, oid: Oid) -> bool { todo!() }
       pub fn read(&self, oid: Oid) -> Result<(Kind, Vec<u8>), StoreError> { todo!() }
       pub fn write(&self, kind: Kind, contents: &[u8]) -> Result<Oid, StoreError> { todo!() }
   }
   ```

2. `write` compresses header and contents with a zlib **encoder**. Do nothing if the object is already there.
3. `read` inflates, splits at the first NUL, checks the header and the length, then computes the id again and compares.
4. Add the configuration type now, or at least `--max-object-bytes`, and pass the limit into the `Store`. Apply it while inflating, not afterwards.
5. Write the three forms of `cat-file` for blobs. Exactly one of `-t`, `-s`, `-p` is required: `clap` can express that with an argument group.

### Check

```bash
sprig init demo && cd demo
printf 'hello\n' > hello.txt
sprig hash-object -w hello.txt
git cat-file -p ce013625030ba8dba906f756967f9e9ca394464a
```

The last command prints `hello`.

### Hints

<details>
<summary>Hint 1</summary>

`flate2` has [`write::ZlibEncoder`](https://docs.rs/flate2/latest/flate2/write/struct.ZlibEncoder.html) and [`read::ZlibDecoder`](https://docs.rs/flate2/latest/flate2/read/struct.ZlibDecoder.html). Note **Zlib**, not Deflate or Gz: they differ only in a few bytes of wrapping, and Git will reject the others.
</details>

<details>
<summary>Hint 2</summary>

[`Read::take`](https://doc.rust-lang.org/std/io/trait.Read.html#method.take) caps any reader. Think about what you can learn from the header before you read the rest, and why reading "limit plus one" tells you more than reading "limit".
</details>

<details>
<summary>Hint 3</summary>

[`fs::rename`](https://doc.rust-lang.org/std/fs/fn.rename.html) within one file system replaces the target in one step. Two processes writing the same object must not share a temporary name.
</details>

### Pitfalls

- Forgetting to [`finish`](https://docs.rs/flate2/latest/flate2/write/struct.ZlibEncoder.html#method.finish) the encoder can leave a truncated stream, and dropping it hides the error.
- `println!` adds a newline that `cat-file -p` must not add. Write bytes to stdout with `write_all`.

### Go further

- Make the objects read-only on disk, as `git` does.

## Stage 3: Read trees, commits and tags (`trees`)

### Goal

`cat-file -p` shows a tree as a listing, matching `git cat-file -p` (**R7**).

### Concepts

- A repository is a **graph**: commits point to a tree and to parents, trees point to blobs and trees. See [Objects](SPEC.md#objects).
- **A binary format without lengths.** A tree entry ends where its fixed-size id ends. See [Trees](SPEC.md#trees).
- Names are **bytes**, not necessarily UTF-8.

### Steps

1. Write a tree parser that returns the entries, or says the tree is corrupt. You will use it again for checkout.

   ```rust,ignore
   pub struct TreeEntry {
       pub mode: u32,
       pub name: Vec<u8>,
       pub oid: Oid,
   }

   pub fn parse_tree(contents: &[u8]) -> Result<Vec<TreeEntry>, TreeError> {
       todo!()
   }
   ```

2. Parse the mode as octal and accept only the modes in the table.
3. Format the listing, escaping control bytes in names. Parse the whole tree before printing the first line.

### Check

In any of your Git repositories, get a tree id and compare:

```bash
git rev-parse 'HEAD^{tree}'
sprig cat-file -p <that id>
git cat-file -p <that id>
```

If `git` has packed the repository, `sprig` says `no such object`. Make a fresh one with `git init` and one commit.

### Hints

<details>
<summary>Hint 1</summary>

[`split_at_checked`](https://doc.rust-lang.org/std/primitive.slice.html#method.split_at_checked) and [`split_first_chunk`](https://doc.rust-lang.org/std/primitive.slice.html#method.split_first_chunk) return `None` instead of panicking when the input is short.
</details>

<details>
<summary>Hint 2</summary>

To keep a name as bytes all the way to the file system, look at [`OsStrExt::from_bytes`](https://doc.rust-lang.org/std/os/unix/ffi/trait.OsStrExt.html#tymethod.from_bytes).
</details>

### Pitfalls

- Directory mode is written `40000` in the object but printed `040000`.
- The id inside a tree is 20 raw bytes, not 40 characters.

### Go further

- Accept abbreviated ids in `cat-file`, and report ambiguous ones.

## Stage 4: List a remote repository (`ls-remote`)

### Goal

`sprig ls-remote git://...` prints what `git ls-remote` prints for your own server (**R8** to **R10**).

### Concepts

- **Packet lines.** A four-character length in front of each message. See [Packet lines](SPEC.md#packet-lines). Compare with the binary length prefixes of tutorial 07.
- **The advertisement**: the server speaks as soon as it knows what you want. See [The ref advertisement](SPEC.md#the-ref-advertisement).
- **`read_exact`** is the whole answer to partial reads here.

### Steps

1. Parse URLs into host, port, path, and the `host[:port]` text as written. Validate everything listed under [URLs](SPEC.md#urls). Unit test this: it is all edge cases.
2. Write packet line reading and writing, generic over [`Read`](https://doc.rust-lang.org/std/io/trait.Read.html) and [`Write`](https://doc.rust-lang.org/std/io/trait.Write.html), so that tests can use byte slices.

   ```rust,ignore
   pub enum Packet {
       Flush,
       Data(Vec<u8>),
   }

   pub fn read_packet(input: &mut impl Read) -> Result<Packet, ProtocolError> { todo!() }
   pub fn write_packet(output: &mut impl Write, payload: &[u8]) -> io::Result<()> { todo!() }
   ```

3. Connect, send the request, read packets up to the flush. Split the first line at its NUL into the ref and the capabilities.
4. Send a flush, close, print.

### Check

In the parent of a repository called `project`, start a server that only you can reach:

```bash
git daemon --reuseaddr --export-all --base-path=. --listen=127.0.0.1 --port=9418
```

In a second terminal:

```bash
sprig ls-remote git://127.0.0.1/project
git ls-remote git://127.0.0.1/project
```

The two outputs are identical. Stop the daemon with Ctrl-C.

### Hints

<details>
<summary>Hint 1</summary>

The four length characters are ASCII. [`u16::from_str_radix`](https://doc.rust-lang.org/std/primitive.u16.html#method.from_str_radix) parses them, but it also accepts a leading `+`. Check the characters first.
</details>

<details>
<summary>Hint 2</summary>

The lengths 0, 1 to 3, 4 and above are four different cases. Decide each one before reading the payload.
</details>

<details>
<summary>Hint 3</summary>

To see the raw bytes a real client and server exchange, run `GIT_TRACE_PACKET=1 git ls-remote ...`.
</details>

### Pitfalls

- The request packet has NULs inside and no newline.
- [`connect_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.connect_timeout) takes a resolved address. A name may resolve to several: try each, and prefer IPv4 here.

### Go further

- Add `--heads` and `--tags` filters.

## Stage 5: Survive a bad server (`hostile`)

### Goal

Every malformed, truncated or malicious advertisement produces one clear error, and a silent server cannot hang you (**R11** to **R14**).

### Concepts

- **The server is untrusted.** Ref names become paths. A ref called `refs/heads/../../config` would overwrite your configuration. See [Ref names](SPEC.md#ref-names).
- **Error types that carry meaning.** "Connection closed", "server said no" and "server sent nonsense" are different things to the person reading.

### Steps

1. Handle `ERR` packets and the empty repository.
2. Validate every ref name with a function of its own, and unit test it with the whole list of rules.
3. Set read and write timeouts from the configuration, and turn a timeout into the `timed out` message.
4. Turn an unexpected EOF into a protocol error. Cap the number of refs.

### Check

A server that says nothing, using `nc` in one terminal:

```bash
nc -l 127.0.0.1 9999
```

and in another:

```bash
sprig --timeout-ms 500 ls-remote git://127.0.0.1:9999/x
```

It prints your timeout message and exits 1. A repository that does not exist on your daemon gives a `remote error` if the daemon is started with `--informative-errors`.

### Hints

<details>
<summary>Hint 1</summary>

A read that times out returns `WouldBlock` on Unix and `TimedOut` on Windows. Check [`set_read_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.set_read_timeout).
</details>

<details>
<summary>Hint 2</summary>

Think of ref name validation as rules about the whole string plus rules about each piece between slashes. [`str::split`](https://doc.rust-lang.org/std/primitive.str.html#method.split) gives you the pieces, empty ones included.
</details>

### Pitfalls

- Printing refs as they arrive means a bad tenth ref leaves nine on stdout. Validate the whole advertisement first.

### Go further

- Compare your rules with `git check-ref-format`. What else does it refuse, and why?

## Stage 6: Unpack whole objects (`unpack`)

### Goal

`sprig unpack` stores every object of a pack that holds no deltas (**R15** to **R18**).

### Concepts

- **The pack layout** and the odd [entry header](SPEC.md#entry-header).
- **Where does entry 2 start?** The compressed length is not written anywhere. Only the decompressor knows where its stream ended, so it must take from your input exactly what it used, and not a byte more.
- **Verify, then act.** Check the whole file's checksum before trusting any of it.

### Steps

1. Check the signature, version and trailing checksum.
2. Write the entry header decoder, with unit tests for the examples in the spec. Refuse sizes that overflow or exceed the limit.
3. Inflate each entry through a buffered reader that lets you know your position afterwards. Require the inflated length to equal the declared size.
4. After the last entry, nothing but the checksum may remain.
5. Store each object and remember its line of output.

### Check

`git` makes test packs for you. In a small repository:

```bash
git rev-list --objects --all | git pack-objects --window=0 --stdout > /tmp/whole.pack
sprig init /tmp/target && cd /tmp/target && sprig unpack /tmp/whole.pack
```

`--window=0` turns deltas off. In the new directory, `git cat-file -p` shows any of the listed ids.

### Hints

<details>
<summary>Hint 1</summary>

Compare `flate2`'s [`read::ZlibDecoder`](https://docs.rs/flate2/latest/flate2/read/struct.ZlibDecoder.html) and [`bufread::ZlibDecoder`](https://docs.rs/flate2/latest/flate2/bufread/struct.ZlibDecoder.html). Their documentation differs on one important point about what is consumed.
</details>

<details>
<summary>Hint 2</summary>

`&[u8]` implements [`BufRead`](https://doc.rust-lang.org/std/io/trait.BufRead.html), and reading from it moves the slice forward. Your position is whatever is left.
</details>

<details>
<summary>Hint 3</summary>

A header may claim a size of exabytes. [`checked_shl`](https://doc.rust-lang.org/std/primitive.u64.html#method.checked_shl) only checks the shift amount, not lost bits. How many continuation bytes can a believable size have?
</details>

### Pitfalls

- `Vec::with_capacity(count)` with the count from the header is a crash waiting to be requested.
- A pack of zero objects is valid.

### Go further

- Report progress on stderr for large packs, at most a few times a second.

## Stage 7: Apply deltas by offset (`ofs-delta`)

### Goal

Packs made with the default settings, which use offset deltas, unpack correctly (**R19** to **R21**).

### Concepts

- **Delta compression**: store a new version as "copy these ranges of the old one, then add this". See [Delta instructions](SPEC.md#delta-instructions).
- **Three number encodings** live in this format. Name your three functions carefully and test each alone.
- **Chains** without recursion: if each object is stored as soon as it is built, a base is always finished before the next delta needs it.

### Steps

1. Write `apply` as a pure function, and unit test it before touching the pack code.

   ```rust,ignore
   pub fn apply(base: &[u8], delta: &[u8], max_size: u64) -> Result<Vec<u8>, DeltaError> {
       todo!()
   }
   ```

2. Decode the backwards distance.
3. Remember, for each entry, the offset where it started and the id of what it became. That map turns a distance into a base.
4. Check every size and range before using it.

### Check

```bash
git rev-list --objects --all | git pack-objects --delta-base-offset --stdout > /tmp/ofs.pack
```

Unpack it into a fresh repository, then ask `git` whether all is well:

```bash
git fsck --full --no-reflogs
```

It may report "dangling" commits, because there are no refs yet. It must not report anything missing or corrupt. Use a repository with some history: a file changed over several commits makes deltas. `git verify-pack -v` on a `.pack` in `.git/objects/pack` shows which entries are deltas.

### Hints

<details>
<summary>Hint 1</summary>

For a copy instruction, the seven low bits are seven independent questions: "is this byte present?". A loop over bit positions says this more clearly than seven `if`s.
</details>

<details>
<summary>Hint 2</summary>

[`slice::get`](https://doc.rust-lang.org/std/primitive.slice.html#method.get) with a range returns `None` out of bounds. Use [`checked_add`](https://doc.rust-lang.org/std/primitive.usize.html#method.checked_add) to make the range end.
</details>

<details>
<summary>Hint 3</summary>

If your offsets are right for small repositories and wrong for big ones, test the two and three byte distances from the spec.
</details>

### Pitfalls

- Missing bytes in a copy keep their place. Reading present bytes one after another into a number gets the wrong answer.
- A result that grows past the stated size should fail at once, not after a gigabyte.

### Go further

- Many deltas share a base. Add a small cache and measure the difference on a large pack.

## Stage 8: Apply deltas by name (`ref-delta`)

### Goal

Deltas that name their base by id resolve, wherever the base is (**R22**).

### Concepts

- **Deferred work.** An entry whose base is not there yet must wait. See [Ref delta](SPEC.md#ref-delta-the-base).
- **Termination.** A loop that retries waiting entries must stop when a pass makes no progress.
- An offset delta's base may itself be waiting.

### Steps

1. Split reading the pack from resolving it: first turn the file into a list of entries with their offsets, then resolve.
2. Resolve what you can; repeat with the rest.
3. Keep the output in pack order, whatever order you resolve in.
4. Report `missing base` when stuck.

### Check

Leave out the flag from stage 7 and `git pack-objects` writes ref deltas:

```bash
git rev-list --objects --all | git pack-objects --stdout > /tmp/ref.pack
```

Unpack and `git fsck` as before.

### Hints

<details>
<summary>Hint 1</summary>

You could rescan the whole waiting list until it stops shrinking. Or keep a map from "base I am waiting for" to the entries waiting on it, and wake them when it is stored. What does a hostile pack with 100,000 entries in reverse order cost each way?
</details>

<details>
<summary>Hint 2</summary>

[`HashMap::remove`](https://doc.rust-lang.org/std/collections/struct.HashMap.html#method.remove) hands you the whole list of waiters and forgets it in one step. A `Vec` used as a work list does the rest.
</details>

### Pitfalls

- Two deltas can each name the other's result. That is not progress either.

### Go further

- Real `git` accepts **thin packs** during fetch, whose bases are only on the receiver. Which part of your code already handles that?

## Stage 9: Fetch a repository (`fetch`)

### Goal

`sprig clone` creates a `.git` with all objects and refs, so that `git log` works in it. No files are checked out yet (**R17**, **R23** to **R29**).

### Concepts

- **Wants and done.** See [Wants](SPEC.md#wants). Capabilities are a negotiation: ask only for what was offered.
- **Multiplexing.** One TCP stream, three logical channels. See [The response](SPEC.md#the-response). Your pack reader should not know about channels.
- **Remote tracking refs**: why `refs/remotes/origin/main` and `refs/heads/main` are both written.

### Steps

1. Factor the advertisement code so that `ls-remote` and `clone` share it, returning the open connection too.
2. Send the wants.
3. Write a type that wraps the connection and implements [`Read`](https://doc.rust-lang.org/std/io/trait.Read.html), yielding only channel 1. Progress goes to stderr and channel 3 becomes an error. Without side-band the connection itself is the reader.

   ```rust,ignore
   pub struct SideBand<R: Read> {
       // the source, and the unread part of the current packet
   }

   impl<R: Read> Read for SideBand<R> {
       fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
           todo!()
       }
   }
   ```

4. Copy the pack to a temporary file inside the new `.git`, counting bytes against `--max-pack-bytes`. Then unpack it with what you built, and delete it.
5. Choose the default branch, write refs, `HEAD` and `config`.

### Check

```bash
sprig clone git://127.0.0.1/project copy
cd copy
git fsck
git log --oneline | head
git branch -a
```

`git status` will say every file is deleted. The next two stages fix that.

### Hints

<details>
<summary>Hint 1</summary>

A `Read` implementation may return fewer bytes than asked for. So hand out what is left of the current packet, and fetch another only when it is used up. What must `Ok(0)` mean, and what must it never mean?
</details>

<details>
<summary>Hint 2</summary>

Your own errors can travel inside an [`io::Error`](https://doc.rust-lang.org/std/io/struct.Error.html#method.other) and be taken out again with [`downcast`](https://doc.rust-lang.org/std/io/struct.Error.html#method.downcast).
</details>

<details>
<summary>Hint 3</summary>

A ref name such as `refs/tags/release/1.0` needs its parent directories.
</details>

### Pitfalls

- Printing progress byte for byte hands the server your terminal. Filter it.
- Progress is not line aligned: a line can arrive in two packets. Where does `remote: ` go?
- A flush ends the data. Do not wait for the server to close as well.

### Go further

- Write a real `.idx` for the pack and keep the pack, as `git` does.

## Stage 10: Check out the files (`checkout`)

### Goal

The clone has a working tree with the right contents, executable bits and links, and a hostile tree cannot write outside it (**R28**, **R30** to **R32**).

### Concepts

- **The classic clone attacks**: a name of `..`, a `.git` directory inside a tree that plants a hook, and a symbolic link followed by a directory of the same name. See [Checkout](SPEC.md#checkout).
- **Validate before writing**, and create files in a way that refuses to follow or replace what is there.

### Steps

1. Read `HEAD`'s commit and take the id on its first line.
2. Walk the tree. For each tree, check **all** its names before writing **any** of its entries.
3. Create files, links and directories by mode. Limit the depth.
4. On any error, remove what you created (stage 12 makes this thorough; the `unsafe path` checks already need it).

### Check

```bash
ls -la copy
cd copy && git diff HEAD --stat
```

`git diff HEAD` compares the tree of the commit with your files. It needs the index to be useful, so before stage 11 expect it to list deletions; compare a few files by hand, or `diff -r` against the source repository.

### Hints

<details>
<summary>Hint 1</summary>

[`OpenOptions::create_new`](https://doc.rust-lang.org/std/fs/struct.OpenOptions.html#method.create_new) fails on anything that exists, links included. [`OpenOptionsExt::mode`](https://doc.rust-lang.org/std/os/unix/fs/trait.OpenOptionsExt.html#tymethod.mode) sets the permission bits at creation, filtered by the user's umask, which is what you want.
</details>

<details>
<summary>Hint 2</summary>

[`std::os::unix::fs::symlink`](https://doc.rust-lang.org/std/os/unix/fs/fn.symlink.html) takes the target as any path, including one that does not exist.
</details>

<details>
<summary>Hint 3</summary>

A [`HashSet`](https://doc.rust-lang.org/std/collections/struct.HashSet.html) of lowercased names finds both kinds of duplicate.
</details>

### Pitfalls

- [`Path::join`](https://doc.rust-lang.org/std/path/struct.Path.html#method.join) with an absolute component replaces the whole path. Your name checks are what protect you.
- `fs::metadata` follows links; [`fs::symlink_metadata`](https://doc.rust-lang.org/std/fs/fn.symlink_metadata.html) does not.

### Go further

- macOS also ignores some invisible Unicode characters in file names. Read about `core.protectHFS`.

## Stage 11: Write the index (`index`)

### Goal

`git status` in your clone reports a clean working tree (**R33**, **R34**).

### Concepts

- The **index** is Git's cache of what each file looked like when it was last written. See [The index](SPEC.md#the-index).
- **Stat data.** Matching timestamps and inode let Git skip reading a file.

### Steps

1. Have the checkout return one record for each file: path, mode, id and size.
2. Sort by path bytes.
3. Serialize into a `Vec`, using [`to_be_bytes`](https://doc.rust-lang.org/std/primitive.u32.html#method.to_be_bytes), then append its SHA-1.
4. Fill the stat fields from the metadata.

### Check

```bash
cd copy
git status
git ls-files --stage | head
git ls-files --debug | head
```

`git status` says `nothing to commit, working tree clean`. `--debug` shows the stat fields you wrote.

### Hints

<details>
<summary>Hint 1</summary>

[`std::os::unix::fs::MetadataExt`](https://doc.rust-lang.org/std/os/unix/fs/trait.MetadataExt.html) has every field the index asks for.
</details>

<details>
<summary>Hint 2</summary>

Write the padding rule as arithmetic on the entry's length, then test it for path lengths that land just before, on and just after a multiple of 8.
</details>

<details>
<summary>Hint 3</summary>

If `git` says `bad signature` or `index file corrupt`, `xxd .git/index` next to one that `git add` made in the source repository.
</details>

### Pitfalls

- Sorting `Path`s compares component by component. Git compares bytes, where `a.c` comes before `a/z`.
- The stat data of a link is the link's, not the target's.

### Go further

- Write `sprig status`: compare the index with the working tree.

## Stage 12: Clean up, configure, stop politely (`finish`)

### Goal

A failed or interrupted clone leaves nothing behind, and every setting can come from a flag, the environment or a file (**R35** to **R39**).

### Concepts

- **All or nothing.** Half a repository is worse than none.
- **`process::exit` skips destructors.** So does the default action of Ctrl-C.
- **Precedence**: merge `Option`s, then validate once.

### Steps

1. Give the clone one place that knows what it created and undoes it unless told the clone succeeded. A guard with [`Drop`](https://doc.rust-lang.org/std/ops/trait.Drop.html) fits.
2. Decide what "undo" means for a directory that was already there.
3. Handle Ctrl-C. The main thread may be blocked in a read, so think about which thread does the cleaning and how the two avoid racing.
4. Finish the configuration: file, environment, flags, ranges, unknown keys.
5. Read your `--help` as a stranger would. Run `clippy`, and search your code for `unwrap` and for `[` indexing on server data.

### Check

```bash
sprig clone git://127.0.0.1:9999/x gone
```

against the silent `nc` from stage 5; press Ctrl-C. `echo $?` prints 130 and `gone` does not exist. Then run the whole harness:

```bash
cargo run -p draugr-harness -- 46 --bin /path/to/sprig/target/debug/sprig
```

### Hints

<details>
<summary>Hint 1</summary>

`ctrlc` runs your closure on a separate thread. One simple design: the closure and the guard share an `Arc<Mutex<...>>` describing what to remove; whoever takes it does the removing. Then the handler ends the process.
</details>

<details>
<summary>Hint 2</summary>

`clap`'s `env` feature gives flags over environment for free. Make the field an `Option`, so that the file and the default can be applied after.
</details>

### Pitfalls

- Removing a directory you did not create destroys someone's data. Record what you made, not what you assume.
- The interrupt handler must not remove a clone that has just succeeded.

### Go further

- **Protocol version 2**: add `\0version=2\0` to the request, and use `ls-refs` and `fetch`.
- **Smart HTTP**: the same packet lines, carried by the HTTP client from tutorial 14.
- **`sprig fetch`**: send `have` lines and learn what negotiation is for.
