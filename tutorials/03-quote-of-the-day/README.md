# 03. Quote of the day

You will build `qotd`, a server that hands a quote to everyone who connects, and the client that fetches it. It reads quotes from a file, takes its settings from flags, the environment or a TOML file, serves many clients at once, and stops cleanly on Ctrl-C.

When you are done, one terminal runs the server:

```console
$ qotd serve --quotes quotes.txt
[2026-12-25T09:00:00Z INFO  qotd::server] listening on 127.0.0.1:1717
```

and another asks it for quotes:

```console
$ qotd get
Read the error message twice.
$ qotd get
A socket is a file that talks back.
Do not trust it to say everything at once.
$ nc 127.0.0.1 1717
100% of timeouts are longer than you expect.
```

**Level:** Beginner · **Protocol:** Quote of the Day, [RFC 865](https://www.rfc-editor.org/rfc/rfc865)

## You will learn

- **A thread per connection**: serving many clients at once with `std::thread`, sharing a little state between them, and putting a limit on it
- **Configuration files**: TOML with `serde`, validation, and the order in which flags, environment variables and files win

Along the way you will also meet a classic TCP trap: closing a socket the wrong way can destroy data you have already sent.

## Before you start

- [Tutorial 01](https://github.com/1funct0ry/draugr/blob/main/tutorials/01-echo/README.md) and [tutorial 02](https://github.com/1funct0ry/draugr/blob/main/tutorials/02-discard-chargen/README.md), or the same ground: you can open a TCP connection and a listener with `std::net`, use `Read` and `Write`, and know that one `read` need not return one message. You have used `clap`, `thiserror`, `anyhow`, socket timeouts and `ctrlc`.
- Basic Rust: ownership, `Result` and `?`, enums, modules.
- A stable Rust toolchain with edition 2024 (Rust 1.85 or newer).
- `nc` (netcat) and `bash`, used to poke at your server. The harness's Ctrl-C checks need macOS or Linux.
- A clone of the Draugr repository, which holds the test harness.

This guide does not assume you have code from earlier tutorials. You start from an empty directory.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
