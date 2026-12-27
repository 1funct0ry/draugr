# 31. DNS resolver and server

You will build `signpost`: the thing that turns names into addresses, from three sides. It serves your own zones, it finds any other name by walking the tree from the root, and it asks questions like a small `dig`. Every byte of the protocol is yours to read and write.

When you are done, you can do this:

```console
$ signpost serve --zone example.zone --root 198.41.0.4
[2026-12-26T09:00:00Z INFO  signpost::server] listening on 127.0.0.1:5300
```

and, in another terminal:

```console
$ signpost query alias.example.com
;; status: NOERROR, flags: qr aa rd ra
;; ANSWER
alias.example.com. 300 IN CNAME www.example.com.
www.example.com. 300 IN A 192.0.2.10
www.example.com. 300 IN A 192.0.2.11
$ signpost query www.rust-lang.org
;; status: NOERROR, flags: qr rd ra
;; ANSWER
www.rust-lang.org. 300 IN CNAME ...
```

(The second answer comes from the real Internet, so yours will differ.)

**Level:** Intermediate · **Protocol:** DNS, [RFC 1034](https://www.rfc-editor.org/rfc/rfc1034) and [RFC 1035](https://www.rfc-editor.org/rfc/rfc1035), described in the [specification](SPEC.md#protocol)

## You will learn

- **Binary parsing** of a format with variable-length parts, from a sender you do not trust
- **Name compression**: pointers inside a message, how to read them safely and how to write them
- **Delegation**: how one name tree is split across many servers, and how to walk it
- **Caching**: lifetimes, negative answers, bounded size and why a cache must be picky about what it believes
- **One protocol, two transports**: the same messages over UDP and TCP, and moving between them

## Before you start

- [Tutorial 19](https://github.com/1funct0ry/draugr/blob/main/tutorials/19-sntp/README.md), or the same ground: binary layouts with `to_be_bytes` and `from_be_bytes`, and a UDP server.
- [Tutorial 23](https://github.com/1funct0ry/draugr/blob/main/tutorials/23-tftp/README.md), or the same ground: timeouts, retransmission and ignoring packets that do not belong.
- A threaded TCP server with limits and graceful shutdown, as in [tutorial 24](https://github.com/1funct0ry/draugr/blob/main/tutorials/24-smtp-server/README.md).
- Rust 1.89 or newer, `nc` and `dig` (part of BIND tools: preinstalled on macOS, `dnsutils` or `bind-utils` on Linux).

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
