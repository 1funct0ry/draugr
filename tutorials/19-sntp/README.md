# 19. SNTP client and server

You will build `skew`, which tells you how wrong your computer's clock is. It speaks SNTP, the simple form of the Network Time Protocol that keeps the clocks of most devices on the internet set. `skew query` asks a time server and works out the difference between its clock and yours, allowing for the time the question and answer spend on the network. `skew serve` is the server, with a knob to make it wrong on purpose.

When you are done, one terminal runs a server whose clock is 100 seconds fast:

```console
$ skew serve --offset 100
[2026-12-25T09:00:00Z INFO  skew] listening on 127.0.0.1:1123
```

and another measures it:

```console
$ skew query --samples 4
server: 127.0.0.1:1123
stratum: 1
refid: LOCL
offset: +99.999995 s
delay: 0.000152 s
time: 2026-12-25T09:01:40.482913Z
samples: 4 of 4
```

The same client works against the real thing:

```console
$ skew query --host pool.ntp.org --port 123
```

**Level:** Beginner · **Protocol:** SNTP, [RFC 5905](https://www.rfc-editor.org/rfc/rfc5905) (and [RFC 4330](https://www.rfc-editor.org/rfc/rfc4330) for the client and server rules)

## You will learn

- **Binary packet layouts**: a fixed header with fields packed into bits, signed and unsigned numbers, and fixed-point fractions
- **Clock offset and delay**: measuring another machine's clock with four timestamps, and why one of them must come from a clock that never jumps
- **Distrust in a datagram protocol**: deciding whether a packet answers your question, and pushing back on a client that asks too often

## Before you start

- [Tutorial 05](https://github.com/1funct0ry/draugr/blob/main/tutorials/05-udp-ping/README.md) and those before it, or the same ground: UDP with `std::net::UdpSocket`, timeouts and retries, `clap`, `thiserror`, `anyhow`, TOML with `serde`, and `ctrlc`. [Tutorial 04](https://github.com/1funct0ry/draugr/blob/main/tutorials/04-daytime-time/README.md) introduced byte order and the 1900 epoch, which return here.
- Basic Rust: ownership, `Result` and `?`, enums, traits, integer types and bit operators.
- A stable Rust toolchain with edition 2024, Rust 1.88 or newer.
- `xxd` and [`socat`](http://www.dest-unreach.org/socat/) (`brew install socat` or `sudo apt install socat`). The harness's Ctrl-C check needs macOS or Linux.
- A clone of the Draugr repository, which holds the test harness.

This guide does not assume you have code from earlier tutorials. You start from an empty directory.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
