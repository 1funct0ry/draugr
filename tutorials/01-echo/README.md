# 01. Echo server and client

You will build `recho`, a TCP echo server and the client that tests it. The server sends back every byte it receives. The client sends a message, or a whole file, and checks that exactly the same bytes return.

```text
$ recho serve &
[2026-12-25T10:00:00Z INFO  recho] listening on 127.0.0.1:7007
$ recho send "hello, wire"
hello, wire
$ head -c 1000000 /dev/urandom > blob
$ recho send < blob | cmp - blob && echo identical
identical
```

**Level:** Beginner · **Protocol:** [RFC 862, Echo Protocol](https://www.rfc-editor.org/rfc/rfc862) (TCP only)

## You will learn

- How TCP connections work from the program's side: listen, accept, connect, half-close
- Reading and writing with the `Read` and `Write` traits, and why one read is not one message
- A command line with subcommands, using `clap`, with readable durations such as `90s` or `2m`
- Errors that help: `thiserror`, `anyhow` with context, and meaningful exit codes
- Timeouts, so that no peer can make your program wait for ever
- Stopping cleanly on Ctrl-C

## Before you start

- You can write basic Rust: ownership, borrowing, `enum`, `match`, `Result` and the `?` operator. If not, read the first nine chapters of [The Rust Programming Language](https://doc.rust-lang.org/book/).
- A stable Rust toolchain, recent enough for the 2024 edition (1.85 or later).
- A Unix-like shell (Linux, macOS, or WSL on Windows).
- Tools used in checks: `nc`, `xxd` and, optionally, `socat`.

No network programming experience is needed.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
