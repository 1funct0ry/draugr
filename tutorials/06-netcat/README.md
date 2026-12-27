# 06. netcat clone

You will build `duplex`, a tool that joins your terminal, or a pipe, to a TCP connection. It can connect or listen, and it is what you reach for to talk to any server by hand, to move a file between two machines, or to stand in for a program you have not written yet.

When you are done, one terminal waits:

```console
$ duplex listen 7006 < /dev/null > copy.tar
```

and another sends it a file:

```console
$ duplex connect 127.0.0.1 7006 < backup.tar
```

Both exit on their own when the last byte has arrived. The same program speaks to servers by hand, here a local web server started with `python3 -m http.server 8000 --bind 127.0.0.1`:

```console
$ duplex connect --crlf 127.0.0.1 8000
HEAD / HTTP/1.1
Host: localhost
Connection: close

HTTP/1.0 200 OK
Server: SimpleHTTP/0.6 Python/3.14.3
...
```

**Level:** Beginner · **Protocol:** plain TCP, [RFC 9293](https://www.rfc-editor.org/rfc/rfc9293). netcat itself has no standard.

## You will learn

- **Two-way copy**: moving data in both directions at once with one thread each, so that neither can block the other
- **Half-close**: ending one direction of a connection while the other stays open, and why many protocols depend on it
- **Coordinating threads with channels**: `std::sync::mpsc`, and what to do about a thread you cannot interrupt

## Before you start

- [Tutorial 03](https://github.com/1funct0ry/draugr/blob/main/tutorials/03-quote-of-the-day/README.md) and those before it, or the same ground: TCP clients and servers with `std::net`, threads, timeouts, `clap`, `thiserror`, `anyhow`, TOML with `serde`, and `ctrlc`. [Tutorial 05](https://github.com/1funct0ry/draugr/blob/main/tutorials/05-udp-ping/README.md) is about UDP and is not needed here.
- Basic Rust: ownership, `Result` and `?`, enums, traits.
- A stable Rust toolchain with edition 2024, Rust 1.85 or newer.
- `nc` (netcat), `xxd` and [`socat`](http://www.dest-unreach.org/socat/) (`brew install socat` or `sudo apt install socat`). The harness's Ctrl-C checks need macOS or Linux.
- A clone of the Draugr repository, which holds the test harness.

This guide does not assume you have code from earlier tutorials. You start from an empty directory.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
