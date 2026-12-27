# 45. BitTorrent client

You will build `shoal`, a **BitTorrent** client. It reads and writes `.torrent` files, asks a tracker who has the data, downloads from many peers at once, checks every piece against its hash, and then serves what it has to others.

When you are done, one terminal makes a torrent and seeds it:

```console
$ shoal create holiday --output holiday.torrent
<40 hex digits: the info hash>
$ shoal seed holiday.torrent --dir .
[2026-12-26T09:00:00Z INFO  shoal::seed] listening on 127.0.0.1:6881
```

and another fetches it:

```console
$ shoal get holiday.torrent --dir downloads --peer 127.0.0.1:6881
downloaded holiday: <size> bytes, <count> pieces
```

Kill the download half way, run it again, and only the missing pieces are fetched.

**Level:** Advanced · **Protocol:** [BEP 3](https://www.bittorrent.org/beps/bep_0003.html) (peers and trackers) and [BEP 15](https://www.bittorrent.org/beps/bep_0015.html) (UDP trackers)

## You will learn

- **Bencoding**: a tiny self-describing format, and why its one canonical form matters when you hash it
- **Content addressing**: naming data by its hashes, so that it can come from anyone
- **Trackers over two transports**: one question asked over HTTP and over UDP
- **A peer protocol**: two-way, asynchronous, length-prefixed messages with per-connection state
- **Many connections, one decision maker**: reader threads, bounded channels and a single owner of the swarm's state
- **Piece scheduling**: pipelining, rarest first, endgame, and taking work back from a peer that stops

## Before you start

- [Tutorial 07](https://github.com/1funct0ry/draugr/blob/main/tutorials/07-file-transfer/README.md), or the same ground: length-prefixed framing and checksums over files.
- [Tutorial 17](https://github.com/1funct0ry/draugr/blob/main/tutorials/17-chat/README.md), or the same ground: many connections, channels and shared state.
- [Tutorial 23](https://github.com/1funct0ry/draugr/blob/main/tutorials/23-tftp/README.md), or the same ground: retransmission over UDP.
- A stable Rust toolchain with edition 2024, Rust 1.88 or newer.
- `nc` (netcat) and `xxd` for the checks. The harness's Ctrl-C checks need macOS or Linux.
- A clone of the Draugr repository, which holds the test harness.

This guide does not assume you have code from earlier tutorials. You start from an empty directory.

> Share only files you have the right to share. Every check here runs on your own machine.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
