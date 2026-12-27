# 45. BitTorrent client: guide

Sixteen stages. Stages 1 to 4 work on files, 5 and 6 talk to trackers, 7 to 14 download, stage 15 seeds and stage 16 finishes the program. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R18** refer to it.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new shoal
```

```bash
cd shoal
```

Add these dependencies to `Cargo.toml`:

```toml
[dependencies]
anyhow = "1.0.105"
clap = { version = "4.6.10", features = ["derive", "env"] }
ctrlc = { version = "3.5.4", features = ["termination"] }
env_logger = "0.11.13"
getrandom = "0.4.4"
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
| [`sha1`](https://docs.rs/sha1) | Piece and info hashes. Writing SHA-1 is not the lesson |
| [`getrandom`](https://docs.rs/getrandom) | Peer ids and transaction ids |
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | The configuration file (stage 16) |
| [`ctrlc`](https://docs.rs/ctrlc) | Running your code on Ctrl-C (stage 16) |

There is no bencode, BitTorrent or HTTP crate. That is what you are writing.

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs       parse arguments, set up logging, call the library, choose the exit code
  lib.rs        declares the modules and the error type
  bencode.rs    the decoder, the encoder and the printer
  meta.rs       torrent files: reading, checking, creating
  storage.rs    from pieces to files and back
  tracker.rs    HTTP and UDP announces
  wire.rs       handshakes and messages
  download.rs   the swarm: peers, pieces, requests
  seed.rs       accepting peers and serving them
  config.rs     settings, the configuration file and precedence
```

To run the harness, stay in the Draugr repository and point it at your binary:

```bash
cargo run -p draugr-harness -- 45 --bin /path/to/shoal/target/debug/shoal --stage bencode
```

`--stage` runs every stage up to and including the one named, so earlier work stays checked. Run `cargo build` in your project first.

Run these in your project as you go, not only at the end:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

## Stage 1: Decode bencoding (`bencode`)

### Goal

`shoal decode FILE` prints any bencoded value and rejects everything else (**R1** to **R3**).

### Concepts

- **Prefix-driven parsing.** The first byte of a value says which of the four types it is. See [Bencoding](SPEC.md#bencoding).
- **Bytes, not strings.** Hashes and addresses live in bencoded strings. `String` is the wrong type.
- **Canonical form.** One value, one encoding. Stage 2 depends on it.

### Steps

1. Define the command line with `clap` derive, with `decode` as the first subcommand.
2. Read the file with a size cap. [`Read::take`](https://doc.rust-lang.org/std/io/trait.Read.html#method.take) stops you before a huge file is in memory.
3. Define the type, then a parser that keeps the input and a position in it.

   ```rust,ignore
   pub enum Value {
       Int(i64),
       Bytes(Vec<u8>),
       List(Vec<Value>),
       Dict(BTreeMap<Vec<u8>, Value>),
   }

   pub fn decode(input: &[u8]) -> Result<Value, BencodeError> {
       todo!()
   }
   ```

4. Pass the nesting depth down as you recurse.
5. Write the printer. A [`BTreeMap`](https://doc.rust-lang.org/std/collections/struct.BTreeMap.html) already iterates its keys in raw byte order.

### Check

```bash
printf 'd3:cow3:moo4:spaml1:a1:bee' > x && shoal decode x
```

```text
{"cow": "moo", "spam": ["a", "b"]}
```

Run the harness with `--stage bencode`.

### Hints

<details>
<summary>Hint 1</summary>

Integers and string lengths are the same job: digits up to a terminator. Write it once. Check the shape of the digits yourself (empty, leading zero, `-0`, a `+`), because [`str::parse`](https://doc.rust-lang.org/std/primitive.str.html#method.parse) accepts more than bencoding does.
</details>

<details>
<summary>Hint 2</summary>

A length of `99999999999` is a claim. Compare it with what is left before allocating anything, and take the slice with [`get`](https://doc.rust-lang.org/std/primitive.slice.html#method.get), not `[..]`.
</details>

### Pitfalls

- A million `l`s recursing until the stack overflows.
- Accepting `i1ei2e`: check that you consumed everything.

### Go further

- Write property-like unit tests: anything your encoder produces (stage 3) decodes to what you started with.

## Stage 2: Read a torrent file (`torrent`)

### Goal

`shoal info` describes single- and multi-file torrents, with the right info hash (**R4** to **R7**).

### Concepts

- **The info hash** names the content. See [Torrent files](SPEC.md#torrent-files).
- **Parse, don't validate.** Turn the loose `Value` tree into a `Torrent` struct once. After that, no code can meet a missing key.
- **Path traversal.** A name from a stranger is not a path until you have checked it.

### Steps

1. Make your decoder able to tell you **where** the `info` value starts and ends in the input. Hash that slice.
2. Define a `Torrent` with what the program needs: name, announce, info hash, piece length, the hashes as `[u8; 20]`s, the files with their paths and lengths, and the total size.
3. Check every rule in the specification. Do the arithmetic with [`checked_add`](https://doc.rust-lang.org/std/primitive.u64.html#method.checked_add) and [`div_ceil`](https://doc.rust-lang.org/std/primitive.u64.html#method.div_ceil).
4. Give the struct a method for the size of piece `i`. The last one is special, and you will ask this everywhere.

### Check

```bash
printf 'AAAAAAAABBBBBBBBCCCC' > note.txt
```

After stage 3 you can make its torrent yourself. Until then, the harness builds them: run it with `--stage torrent`.

### Hints

<details>
<summary>Hint 1</summary>

The parser knows its position before and after every value. At depth 0, when the key is `info`, remember both.
</details>

<details>
<summary>Hint 2</summary>

"No file's path may be a directory of another's": put all paths in a [`HashSet`](https://doc.rust-lang.org/std/collections/struct.HashSet.html), then ask for each proper prefix of each path whether it is in the set.
</details>

### Pitfalls

- Re-encoding `info` to hash it. It works until the day it does not.
- Trusting that `pieces` has the right number of hashes.

## Stage 3: Create a torrent file (`create`)

### Goal

`shoal create` turns a file or a directory into a torrent, the same bytes every time (**R8**).

### Concepts

- **The encoder** is the decoder backwards, and much shorter.
- **Pieces cross files.** Think of one long stream. See [Creating](SPEC.md#creating).

### Steps

1. Write the encoder for `Value`.
2. Walk the directory with [`std::fs::read_dir`](https://doc.rust-lang.org/std/fs/fn.read_dir.html). [`DirEntry::file_type`](https://doc.rust-lang.org/std/fs/struct.DirEntry.html#method.file_type) does not follow symbolic links, which is what you want. Sort afterwards: directory order is not defined.
3. Hash the content in pieces without holding more than one piece in memory.
4. Build the two dictionaries and write the file.

### Check

```bash
shoal create note.txt --output note.torrent --piece-length 16384 && shoal info note.torrent
```

`create` prints 40 hex digits, and `info` shows the same ones. Look at the raw file with `xxd note.torrent`. Run the harness with `--stage create`.

### Hints

<details>
<summary>Hint 1</summary>

Keep one buffer for the current piece. Read each file into what is left of it, and hash and clear it whenever it is full. Whatever remains at the end is the last piece.
</details>

### Pitfalls

- Sorting paths as joined strings: `a.txt` and `a/x` come out in the other order. Compare component lists.
- Naming the torrent `.` because the user typed `shoal create .`. [`canonicalize`](https://doc.rust-lang.org/std/fs/fn.canonicalize.html) first.

## Stage 4: Check data on disk (`verify`)

### Goal

`shoal verify` says which pieces are good (**R9**).

### Concepts

- **The mapping from (piece, offset) to (file, offset).** This is the heart of `storage.rs`, and `get` and `seed` both stand on it.

### Steps

1. Write a function that, given an offset in the content and a length, lists the file ranges it covers. Zero-length files cover nothing.
2. Build "read a block" on it, with [`Seek`](https://doc.rust-lang.org/std/io/trait.Seek.html) and [`read_exact`](https://doc.rust-lang.org/std/io/trait.Read.html#method.read_exact). "Write a piece" comes in stage 8 and uses the same ranges.

   ```rust,ignore
   pub fn read(&self, piece: usize, begin: usize, len: usize) -> std::io::Result<Vec<u8>> {
       todo!()
   }
   ```

3. A piece that cannot be read is a bad piece, not an error.
4. `verify` must not change anything on disk.

### Check

```bash
shoal verify note.torrent --dir .
```

```text
1/1 pieces ok
```

Change one byte of `note.txt` and run it again: `bad piece 0`, `0/1 pieces ok`, exit status 1. Run the harness with `--stage verify`.

### Hints

<details>
<summary>Hint 1</summary>

Walk the files keeping the offset at which each starts in the content. The overlap of `[file start, file end)` and `[wanted start, wanted end)` is the maximum of the starts to the minimum of the ends.
</details>

### Pitfalls

- Using `usize` for offsets in the content. Contents can be larger than 4 GiB.

## Stage 5: Ask an HTTP tracker for peers (`http`)

### Goal

`shoal peers` announces over HTTP and prints what comes back (**R10** to **R12**).

### Concepts

- **The tracker** knows who is in the swarm. See [HTTP tracker](SPEC.md#http-tracker).
- **Percent-encoding** binary data.
- **HTTP/1.0**, the small part of it: a status line, headers, a body.

### Steps

1. Split the URL into host, port and path by hand. Only this narrow form is needed.
2. Encode the two 20-byte values. Make your peer id here.
3. Connect with [`connect_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.connect_timeout), set both timeouts, send the request in one write.
4. Read the reply: head up to the blank line, then `Content-Length` bytes or up to the end. Cap the total.
5. Decode the body **without** the key-order rule, and handle both shapes of `peers`.

### Check

Play the tracker yourself. In one terminal:

```bash
printf 'HTTP/1.0 200 OK\r\nContent-Length: 31\r\n\r\nd8:intervali60e5:peers6:\177\0\0\1\32\342e' | nc -l 127.0.0.1 8765
```

In another:

```bash
shoal create note.txt --output t.torrent --tracker http://127.0.0.1:8765/announce && shoal peers t.torrent
```

The second prints `127.0.0.1:6882`, and the first shows your request. Run the harness with `--stage http`.

### Hints

<details>
<summary>Hint 1</summary>

[`ToSocketAddrs`](https://doc.rust-lang.org/std/net/trait.ToSocketAddrs.html) turns a host and port into addresses. Pick an IPv4 one.
</details>

<details>
<summary>Hint 2</summary>

[`chunks_exact`](https://doc.rust-lang.org/std/primitive.slice.html#method.chunks_exact) or [`as_chunks`](https://doc.rust-lang.org/std/primitive.slice.html#method.as_chunks) splits the compact string; check the remainder.
</details>

### Pitfalls

- Waiting for the server to close when it has already sent `Content-Length` bytes.
- Looking for the header name case-sensitively.
- Printing a tracker's failure text to the terminal with its control characters.

## Stage 6: Ask a UDP tracker for peers (`udp`)

### Goal

The same command works with `udp://` URLs (**R13** to **R15**).

### Concepts

- **Connect, then announce.** See [UDP tracker](SPEC.md#udp-tracker).
- **Transaction ids** are how you know a datagram answers *your* question.
- **Exponential backoff.**

### Steps

1. Write one function for "send this request and wait for its reply": it retransmits, filters and recognises errors. Both exchanges use it.
2. A connected [`UdpSocket`](https://doc.rust-lang.org/std/net/struct.UdpSocket.html#method.connect) only receives from the tracker.
3. Build the 98 bytes field by field, in order, with [`to_be_bytes`](https://doc.rust-lang.org/std/primitive.u64.html#method.to_be_bytes).
4. Keep a deadline for each attempt. A stray datagram must not restart the clock.

### Check

Run a fake tracker that shows the request and says nothing:

```bash
nc -u -l 127.0.0.1 8765 | xxd
```

In another terminal:

```bash
shoal create note.txt --output u.torrent --tracker udp://127.0.0.1:8765 && shoal peers u.torrent --tracker-timeout-ms 500
```

`xxd` shows 16 bytes four times (it prints a line when it has 16). The command gives up after 7.5 seconds with exit status 1. Run the harness with `--stage udp`.

### Hints

<details>
<summary>Hint 1</summary>

Before each `recv`, set the read timeout to what is left until the deadline. A timeout of zero is an error in `std`, so break out first.
</details>

### Pitfalls

- A new transaction id on retransmission: a late reply to the first copy is then thrown away.
- On Linux and macOS a connected socket can report "connection refused" from `recv`. That is not an answer; keep waiting.

## Stage 7: Handshake and show interest (`handshake`)

### Goal

`shoal get --peer` connects, shakes hands, and says `interested` when the peer has something (**R16**, **R17**, **R21**).

### Concepts

- **The handshake** and **length-prefixed messages.** See [Peer protocol](SPEC.md#peer-protocol).
- **Interest and choking.** Two flags in each direction. Both start "no".
- **One owner.** The program you are heading for has many peers but must make one set of decisions.

### Steps

1. In `wire.rs`, write the handshake and a function that reads one message from any [`Read`](https://doc.rust-lang.org/std/io/trait.Read.html), so you can test it on a byte slice.

   ```rust,ignore
   pub enum Message {
       Keepalive,
       Choke,
       Unchoke,
       Interested,
       NotInterested,
       Have(usize),
       Bitfield(Vec<u8>),
       Request { index: usize, begin: usize, length: usize },
       Piece { index: usize, begin: usize, data: Vec<u8> },
       Cancel { index: usize, begin: usize, length: usize },
       Unknown,
   }

   pub fn read_message(from: &mut impl std::io::Read, pieces: usize) -> std::io::Result<Message> {
       todo!()
   }
   ```

2. Decide your threading now; it is expensive to change. A design that works well: one **reader thread** per peer, which connects, shakes hands and then sends what it reads down a [`sync_channel`](https://doc.rust-lang.org/std/sync/mpsc/fn.sync_channel.html); and one **coordinator**, which owns all state, receives from that channel, and is the only one to write to peers. Give it a [`try_clone`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.try_clone) of each stream and a write timeout.
3. Use [`recv_timeout`](https://doc.rust-lang.org/std/sync/mpsc/struct.Receiver.html#method.recv_timeout) in the coordinator. Later stages need it to wake up and look at clocks.
4. Track per peer what it has, and whether you are interested. Send only on a change.
5. When nothing is connected, connecting or waiting to be tried, fail with `no peers left`.

### Check

Listen in one terminal:

```bash
nc -l 127.0.0.1 6882 | xxd
```

Then `shoal get note.torrent --dir out --peer 127.0.0.1:6882 --connect-timeout-ms 3000` shows your handshake in the first terminal and gives up after three seconds. Run the harness with `--stage handshake`.

### Hints

<details>
<summary>Hint 1</summary>

Read the peer's handshake in two parts: the 48 bytes you can check, then the id.
</details>

<details>
<summary>Hint 2</summary>

The channel carries more than messages: "peer 3 is connected, here is its stream" and "peer 3 is gone" are events too. One enum for all of them keeps the coordinator a single `match`.
</details>

<details>
<summary>Hint 3</summary>

A reader blocked in `read` does not notice that you no longer want it. [`shutdown`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.shutdown) on your clone of the stream wakes it.
</details>

### Pitfalls

- Leaving the handshake's read timeout on, so that a quiet peer is dropped later. Timeouts after the handshake belong to the coordinator.
- One `read` per message. Use [`read_exact`](https://doc.rust-lang.org/std/io/trait.Read.html#method.read_exact).

## Stage 8: Download from one peer (`download`)

### Goal

With one good peer, `get` fetches the whole content, verifies it and writes it (**R18**, **R19**).

### Concepts

- **Blocks and pipelining.** One request at a time wastes a round trip for each 16 KiB. See [Blocks](SPEC.md#blocks).
- **Block state.** Each block of a piece in progress is missing, asked for, or here.

### Steps

1. Create the directories and give every file its final length with [`set_len`](https://doc.rust-lang.org/std/fs/struct.File.html#method.set_len).
2. Keep a buffer and a list of block states for each piece in progress, and nothing for other pieces.
3. Write "fill this peer's pipeline": while it may be asked, choose a block and request it. For now, choose the lowest missing one. Stage 11 improves the choice.
4. On `piece`: was it asked for? Then store it. When the piece is full: hash, write, `have`.
5. When all pieces are good, send `not interested` and close.

### Check

You have no seeder of your own until stage 15, so the harness plays one: run it with `--stage download`. If you have another BitTorrent client, seeding a torrent from it on your own machine works too.

### Hints

<details>
<summary>Hint 1</summary>

The order of events after a `piece` is fixed by the specification: store, then `have` if complete, then interest and new requests. A single "look at every peer again" pass after each event gives you the last part for free.
</details>

<details>
<summary>Hint 2</summary>

Several requests can go in one buffer and one `write_all`.
</details>

### Pitfalls

- Taking every block to be 16384 bytes.
- Using `begin` from the wire as an index before checking that you asked for it.

## Stage 9: Survive a bad peer (`robust`)

### Goal

Nothing a peer sends can crash `get` or make it allocate without limit; bad peers are dropped and harmless oddities ignored (**R20**).

### Concepts

- **Check the length before you allocate.** See [Framing](SPEC.md#framing).
- **Unknown is not the same as broken.** Extensions depend on the difference.

### Steps

1. Go through [Messages](SPEC.md#messages) and [the error table](SPEC.md#error-and-edge-case-examples) row by row.
2. Check ids, lengths, indexes and spare bits in `wire.rs`; check "bitfield only first" where you know the history of the connection.
3. Make "drop this peer" one function that removes all trace of it. Every error path ends there.
4. Write unit tests for `read_message` with byte slices.

### Check

```bash
cargo test
```

and the harness with `--stage robust`.

### Hints

<details>
<summary>Hint 1</summary>

The spare bits are the low bits of the last byte. There are `8 * bytes - pieces` of them, and [`trailing_zeros`](https://doc.rust-lang.org/std/primitive.u8.html#method.trailing_zeros) tells you whether they are clear.
</details>

### Pitfalls

- Counting a keepalive as "the first message".
- An `unwrap` on a slice conversion, "because the length was checked". Return an error instead.

## Stage 10: Resume a download (`resume`)

### Goal

`get` keeps what is already good (**R22**).

### Concepts

- **The hashes are your journal.** No state file is needed: the data says what it is.

### Steps

1. Run your stage 4 check before connecting to anyone.
2. Start the swarm with those pieces marked done.
3. If nothing is missing, print the result and stop there.

### Check

Run the harness with `--stage resume`.

### Pitfalls

- Sizing files after checking them, so that a file that was too long stays too long.

## Stage 11: Many peers at once (`swarm`)

### Goal

`get` downloads from many peers together, asks for rare pieces first, finishes what it starts, and takes work back from peers that choke or leave (**R23**, **R24**).

### Concepts

- **Why rarest first:** a piece that only one peer holds disappears with that peer. See [Choosing blocks](SPEC.md#choosing-blocks).
- **Requests are promises that can be broken.** `choke` and disconnect break all of them.

### Steps

1. Respect `--max-peers`, keeping a queue of untried addresses.
2. Put the choice of block into one function of the state: given a peer, which block, if any? Rules 1 and 2 for now.

   ```rust,ignore
   /// The piece and block to ask this peer for next.
   fn choose(&self, peer: PeerId) -> Option<(usize, usize)> {
       todo!()
   }
   ```

3. Record **who** was asked for each block.
4. On `choke` and on disconnect, release that peer's blocks. A piece with nothing asked and nothing received is untouched again.
5. After any event, give every unchoked peer with room in its pipeline the chance to take the released work.
6. Send `have` to everyone, and `not interested` to peers that have nothing left for you.

### Check

Run the harness with `--stage swarm`. Unit-test `choose` with made-up states: it is the easiest way to get the rules right.

### Hints

<details>
<summary>Hint 1</summary>

Keep pieces in progress in a `BTreeMap`: "lowest index first" is then the iteration order.
</details>

<details>
<summary>Hint 2</summary>

Rarity is a count over connected peers, ties broken by index. A tuple given to [`min_by_key`](https://doc.rust-lang.org/std/iter/trait.Iterator.html#method.min_by_key) says both.
</details>

### Pitfalls

- Peer ids that are positions in a `Vec`: removing one renumbers the rest. Use a counter and a map.
- Writing to a peer while iterating the map of peers, then having to remove it on error. Collect the ids first.

## Stage 12: Bad data and silent peers (`recovery`)

### Goal

A corrupt piece is fetched again from someone else; a silent peer is dropped; a quiet connection is kept alive (**R25**, **R26**).

### Concepts

- **Trust is per piece.** A hash tells you the data is wrong, not which block.
- **Clocks without threads.** The coordinator wakes regularly and compares [`Instant`](https://doc.rust-lang.org/std/time/struct.Instant.html)s. See [Timing](SPEC.md#timing).

### Steps

1. Remember which peer supplied each block, and apply the rule in [Events](SPEC.md#events).
2. Note when each peer last sent a `piece`. Start the clock when its pipeline goes from empty to not empty.
3. Note when you last wrote to each peer.
4. After each event or wake-up, drop the late ones and greet the quiet ones.

### Check

Run the harness with `--stage recovery`.

### Pitfalls

- Looking at the clocks only when `recv_timeout` times out. A busy swarm then never does.
- Timing out a peer you have asked nothing of.

## Stage 13: Endgame (`endgame`)

### Goal

The last blocks do not wait for the slowest peer (**R27**).

### Concepts

- **The last-block problem.** When everything has been asked for, asking twice is cheap and waiting is not.

### Steps

1. Add rule 3 to your choice. A block's "who was asked" is now a set.
2. When a block arrives, send `cancel` to the others in the set, and take it out of their pipelines.

### Check

Run the harness with `--stage endgame`.

### Hints

<details>
<summary>Hint 1</summary>

The data a cancelled peer had already sent may still arrive. Stage 8's "was it asked for?" check takes care of it, if cancelling really removed the request.
</details>

### Pitfalls

- Asking the same peer twice for the same block.
- Entering endgame while some block has not been asked of anyone: rules 1 and 2 come first.

## Stage 14: Download through a tracker (`announce`)

### Goal

Without `--peer`, `get` finds peers itself, keeps looking, and tells the tracker when it starts, finishes and stops (**R28**).

### Concepts

- **The announce cycle.** See [Peers](SPEC.md#peers) and [Finishing](SPEC.md#finishing).
- **Do not block the decision maker.** A tracker can take minutes to answer over UDP.

### Steps

1. Announce on its own thread and send the result to the coordinator as one more event.
2. Feed new addresses into your queue, skipping the ones you have seen.
3. Keep the next announce time. While one is in flight, do not start another.
4. After the last piece, send `completed`, then `stopped`.
5. A torrent with no tracker, run without `--peer`, is an error unless there is nothing to fetch.

### Check

Run the harness with `--stage announce`.

### Pitfalls

- Deciding "no peers left" before the first reply has arrived.
- `left` computed from `downloaded`. After a resume they disagree.
- An interval of 0 from the tracker turning your loop into a flood.

## Stage 15: Seed to other peers (`seed`)

### Goal

`shoal seed` serves the content, a limited number of peers at a time, and `shoal get` can download from it (**R29** to **R32**).

### Concepts

- **The acceptor's side** of the handshake. See [The uploader](SPEC.md#the-uploader-seed).
- **Upload slots.** Serving everyone at once serves no one well.
- **Backpressure.** A peer can ask faster than it reads.

### Steps

1. Verify everything, then bind. Refuse incomplete data.
2. Accept with a connection limit. A [non-blocking listener](https://doc.rust-lang.org/std/net/struct.TcpListener.html#method.set_nonblocking), polled between events, lets stage 16 stop the loop.
3. Reuse your coordinator shape. Because `piece` messages are large, give each peer a **writer thread** fed by a bounded channel, and use [`try_send`](https://doc.rust-lang.org/std/sync/mpsc/struct.SyncSender.html#method.try_send) so that one slow reader cannot stall the rest.
4. Keep the unchoked set and the waiting queue ([`VecDeque`](https://doc.rust-lang.org/std/collections/struct.VecDeque.html)) together, with one function that fills free slots.
5. Check every request before reading a byte from disk.
6. Announce `started`, then on the interval, from a separate thread. Count the bytes you send for `uploaded`.

### Check

The whole loop, on your own machine. In one terminal:

```bash
mkdir -p share && head -c 5000000 /dev/urandom > share/blob && shoal create share/blob --output blob.torrent && shoal seed blob.torrent --dir share
```

In another:

```bash
shoal get blob.torrent --dir down --peer 127.0.0.1:6881 && cmp share/blob down/blob && echo identical
```

```text
downloaded blob: 5000000 bytes, 20 pieces
identical
```

Run the harness with `--stage seed`.

### Hints

<details>
<summary>Hint 1</summary>

`begin + length` comes from the network. Use [`checked_add`](https://doc.rust-lang.org/std/primitive.usize.html#method.checked_add).
</details>

<details>
<summary>Hint 2</summary>

The handshake reply and the bitfield can be queued together, so nothing else can get between them.
</details>

### Pitfalls

- A disconnected peer keeping its slot, or its place in the queue.
- A non-blocking listener whose accepted sockets are non-blocking too. That happens on some systems; set them back.

## Stage 16: Configuration, Ctrl-C and help (`finish`)

### Goal

Settings come from flags, environment and file in that order; Ctrl-C ends `get` and `seed` cleanly; help is complete (**R33** to **R35**).

### Concepts

- **Layered configuration.** See [Configuration](SPEC.md#configuration).
- **Signal handlers set a flag.** The main loop does the work.

### Steps

1. Keep every setting an `Option` until you have merged flag (clap handles the environment variable), file and default. Then check the ranges once.
2. Give the file's structs `#[serde(deny_unknown_fields)]`.
3. Make usage and configuration errors exit 2, and an interrupted download 130.
4. Install the [`ctrlc`](https://docs.rs/ctrlc) handler; let both coordinators look at an [`AtomicBool`](https://doc.rust-lang.org/std/sync/atomic/struct.AtomicBool.html) each time round.
5. On the way out, announce `stopped` with a short timeout and no retries, so that Ctrl-C does not hang on a dead tracker.
6. Read your `--help` output as a stranger would.

### Check

```bash
shoal get --help
```

Then run the whole harness, without `--stage`:

```bash
cargo run -p draugr-harness -- 45 --bin /path/to/shoal/target/debug/shoal
```

It ends with `All checks passed.`

### Hints

<details>
<summary>Hint 1</summary>

A `default_value` on a clap flag makes it impossible to tell whether the user set it, so the file can never win. Document the default in the help text instead.
</details>

<details>
<summary>Hint 2</summary>

To choose the exit code in `main`, give usage errors their own type and use [`anyhow::Error::downcast_ref`](https://docs.rs/anyhow/latest/anyhow/struct.Error.html#method.downcast_ref).
</details>

### Pitfalls

- `seed` waiting forever for a thread that is asleep until the next announce. Sleep in short steps.

### Go further

- Upload while downloading: send `bitfield` and `have`, serve requests, and listen on `--port`.
- Implement tit-for-tat: measure each peer's rate, re-choose every 10 seconds, add an optimistic unchoke.
- A live view with [`ratatui`](https://docs.rs/ratatui): a grid of pieces and a line per peer with its rate.
- Magnet links: the extension protocol ([BEP 10](https://www.bittorrent.org/beps/bep_0010.html)) and metadata exchange ([BEP 9](https://www.bittorrent.org/beps/bep_0009.html)).
- Several trackers ([BEP 12](https://www.bittorrent.org/beps/bep_0012.html)).
