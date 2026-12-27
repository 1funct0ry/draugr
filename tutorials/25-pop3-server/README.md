# 25. POP3 server

You will build `maildrop`, a POP3 server that serves the mail spool written by `postbox` in [tutorial 24](https://github.com/1funct0ry/draugr/blob/main/ROADMAP.md). Users log in, lock their mailbox exclusively, inspect and stream messages, mark messages for deletion, and commit removals only when they send `QUIT`. It talks to `popr` from [tutorial 22](https://github.com/1funct0ry/draugr/blob/main/ROADMAP.md) as well as standard clients such as `curl` and Python's `poplib`.

When you are done, you can do this:

```console
$ maildrop serve --hostname mail.example.com --domain example.com --spool spool --users users.txt
[2026-12-26T09:00:00Z INFO  maildrop::server] listening on 127.0.0.1:1110
```

and, in another terminal, with `curl`:

```console
$ curl -s pop3://127.0.0.1:1110/ --user alice:secret
1 52
2 59
```

**Level:** Intermediate · **Protocol:** POP3, [RFC 1939](https://www.rfc-editor.org/rfc/rfc1939), with [RFC 2449](https://www.rfc-editor.org/rfc/rfc2449) sections 4 and 8.1.2, described in the [specification](SPEC.md#protocol)

## You will learn

- **Mailbox locking**: combining an in-process set and `std::fs::File::try_lock` with an RAII guard so two sessions never modify the same maildrop at once, even across server processes
- **Serving the SMTP spool**: taking a consistent snapshot at login, numeric ordering, CRLF octet accounting, and isolating active sessions from newly delivered mail
- **Deferred commits**: keeping deletion marks purely in memory until `QUIT` enters `UPDATE`, so disconnects, timeouts, and Ctrl-C never lose mail
- **Credential safety**: constant-time password and digest comparison, avoiding user enumeration, and keeping passwords out of logs and command lines

## Before you start

- [Tutorial 22](https://github.com/1funct0ry/draugr/blob/main/ROADMAP.md) (POP3 client) and [tutorial 24](https://github.com/1funct0ry/draugr/blob/main/ROADMAP.md) (SMTP server), or equivalent ground: bounded CRLF line framing, dot-stuffing, thread-per-connection servers, deadlines, graceful shutdown, `clap`, `serde`/`toml`, `thiserror`, `anyhow`, and `ctrlc`.
- Rust 1.89 or newer with edition 2024 (`std::fs::File::try_lock` stabilized in Rust 1.89).
- `nc` (netcat), `curl`, and `python3` for manual checks. The harness's Ctrl-C checks need macOS or Linux.
- A clone of the Draugr repository, which holds the test harness.

This guide starts from an empty directory; you do not need code from earlier tutorials.

> `maildrop` has no TLS, so passwords and messages travel in clear text. Bind to `127.0.0.1` and never use real mail passwords.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
