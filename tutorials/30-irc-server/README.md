# 30. IRC server

You will build `parley`, a server for Internet Relay Chat. Any IRC client can connect to it: people pick a nickname, join channels, talk, set topics, hand out operator status and ban pests. It is one of the oldest chat protocols still in daily use, and after this tutorial your program will be on the other end of it.

When you are done, you can do this:

```console
$ parley serve
[2026-12-26T09:00:00Z INFO  parley::server] listening on 127.0.0.1:6667
```

then point `irssi` or `weechat` at it, or just use `nc`:

```console
$ printf 'NICK alice\r\nUSER al 0 * :Alice\r\nJOIN #rust\r\nPRIVMSG alice :it works\r\nQUIT\r\n' | nc 127.0.0.1 6667
:irc.localhost 001 alice :Welcome to the Internet Relay Network alice!al@127.0.0.1
:irc.localhost 002 alice :Your host is irc.localhost, running version parley-1
...
:irc.localhost 422 alice :MOTD File is missing
:alice!al@127.0.0.1 JOIN #rust
:irc.localhost 353 alice = #rust :@alice
:irc.localhost 366 alice #rust :End of NAMES list
:alice!al@127.0.0.1 PRIVMSG alice :it works
ERROR :Closing Link: 127.0.0.1 (Client Quit)
```

**Level:** Intermediate · **Protocol:** IRC, [RFC 2812](https://www.rfc-editor.org/rfc/rfc2812) with channels as in [RFC 2811](https://www.rfc-editor.org/rfc/rfc2811), described in the [specification](SPEC.md#protocol)

## You will learn

- **Routing**: deciding, for each message, exactly which connections receive it
- **Shared relationships**: users, nicknames, channels and membership that must always agree with each other
- **Keepalives**: finding out that a silent connection is dead by asking it
- **Flood control**: slowing down a greedy client without disconnecting it or hurting the others
- **A real protocol with real clients**: registration, numeric replies, and the habits the RFC does not mention

## Before you start

- [Tutorial 17](https://github.com/1funct0ry/draugr/blob/main/tutorials/17-chat/README.md), or the same ground: a reader and a writer thread for each connection, joined by a bounded queue, slow-client removal and graceful shutdown. This tutorial builds on that design and does not teach it again from the start.
- [Tutorial 24](https://github.com/1funct0ry/draugr/blob/main/tutorials/24-smtp-server/README.md), or the same ground: a line-based server with bounded lines, sessions that move through states, and settings from flags, environment and file.
- A stable Rust toolchain with edition 2024 (Rust 1.88 or newer).
- `nc` (netcat). The harness's Ctrl-C checks need macOS or Linux.
- Optionally `irssi` or `weechat`, to use your server as people would.
- A clone of the Draugr repository, which holds the test harness.

This guide does not assume you have code from earlier tutorials. You start from an empty directory.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
