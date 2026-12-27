# 02. Discard and chargen

You will build `firehose`, a tool that pours bytes into a TCP connection or out of one, and tells you how fast they went. It contains two servers and two clients:

```console
$ firehose send --bytes 104857600
sent 104857600 bytes in 0.043s (2306.85 MiB/s)

$ firehose recv
!"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\]^_`abcdefgh
"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\]^_`abcdefghi
...
```

(Your numbers will differ.) Both services date from 1983 and are still the simplest way to test a network path. They have no messages at all, which leaves you free to concentrate on moving bytes well.

**Level:** Beginner · **Protocols:** [RFC 863 (Discard)](https://www.rfc-editor.org/rfc/rfc863.html), [RFC 864 (Character Generator)](https://www.rfc-editor.org/rfc/rfc864.html), TCP only

## You will learn

- How block size affects throughput, and how to measure it
- Partial writes: what `write` really promises
- The many ways a peer can disappear, and telling them apart from real failures
- Sending an endless, generated stream
- Timeouts for a peer that stops reading

## Before you start

- [Tutorial 01](https://github.com/1funct0ry/draugr/blob/main/tutorials/01-echo/README.md), or the same ground: TCP listen, accept and connect, `Read` and `Write`, a `clap` command line, `thiserror` and `anyhow`, socket timeouts and stopping on Ctrl-C.
- A stable Rust toolchain (2024 edition).
- `nc` (netcat) and `head`, used in the checks.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
