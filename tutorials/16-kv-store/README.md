# 16. Key-value store

You will build `stash`, a server that keeps keys and values in memory for many clients at once, and the client that talks to it. It is the first program here whose connections are not independent: what one client writes, another reads, at the same moment.

When you are done, one terminal runs the server:

```console
$ stash serve
[2026-12-26T09:00:00Z INFO  stash::server] listening on 127.0.0.1:7700
```

and another uses it:

```console
$ stash set greeting 'hello, world'
$ stash get greeting
hello, world
$ stash incr visits
1
$ stash incr visits 10
11
$ stash keys
greeting
visits
$ stash get nothing
stash: error: not found
```

**Level:** Beginner · **Protocol:** STASH/1, defined in the [specification](SPEC.md)

## You will learn

- **Shared state**: one `HashMap` or `BTreeMap` used by many threads, through `Arc`
- **`Mutex`**: atomic commands, why "check, then change" needs one lock and not two, and why you must never hold a lock while you wait for the network
- **`RwLock`**: many readers or one writer, what it buys you and what it does not

## Before you start

- [Tutorial 13](https://github.com/1funct0ry/draugr/blob/main/tutorials/13-dict/README.md), or the same ground: line protocols over TCP, a thread per connection with a cap, deadlines, draining before close, `clap`, `serde` with `toml`, `thiserror`, `anyhow` and `ctrlc`.
- Basic Rust: ownership, `Result` and `?`, enums, modules, traits.
- A stable Rust toolchain with edition 2024 (Rust 1.85 or newer).
- `nc` (netcat). The harness's Ctrl-C checks need macOS or Linux.
- A clone of the Draugr repository, which holds the test harness.

This guide does not assume you have code from earlier tutorials. You start from an empty directory.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
