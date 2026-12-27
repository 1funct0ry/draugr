# 41. RADIUS server and test client

You will build `warden`: the server that answers when a Wi-Fi access point or VPN gateway asks "may this user come in?", and a client that asks it. The protocol is **RADIUS**, a small binary protocol over UDP in which both sides prove themselves with a **shared secret** that is never sent.

When you are done, one terminal runs the server:

```console
$ warden serve --config warden.toml
[2026-12-26T09:00:00Z WARN  warden::config] client 127.0.0.1: the secret is shorter than 16 bytes
[2026-12-26T09:00:00Z INFO  warden] listening on 127.0.0.1:1812
```

and another logs in:

```console
$ export WARDEN_SECRET=testing123
$ warden auth flopsy --password arctangent --answer 246810
Access-Challenge
Reply-Message: Enter your code
State: 0x9a1c5e207bd34f0b88a26c41d0e7f513
Access-Accept
Service-Type: 2
Framed-IP-Address: 10.0.0.7
Reply-Message: Welcome, flopsy
Session-Timeout: 3600
Vendor-Specific: 32473/1 netadmin
```

(The `State` is random, so yours differs.)

**Level:** Intermediate · **Protocol:** [RFC 2865](https://www.rfc-editor.org/rfc/rfc2865), with [Message-Authenticator](https://www.rfc-editor.org/rfc/rfc3579#section-3.2) and [duplicate detection](https://www.rfc-editor.org/rfc/rfc5080#section-2.2)

## You will learn

- **Shared secrets**: proving who sent a message without sending the secret, with MD5 digests and HMAC
- **Attribute encoding**: type-length-value lists, nested vendor attributes, and parsing them without trusting a single length
- **Password handling**: PAP hiding, CHAP responses, constant-time comparison, and what never to log
- **Challenge and response**: a login that takes two exchanges over a protocol with no connections
- **Request and reply over UDP**: retransmission with backoff on one side, a cache of replies on the other
- **Reading security history**: why a 2024 attack changed what a 1997 protocol must send

## Before you start

- [Tutorial 23](https://github.com/1funct0ry/draugr/blob/main/tutorials/23-tftp/README.md), or the same ground: a reliable exchange over UDP with timeouts and retransmission.
- [Tutorial 31](https://github.com/1funct0ry/draugr/blob/main/tutorials/31-dns/README.md) or [32](https://github.com/1funct0ry/draugr/blob/main/tutorials/32-dhcp/README.md), or the same ground: parsing a binary datagram safely.
- A stable Rust toolchain with edition 2024, Rust 1.88 or newer.
- `nc` (netcat) and `xxd` for some checks. The harness's Ctrl-C checks need macOS or Linux.
- A clone of the Draugr repository, which holds the test harness.

This guide does not assume you have code from earlier tutorials. You start from an empty directory.

> RADIUS over UDP is weak by today's standards. Keep the server on `127.0.0.1` and use made-up passwords.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
