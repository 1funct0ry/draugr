# 11. Finger

You will build `fingr`, a server that tells whoever asks who is logged on and what they are working on, and the client that asks. The people come from a directory of small files that you write, and everything that crosses the network in either direction is treated as hostile.

When you are done, one terminal runs the server:

```console
$ fingr serve --users people
[2026-12-25T09:00:00Z INFO  fingr::server] listening on 127.0.0.1:7979
```

and another asks it questions:

```console
$ fingr query
Login            Name
alice            Alice Liddell
$ fingr query bob
Login: bob
Name: Bob Liddell
Status: offline
No Plan.
$ fingr query alice@wonderland --port 7979
fingr: error: cannot connect to wonderland:7979: ...
```

The last command shows the odd corner of Finger: the part after `@` is the host to ask.

**Level:** Beginner · **Protocol:** Finger, [RFC 1288](https://www.rfc-editor.org/rfc/rfc1288)

## You will learn

- **Line protocols**: one request line, framed by LF, with a length limit and a deadline, parsed strictly
- **Input sanitizing**: in both directions. What a client sends can reach your filesystem and your logs; what a server sends can reach someone's terminal

Along the way you will meet two classic Finger attacks, the symbolic link to a secret file and the escape sequence in a plan, and close both.

## Before you start

- [Tutorial 01](https://github.com/1funct0ry/draugr/blob/main/tutorials/01-echo/README.md) and [tutorial 03](https://github.com/1funct0ry/draugr/blob/main/tutorials/03-quote-of-the-day/README.md), or the same ground: `TcpStream` and `TcpListener`, a thread per connection, deadlines, draining before close, `clap`, `serde` with `toml`, `thiserror`, `anyhow` and `ctrlc`.
- Basic Rust: ownership, `Result` and `?`, enums, modules, traits.
- A stable Rust toolchain with edition 2024 (Rust 1.85 or newer).
- `nc` (netcat), used to play both sides. The harness's Ctrl-C and symbolic link checks need macOS or Linux.
- A clone of the Draugr repository, which holds the test harness.

This guide does not assume you have code from earlier tutorials. You start from an empty directory.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
