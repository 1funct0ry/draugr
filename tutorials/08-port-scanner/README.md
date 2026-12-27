# 08. Port scanner

You will build `pscan`, a tool that finds out which TCP ports on a machine have something listening. It tries many ports at once, tells apart a port that says no from one that says nothing, and can report the greeting an open service sends.

```console
$ pscan scan 127.0.0.1 --ports 1-10000 --banner
[2026-12-25T09:00:00Z INFO  pscan] scanning 127.0.0.1 (127.0.0.1): 10000 ports
[2026-12-25T09:00:02Z INFO  pscan] scan finished: 3 open, 9997 closed, 0 filtered
2121 open 220 ready for new user
2525 open 220 mail.example ESMTP
8000 open
```

The first two lines go to stderr and the rest to stdout.

> **Only scan machines that are yours, or that you have written permission to test.** Everything here scans `127.0.0.1`.

**Level:** Beginner · **Protocol:** none of its own; it works with TCP, [RFC 9293](https://www.rfc-editor.org/rfc/rfc9293)

## You will learn

- **What a connection attempt can tell you**: accepted, refused, or silence, and why an error on your own machine is none of these
- **`connect_timeout`**: not waiting for minutes on a host that never answers
- **A thread pool**: a fixed number of workers sharing a queue of jobs
- **Channels**: getting results back from workers, in whatever order they finish

## Before you start

- [Tutorial 04](https://github.com/1funct0ry/draugr/blob/main/tutorials/04-daytime-time/README.md) and those before it, or the same ground: TCP clients and servers with `std::net`, deadlines and bounded reads, threads, `clap`, `thiserror`, `anyhow`, TOML with `serde`, and `ctrlc`.
- Basic Rust: ownership, `Result` and `?`, enums, iterators.
- A stable Rust toolchain with edition 2024, Rust 1.85 or newer.
- `nc` (netcat). The harness's Ctrl-C checks need macOS or Linux.
- A clone of the Draugr repository, which holds the test harness.

This guide does not assume you have code from earlier tutorials. You start from an empty directory.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
