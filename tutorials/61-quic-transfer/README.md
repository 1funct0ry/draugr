# 61. QUIC file transfer

You will build `quiver`, a file server and client that talk over QUIC: many files at once on one connection, uploads and downloads that are checked end to end, and a download that carries on while the client moves to a new network address. Along the way you decode QUIC's variable-length integers and packet headers by hand, so that the library is not a black box.

When you are done, you make certificates and serve a folder:

```console
$ quiver cert
wrote certs/ca.pem
wrote certs/ca.key
wrote certs/server.pem
wrote certs/server.key
$ quiver serve --dir shared
2026-12-27T09:00:00.000000Z  INFO quiver::server: listening on 127.0.0.1:4433
```

and move files from another terminal:

```console
$ quiver put notes.txt photo.jpg
f892c4f7dca76f5b774deff8cb9f5c57e4b00a2faec13ba5679293258f317dc8 12 notes.txt
32dda86c0d543a7d3857868a0e0c82144d23301a550fe9d70f703d190c083f37 48213 photo.jpg
$ quiver list
12 notes.txt
48213 photo.jpg
$ mkdir downloads
$ quiver get photo.jpg -o downloads --migrate-after 10000
2026-12-27T09:00:05.000000Z  INFO quiver::client: migrated from 0.0.0.0:53122 to 0.0.0.0:61044
32dda86c0d543a7d3857868a0e0c82144d23301a550fe9d70f703d190c083f37 48213 photo.jpg
```

Your addresses, and the digest of your own photo, will differ.

**Level:** Advanced · **Protocol:** QUIC, [RFC 9000](https://www.rfc-editor.org/rfc/rfc9000) and [RFC 9001](https://www.rfc-editor.org/rfc/rfc9001), carrying this tutorial's own QUIVER/1, both described in the [specification](SPEC.md)

## You will learn

- **What QUIC is made of**: variable-length integers, long and short headers, connection IDs
- **`quinn`**: endpoints, connections and ALPN with TLS 1.3 built in
- **Streams**: one request per stream, FIN as the end of a message, and why one slow stream does not hold up the rest
- **Cancelling**: `RESET_STREAM`, `STOP_SENDING` and application error codes
- **Flow control**: stream limits as backpressure
- **Connection migration**: what survives a change of address, and why
- **Designing a protocol** on top of a transport, with resume and end-to-end checks

`quinn` implements the transport. You never write packet protection, acknowledgements or congestion control.

## Before you start

- [Tutorial 50](https://github.com/1funct0ry/draugr/blob/main/tutorials/50-async-echo-chat/README.md): tokio tasks, `select!`, cancellation and graceful shutdown.
- [Tutorial 52](https://github.com/1funct0ry/draugr/blob/main/tutorials/52-tls-proxy/README.md): certificates, authorities, names and ALPN.
- [Tutorial 7](https://github.com/1funct0ry/draugr/blob/main/tutorials/07-file-transfer/README.md), or the same ground: safe file names, temporary files and publishing by rename.
- A stable Rust toolchain with edition 2024, **1.85 or newer**, on macOS or Linux.
- `xxd` and `shasum` (or `sha256sum`) for the checks.
- A clone of the Draugr repository, which holds the test harness.

This guide does not assume you have code from earlier tutorials. You start from an empty directory.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
