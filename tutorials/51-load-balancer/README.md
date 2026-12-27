# 51. Load balancer and reverse proxy

You will build `turnstile`, a reverse proxy on the [tokio](https://tokio.rs) runtime. It stands in front of several web servers, shares the requests among them, stops using the ones that fail, and tells you what it is doing.

When you are done, you run it in front of two servers of your own:

```console
$ turnstile serve --backend 127.0.0.1:9001 --backend 127.0.0.1:9002 --health-path /
2026-12-26T17:00:00.000000Z  INFO turnstile::server: listening on 127.0.0.1:8080 (proxy)
2026-12-26T17:00:00.000000Z  INFO turnstile::server: listening on 127.0.0.1:9901 (admin)
```

send it requests, which take turns:

```console
$ curl http://127.0.0.1:8080/
this is one
$ curl http://127.0.0.1:8080/
this is two
```

stop one server, and ask what `turnstile` thinks of them:

```console
$ turnstile status
127.0.0.1:9001 up in_flight=0 requests=1
127.0.0.1:9002 down in_flight=0 requests=1
```

**Level:** Advanced · **Protocol:** HTTP/1.1, [RFC 9110](https://www.rfc-editor.org/rfc/rfc9110) and [RFC 9112](https://www.rfc-editor.org/rfc/rfc9112), as laid out in the [specification](SPEC.md)

## You will learn

- **Gateways**: what a server in the middle must rewrite, remove and add, and why a client's word about itself is not to be believed
- **Streaming between two sockets** in async Rust, in both directions, with bounded memory
- **Balancing**: round-robin, least-connections, weights, and counting work in progress so that it is never lost
- **Connection pooling**, the stale-connection race, and which requests are safe to send twice
- **Health checking** as a small state machine running beside the traffic
- **Metrics** in the Prometheus text format, and atomics
- **Graceful shutdown** of a server that is in the middle of things

## Before you start

- [Tutorial 50](https://github.com/1funct0ry/draugr/blob/main/tutorials/50-async-echo-chat/README.md), or the same ground: tokio tasks, `select!`, timeouts, `CancellationToken` and `TaskTracker`.
- [Tutorial 34](https://github.com/1funct0ry/draugr/blob/main/tutorials/34-caching-proxy/README.md) or [tutorial 15](https://github.com/1funct0ry/draugr/blob/main/tutorials/15-http-server/README.md), or the same ground: reading HTTP/1.1 heads and framing bodies. You will write this again, now without blocking, and the specification has every rule you need.
- A stable Rust toolchain, **1.85 or newer**, on macOS or Linux.
- `curl`, `nc` and `python3` for the checks.
- A clone of the Draugr repository, which holds the test harness.

This guide does not assume you have code from earlier tutorials. You start from an empty directory.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
