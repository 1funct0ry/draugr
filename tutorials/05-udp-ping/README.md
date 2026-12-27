# 05. UDP ping

You will build `udping`: a server that echoes UDP datagrams, and a `ping`-like client that measures a network with them. The client sends numbered probes on a steady schedule and reports what came back, what was lost, duplicated or reordered, and how long the round trips took.

When you are done, one terminal runs a server that loses every third datagram on purpose:

```console
$ udping serve --drop-every 3
[2026-12-25T09:00:00Z INFO  udping::server] listening on 127.0.0.1:7007
```

and another measures it:

```console
$ udping ping --count 4 --interval 200 --timeout 500
PING 127.0.0.1:7007: 56 bytes
56 bytes from 127.0.0.1:7007: seq=1 time=0.142 ms
56 bytes from 127.0.0.1:7007: seq=2 time=0.125 ms
56 bytes from 127.0.0.1:7007: seq=4 time=0.105 ms
seq=3 timeout
--- 127.0.0.1:7007 ping statistics ---
sent=4 received=3 lost=1 duplicates=0 loss=25.0%
rtt min=0.105 avg=0.124 max=0.142 stddev=0.015 ms
```

**Level:** Beginner · **Protocol:** Echo over UDP, [RFC 862](https://www.rfc-editor.org/rfc/rfc862)

## You will learn

- **Loss, duplication and reordering**: what UDP may do to a datagram, and how to notice each
- **Sequence numbers**: telling your own replies apart from each other and from noise
- **Doing two things on one thread**: keeping a send schedule while waiting for replies
- **Round-trip statistics**: measuring with a monotonic clock, and summarising without keeping every sample

## Before you start

- [Tutorial 04](https://github.com/1funct0ry/draugr/blob/main/tutorials/04-daytime-time/README.md) and those before it, or the same ground: `std::net::UdpSocket`, read timeouts, byte order, `clap`, `thiserror`, `anyhow`, TOML with `serde`, and `ctrlc`.
- Basic Rust: ownership, `Result` and `?`, enums, traits, `HashMap` or `VecDeque`.
- A stable Rust toolchain with edition 2024, Rust 1.85 or newer.
- `nc` (netcat) and `xxd`. The harness's Ctrl-C checks need macOS or Linux.
- A clone of the Draugr repository, which holds the test harness.

This guide does not assume you have code from earlier tutorials. You start from an empty directory.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
