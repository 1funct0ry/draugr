# 07. File transfer

You will build `ferry`, a small file server and its client, speaking a binary protocol of its own. It lists, downloads and uploads files, checks every transfer, and never leaves half a file where a whole one should be.

When you are done, one terminal serves a folder:

```console
$ ferry serve --dir shared
[2026-12-25T09:00:00Z INFO  ferry::server] listening on 127.0.0.1:4747
```

and another moves files:

```console
$ ferry put notes.txt
363a3020 6 notes.txt
$ ferry list
6 notes.txt
$ ferry get notes.txt -o copy.txt
363a3020 6 notes.txt
$ ferry sum copy.txt
363a3020 6 copy.txt
```

**Level:** Beginner · **Protocol:** FERRY/1, defined in the [specification](SPEC.md#protocol)

## You will learn

- **Length-prefixed framing**: finding message boundaries in a byte stream that may hold any bytes at all
- **Checksums**: computing CRC-32 yourself, piece by piece, and knowing what it does and does not protect against
- **Moving data larger than memory**, and publishing a file only once it is complete and correct

## Before you start

- [Tutorial 06](https://github.com/1funct0ry/draugr/blob/main/tutorials/06-netcat/README.md) and those before it, or the same ground: TCP clients and servers with `std::net`, a thread per connection, timeouts, half-close, `clap`, `thiserror`, `anyhow`, TOML with `serde`, and `ctrlc`.
- Basic Rust: ownership, slices, `Result` and `?`, enums, traits.
- A stable Rust toolchain with edition 2024, Rust 1.85 or newer.
- `nc` (netcat), `xxd` and `cmp`. The harness's symbolic link and Ctrl-C checks need macOS or Linux.
- A clone of the Draugr repository, which holds the test harness.

This guide does not assume you have code from earlier tutorials. You start from an empty directory.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
