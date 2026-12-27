# 28. NNTP server

You will build `gazette`, a news server. It speaks NNTP, the protocol behind Usenet: readers browse named groups, fetch articles by number or by id, and post replies. Everything is kept on disk, indexed several ways at once.

When you are done, you can do this:

```console
$ gazette group add --description "General testing" misc.test
$ gazette serve
[2026-12-26T09:00:00Z INFO  gazette::server] listening on 127.0.0.1:1119
```

and, in another terminal:

```console
$ printf 'POST\r\nFrom: alice@example.com\r\nNewsgroups: misc.test\r\nSubject: hello\r\n\r\nHi all.\r\n.\r\nGROUP misc.test\r\nBODY\r\nQUIT\r\n' | nc 127.0.0.1 1119
200 localhost gazette ready, posting allowed
340 Send article
240 Article received
211 1 1 1 misc.test
222 1 <1798275600.000000000.4242.0@localhost>
Hi all.
.
205 Closing connection
```

(The message-id is generated, so yours will differ.)

**Level:** Intermediate · **Protocol:** NNTP, [RFC 3977](https://www.rfc-editor.org/rfc/rfc3977), with articles as in [RFC 5536](https://www.rfc-editor.org/rfc/rfc5536), described in the [specification](SPEC.md#protocol)

## You will learn

- **Article storage**: keeping many small documents on disk so that a crash never leaves one half written
- **Indexing**: finding the same article by message-id, by group and number, and by arrival time
- **Stable identifiers**: numbers that only go up and are never used twice, even after deletion and restart
- **Readers and writers**: many clients reading while others post, without duplicate numbers or ids
- **File locks**: keeping two processes from changing the same data

## Before you start

- [Tutorial 24](https://github.com/1funct0ry/draugr/blob/main/tutorials/24-smtp-server/README.md), or the same ground: a threaded line server with bounded reading, dot-stuffed blocks, a spool with atomic writes, deadlines and graceful shutdown.
- [Tutorial 16](https://github.com/1funct0ry/draugr/blob/main/tutorials/16-kv-store/README.md), or the same ground: state shared between threads with `RwLock`.
- Rust **1.89 or newer**, for file locks in the standard library.
- `nc` for the checks. Optionally Python 3.12 or older, whose `nntplib` is a ready-made NNTP client.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
