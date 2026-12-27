# 34. HTTP caching proxy

You will build `larder`, a proxy that stands between your programs and the web. It passes requests on, keeps the answers that may be kept, and serves them again without asking twice. For `https`, where it cannot look inside, it opens a tunnel. Company networks, package mirrors and content delivery networks are built from these same parts.

When you are done, one terminal runs the proxy:

```console
$ larder
[2026-12-26T09:00:00Z INFO  larder::server] listening on 127.0.0.1:3128
```

and another fetches the same page twice through it, from a web server on port 8000:

```console
$ curl -si -x http://127.0.0.1:3128 http://127.0.0.1:8000/hello.txt | grep -i -e '^cache-status' -e '^age'
Cache-Status: larder; fwd=uri-miss
$ curl -si -x http://127.0.0.1:3128 http://127.0.0.1:8000/hello.txt | grep -i -e '^cache-status' -e '^age'
Age: 3
Cache-Status: larder; hit
```

The second answer came from memory: the web server never saw the request.

**Level:** Intermediate · **Protocol:** HTTP/1.1, [RFC 9110](https://www.rfc-editor.org/rfc/rfc9110), [RFC 9111](https://www.rfc-editor.org/rfc/rfc9111) and [RFC 9112](https://www.rfc-editor.org/rfc/rfc9112)

## You will learn

- **Intermediaries**: being a server and a client at once, and which parts of a message belong to the connection and must not travel on
- **Tunnels**: `CONNECT`, and why a refused one ends the connection
- **Freshness**: how long an answer stays good, and how old it really is
- **Validation**: asking "has this changed?" and getting a short "no"
- **Cache correctness**: what must never be stored or shared, what `Vary` separates, and what a write throws away

## Before you start

- [Tutorial 14](https://github.com/1funct0ry/draugr/blob/main/tutorials/14-http-client/README.md) and [tutorial 15](https://github.com/1funct0ry/draugr/blob/main/tutorials/15-http-server/README.md), or the same ground: reading HTTP heads, `Content-Length`, chunked bodies, keep-alive and HTTP dates.
- [Tutorial 20](https://github.com/1funct0ry/draugr/blob/main/tutorials/20-port-forwarder/README.md), or the same ground: copying between two sockets in both directions, and connection limits.
- [Tutorial 16](https://github.com/1funct0ry/draugr/blob/main/tutorials/16-kv-store/README.md), or the same ground: data shared between threads behind a lock.
- A stable Rust toolchain with edition 2024, Rust 1.88 or newer.
- `curl`, `nc` (netcat) and `python3` for the checks. The harness's Ctrl-C checks need macOS or Linux.
- A clone of the Draugr repository, which holds the test harness.

This guide does not assume you have code from earlier tutorials. You start from an empty directory.

> Keep the proxy on `127.0.0.1`. A proxy that strangers can reach will be used by them.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
