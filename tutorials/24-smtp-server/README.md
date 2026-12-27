# 24. SMTP server

You will build `postbox`, a server that receives mail. It speaks SMTP, the protocol that has carried email between computers since the 1980s, accepts messages for your own domains, and keeps each one as a file in a spool. Any mail client or library can talk to it.

When you are done, you can do this:

```console
$ postbox serve --hostname mail.example.com --domain example.com
[2026-12-26T09:00:00Z INFO  postbox::server] listening on 127.0.0.1:2525
```

and, in another terminal, with a standard tool:

```console
$ printf 'From: bob@example.org\nSubject: hello\n\nHi Alice.\n' > msg.eml
$ curl -s --crlf smtp://127.0.0.1:2525/laptop --mail-from bob@example.org --mail-rcpt alice@example.com -T msg.eml
$ postbox list
alice@example.com	1	52	<bob@example.org>	hello
```

**Level:** Intermediate · **Protocol:** SMTP, [RFC 5321](https://www.rfc-editor.org/rfc/rfc5321), with messages as in [RFC 5322](https://www.rfc-editor.org/rfc/rfc5322), described in the [specification](SPEC.md#protocol)

## You will learn

- **Session state**: a protocol where what a command means, and whether it is allowed, depends on what came before
- **Spooling**: taking responsibility for data, so that once you have said "yes" it is not lost, half written or overwritten
- **Limits**: bounding every line, message, list and session that a stranger can make you hold
- **Hostile input**: dot-stuffing, header injection, path traversal, open relays and SMTP smuggling

## Before you start

- [Tutorial 17](https://github.com/1funct0ry/draugr/blob/main/tutorials/17-chat/README.md), or the same ground: a thread per connection, lines split across reads, deadlines and a graceful shutdown.
- [Tutorial 13](https://github.com/1funct0ry/draugr/blob/main/tutorials/13-dict/README.md), or the same ground: reply codes, and a block of text ended by a line holding one dot.
- A stable Rust toolchain with edition 2024.
- `nc` (netcat), `curl` and `python3` for the checks; [`swaks`](https://jetmore.org/john/code/swaks/) is a handy extra. The harness's Ctrl-C checks need macOS or Linux.
- A clone of the Draugr repository, which holds the test harness.

This guide does not assume you have code from earlier tutorials. You start from an empty directory.

> `postbox` has no encryption, no authentication and no spam checks. Run it on `127.0.0.1`, and do not expose it to the Internet.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
