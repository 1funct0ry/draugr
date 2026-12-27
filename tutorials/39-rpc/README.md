# 39. RPC framework

You will build `hermod`, a small framework for **remote procedure calls**: a server that holds a table of named functions, and a client that calls them across the network. It speaks JSON-RPC 2.0, the protocol underneath editor language servers, many blockchain nodes and the Model Context Protocol.

When you are done, one terminal runs the server:

```console
$ hermod serve
[2026-12-26T09:00:00Z INFO  hermod::server] listening on 127.0.0.1:4040
```

and another calls it:

```console
$ hermod call add '[2,3]'
5
$ hermod call divide '{"a":1,"b":0}'
hermod: error 1: Division by zero
$ printf 'sleep [300]\nsum [1,2,4]\n' | hermod pipe
300
7
```

In the last command both calls were sent at once and the second was answered first. `hermod` matched each answer to its question and printed them in the order you asked.

**Level:** Intermediate · **Protocol:** [JSON-RPC 2.0](https://www.jsonrpc.org/specification)

## You will learn

- **Request ids**: matching answers to questions when they come back in any order
- **Pipelining**: many calls in flight on one connection, on both the client and the server
- **Dispatch**: a table of named, typed functions, so that adding a method touches one place
- **Worker pools and reply routing**: running calls on shared threads and getting each answer back to the right connection
- **Backpressure**: slowing a client that sends faster than you work
- **Containing failure**: keeping a buggy function from taking the server down

## Before you start

- [Tutorial 08](https://github.com/1funct0ry/draugr/blob/main/tutorials/08-port-scanner/README.md), or the same ground: a pool of threads fed by a channel.
- [Tutorial 17](https://github.com/1funct0ry/draugr/blob/main/tutorials/17-chat/README.md), or the same ground: several threads sending to one connection, and graceful shutdown.
- A stable Rust toolchain with edition 2024, Rust 1.88 or newer.
- `nc` (netcat) for the checks. The harness's Ctrl-C checks need macOS or Linux.
- A clone of the Draugr repository, which holds the test harness.

This guide does not assume you have code from earlier tutorials. You start from an empty directory.

> Keep the server on `127.0.0.1`. It has no passwords.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
