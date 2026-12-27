# 04. Daytime and Time

You will build `tod` ("time of day"), a server that tells the time in two ways, and the client that asks. **Daytime** answers with a line of text; **Time** answers with four bytes. Both work over TCP and, for the first time in this series, over **UDP**, where your program has to cope with messages that never arrive.

When you are done, one terminal runs the server:

```console
$ tod serve
[2026-12-25T09:00:00Z INFO  tod::server] daytime listening on 127.0.0.1:1313
[2026-12-25T09:00:00Z INFO  tod::server] time listening on 127.0.0.1:3737
```

and another asks:

```console
$ tod daytime
Friday, December 25, 2026 09:00:00-UTC
$ tod time --udp
2026-12-25T09:00:00Z
$ nc 127.0.0.1 1313
Friday, December 25, 2026 09:00:00-UTC
$ nc 127.0.0.1 3737 | xxd
00000000: eed8 af10                                ....
```

**Level:** Beginner · **Protocols:** Daytime, [RFC 867](https://www.rfc-editor.org/rfc/rfc867); Time, [RFC 868](https://www.rfc-editor.org/rfc/rfc868)

## You will learn

- **UDP**: datagrams and `std::net::UdpSocket`, with no connection, no delivery guarantee and no end of stream
- **Byte order**: putting a number on the wire and reading it back, and what happens when 32 bits run out
- **Timeouts and retransmission**: deciding that a message was lost, and sending it again

## Before you start

- [Tutorial 03](https://github.com/1funct0ry/draugr/blob/main/tutorials/03-quote-of-the-day/README.md) and those before it, or the same ground: TCP clients and servers with `std::net`, a thread per connection, deadlines, half-close, `clap`, `thiserror`, `anyhow`, TOML with `serde`, and `ctrlc`.
- Basic Rust: ownership, `Result` and `?`, enums, traits.
- A stable Rust toolchain with edition 2024, Rust 1.85 or newer.
- `nc` (netcat), `xxd` and [`socat`](http://www.dest-unreach.org/socat/) (`brew install socat` or `sudo apt install socat`). The harness's Ctrl-C checks need macOS or Linux.
- A clone of the Draugr repository, which holds the test harness.

This guide does not assume you have code from earlier tutorials. You start from an empty directory.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
