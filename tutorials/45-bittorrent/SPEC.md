# 45. BitTorrent client: specification

## Scope

You build one program, `shoal`, a **BitTorrent** client. In BitTorrent a file is cut into **pieces**, each with a known SHA-1 hash, and every **peer** (a participant in the transfer) fetches pieces from other peers and serves the ones it has. A group of peers sharing the same content is a **swarm**. A **tracker** is a server that tells peers about each other. A **torrent file** (`.torrent`) describes the content and names the tracker.

`shoal` can:

- make a torrent file (`create`) and describe one (`decode`, `info`),
- check data on disk against it (`verify`),
- ask a tracker for peers (`peers`), over HTTP or UDP,
- download from many peers at once (`get`),
- serve content to other peers (`seed`).

The documents behind this are [BEP 3](https://www.bittorrent.org/beps/bep_0003.html) (metainfo, HTTP tracker, peer protocol), [BEP 15](https://www.bittorrent.org/beps/bep_0015.html) (UDP tracker), [BEP 23](https://www.bittorrent.org/beps/bep_0023.html) (compact peer lists) and [BEP 20](https://www.bittorrent.org/beps/bep_0020.html) (peer ids). A BEP is a BitTorrent Enhancement Proposal. You do not need to open any of them to do the tutorial.

**Left out:**

- **Trackerless operation**: the DHT, peer exchange, magnet links and the extension protocol.
- **BitTorrent v2** (SHA-256 piece trees), **uTP**, encryption, web seeds.
- **IPv6**, HTTPS trackers, `announce-list`, scrape.
- **Uploading while downloading.** `get` never unchokes anyone, and does not listen. Real clients do both, and BEP 3 expects it. Use `seed` when the download is done.
- **The tit-for-tat choking algorithm.** `seed` hands out upload slots in order of request. BEP 3 instead favours the peers that give the most back, which needs rate measurement.
- **A tracker.** `shoal` is only ever its client.

The BEPs define what goes over the network. The command line, output, configuration, limits and every choice where the BEPs leave room (piece order above all) are this tutorial's own rules, so that behavior can be checked byte for byte.

> Share only files you have the right to share, and test on your own machine. `shoal seed` listens on `127.0.0.1` unless you say otherwise.

## Command line

```text
shoal decode <FILE>
shoal info   <TORRENT>
shoal create <PATH> --output <FILE> [--tracker <URL>] [--piece-length <BYTES>]
shoal verify <TORRENT> [--dir <DIR>] [--config <FILE>]
shoal peers  <TORRENT> [--port <PORT>] [--tracker-timeout-ms <MS>] [--tracker-retries <N>]
             [--config <FILE>]
shoal get    <TORRENT> [--dir <DIR>] [--peer <HOST:PORT>]... [--port <PORT>]
             [--max-peers <N>] [--pipeline <N>] [--connect-timeout-ms <MS>]
             [--request-timeout-ms <MS>] [--keepalive-ms <MS>]
             [--tracker-timeout-ms <MS>] [--tracker-retries <N>] [--config <FILE>]
shoal seed   <TORRENT> [--dir <DIR>] [--host <IP>] [--port <PORT>] [--upload-slots <N>]
             [--max-peers <N>] [--idle-timeout-ms <MS>] [--keepalive-ms <MS>]
             [--tracker-timeout-ms <MS>] [--tracker-retries <N>] [--config <FILE>]
shoal --help | --version
```

| Flag | Commands | Environment variable | Default | Allowed |
|---|---|---|---|---|
| `--dir` | `verify`, `get`, `seed` | `SHOAL_DIR` | `.` | a directory |
| `--port` | `peers`, `get`, `seed` | `SHOAL_PORT` | `6881` | 1 to 65535 |
| `--host` | `seed` | `SHOAL_HOST` | `127.0.0.1` | an IPv4 address |
| `--config` | all with flags above | `SHOAL_CONFIG` | none | path to a TOML file |
| `--peer` | `get` | none | none | `HOST:PORT`, repeatable. If given, no tracker is used |
| `--max-peers` | `get`, `seed` | none | `30` | 1 to 200 |
| `--pipeline` | `get` | none | `5` | 1 to 64, requests outstanding per peer |
| `--upload-slots` | `seed` | none | `4` | 1 to 64 |
| `--connect-timeout-ms` | `get` | none | `10000` | 50 to 600000 |
| `--request-timeout-ms` | `get` | none | `30000` | 50 to 600000 |
| `--idle-timeout-ms` | `seed` | none | `180000` | 50 to 600000 |
| `--keepalive-ms` | `get`, `seed` | none | `120000` | 50 to 600000 |
| `--tracker-timeout-ms` | `peers`, `get`, `seed` | none | `15000` | 50 to 600000 |
| `--tracker-retries` | `peers`, `get`, `seed` | none | `3` | 0 to 8 |
| `--piece-length` | `create` | none | `262144` | a power of two from 16384 to 16777216 |

### Output

Standard output carries results only. Logs, progress and errors go to stderr.

**`decode`** prints the one bencoded value in the file on one line:

| Value | Printed as |
|---|---|
| integer | `42`, `-7` |
| byte string with every byte in `0x20` to `0x7E`, or empty | `"spam"`, with `"` and `\` escaped by a `\` |
| any other byte string | `0x` then two lowercase hex digits per byte |
| list | `[1, "a"]`, empty `[]` |
| dictionary | `{"a": 1, "b": []}`, empty `{}`, keys printed like strings |

**`info`** prints these lines. The `tracker` line is absent when the torrent has no `announce`. A file line is two spaces, the size in bytes, two spaces and the path with `/` between its components; the path begins with `name`.

```text
name: note.txt
info hash: d3e840bb16b7ddc7f4163f4463ea527c024610ef
piece length: 8
pieces: 3
size: 20
tracker: http://127.0.0.1:8000/announce
files:
  20  note.txt
```

Control characters in names and URLs are printed as `?`.

**`create`** writes the torrent file and prints its info hash on one line.

**`verify`** prints `bad piece <index>` for each piece that is missing or wrong, in index order, then `<good>/<total> pieces ok`. It exits 0 only if all are good.

**`peers`** announces once, with `event=started`, `uploaded` and `downloaded` 0 and `left` the total size, and prints one `<ip>:<port>` per line, in the tracker's order, without duplicates. It does not look at any data on disk.

**`get`** prints one line on success, after all data is on disk:

```text
downloaded note.txt: 20 bytes, 3 pieces
```

**`seed`** prints nothing on stdout.

### Logs

`seed` logs `listening on <address>:<port>` at `info` once the socket is bound. `get` logs `resuming: <n> of <total> pieces present` at `info` when it starts with some pieces already good. `RUST_LOG` controls logging; without it the level is `info`.

## Configuration

`--config` names a TOML file. All tables and keys are optional. Unknown keys are errors.

```toml
[tracker]
timeout_ms = 15000
retries = 3

[get]
dir = "downloads"
port = 6881
max_peers = 30
pipeline = 5
connect_timeout_ms = 10000
request_timeout_ms = 30000
keepalive_ms = 120000

[seed]
dir = "downloads"
host = "127.0.0.1"
port = 6881
max_peers = 30
upload_slots = 4
idle_timeout_ms = 180000
keepalive_ms = 120000
```

`verify` uses `dir` from `[get]`. `peers` uses `port` from `[get]`. A relative `dir` is relative to the current directory. **Precedence:** flag, then environment variable, then file, then default. The merged values must be in the allowed ranges.

## Bencoding

Torrent files and HTTP tracker replies are **bencoded**. There are four types:

```text
value      = integer / string / list / dictionary
integer    = "i" ( "0" / [ "-" ] nonzero *DIGIT ) "e"
string     = length ":" <length bytes, any values>
length     = "0" / nonzero *DIGIT
list       = "l" *value "e"
dictionary = "d" *( string value ) "e"
```

| Value | Encoding |
|---|---|
| the integer 42 | `i42e` |
| the integer -7 | `i-7e` |
| the bytes `spam` | `4:spam` |
| empty string | `0:` |
| list of `spam` and 3 | `l4:spami3ee` |
| dictionary `cow` to `moo`, `eggs` to 5 | `d3:cow3:moo4:eggsi5ee` |

A string is bytes, not text: it may hold any value, zero included.

**Canonical form.** Each value has exactly one valid encoding: no leading zeros in integers or lengths, no `-0`, and dictionary keys sorted as raw bytes with no key twice. `shoal` rejects anything else in `decode` and in torrent files. Tracker replies are decoded the same way except that keys may come in any order.

**Limits:** integers must fit in a signed 64-bit integer; lists and dictionaries nest at most 32 deep; the input holds one value and nothing after it.

## Torrent files

A torrent file is a dictionary:

| Key | Type | Meaning |
|---|---|---|
| `announce` | string | Tracker URL. Optional here |
| `info` | dictionary | The content, below |

The `info` dictionary:

| Key | Type | Meaning |
|---|---|---|
| `name` | string | File name, or the directory name for several files |
| `piece length` | integer | Bytes per piece, 1 to 16777216 |
| `pieces` | string | The SHA-1 of every piece in order, 20 bytes each |
| `length` | integer | Single file only: its size |
| `files` | list | Several files only: dictionaries with `length` (integer) and `path` (list of strings, directories then file name) |

Other keys, at either level, are ignored. Exactly one of `length` and `files` is present.

- The **total size** is `length`, or the sum of the file lengths. It must be at least 1.
- The content is **the files joined end to end** in the order listed, then cut into pieces. A piece can therefore span several files. All pieces have `piece length` bytes except the last, which has the rest.
- The number of hashes in `pieces` must be the total size divided by `piece length`, rounded up.
- A file of length 0 is allowed inside `files` and is created empty.

**The info hash** identifies the content to trackers and peers. It is the SHA-1 of the bytes of the `info` value **exactly as they appear in the file**, from its `d` to its matching `e`. Do not decode and re-encode to compute it.

**Path safety.** A torrent file comes from a stranger. `name` and every `path` component must be non-empty UTF-8, must not be `.` or `..`, and must not contain `/`, `\` or a zero byte. `path` has at least one component. No two files may have the same path, and no file's path may be a directory of another's. A torrent that breaks any rule is rejected before anything is created.

The torrent file is at most 10 MiB and holds at most 1,000,000 pieces and 10,000 files.

### Where data lives

A single file is at `<dir>/<name>`. Several files are at `<dir>/<name>/<path...>`. Missing directories are created by `get`.

### Creating

`create` takes a regular file or a directory. From a directory it takes all regular files below it, hidden ones included, sorted by their path components compared as bytes; symbolic links are skipped with a warning. The result holds `announce` (only with `--tracker`), and `info` with `name` (the last component of the path), `piece length`, `pieces`, and `length` or `files`. It is canonical bencoding with no other keys, so the same input always gives the same file. A directory with no data is an error.

The file in the example above has this content, with `piece length` 8:

```text
AAAAAAAABBBBBBBBCCCC
```

```text
d4:infod6:lengthi20e4:name8:note.txt12:piece lengthi8e6:pieces60:<60 bytes>ee
```

and the 60 bytes are the three piece hashes:

```text
piece 0: c0 85 98 94 5e 56 6e 4e 53 cf 36 54 c9 22 fa 98 00 3b f2 f9
piece 1: 50 56 0a d0 47 95 9d 8e 3f 41 07 79 22 0c d9 87 f0 28 5a aa
piece 2: 56 90 0f b1 d3 37 cf 72 37 ff 76 62 76 b9 c1 e8 ce 50 74 27
```

Its info hash is `d3e840bb16b7ddc7f4163f4463ea527c024610ef`. This torrent is used in the examples that follow.

## Peer ids

Every run of `shoal` picks a random 20-byte **peer id**: the 8 bytes `-SH0100-` (client `SH`, version `0100`) and 12 random bytes. One run uses one id everywhere.

## HTTP tracker

For an `announce` URL beginning `http://`, `shoal` connects over TCP to the URL's host and port (80 if none) and sends:

```text
GET <path>?<query> HTTP/1.0\r\n
Host: <host>:<port>\r\n
\r\n
```

`<path>` is the URL's path, `/` if empty. If the URL already has a query, the parameters are appended with `&`. HTTP/1.0 means that the reply cannot be chunked. `Host` always carries the port.

### Parameters

In this order:

| Name | Value |
|---|---|
| `info_hash` | the 20 raw bytes, percent-encoded |
| `peer_id` | the 20 raw bytes, percent-encoded |
| `port` | the `--port` value |
| `uploaded` | bytes of piece data sent so far |
| `downloaded` | bytes of verified pieces fetched by this run |
| `left` | total size minus the bytes of verified pieces on disk |
| `compact` | `1` |
| `event` | `started`, `completed` or `stopped`; the parameter is absent otherwise |

**Percent-encoding:** the bytes `A-Z a-z 0-9 - . _ ~` are written as themselves. Every other byte is `%` and two **uppercase** hex digits. For the info hash above:

```text
info_hash=%D3%E8%40%BB%16%B7%DD%C7%F4%16%3FDc%EAR%7C%02F%10%EF
```

### Reply

The status must be 200. The body is read to the length given by `Content-Length`, or else until the connection closes, and is at most 1 MiB. It is a bencoded dictionary:

| Key | Meaning |
|---|---|
| `failure reason` | a string. The announce failed; show it. Other keys do not matter |
| `interval` | seconds to wait before the next regular announce |
| `peers` | either a **compact** string of 6 bytes per peer (4 of IPv4 address, 2 of port, big-endian) or a list of dictionaries with `ip` (string) and `port` (integer) |

Both forms of `peers` must work. A compact string whose length is not a multiple of 6 is an error. Peers with port 0, or with a list-form `ip` that is not an IPv4 address, are skipped. Unknown keys are ignored.

### Example

```text
C: GET /announce?info_hash=%D3%E8%40%BB%16%B7%DD%C7%F4%16%3FDc%EAR%7C%02F%10%EF&peer_id=-SH0100-a1b2c3d4e5f6&port=6881&uploaded=0&downloaded=0&left=20&compact=1&event=started HTTP/1.0\r\n
C: Host: 127.0.0.1:8000\r\n
C: \r\n
S: HTTP/1.0 200 OK\r\n
S: Content-Length: 33\r\n
S: \r\n
S: d8:intervali1800e5:peers6:
S: <7f 00 00 01 1a e2>
S: e
```

The six bytes are `127.0.0.1` port `6882`. A failure reply:

```text
S: d14:failure reason15:unknown torrente
```

gives an error on stderr that contains `unknown torrent`, and exit status 1.

## UDP tracker

For an `announce` URL beginning `udp://`, `shoal` speaks BEP 15 to its host and port (the port is required; a path is ignored). Every integer is big-endian. Two exchanges happen: **connect**, which gives a **connection id** and proves that you can receive at your source address, then **announce**.

Each request carries a fresh random **transaction id**. A reply is accepted only if it comes from the tracker's address, is long enough, has the transaction id of the request and has a known action. Anything else is ignored, and the wait goes on. Replies longer than described are accepted and the rest ignored.

### Connect

Request, 16 bytes:

| Offset | Size | Field | Value |
|---|---|---|---|
| 0 | 8 | protocol id | `0x0000041727101980` |
| 8 | 4 | action | 0 |
| 12 | 4 | transaction id | random |

Reply, at least 16 bytes:

| Offset | Size | Field |
|---|---|---|
| 0 | 4 | action, 0 |
| 4 | 4 | transaction id |
| 8 | 8 | connection id |

```text
C: 00 00 04 17 27 10 19 80   protocol id
   00 00 00 00               action: connect
   5a 11 c3 07               transaction id
S: 00 00 00 00               action: connect
   5a 11 c3 07               transaction id
   11 22 33 44 55 66 77 88   connection id
```

### Announce

Request, 98 bytes:

| Offset | Size | Field | Value |
|---|---|---|---|
| 0 | 8 | connection id | from connect |
| 8 | 4 | action | 1 |
| 12 | 4 | transaction id | random |
| 16 | 20 | info hash | |
| 36 | 20 | peer id | |
| 56 | 8 | downloaded | as for HTTP |
| 64 | 8 | left | |
| 72 | 8 | uploaded | |
| 80 | 4 | event | 0 none, 1 completed, 2 started, 3 stopped |
| 84 | 4 | IP address | 0: use the source address |
| 88 | 4 | key | random, the same for every announce of this run |
| 92 | 4 | num want | -1 (`ff ff ff ff`): tracker's choice |
| 96 | 2 | port | the `--port` value |

Reply, at least 20 bytes:

| Offset | Size | Field |
|---|---|---|
| 0 | 4 | action, 1 |
| 4 | 4 | transaction id |
| 8 | 4 | interval |
| 12 | 4 | leechers (peers still downloading) |
| 16 | 4 | seeders (peers with everything) |
| 20 + 6n | 4 | IPv4 address of peer n |
| 24 + 6n | 2 | its port |

Trailing bytes that do not make a whole 6-byte entry are ignored.

```text
C: 11 22 33 44 55 66 77 88                  connection id
   00 00 00 01                              action: announce
   0b ad f0 0d                              transaction id
   d3 e8 40 bb 16 b7 dd c7 f4 16 3f 44 63 ea 52 7c 02 46 10 ef   info hash
   2d 53 48 30 31 30 30 2d 61 62 63 64 65 66 67 68 69 6a 6b 6c   peer id
   00 00 00 00 00 00 00 00                  downloaded 0
   00 00 00 00 00 00 00 14                  left 20
   00 00 00 00 00 00 00 00                  uploaded 0
   00 00 00 02                              event: started
   00 00 00 00                              IP: default
   9c 41 7e 02                              key
   ff ff ff ff                              num want
   1a e1                                    port 6881
S: 00 00 00 01                              action: announce
   0b ad f0 0d                              transaction id
   00 00 07 08                              interval 1800
   00 00 00 00                              leechers
   00 00 00 01                              seeders
   7f 00 00 01 1a e2                        127.0.0.1:6882
```

### Errors and retransmission

Instead of either reply the tracker may send action **3**, at least 8 bytes: action, transaction id, then a message to the end of the datagram. Show the message and fail.

If no acceptable reply arrives within `timeout * 2^n`, where `timeout` is `--tracker-timeout-ms` and `n` counts the retransmissions so far, the same request is sent again, with the same transaction id. After `--tracker-retries` retransmissions go unanswered, the announce fails. A connection id is valid for one minute from its receipt; after that, connect again before announcing.

For HTTP, `--tracker-timeout-ms` bounds the connect and each read and write, and there is no retry.

## Peer protocol

### Overview

Two peers talk over one TCP connection. The one that connected is the **initiator**; `get` is always the initiator and `seed` always the **acceptor**. The initiator speaks first with a **handshake**, the acceptor answers with its own, and after that both send **messages** at any time, in both directions, without taking turns.

The usual port is 6881.

### Handshake

68 bytes:

| Offset | Size | Field | Value |
|---|---|---|---|
| 0 | 1 | name length | 19 |
| 1 | 19 | protocol name | `BitTorrent protocol` |
| 20 | 8 | reserved | sent as zeros, ignored when received |
| 28 | 20 | info hash | |
| 48 | 20 | peer id | |

- The initiator sends all 68 bytes at once and then reads the reply.
- The acceptor reads the first 48 bytes, checks them, and only then sends its 68 bytes. It reads the initiator's peer id after that.
- A wrong name length, name or info hash closes the connection, with nothing sent by the acceptor.
- A peer id equal to your own means that you connected to yourself: close.
- The handshake must complete within `--connect-timeout-ms` (`get`) or `--idle-timeout-ms` (`seed`).

```text
13 42 69 74 54 6f 72 72 65 6e 74 20 70 72 6f 74   .BitTorrent prot
6f 63 6f 6c 00 00 00 00 00 00 00 00 d3 e8 40 bb   ocol..........@.
16 b7 dd c7 f4 16 3f 44 63 ea 52 7c 02 46 10 ef   ......?Dc.R|.F..
2d 53 48 30 31 30 30 2d 61 62 63 64 65 66 67 68   -SH0100-abcdefgh
69 6a 6b 6c                                       ijkl
```

Offset 0 is `13` (19), offsets 1 to 19 the name, 20 to 27 the zeros, 28 to 47 the info hash, 48 to 67 the peer id.

### Framing

After the handshake the stream is a sequence of messages, each a 4-byte big-endian **length** and then that many bytes. The first of those bytes is the message **id**; the rest is the payload. A length of 0 has no id: it is a **keepalive** and means nothing.

The largest message `shoal` accepts has length `max(16393, 1 + ceil(pieces / 8))`: a `piece` message with a full block, or the bitfield. A longer length closes the connection **as soon as the 4 bytes are read**.

### Messages

| Id | Name | Length | Payload |
|---|---|---|---|
| 0 | choke | 1 | none |
| 1 | unchoke | 1 | none |
| 2 | interested | 1 | none |
| 3 | not interested | 1 | none |
| 4 | have | 5 | piece index |
| 5 | bitfield | 1 + ceil(pieces / 8) | one bit per piece |
| 6 | request | 13 | index, begin, length |
| 7 | piece | 9 + n | index, begin, n bytes of data |
| 8 | cancel | 13 | index, begin, length |

All integers are 4 bytes, big-endian. `begin` is a byte offset inside piece `index`. A message with a listed id and the wrong length closes the connection. A message with an **unknown id is ignored**.

**choke** and **unchoke** say whether the sender will answer the receiver's requests. **interested** and **not interested** say whether the sender wants something the receiver has. Both ends start **choked** and **not interested**. Data flows only to a peer that is interested and unchoked.

**have** says the sender now has that piece. An index out of range closes the connection.

**bitfield** says which pieces the sender has. Piece 0 is the highest bit of the first byte, piece 7 the lowest, piece 8 the highest bit of the second byte. Spare bits at the end must be zero. It may be sent only as the first message after the handshake, and may be left out by a peer that has nothing. A second or late bitfield, a wrong length or a set spare bit closes the connection.

```text
00 00 00 02 05 e0         bitfield: 3 pieces, has 0, 1 and 2
00 00 00 02 05 a0         bitfield: has 0 and 2
00 00 00 01 01            unchoke
00 00 00 01 02            interested
00 00 00 05 04 00 00 00 01                               have piece 1
00 00 00 0d 06 00 00 00 01 00 00 00 00 00 00 00 08       request piece 1, begin 0, length 8
00 00 00 11 07 00 00 00 01 00 00 00 00 42 42 42 42 42 42 42 42
                          piece 1, begin 0, "BBBBBBBB"
00 00 00 0d 08 00 00 00 01 00 00 00 00 00 00 00 08       cancel that request
00 00 00 00               keepalive
00 00 00 01 00            choke
00 00 00 01 03            not interested
```

### Blocks

Pieces are requested in **blocks** of 16384 bytes. Block `k` of a piece has `begin = k * 16384` and `length = min(16384, piece size - begin)`. The last block of a piece, and above all of the last piece, is often short.

### The downloader: `get`

#### State per connection

| State | Starts | Changed by |
|---|---|---|
| the peer is choking us | yes | its choke and unchoke |
| we are interested in the peer | no | our interested and not interested |
| the peer's pieces | none | its bitfield and have |
| our outstanding requests | none | our request and cancel, its piece and choke |

`get` never sends `bitfield`, `unchoke`, `request`-serving `piece` messages, or anything in response to the peer's `interested`, `not interested`, `request` or `cancel`, which are ignored (their lengths are still checked).

A peer has something we **need** if it has a piece we have not verified. When that becomes true, send `interested`; when it stops being true, send `not interested`. Send either only on a change.

#### Choosing blocks

While a peer is not choking us, we are interested in it, and fewer than `--pipeline` requests to it are outstanding, send one more request. Choose the block by the first of these rules that finds one:

1. **Finish what is started.** A block that nobody has been asked for, in a piece for which some block has been asked for or received, and that this peer has. Lowest piece index, then lowest `begin`.
2. **Rarest first.** The first block of an untouched piece that this peer has. Take the piece that the fewest connected peers have; among equals the lowest index.
3. **Endgame.** A block already requested from another peer but not from this one, in a piece this peer has. Lowest piece index, then lowest `begin`.

A connected peer here is one whose handshake is complete. BEP 3 itself suggests random order; rarest first is the common practice and keeps the choice predictable.

#### Events

In this order, when a `piece` message arrives:

1. If the block was not requested from this peer (it may have crossed a choke or a cancel), ignore the message. A wrong data length for a requested block closes the connection.
2. Keep the data. Send `cancel` to every other peer that was asked for the same block; they no longer have it outstanding.
3. If the piece is now complete, check its SHA-1.
    - **Good:** write it to disk, then send `have` for it to **every** connected peer.
    - **Bad:** discard the whole piece. If every block of it came from one peer, disconnect that peer. The blocks will be requested again.
4. For each peer, send `not interested` if it no longer has anything we need, else fill its pipeline.

When a peer **chokes** us, forget all requests to it (it has discarded them). Keep the blocks already received; the missing ones may be asked of anyone.

When a peer is **disconnected** for any reason, forget its requests and its pieces, and carry on.

#### Peers

Addresses come from `--peer` if given, else from the tracker. `get` connects to at most `--max-peers` at a time, in the order received, without duplicates, and does not retry an address. A failure to connect is not an error. As soon as there is no connection, open or being opened, and no untried address, the download fails with `no peers left` and exit status 1.

While downloading with a tracker, `get` announces again every `interval` seconds (at least 1), with no `event`, and adds addresses it has not seen. A failure of the first announce is fatal; a failure of a later one is logged and ignored. `get` does not wait for the next interval to find out whether there are more peers. A torrent with no `announce` and no `--peer` is an error. A download that fails sends no further announce.

#### Finishing

When the last piece is verified: send its `have`, send `not interested` where interested, close all connections, then with a tracker announce `completed` and then `stopped`, and print the result line. Failures of these two announces are logged and ignored.

#### Resuming

Before anything else, `get` checks every piece already on disk. Good pieces are not fetched again. A file of the wrong size is extended or cut to the right size. If every piece is good, `get` prints the result line and exits 0 without contacting anyone.

On Ctrl-C (SIGINT), `get` stops with exit status 130. Verified pieces stay on disk for the next run. With a tracker it first announces `stopped`.

### The uploader: `seed`

`seed` first verifies all the data and refuses to start (exit 1, stderr contains `not complete`) unless every piece is good.

After the handshake it sends its `bitfield`. It never sends `interested` or `request`. It checks the form of `choke`, `unchoke`, `have`, `bitfield`, `piece` and `cancel` messages from the peer and otherwise ignores them.

**Upload slots.** At most `--upload-slots` peers are unchoked at a time.

- When a choked peer says `interested` and a slot is free, send `unchoke`.
- If none is free, the peer waits in a queue, in the order of its `interested`.
- When an unchoked peer says `not interested`, send it `choke`; when it disconnects, nothing is sent. Either way the slot goes to the first peer in the queue, which gets `unchoke`.
- A waiting peer that says `not interested` leaves the queue.

**Requests.** For a `request` from an unchoked peer, check: `index` in range; `length` from 1 to 16384; `begin + length` at most the size of that piece. A request that fails closes the connection. Otherwise answer with a `piece` message. Requests are answered in the order received. A `request` from a choked peer is ignored, after the same checks. `cancel` is ignored: the answer has normally already gone.

With a tracker, `seed` announces `started` (`left=0`) after binding, then every `interval` seconds, and `stopped` on Ctrl-C. Tracker failures are logged, never fatal for `seed`.

A connection over `--max-peers` is closed as soon as it is accepted. A peer that asks faster than it reads is disconnected once 512 messages are waiting to be sent to it.

On Ctrl-C `seed` closes its connections and exits 0.

### Timing

| What | Rule |
|---|---|
| handshake | `--connect-timeout-ms` (`get`, which also bounds the TCP connect) |
| request timeout | `get` disconnects a peer that has outstanding requests and has sent no `piece` for `--request-timeout-ms` |
| idle timeout | `seed` disconnects a peer that has sent nothing for `--idle-timeout-ms` |
| keepalive | after sending nothing on a connection for `--keepalive-ms`, send `00 00 00 00` |
| writes | a peer that accepts no bytes for 10 seconds is disconnected |

### Example sessions

`get` from a single peer, with `--pipeline 2`. `C` is `get`, `S` the peer.

```text
C: <handshake, 68 bytes>
S: <handshake, 68 bytes>
S: 00 00 00 02 05 e0                                      bitfield: all 3
C: 00 00 00 01 02                                         interested
S: 00 00 00 01 01                                         unchoke
C: 00 00 00 0d 06 00 00 00 00 00 00 00 00 00 00 00 08     request 0
C: 00 00 00 0d 06 00 00 00 01 00 00 00 00 00 00 00 08     request 1
S: 00 00 00 11 07 00 00 00 00 00 00 00 00 41 41 41 41 41 41 41 41
C: 00 00 00 05 04 00 00 00 00                             have 0
C: 00 00 00 0d 06 00 00 00 02 00 00 00 00 00 00 00 04     request 2, 4 bytes
S: 00 00 00 11 07 00 00 00 01 00 00 00 00 42 42 42 42 42 42 42 42
C: 00 00 00 05 04 00 00 00 01                             have 1
S: 00 00 00 0d 07 00 00 00 02 00 00 00 00 43 43 43 43
C: 00 00 00 05 04 00 00 00 02                             have 2
C: 00 00 00 01 03                                         not interested
C: <closes>
```

`seed` serving one leecher:

```text
C: <handshake>
S: <handshake>
S: 00 00 00 02 05 e0                                      bitfield
C: 00 00 00 01 02                                         interested
S: 00 00 00 01 01                                         unchoke
C: 00 00 00 0d 06 00 00 00 02 00 00 00 00 00 00 00 04     request 2
S: 00 00 00 0d 07 00 00 00 02 00 00 00 00 43 43 43 43
C: 00 00 00 01 03                                         not interested
S: 00 00 00 01 00                                         choke
C: <closes>
```

### Error and edge-case examples

| The peer sends | Result |
|---|---|
| a handshake with another info hash | close; `seed` sends nothing |
| a handshake split into 1, 19 and 48 bytes | accepted |
| `13` then `HTTP/1.1 200 OK...` | close |
| `00 01 00 00` (length 65536) | close at once |
| `00 00 00 03 04 00 00` then more (have of length 3) | close |
| `00 00 00 05 04 00 00 00 03` (have 3 of 3 pieces) | close |
| `00 00 00 02 05 e1` (spare bit set) | close |
| `00 00 00 03 05 e0 00` (bitfield too long) | close |
| a second bitfield | close |
| `00 00 00 03 14 00 00` (unknown id 20) | ignored |
| several messages in one TCP segment | each handled in order |
| a length prefix split across two segments | handled once complete |
| (to `seed`) request with length `00 00 40 01` | close |
| (to `seed`) request reaching past the end of its piece | close |
| (to `get`) a `piece` that was never requested | ignored |
| (to `get`) piece data that fails the hash | discard; disconnect if it all came from that peer |

## Behavior

**Bencoding and torrent files**

- **R1** `decode` prints all four types as in [Output](#output).
- **R2** `decode` and torrent loading reject malformed and non-canonical input.
- **R3** Depth, integer range and trailing bytes are limited as in [Bencoding](#bencoding).
- **R4** `info` prints a single-file torrent.
- **R5** `info` prints a multi-file torrent.
- **R6** The info hash is computed from the original bytes; unknown keys count towards it and are otherwise ignored.
- **R7** Invalid and unsafe torrents are rejected, creating nothing.
- **R8** `create` writes canonical, deterministic torrent files.
- **R9** `verify` checks every piece, across file boundaries.

**Trackers**

- **R10** The HTTP announce request is as specified.
- **R11** Compact and list replies are understood.
- **R12** Failure reasons, bad statuses and bad bodies fail with exit 1.
- **R13** UDP connect and announce are as specified.
- **R14** Unacceptable datagrams are ignored; error replies are shown.
- **R15** UDP requests are retransmitted and then given up.

**Downloading**

- **R16** The handshake is sent and checked.
- **R17** `interested` is sent exactly when a peer has something needed.
- **R18** Requests are for the right blocks, `--pipeline` at a time.
- **R19** Pieces are verified, written to the right places and announced with `have`.
- **R20** Bad messages disconnect the peer; unknown ids are ignored.
- **R21** Partial and combined reads work.
- **R22** `get` resumes from data on disk.
- **R23** Pieces are chosen rarest first, after started ones.
- **R24** Choke and disconnect release requests to be made elsewhere.
- **R25** A piece that fails its hash is fetched again from elsewhere.
- **R26** Request timeout, keepalive and `no peers left`.
- **R27** Endgame duplicates requests and cancels them.
- **R28** `get` announces `started`, periodically, `completed` and `stopped`.

**Seeding**

- **R29** `seed` requires complete data, listens, handshakes and sends its bitfield.
- **R30** Upload slots are granted and passed on.
- **R31** Requests are served and invalid ones close the connection.
- **R32** `seed` announces to its tracker.

**General**

- **R33** Configuration precedence and validation.
- **R34** Ctrl-C ends `get` and `seed` as specified.
- **R35** `--help` and `--version` work.

## Limits and timeouts

| Limit | Value |
|---|---|
| torrent file | 10 MiB, 1,000,000 pieces, 10,000 files |
| piece length | 16 MiB |
| bencode depth | 32 |
| tracker reply | 1 MiB |
| peer message | `max(16393, 1 + ceil(pieces / 8))` |
| block | 16384 bytes |

Timeouts are in [Timing](#timing) and [Errors and retransmission](#errors-and-retransmission). `get` holds in memory only the pieces it is assembling.

## Errors and exit codes

| Code | When |
|---|---|
| 0 | success |
| 1 | a bad torrent or bencoding, I/O error, tracker failure, no peers left, incomplete data |
| 2 | bad command line or configuration |
| 130 | `get` interrupted |

An error is one message on stderr that names what failed. Stdout stays empty on failure, except for `verify`'s report.

## Acceptance criteria

- Every stage of the harness passes.
- A file made into a torrent with `create` on one terminal can be downloaded with `get --peer` from `seed` on another, and the two copies are identical.
- Killing `get` half way and running it again completes the download without fetching good pieces again.
- No input from a torrent file, tracker or peer can make the program panic, write outside `--dir`, or use unbounded memory.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
