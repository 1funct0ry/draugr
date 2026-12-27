# 10. WHOIS client and server

You will build `nicname`, a WHOIS client and server. The client asks who is behind a domain or an address, and when a server says "ask them instead", it does. The server answers from a file you write, and can do the same pointing.

With two copies of your server running, one that knows only who is responsible for `lab` and one that knows the hosts in it:

```console
$ nicname query host.lab --server 127.0.0.1 --port 4343
refer: 127.0.0.1:4344
% referred to 127.0.0.1:4344
domain:       HOST.LAB
status:       ACTIVE
```

It is also a real tool. With no `--server` it asks IANA, the top of the internet's directory, and follows where that leads:

```console
$ nicname query google.com
```

**Level:** Beginner · **Protocol:** WHOIS, [RFC 3912](https://www.rfc-editor.org/rfc/rfc3912)

## You will learn

- **DNS resolution**: turning a host name into addresses, why there is often more than one, and what to do when one does not answer
- **Referrals**: a lookup that continues on another server, and how to stop it going round for ever
- **Distrust of servers**: a reply that tells your program where to connect next is input, and dangerous input

## Before you start

- Tutorials 01 to 09, or the same ground: TCP clients and servers with `std::net`, a thread per connection, deadlines, half-close, request parsing with error replies, `clap`, `thiserror`, `anyhow`, TOML with `serde`, and `ctrlc`.
- Basic Rust: ownership, `Result` and `?`, enums, traits, iterators.
- A stable Rust toolchain with edition 2024, Rust 1.85 or newer.
- `nc` (netcat), `xxd` and `whois`. The harness's Ctrl-C checks need macOS or Linux.
- A clone of the Draugr repository, which holds the test harness.

This guide does not assume you have code from earlier tutorials. You start from an empty directory.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
