# 49. Event-loop echo server

You will build `gyre`, an echo server that holds thousands of connections on a **single thread**, and a load client that opens many connections at once and checks every byte that comes back. There is no thread per client and no async runtime: you write the event loop yourself, on top of [`mio`](https://docs.rs/mio).

When you are done, one terminal runs the server:

```console
$ gyre serve
[2026-12-26T17:00:00Z INFO  gyre::server] listening on 127.0.0.1:7007
```

and another puts it to work:

```console
$ gyre swarm --connections 200 --rounds 100 --size 1024
connections: 200 ok, 0 failed
bytes: 20480000 echoed
elapsed: 372 ms
```

**Level:** Advanced · **Protocol:** echo, [RFC 862](https://www.rfc-editor.org/rfc/rfc862)

## You will learn

- **Readiness**: asking the operating system which sockets can make progress, instead of blocking on one of them
- **Non-blocking I/O**: `WouldBlock`, partial writes, and why you must drain a socket until it says stop
- **Per-connection state**: what a thread's stack used to remember for you, you now store yourself
- **Backpressure and fairness** inside one loop
- **Time and signals** as just more things the loop waits for
- **Non-blocking connect**, for the client side

This is the first tutorial to leave `std` sockets behind. Tutorial 50 moves to `tokio`, and what you build here is, in miniature, what `tokio` does underneath.

## Before you start

- [Tutorial 01](https://github.com/1funct0ry/draugr/blob/main/tutorials/01-echo/README.md), or the same ground: `TcpStream`, partial reads, half-close, `clap` and error handling.
- [Tutorial 17](https://github.com/1funct0ry/draugr/blob/main/tutorials/17-chat/README.md), or the same ground: a threaded server with timeouts, limits, a configuration file and a clean shutdown. You will rebuild all of those without threads.
- A stable Rust toolchain, **1.88 or newer** (the test harness needs it), on macOS or Linux.
- `nc` for the manual checks. [`socat`](http://www.dest-unreach.org/socat/) is optional.
- A clone of the Draugr repository, which holds the test harness.

This guide does not assume you have code from earlier tutorials. You start from an empty directory.

> Keep the server on `127.0.0.1`, and point `gyre swarm` only at your own machine or at hosts you are authorized to load.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
