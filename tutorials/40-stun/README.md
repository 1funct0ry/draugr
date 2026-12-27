# 40. STUN client and server

You will build `glimpse`, which tells a program what it looks like from outside. Behind a home router your machine has one address, and the world sees another. **STUN** finds out which, and it is the first thing a video call or a peer-to-peer game does before it tries to connect anyone.

When you are done, one terminal runs the server:

```console
$ glimpse serve
[2026-12-26T09:00:00Z INFO  glimpse::server] listening on 127.0.0.1:3478
```

and another asks it who it is:

```console
$ glimpse query
127.0.0.1:52114
$ glimpse query --transport tcp --username alice --password wrong
glimpse: error 401: Unauthenticated
$ glimpse probe stun.example.net:3478 stun.example.org:3478
local 192.168.1.20:40212
mapped 198.51.100.7:40212 from 203.0.113.1:3478
mapped 198.51.100.7:40212 from 203.0.113.2:3478
mapping: endpoint-independent
```

(The second command assumes the server has credentials, and the last one uses made-up names and addresses.)

**Level:** Intermediate · **Protocol:** STUN, [RFC 8489](https://www.rfc-editor.org/rfc/rfc8489), described in the [specification](SPEC.md#protocol)

## You will learn

- **NAT**: why your address is not what you think, and how two kinds of mapping differ
- **Type-length-value encoding**: a binary format that can grow without breaking old readers
- **XOR obfuscation and checksums**: `XOR-MAPPED-ADDRESS` and CRC-32
- **Message authentication**: HMAC, constant-time comparison and signing a message that contains its own signature
- **Retransmission with backoff** as a client's whole reliability story
- **One protocol on two transports**, sharing everything but the framing

## Before you start

- [Tutorial 19](https://github.com/1funct0ry/draugr/blob/main/tutorials/19-sntp/README.md), or the same ground: a binary UDP protocol with `to_be_bytes` and `from_be_bytes`.
- [Tutorial 23](https://github.com/1funct0ry/draugr/blob/main/tutorials/23-tftp/README.md), or the same ground: retransmitting over UDP.
- A stable Rust toolchain with edition 2024, Rust 1.88 or newer.
- `nc` and `xxd` for the checks. The harness's Ctrl-C checks need macOS or Linux.
- A clone of the Draugr repository, which holds the test harness.

This guide does not assume you have code from earlier tutorials. You start from an empty directory.

> Keep the server on `127.0.0.1`. A STUN server open to the Internet answers anyone, including with a forged source address.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
