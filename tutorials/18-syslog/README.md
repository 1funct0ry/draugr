# 18. Syslog sender and collector

You will build `syslogr`, which sends log messages in the **syslog** format and collects them. Syslog is how routers, servers and daemons have reported what they are doing for decades. A message is one structured line: how bad it is, when, from where, from what program, and what happened. You write both ends, and both of the ways it travels.

When you are done, you can do this:

```console
$ syslogr collect
[2026-12-26T09:00:00Z INFO  syslogr::collect] listening on udp 127.0.0.1:5514
[2026-12-26T09:00:00Z INFO  syslogr::collect] listening on tcp 127.0.0.1:5514
```

and, in another terminal:

```console
$ syslogr send --severity err --app-name shop --sd 'order@32473 id=1017' 'payment failed'
```

The first terminal shows:

```text
user.err 2026-12-26T09:00:01.482113Z myhost shop 41235 - [order@32473 id="1017"] payment failed
```

**Level:** Beginner · **Protocol:** [RFC 5424](https://www.rfc-editor.org/rfc/rfc5424) (the message), [RFC 5426](https://www.rfc-editor.org/rfc/rfc5426) (UDP), [RFC 6587](https://www.rfc-editor.org/rfc/rfc6587) (TCP)

## You will learn

- **Structured messages**: writing and strictly parsing a format with fixed fields, nil values, escaping and a byte order mark
- **One format, two transports**: what a datagram gives you for free, and what you must add to a stream (octet counting and delimiters)
- **Logs as hostile input**: keeping one message to one line, whatever it holds

## Before you start

- [Tutorial 7](https://github.com/1funct0ry/draugr/blob/main/tutorials/07-file-transfer/README.md), or the same ground: length-prefixed framing over TCP.
- [Tutorial 5](https://github.com/1funct0ry/draugr/blob/main/tutorials/05-udp-ping/README.md), or the same ground: `UdpSocket` and datagram boundaries.
- [Tutorial 17](https://github.com/1funct0ry/draugr/blob/main/tutorials/17-chat/README.md), or the same ground: a thread per connection with a cap, bounded channels and graceful shutdown.
- A stable Rust toolchain with edition 2024 (Rust 1.87 or newer).
- `nc` (netcat). The harness's Ctrl-C checks need macOS or Linux.
- A clone of the Draugr repository, which holds the test harness.

This guide does not assume you have code from earlier tutorials. You start from an empty directory.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
