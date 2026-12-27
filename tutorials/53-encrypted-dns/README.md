# 53. Encrypted DNS forwarder

You will build `hush`: a small resolver proxy that runs on your machine. Programs talk ordinary DNS to it, and it talks to the outside world over TLS or HTTPS, so that nobody on the network in between can read or change the questions.

When you are done, you can do this:

```console
$ hush probe example.com --upstream tls://one.one.one.one,1.1.1.1 \
      --upstream https://cloudflare-dns.com/dns-query,1.1.1.1
tls://one.one.one.one NOERROR answers=2 time=148ms
https://cloudflare-dns.com/dns-query NOERROR answers=2 time=124ms
$ hush serve --upstream tls://one.one.one.one,1.1.1.1
2026-12-26T18:04:41.240774Z  INFO hush::server: listening on 127.0.0.1:5300
```

and, in another terminal:

```console
$ dig @127.0.0.1 -p 5300 example.com +short
104.20.23.154
172.66.147.243
```

(Addresses and times will differ on your machine.)

**Level:** Advanced · **Protocols:** DNS over TLS, [RFC 7858](https://www.rfc-editor.org/rfc/rfc7858), and DNS over HTTPS, [RFC 8484](https://www.rfc-editor.org/rfc/rfc8484), described in the [specification](SPEC.md#protocol)

## You will learn

- **TLS as a client** that actually authenticates the server: trust roots, server names, and why "encrypted" is not enough
- **Bootstrapping**: how a resolver finds its own resolver without asking itself
- **Multiplexing** many requests over one connection with `tokio`: request IDs, a task that owns the socket, `oneshot` replies and cancellation
- **Mapping a protocol onto HTTP**: methods, status codes, media types and HTTP caching
- **Failover**, deadlines and bounded work in an async server
- **Traffic analysis**, and padding as a defence

## Before you start

- [Tutorial 31](https://github.com/1funct0ry/draugr/blob/main/tutorials/31-dns/README.md), or the same ground: the DNS message format.
- [Tutorial 50](https://github.com/1funct0ry/draugr/blob/main/tutorials/50-async-echo-chat/README.md), or the same ground: `tokio` tasks, channels, `select!` and cancellation.
- Tutorial 52 (the TLS terminating proxy) covers `rustls` from the server's side. It helps, but this tutorial explains the client side from the start.
- For the checks: `dig`, `openssl` and `curl`. A working Internet connection for the checks against public resolvers; the harness stages need none.

A note on those public resolvers: every name you look up through one is visible to its operator. Encryption hides your questions from the network, not from the resolver.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
