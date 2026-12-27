# 26. Mail sender with attachments

You will build `missive`, an SMTP submission client that composes MIME messages with text, HTML, and file attachments, encodes them in Base64 and Quoted-Printable from scratch, and delivers them using SMTP AUTH (`PLAIN` and `LOGIN`). It speaks directly to `postbox` from [tutorial 24](https://github.com/1funct0ry/draugr/blob/main/ROADMAP.md) as well as standard mail submission servers.

When you are done, you can do this:

```console
$ missive send --host 127.0.0.1 --port 2525 \
    --from alice@example.com --to bob@example.com \
    --subject "Quarterly report" \
    --body "Please see the attached PDF." \
    --attach report.pdf
OK: message delivered
```

That is `postbox` answering. `postbox` has no `AUTH`, so leave `-u` off when you send to it; the guide shows how to try authentication against a stand-in server.

and inspect the exact wire message without connecting:

```console
$ missive compose --from alice@example.com --to bob@example.com \
    --subject "Café notes" --body "See you at 10:00 — café."
```

**Level:** Intermediate · **Protocol:** MIME ([RFC 2045](https://www.rfc-editor.org/rfc/rfc2045), [RFC 2046](https://www.rfc-editor.org/rfc/rfc2046), [RFC 2047](https://www.rfc-editor.org/rfc/rfc2047), [RFC 2183](https://www.rfc-editor.org/rfc/rfc2183)) and SMTP AUTH ([RFC 4954](https://www.rfc-editor.org/rfc/rfc4954), [RFC 4616](https://www.rfc-editor.org/rfc/rfc4616)) over SMTP ([RFC 5321](https://www.rfc-editor.org/rfc/rfc5321), [RFC 5322](https://www.rfc-editor.org/rfc/rfc5322), [RFC 6409](https://www.rfc-editor.org/rfc/rfc6409)), described in the [specification](SPEC.md#protocol)

## You will learn

- **Content-Transfer-Encodings from scratch**: implementing Base64 and Quoted-Printable with strict 76-character line wrapping, trailing-whitespace escaping, soft line breaks, and CRLF canonicalization
- **MIME message trees**: building single-part messages, `multipart/alternative` (plain + HTML), and nested `multipart/mixed` with attachments, safe `filename` parameters, and collision-free boundaries
- **Header encoding and safety**: RFC 2047 Q-encoding for non-ASCII `Subject` values and rejecting header injection
- **SMTP AUTH (`PLAIN` and `LOGIN`)**: capability discovery via `EHLO`, initial-response vs two-step exchanges, secret redaction, and refusing cleartext passwords to non-loopback hosts
- **Client delivery semantics**: respecting server `SIZE`, dot-stuffing, all-or-nothing `RCPT`, and treating `DATA`'s `250` reply as the commit point

## Before you start

- [Tutorial 22](https://github.com/1funct0ry/draugr/blob/main/ROADMAP.md) (POP3 client) and [tutorial 24](https://github.com/1funct0ry/draugr/blob/main/ROADMAP.md) (SMTP server), or equivalent ground: `TcpStream`, persistent line buffering, deadlines, `clap`, `serde`/`toml`, `thiserror`, `anyhow`, and `ctrlc`.
- A stable Rust toolchain with edition 2024.
- `python3` and `nc` (netcat) for manual checks; running `postbox` from tutorial 24 lets you test end-to-end delivery into a real spool. The harness's Ctrl-C checks need macOS or Linux.
- A clone of the Draugr repository, which holds the test harness.

This guide starts from an empty directory; you do not need code from earlier tutorials.

> `missive` has no TLS (`STARTTLS`), so credentials and mail travel in clear text. Use it only against `127.0.0.1` or test servers you trust; never pass a real mail password over a network.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
