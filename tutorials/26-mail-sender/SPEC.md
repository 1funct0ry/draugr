# 26. Mail sender with attachments: specification

## Scope

You build `missive`, a command-line SMTP submission client that composes standards-compliant MIME messages (including plain text, HTML, and binary attachments), implements Base64 and Quoted-Printable encodings itself, and delivers messages with optional SMTP authentication (`PLAIN` and `LOGIN`).

| Document | Defines |
|---|---|
| [RFC 2045](https://www.rfc-editor.org/rfc/rfc2045) | MIME Part One: `MIME-Version`, `Content-Type`, `Content-Transfer-Encoding`, Quoted-Printable, Base64 |
| [RFC 2046](https://www.rfc-editor.org/rfc/rfc2046) | MIME Part Two: `multipart/mixed`, `multipart/alternative`, boundary syntax |
| [RFC 2047](https://www.rfc-editor.org/rfc/rfc2047) | MIME Part Three: `encoded-word` for non-ASCII header text (Q-encoding) |
| [RFC 2183](https://www.rfc-editor.org/rfc/rfc2183) | `Content-Disposition` and the `filename` parameter |
| [RFC 4954](https://www.rfc-editor.org/rfc/rfc4954) | SMTP `AUTH` extension, challenges, abort (`*`), reply codes |
| [RFC 4616](https://www.rfc-editor.org/rfc/rfc4616) | SASL `PLAIN` mechanism |
| [RFC 5321](https://www.rfc-editor.org/rfc/rfc5321) | SMTP commands, multi-line replies, dot-stuffing, line limits |
| [RFC 5322](https://www.rfc-editor.org/rfc/rfc5322) | Message headers, `Date`, `Message-ID`, line length limits |
| [RFC 1870](https://www.rfc-editor.org/rfc/rfc1870) | SMTP `SIZE` extension |
| [RFC 6409](https://www.rfc-editor.org/rfc/rfc6409) | Message Submission for Mail (default port 587) |

**Implemented:**
- Subcommands `probe`, `compose`, `send`, and `encode` (`base64` / `qp`).
- RFC 2045 Base64 (section 6.8) and Quoted-Printable (section 6.7) encoding with 76-character CRLF wrapping.
- RFC 2047 Q-encoding for non-ASCII `Subject` headers (within the 75-character `encoded-word` limit).
- Single-part (`text/plain`, `text/html`), `multipart/alternative`, `multipart/mixed`, and nested `multipart/alternative` inside `multipart/mixed`.
- File attachments with `Content-Disposition: attachment; filename="..."` (RFC 2183), path stripping, filename sanitization, and extension-based media type detection.
- `Bcc` recipients delivered via `RCPT TO` without appearing in message headers.
- `EHLO` capability discovery (`SIZE`, `AUTH`, `8BITMIME`, `STARTTLS`) with `HELO` fallback on `500`/`502`.
- SMTP `AUTH PLAIN` (initial-response and two-step) and `AUTH LOGIN`, with cleartext refusal for non-loopback hosts and secret redaction in logs.
- Envelope delivery (`MAIL FROM`, `RCPT TO`, `DATA` with dot-stuffing, `QUIT`), local and server `SIZE` enforcement, bounded multi-line replies, deadlines, TOML config, and Ctrl-C handling.

**Left out:**
- **TLS** (`STARTTLS`, [RFC 3207](https://www.rfc-editor.org/rfc/rfc3207), and implicit TLS on port 465). `std` has no TLS; tutorial 52 covers TLS. `missive` records `STARTTLS` in `probe` output but never negotiates it.
- **Other SASL mechanisms** (`CRAM-MD5`, `SCRAM-SHA-256`, `XOAUTH2`, `GSSAPI`).
- **The `LOGIN` mechanism's lack of an IETF standard**: `LOGIN` is included for compatibility with legacy servers alongside standards-track `PLAIN`.
- **Pipelining** ([RFC 2920](https://www.rfc-editor.org/rfc/rfc2920)), `CHUNKING`/`BDAT` ([RFC 3030](https://www.rfc-editor.org/rfc/rfc3030)), `SMTPUTF8` ([RFC 6531](https://www.rfc-editor.org/rfc/rfc6531)), and `AUTH=` parameter on `MAIL FROM` (RFC 4954 section 5).
- **DNS MX resolution and direct-to-MX delivery.** `missive` submits to a single configured server.
- **RFC 2231** encoded parameter continuations for non-ASCII attachment filenames; non-ASCII filename bytes are replaced with `_`.
- **Inline `multipart/related` / `Content-ID` images** and display-name parsing in `--from`/`--to`.

Where this specification is stricter than the RFCs, it is marked *(our choice)*.

## Command line

```text
missive probe   [--host <HOST>] [--port <PORT>] [--ehlo-name <NAME>]
                [--timeout <SECS>] [--config <FILE>]

missive compose --from <ADDR> [--to <ADDR>]... [--cc <ADDR>]... [--bcc <ADDR>]...
                [--subject <TEXT>] [--body <TEXT> | --body-file <PATH>]
                [--html-file <PATH>] [--attach <PATH>]...
                [--text-encoding <ENC>] [--max-size <BYTES>] [--config <FILE>]

missive send    [--host <HOST>] [--port <PORT>] [--ehlo-name <NAME>]
                [--timeout <SECS>] [-u|--user <NAME>] [--password-file <FILE>]
                [--auth <MECH>] [--allow-cleartext]
                --from <ADDR> [--to <ADDR>]... [--cc <ADDR>]... [--bcc <ADDR>]...
                [--subject <TEXT>] [--body <TEXT> | --body-file <PATH>]
                [--html-file <PATH>] [--attach <PATH>]...
                [--text-encoding <ENC>] [--max-size <BYTES>] [--config <FILE>]

missive encode  <base64|qp>
missive --help | --version
```

| Command | Effect | Connects |
|---|---|---|
| `probe` | Read greeting, send `EHLO` (or `HELO` fallback), print server banner and capabilities, send `QUIT` | yes |
| `compose` | Build the RFC 5322/MIME message and write its exact CRLF wire bytes (not dot-stuffed) to stdout | no |
| `send` | Build the message, connect, optionally authenticate, and deliver via SMTP | yes |
| `encode` | Read all bytes from stdin and write Base64 or Quoted-Printable output (CRLF-wrapped) to stdout | no |

| Flag | Environment variable | Default | Allowed |
|---|---|---|---|
| `--host` | `MISSIVE_HOST` | `127.0.0.1` | IP address or host name |
| `--port` | `MISSIVE_PORT` | `587` | 1 to 65535 |
| `--ehlo-name` | `MISSIVE_EHLO_NAME` | `localhost` | non-empty ASCII host name or `[literal]`, no spaces/control chars, max 255 bytes |
| `--timeout` | `MISSIVE_TIMEOUT` | `30` | 1 to 3600 seconds |
| `-u`, `--user` | `MISSIVE_USER` | none | 1 to 255 UTF-8 bytes, no NUL/CR/LF |
| `--password-file` | none (see [Passwords](#passwords)) | none | a path |
| `--auth` | `MISSIVE_AUTH` | `auto` | `auto`, `plain`, `login` |
| `--allow-cleartext` | none | off | flag |
| `--from` | `MISSIVE_FROM` | none | valid bare mailbox `local@domain` |
| `--to` | `MISSIVE_TO` (comma-separated) | empty | repeatable valid bare mailbox |
| `--cc` | `MISSIVE_CC` (comma-separated) | empty | repeatable valid bare mailbox |
| `--bcc` | `MISSIVE_BCC` (comma-separated) | empty | repeatable valid bare mailbox |
| `--subject` | none | omitted | UTF-8 text without CR, LF, or NUL |
| `--body` | none | none | inline plain-text body (conflicts with `--body-file`) |
| `--body-file` | none | none | path to plain-text body, or `-` for stdin |
| `--html-file` | none | none | path to HTML body |
| `--attach` | none | empty | repeatable path to an attachment file |
| `--text-encoding` | `MISSIVE_TEXT_ENCODING` | `auto` | `auto`, `7bit`, `quoted-printable`, `base64` |
| `--max-size` | `MISSIVE_MAX_SIZE` | `26214400` | 1024 to 104857600 bytes |
| `--config` | `MISSIVE_CONFIG` | none | a path |

At least one recipient across `--to`, `--cc`, and `--bcc` is required for `compose` and `send`. If none of `--body`, `--body-file`, `--html-file`, or `--attach` is provided, `compose` and `send` fail with exit status 2 *(our choice)*.

### Output

| Command | Standard output |
|---|---|
| `probe` | First line: `hostname: <ehlo-greeting-host>` (if present, else server host). Then one line per advertised extension, LF-terminated (e.g. `AUTH PLAIN LOGIN`, `SIZE 10485760`, `8BITMIME`, `STARTTLS`). For `HELO` fallback, prints `mode: HELO` |
| `compose` | Exact CRLF-terminated message bytes (no dot-stuffing) |
| `send` | The final `250` reply text after `DATA` (without `250 ` prefix), LF-terminated; if empty, `250` followed by LF |
| `encode` | Encoded bytes with CRLF line endings |

Logs and error messages go to stderr. `RUST_LOG` controls logging; without it the level is `warn`.

### Passwords

There is no `--password` CLI flag because other local users can inspect command lines *(our choice)*. When `--user` is given on `send`, the password is read from the first present source:

1. `--password-file <PATH>`
2. `MISSIVE_PASSWORD` environment variable
3. `password_file` in the configuration file

From a file, `missive` reads the bytes before the first LF, stripping a single CR immediately before it. A password must be 1 to 255 UTF-8 bytes and contain no NUL (`0x00`), CR (`0x0D`), or LF (`0x0A`). If `--user` is set and no password source is present, `missive` exits with status 2 before connecting.

### Cleartext safety

Both `PLAIN` and `LOGIN` send credentials unprotected (Base64 is encoding, not encryption). Before connecting with credentials, `missive` resolves `--host`. If **any** resolved address is not loopback (`127.0.0.0/8` or `::1`) and `--allow-cleartext` is not set, `missive` refuses to connect with exit status 2 and an error message containing `cleartext` *(our choice)*.

### Address validation

An address passed to `--from`, `--to`, `--cc`, or `--bcc` must be a bare `local@domain` with no angle brackets, spaces, CR, LF, or NUL *(our choice)*:
- Exactly one `@`.
- `local`: 1 to 64 bytes of ASCII letters, digits, or ``!#$%&'*+-/=?^_`{|}~.``; cannot start or end with `.` or contain `..`.
- `domain`: 1 to 255 bytes of dot-separated labels; each label is 1 to 63 bytes of ASCII letters, digits, or `-`, not starting or ending with `-`.
- Total `local@domain` length at most 254 bytes (so `<local@domain>` fits RFC 5321 section 4.5.3.1.3's 256-byte path limit).

## Configuration

`--config` (or `MISSIVE_CONFIG`) names a TOML file. No file is read unless one is named. A named file that cannot be read or parsed is an error (exit 2).

```toml
# missive.toml
host = "127.0.0.1"
port = 2525
ehlo_name = "mail-client.example"
timeout = 30
user = "alice"
password_file = "alice.password"
auth = "auto"
allow_cleartext = false
from = "alice@example.com"
to = ["bob@example.com"]
cc = []
bcc = []
text_encoding = "auto"
max_size = 26214400
```

Every key is optional. Unknown keys, wrong types, or out-of-range values exit with status 2, even for keys unused by the chosen subcommand.

Precedence per setting: **CLI flag > environment variable > configuration file > default**. Lists (`to`, `cc`, `bcc`) are replaced whole by the winning source, never merged.

## Protocol

### Overview

SMTP is a line-oriented TCP protocol where the **server speaks first** with a `220` greeting. The default port for **message submission** is **587** ([RFC 6409 section 3.1](https://www.rfc-editor.org/rfc/rfc6409#section-3.1)); tutorial 24's `postbox` listens on **2525**.

A session proceeds in order:
1. Client connects; server sends `220` greeting.
2. Client sends `EHLO <name>` (or falls back to `HELO <name>` on `500`/`502`).
3. If credentials were provided, client runs `AUTH PLAIN` or `AUTH LOGIN`.
4. Client sends `MAIL FROM:<sender>` (with ` SIZE=<n>` if server advertised `SIZE`), then one `RCPT TO:<rcpt>` per unique recipient.
5. Client sends `DATA`, waits for `354`, streams the dot-stuffed RFC 5322/MIME message ending in `\r\n.\r\n`, and waits for `250`.
6. Client sends `QUIT` and reads `221`.

### Message format

#### SMTP commands and replies ([RFC 5321 section 4.2](https://www.rfc-editor.org/rfc/rfc5321#section-4.2))

```abnf
command-line = verb [ SP args ] CRLF
reply        = *( code "-" [ text ] CRLF ) code [ SP text ] CRLF
code         = 3DIGIT
```

Every line in a multi-line reply repeats the exact same 3-digit `code`. Every line except the last has `-` after the code; the final line has either `SP` followed by text or `CRLF` immediately. Reply codes fall into classes:
- `2xx`: positive completion (`220` ready, `221` closing, `235` auth succeeded, `250` OK, `251` user not local, will forward)
- `3xx`: positive intermediate (`334` AUTH server challenge, `354` start mail input)
- `4xx`: transient negative (`421` closing, `450` mailbox unavailable, `454` temporary auth failure)
- `5xx`: permanent negative (`500`/`502` syntax/unimplemented, `504` unrecognized auth mechanism, `530` authentication required, `535` invalid credentials, `550` mailbox unavailable, `552` size exceeded)

#### Base64 encoding ([RFC 2045 section 6.8](https://www.rfc-editor.org/rfc/rfc2045#section-6.8))

Base64 turns every 3 input bytes (24 bits) into 4 ASCII characters from the 64-character alphabet `A-Z` (0–25), `a-z` (26–51), `0-9` (52–61), `+` (62), `/` (63), taking 6 bits at a time from most-significant to least-significant:

- 1 trailing byte (8 bits) → 2 characters (top 6 bits, then bottom 2 bits left-shifted by 4) + `==`
- 2 trailing bytes (16 bits) → 3 characters (6, 6, 4 bits left-shifted by 2) + `=`
- Empty input → empty output (0 bytes, no CRLF).

For MIME body parts (`encode base64` and message parts), output is wrapped at **76 characters per line**, each line terminated with `CRLF` (`\r\n`). If the last line has fewer than 76 characters, it still ends with `CRLF` (when input is non-empty).

For `AUTH` payloads, **no line wrapping and no trailing CRLF** are inserted inside the Base64 string (RFC 4954 section 4).

#### Quoted-Printable encoding ([RFC 2045 section 6.7](https://www.rfc-editor.org/rfc/rfc2045#section-6.7))

Before encoding text in Quoted-Printable (or `7bit`), `missive` canonicalizes line endings to CRLF: bare `\n` and bare `\r` become `\r\n`, and existing `\r\n` is kept as `\r\n`.

Quoted-Printable encodes each line as follows:
1. Bytes `0x21..=0x3C` (`!`..`<`), `0x3E..=0x7E` (`>`..`~`) represent themselves literally.
2. `0x3D` (`=`) MUST be encoded as `=3D`.
3. Space (`0x20`) and tab (`0x09`) represent themselves **unless** they appear immediately before a hard line break (`CRLF`) or at the very end of the input, in which case they MUST be encoded (`=20` or `=09`).
4. All other bytes (control characters, `0x7F`, and `0x80..=0xFF`) are encoded as `=XX` using **uppercase** hexadecimal digits.
5. **Line length limit**: no encoded line may exceed **76 characters** (excluding `CRLF`). Before appending a token (1 byte for a literal, 3 bytes for `=XX`), if the current line length would exceed 76 — or exceed 75 when another token still follows on the same input line, leaving room for a soft break `=` — emit a soft line break `=\r\n` first and reset the line column to 0.
6. Each hard line break in the input becomes a `CRLF` in the output. Empty input gives empty output.

`encode qp` adds nothing at the end: if the input does not end with a line break, neither does the output. A message is different, see [How a message ends](#how-a-message-ends).

#### RFC 2047 Q-encoding for `Subject` ([RFC 2047 sections 2 and 4.2](https://www.rfc-editor.org/rfc/rfc2047#section-2))

Emit `Subject` as it is (`Subject: <text>\r\n`) only when **all** of these hold *(our choice)*:

- it contains only printable ASCII (`0x20..=0x7E`) and HTAB (`0x09`),
- the line `Subject: <text>` is at most 78 bytes,
- it does not contain `=?`, which a reader could take for the start of an encoded word.

Otherwise encode the whole subject's UTF-8 bytes as one or more `encoded-word`s using Q-encoding:

```text
=?UTF-8?Q?<encoded-bytes>?=
```

Rules for Q-encoding ([RFC 2047 section 4.2](https://www.rfc-editor.org/rfc/rfc2047#section-4.2)):
- Space (`0x20`) is encoded as `_`.
- Bytes `0x30..=0x39`, `0x41..=0x5A`, `0x61..=0x7A`, and `!`, `*`, `+`, `-`, `/` remain literal.
- All other bytes (including `=`, `?`, `_`, and UTF-8 multibyte bytes) are encoded as `=XX` (uppercase hex).
- An `encoded-word` is at most 75 characters, and a header line that holds one is at most **76** characters ([RFC 2047 section 2](https://www.rfc-editor.org/rfc/rfc2047#section-2)). `=?UTF-8?Q?` is 10 bytes and `?=` is 2. The first line also holds `Subject: ` (9 bytes), so its word carries at most **55** bytes of `<encoded-bytes>`. A continuation line starts with one space, so its word carries at most **63**.
- Never split a multi-byte UTF-8 character across two `encoded-word`s.
- Separate consecutive `encoded-word`s with `\r\n ` (CRLF + single space, RFC 5322 section 2.2.3 folding).

#### RFC 5322 and MIME headers

Every generated message starts with these headers (all CRLF-terminated):
- `From: <from>`
- `To: <to1>, <to2>, ...` (omitted only if `--to` is empty)
- `Cc: <cc1>, <cc2>, ...` (omitted if `--cc` is empty)
- `Subject: <subject>` (omitted if `--subject` is not provided)
- `Date: <RFC 5322 date-time>` (current local time with numeric offset, e.g. `Sat, 26 Dec 2026 12:30:00 +0530`, RFC 5322 section 3.3)
- `Message-ID: <<random-hex>@<from-domain>>` (RFC 5322 section 3.6.4)
- `MIME-Version: 1.0` (RFC 2045 section 4)
- Top-level `Content-Type: ...` and (for single-part) `Content-Transfer-Encoding: ...`

`Bcc:` is **never** written to message headers.

#### Folding address lists

A long header line is *folded*: broken by a `CRLF` followed by a space ([RFC 5322 section 2.2.3](https://www.rfc-editor.org/rfc/rfc5322#section-2.2.3)). No line may exceed 998 bytes, and `postbox` refuses one that does.

In `To` and `Cc`, add addresses to the current line while it stays at most 78 bytes, counting the comma that follows. When the next address does not fit, end the line after the comma and continue with `CRLF`, a space, and the address. An address too long to fit even alone stays on one line.

```text
To: first.recipient@example.com, second.recipient@example.com,\r\n
 third.recipient@example.com\r\n
```

#### How a message ends

Every message ends with `CRLF`. If the encoded body of a single-part message is not empty and does not end with one, `missive` adds it. These two bytes are part of the message: they are printed by `compose` and counted for `--max-size` and `SIZE`.

#### MIME tree structure ([RFC 2046 section 5.1](https://www.rfc-editor.org/rfc/rfc2046#section-5.1))

| Inputs provided | Message structure |
|---|---|
| Plain only | Single-part `text/plain; charset=utf-8` |
| HTML only | Single-part `text/html; charset=utf-8` |
| Plain + HTML | `multipart/alternative` containing `text/plain`, then `text/html` |
| (Plain, HTML, or neither) + attachments | `multipart/mixed` containing the body part above (if any), followed by each attachment in CLI order |

When plain + HTML + attachments are all provided, the body part inside `multipart/mixed` is a nested `multipart/alternative` with its **own distinct boundary** (RFC 2046 section 5.1.1).

#### Text transfer encoding selection (`--text-encoding`)

- `auto` *(our choice)*: choose `7bit` when canonicalized text contains only printable ASCII (`0x20..=0x7E`), HTAB (`0x09`), CR (`0x0D`), and LF (`0x0A`), and every line is at most 78 bytes (RFC 5322 section 2.1.1 recommended limit); otherwise choose `quoted-printable`.
- `7bit`: validate the bytes are ASCII (same set) and every line is at most 998 bytes (RFC 5322 section 2.1.1 hard limit); otherwise fail with exit status 2.
- `quoted-printable`: always encode with Quoted-Printable.
- `base64`: always encode with Base64 (from canonicalized CRLF bytes).

#### Boundary syntax and collision check ([RFC 2046 section 5.1.1](https://www.rfc-editor.org/rfc/rfc2046#section-5.1.1))

A boundary is 1 to 70 characters from `ALPHA`, `DIGIT`, `'()+_,-./:=?` (and space, except not trailing). `missive` generates boundaries from 16 random bytes rendered as hex with a prefix, e.g. `missive-<32 hex chars>` (40 chars total).

Before finalizing a multipart body, `missive` checks that `--<boundary>` does not appear anywhere in any encoded child part. If it does, it generates a fresh boundary and retries (up to 16 attempts).

Inside a `multipart/*` body:
- Each part begins with `--<boundary>\r\n`, followed by part headers, a blank line `\r\n`, and the part body.
- After the last part, emit `--<boundary>--\r\n`.

#### Attachments and `Content-Disposition` ([RFC 2183 section 2.3](https://www.rfc-editor.org/rfc/rfc2183#section-2.3))

Each attachment part has:
```text
Content-Type: <media-type>
Content-Transfer-Encoding: base64
Content-Disposition: attachment; filename="<safe-name>"
```

- Media type lookup by lower-cased extension *(our choice)*:
  - `.txt`, `.log` → `text/plain`
  - `.html`, `.htm` → `text/html`
  - `.csv` → `text/csv`
  - `.json` → `application/json`
  - `.pdf` → `application/pdf`
  - `.png` → `image/png`
  - `.jpg`, `.jpeg` → `image/jpeg`
  - `.gif` → `image/gif`
  - `.svg` → `image/svg+xml`
  - `.zip` → `application/zip`
  - `.gz`, `.tgz` → `application/gzip`
  - anything else or no extension → `application/octet-stream`
- Filename sanitization: take only the terminal path component (strip any `/` or `\` directory prefix), replace any non-printable ASCII byte, non-ASCII byte, `"`, `\`, or `;` with `_`. If the result is empty, use `attachment`.

#### SASL `PLAIN` ([RFC 4616 section 2](https://www.rfc-editor.org/rfc/rfc4616#section-2))

```abnf
message = [authzid] %x00 authcid %x00 passwd
```

`missive` sends an empty `authzid`, so the raw bytes are `\0<user>\0<password>`. Encode those bytes with single-line Base64 (no wrapping, no CRLF).

- If `AUTH PLAIN <base64>\r\n` is **512 bytes or fewer** (RFC 5321 section 4.5.3.1.4), send it in one step (initial-response, RFC 4954 section 4).
- If it exceeds 512 bytes, send `AUTH PLAIN\r\n`, wait for `334`, then send `<base64>\r\n`.
- Expect `235` to succeed. If the server sends an unexpected `334` after an initial-response, send `*\r\n` to cancel and exit 4.

#### `LOGIN` mechanism

1. Client sends `AUTH LOGIN\r\n`.
2. Server responds `334` (typically `334 VXNlcm5hbWU6`, which is Base64 for `Username:`).
3. Client sends `<single-line-base64(user)>\r\n`.
4. Server responds `334` (typically `334 UGFzc3dvcmQ6`, which is Base64 for `Password:`).
5. Client sends `<single-line-base64(password)>\r\n`.
6. Server responds `235`.

`missive` does not reject servers that vary the prompt text inside `334`.

### Framing

- **SMTP commands and replies**: lines end strictly in `CRLF` (`\r\n`). A bare `\n` or `\r` in a reply line is a protocol error (exit 1).
- **Reply line limit**: at most **512 bytes** including `CRLF` (RFC 5321 section 4.5.3.1.5).
- **Multi-line reply limit**: at most **100 lines** per reply *(our choice)*.
- **Message body (`DATA`) dot-stuffing** ([RFC 5321 section 4.5.2](https://www.rfc-editor.org/rfc/rfc5321#section-4.5.2)): for every line in the message, if its first byte is `.` (`0x2E`), transmit an extra `.` before it. After the final line (which ends in `CRLF`), send `.\r\n`.
- **Byte size accounting**: message size (checked against `--max-size` and server `SIZE`) is the exact byte length of the CRLF-terminated message *before* dot-stuffing (RFC 1870 section 5).

### Commands and replies

| Command sent | Valid reply | Meaning |
|---|---|---|
| (connect) | `220` | Server greeting |
| `EHLO <name>` | `250` (multi-line) | Server hostname and extensions (`SIZE`, `AUTH`, `8BITMIME`, `STARTTLS`) |
| `EHLO <name>` → `500`/`502` | fallback `HELO <name>` → `250` | Legacy SMTP without extensions |
| `AUTH PLAIN <b64>` | `235` | Authenticated in one round-trip |
| `AUTH PLAIN` | `334`, then `<b64>` → `235` | Two-step PLAIN authentication |
| `AUTH LOGIN` | `334`, `<b64(user)>` → `334`, `<b64(pass)>` → `235` | LOGIN authentication |
| `*` | `501` (or any) | Cancel an unexpected AUTH challenge |
| `MAIL FROM:<addr>[ SIZE=<n>]` | `250` | Begin transaction; `SIZE=<n>` added only if server advertised `SIZE` |
| `RCPT TO:<addr>` | `250` or `251` | Add recipient (deduplicated case-insensitively across To/Cc/Bcc) |
| `DATA` | `354` | Server ready for message bytes |
| `<dot-stuffed message>.\r\n` | `250` | Server accepted and committed the message |
| `RSET` | `250` | Abort transaction after a failed `RCPT` |
| `QUIT` | `221` | Close session gracefully |

### States

```text
CONNECTING --(220)--> GREETED
GREETED    --(EHLO 250 / HELO 250)--> READY
READY      --(AUTH 235, if creds given)--> AUTHENTICATED
READY      --(no creds)--> MAIL_READY
AUTHENTICATED --> MAIL_READY
MAIL_READY --(MAIL FROM 250)--> IN_TXN
IN_TXN     --(RCPT TO 250/251)--> HAS_RCPT
IN_TXN     --(RCPT TO 4xx/5xx)--> RSET --> QUIT (exit 3)
HAS_RCPT   --(RCPT TO 250/251)--> HAS_RCPT
HAS_RCPT   --(RCPT TO 4xx/5xx)--> RSET --> QUIT (exit 3)
HAS_RCPT   --(DATA 354)--> SENDING_DATA
SENDING_DATA --(dot-stuffed + .\r\n, 250)--> COMMITTED --> QUIT (exit 0)
```

Any unexpected reply code in a state aborts the session:
- During `AUTH`: exit **4** (after sending `*` if needed, then `QUIT`).
- During `MAIL`/`RCPT`/`DATA` or greeting/`EHLO`: exit **3** (sending `RSET` after failed `RCPT`, then `QUIT`).
- If `MAIL FROM` gets `530` (authentication required): exit **4**.
- After `DATA` has received `250`, if `QUIT` fails or the server closes early, log a warning to stderr and still exit **0** — the message is already accepted.

### Timing

- Connection attempt uses `connect_timeout` set to `--timeout`.
- Each read and write uses socket timeout `--timeout`, **plus** an overall per-reply deadline of `--timeout` so a server trickling 1 byte per second still times out.
- Ctrl-C (`SIGINT`) is polled before each SMTP step and between chunks during `DATA` streaming.

### Example sessions

#### Complete authenticated delivery with `AUTH PLAIN` and `multipart/mixed`

```text
S: 220 mail.example.com ESMTP ready\r\n
C: EHLO localhost\r\n
S: 250-mail.example.com Hello\r\n
S: 250-SIZE 10485760\r\n
S: 250-AUTH PLAIN LOGIN\r\n
S: 250 8BITMIME\r\n
C: AUTH PLAIN AGFsaWNlAHNlY3JldA==\r\n
S: 235 2.7.0 Authentication successful\r\n
C: MAIL FROM:<alice@example.com> SIZE=596\r\n
S: 250 OK\r\n
C: RCPT TO:<bob@example.com>\r\n
S: 250 OK\r\n
C: RCPT TO:<audit@example.com>\r\n
S: 250 OK\r\n
C: DATA\r\n
S: 354 End data with <CR><LF>.<CR><LF>\r\n
C: From: alice@example.com\r\n
C: To: bob@example.com\r\n
C: Subject: Report\r\n
C: Date: Sat, 26 Dec 2026 12:30:00 +0530\r\n
C: Message-ID: <a1b2c3d4@example.com>\r\n
C: MIME-Version: 1.0\r\n
C: Content-Type: multipart/mixed; boundary="missive-0123456789abcdef0123456789abcdef"\r\n
C: \r\n
C: --missive-0123456789abcdef0123456789abcdef\r\n
C: Content-Type: text/plain; charset=utf-8\r\n
C: Content-Transfer-Encoding: 7bit\r\n
C: \r\n
C: ..See attached.\r\n
C: --missive-0123456789abcdef0123456789abcdef\r\n
C: Content-Type: text/plain\r\n
C: Content-Transfer-Encoding: base64\r\n
C: Content-Disposition: attachment; filename="note.txt"\r\n
C: \r\n
C: aGVsbG8K\r\n
C: --missive-0123456789abcdef0123456789abcdef--\r\n
C: .\r\n
S: 250 OK: queued as 1\r\n
C: QUIT\r\n
S: 221 mail.example.com Closing connection\r\n
```

Note that `AGFsaWNlAHNlY3JldA==` decodes to `\x00alice\x00secret`, `audit@example.com` was passed via `--bcc` (so it appears in `RCPT TO` but not in headers), and `.See attached.` is dot-stuffed as `..See attached.`.

#### `AUTH LOGIN` exchange

```text
C: AUTH LOGIN\r\n
S: 334 VXNlcm5hbWU6\r\n
C: YWxpY2U=\r\n
S: 334 UGFzc3dvcmQ6\r\n
C: c2VjcmV0\r\n
S: 235 2.7.0 Authentication successful\r\n
```

`YWxpY2U=` is Base64 for `alice`; `c2VjcmV0` is Base64 for `secret`.

#### `EHLO` fallback to `HELO`

```text
S: 220 legacy.example SMTP\r\n
C: EHLO localhost\r\n
S: 500 Command not recognized\r\n
C: HELO localhost\r\n
S: 250 legacy.example\r\n
```

### Error and edge-case examples

#### Wrong credentials (`535`)

```text
C: AUTH PLAIN AGFsaWNlAHdyb25n\r\n
S: 535 5.7.8 Authentication credentials invalid\r\n
C: QUIT\r\n
S: 221 Bye\r\n
```
Exits with status **4**.

#### Server requires auth when client sent none (`530`)

```text
C: MAIL FROM:<alice@example.com>\r\n
S: 530 5.7.0 Authentication required\r\n
C: QUIT\r\n
S: 221 Bye\r\n
```
Exits with status **4**.

#### Unexpected `334` after initial response

```text
C: AUTH PLAIN AGFsaWNlAHNlY3JldA==\r\n
S: 334 \r\n
C: *\r\n
S: 501 Authentication cancelled\r\n
C: QUIT\r\n
S: 221 Bye\r\n
```
Exits with status **4**.

#### Rejected recipient (`550`)

```text
C: RCPT TO:<nobody@example.com>\r\n
S: 550 No such user\r\n
C: RSET\r\n
S: 250 OK\r\n
C: QUIT\r\n
S: 221 Bye\r\n
```
`DATA` is never sent. Exits with status **3**.

#### Split reply and joined replies

```text
S: 250-mail.ex
   (pause)
S: ample.com\r
   (pause)
S: \n250 OK\r\n
```
Parsed as a single multi-line `250` reply. If two complete replies arrive in one TCP packet, buffered bytes after the first `CRLF` remain for the next command's reply.

#### Malformed, mismatched, oversized, or truncated replies

- `250-first\r\n251 second\r\n` → mismatched continuation code → exit **1** (`invalid`).
- `250 ok\n` (bare LF) → exit **1** (`invalid`).
- Line > 512 bytes including `CRLF` → exit **1** (`too large`).
- More than 100 lines in one reply → exit **1** (`too large`).
- `250-first\r\n` followed by EOF → exit **1** (`incomplete`).

#### Encoding edge cases

- `encode base64` on `""` → `""` (0 bytes).
- `encode base64` on `"f"` → `"Zg==\r\n"`.
- `encode base64` on `"fo"` → `"Zm8=\r\n"`.
- `encode base64` on `"foo"` → `"Zm9v\r\n"`.
- `encode base64` on 57 bytes → one 76-character line + `\r\n`.
- `encode base64` on 58 bytes → 76-char line + `\r\n` + 4-char line + `\r\n`.
- `encode qp` on `"a=b"` → `"a=3Db"`.
- `encode qp` on `"hi "` → `"hi=20"`.
- `encode qp` on `"hi\t\nnext"` → `"hi=09\r\nnext"`.
- `encode qp` on `"café"` (UTF-8 `63 61 66 C3 A9`) → `"caf=C3=A9"`.

## Behavior

- **R1.** `--help` lists `probe`, `compose`, `send`, and `encode` and exits 0; `--version` prints `missive` and exits 0.
- **R2.** Invalid flags, missing recipients, invalid addresses, CR/LF/NUL in `--subject`, conflicting `--body`/`--body-file`, and unreadable input files fail with exit 2 before connecting.
- **R3.** `encode base64` implements RFC 2045 section 6.8 Base64 with 76-character CRLF-wrapped lines and proper `=` padding.
- **R4.** `encode qp` implements RFC 2045 section 6.7 Quoted-Printable with uppercase hex, `=3D` escaping, trailing space/tab escaping, CRLF canonicalization, and soft line breaks so no line exceeds 76 characters.
- **R5.** `Subject` values that are non-ASCII, too long for one line, or contain `=?` are encoded as RFC 2047 UTF-8 Q-encoded words, each at most 75 characters on lines of at most 76, never splitting a UTF-8 code point, folded with `\r\n `.
- **R6.** `compose` outputs CRLF-terminated RFC 5322 headers (`From`, `To`/`Cc`, `Subject`, `Date`, `Message-ID`, `MIME-Version: 1.0`) and omits `Bcc`.
- **R7.** Single-part `text/plain` and `text/html` messages follow `--text-encoding` (`auto` picks `7bit` for pure ASCII lines ≤ 78 bytes, else `quoted-printable`; explicit `7bit` rejects non-ASCII or lines > 998 bytes).
- **R8.** Every line produced by `compose`, the last one included, ends strictly in `CRLF`; long `To` and `Cc` lists are folded; header values never contain injected CR/LF.
- **R9.** Providing both plain text and HTML emits `multipart/alternative` with `text/plain` before `text/html`.
- **R10.** Providing attachments emits `multipart/mixed` with Base64-encoded parts, inferred `Content-Type`, and `Content-Disposition: attachment; filename="..."` with directory prefixes stripped and unsafe characters sanitized.
- **R11.** Providing plain text, HTML, and attachments nests `multipart/alternative` inside `multipart/mixed` with distinct collision-free boundaries.
- **R12.** `probe` connects with `--timeout`, reads the `220` greeting, sends `EHLO`, parses and prints extensions (`SIZE`, `AUTH`, `8BITMIME`, `STARTTLS`), and sends `QUIT`.
- **R13.** If `EHLO` is refused with `500` or `502`, `missive` falls back to `HELO`.
- **R14.** Multi-line replies are parsed strictly (matching 3-digit codes, `-` continuation, `SP` or end on final line).
- **R15.** `probe` fails with exit 1 when unable to connect (message includes `cannot connect` and `HOST:PORT`).
- **R16.** `send` delivers via `MAIL FROM`, `RCPT TO` (for unique `To`, `Cc`, and `Bcc` addresses, deduplicated case-insensitively), `DATA` with dot-stuffing, and `QUIT`, printing the `DATA` `250` reply text to stdout.
- **R17.** `send` includes `SIZE=<bytes>` on `MAIL FROM` only when the server advertised `SIZE`.
- **R18.** Messages larger than `--max-size` fail with exit 2 before connecting; messages larger than a non-zero server-advertised `SIZE` fail with exit 5 before `AUTH`/`MAIL FROM`.
- **R19.** If any `RCPT TO` is rejected (`4xx`/`5xx`), `missive` sends `RSET`, sends `QUIT`, does not send `DATA`, and exits 3.
- **R20.** Once `DATA` receives `250`, a failed or closed `QUIT` logs a warning to stderr and still exits 0.
- **R21.** With `--user`, `send` authenticates using `AUTH PLAIN` (initial-response if ≤ 512 bytes, two-step if longer).
- **R22.** Password loading follows `--password-file` > `MISSIVE_PASSWORD` > config `password_file`; missing password exits 2 before connecting.
- **R23.** Passwords and Base64 AUTH payloads are never written to stdout, stderr, or logs (even at `RUST_LOG=trace`).
- **R24.** Using `--user` against any host resolving to a non-loopback address is refused with exit 2 and a message containing `cleartext`, unless `--allow-cleartext` is passed.
- **R25.** `AUTH LOGIN` performs the two-challenge exchange; `--auth auto` prefers `PLAIN` then `LOGIN` based on `EHLO AUTH`.
- **R26.** `535`, `454`, `504`, `530`, missing requested mechanism, or unexpected `334` exits 4 (cancelling with `*` on unexpected `334`).
- **R27.** Split replies and multiple replies in one TCP read are handled cleanly; malformed, mismatched, oversized, or truncated replies exit 1.
- **R28.** Silent or trickling servers time out after `--timeout` seconds with exit 1 and a message containing `timed out`.
- **R29.** TOML config rejects unknown keys and invalid values with exit 2, and obeys `flags > env > file > defaults`.
- **R30.** Ctrl-C (`SIGINT`) before sending the terminating `.\r\n` aborts without committing and exits 130; after sending `.\r\n` before receiving `250`, warns that delivery status is unknown and exits 130.

## Limits and timeouts

| Limit | Value |
|---|---|
| SMTP command line (including `CRLF`) | 512 bytes |
| SMTP reply line (including `CRLF`) | 512 bytes |
| Lines in one multi-line reply | 100 |
| Encoded Base64 / QP body line (excluding `CRLF`) | 76 bytes |
| RFC 2047 `encoded-word` | 75 bytes |
| Header line holding an `encoded-word` | 76 bytes (excluding `CRLF`) |
| MIME boundary | 1 to 70 bytes |
| `7bit` line length (excluding `CRLF`) | 998 bytes |
| Encoded message size | `--max-size` (default 25 MiB, max 100 MiB) |
| Connect, read, write, and per-reply deadline | `--timeout` (default 30 s) |

## Errors and exit codes

| Status | Meaning |
|---|---|
| `0` | Success (including when `QUIT` fails after `DATA` returned `250`) |
| `1` | Network, timeout, EOF, malformed/oversized reply, or file I/O failure |
| `2` | Usage, configuration, validation, cleartext refusal, or local `--max-size` error |
| `3` | SMTP server `4xx`/`5xx` refusal (greeting, `EHLO`/`HELO`, `MAIL`, `RCPT`, `DATA`) |
| `4` | Authentication failure (`535`, `454`, `504`, `530`, unsupported mechanism, unexpected `334`) |
| `5` | Message exceeds server's advertised `SIZE` limit |
| `130` | Interrupted by Ctrl-C (`SIGINT`) |

## Acceptance criteria

- `cargo run -p draugr-harness -- 26 --bin <path to missive>` passes every stage.
- Unit tests cover Base64, Quoted-Printable, RFC 2047 Q-encoding, address and filename sanitization, MIME tree assembly, dot-stuffing, and multi-line reply parsing (including byte-by-byte delivery).
- Integration tests deliver messages over loopback to a scripted SMTP server and verify interoperability with `python3`'s `email` parser (and `postbox` from tutorial 24 if available).
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` pass cleanly.
- No `unwrap`, `expect`, or panic is reachable on input or I/O paths.
