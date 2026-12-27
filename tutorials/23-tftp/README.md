# 23. TFTP client and server

You will build `tote`, which carries files over UDP. It speaks TFTP, the Trivial File Transfer Protocol that network devices still use to fetch their boot files and to save their configurations. UDP loses, repeats and reorders packets and tells nobody, so this time the reliability is yours to build.

When you are done, one terminal serves a directory:

```console
$ tote serve --root files --writable
[2026-12-26T09:00:00Z INFO  tote] listening on 127.0.0.1:6969
```

and another moves files in and out of it:

```console
$ tote put report.pdf
sent 1482200 bytes
$ tote get report.pdf copy.pdf
received 1482200 bytes
```

Other people's programs work with it too:

```console
$ curl -s -o copy.pdf tftp://127.0.0.1:6969/report.pdf
```

**Level:** Intermediate · **Protocol:** TFTP, [RFC 1350](https://www.rfc-editor.org/rfc/rfc1350) (with the fixes of [RFC 1123, section 4.2](https://www.rfc-editor.org/rfc/rfc1123#section-4.2))

## You will learn

- **Reliability over UDP**: acknowledgments, lock step, and why a file arrives whole even when packets do not
- **Retransmission**: timers, exponential backoff, giving up, and the famous bug where a protocol doubles its own traffic
- **Session identity without a connection**: telling your peer from a stranger by address and port
- **All-or-nothing files**: never leaving half an upload behind

## Before you start

- [Tutorial 05](https://github.com/1funct0ry/draugr/blob/main/tutorials/05-udp-ping/README.md) and those before it, or the same ground: UDP with `std::net::UdpSocket`, timeouts, `clap`, `thiserror`, `anyhow`, TOML with `serde`, and `ctrlc`.
- [Tutorial 12](https://github.com/1funct0ry/draugr/blob/main/tutorials/12-gopher/README.md) introduced serving files without letting a client escape the directory, and [tutorial 17](https://github.com/1funct0ry/draugr/blob/main/tutorials/17-chat/README.md) threads with graceful shutdown. Both return here.
- Basic Rust: ownership, `Result` and `?`, enums with data, traits, and the `Read` and `Write` traits.
- A stable Rust toolchain with edition 2024, Rust 1.88 or newer.
- `curl` built with TFTP support (`curl --version` lists `tftp` under Protocols), `xxd` and [`socat`](http://www.dest-unreach.org/socat/) (`brew install socat` or `sudo apt install socat`). The harness's Ctrl-C checks need macOS or Linux.
- A clone of the Draugr repository, which holds the test harness.

This guide does not assume you have code from earlier tutorials. You start from an empty directory.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
