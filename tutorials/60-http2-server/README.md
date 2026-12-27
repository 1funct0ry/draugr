# 60. HTTP/2 server

You will build `weft`, a web server that speaks HTTP/2. It serves a directory of files and echoes uploads, over cleartext or TLS, with many responses woven together on one connection. You write every layer yourself: the binary framing, the HPACK header compression, the stream states and the flow control.

When you are done, you run it:

```console
$ weft serve --root public
2026-12-27T17:00:00.000000Z  INFO weft::server: listening on 127.0.0.1:8080
```

and `curl` talks to it:

```console
$ curl -i --http2-prior-knowledge http://127.0.0.1:8080/hello.txt
HTTP/2 200 
content-type: text/plain; charset=utf-8
content-length: 6
date: Sun, 27 Dec 2026 17:00:05 GMT

hello
```

With a certificate, a browser does too.

**Level:** Advanced · **Protocol:** HTTP/2, [RFC 9113](https://www.rfc-editor.org/rfc/rfc9113), and HPACK, [RFC 7541](https://www.rfc-editor.org/rfc/rfc7541), described in the [specification](SPEC.md)

## You will learn

- **Binary framing** of a modern protocol, and reading it from a stream that cuts it anywhere
- **HPACK**: prefix integers, a canonical Huffman code, and a table that two sides must keep in step
- **Stream multiplexing**: many requests in flight on one connection, each with its own state
- **Flow control** you have to obey and grant, per stream and per connection
- **Two scopes of failure**: resetting a stream or closing the connection
- **Hostile clients**: header bombs, endless continuations and rapid resets

## Before you start

- [Tutorial 15](https://github.com/1funct0ry/draugr/blob/main/tutorials/15-http-server/README.md), or the same ground: HTTP requests and responses, serving files safely, limits and timeouts.
- [Tutorial 50](https://github.com/1funct0ry/draugr/blob/main/tutorials/50-async-echo-chat/README.md), or the same ground: tasks, `select!`, channels and graceful shutdown in tokio.
- [Tutorial 52](https://github.com/1funct0ry/draugr/blob/main/tutorials/52-tls-proxy/README.md) helps with the TLS stage.
- A stable Rust toolchain with edition 2024.
- `nc`, `xxd`, `openssl`, and a `curl` with HTTP/2 (`curl --version` lists `HTTP2` among its features). The harness's Ctrl-C checks need macOS or Linux.
- A clone of the Draugr repository, which holds the test harness.

This guide does not assume you have code from earlier tutorials. You start from an empty directory.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
