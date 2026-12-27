# 36. Memcached clone

You will build `magpie`, a cache server that speaks memcached's text protocol. Programs put the results of slow work into it and take them out again in microseconds. It holds what fits, and when it is full it lets go of whatever nobody has asked for lately. Web applications lean on servers like this to keep their databases alive.

When you are done, one terminal runs the server:

```console
$ magpie
[2026-12-26T09:00:00Z INFO  magpie::server] listening on 127.0.0.1:11211
```

and another talks to it:

```console
$ printf 'set colour 0 60 4\r\nblue\r\ngets colour\r\ncas colour 0 60 3 1\r\nred\r\ncas colour 0 60 5 1\r\ngreen\r\nquit\r\n' | nc 127.0.0.1 11211
STORED
VALUE colour 0 4 1
blue
END
STORED
EXISTS
```

The last command asked to change `colour` only if it was still what had been read at the start. It was not, so the server refused.

**Level:** Intermediate · **Protocol:** [memcached text protocol](https://github.com/memcached/memcached/blob/master/doc/protocol.txt)

## You will learn

- **Eviction**: keeping a full cache useful by removing the least recently used item, without searching for it
- **Compare and swap**: letting clients change shared data safely without holding a lock across the network
- **Expiry**: relative and absolute times, two different clocks, and delayed flushing
- **Staying in step**: reading exactly the announced bytes, and throwing away what you refuse without losing your place
- **Sharing values cheaply**: getting data out from under a lock without copying it

## Before you start

- [Tutorial 16](https://github.com/1funct0ry/draugr/blob/main/tutorials/16-kv-store/README.md), or the same ground: a threaded server over data shared behind a lock.
- [Tutorial 07](https://github.com/1funct0ry/draugr/blob/main/tutorials/07-file-transfer/README.md), or the same ground: reading an exact number of bytes after a header that announces it.
- A stable Rust toolchain with edition 2024, Rust 1.88 or newer.
- `nc` (netcat) for the checks. The harness's Ctrl-C checks need macOS or Linux.
- A clone of the Draugr repository, which holds the test harness.

This guide does not assume you have code from earlier tutorials. You start from an empty directory.

> Keep the server on `127.0.0.1`. It has no passwords.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
