# 38. STOMP message broker

You will build `courier`, a message broker. One program drops a job into it and goes on its way; another picks the job up when it is ready, does it, and says so. If the worker dies halfway, `courier` hands the job to someone else. Brokers like this sit in the middle of most systems that have work to do "later".

When you are done, one terminal runs the broker:

```console
$ courier
[2026-12-26T09:00:00Z INFO  courier::server] listening on 127.0.0.1:61613
```

and another talks to it:

```console
$ printf 'CONNECT\naccept-version:1.2\nhost:localhost\n\n\0SEND\ndestination:/queue/jobs\n\nresize cat.png\0SUBSCRIBE\nid:0\ndestination:/queue/jobs\n\n\0DISCONNECT\n\n\0' | nc 127.0.0.1 61613 | tr '\0' '\n'
CONNECTED
version:1.2
heart-beat:10000,10000
session:1
server:courier/0.1.0


MESSAGE
destination:/queue/jobs
message-id:1
subscription:0
content-length:14

resize cat.png
```

The job was sent before anyone had asked for it. It waited.

**Level:** Intermediate · **Protocol:** [STOMP 1.2](https://stomp.github.io/stomp-specification-1.2.html)

## You will learn

- **Queues and topics**: handing a message to exactly one consumer, or to all of them
- **Acknowledgments**: keeping a message until someone says the work is done, and redelivering it if they never do
- **A broker core**: one piece of state, no sockets in it, with a writer for each connection
- **Backpressure**: limiting what is in flight so that a slow consumer cannot fill your memory or stall the others
- **Heart-beats**: telling a quiet peer from a dead one
- **Transactions**: applying several actions as one

## Before you start

- [Tutorial 17](https://github.com/1funct0ry/draugr/blob/main/tutorials/17-chat/README.md), or the same ground: broadcasting to many connections and shutting down cleanly.
- [Tutorial 24](https://github.com/1funct0ry/draugr/blob/main/tutorials/24-smtp-server/README.md), or the same ground: a session with states and limits.
- [Tutorial 36](https://github.com/1funct0ry/draugr/blob/main/tutorials/36-memcached/README.md), or the same ground: framing that mixes lines with counted bytes.
- A stable Rust toolchain with edition 2024, Rust 1.88 or newer.
- `nc` (netcat) for the checks. The harness's Ctrl-C checks need macOS or Linux.
- A clone of the Draugr repository, which holds the test harness.

This guide does not assume you have code from earlier tutorials. You start from an empty directory.

> Keep the broker on `127.0.0.1`. Out of the box it has no password.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
