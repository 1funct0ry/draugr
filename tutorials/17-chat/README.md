# 17. Chat server

You will build `chatr`, a chat server and a terminal client for it, speaking a small protocol of one line per message. Until now every server you wrote answered whoever asked. A chat server is different: what one client sends goes out to **all the others**, at moments they did not choose, and some of them may not be keeping up.

When you are done, you can do this:

```console
$ chatr serve
[2026-12-26T09:00:00Z INFO  chatr::server] listening on 127.0.0.1:7878
```

and, in another terminal, while a friend does the same in a third:

```console
$ chatr join alice
* joined as alice
* bob joined
hello, bob
<bob> hi alice
/msg bob lunch?
*bob* in ten minutes
^D
* disconnected: quit
```

**Level:** Beginner · **Protocol:** this tutorial's own, defined in the [specification](SPEC.md#protocol)

## You will learn

- **Broadcast**: delivering one message to many connections, in the same order for everyone, without letting the slowest of them set the pace
- **A thread to read and a thread to write**, joined by a bounded channel, so that each connection can receive while it sends
- **Graceful shutdown**: telling every client that you are going, and still going on time

## Before you start

- [Tutorial 15](https://github.com/1funct0ry/draugr/blob/main/tutorials/15-http-server/README.md), or the same ground: a thread per connection with a cap, line framing across partial reads, deadlines, and closing without losing your last words.
- [Tutorial 6](https://github.com/1funct0ry/draugr/blob/main/tutorials/06-netcat/README.md), or the same ground: copying in two directions at once.
- Threads, `Mutex` and `Arc`. Channels appeared in [tutorial 8](https://github.com/1funct0ry/draugr/blob/main/tutorials/08-port-scanner/README.md).
- A stable Rust toolchain with edition 2024 (Rust 1.87 or newer).
- `nc` (netcat). The harness's Ctrl-C checks need macOS or Linux.
- A clone of the Draugr repository, which holds the test harness.

This guide does not assume you have code from earlier tutorials. You start from an empty directory.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
