# 33. SOCKS5 proxy

You will build `socksd`, a SOCKS5 proxy that browsers, `curl`, `ssh` and many other programs can send their connections through. The client says where it wants to go; your proxy checks who is asking, connects, and relays.

Start it with a user:

```console
$ SOCKSD_USER=alice:s3cret socksd serve
[... INFO  socksd::server] listening on 127.0.0.1:1080
```

and send a web request through it, to a server on your own machine:

```console
$ curl --socks5-hostname 127.0.0.1:1080 --proxy-user alice:s3cret http://127.0.0.1:8000/hello.txt
hello through the proxy
```

The proxy logs the session when it ends:

```text
closed 127.0.0.1:52744 -> 127.0.0.1:8000 user alice: 86 bytes up, 210 bytes down, done
```

**Level:** Intermediate · **Protocol:** SOCKS5, [RFC 1928](https://www.rfc-editor.org/rfc/rfc1928) and [RFC 1929](https://www.rfc-editor.org/rfc/rfc1929)

## You will learn

- **Negotiation**: a client offering choices and a server picking one, before any real work
- **Authentication**: checking a password without leaking what you know
- **Binary messages of varying length**, read from a stream exactly, not one byte more
- **Turning errors into protocol answers**, and closing so that the answer arrives
- **Protecting what your proxy can reach**: why the rule applies to addresses, not names
- **Backpressure**: relaying any amount of data through a small, fixed buffer

## Before you start

- [Tutorial 03](https://github.com/1funct0ry/draugr/blob/main/tutorials/03-quote-of-the-day/README.md) and those before it, or the same ground: TCP with `std::net`, a thread per connection, `clap`, `thiserror`, `anyhow` and TOML with `serde`.
- Helpful but not required: [tutorial 20](https://github.com/1funct0ry/draugr/blob/main/tutorials/20-port-forwarder/README.md), whose relay you meet again here.
- Basic Rust: ownership, `Result` and `?`, enums with data, slices and traits.
- A stable Rust toolchain with edition 2024, Rust 1.88 or newer.
- `curl`, `nc`, `xxd` and `python3`. The harness's Ctrl-C checks need macOS or Linux.
- A clone of the Draugr repository, which holds the test harness.

This guide does not assume you have code from earlier tutorials. You start from an empty directory.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
