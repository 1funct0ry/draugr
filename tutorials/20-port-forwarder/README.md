# 20. TCP port forwarder

You will build `portfwd`, a program that listens on a port and passes every connection on to somewhere else, copying bytes both ways. A web client that connects to it talks to your web server; a database client talks to your database. It is the core of every proxy, tunnel and load balancer, with nothing else in the way.

When you are done, you can do this:

```console
$ portfwd run -f 8080=127.0.0.1:8000
[2026-12-26T09:00:00Z INFO  portfwd::server] listening on 127.0.0.1:8080 -> 127.0.0.1:8000
```

and, with a web server on port 8000, in another terminal:

```console
$ curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:8080/
200
```

while the forwarder reports what it carried:

```text
closed 1 127.0.0.1:52744: 78 bytes up, 700 bytes down, done
```

**Level:** Beginner · **Protocol:** none of its own; TCP as in [RFC 9293](https://www.rfc-editor.org/rfc/rfc9293), described in the [specification](SPEC.md#protocol)

## You will learn

- **Relaying**: copying between two connections in both directions at once, without knowing who speaks first or what is being said, and passing on each end of stream
- **Connection limits**: counting what is open, refusing what is too much, and giving places back on every way out
- **Backpressure**: letting a slow reader slow the sender down, so that a relay needs little memory

## Before you start

- [Tutorial 6](https://github.com/1funct0ry/draugr/blob/main/tutorials/06-netcat/README.md), or the same ground: half-close and copying in two directions.
- [Tutorial 17](https://github.com/1funct0ry/draugr/blob/main/tutorials/17-chat/README.md), or the same ground: a thread per connection, shared state behind a `Mutex`, deadlines and a graceful shutdown.
- A stable Rust toolchain with edition 2024 (Rust 1.87 or newer).
- `nc` (netcat), `curl` and `python3` for the checks. The harness's Ctrl-C checks need macOS or Linux.
- A clone of the Draugr repository, which holds the test harness.

This guide does not assume you have code from earlier tutorials. You start from an empty directory.

> Only forward to hosts that are yours or that you have permission to use. Everything here runs on your own machine.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
