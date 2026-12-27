# 27. IMAP server

You will build `mailroom`, an IMAP server for the mail spool written by `postbox` in [tutorial 24](https://github.com/1funct0ry/draugr/blob/main/ROADMAP.md). Mail stays on the server: each message has a permanent identifier and flags such as "seen" and "deleted", several clients can have the same mailbox open, and each hears what the others changed.

When you are done, you can do this:

```console
$ mailroom serve --domain example.com --spool spool --users users.txt
[2026-12-26T09:00:00Z INFO  mailroom::server] listening on 127.0.0.1:1143
```

and, in another terminal, with `curl`:

```console
$ curl -s "imap://127.0.0.1:1143/INBOX;UID=1" --user alice:secret
From: bob@example.org
Subject: hello

Hi Alice.
```

**Level:** Intermediate · **Protocol:** IMAP4rev2, [RFC 9051](https://www.rfc-editor.org/rfc/rfc9051), a subset described in the [specification](SPEC.md#protocol)

## You will learn

- **Tagged commands**: matching replies to requests, and the difference between answers and unsolicited news
- **Literals**: length-prefixed data in the middle of a line protocol, with a server that says when to send it
- **Stable identity**: giving permanent UIDs to files that have none, and replacing a state file without ever corrupting it
- **Shared mailboxes**: many sessions over one set of data, each with its own view, without holding a lock while writing to a socket

## Before you start

- [Tutorial 24](https://github.com/1funct0ry/draugr/blob/main/ROADMAP.md) (SMTP server) and [tutorial 25](https://github.com/1funct0ry/draugr/blob/main/ROADMAP.md) (POP3 server), or equivalent ground: bounded CRLF line reading, thread-per-connection servers, deadlines, graceful shutdown, a users file, `clap`, `serde`/`toml`, `thiserror` and `anyhow`.
- Rust 1.89 or newer with edition 2024 (`std::fs::File::try_lock`).
- `nc` (netcat), `curl` and `python3` for manual checks. The harness's Ctrl-C checks need macOS or Linux.
- A clone of the Draugr repository, which holds the test harness.

This guide starts from an empty directory.

> `mailroom` has no TLS, so passwords and mail travel in clear text. Bind to `127.0.0.1` and never use real mail passwords.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
