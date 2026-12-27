# 52. TLS terminating proxy

You will build `portcullis`, a proxy that takes TLS connections, ends the TLS session, and hands the plain bytes to the right backend for the name the client asked for. Your backends need to know nothing about TLS. Along the way it learns to make its own test certificates, to decode a ClientHello byte by byte, and to connect to a TLS server.

When you are done, you make certificates and run the proxy:

```console
$ portcullis cert --dir certs --stem app --name app.example.test
wrote certs/ca.pem and certs/ca.key
wrote certs/app.pem and certs/app.key
$ portcullis check --config portcullis.toml
route app.example.test: ok (backend 127.0.0.1:9001)
default: ok (backend 127.0.0.1:9000)
$ portcullis serve --config portcullis.toml
2026-12-26T18:00:00.000000Z  INFO portcullis::server: listening on 127.0.0.1:8443
```

and talk to your backend through it:

```console
$ curl --cacert certs/ca.pem --resolve app.example.test:8443:127.0.0.1 https://app.example.test:8443/
hello from the backend
```

**Level:** Advanced · **Protocol:** TLS 1.3 and 1.2, [RFC 9846](https://www.rfc-editor.org/rfc/rfc9846), described in the [specification](SPEC.md)

## You will learn

- **What TLS puts on the wire**: records, handshake messages, alerts, and a ClientHello you decode yourself
- **Certificates**: authorities, chains, names and private keys, made with `rcgen`
- **`tokio-rustls`**: server and client sides of the handshake
- **SNI and ALPN**: choosing a certificate, a backend and a protocol while the handshake is paused
- **Closing safely**: `close_notify`, half-close and truncation
- **The PROXY protocol**: telling a backend who is really calling

`rustls` does the cryptography. Never write your own.

## Before you start

- [Tutorial 50](https://github.com/1funct0ry/draugr/blob/main/tutorials/50-async-echo-chat/README.md): tokio tasks, `select!`, timeouts and graceful shutdown.
- [Tutorial 51](https://github.com/1funct0ry/draugr/blob/main/tutorials/51-load-balancer/README.md): a reverse proxy, with a connection in and a connection out.
- [Tutorial 7](https://github.com/1funct0ry/draugr/blob/main/tutorials/07-file-transfer/README.md) or [31](https://github.com/1funct0ry/draugr/blob/main/tutorials/31-dns/README.md): parsing binary formats with bounds checks.
- Tools for the checks: `nc`, `xxd`, `curl` and `openssl`. You do not need an existing certificate, and you never need to add your test authority to your system's trusted roots.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
