# 15. HTTP static file server

You will build `servr`, a web server that publishes a directory. It speaks HTTP/1.1 over plain `TcpListener` and `TcpStream`: you find where each request ends, keep the connection open for the next one, turn a path into a file without letting anyone out of the directory, and put limits on everything a client controls.

When you are done, you can do this:

```console
$ servr --root site
[2026-12-26T09:00:00Z INFO  servr::server] listening on 127.0.0.1:8080
```

and, in another terminal:

```console
$ curl -i http://127.0.0.1:8080/hello.txt
HTTP/1.1 200 OK
Date: Sat, 26 Dec 2026 09:00:05 GMT
Server: servr
Content-Type: text/plain; charset=utf-8
Content-Length: 6
Last-Modified: Sat, 26 Dec 2026 08:59:00 GMT

hello
```

**Level:** Beginner · **Protocol:** HTTP/1.1, [RFC 9110](https://www.rfc-editor.org/rfc/rfc9110) and [RFC 9112](https://www.rfc-editor.org/rfc/rfc9112)

## You will learn

- **Keep-alive**: many requests on one connection, why that makes knowing where each message ends a matter of safety, and how to close without losing your last response
- **Content types**: how a client learns what it has received, and how dates let it skip what it already has
- **Limits**: bounding the size, time and number of everything a stranger can send you

## Before you start

- [Tutorial 14](https://github.com/1funct0ry/draugr/blob/main/tutorials/14-http-client/README.md), or the same ground: HTTP messages, header fields, `Content-Length` and chunked bodies. You met them from the client's side; this is the other side.
- [Tutorial 12](https://github.com/1funct0ry/draugr/blob/main/tutorials/12-gopher/README.md), or the same ground: serving files without path traversal, a thread per connection with a cap, and graceful shutdown.
- A stable Rust toolchain with edition 2024 (Rust 1.87 or newer).
- `nc` (netcat), `xxd` and `curl`. The harness's Ctrl-C checks need macOS or Linux.
- A clone of the Draugr repository, which holds the test harness.

This guide does not assume you have code from earlier tutorials. You start from an empty directory.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
