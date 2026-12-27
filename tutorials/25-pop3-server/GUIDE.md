# 25. POP3 server: guide

Fourteen stages. Stages 1 to 5 set up the server, line framing, authentication, and exclusive locking. Stages 6 to 11 serve the SMTP spool and enforce the POP3 state machine. Stages 12 to 14 add connection limits, timeouts, graceful shutdown, and TOML configuration. Every stage leaves your program compiling and runnable. Requirement ids such as **R12** refer to the [specification](SPEC.md).

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new maildrop
cd maildrop
```

Add these dependencies to `Cargo.toml`:

```toml
[dependencies]
anyhow = "1.0.105"
clap = { version = "4.6.10", features = ["derive", "env"] }
ctrlc = { version = "3.5.4", features = ["termination"] }
env_logger = "0.11.13"
log = "0.4.35"
md-5 = "0.11.0"
serde = { version = "1.0.230", features = ["derive"] }
subtle = "2.6.1"
thiserror = "2.0.24"
toml = "1.2.3"
```

| Crate | Why |
|---|---|
| [`clap`](https://docs.rs/clap) | Command line parsing; `env` reads environment variables |
| [`thiserror`](https://docs.rs/thiserror) | Typed errors in the library |
| [`anyhow`](https://docs.rs/anyhow) | Error context in `main.rs` |
| [`log`](https://docs.rs/log), [`env_logger`](https://docs.rs/env_logger) | Diagnostics on stderr |
| [`md-5`](https://docs.rs/md-5) | `APOP` challenge digest and `UIDL` content hash (stages 4 and 7) |
| [`subtle`](https://docs.rs/subtle) | Constant-time credential comparison (stages 3 and 4) |
| [`ctrlc`](https://docs.rs/ctrlc) | Handling Ctrl-C cleanly (stage 13) |
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | TOML configuration file (stage 14) |

There is no POP3 crate and no async runtime.

Aim for a layout like this as you grow:

```text
src/
  main.rs       parse CLI, initialize logging, map errors to exit codes
  lib.rs        module declarations
  config.rs     settings, TOML loading, precedence, validation
  users.rs      users file parsing, mailbox validation, credential checks
  lock.rs       in-process + File::try_lock maildrop locking with RAII guard
  spool.rs      snapshot loading, octet sizing, streaming UIDL/RETR/TOP, delete
  lines.rs      bounded CRLF command reader with deadline and shutdown check
  command.rs    command parsing and canonical integer validation
  session.rs    per-connection state machine
  server.rs     listener loop, concurrency limit, shutdown coordination
```

Keep the package name `maildrop` so log targets match the examples.

To run the harness, run `cargo build` in your project, then from the Draugr repository:

```bash
cargo run -p draugr-harness -- 25 --bin /path/to/maildrop/target/debug/maildrop --stage greet
```

`--stage` runs every stage up to and including the named stage. Keep these clean as you go:

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
```

For manual sessions, use `nc -c 127.0.0.1 1110` on macOS or `nc -C 127.0.0.1 1110` on Linux so Enter sends CRLF.

## Stage 1: Listen, greet, and quit (`greet`)

### Goal

`maildrop serve` validates `--spool` and `--users`, binds, logs the listening address, greets each client with a unique timestamp, answers `QUIT`, and closes (**R1** to **R3**).

### Concepts

- **Server speaks first.** A POP3 client waits for a single `+OK` line immediately after connecting.
- **Unique greeting timestamps.** RFC 1939 [section 7](https://www.rfc-editor.org/rfc/rfc1939#section-7) embeds an RFC 822 `msg-id` inside angle brackets in the greeting so `APOP` challenges never repeat across connections. Combining process ID, an [`AtomicU64`](https://doc.rust-lang.org/std/sync/atomic/struct.AtomicU64.html) counter, Unix epoch seconds ([`SystemTime`](https://doc.rust-lang.org/std/time/struct.SystemTime.html)), and the configured hostname keeps every greeting unique.
- **Fail fast at startup.** Verify the spool directory and users file exist before binding, and map startup/runtime failures to exit status 1 and CLI errors to exit status 2.

### Steps

1. Set up `clap` derive with a `serve` subcommand and the flags from [Command line](SPEC.md#command-line) (including environment variable bindings via `env = "..."` and value ranges). Keep `--config` parsed even though you will load it in stage 14.
2. Initialize `env_logger` defaulting to `info` when `RUST_LOG` is unset.
3. Validate that `--spool` exists and is a directory (`std::path::Path::is_dir`), and that `--users` can be opened and read (you will parse it fully in stage 3).
4. Validate `--hostname`: 1 to 255 bytes of ASCII letters, digits, `.`, `-`, and `_`.
5. Bind [`TcpListener`](https://doc.rust-lang.org/std/net/TcpListener.html) to `host:port`, read back `local_addr()`, and log `listening on <addr>` at `info` level.
6. Accept connections in a loop (one at a time for now). Send the greeting, read a line, answer `QUIT` (case-insensitive) with `+OK <hostname> POP3 server signing off\r\n`, and close. Never let one client's I/O error terminate the server.

### Check

```console
$ mkdir -p spool && printf 'alice@example.com:secret\n' > users.txt
$ maildrop serve --hostname mail.example.com --spool spool --users users.txt
[2026-12-26T09:00:00Z INFO  maildrop::server] listening on 127.0.0.1:1110
```

```console
$ printf 'QUIT\r\n' | nc 127.0.0.1 1110
+OK mail.example.com POP3 server ready <4821.1.1798272000@mail.example.com>
+OK mail.example.com POP3 server signing off
```

Run the harness with `--stage greet`.

### Hints

<details>
<summary>Hint 1</summary>

Return [`ExitCode`](https://doc.rust-lang.org/std/process/struct.ExitCode.html) from `main`. `clap` exits with status 2 automatically on invalid arguments; wrap your own runtime errors in `ExitCode::from(1)` after printing them to stderr.
</details>

<details>
<summary>Hint 2</summary>

Pass an `Arc<AtomicU64>` sequence counter to each connection handler so `fetch_add(1, Ordering::Relaxed) + 1` produces a strictly increasing ID even after you move to threads.
</details>

### Pitfalls

- Logging `self.port` instead of `listener.local_addr()?.port()` breaks `--port 0` (the test harness and OS-assigned ports).
- Forgetting to flush buffered writers leaves the client waiting forever for the greeting.

### Go further

- Log each connection's peer address on connect and disconnect at `debug` level.

## Stage 2: Frame bounded CRLF command lines (`lines`)

### Goal

Read commands strictly terminated by CRLF, capped at 255 bytes, handling split reads, coalesced (pipelined) reads, bare CR/LF, forbidden bytes, unknown verbs, and syntax errors (**R5**, **R6**).

### Concepts

- **TCP is a byte stream, not a message stream.** A single `read` may deliver `"QU"`, then `"IT\r"`, then `"\n"`, or it may deliver `"CAPA\r\nSTLS\r\nQUIT\r\n"` all at once. Your reader must keep unconsumed bytes in a buffer between calls.
- **Why bare CR/LF matter.** If you used `BufRead::read_line`, `"USER a\nQUIT\r\n"` would silently split into two commands. In mail protocols, disagreeing on line boundaries lets attackers smuggle hidden commands.
- **Bounded draining.** When a line exceeds 255 bytes, discard incoming bytes until the terminating CRLF instead of growing a `Vec<u8>` indefinitely.

### Steps

1. Write a line reader over `TcpStream` that maintains an internal byte buffer and cursor (or uses [`BufRead::fill_buf`](https://doc.rust-lang.org/std/io/trait.BufRead.html#tymethod.fill_buf) and `consume`). Scan for `\r\n` strictly.
2. Distinguish four outcomes: `Line(Vec<u8>)` (without `\r\n`), `TooLong` (drained through the next `\r\n`), `Invalid` (contained a bare `\r`, bare `\n`, or byte outside `0x20..=0x7E`), and `Eof` (clean EOF before any bytes of a new line, or truncated mid-line).
3. Cap lines at 255 bytes **including** the terminating CRLF (so at most 253 bytes of content before `\r\n`).
4. Write a command parser that splits an optional keyword (3 to 4 ASCII letters, matched case-insensitively) from the rest of the line at the first single space (`0x20`). Reject empty lines and unknown keywords with `-ERR unknown command\r\n`. Reject `QUIT` with any trailing argument with `-ERR syntax error\r\n`.
5. Loop per connection reading and dispatching commands until `QUIT` or `Eof`.

### Check

```console
$ printf 'CAPA\r\nUSER a\nQUIT\r\nQUIT extra\r\nQUIT\r\n' | nc 127.0.0.1 1110
+OK mail.example.com POP3 server ready <4821.2.1798272001@mail.example.com>
-ERR unknown command
-ERR invalid command
-ERR syntax error
+OK mail.example.com POP3 server signing off
```

Run the harness with `--stage lines`.

### Hints

<details>
<summary>Hint 1</summary>

Track whether the previous byte was `\r` across buffer refills, so a `\r` at the end of one TCP read and a `\n` at the start of the next still count as CRLF.
</details>

<details>
<summary>Hint 2</summary>

A line can be both too long and full of forbidden bytes. Decide on the length first: [the specification](SPEC.md#command-lines) says `TooLong` wins.
</details>

### Pitfalls

- Calling `bytes.trim_ascii()` on the line before checking arguments breaks `PASS` later, because leading and trailing spaces belong to passwords.
- Forgetting to consume the `\r\n` when draining an oversized line causes the next read to see an empty line.
- Treating `EOF` right after `USER a` (with no CRLF) as a valid command.

### Go further

- Add unit tests that feed your line reader one byte at a time, and tests that feed three commands in a single chunk.

## Stage 3: Users file, `USER`/`PASS`, and concurrency (`auth`)

### Goal

Parse and validate `users.txt`, authenticate with `USER` and `PASS` (including `--domain` normalization and case-insensitive lookup), and serve multiple clients concurrently (**R4**, **R7** to **R10**).

### Concepts

- **Avoiding user enumeration.** If `USER nobody` returned `-ERR` while `USER alice` returned `+OK`, attackers could discover valid mailboxes before guessing passwords. Accepting any syntactically valid `USER` and failing only at `PASS` with a generic error avoids that leak.
- **Constant-time comparison.** Ordinary `==` returns early on the first differing byte. [`subtle::ConstantTimeEq`](https://docs.rs/subtle/latest/subtle/trait.ConstantTimeEq.html) compares all bytes without short-circuiting. When a user is absent, compare against a dummy slice so timing stays uniform.
- **Why passwords aren't trimmed.** POP3 passes everything after the single space following `PASS` verbatim, so `users.txt` splits on the first `:` and keeps spaces in the password field.
- **Thread per connection.** Wrap shared read-only state (config, user store) in [`Arc`](https://doc.rust-lang.org/std/sync/Arc.html) and spawn a [`std::thread`](https://doc.rust-lang.org/std/thread/fn.spawn.html) per accepted socket.

### Steps

1. Implement mailbox name validation matching [Users file](SPEC.md#users-file): lower-case, optional `@domain`, strict character sets, no leading/trailing `.`, no `..`. This guarantees a login name can never escape `--spool`.
2. Parse `users.txt` line by line (stripping `\r\n` or `\n`). Ignore blank lines and lines whose first non-blank character is `#`. Split on the first `:`, validate mailbox and password (`1..=248` bytes of `0x20..=0x7E`), and reject duplicates after lower-casing.
3. On Unix (`#[cfg(unix)]`), inspect [`std::os::unix::fs::PermissionsExt::mode`](https://doc.rust-lang.org/std/os/unix/fs/PermissionsExt.html#tymethod.mode) on the users file and log a warning if `mode & 0o077 != 0`. Never log passwords.
4. Implement `USER <name>` (`1..=200` visible ASCII `0x21..=0x7E`, no spaces) storing the pending username on the session and replying `+OK\r\n`. A second `USER` overwrites the pending username.
5. Implement `PASS <password>` (`1..=248` printable ASCII `0x20..=0x7E`, preserving spaces). Require a pending `USER`, always clear it after checking, normalize the mailbox name with `--domain` if it has no `@`, compare the MD5 digests of the supplied and stored passwords in constant time (the `md-5` crate; see stage 4 for its API), and enter `TRANSACTION` on success (reporting `0 messages (0 octets)` until stage 6).
6. Spawn a worker thread for each accepted TCP connection.

### Check

The server reads the users file only at startup. Write this one, then stop your server and start it again:

```console
$ printf 'alice@example.com:  p:w  \n' > users.txt
$ printf 'USER alice@example.com\r\nPASS   p:w  \r\nQUIT\r\n' | nc 127.0.0.1 1110
+OK mail.example.com POP3 server ready <4821.3.1798272002@mail.example.com>
+OK
+OK maildrop has 0 messages (0 octets)
+OK mail.example.com POP3 server signing off
```

Run the harness with `--stage auth`.

### Hints

<details>
<summary>Hint 1</summary>

When splitting `PASS secret` at the first space, note that `PASS   p:w  ` has **three** spaces between `PASS` and `p:w`: one is the protocol delimiter and two belong to the password (`"  p:w  "`). Do not use `split_whitespace`.
</details>

<details>
<summary>Hint 2</summary>

[`subtle::ConstantTimeEq::ct_eq`](https://docs.rs/subtle/latest/subtle/trait.ConstantTimeEq.html) returns a `Choice`; call `.into()` to get a `bool`. On slices of different lengths it returns at once, which is why you compare two 16-byte digests and not the passwords themselves.
</details>

### Pitfalls

- Forgetting to clear `pending_user` on a failed `PASS` lets a client brute-force passwords with repeated `PASS` commands without re-sending `USER`.
- Allowing `..` or `/` in `users.txt` creates a path traversal vulnerability when opening the spool directory.
- Printing `Debug` output of your user map or command struct accidentally logs passwords. Write a custom `Debug` or log only command verbs.

### Go further

- Add a unit test checking that `alice@example.com` matches `Alice@Example.COM` and that `--domain` does not double-append when the user already includes `@`.

## Stage 4: `APOP` challenge-response authentication (`apop`)

### Goal

Support `APOP <name> <digest>` using each connection's greeting timestamp and MD5 (**R11**).

### Concepts

- **Challenge-response.** Instead of sending the password directly, the client sends `MD5(timestamp + password)` as 32 lower-case hex digits (RFC 1939 [section 7](https://www.rfc-editor.org/rfc/rfc1939#section-7)). The timestamp **must** include its surrounding `<` and `>`.
- **Weakness of APOP.** MD5 is cryptographically broken and the server must store plaintext passwords. `APOP` is still common in POP3 test tools and illustrates how nonces work; real deployments rely on TLS.
- **No replay across connections.** Each connection computes the expected digest against its own greeting timestamp, never another connection's.

### Steps

1. Keep the exact `<pid>.<seq>.<unix>@<hostname>` timestamp string in the per-connection session state.
2. Parse `APOP`: require **exactly** two space-separated arguments (`<name>` and `<digest>`). Validate `<name>` as in `USER`, and verify `<digest>` is exactly 32 ASCII bytes in `'0'..='9'` or `'a'..='f'`. Upper-case hex or wrong length returns `-ERR syntax error\r\n`.
3. Clear any pending `USER` when `APOP` is evaluated (even if the digest is wrong).
4. Use [`md_5::Md5`](https://docs.rs/md-5/latest/md5/type.Md5.html) and [`Digest`](https://docs.rs/md-5/latest/md5/trait.Digest.html): feed the timestamp bytes, then the stored password bytes (or a dummy byte slice if the user is missing), finalize, decode the client's hex digest to 16 bytes (or format the digest as lower-case hex), and compare in constant time with `subtle::ConstantTimeEq`.
5. On match, enter `TRANSACTION`; otherwise return `-ERR invalid credentials\r\n`.

### Check

Run the harness with `--stage apop`. It checks the syntax errors, logs in with the digest of the connection's own timestamp, and tries that digest again on another connection.

Then try it yourself with Python. Stage 3 left a password full of spaces in `users.txt`, so put the simple one back and restart your server:

```bash
printf 'alice@example.com:secret\n' > users.txt
```

```bash
python3 -c '
import hashlib, poplib
c = poplib.POP3("127.0.0.1", 1110)
ts = c.welcome.split(b"<", 1)[1].split(b">", 1)[0]
ts = b"<" + ts + b">"
digest = hashlib.md5(ts + b"secret").hexdigest()
print(c._shortcmd(f"APOP alice@example.com {digest}"))
print(c.quit())
'
```

Expected:

```text
b'+OK maildrop has 0 messages (0 octets)'
b'+OK mail.example.com POP3 server signing off'
```

### Hints

<details>
<summary>Hint 1</summary>

Check the RFC 1939 section 7 test vector in a unit test: timestamp `<1896.697170952@dbc.mtview.ca.us>` with password `tanstaaf` must produce `c4c9334bac560ecc979e58001b3e22fb`.
</details>

<details>
<summary>Hint 2</summary>

In `md-5` 0.11, `Md5::new()`, `.update(...)`, and `.finalize()` come from the re-exported `Digest` trait (`use md5::{Digest, Md5};`). The finalized output is a 16-byte array whose bytes you can format as `{byte:02x}` or compare directly with the 16 decoded bytes of the client's hex string.
</details>

### Pitfalls

- Hashing the timestamp without `<` and `>` produces the wrong digest for every client.
- Comparing hex strings directly with `==` instead of constant-time comparison.
- Allowing `USER` followed by a failed `APOP` to leave `pending_user` set.

### Go further

- Verify that `popr --apop` from tutorial 22 logs in cleanly against your server.

## Stage 5: Exclusive maildrop locking (`lock`)

### Goal

Acquire an exclusive lock on a user's maildrop **after** authentication succeeds, returning `-ERR [IN-USE] maildrop already locked` to a second concurrent session across threads or separate server processes (**R12**).

### Concepts

- **Why two layers of locking.**
  - [`std::fs::File::try_lock`](https://doc.rust-lang.org/std/fs/File.html#method.try_lock) (stabilized in Rust 1.89) takes a non-blocking OS lock on a lock file. It is what stops a second `maildrop` *process*, which shares no memory with yours.
  - Inside one process, the standard library leaves much about locking to the platform. An `Arc<Mutex<HashSet<String>>>` states your own rule (one session per maildrop) without depending on those details.
- **Why not unlink the lock file?** If Process A unlocks and deletes `alice.lock` while Process B already opened it and Process C creates a new `alice.lock`, B and C end up holding locks on *different inodes* simultaneously. Leaving the empty file inside `<spool>/.locks/` prevents that race.
- **Why `<spool>/.locks/`?** Placing lock files outside `<spool>/<mailbox>/` keeps mailbox folders containing only `<number>.eml` files, and `postbox list` ignores `.locks/`.
- **Why authenticate before locking.** Returning `[IN-USE]` before checking credentials tells attackers which users are currently logged in (RFC 2449 [section 8.1.2](https://www.rfc-editor.org/rfc/rfc2449#section-8.1.2)).
- **RAII guard.** Wrapping both the `HashSet` entry and the `File` handle in a struct implementing [`Drop`](https://doc.rust-lang.org/std/ops/trait.Drop.html) guarantees the lock is released on `QUIT`, EOF, timeout, error, or panic.

### Steps

1. Create a `LockTable` holding an `Arc<Mutex<HashSet<String>>>` and the path to `<spool>/.locks`.
2. When acquiring a lock for a normalized mailbox name:
   - First try inserting the mailbox name into the `HashSet`. If already present, return `Locked`.
   - Ensure `<spool>/.locks` exists (`create_dir_all`), open or create `<mailbox>.lock` (`write(true).create(true).truncate(false)`), and call `file.try_lock()`.
   - If `try_lock` returns [`TryLockError::WouldBlock`](https://doc.rust-lang.org/std/fs/enum.TryLockError.html), remove the name from the `HashSet` (do not leak it!) and return `Locked`.
   - On any other I/O error, remove the name from the `HashSet` and return an internal error.
3. Return a `MaildropLock` guard whose `Drop` releases the OS lock **first** and removes the mailbox name from the `HashSet` **second**. In the other order, another thread can claim the name while the file is still locked and get a false `[IN-USE]`. Note that `Drop::drop` runs *before* the struct's fields are dropped, so letting the `File` drop on its own is too late: see [`File::unlock`](https://doc.rust-lang.org/std/fs/File.html#method.unlock). Do not call `remove_file` on the lock file.
4. In `PASS` and `APOP`, acquire the lock **only after** constant-time credential verification succeeds. If `Locked`, stay in `AUTHORIZATION` and send `-ERR [IN-USE] maildrop already locked\r\n`.
5. Keep the `MaildropLock` inside the `TRANSACTION` state value so dropping or transitioning out of `TRANSACTION` automatically unlocks the mailbox.

### Check

Run the harness with `--stage lock`. Its second test spawns **two** `maildrop` processes sharing one spool and confirms the lock blocks across processes and releases when the first connection drops.

### Hints

<details>
<summary>Hint 1</summary>

If you model the session state as an enum where `Transaction` owns the `MaildropLock` value, it becomes impossible at compile time to enter `TRANSACTION` without holding a lock or to leave `TRANSACTION` without releasing it.
</details>

<details>
<summary>Hint 2</summary>

If `lock_file.try_lock()` fails, wrap the `HashSet` cleanup in a small helper or remove it explicitly before returning so a failed `try_lock()` never permanently locks the mailbox inside the process.
</details>

### Pitfalls

- Calling `truncate(true)` when opening the lock file is harmless for empty files, while `create_new(true)` fails the second time and breaks locking because the file intentionally remains on disk.
- Calling `std::fs::remove_file` on the `.lock` file in `Drop` reintroduces the inode race.
- Checking the lock before verifying the password violates RFC 2449 section 8.1.2 and leaks active sessions.

### Go further

- What happens if a `maildrop` process is killed with `kill -9`? Confirm that the OS automatically releases `File::try_lock()` and the next server can lock the mailbox immediately.

## Stage 6: Snapshot the SMTP spool, `STAT`, and `LIST` (`spool`)

### Goal

When entering `TRANSACTION`, take a snapshot of `<spool>/<mailbox>/`, compute each message's octet size accurately, and answer `STAT` and `LIST` (**R13**, **R14**).

### Concepts

- **SMTP spool layout.** `postbox` (tutorial 24) writes regular files named `<number>.eml` inside `<spool>/<mailbox>/` and creates a mailbox folder only when the first message arrives. So a missing mailbox folder means an **empty maildrop**, not an error.
- **Canonical filenames and symlink safety.** Only regular files whose names match a canonical positive decimal integer (`1`, `2`, `10`, not `01`, `0`, or `-1`) followed by `.eml` are included. Use [`std::fs::symlink_metadata`](https://doc.rust-lang.org/std/fs/fn.symlink_metadata.html) (or `DirEntry::file_type`, which does not follow symlinks) and check `is_file()` so symlinks pointing outside the spool are ignored.
- **Numeric sorting.** String sorting puts `10.eml` before `2.eml`. Parse the stem as `u64` and sort by that integer.
- **CRLF size accounting.** RFC 1939 [section 11](https://www.rfc-editor.org/rfc/rfc1939#section-11) counts the transmitted octet size (excluding dot-stuffing). If a non-empty file does not end in `\r\n`, `maildrop` appends `\r\n` when serving it, so add 2 bytes to its reported size.

### Steps

1. Write a canonical positive integer parser for both spool stems (`u64`, `>= 1`) and POP3 message numbers (`u32`, `>= 1`, no leading zeros or `+`).
2. When opening a maildrop snapshot for `<mailbox>`:
   - If `<spool>/<mailbox>` returns `ErrorKind::NotFound`, return an empty snapshot.
   - Read entries with [`std::fs::read_dir`](https://doc.rust-lang.org/std/fs/fn.read_dir.html). Keep only entries where `entry.file_type()?.is_file()` and the filename is `<canonical-u64>.eml`.
   - Sort ascending by the numeric stem.
   - Inspect each file (streaming in a small fixed buffer) to compute its served byte size: file length, plus 2 if non-empty and its last two bytes are not `\r\n`.
   - Store the snapshot in `TRANSACTION` with a `deleted: bool` flag per message (initially `false`).
3. Update the `PASS` and `APOP` success replies to report the snapshot's actual count and total size.
4. Implement `STAT` (no args): `+OK <count> <size>\r\n` counting only undeleted messages.
5. Implement `LIST`:
   - No args: `+OK <count> messages (<size> octets)\r\n`, one `<n> <size>\r\n` line per undeleted message (1-indexed session number), and `.\r\n`.
   - One arg `<n>`: validate canonical `u32 >= 1`; check bounds (`-ERR no such message\r\n`) and deleted flag (`-ERR message <n> deleted\r\n`); reply `+OK <n> <size>\r\n`.
   - Anything else: `-ERR syntax error\r\n`.

### Check

Put two messages in Alice's maildrop. The checks for the next stages use them too:

```bash
mkdir -p spool/alice@example.com
printf 'Subject: hello\r\n\r\nHi Alice.\r\n' > spool/alice@example.com/1.eml
printf 'Subject: dots\r\n\r\n.one dot\r\n.\r\nplain\r\n' > spool/alice@example.com/2.eml
```

```console
$ printf 'USER alice@example.com\r\nPASS secret\r\nSTAT\r\nLIST\r\nLIST 1\r\nQUIT\r\n' | nc 127.0.0.1 1110
+OK mail.example.com POP3 server ready <4821.1.1798272000@mail.example.com>
+OK
+OK maildrop has 2 messages (66 octets)
+OK 2 66
+OK 2 messages (66 octets)
1 29
2 37
.
+OK 1 29
+OK mail.example.com POP3 server signing off
```

The process id and time in your greeting will differ.

Run the harness with `--stage spool`.

### Hints

<details>
<summary>Hint 1</summary>

`std::fs::metadata` follows symlinks, so `metadata.is_file()` returns `true` for a symlink pointing to a regular file outside the spool! Always use `entry.file_type()` or `symlink_metadata`.
</details>

<details>
<summary>Hint 2</summary>

To check whether a file is non-empty and ends in `\r\n`, track the total byte count and the last two bytes seen while streaming through the file (you will compute the MD5 in the same pass in stage 7).
</details>

### Pitfalls

- Checking `parse::<u64>()` alone accepts `"01"`, `"+1"`, and `"0"`. Verify the first byte is `'1'..='9'` and all remaining bytes are ASCII digits.
- Using `session_index` from a filtered `Vec` instead of the original 1-based snapshot index once messages are marked deleted.

### Go further

- Deliver two messages using `postbox` from tutorial 24 and confirm `maildrop`'s `STAT` and `LIST` counts reflect the stored files (including the `Return-Path:` and `Received:` trace fields).

## Stage 7: Persistent unique IDs with `UIDL` (`uidl`)

### Goal

Compute a stable, bounded unique-id for each snapshot message and implement both forms of `UIDL` (**R15**).

### Concepts

- **Why `UIDL` exists.** Message numbers are valid only for one session; once message `1` is deleted, message `2` becomes message `1` next time. Clients that leave mail on the server rely on `UIDL` to tell old messages from new ones (RFC 1939 [section 7](https://www.rfc-editor.org/rfc/rfc1939#section-7)).
- **Why `<spool-number>.<md5-hex>`.** Using only `<spool-number>` would collide if a user deleted all mail and `postbox` reused `1.eml`. Using only a content hash would collide for two identical copies (`1.eml` and `2.eml`). Combining both keeps every UID distinct, deterministic across sessions, and 34 to 53 characters long (well under RFC 1939's 70-character ceiling).
- **Streaming hash.** Feed fixed-size chunks (for example 8 KiB) into `Md5::update` so computing the snapshot never loads a large message into RAM. Include the appended `\r\n` in the hash if the file is non-empty and lacked a trailing CRLF.

### Steps

1. Extend your snapshot scan pass in `spool.rs` to feed each chunk into `Md5`, and update it with `b"\r\n"` at the end if the file is non-empty and did not end with `\r\n`.
2. Format the UID as `<spool-number>.<32-lower-hex-md5>`.
3. Implement `UIDL`:
   - No args: `+OK\r\n`, one `<n> <uid>\r\n` line per undeleted message, then `.\r\n`.
   - One arg `<n>`: validate canonical `u32 >= 1`, check missing/deleted, reply `+OK <n> <uid>\r\n`.
   - Anything else: `-ERR syntax error\r\n`.

### Check

```console
$ printf 'USER alice@example.com\r\nPASS secret\r\nUIDL\r\nUIDL 2\r\nQUIT\r\n' | nc 127.0.0.1 1110
+OK mail.example.com POP3 server ready <4821.1.1798272000@mail.example.com>
+OK
+OK maildrop has 2 messages (66 octets)
+OK
1 1.43f10b4e7d1e043682aa5befb4774e29
2 2.2329bd95547ba763c592e0d881db1046
.
+OK 2 2.2329bd95547ba763c592e0d881db1046
+OK mail.example.com POP3 server signing off
```

Then run the harness with `--stage uidl`.

### Hints

<details>
<summary>Hint 1</summary>

Reuse the exact same `STAT`/`LIST` argument-parsing helper for `UIDL` so `UIDL 0`, `UIDL 01`, and `UIDL 1 2` behave identically.
</details>

### Pitfalls

- Hashing the raw file bytes without the appended trailing `\r\n` when a file lacks one makes the UID inconsistent with the served bytes from `RETR`.
- Reading the whole file with `std::fs::read` breaks the bounded-memory requirement.

### Go further

- Add a unit test checking that replacing `1.eml` with different contents yields a different UIDL.

## Stage 8: Stream messages with dot-stuffing in `RETR` (`retr`)

### Goal

Implement `RETR <n>`, streaming the message line by line with dot-stuffing at offset 0 and immediately after CRLF only (**R16**, **R17**).

### Concepts

- **Where a line starts.** A dot is doubled only at the very start of the message or right after a CRLF. The file reaches you in chunks, so a chunk can end between the `\r` and the `\n`, or just before a leading dot. Whatever you need to know about earlier bytes has to survive from one chunk to the next.
- **Empty and unterminated files.** An empty file (0 bytes) sends no data lines, only `.\r\n`. A non-empty file whose last two bytes are not `\r\n` emits `\r\n` before `.\r\n` so the terminator stays on its own line.
- **No full-message buffering.** Write directly to the socket's buffered writer while reading fixed chunks from the file.

### Steps

1. Write a streaming dot-stuffing helper that copies from any `impl Read` to any `impl Write`. It must give the same output whatever the chunk size, even one byte at a time, and follow [Multi-line responses](SPEC.md#multi-line-responses) for bare `\r` or `\n`, empty files, and a missing final CRLF. Write its tests first.
2. Implement `RETR <n>`:
   - Require exactly one canonical `u32 >= 1` argument.
   - Check missing/deleted.
   - Open the file, write `+OK <size> octets\r\n`, stream via the dot-stuffer, write `.\r\n`, and flush.
   - Note: if opening the file fails before writing `+OK`, reply `-ERR internal error\r\n` and keep the session open. If an I/O error happens *after* `+OK` has already been sent, terminate the connection so the client never sees a truncated message disguised as complete.

### Check

```console
$ printf 'USER alice@example.com\r\nPASS secret\r\nRETR 2\r\nQUIT\r\n' | nc 127.0.0.1 1110
+OK mail.example.com POP3 server ready <4821.1.1798272000@mail.example.com>
+OK
+OK maildrop has 2 messages (66 octets)
+OK 37 octets
Subject: dots

..one dot
..
plain
.
+OK mail.example.com POP3 server signing off
```

Then run the harness with `--stage retr`.

### Hints

<details>
<summary>Hint 1</summary>

Test your dot-stuffer on these inputs: `""`, `"."`, `"..\r\n"`, `"a\n.b\r\n.c\r\n"`, `"a\r.b\r\n"`, `"a\r\r\n.b"`, and `"no-crlf"`. Run each one through a reader that returns a single byte per call and check that the output does not change.
</details>

<details>
<summary>Hint 2</summary>

Batch runs of plain bytes into a single `write_all` call rather than calling `write_all` one byte at a time, or wrap the stream in a [`BufWriter`](https://doc.rust-lang.org/std/io/struct.BufWriter.html).
</details>

### Pitfalls

- Sending `.\r\n` directly after a file that ended with `last` produces `last.\r\n`, which clients never recognize as end-of-message.
- Sending `-ERR` after you have already written `+OK <size> octets\r\n` corrupts the multi-line stream.
- Calling `read_line` as UTF-8 fails on messages containing 8-bit bytes or non-UTF-8 charsets; always process raw bytes (`u8`).

### Go further

- Compare `RETR` output on a message stored by `postbox` against `postbox show`: unstuffing `RETR` should yield the exact bytes `postbox show` prints.

## Stage 9: Headers and leading body lines with `TOP` (`top`)

### Goal

Implement `TOP <n> <k>`, streaming the header section, the blank separator line, and up to `k` body lines (`k >= 0`) (**R18**).

### Concepts

- **Header/body boundary.** In RFC 5322, the header ends at the first empty CRLF line (`\r\n`). Everything before and including that line is sent regardless of `k`.
- **Counting body lines.** After the empty line, emit at most `k` lines (each ending at `\r\n`, or at EOF with an appended `\r\n`). If `k == 0`, stop immediately after the empty separator line.
- **Line-boundary safety.** Remember not to treat bare `\n` or `\r` as line ends, and apply the exact same dot-stuffing rule to every emitted line.

### Steps

1. Find a way to tell where each line of the file ends, using the same rule as `RETR` and without assuming UTF-8 or a short line.
2. Implement `TOP <n> <k>`:
   - Require exactly two arguments: `<n>` (canonical `u32 >= 1`) and `<k>` (canonical `u32 >= 0`, allowing `"0"` and rejecting `"-1"`, `"+1"`, `"01"`).
   - Check missing/deleted.
   - Open the file, write `+OK\r\n`, send what [`TOP`](SPEC.md#top) describes, then write `.\r\n` and flush.

### Check

```console
$ printf 'USER alice@example.com\r\nPASS secret\r\nTOP 2 1\r\nQUIT\r\n' | nc 127.0.0.1 1110
+OK mail.example.com POP3 server ready <4821.1.1798272000@mail.example.com>
+OK
+OK maildrop has 2 messages (66 octets)
+OK
Subject: dots

..one dot
.
+OK mail.example.com POP3 server signing off
```

Then run the harness with `--stage top`.

### Hints

<details>
<summary>Hint 1</summary>

A body line can be 50 MiB long, so collecting each line into a `Vec<u8>` breaks the memory bound. Your `RETR` helper already sees every line ending go past. Could it be told when to stop?
</details>

### Pitfalls

- Returning an extra blank line after a header-only message (no empty separator line in the file).
- Forgetting to dot-stuff body lines emitted by `TOP`.
- Rejecting `TOP 1 0` because your number parser reused the `>= 1` rule from message numbers.

### Go further

- Add a unit test for a message that starts immediately with `\r\n` (empty header) and confirm `TOP 1 0` emits only `\r\n` and `TOP 1 1` emits `\r\n` plus the first body line.

## Stage 10: `DELE`, `NOOP`, `RSET`, and `UPDATE` on `QUIT` (`delete`)

### Goal

Mark deletions in memory with `DELE`, restore them with `RSET`, support `NOOP`, discard marks on disconnect, and delete only marked snapshot files in `UPDATE` when `QUIT` arrives in `TRANSACTION` (**R19** to **R21**).

### Concepts

- **Two-phase commit to disk.** RFC 1939 guarantees that `DELE` never removes a file until the client explicitly says `QUIT`. If the network drops halfway through a session, every message reappears safely next time.
- **Snapshot isolation.** Because `UPDATE` iterates only over the snapshot's marked `PathBuf` entries, a new `3.eml` delivered by `postbox` during the session is never seen and never deleted.
- **Partial failure reporting.** If removing one or more marked files fails in `UPDATE` (for example, permissions changed after login), still attempt to remove the rest, log the error, reply `-ERR some deleted messages not removed\r\n`, release the lock, and close.

### Steps

1. Implement `DELE <n>`: validate canonical `u32 >= 1`, check missing (`-ERR no such message\r\n`), check already deleted (`-ERR message <n> already deleted\r\n`), set `deleted = true`, reply `+OK message <n> deleted\r\n`.
2. Implement `NOOP` (no args): reply `+OK\r\n`.
3. Implement `RSET` (no args): clear `deleted = false` on every snapshot message and reply `+OK maildrop has <count> messages (<size> octets)\r\n`.
4. Confirm `STAT`, `LIST`, `UIDL`, `RETR`, and `TOP` all respect `deleted` (omitted from listings; `-ERR message <n> deleted\r\n` when addressed individually).
5. In `QUIT` during `TRANSACTION`:
   - Enter `UPDATE` and iterate over marked entries in the snapshot.
   - Call [`std::fs::remove_file`](https://doc.rust-lang.org/std/fs/fn.remove_file.html) on each marked path, tracking whether any failed.
   - Drop the session state, which releases the `MaildropLock`.
   - Then reply `+OK <hostname> POP3 server signing off\r\n` if all removals succeeded, otherwise `-ERR some deleted messages not removed\r\n`, and close the socket.
6. Confirm that EOF or any I/O error skips `UPDATE` entirely.

### Check

Both `DELE` marks are undone by `RSET` before `QUIT`, so your sample messages survive.

```console
$ printf 'USER alice@example.com\r\nPASS secret\r\nDELE 1\r\nDELE 1\r\nSTAT\r\nRSET\r\nQUIT\r\n' | nc 127.0.0.1 1110
+OK mail.example.com POP3 server ready <4821.1.1798272000@mail.example.com>
+OK
+OK maildrop has 2 messages (66 octets)
+OK message 1 deleted
-ERR message 1 already deleted
+OK 1 37
+OK maildrop has 2 messages (66 octets)
+OK mail.example.com POP3 server signing off
```

Then run the harness with `--stage delete`.

### Hints

<details>
<summary>Hint 1</summary>

The snapshot already holds the full path of every message. `UPDATE` needs nothing else, and never has to read the folder again.
</details>

### Pitfalls

- Removing the mailbox directory itself when the last message is deleted. Leave the directory in place (or empty).
- Leaving a `DELE` mark checked only in `DELE` and forgetting to hide it in `TOP` or `UIDL`.
- Returning `-ERR` on the first failed `remove_file` without attempting to remove the remaining marked files.

### Go further

- Write an integration test over loopback that makes a message file unremovable (on Unix, `chmod 0o500` on the mailbox directory) between `DELE` and `QUIT`, and verifies `QUIT` replies `-ERR some deleted messages not removed` and releases the lock.

## Stage 11: Enforce the state machine (`state`)

### Goal

Verify that every command sent in the wrong state returns `-ERR command not valid in this state\r\n` without altering the session (**R22**).

### Concepts

- **Explicit state enum.** Representing `State` as `Authorization { pending_user: Option<String> }` vs `Transaction { lock: MaildropLock, maildrop: Maildrop }` makes illegal transitions impossible in code and centralizes the state check before argument parsing.
- **`NOOP` and `RSET` in `AUTHORIZATION`.** Unlike SMTP, RFC 1939 places `NOOP` and `RSET` exclusively in `TRANSACTION` ([section 5](https://www.rfc-editor.org/rfc/rfc1939#section-5)), so they return `-ERR` before login.

### Steps

1. Check the command's allowed state against the [States](SPEC.md#states) table **before** checking argument syntax or message numbers:
   - In `AUTHORIZATION`, `STAT`, `LIST`, `UIDL`, `RETR`, `TOP`, `DELE`, `NOOP`, and `RSET` all reply `-ERR command not valid in this state\r\n`.
   - In `TRANSACTION`, `USER`, `PASS`, and `APOP` all reply `-ERR command not valid in this state\r\n`.
   - Unknown verbs, invalid lines, and oversized lines still return their respective errors in either state.
2. Ensure none of those `-ERR` replies clear `pending_user` or change `deleted` marks.

### Check

```console
$ printf 'STAT\r\nUSER alice@example.com\r\nPASS secret\r\nUSER bob\r\nQUIT\r\n' | nc 127.0.0.1 1110
+OK mail.example.com POP3 server ready <4821.1.1798272000@mail.example.com>
-ERR command not valid in this state
+OK
+OK maildrop has 2 messages (66 octets)
-ERR command not valid in this state
+OK mail.example.com POP3 server signing off
```

Then run the harness with `--stage state`.

### Hints

<details>
<summary>Hint 1</summary>

Match `(state, command)` cleanly so the compiler forces you to account for every combination of state and command.
</details>

### Pitfalls

- Checking `RETR`'s argument before checking the state would return `-ERR syntax error` for `RETR` in `AUTHORIZATION` instead of `-ERR command not valid in this state`.

### Go further

- Verify that `USER` followed by `STAT` (rejected) followed by `PASS` still succeeds because the rejected `STAT` did not clear `pending_user`.

## Stage 12: Connection limits and idle timeout (`limits`)

### Goal

Enforce `--max-clients` and `--timeout` so stalled or excessive clients cannot exhaust the server (**R23**, **R24**).

### Concepts

- **Bounded concurrency.** Unbounded thread spawning lets a flood of connections crash the server with out-of-memory errors. Track active sessions with an `Arc<AtomicUsize>` and a drop guard so the slot is always returned when a thread exits.
- **Deadline vs per-read timeout.** [`TcpStream::set_read_timeout`](https://doc.rust-lang.org/std/net/TcpStream.html#method.set_read_timeout) resets on *every* read call, so a slow-drip attacker sending 1 byte every 500 ms would stay connected forever with a 1-second read timeout. Track an [`Instant`](https://doc.rust-lang.org/std/time/Instant.html) deadline for completing the entire command line, and update the socket's read timeout to the remaining time (capped to a short poll interval for stage 13).
- **Silent timeout.** RFC 1939 [section 3](https://www.rfc-editor.org/rfc/rfc1939#section-3) specifies that when the autologout timer fires, the server closes silently without sending a reply and without entering `UPDATE`.

### Steps

1. Add an `ActiveClients` counter with a `ClientPermit` RAII guard. On `accept`, if incrementing would exceed `max_clients`, write `-ERR too many connections\r\n`, flush, drop the socket, and do **not** spawn a thread.
2. Before reading each command line, compute `deadline = Instant::now() + timeout`. Set the stream's write timeout to `timeout`.
3. In your line reader, return `TimedOut` as soon as `Instant::now() >= deadline`, even if partial bytes have already arrived.
4. On `TimedOut`, log the timeout at `info` level, do **not** write any reply, skip `UPDATE`, and return so the `MaildropLock` and `ClientPermit` both drop.

### Check

Restart your server with `--max-clients 1 --timeout 3`. Connect with `nc 127.0.0.1 1110` in one terminal, and within three seconds do the same in a second one. The second gets one line and is closed:

```text
-ERR too many connections
```

The first is closed without a word after three idle seconds. Then run the harness with `--stage limits`.

### Hints

<details>
<summary>Hint 1</summary>

Use `compare_exchange` in a small loop (or a `Mutex<usize>`) when acquiring a client slot so two simultaneous accepts cannot both slip past `max_clients`.
</details>

<details>
<summary>Hint 2</summary>

On macOS and Linux, both `ErrorKind::WouldBlock` and `ErrorKind::TimedOut` indicate a socket timeout elapsed. Handle both identically.
</details>

### Pitfalls

- Incrementing the active client counter *inside* the spawned thread creates a window where `max_clients` is exceeded under a burst of connections. Always reserve the slot in the accept loop before calling `thread::spawn`.
- Sending `-ERR timed out\r\n` violates RFC 1939 section 3 and fails the stage check.

### Go further

- Confirm with `nc` that sending `NO`, waiting past `--timeout`, and watching the connection drop leaves your marked message intact in the spool.

## Stage 13: Graceful shutdown on Ctrl-C (`shutdown`)

### Goal

On Ctrl-C (SIGINT), stop accepting new connections, close active sessions without entering `UPDATE`, finish any `UPDATE` already started, release locks, and exit with status 0 (**R25**).

### Concepts

- **Flag-based shutdown.** Signal handlers must do minimal work. Use `ctrlc::set_handler` to flip an `Arc<AtomicBool>` and return immediately.
- **Polling for shutdown.** Setting the listener to non-blocking mode (with a short sleep like 20 ms when `WouldBlock`) lets the accept loop observe the flag promptly without `unsafe` signal tricks. Inside each session, capping each `read()` timeout at ~200 ms lets idle connections notice shutdown within a fraction of a second while still respecting the full command `deadline`.
- **In-flight `UPDATE`.** Check the shutdown flag only *between* commands and while waiting to read a command. Once `QUIT` has been read and `UPDATE` has started, let it finish removing marked files and send its reply before exiting.

### Steps

1. Register a `ctrlc` handler in `main.rs` (or `server.rs`) that stores `true` into `shutdown: Arc<AtomicBool>` with `Ordering::Release`.
2. Switch the `TcpListener` to non-blocking mode before entering the accept loop. Sleep briefly (e.g. 20 ms) on `ErrorKind::WouldBlock`, and break out when `shutdown.load(Ordering::Acquire)` becomes `true`. On each accepted stream, call `set_nonblocking(false)` before you set its timeouts.
3. Inside the line reader, loop with a short read timeout (e.g. min of remaining deadline and 200 ms). When a short timeout fires, check `shutdown`: if set, return a `Shutdown` outcome; otherwise check whether `Instant::now() >= deadline` (`TimedOut`) and keep reading.
4. Keep track of spawned worker [`JoinHandle`](https://doc.rust-lang.org/std/thread/struct.JoinHandle.html)s (prune finished ones periodically so the vector doesn't grow forever!). After breaking out of the accept loop, drop the listener and join the active workers so every lock is released cleanly before returning exit status 0.

### Check

With an idle `nc` session open, press Ctrl-C in the server's terminal. `nc` sees the connection close, and:

```console
$ echo $?
0
```

Then run the harness with `--stage shutdown`.

### Hints

<details>
<summary>Hint 1</summary>

Reap finished worker threads by storing `(Arc<AtomicBool>, JoinHandle<()>)` or pruning with `handles.retain(|h| !h.is_finished())` on each loop iteration, so a long-running server does not leak thread handles in memory.
</details>

### Pitfalls

- On macOS and Windows a socket accepted from a non-blocking listener is non-blocking too. Its read timeout is then ignored, so your reader spins at full CPU, and a large `RETR` can fail partway with `WouldBlock`. Linux hides the mistake.
- Blocking indefinitely in `listener.incoming()` prevents Ctrl-C from taking effect until one more client connects.
- Calling `std::process::exit(0)` inside the `ctrlc` handler skips `Drop` on active `MaildropLock`s and cuts off an in-flight `UPDATE` halfway through.

### Go further

- Verify that pressing Ctrl-C during an interactive `nc` session closes the connection immediately and leaves `maildrop` exiting with `$? == 0`.

## Stage 14: TOML configuration and precedence (`config`)

### Goal

Load an optional TOML configuration file with `--config` / `MAILDROP_CONFIG`, validate every field, and enforce `flags > env > config > defaults` (**R26**).

### Concepts

- **Distinguishing "absent" from "default".** If you put `default_value_t = 1110` on a `clap` field, you can no longer tell whether the user explicitly passed `--port 1110` or left it off, which makes a config file's `port = 2110` impossible to apply correctly. Use `Option<T>` on the CLI struct and resolve defaults in one merge function.
- **Rejecting unknown keys.** Add `#[serde(deny_unknown_fields)]` to your TOML struct so typos like `max_client = 10` fail immediately with exit status 2 instead of being silently ignored.

### Steps

1. Make the `serve` CLI fields `Option<T>` (keeping `env = "..."` so `clap` populates them from environment variables only when the flag is absent — `clap` naturally gives flags precedence over env).
2. Define a `FileConfig` struct deriving `serde::Deserialize` with `#[serde(deny_unknown_fields)]` and every key from [Configuration](SPEC.md#configuration) as `Option<T>`.
3. If `--config` is given, read and parse the file with [`toml::from_str`](https://docs.rs/toml/latest/toml/fn.from_str.html). Any read error, parse error, unknown key, or wrong type returns a usage/config error (exit status 2).
4. Merge each setting as `cli.field.or(file.field).unwrap_or(default)`.
5. Validate the merged values (port range `0..=65535`, `max_clients` `1..=1024`, `timeout` `1..=3600`, `hostname`, `domain` if set), exiting with status 2 if invalid.

### Check

Run the entire harness with no `--stage` filter:

```bash
cargo run -p draugr-harness -- 25 --bin /path/to/maildrop/target/debug/maildrop
```

Then run a full end-to-end check with `postbox` (tutorial 24) and `curl`:

```console
$ postbox serve --hostname mail.example.com --domain example.com --spool spool --port 2525 &
$ printf 'From: bob@example.org\nSubject: hello\n\nHi Alice.\n' > msg.eml
$ curl -s --crlf smtp://127.0.0.1:2525/laptop --mail-from bob@example.org --mail-rcpt alice@example.com -T msg.eml
$ printf 'alice@example.com:secret\n' > users.txt
$ maildrop serve --hostname mail.example.com --domain example.com --spool spool --users users.txt --port 1110 &
$ curl -s pop3://127.0.0.1:1110/ --user alice:secret
1 <size including trace headers>
$ curl -s pop3://127.0.0.1:1110/1 --user alice:secret
```

### Hints

<details>
<summary>Hint 1</summary>

With `clap`'s `env` feature on an `Option<T>` field, `clap` checks the flag first, then the environment variable, and leaves it `None` if neither is set. That gives you `flags > env` automatically, and `.or(file.field).unwrap_or(default)` completes `> config > defaults`.
</details>

### Pitfalls

- Returning exit status 1 instead of 2 when a TOML config file has an unknown key or out-of-range value.
- Loading a default `maildrop.toml` silently when `--config` was not passed.

### Go further

- Run `popr` from tutorial 22 against `maildrop` (`popr fetch inbox --delete --port 1110 -u alice@example.com --password-file pw.txt`) and repeat with `--apop`.
- Try `maildrop` with Python's `poplib.POP3` (`stat`, `list`, `uidl`, `retr`, `top`, `dele`, `rset`, `quit`).
- Add a clean `cargo test` suite covering unit tests for every parser/helper and loopback integration tests for `APOP`, cross-process locking, and `UPDATE` failure.
