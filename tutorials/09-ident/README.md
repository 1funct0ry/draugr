# 09. Ident server and client

You will build `whose` ("whose connection is this?"), a server and client for the Ident protocol. You give it the two port numbers of a TCP connection, and it answers with the name of the user who owns one end, or says why it will not. The protocol is one line each way, which leaves all your attention for the part that is new: reading a request that may be wrong in a dozen ways, and answering each one properly.

When you are done, one terminal runs the server:

```console
$ whose serve --table connections.toml
[2026-12-25T09:00:00Z INFO  whose::server] listening on 127.0.0.1:1113
```

and another asks:

```console
$ whose query 6193 23
stjohns
$ whose query 6195 23
error: the server answered HIDDEN-USER
$ printf '6193 , 23\r\n70000,23\r\n' | nc -w 1 127.0.0.1 1113
6193,23:USERID:UNIX:stjohns
70000,23:ERROR:INVALID-PORT
```

**Level:** Beginner · **Protocol:** Identification Protocol, [RFC 1413](https://www.rfc-editor.org/rfc/rfc1413)

## You will learn

- **Request parsing**: turning a line from a stranger into a typed value, accepting what the standard says you should and refusing the rest
- **Error replies**: a fixed set of error codes, choosing the right one, and deciding how much to reveal
- **Line framing over a long-lived connection**: many requests on one connection, split or joined any way TCP likes, in bounded memory

## Before you start

- Tutorials 01 to 04, or the same ground: TCP clients and servers with `std::net`, a thread per connection, deadlines, half-close, `clap`, `thiserror`, `anyhow`, TOML with `serde`, and `ctrlc`.
- Basic Rust: ownership, `Result` and `?`, enums, traits, slices.
- A stable Rust toolchain with edition 2024, Rust 1.85 or newer.
- `nc` (netcat). The harness's Ctrl-C checks need macOS or Linux.
- A clone of the Draugr repository, which holds the test harness.

This guide does not assume you have code from earlier tutorials. You start from an empty directory.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
