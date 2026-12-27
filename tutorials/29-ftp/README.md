# 29. FTP server and client

You will build `porter`, one of the oldest useful programs on the internet: a file transfer server and its command line client. It speaks FTP, so `curl` and any FTP client can talk to your server, and your client can talk to other people's servers. FTP's unusual feature is that commands travel on one connection and every file travels on another.

When you are done, one terminal serves a folder:

```console
$ porter serve --root shared --config porter.toml
[2026-12-26T09:00:00Z INFO  porter::server] listening on 127.0.0.1:2121
```

and another moves files:

```console
$ export PORTER_USER=alice PORTER_PASSWORD=wonderland
$ porter put report.txt
$ porter ls
drwxr-xr-x 1 ftp ftp 0 Dec 26 2026 docs
-rw-r--r-- 1 ftp ftp 6 Dec 26 2026 notes.txt
-rw-r--r-- 1 ftp ftp 18 Dec 26 2026 report.txt
$ porter get notes.txt -o -
hello
$ curl -u alice:wonderland ftp://127.0.0.1:2121/report.txt
quarterly figures
```

(Your dates will differ.)

**Level:** Intermediate · **Protocol:** FTP, [RFC 959](https://www.rfc-editor.org/rfc/rfc959) with [RFC 2428](https://www.rfc-editor.org/rfc/rfc2428) and parts of [RFC 3659](https://www.rfc-editor.org/rfc/rfc3659), described in the [specification](SPEC.md#protocol)

## You will learn

- **Two connections per conversation**: a long-lived control channel, and a short data channel for each transfer
- **Passive and active mode**: who listens and who connects, and why firewalls care
- **Reply codes as a protocol of their own**, including replies that span lines and commands answered twice
- **Ending a message by closing**, and what that cannot tell you
- **Path safety and abuse**: keeping clients inside one folder, and refusing to be used against third parties

## Before you start

- [Tutorial 24](https://github.com/1funct0ry/draugr/blob/main/tutorials/24-smtp-server/README.md), or the same ground: a threaded line server with bounded reading, sessions with state, atomic file writes, timeouts and graceful shutdown. [Tutorial 22](https://github.com/1funct0ry/draugr/blob/main/tutorials/22-pop3-client/README.md) helps with the client half.
- A stable Rust toolchain with edition 2024, Rust 1.85 or newer.
- `nc` (netcat), `curl` and `cmp`. The symbolic link and Ctrl-C checks need macOS or Linux.
- A clone of the Draugr repository, which holds the test harness.

This guide does not assume you have code from earlier tutorials. You start from an empty directory.

Run `porter` only on your own machine or a network you control. FTP sends passwords in clear text.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
