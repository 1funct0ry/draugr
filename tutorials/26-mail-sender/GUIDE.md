# 26. Mail sender with attachments: guide

Twelve stages. Stages 1 to 5 build the CLI, both RFC 2045 encodings from scratch, RFC 2047 header encoding, and the MIME composer (`compose` and `encode`). Stages 6 and 7 add the SMTP client, capability probing, dot-stuffing, and delivery (`probe` and `send`). Stages 8 and 9 implement `AUTH PLAIN` and `AUTH LOGIN`. Stages 10 to 12 harden reply framing, deadlines, TOML configuration, and Ctrl-C shutdown. Every stage leaves your program compiling and runnable. Requirement ids such as **R16** refer to the [specification](SPEC.md).

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new missive
cd missive
```

Add these dependencies to `Cargo.toml`:

```toml
[dependencies]
anyhow = "1.0.105"
clap = { version = "4.6.10", features = ["derive", "env"] }
ctrlc = { version = "3.5.4", features = ["termination"] }
env_logger = "0.11.13"
getrandom = "0.4.4"
jiff = "1.1.1"
log = "0.4.35"
serde = { version = "1.0.230", features = ["derive"] }
thiserror = "2.0.24"
toml = "1.2.3"
```

| Crate | Why |
|---|---|
| [`clap`](https://docs.rs/clap) | Command-line parsing; its `env` feature reads environment variables |
| [`thiserror`](https://docs.rs/thiserror) | Typed error enums in the library |
| [`anyhow`](https://docs.rs/anyhow) | Error context in `main.rs` |
| [`log`](https://docs.rs/log), [`env_logger`](https://docs.rs/env_logger) | Diagnostics on stderr |
| [`jiff`](https://docs.rs/jiff) | Formatting the RFC 5322 `Date` header (stage 4) |
| [`getrandom`](https://docs.rs/getrandom) | Random bytes for MIME boundaries and `Message-ID` (stages 4 and 5) |
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | TOML configuration file (stage 11) |
| [`ctrlc`](https://docs.rs/ctrlc) | Handling Ctrl-C cleanly (stage 12) |

There is no SMTP crate, no MIME crate, and no Base64 or Quoted-Printable crate — those are what you are building.

Aim for a layout like this as you grow:

```text
src/
  main.rs       parse CLI, initialize logging, map errors to exit codes
  lib.rs        module declarations
  error.rs      library error type and exit-code mapping
  config.rs     settings, TOML loading, precedence, validation
  address.rs    bare mailbox validation and deduplication
  encoding.rs   Base64, Quoted-Printable, RFC 2047 Q-encoding, CRLF normalization
  mime.rs       headers, MIME tree, boundary generation, attachment handling
  reply.rs      SMTP reply parsing and EHLO capability extraction
  wire.rs       buffered TCP reader/writer with deadlines, dot-stuffing, shutdown check
  auth.rs       PLAIN and LOGIN exchanges, password loading, cleartext check
  session.rs    SMTP state machine (probe and send)
```

Keep the package name `missive`.

To run the harness, stay in the Draugr repository and point it at your binary:

```bash
cargo run -p draugr-harness -- 26 --bin /path/to/missive/target/debug/missive
```

In the checks below, `missive` means your built program, `target/debug/missive`.

### A stand-in server

From stage 6 on you need a server to talk to. `postbox` does not support `AUTH`, and typing replies fast enough to beat a timeout is awkward, so the checks use [netcat](https://man.openbsd.org/nc.1) with the replies written in advance. In one terminal:

```bash
printf '220 hello\r\n250 hello\r\n221 bye\r\n' | nc -l 127.0.0.1 2525
```

`nc` sends all the replies as soon as your program connects, and prints everything your program sends. Your client must therefore keep the bytes it has read and not yet used, which the specification requires anyway. Start `nc` again for each run. If it does not exit by itself, press Ctrl-C.

---

## Stage 1: Parse the CLI and validate inputs (`cli`)

### Goal

`missive` parses `probe`, `compose`, `send`, and `encode`, reports `--help` and `--version`, validates addresses, `Subject`, and content flags before connecting, and maps errors to the exit codes in the [specification](SPEC.md#errors-and-exit-codes).

### Concepts

- **Separating library and binary.** Keep `main.rs` thin: initialize `env_logger` (default level `warn`), parse arguments, call into `lib.rs`, print the error chain to stderr on failure, and return the matching exit code.
- **Clap errors exit 2.** `clap`'s built-in parser already exits with status 2 on invalid flags or conflicts, which matches our usage-error code.
- **Validate early.** Catching a malformed email address, a CR/LF in `--subject` (header injection), conflicting `--body` and `--body-file`, or a missing attachment file *before* opening a socket keeps failures fast and deterministic.
- **Address grammar.** Bare `local@domain` only: see [Address validation](SPEC.md#address-validation).

### Steps

1. Define your error enum in `src/error.rs` with `thiserror::Error` and a method that maps each variant to an exit code (`1`, `2`, `3`, `4`, `5`, `130`).
2. Write `src/address.rs` with a validated `Mailbox` type:
   ```rust
   pub struct Mailbox(String);
   impl Mailbox {
       pub fn parse(raw: &str) -> Result<Self, MissiveError> { todo!() }
       pub fn as_str(&self) -> &str { todo!() }
       pub fn domain(&self) -> &str { todo!() }
       pub fn dedup_key(&self) -> String { todo!() }
   }
   ```
   Check length bounds (total ≤ 254, local ≤ 64, domain ≤ 255), exact single `@`, allowed `local` characters, no leading/trailing `.` or `..`, and valid DNS-style domain labels (1..=63 ASCII alphanumerics or `-`, not starting or ending with `-`).
3. Define the `clap` derive structs for `probe`, `compose`, `send`, and `encode` (`base64` | `qp`) matching [Command line](SPEC.md#command-line). Put shared flag groups in `#[command(flatten)]` structs so `compose` and `send` share message flags, and `probe` and `send` share connection flags.
4. For `--body` and `--body-file`, use `conflicts_with` in `clap` (or validate manually) and return exit 2 if both are set or if none of `--body`, `--body-file`, `--html-file`, or `--attach` is given.
5. Reject any `--subject` containing `\r`, `\n`, or `\0` with exit 2.
6. Eagerly read `--body-file` (treating `-` as stdin), `--html-file`, and each `--attach` path during validation so missing or unreadable files fail with exit 2 before any network call.
7. Wire up placeholder behavior for `encode`, `compose`, `probe`, and `send` that succeeds after validation so the binary compiles and runs cleanly.
8. Add unit tests for `Mailbox::parse` (valid addresses, angle brackets, empty parts, leading dot, `..`, hyphenated label edges, length limits).

### Check

```console
$ missive compose --from '<alice@example.com>' --to bob@example.com --body hi 2>/dev/null; echo "exit $?"
exit 2
```

Then run the harness:

```bash
cargo run -p draugr-harness -- 26 --bin /path/to/missive/target/debug/missive --stage cli
```

### Hints

<details>
<summary>Hint 1</summary>

`clap::ValueEnum` makes `--auth` (`auto`, `plain`, `login`), `--text-encoding` (`auto`, `7bit`, `quoted-printable`, `base64`), and `encode <base64|qp>` clean and self-documenting.

</details>

<details>
<summary>Hint 2</summary>

With `#[arg(long, env = "MISSIVE_TO", value_delimiter = ',')]`, a repeatable flag accepts both `--to a@x --to b@x` and `MISSIVE_TO=a@x,b@x`. Remember to handle empty elements carefully so validation catches mistakes.

</details>

### Pitfalls

- `std::str::is_ascii_alphanumeric` accepts letters and digits, and `b'-'` is the only other allowed label character. Do not forget to forbid leading and trailing hyphens in *every* label of the domain.
- Using `anyhow` directly for everything makes it easy to lose the distinction between exit 1 (I/O or server framing) and exit 2 (bad user input). Keep typed variants in `MissiveError` and match them in `main.rs`.

### Go further

Add a `--body-file` check that avoids silently reading an enormous file larger than `--max-size` into memory (use `Read::take`).

---

## Stage 2: Implement RFC 2045 Base64 encoding (`base64`)

### Goal

`missive encode base64` reads arbitrary bytes from stdin and writes RFC 2045 section 6.8 Base64 wrapped at 76 characters per CRLF line.

### Concepts

- **Bit packing.** Every 3 bytes hold 24 bits, which split evenly into four 6-bit indices into `A-Z`, `a-z`, `0-9`, `+`, `/`.
- **Padding.** When input length is not a multiple of 3, missing bits in the final 6-bit group are zeroed and unused trailing characters become `=`: 1 leftover byte produces two Base64 characters plus `==`; 2 leftover bytes produce three Base64 characters plus `=`.
- **MIME wrapping vs AUTH.** MIME bodies wrap at **76 characters per line** with `CRLF`. Later, SMTP `AUTH` needs **single-line** Base64 with no wrapping and no trailing `CRLF`. Expose both from `encoding.rs` now so you never duplicate the algorithm.

### Steps

1. In `src/encoding.rs`, define:
   ```rust
   pub fn base64_encode(input: &[u8]) -> String { todo!() }
   pub fn base64_encode_mime(input: &[u8]) -> String { todo!() }
   ```
   Use the 64-byte alphabet table `A-Z`, `a-z`, `0-9`, `+`, `/`. Process input in chunks of 3 bytes (`slice::chunks(3)`).
2. In `base64_encode_mime`: if the input is empty, return an empty `String`. Otherwise, split the single-line output into 76-byte chunks and terminate every chunk (including the last) with `\r\n`.
3. Hook `missive encode base64` up to read all bytes from stdin and write the encoded output directly to stdout (use `Write::write_all` on `std::io::stdout().lock()` so no extra newline is added).
4. Add unit tests covering empty input, 1/2/3/6-byte inputs, non-UTF-8 binary bytes (`0x00`, `0xFB`, `0xFF`), 57 bytes (exactly one 76-char line), and 58 bytes (wraps onto a second line).

### Check

```console
$ printf 'foobar' | missive encode base64 | od -c
0000000    Z   m   9   v   Y   m   F   y  \r  \n
0000012
```

Then run the harness:

```bash
cargo run -p draugr-harness -- 26 --bin /path/to/missive/target/debug/missive --stage base64
```

### Hints

<details>
<summary>Hint 1</summary>

Promote each input byte to `u32` (or `usize`) before shifting so shifts never overflow a `u8`. Mask each 6-bit group with `0x3f`.

</details>

<details>
<summary>Hint 2</summary>

57 input bytes become exactly 76 output characters (`57 / 3 * 4 = 76`). Check that your wrapper does *not* emit an extra blank `\r\n` after a full 76-character line.

</details>

### Pitfalls

- Do not use `println!`, which appends an extra `\n` after `\r\n`.
- Be careful with the `2`-byte leftover case: shift the second byte right by 4 for the high bits and left by 2 for the third character — zero-filling the missing low 2 bits.

### Go further

Implement a `base64_decode` helper in unit tests to round-trip random byte slices of lengths 0 through 200.

---

## Stage 3: Implement Quoted-Printable and RFC 2047 Q-encoding (`qp`)

### Goal

`missive encode qp` implements RFC 2045 section 6.7 Quoted-Printable, and `src/encoding.rs` provides an RFC 2047 UTF-8 Q-encoding helper that keeps every `encoded-word` within 75 characters and every header line within 76.

### Concepts

- **CRLF canonicalization.** Unix tools produce bare `\n` and old formats may contain bare `\r`. Before encoding text, normalize bare `\n`, bare `\r`, and `\r\n` all to `\r\n` (taking care not to double-convert `\r\n` into `\r\r\n`).
- **Rule 3 (trailing whitespace).** Mail relays sometimes strip spaces and tabs at the end of a line. Encoding a trailing `0x20` or `0x09` as `=20` or `=09` right before a hard line break or EOF preserves it verbatim.
- **Soft line breaks.** Every encoded line must be **at most 76 characters** excluding `CRLF`. If emitting the next token (1 byte literal or 3 bytes `=XX`) would fill column 76 when more tokens remain on the same line, you need to leave room for the `=` soft break marker — so emit `=\r\n` before that token instead.
- **RFC 2047 Q-encoding.** Headers cannot carry raw non-ASCII bytes. Q-encoding wraps UTF-8 bytes in `=?UTF-8?Q?...?=`, encodes space as `_`, keeps alphanumerics and `! * + - /` literal, escapes everything else as `=XX` (uppercase hex), and caps each word at **75 bytes**, and each line holding one at **76**, without splitting a UTF-8 character.

### Steps

1. In `src/encoding.rs`, add:
   ```rust
   pub fn normalize_crlf(input: &[u8]) -> Vec<u8> { todo!() }
   pub fn qp_encode(input: &[u8]) -> String { todo!() }
   pub fn encode_header_q(text: &str) -> String { todo!() }
   ```
2. Implement `normalize_crlf` as [Quoted-Printable encoding](SPEC.md#quoted-printable-encoding-rfc-2045-section-67) describes. Make sure an existing `\r\n` stays one line break.
3. Implement `qp_encode` on the normalized text, following the numbered rules in the same section. Two questions to settle before you write it: what do you need to know about a byte's neighbours to choose between literal and escaped, and how do you know whether a token still fits before you have written it?
4. Implement `encode_header_q`. Decide first whether the subject needs encoding at all, then how much room each word has: see [Q-encoding](SPEC.md#rfc-2047-q-encoding-for-subject-rfc-2047-sections-2-and-42). The first line has less room than the ones after it.
5. Hook `missive encode qp` up to stdin/stdout.
6. Write unit tests for `normalize_crlf`, `qp_encode` (empty, `=`, UTF-8, trailing space/tab before newline and EOF, interior spaces, exact 76-char line, 77-char and 80-char lines), and `encode_header_q` (ASCII passthrough, a long ASCII subject, one holding `=?`, `Café 100%?`, long multibyte strings ensuring every line is ≤ 76 bytes and every split falls on a UTF-8 char boundary).

### Check

The trailing space must come out as `=20`, and nothing is added after it:

```console
$ printf 'a=b caf\303\251 ' | missive encode qp; echo '|'
a=3Db caf=C3=A9=20|
```

Then run the harness:

```bash
cargo run -p draugr-harness -- 26 --bin /path/to/missive/target/debug/missive --stage qp
```

### Hints

<details>
<summary>Hint 1</summary>

`"a\r\nb\r\n"` and `"a\r\nb"` must give different outputs. Check that whatever you use to split lines can tell them apart.

</details>

<details>
<summary>Hint 2</summary>

Test the boundary by hand: a line of exactly 76 `a`s needs no soft break, and a line of 77 does. In the second case, where may the `=` go?

</details>

### Pitfalls

- Do not forget uppercase hex (`{:02X}`, not `{:02x}`).
- In Q-encoding, `_`, `?`, and `=` are all special and **must** be escaped (`=5F`, `=3F`, `=3D`), otherwise decoders misread underscores as spaces or close the encoded-word early.
- Because `encode_header_q` iterates `text.chars()`, you automatically avoid splitting a multi-byte UTF-8 sequence across encoded-words.

### Go further

Verify your `qp_encode` output against Python's standard library: `python3 -c 'import quopri, sys; sys.stdout.buffer.write(quopri.encodestring(sys.stdin.buffer.read()))'`. Note the subtle difference on whether Python appends a trailing newline.

---

## Stage 4: Compose single-part RFC 5322 and MIME messages (`mime-single`)

### Goal

`missive compose` outputs a complete single-part `text/plain` or `text/html` message with valid RFC 5322 headers (`From`, `To`/`Cc`, `Subject`, `Date`, `Message-ID`, `MIME-Version: 1.0`), omits `Bcc`, selects `7bit`/`quoted-printable`/`base64`, and uses CRLF everywhere.

### Concepts

- **Envelope vs headers.** `Bcc` recipients belong strictly to SMTP `RCPT TO` (stage 7). Putting a `Bcc:` header into the message body defeats the entire point of blind carbon copy.
- **Dates.** RFC 5322 section 3.3 defines the internet date format (e.g., `Sat, 26 Dec 2026 12:30:00 +0530`). Use `jiff::fmt::rfc2822` (note: in `jiff` 1.x the zoned type is `jiff::ZonedDateTime`).
- **Unique `Message-ID`.** Generate 16 random bytes with `getrandom::fill`, format as lower-case hex, and form `<<hex>@<from-domain>>` (RFC 5322 section 3.6.4).
- **Transfer-encoding selection.** `auto` keeps plain ASCII lines ≤ 78 bytes readable as `7bit`, and switches to `quoted-printable` whenever non-ASCII bytes, control characters, or lines > 78 bytes appear. Explicit `7bit` enforces the hard RFC 5322 998-byte limit and rejects non-ASCII.

### Steps

1. Create `src/mime.rs` with types representing the message inputs and the composed message (holding the raw CRLF bytes before dot-stuffing).
2. Write helpers to:
   - format the current local timestamp with `jiff::fmt::rfc2822`,
   - generate random hex identifiers with `getrandom::fill`,
   - select and apply the transfer encoding (`Auto`, `SevenBit`, `QuotedPrintable`, `Base64`) on canonicalized CRLF text, returning `(encoding_name, encoded_body)`.
3. Fold `To` and `Cc` as [Folding address lists](SPEC.md#folding-address-lists) says, and make sure the finished message ends as [How a message ends](SPEC.md#how-a-message-ends) says. Emit headers in order, each terminated with `\r\n`: `From`, `To` (if non-empty, comma-space separated), `Cc` (if non-empty), `Subject` (if present, via `encode_header_q`), `Date`, `Message-ID`, `MIME-Version: 1.0`, `Content-Type: text/<plain|html>; charset=utf-8`, `Content-Transfer-Encoding: <enc>`, followed by `\r\n` and the encoded body.
4. Ensure `Bcc` is **never** written to the headers.
5. Wire `missive compose` to write the composed bytes directly to stdout.
6. Check that every byte sequence for line breaks is `\r\n` (no bare `\n` or `\r`).
7. Add unit tests for header formatting, `Bcc` omission, `auto` switching between `7bit` and `quoted-printable`, explicit `7bit` rejecting non-ASCII and 999-byte lines, and HTML-only single-part messages.

### Check

Your `Date` and `Message-ID` will differ. There is no `Bcc` anywhere:

```console
$ missive compose --from alice@example.com --to bob@example.com --bcc carol@example.com \
    --subject 'Café notes' --body 'See you at 10:00 — café.'
From: alice@example.com
To: bob@example.com
Subject: =?UTF-8?Q?Caf=C3=A9_notes?=
Date: Sat, 26 Dec 2026 12:30:00 +0530
Message-ID: <8f179d608e584bd7a1c04e2b9d5f6a31@example.com>
MIME-Version: 1.0
Content-Type: text/plain; charset=utf-8
Content-Transfer-Encoding: quoted-printable

See you at 10:00 =E2=80=94 caf=C3=A9.
```

Then run the harness:

```bash
cargo run -p draugr-harness -- 26 --bin /path/to/missive/target/debug/missive --stage mime-single
```

### Hints

<details>
<summary>Hint 1</summary>

Check `jiff::ZonedDateTime::now()` and `jiff::fmt::rfc2822::to_string(&now)`. Double-check the exact API with `cargo doc --open -p jiff` if needed.

</details>

<details>
<summary>Hint 2</summary>

For `7bit` validation, allow `0x20..=0x7E`, `0x09`, `0x0D`, and `0x0A`, then split on `\r\n` and check every line's length against 78 (for `auto`) or 998 (for explicit `7bit`).

</details>

### Pitfalls

- Do not include the `Bcc` list when building the header block even if you carry it on the same `MessageSpec` struct.
- Your Quoted-Printable encoder adds no final `\r\n`, but a message always ends with one. Add it where you assemble the message, not in the encoder, or `encode qp` changes too.

### Go further

Verify your `compose` output parses cleanly with Python: `missive compose ... | python3 -c 'import email, sys; m = email.message_from_bytes(sys.stdin.buffer.read()); print(m["Subject"], m.get_payload(decode=True))'`.

---

## Stage 5: Compose `multipart/alternative` and `multipart/mixed` (`mime-multipart`)

### Goal

`missive compose` builds `multipart/alternative` for plain + HTML, `multipart/mixed` for attachments, and nests `multipart/alternative` inside `multipart/mixed` when all three are present — with distinct collision-free boundaries, safe RFC 2183 filenames, and extension-based media types.

### Concepts

- **Multipart framing (RFC 2046 section 5.1.1).** Each part begins with `--<boundary>\r\n`, its own headers, `\r\n`, and its body. After the final part comes `--<boundary>--\r\n`. A boundary must not appear prefixed by `--` anywhere inside any child part.
- **Alternative order (RFC 2046 section 5.1.4).** Parts inside `multipart/alternative` go from least faithful to richest, so `text/plain` comes *before* `text/html`.
- **Safe attachment filenames (RFC 2183 section 2.3).** Never copy a raw CLI path like `../../etc/passwd` or `a;b"c.pdf` into `Content-Disposition: attachment; filename="..."`. Strip directory prefixes (`/` and `\`), replace unsafe characters (non-printable, non-ASCII, `"`, `\`, `;`) with `_`, and fall back to `attachment` if empty.

### Steps

1. In `src/mime.rs`, add helpers:
   ```rust
   pub fn sanitize_filename(path: &str) -> String { todo!() }
   pub fn infer_media_type(path: &Path) -> &'static str { todo!() }
   pub fn build_multipart(subtype: &str, parts: &[RenderedPart]) -> Result<(String, String), MissiveError> { todo!() }
   ```
2. Implement `infer_media_type` using the extension table in [Attachments and `Content-Disposition`](SPEC.md#attachments-and-content-disposition), comparing extensions case-insensitively and defaulting to `application/octet-stream`.
3. Implement `sanitize_filename` by splitting on both `/` and `\` to take only the final component, replacing non-printable, non-ASCII, `"`, `\`, and `;` bytes with `_`, and returning `"attachment"` if the result is empty.
4. Implement `build_multipart`: generate a candidate boundary `missive-<32 lower-case hex>` using `getrandom::fill`. Verify `--<boundary>` does not appear inside any child part's encoded body (retry up to 16 times if it collides). Assemble each part with `--<boundary>\r\n`, part headers, `\r\n`, part body, ensuring a `\r\n` separates non-empty body bytes from the next boundary line, and end with `--<boundary>--\r\n`.
5. Build the MIME tree per [MIME tree structure](SPEC.md#mime-tree-structure):
   - Plain only or HTML only → single-part (stage 4).
   - Plain + HTML → `multipart/alternative`.
   - Any attachments → wrap the optional body part (which may itself be `multipart/alternative`) plus each Base64-encoded attachment part inside `multipart/mixed`.
6. Write unit tests for `sanitize_filename`, `infer_media_type`, boundary collision retry (injecting a fixed boundary), `multipart/alternative` ordering, and nested `multipart/alternative` inside `multipart/mixed` (verifying the two boundaries differ).

### Check

```console
$ printf 'hello\n' > note.txt
$ missive compose --from alice@example.com --to bob@example.com --body 'See file.' --attach note.txt
From: alice@example.com
To: bob@example.com
Date: Sat, 26 Dec 2026 12:30:00 +0530
Message-ID: <b10270a6fa67bbbe3c9d1e4f7a2b8c05@example.com>
MIME-Version: 1.0
Content-Type: multipart/mixed; boundary="missive-6dfa24224c87fd142d766bb3ad0b5e2e"

--missive-6dfa24224c87fd142d766bb3ad0b5e2e
Content-Type: text/plain; charset=utf-8
Content-Transfer-Encoding: 7bit

See file.
--missive-6dfa24224c87fd142d766bb3ad0b5e2e
Content-Type: text/plain
Content-Transfer-Encoding: base64
Content-Disposition: attachment; filename="note.txt"

aGVsbG8K
--missive-6dfa24224c87fd142d766bb3ad0b5e2e--
```

Then run the harness:

```bash
cargo run -p draugr-harness -- 26 --bin /path/to/missive/target/debug/missive --stage mime-multipart
```

### Hints

<details>
<summary>Hint 1</summary>

Represent each MIME node uniformly with `(headers: String, body: String)` (or a `RenderedPart { content_type, transfer_encoding, disposition, body }`). That makes nesting `multipart/alternative` inside `multipart/mixed` trivial: the inner multipart simply produces a `Content-Type: multipart/alternative; boundary="..."` header with no `Content-Transfer-Encoding` and its serialized body.

</details>

<details>
<summary>Hint 2</summary>

For `split(['/', '\\']).next_back()`, be sure to strip trailing slashes only if needed or handle both Unix and Windows-style paths (a user might pass `foo\bar.txt` on Unix).

</details>

### Pitfalls

- Do not forget the `\r\n` before `--<boundary>` when a `text/plain` or `text/html` part body does not end with `\r\n` (otherwise the boundary glues onto the end of the body line and parsers miss it).
- Do not set `Content-Transfer-Encoding: base64` on a `multipart/*` container itself — RFC 2045 section 6.4 forbids encoding composite types with Base64 or Quoted-Printable.

### Go further

Inspect a nested plain + HTML + binary-attachment message with `python3 -c 'import email, sys; msg = email.message_from_bytes(sys.stdin.buffer.read()); print(msg.get_content_type(), [p.get_content_type() for p in msg.walk()])'`.

---

## Stage 6: Connect, parse multi-line replies, and probe (`probe`)

### Goal

`missive probe` resolves `--host`, connects with `--timeout`, reads the `220` greeting, sends `EHLO` (falling back to `HELO` on `500`/`502`), prints the server hostname and advertised extensions, and sends `QUIT`.

### Concepts

- **Persistent read buffer.** A single `read` can return half a line, or two complete replies at once. Keep a `Vec<u8>` buffer across reads so leftover bytes after `CRLF` stay available for the next reply.
- **Overall deadline.** `TcpStream::set_read_timeout` only bounds a *single* `read` call. To stop a server trickling 1 byte every 400 ms from stalling past a 1-second timeout (and to stay responsive to Ctrl-C later), track `Instant::now() + timeout` and pass the remaining time (capped at a short poll slice, e.g. 100 ms) on each read.
- **Multi-line replies (RFC 5321 section 4.2.1).** Continuation lines carry `-` right after the 3-digit code; the final line carries `SP` (or ends immediately with `CRLF`). Every line in a single reply must share the exact same 3-digit code.
- **Extension parsing.** After `EHLO` succeeds with `250`, the first line typically carries the server's hostname (first whitespace-delimited token of its text). Subsequent lines name extensions case-insensitively (`SIZE`, `AUTH`, `8BITMIME`, `STARTTLS`).

### Steps

1. Create `src/reply.rs`:
   ```rust
   pub struct Reply {
       pub code: u16,
       pub lines: Vec<String>,
   }
   pub struct Capabilities {
       pub hostname: Option<String>,
       pub size: Option<u64>,
       pub auth_mechs: Vec<String>,
       pub eight_bit_mime: bool,
       pub starttls: bool,
       pub other: Vec<String>,
       pub used_helo: bool,
   }
   pub fn parse_reply_line(raw: &[u8]) -> Result<(u16, bool, String), MissiveError> { todo!() }
   pub fn parse_capabilities(ehlo_reply: &Reply) -> Capabilities { todo!() }
   ```
   Reject bare CR/LF, non-ASCII or control bytes (except HTAB), lines over 512 bytes (including CRLF), more than 100 lines per reply, and mismatched continuation codes. Accept final lines of the form `250\r\n` with no trailing space.
2. Create `src/wire.rs` wrapping a `TcpStream` with a read buffer, write timeout, overall per-reply deadline, and a shared `Arc<AtomicBool>` shutdown flag (wired up to `ctrlc` in stage 12).
   - Connect by resolving `(host, port)` with `ToSocketAddrs` and calling `TcpStream::connect_timeout` on each address until one succeeds. On total failure, include `cannot connect` and `HOST:PORT` in the error (exit 1).
   - Write commands with `write_all` + loop handling `Interrupted`.
3. Create `src/session.rs` implementing greeting (`220`), `EHLO <ehlo-name>`, fallback to `HELO <ehlo-name>` on `500` or `502`, capability extraction, and `QUIT` (`221`).
4. Wire `missive probe` to print the hostname and extensions as specified in [Output](SPEC.md#output).
5. Add unit tests for `parse_reply_line` (with text, empty final line, continuation, bare LF, mismatched code, oversized line) and `parse_capabilities`.

### Check

Start the stand-in server:

```bash
printf '220 mail.example.com ESMTP\r\n250-mail.example.com\r\n250-SIZE 10485760\r\n250-8BITMIME\r\n250 AUTH PLAIN LOGIN\r\n221 Bye\r\n' | nc -l 127.0.0.1 2525
```

In a second terminal:

```console
$ missive probe --port 2525
hostname: mail.example.com
SIZE 10485760
8BITMIME
AUTH PLAIN LOGIN
```

`nc` shows what your program sent:

```text
EHLO localhost
QUIT
```

Then run the harness:

```bash
cargo run -p draugr-harness -- 26 --bin /path/to/missive/target/debug/missive --stage probe
```

### Hints

<details>
<summary>Hint 1</summary>

When checking a `Reply` line byte slice (already stripped of `\r\n`), verify `bytes.len() >= 3` and the first three bytes are ASCII digits. If `bytes.len() == 3`, it is a final line with empty text; otherwise byte 3 must be `b'-'` (more lines follow) or `b' '` (final line).

</details>

<details>
<summary>Hint 2</summary>

For `Capabilities`, uppercase the first keyword of each line after line 0: if it is `"SIZE"` and a decimal token follows, parse it into `size: Option<u64>`; if `"AUTH"`, uppercase and collect the remaining whitespace-separated mechanism names; recognize `"8BITMIME"` and `"STARTTLS"`, and keep any other extension line verbatim.

</details>

### Pitfalls

- Do not use `BufRead::read_line` on a `TcpStream` — it treats bare `\n` as a line terminator, ignores your per-reply byte limit, and can allocate unbounded memory on a hostile line without a newline.
- `read_reply_line` should report `too large` as soon as the buffered line exceeds 512 bytes *even before `\r\n` arrives*, so a malicious server cannot force unbounded buffering.

### Go further

Test `missive probe` against `postbox serve --port 2525` from tutorial 24 and confirm it prints `hostname`, `SIZE`, `PIPELINING`, and `8BITMIME`.

---

## Stage 7: Deliver messages over SMTP (`deliver`)

### Goal

`missive send` delivers the composed message via `MAIL FROM`, `RCPT TO` (with deduplicated `To`, `Cc`, and `Bcc`), `DATA` with dot-stuffing, and `QUIT`, enforces `--max-size` and server `SIZE`, aborts with `RSET`/`QUIT` on rejected recipients, and treats `DATA`'s `250` reply as the commit point.

### Concepts

- **Byte size before dot-stuffing.** RFC 1870 section 5 defines the `SIZE=` parameter as the octet count of the CRLF-terminated message *before* dot-stuffing. Check `--max-size` locally before connecting (exit 2), and check a non-zero server-advertised `SIZE` right after `EHLO` before sending `MAIL FROM` (exit 5).
- **Dot-stuffing (RFC 5321 section 4.5.2).** When sending the message body, any line starting with `.` gets a second `.` prepended. Your composed message already ends with `\r\n`, so the terminator is just `.\r\n`.
- **All-or-nothing `RCPT`.** If any recipient gets a `4xx`/`5xx` reply, send `RSET`, send `QUIT`, never send `DATA`, and exit 3.
- **Commit point.** Once the server replies `250` to `DATA`, the message is the server's responsibility. If `QUIT` fails or the connection drops afterward, log a warning on stderr and still exit **0**.

### Steps

1. In `src/address.rs`, add a deduplicating helper that collects `to`, `cc`, and `bcc` in order while keeping only the first occurrence of each case-insensitive `dedup_key()`.
2. In `src/wire.rs`, add a dot-stuffing writer method:
   ```rust
   pub fn send_data(&mut self, message: &[u8]) -> Result<(), MissiveError> { todo!() }
   ```
   It sends the message dot-stuffed (see [Framing](SPEC.md#framing)) and then the terminator. Poll the shutdown flag as you go.
3. In `src/session.rs`, implement `deliver(...)`:
   - Enforce `message.len() <= max_size` before connecting (exit 2).
   - After `EHLO`/`HELO`, check server `caps.size` (if `Some(limit)` with `limit > 0` and `message.len() > limit`, send `QUIT` and return exit 5).
   - Send `MAIL FROM:<sender>` (adding ` SIZE=<len>` only if `caps.size.is_some()`). Expect `250` (`530` becomes exit 4; other `4xx`/`5xx` exit 3).
   - For each deduplicated recipient, send `RCPT TO:<rcpt>`. Expect `250` or `251`; on error, send `RSET` (ignoring reply failure), send `QUIT`, and exit 3.
   - Send `DATA`, expect `354`, stream with `send_data`, read final reply (expect `250`).
   - Send `QUIT` and read its reply; if `QUIT` fails or closes early after `DATA 250`, `log::warn!` and return `Ok(data_reply_text)`.
4. Print the `250` reply text (or `"250"` if empty) followed by `\n` to stdout.
5. Add unit tests for dot-stuffing (line starting with `.`, lone `.` line, line with `.` in the middle, an empty body) and recipient deduplication.

### Check

Start the stand-in server:

```bash
printf '220 mail.example.com ESMTP\r\n250 mail.example.com\r\n250 OK\r\n250 OK\r\n354 Go ahead\r\n250 OK: queued\r\n221 Bye\r\n' | nc -l 127.0.0.1 2525
```

In a second terminal:

```console
$ missive send --port 2525 --from alice@example.com --to bob@example.com --body '.hidden dot'
OK: queued
```

`nc` shows what your program sent:

```text
EHLO localhost
MAIL FROM:<alice@example.com>
RCPT TO:<bob@example.com>
DATA
From: alice@example.com
To: bob@example.com
Date: Sat, 26 Dec 2026 12:30:00 +0530
Message-ID: <fe23e539fbb3b18c77d0a94c21e6b853@example.com>
MIME-Version: 1.0
Content-Type: text/plain; charset=utf-8
Content-Transfer-Encoding: 7bit

..hidden dot
.
QUIT
```

Then run the harness:

```bash
cargo run -p draugr-harness -- 26 --bin /path/to/missive/target/debug/missive --stage deliver
```

### Hints

<details>
<summary>Hint 1</summary>

Write the dot-stuffed output into chunks (or a buffered writer of e.g. 16 KiB) rather than calling `write_all` once per byte, so large attachments stay fast while still allowing Ctrl-C checks between chunks.

</details>

<details>
<summary>Hint 2</summary>

Compare the bytes on the wire with the bytes `compose` prints. For a message with no leading dots, the only difference is the final `.\r\n`.

</details>

### Pitfalls

- Sending `SIZE=<n>` to a server that did not advertise `SIZE` in `EHLO` violates RFC 1870 and may be rejected with `501` or `504`.
- Treating a broken pipe during `QUIT` as a delivery failure encourages the caller to retry and send duplicate mail!

### Go further

Deliver a real email with an attachment from `missive send --port 2525` into `postbox serve --domain example.com` (tutorial 24), then read it back using `postbox show` or `maildrop` (tutorial 25).

---

## Stage 8: Authenticate with `AUTH PLAIN` (`auth-plain`)

### Goal

`missive send -u <user>` loads the password safely, refuses cleartext auth to non-loopback hosts without `--allow-cleartext`, redacts secrets from all logs, and completes `AUTH PLAIN` using either the initial-response form (≤ 512 bytes) or the two-step form (> 512 bytes).

### Concepts

- **No password on the CLI.** Command-line arguments are visible to other processes on the system. Read from `--password-file`, then `MISSIVE_PASSWORD`, then config `password_file` (added in stage 11).
- **Cleartext check.** Resolve `--host` *before* connecting. If any returned `SocketAddr::ip()` is not loopback (`!ip.is_loopback()`) and `--allow-cleartext` is false, fail immediately with exit 2 and a message containing `cleartext`.
- **SASL `PLAIN` (RFC 4616 section 2).** The raw payload is `\0<user>\0<password>` (empty authorization identity), Base64-encoded on a **single line** (use `base64_encode`, not `base64_encode_mime`!).
- **512-byte command limit (RFC 5321 section 4.5.3.1.4).** If `AUTH PLAIN <b64>\r\n` fits in 512 bytes, send it in one round-trip. Otherwise send `AUTH PLAIN\r\n`, wait for `334`, and send `<b64>\r\n`.

### Steps

1. Create `src/auth.rs` with:
   - password loading (file reading stops before first `\n`, strips one trailing `\r`; validates 1..=255 UTF-8 bytes with no `\0`, `\r`, or `\n`),
   - username validation (same byte/character rules),
   - loopback verification against resolved `SocketAddr`s,
   - `auth_plain(&mut wire, user, password) -> Result<(), MissiveError>`.
2. Implement `auth_plain`: build `\0<user>\0<password>`, encode with single-line `base64_encode`, check `command_len <= 512`.
   - One-step: log `"C: AUTH PLAIN [redacted]"`, send the line, read reply. Expect `235`.
   - Two-step: send `AUTH PLAIN\r\n`, expect `334`, log `"C: [redacted]"`, send `<b64>\r\n`, expect `235`.
   - Return `MissiveError::Auth` (exit 4) on `535`, `454`, `504`, or unexpected codes. (Unexpected `334` abort with `*` is handled in stage 9.)
3. Never pass raw passwords or Base64 credentials to any `log::*!` macro, error string, or `Debug` output! (Write a small `Secret(String)` wrapper with a custom `Debug` impl printing `"[redacted]"` if helpful.)
4. Integrate credential loading, cleartext check, and `auth_plain` into `send` right after `EHLO` (and after the server `SIZE` check). If `--user` is given on a server that fell back to `HELO`, fail with exit 4 before sending credentials.
5. Add unit tests for password file parsing (`secret`, `secret\n`, `secret\r\n`, empty, contains NUL, too long) and the `AUTH PLAIN` payload encoding.

### Check

Start the stand-in server:

```bash
printf '220 mail.example.com ESMTP\r\n250-mail.example.com\r\n250 AUTH PLAIN\r\n235 OK\r\n250 OK\r\n250 OK\r\n354 Go ahead\r\n250 OK: queued\r\n221 Bye\r\n' | nc -l 127.0.0.1 2525
```

In a second terminal:

```console
$ MISSIVE_PASSWORD=secret missive send --port 2525 -u alice --from alice@example.com --to bob@example.com --body hi
OK: queued
```

`nc` shows what your program sent:

```text
EHLO localhost
AUTH PLAIN AGFsaWNlAHNlY3JldA==
MAIL FROM:<alice@example.com>
...
QUIT
```

Then run the harness:

```bash
cargo run -p draugr-harness -- 26 --bin /path/to/missive/target/debug/missive --stage auth-plain
```

### Hints

<details>
<summary>Hint 1</summary>

Check the exact byte length of `"AUTH PLAIN " + b64 + "\r\n"` — that is `11 + b64.len() + 2 = b64.len() + 13`. When it is `> 512`, switch to two-step mode.

</details>

<details>
<summary>Hint 2</summary>

If `write_line` logs every command at `trace`, add a `write_secret_line(&mut self, line: &str, log_label: &str)` method so trace logging prints `log_label` (`"AUTH PLAIN [redacted]"` or `"[redacted]"`) instead of the actual bytes.

</details>

### Pitfalls

- Checking only the *first* resolved IP of a hostname leaves a hole if DNS returns both `127.0.0.1` and a public address. Require `.all(|addr| addr.ip().is_loopback())`.
- Remember: `--password-file` takes priority over `MISSIVE_PASSWORD`, which takes priority over the config file's `password_file`.

### Go further

Zero out credential buffers on drop (or use the `zeroize` crate) so secrets do not linger in freed heap memory.

---

## Stage 9: Authenticate with `AUTH LOGIN` and handle auth errors (`auth-login`)

### Goal

`missive send` supports `AUTH LOGIN`, selects mechanisms via `--auth` (`auto`, `plain`, `login`) against the server's `EHLO AUTH` list, cancels unexpected `334` challenges with `*`, and exits 4 on all auth failures (`535`, `454`, `504`, `530`, missing mechanism).

### Concepts

- **`AUTH LOGIN`.** Two sequential `334` challenges: send `AUTH LOGIN\r\n`, expect `334`, send `<single-line-base64(user)>\r\n`, expect `334`, send `<single-line-base64(password)>\r\n`, expect `235`. Ignore the prompt text (servers vary between `Username:`, `username`, and whitespace).
- **Negotiation (`--auth auto`).** Match case-insensitively against the mechanisms parsed from `EHLO`: prefer `PLAIN` (standard, RFC 4616) over `LOGIN`. If neither is advertised, or an explicitly requested mechanism is absent, send `QUIT` and exit 4.
- **Cancelling with `*` (RFC 4954 section 4).** If the server sends `334` after an `AUTH PLAIN <initial-response>` (meaning it expects more data we do not have), send `*\r\n`, read its reply, send `QUIT`, and exit 4.
- **`530` on `MAIL FROM`.** If you ran `send` without `--user` and the server requires authentication, it replies `530` — map that to exit 4, not 3.

### Steps

1. In `src/auth.rs`, add:
   - `choose_mechanism(requested: AuthMode, advertised: &[String]) -> Result<SelectedAuth, MissiveError>`,
   - `auth_login(&mut wire, user, password) -> Result<(), MissiveError>`,
   - unexpected-`334` handling in both `auth_plain` (after initial response) and `auth_login` (after password): send `*\r\n`, read reply (ignoring failure if the server already closed), return `MissiveError::Auth`.
2. Ensure every secret write in `auth_login` uses your redacted logger so neither the username's nor password's Base64 string exposes the secret password at `RUST_LOG=trace`.
3. On auth failure in `session.rs`, send `QUIT` (best effort) and return exit 4.
4. Check `MAIL FROM` reply code `530` and map it to `MissiveError::Auth` (exit 4).
5. Add unit tests for `choose_mechanism` covering all combinations of `auto`/`plain`/`login` and advertised lists.

### Check

Start the stand-in server:

```bash
printf '220 mail.example.com ESMTP\r\n250-mail.example.com\r\n250 AUTH LOGIN\r\n334 VXNlcm5hbWU6\r\n334 UGFzc3dvcmQ6\r\n535 Bad credentials\r\n221 Bye\r\n' | nc -l 127.0.0.1 2525
```

In a second terminal:

```console
$ MISSIVE_PASSWORD=secret missive send --port 2525 -u alice --from alice@example.com --to bob@example.com --body hi 2>/dev/null; echo "exit $?"
exit 4
```

`nc` shows what your program sent:

```text
EHLO localhost
AUTH LOGIN
YWxpY2U=
c2VjcmV0
QUIT
```

Then run the harness:

```bash
cargo run -p draugr-harness -- 26 --bin /path/to/missive/target/debug/missive --stage auth-login
```

### Hints

<details>
<summary>Hint 1</summary>

When `--auth auto` sees `AUTH LOGIN PLAIN`, it should still pick `PLAIN` (prefer `PLAIN` over `LOGIN`, regardless of order on the wire).

</details>

<details>
<summary>Hint 2</summary>

Keep `send_quit_best_effort` in `session.rs` so failed auth, `SIZE` refusal, and rejected `RCPT` all politely send `QUIT` without masking the real error if the server hangs up early.

</details>

### Pitfalls

- Do not assume the `334` prompt text is always literally `VXNlcm5hbWU6` or `UGFzc3dvcmQ6`. Check only that the reply code is `334`.
- On `AUTH PLAIN` two-step mode, sending `*` after an *unexpected* third `334` keeps the state machine clean if a misbehaving server stalls mid-exchange.

### Go further

Add a test where `EHLO` advertises `AUTH` across two separate `250-AUTH` lines (RFC 4954 allows only one `AUTH` line, though some servers split mechanisms) and decide whether to merge them cleanly.

---

## Stage 10: Harden framing, error handling, and deadlines (`errors`)

### Goal

Split replies, multiple replies in one TCP packet, malformed/mismatched/oversized/truncated replies, and silent or trickling servers all behave strictly as specified in [Error and edge-case examples](SPEC.md#error-and-edge-case-examples).

### Concepts

- **Stream framing.** TCP has no message boundaries. A single `read` may deliver `"220 a"` or `"250 OK\r\n221 Bye\r\n"`. Your persistent buffer in `src/wire.rs` must return only up to the first `\r\n` and keep the rest untouched for the next call.
- **Strict error vocabulary.** The spec and tests check for clear diagnostic keywords on stderr: `invalid` (malformed syntax, bare LF/CR, mismatched multi-line codes), `too large` (line > 512 bytes or > 100 lines), `incomplete` (EOF before CRLF or final line), and `timed out` (connect, read, write, or overall reply deadline exceeded).
- **Per-reply deadline.** Recompute `deadline.saturating_duration_since(Instant::now())` before every `read` call. Once elapsed, return `timed out` even if bytes trickled in steadily.

### Steps

1. Review `src/wire.rs` and `src/reply.rs` line by line against every edge case:
   - Bare `\n` without preceding `\r` → `invalid` (exit 1).
   - Bare `\r` not followed by `\n` → `invalid` (exit 1).
   - Buffered line exceeds 512 bytes (or 512 bytes read with no `\r\n`) → `too large` (exit 1).
   - More than 100 lines in one multi-line reply → `too large` (exit 1).
   - Continuation code differs from first line's code → `invalid` (exit 1).
   - EOF mid-line or after a `code-` continuation line → `incomplete` (exit 1).
   - Remaining deadline hits zero → `timed out` (exit 1).
2. Add unit tests driving your reply parser with:
   - a reply fed one byte at a time,
   - two complete replies in one chunk,
   - bare LF, bare CR, control bytes, non-ASCII bytes,
   - line lengths 512 (pass) and 513 (fail),
   - 100 lines (pass) and 101 lines (fail),
   - mismatched continuation code, and EOF after continuation.

### Check

Start the stand-in server:

```bash
printf '220 mail.example.com\r\n250-first\r\n251 second\r\n' | nc -l 127.0.0.1 2525
```

In a second terminal:

```console
$ missive probe --port 2525 2>/dev/null; echo "exit $?"
exit 1
```

`nc` shows what your program sent:

```text
EHLO localhost
```

Then run the harness:

```bash
cargo run -p draugr-harness -- 26 --bin /path/to/missive/target/debug/missive --stage errors
```

### Hints

<details>
<summary>Hint 1</summary>

When checking for bare `\n` and `\r` in your read buffer, inspect bytes as they arrive up to the first `\r` or `\n`: if you hit `\n` first, it is a bare LF (`invalid`); if you hit `\r`, wait for the very next byte (if buffered or on next read) and reject anything other than `\n` (`invalid`).

</details>

<details>
<summary>Hint 2</summary>

`io::ErrorKind::WouldBlock` and `io::ErrorKind::TimedOut` both indicate read timeouts on different platforms (`TimedOut` on Linux/macOS in some cases, `WouldBlock` in others). Handle both identically, and also check `self.shutdown.load(Ordering::Acquire)` on every loop turn.

</details>

### Pitfalls

- Do not reset `deadline` on each successful `read`! Compute `deadline = Instant::now() + self.timeout` *once* at the start of reading a reply.
- If the server sends `250-first\r\n` and closes, your error must say `incomplete`, not `invalid`.

### Go further

Write an integration test with a loopback `TcpListener` thread that sends every reply one byte at a time with a small sleep, and confirm `missive send` delivers cleanly.

---

## Stage 11: TOML configuration and precedence (`config`)

### Goal

`--config` (or `MISSIVE_CONFIG`) loads a strict TOML file, rejects unknown keys and out-of-range values with exit 2 (even for keys unused by the chosen subcommand), and applies precedence **flag > env > file > default**.

### Concepts

- **No implicit config file.** Only open a file when `--config` or `MISSIVE_CONFIG` is given.
- **Strict deserialization.** `#[serde(deny_unknown_fields)]` catches typos immediately instead of silently ignoring them.
- **Avoiding clap defaults masking config.** If a `clap` field has `default_value = "587"`, you cannot tell whether the user passed `--port 587` or omitted it. Leave CLI fields as `Option<T>` and resolve `cli.field.or(file.field).unwrap_or(default)`. Remember `clap`'s `env = "..."` already gives `cli.field` flag-over-env precedence, so `cli.field` holds `Some(flag)` or `Some(env)` or `None`!
- **Lists replace whole.** For `to`, `cc`, and `bcc`, if the CLI or env supplied a non-empty list, use it completely instead of merging with the config file's list.

### Steps

1. Create `src/config.rs` with a `FileConfig` struct (`#[derive(Deserialize)]` and `#[serde(deny_unknown_fields)]`) containing optional fields matching [Configuration](SPEC.md#configuration).
2. Load and validate the file whenever `--config` / `MISSIVE_CONFIG` is set — **for `probe`, `compose`, and `send`**, before running any command logic. Validate every populated field (including `port` 1..=65535, `timeout` 1..=3600, `max_size` 1024..=104857600, addresses, `ehlo_name`, `auth`, `text_encoding`, `user`).
3. Resolve each setting using `flag/env > file > default`.
4. Include `file.password_file` as the third password source (after `--password-file` and `MISSIVE_PASSWORD`).
5. Add unit tests for unknown keys, wrong types, out-of-range values, precedence overrides, and list replacement.

### Check

Write a configuration file:

```bash
printf 'port = 2525\nehlo_name = "from-file.example"\n' > missive.toml
```

Start the stand-in server:

```bash
printf '220 mail.example.com ESMTP\r\n250 mail.example.com\r\n221 Bye\r\n' | nc -l 127.0.0.1 2525
```

In a second terminal:

```console
$ missive probe --config missive.toml
hostname: mail.example.com
```

`nc` shows what your program sent:

```text
EHLO from-file.example
QUIT
```

Then run the harness:

```bash
cargo run -p draugr-harness -- 26 --bin /path/to/missive/target/debug/missive --stage config
```

### Hints

<details>
<summary>Hint 1</summary>

With `clap`, `#[arg(long, env = "MISSIVE_PORT")] port: Option<u16>` handles both `--port` and `MISSIVE_PORT` with flag beating env automatically; then `.or(file.port).unwrap_or(587)` completes the 4-level chain.

</details>

<details>
<summary>Hint 2</summary>

For `toml` parsing, `toml::from_str::<FileConfig>(&text)` returns a descriptive error with line and column numbers; map it to your exit-2 config error variant.

</details>

### Pitfalls

- If `config.toml` has an invalid `from = "not-an-email"` and the user runs `missive probe --config config.toml`, the spec still requires exit 2! Validate the entire `FileConfig` eagerly.
- Do not fail if `config.toml` sets `to = []` when the user passes `--to bob@example.com`; validate "at least one recipient" only *after* merging precedence for `compose` and `send`.

### Go further

Relative `password_file` paths are resolved from the current directory. What would change for your users if they were resolved from the configuration file's folder? Write down the trade-off; keep the behavior the specification asks for.

---

## Stage 12: Graceful Ctrl-C shutdown (`shutdown`)

### Goal

Pressing Ctrl-C (`SIGINT`) stops `missive` promptly with exit status **130**, never commits a half-written message, and warns on stderr if interrupted after the terminating `.\r\n` has been sent before `250` arrives.

### Concepts

- **Short poll slices.** A blocking `read` with a 30-second socket timeout ignores an `AtomicBool` set by a signal handler until the read returns. Setting the per-call read timeout to `min(remaining, 100ms)` lets the loop check the flag 10 times per second with negligible overhead while preserving the exact overall deadline.
- **No half-committed mail.** Before sending `.\r\n`, dropping the socket guarantees the server discards the incomplete `DATA` transaction. *After* sending `.\r\n` but before reading `250`, the server may or may not have queued the message — warn the user explicitly that delivery status is unknown.

### Steps

1. In `main.rs`, create `let shutdown = Arc::new(AtomicBool::new(false));` and register a `ctrlc::set_handler` closure that stores `true` with `Ordering::Release`.
2. Pass `Arc::clone(&shutdown)` into `wire.rs` and `session.rs`.
3. Poll `shutdown.load(Ordering::Acquire)`:
   - before every SMTP command and reply,
   - inside the `read` loop whenever `WouldBlock`/`TimedOut` occurs (using `min(remaining, 100ms)`),
   - between write chunks in `send_data`.
4. Return `MissiveError::Interrupted` (exit **130**).
5. In `session.rs`, track `let mut terminator_sent = false;`, set it to `true` right after `.\r\n` is flushed, and if `Interrupted` occurs while waiting for the `DATA` `250` reply, emit a warning via `log::warn!` stating that delivery status is unknown before returning exit 130.

### Check

Start a server that never says anything:

```bash
nc -l 127.0.0.1 2525
```

In a second terminal, run the command below and press Ctrl-C while it waits:

```console
$ missive probe --port 2525
^C
$ echo $?
130
```

Then run the harness:

```bash
cargo run -p draugr-harness -- 26 --bin /path/to/missive/target/debug/missive --stage shutdown
```

### Hints

<details>
<summary>Hint 1</summary>

Register the `ctrlc` handler *before* resolving hosts or opening sockets so a quick Ctrl-C during DNS/connect is still caught cleanly.

</details>

<details>
<summary>Hint 2</summary>

Check `ctrlc` with `features = ["termination"]` on macOS and Linux — `ctrlc::set_handler` installs a handler for `SIGINT` (and `SIGTERM`). Do not call `std::process::exit` inside the signal handler; set the `AtomicBool` and let normal unwinding close sockets and flush stderr cleanly.

</details>

### Pitfalls

- Calling `set_read_timeout(Some(Duration::from_millis(100)))` without tracking the real `Instant` deadline would make your `--timeout` flag stop working. Always clamp each slice to `remaining = deadline.saturating_duration_since(Instant::now())`.
- If a write loop gets `ErrorKind::Interrupted` (`EINTR`), check the `shutdown` flag right away before retrying `write`.

### Go further

- Add an integration test that sends `missive send` against a real `postbox` instance (tutorial 24) with plain text, HTML, an attachment, and a `Bcc` recipient, then inspects the stored file in `postbox`'s spool with `python3`'s `email` module.
- Add `STARTTLS` once you reach tutorial 52, and enforce refusing `AUTH PLAIN`/`LOGIN` unless TLS is active or loopback is used.
- Add `RFC 2231` filename parameter encoding for non-ASCII attachment filenames.
