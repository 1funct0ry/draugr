# 14. HTTP client

You will build `httpr`, a command line HTTP client in the spirit of `curl`. It speaks HTTP/1.1 over a plain `TcpStream`: you write the request, find where the response ends, decode chunked bodies and follow redirects yourself.

When you are done, you can do this:

```console
$ httpr -i http://127.0.0.1:8000/hello.txt
HTTP/1.0 200 OK
Server: SimpleHTTP/0.6 Python/3.13.0
Date: Sat, 26 Dec 2026 09:00:00 GMT
Content-type: text/plain
Content-Length: 6
Last-Modified: Sat, 26 Dec 2026 08:59:00 GMT

hello
$ httpr -L -o page.html http://127.0.0.1:8000/docs
$ httpr -f http://127.0.0.1:8000/nope
httpr: error: the server answered 404
```

**Level:** Beginner · **Protocol:** HTTP/1.1, [RFC 9110](https://www.rfc-editor.org/rfc/rfc9110) and [RFC 9112](https://www.rfc-editor.org/rfc/rfc9112)

## You will learn

- **Headers**: case-insensitive fields that describe a message, how to parse them from a server you do not control, and how to keep your own input from adding to them
- **Chunked bodies**: the length-prefixed framing HTTP uses when the length is not known in advance, and the other ways a body can end
- **Redirects**: following a response to another URL, resolving relative references, and deciding what must not be sent there

## Before you start

- [Tutorial 13](https://github.com/1funct0ry/draugr/blob/main/tutorials/13-dict/README.md), or the same ground: `TcpStream`, buffered reading across `read` calls, deadlines, filtering untrusted text, `clap`, `serde` with `toml`, `thiserror`, `anyhow` and `ctrlc`.
- [Tutorial 07](https://github.com/1funct0ry/draugr/blob/main/tutorials/07-file-transfer/README.md), or the same ground: streaming data larger than memory, and publishing a file only when it is complete.
- [Tutorial 10](https://github.com/1funct0ry/draugr/blob/main/tutorials/10-whois/README.md), or the same ground: resolving a name and trying each address.
- A stable Rust toolchain with edition 2024 (Rust 1.85 or newer).
- `nc` (netcat), used to play the server, `xxd`, and `python3`, whose built-in web server is something real to test against. The harness's Ctrl-C checks need macOS or Linux.
- A clone of the Draugr repository, which holds the test harness.

This guide does not assume you have code from earlier tutorials. You start from an empty directory.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
