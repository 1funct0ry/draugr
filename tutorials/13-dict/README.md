# 13. DICT

You will build `dictr`, a dictionary server and the client that asks it what words mean. The dictionaries are small files that you write. The protocol has been serving real ones since 1997, and `curl` speaks it.

When you are done, one terminal runs the server:

```console
$ dictr serve --dicts dicts
[2026-12-25T09:00:00Z INFO  dictr::server] listening on 127.0.0.1:2628
```

and another asks it questions:

```console
$ dictr define penguin
From Animals (animals):
penguin
  A bird that swims instead of flying.
$ dictr match pengin
animals: penguin
$ dictr define dodo
dictr: error: no match
```

**Level:** Beginner · **Protocol:** DICT, [RFC 2229](https://www.rfc-editor.org/rfc/rfc2229)

## You will learn

- **Status codes**: every reply starts with a number that tells a program what happened and what comes next
- **Multi-line responses**: text of unknown length inside a connection that stays open, ended by a line holding only `.`, with dot-stuffing to keep that line unambiguous

Along the way you will also split quoted command lines, handle pipelined commands, and suggest the word someone probably meant.

## Before you start

- [Tutorial 11](https://github.com/1funct0ry/draugr/blob/main/tutorials/11-finger/README.md), or the same ground: `TcpStream` and `TcpListener`, a thread per connection, deadlines, draining before close, filtering untrusted text, `clap`, `serde` with `toml`, `thiserror`, `anyhow` and `ctrlc`.
- Basic Rust: ownership, `Result` and `?`, enums, modules, traits.
- A stable Rust toolchain with edition 2024 (Rust 1.85 or newer).
- `nc` (netcat), used to play both sides, and `curl` with `dict` support (check `curl --version`). The harness's Ctrl-C checks need macOS or Linux.
- A clone of the Draugr repository, which holds the test harness.

This guide does not assume you have code from earlier tutorials. You start from an empty directory.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
