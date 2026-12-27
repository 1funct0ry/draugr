# 50. Async echo and chat

You will build `hubbub`, a server on the [tokio](https://tokio.rs) runtime with two services on two ports: an echo service and a chat room. You also write a client for each, and a small load tool that opens hundreds of connections at once.

When you are done, you run the server:

```console
$ hubbub serve
2026-12-26T17:00:00.000000Z  INFO hubbub::server: listening on 127.0.0.1:7007 (echo)
2026-12-26T17:00:00.000000Z  INFO hubbub::server: listening on 127.0.0.1:7879 (chat)
```

talk in the room, with a message that says itself later:

```console
$ hubbub chat alice
* joined as alice
* bob joined
<bob> anyone for tea?
/later 60 the tea is ready
* message 1 scheduled
```

and put the echo service to work:

```console
$ hubbub load --connections 1000 --concurrency 200
ok=1000 failed=0 unfinished=0 bytes=1024000 elapsed_ms=61
```

**Level:** Advanced · **Protocol:** this tutorial's own, in the [specification](SPEC.md); echo after [RFC 862](https://www.rfc-editor.org/rfc/rfc862)

## You will learn

- **The tokio runtime**: what `async` and `.await` turn into, and why a task is so much cheaper than a thread
- **Tasks**: spawning, owning and waiting for them with `JoinSet` and `TaskTracker`
- **`select!`**: waiting for a socket, a channel, a timer and a shutdown signal at once
- **Cancellation**: what dropping a future does, which operations are safe to cancel, and stopping work with tokens
- **Backpressure**: bounded channels and semaphores, and what to do about a reader that does not read
- **Testing time** without waiting for it

## Before you start

- [Tutorial 49](https://github.com/1funct0ry/draugr/blob/main/tutorials/49-event-loop-echo/README.md), or the same ground: non-blocking sockets, readiness and an event loop. Tokio does that part for you, and it helps to know what it is doing.
- [Tutorial 17](https://github.com/1funct0ry/draugr/blob/main/tutorials/17-chat/README.md), or the same ground: a line protocol, a shared room, deadlines and a clean shutdown with threads.
- A stable Rust toolchain, **1.85 or newer**, on macOS or Linux.
- `nc` for the early checks.
- A clone of the Draugr repository, which holds the test harness.

This guide does not assume you have code from earlier tutorials. You start from an empty directory.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
