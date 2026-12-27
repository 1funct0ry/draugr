# 22. POP3 client

You will build `popr`, a client that collects mail. POP3 is how a great deal of mail has been picked up since the 1980s, and you can read the whole protocol in an afternoon. The interesting part is not sending the commands. It is never losing a message while you do.

When you are done:

```console
$ export POPR_PASSWORD=secret
$ popr list -u mrose
1 120
2 200
$ popr fetch inbox --delete -u mrose
a1.eml
b2.eml
```

**Level:** Beginner · **Protocol:** POP3, [RFC 1939](https://www.rfc-editor.org/rfc/rfc1939)

## You will learn

- **Client state machines**: what may be sent depends on what has happened so far, and you can let the compiler hold you to it
- **Dot-stuffing from the receiving end**: finding the end of a message whose length you are not told, without changing a byte of it
- **Committing work**: the server deletes nothing until you say `QUIT`, so how you end a session after a failure decides whether mail survives it

Along the way you will log in without sending a password (APOP), refuse to send one in the clear, and save files safely under names that a server chose.

## Before you start

- [Tutorial 13](https://github.com/1funct0ry/draugr/blob/main/tutorials/13-dict/README.md), or the same ground: `TcpStream`, a line reader that keeps its buffer between calls, status replies, multi-line responses, deadlines, `clap`, `serde` with `toml`, `thiserror`, `anyhow` and `ctrlc`.
- Basic Rust: ownership, `Result` and `?`, enums, traits, generics.
- A stable Rust toolchain with edition 2024 (Rust 1.85 or newer).
- `nc` (netcat), which plays the server in the checks. The harness's Ctrl-C checks need macOS or Linux.
- A clone of the Draugr repository, which holds the test harness.

This guide does not assume you have code from earlier tutorials. You start from an empty directory.

`popr` has no TLS, so use it only with test servers on your own machine or networks you trust. **Never give it the password of a real mail account over a network.**

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
