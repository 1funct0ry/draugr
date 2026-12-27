# 21. LAN peer discovery

You will build `muster`, a program that lets the programs on a network find each other without anyone typing an address. Start it, and it tells the others it is there, lists who else is, and notices when they leave or fall silent. It is how a printer appears in a dialog box, and how a game finds others on the same Wi-Fi.

When you are done, you can do this:

```console
$ muster join --name alice
[2026-12-26T09:00:00Z INFO  muster::peer] joined 239.255.77.77:7021 on 127.0.0.1 as alice (8d21c4f07a9e3b15)
joined bob 1f0c9a5e3b7d2a64 127.0.0.1 8000
left bob 1f0c9a5e3b7d2a64
```

while in another terminal someone starts `muster join --name bob --service-port 8000`, and later stops it with Ctrl-C. And at any time:

```console
$ muster who
alice 8d21c4f07a9e3b15 127.0.0.1 0
bob 1f0c9a5e3b7d2a64 127.0.0.1 8000
```

(Ids are chosen at random, so yours differ.)

**Level:** Beginner · **Protocol:** MUSTER, made for this tutorial and described in the [specification](SPEC.md#protocol), over IP multicast ([RFC 1112](https://www.rfc-editor.org/rfc/rfc1112)) or broadcast ([RFC 919](https://www.rfc-editor.org/rfc/rfc919))

## You will learn

- **Multicast and broadcast**: sending one datagram to many programs, and the socket options that takes
- **Presence**: announcements, lifetimes and goodbyes, and keeping a table of who is there when any message may be lost
- **One loop for many events**: threads that only read, feeding a channel, and one thread that owns the state and watches the clock

## Before you start

- [Tutorial 5](https://github.com/1funct0ry/draugr/blob/main/tutorials/05-udp-ping/README.md), or the same ground: sending and receiving UDP datagrams, and timeouts.
- [Tutorial 17](https://github.com/1funct0ry/draugr/blob/main/tutorials/17-chat/README.md), or the same ground: threads and `std::sync::mpsc` channels.
- A stable Rust toolchain with edition 2024.
- macOS or Linux, for the harness's Ctrl-C checks and the shared port. `nc` (netcat) for one check.
- A clone of the Draugr repository, which holds the test harness.

This guide does not assume you have code from earlier tutorials. You start from an empty directory.

> Everything here runs on the loopback interface unless you say otherwise. Put your program on a real network only if it is yours or you have permission.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
