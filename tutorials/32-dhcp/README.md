# 32. DHCP server and test client

You will build `lessor`, which lends IP addresses. It speaks DHCP, the protocol your laptop uses every time it joins a network. You write both ends: a server that keeps a pool of addresses and a database of who holds which, and a client that asks for one and shows what it was given.

When you are done, one terminal runs a server:

```console
$ lessor serve --router 192.168.50.1 --dns 192.168.50.1 --domain lab.test
[2026-12-26T09:00:00Z INFO  lessor] listening on 127.0.0.1:6767
```

and another gets a lease from it:

```console
$ lessor lease --hostname laptop
address: 192.168.50.100
server: 127.0.0.1
subnet-mask: 255.255.255.0
router: 192.168.50.1
dns: 192.168.50.1
domain: lab.test
lease-time: 3600
renew-after: 1800
rebind-after: 3150
$ lessor leases
192.168.50.100 mac:02:00:00:00:00:01 bound laptop 3601
```

Everything runs on your own machine, with no administrator rights and no risk to your network.

**Level:** Intermediate · **Protocol:** DHCP, [RFC 2131](https://www.rfc-editor.org/rfc/rfc2131) and [RFC 2132](https://www.rfc-editor.org/rfc/rfc2132)

## You will learn

- **A fixed binary header with tagged options**: a layout with byte offsets followed by a list of code, length, value
- **Leases**: lending something that comes back by itself, and why time, not the client, has the last word
- **Broadcast protocols**: talking before you have an address, and where a reply can possibly go
- **A state machine told apart by fields**: one message type with four meanings
- **Durable state**: a database that survives a crash, written before you make a promise

## Before you start

- [Tutorial 05](https://github.com/1funct0ry/draugr/blob/main/tutorials/05-udp-ping/README.md) and those before it, or the same ground: UDP with `std::net::UdpSocket`, timeouts, `clap`, `thiserror`, `anyhow`, TOML with `serde`, and `ctrlc`.
- Useful but not required: byte layouts from [tutorial 19](https://github.com/1funct0ry/draugr/blob/main/tutorials/19-sntp/README.md), retransmission from [tutorial 23](https://github.com/1funct0ry/draugr/blob/main/tutorials/23-tftp/README.md), and broadcast from [tutorial 21](https://github.com/1funct0ry/draugr/blob/main/tutorials/21-lan-discovery/README.md).
- Basic Rust: ownership, `Result` and `?`, enums with data, slices and traits.
- A stable Rust toolchain with edition 2024, Rust 1.88 or newer.
- `xxd` and [`socat`](http://www.dest-unreach.org/socat/) (`brew install socat` or `sudo apt install socat`). The harness's Ctrl-C checks need macOS or Linux.
- A clone of the Draugr repository, which holds the test harness.

This guide does not assume you have code from earlier tutorials. You start from an empty directory.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
