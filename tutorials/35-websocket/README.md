# 35. WebSocket server and client

You will build `tether`, a WebSocket server and a command line client for it. A WebSocket is one TCP connection that starts life as an HTTP request and then stays open, carrying messages both ways. Chat windows, live dashboards, games and many APIs run on it.

When you are done, one terminal runs a server that passes messages around:

```console
$ tether serve --broadcast
[2026-12-26T09:00:00Z INFO  tether::server] listening on 127.0.0.1:9001
```

and two others talk through it. What you type in one:

```console
$ tether connect ws://127.0.0.1:9001/
hello from the first window
```

appears in the other:

```console
$ tether connect ws://127.0.0.1:9001/
hello from the first window
```

A browser can join them too, with `new WebSocket("ws://127.0.0.1:9001/")`.

**Level:** Intermediate · **Protocol:** WebSocket, [RFC 6455](https://www.rfc-editor.org/rfc/rfc6455)

## You will learn

- **Upgrading**: how an HTTP connection turns into something else, and what each side must check first
- **Binary framing**: bit fields, three sizes of length, and messages cut into fragments
- **Masking**: why a client scrambles what it sends, and why the key must be random
- **Incremental parsing**: decoding from a buffer that may hold half a frame or five
- **Control messages**: ping, pong and a closing handshake that travel among the data
- **Full duplex**: one connection read by one thread and written by another

## Before you start

- [Tutorial 14](https://github.com/1funct0ry/draugr/blob/main/tutorials/14-http-client/README.md) and [tutorial 15](https://github.com/1funct0ry/draugr/blob/main/tutorials/15-http-server/README.md), or the same ground: reading an HTTP head.
- [Tutorial 17](https://github.com/1funct0ry/draugr/blob/main/tutorials/17-chat/README.md), or the same ground: channels, a writer thread per client, broadcast and graceful shutdown.
- [Tutorial 07](https://github.com/1funct0ry/draugr/blob/main/tutorials/07-file-transfer/README.md), or the same ground: length-prefixed framing and big-endian numbers.
- A stable Rust toolchain with edition 2024, Rust 1.88 or newer.
- `nc` (netcat), `curl`, `xxd` and `python3` for the checks. The harness's Ctrl-C checks need macOS or Linux.
- A clone of the Draugr repository, which holds the test harness.

This guide does not assume you have code from earlier tutorials. You start from an empty directory.

> Keep the server on `127.0.0.1`. It has no accounts and no encryption.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
