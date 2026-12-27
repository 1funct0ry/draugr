# 37. Redis clone

You will build `hoard`, an in-memory data store that speaks Redis's protocol, well enough that `redis-cli` cannot easily tell the difference. It keeps strings, lists and hashes, forgets what you told it to forget when the time comes, and, if you ask, writes every change to disk so that a restart loses nothing.

When you are done, one terminal runs the server:

```console
$ hoard --aof hoard.aof
[2026-12-26T09:00:00Z INFO  hoard::server] listening on 127.0.0.1:6379
```

and another talks to it with the real Redis client:

```console
$ redis-cli set colour blue
OK
$ redis-cli rpush queue build test ship
(integer) 3
$ redis-cli lpop queue
"build"
$ redis-cli set session abc ex 30
OK
$ redis-cli ttl session
(integer) 30
```

Stop the server, start it again, and `redis-cli get colour` still says `blue`.

**Level:** Intermediate · **Protocol:** [RESP, the Redis serialization protocol](https://redis.io/docs/latest/develop/reference/protocol-spec/)

## You will learn

- **Incremental framing**: parsing a nested, length-prefixed format from bytes that arrive in any pieces, without trusting a single length
- **Typed values**: one key space holding different kinds of data, and saying no to the wrong operation
- **Active expiry**: removing what has expired even when nobody asks
- **Persistence**: an append-only log, `fsync` and what it really promises, recovering from a crash, and compacting without losing a write
- **Determinism**: why a log must record what happened and not what was asked

## Before you start

- [Tutorial 36](https://github.com/1funct0ry/draugr/blob/main/tutorials/36-memcached/README.md), or the same ground: a threaded server over shared data, deadlines, a connection limit and a clean shutdown.
- [Tutorial 07](https://github.com/1funct0ry/draugr/blob/main/tutorials/07-file-transfer/README.md), or the same ground: length-prefixed data and writing files.
- A stable Rust toolchain with edition 2024, Rust 1.88 or newer.
- `nc` (netcat) for the checks. `redis-cli` is optional but pleasant; it comes with a [Redis installation](https://redis.io/docs/latest/operate/oss_and_stack/install/). The harness's Ctrl-C checks need macOS or Linux.
- A clone of the Draugr repository, which holds the test harness.

This guide does not assume you have code from earlier tutorials. You start from an empty directory.

> Keep the server on `127.0.0.1`. It has no passwords, and open Redis servers are a well-known way to lose a machine.
>
> If you have a real Redis running, it already holds port 6379. Start `hoard` with `--port 6380` and give `redis-cli` `-p 6380`.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
