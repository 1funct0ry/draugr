# 12. Gopher

You will build `gophr`, a Gopher server that publishes a folder of files as menus, and a client that fetches from it, or from any other Gopher server, and lets you walk from menu to menu. Gopher came just before the Web and is still served today.

When you are done, one terminal runs the server:

```console
$ gophr serve --root site
[2026-12-25T09:00:00Z INFO  gophr::server] listening on 127.0.0.1:7070
```

and another explores it:

```console
$ gophr browse 127.0.0.1:7070
== gopher://127.0.0.1:7070/1
	info	Welcome to my hole.
1	text	About me
2	dir	Documents
> 1
I keep gophers.
> q
$ gophr get gopher://127.0.0.1:7070/0/about.txt
I keep gophers.
```

**Level:** Beginner · **Protocol:** Gopher, [RFC 1436](https://www.rfc-editor.org/rfc/rfc1436); Gopher URLs, [RFC 4266](https://www.rfc-editor.org/rfc/rfc4266)

## You will learn

- **Menus**: a text format that is also the only navigation there is, parsed from servers you do not control and generated from your own files
- **Serving files**: three kinds of framing on one port, and sending files of any size in bounded memory
- **Path safety**: turning a string from a stranger into a file name that cannot leave your folder

## Before you start

- [Tutorial 11](https://github.com/1funct0ry/draugr/blob/main/tutorials/11-finger/README.md), or the same ground: `TcpStream` and `TcpListener`, a thread per connection, deadlines, draining before close, filtering untrusted text, `clap`, `serde` with `toml`, `thiserror`, `anyhow` and `ctrlc`.
- Basic Rust: ownership, `Result` and `?`, enums, modules, traits.
- A stable Rust toolchain with edition 2024 (Rust 1.85 or newer).
- `nc` (netcat), used to play both sides, and `curl`, which speaks Gopher, to check your server against someone else's client. The harness's Ctrl-C and symbolic link checks need macOS or Linux.
- A clone of the Draugr repository, which holds the test harness.

This guide does not assume you have code from earlier tutorials. You start from an empty directory.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
