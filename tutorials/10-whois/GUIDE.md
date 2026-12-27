# 10. WHOIS client and server: guide

Eleven stages. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R8** refer to it.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new nicname
```

```bash
cd nicname
```

Add these dependencies to `Cargo.toml`:

```toml
[dependencies]
anyhow = "1.0.105"
clap = { version = "4.6.10", features = ["derive", "env"] }
ctrlc = { version = "3.5.4", features = ["termination"] }
env_logger = "0.11.13"
log = "0.4.35"
serde = { version = "1.0.230", features = ["derive"] }
thiserror = "2.0.24"
toml = "1.2.3"
```

| Crate | Why |
|---|---|
| [`clap`](https://docs.rs/clap) | Command line parsing; its `env` feature reads environment variables too |
| [`thiserror`](https://docs.rs/thiserror), [`anyhow`](https://docs.rs/anyhow) | Error types in the library, context in the binary |
| [`log`](https://docs.rs/log), [`env_logger`](https://docs.rs/env_logger) | Diagnostics on stderr |
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | The records file (stage 6) and the configuration file (stage 10) |
| [`ctrlc`](https://docs.rs/ctrlc) | Running your code on Ctrl-C (stage 11) |

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs       parse arguments, set up logging, call the library, choose the exit code
  lib.rs        declares the modules
  query.rs      what a valid query is
  referral.rs   finding and comparing referral targets; no I/O
  client.rs     resolving, connecting, reading, following
  records.rs    the records file and lookup
  server.rs     listening and answering
  config.rs     the configuration file and precedence
```

The `log` calls appear under your **crate** name. Keep the package name `nicname`, so that the logs read as in the spec.

To run the harness, stay in the Draugr repository and point it at your binary:

```bash
cargo run -p draugr-harness -- 10 --bin /path/to/nicname/target/debug/nicname --stage query
```

`--stage` runs every stage up to and including the one named, so earlier work stays checked. Run `cargo build` in your project first.

Run these in your project as you go, not only at the end:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

## Stage 1: Ask a server (`query`)

### Goal

`nicname query <QUERY> --server <HOST> --port <PORT>` sends one line, reads until the server closes, and prints the reply safely (**R1**, **R3**, **R4**).

### Concepts

- **The whole protocol** is one line out and text back until EOF. Read [Framing](SPEC.md#framing). Why can a newline not mark the end of the reply?
- **Line endings are part of the protocol.** WHOIS ends a request with CR LF. A server that waits for them will wait for ever if you send neither.
- **Text of unknown encoding.** The protocol cannot say what character set a reply uses. [`String::from_utf8_lossy`](https://doc.rust-lang.org/std/string/struct.String.html#method.from_utf8_lossy) turns any bytes into valid text, and [`char::is_control`](https://doc.rust-lang.org/std/primitive.char.html#method.is_control) tells you which characters could drive your terminal.

### Steps

1. Define the command line with `clap`'s derive API, with `--version`, `--help` and a `query` subcommand. Give it `--server` and `--port` with the defaults from the spec.
2. Turn on `env_logger` in `main`, at `info` when `RUST_LOG` is unset.
3. In the library, write a function that connects, sends the query and returns the raw reply bytes.
4. Write a separate function from raw bytes to printable text, and unit test it.
5. Print to stdout with [`write_all`](https://doc.rust-lang.org/std/io/trait.Write.html#method.write_all), errors to stderr, and return an [`ExitCode`](https://doc.rust-lang.org/std/process/struct.ExitCode.html) from `main`.

### Check

Play the server with `nc` in one terminal:

```bash
printf 'domain: EXAMPLE.TEST\r\n' | nc -l 127.0.0.1 4343
```

and ask in another:

```console
$ nicname query example.test --server 127.0.0.1 --port 4343
domain: EXAMPLE.TEST
```

The first terminal shows `example.test`, your query. If `nicname` does not return, your `nc` is holding the connection open; press Ctrl-C there. Then run the harness with `--stage query`.

### Hints

<details>
<summary>Hint 1</summary>

`Read` has a method that reads until EOF into a growable buffer, however many pieces the reply arrives in.
</details>

<details>
<summary>Hint 2</summary>

[`TcpStream::connect`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.connect) accepts a `(host, port)` pair. You will replace this in stage 3.
</details>

<details>
<summary>Hint 3</summary>

Order matters when cleaning: decide what happens to CR, LF and tab before the general rule for control characters.
</details>

### Pitfalls

- Sending the query and the CR LF with several small writes. It works, but build one buffer and write it once.
- Half-closing after the query. Some servers take that as you hanging up.
- `println!` panics when stdout is closed, for example in `nicname query x | head -0`.

### Go further

Ask a real server: `nicname query example.com --server whois.iana.org --port 43`. Please do not do this in a loop; public servers limit how often you may ask.

## Stage 2: Fail cleanly (`client-limits`)

### Goal

The client refuses bad input, never hangs, never uses unbounded memory, and says what went wrong (**R2**, **R5**, **R6**, **R7**, **R9**).

### Concepts

- **Request injection.** Your query goes into a line-based protocol. What would a query containing CR LF look like to the server? Validate before you connect.
- **A deadline** is a point in time ([`Instant`](https://doc.rust-lang.org/std/time/struct.Instant.html)) that the whole operation must finish by. A [read timeout](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.set_read_timeout) only limits one `read`, so a server that sends one byte at a time beats it. Give each call just the time that is left.
- **Connecting can hang too.** A host behind a firewall may never answer. Use [`connect_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.connect_timeout), which needs a [`SocketAddr`](https://doc.rust-lang.org/std/net/enum.SocketAddr.html); [`ToSocketAddrs`](https://doc.rust-lang.org/std/net/trait.ToSocketAddrs.html) makes one. Take the first for now.
- **Bounded reads.** You must be able to tell "exactly the limit" from "more than the limit".

### Steps

1. Add `--timeout`. Let `clap` reject values out of range, and port 0 too (see `value_parser` ranges).
2. Check the query. A newtype that can only be built by the checking function means the rest of your code cannot forget:

   ```rust,ignore
   pub struct Query(String);

   impl Query {
       pub fn parse(text: &str) -> Result<Self, QueryError> {
           todo!()
       }
   }
   ```

3. Write your own read loop that enforces the deadline and the size limit.
4. Define an error enum with `thiserror`. Make every network message carry the server as `HOST:PORT`, and map the two failure classes to exit statuses 1 and 2.

### Check

```console
$ nicname query x --server 127.0.0.1 --port 9
error: cannot connect to 127.0.0.1:9: Connection refused (os error 61)
$ nicname query ' x' --server 127.0.0.1
error: invalid query: it starts or ends with a space
```

The wording and error numbers are yours and your system's. Then point the client at an `nc -l 127.0.0.1 4343` that sends nothing: after ten seconds you should see "timed out". Run the harness with `--stage client-limits`.

### Hints

<details>
<summary>Hint 1</summary>

[`saturating_duration_since`](https://doc.rust-lang.org/std/time/struct.Instant.html#method.saturating_duration_since) gives the time left. A timeout of zero is an error, so treat "nothing left" as timed out before you set it.
</details>

<details>
<summary>Hint 2</summary>

A timed-out read has [`ErrorKind`](https://doc.rust-lang.org/std/io/enum.ErrorKind.html) `WouldBlock` on Unix and `TimedOut` on Windows. A timed-out connect has `TimedOut`. `Interrupted` means try again.
</details>

<details>
<summary>Hint 3</summary>

If you read one byte more than you accept, what does having that byte tell you?
</details>

### Pitfalls

- Refusing exactly 262144 bytes, or accepting 262145.
- Printing part of a reply and then reporting that it was too large.
- Losing the server's name when you convert an `io::Error` with `?`.
- A length check on characters when the rule counts bytes.

### Go further

Make your read loop accept any `R: Read` and unit test it with a reader of your own that returns one byte per call.

## Stage 3: Resolve server names (`resolve`)

### Goal

A server name works however many addresses it has, and a name that does not exist is reported as such (**R8**, **R9**).

### Concepts

- **Resolution** turns a name into IP addresses. Your program asks the operating system, which consults its hosts file and then DNS. You will implement DNS itself in tutorial 31.
- **[`ToSocketAddrs`](https://doc.rust-lang.org/std/net/trait.ToSocketAddrs.html)** performs this. It returns an **iterator**: one name, several addresses.
- **IPv4 and IPv6.** `localhost` is often both `::1` and `127.0.0.1`, in either order. A server may listen on only one. Trying just the first address is the classic bug.
- **Names that never exist.** The top-level domain [`.invalid`](https://www.rfc-editor.org/rfc/rfc6761#section-6.4) is reserved for this, and so is safe to test with.

Here is the idea on its own:

```rust
use std::net::ToSocketAddrs;

fn main() -> std::io::Result<()> {
    for address in ("localhost", 80).to_socket_addrs()? {
        println!("{address}");
    }
    Ok(())
}
```

### Steps

1. Separate resolving from connecting. Make "cannot resolve" its own error variant, with the name in it.
2. Treat an empty list of addresses as the same failure.
3. Try each address in turn. Keep the last error to report if all fail.
4. Log the addresses at `debug`, then try `RUST_LOG=debug`.

### Check

```console
$ nicname query x --server no-such-host.invalid
error: cannot resolve no-such-host.invalid: failed to lookup address information: nodename nor servname provided, or not known
$ RUST_LOG=debug nicname query x --server localhost --port 9
[2026-12-25T09:00:00Z DEBUG nicname::client] localhost resolves to 127.0.0.1:9, [::1]:9
error: cannot connect to localhost:9: Connection refused (os error 61)
```

The order of the addresses and the wording of the lookup error depend on your system. Run the harness with `--stage resolve`.

### Hints

<details>
<summary>Hint 1</summary>

Passing `(host, port)` rather than a formatted `"host:port"` string means an IPv6 address needs no brackets at this point. Your **messages** still need them.
</details>

<details>
<summary>Hint 2</summary>

A loop that returns on the first success and remembers the latest error is enough. What should it report if the list was empty?
</details>

### Pitfalls

- Using `.next()` and ignoring the other addresses.
- `to_socket_addrs` has no timeout of its own. The system resolver limits it, usually to some seconds.

### Go further

Give resolution its own deadline: do the lookup on a thread and wait for it on a [channel](https://doc.rust-lang.org/std/sync/mpsc/fn.channel.html) with `recv_timeout`. What happens to the thread when you give up?

## Stage 4: Follow a referral (`referral`)

### Goal

When a reply names another server, ask it the same question (**R10**).

### Concepts

No server holds everything. IANA knows who runs `.com`; the `.com` registry knows which registrar handles a domain; the registrar knows the rest. Each points to the next. Read [Referrals](SPEC.md#referrals), and see one for yourself:

```bash
printf 'google.com\r\n' | nc whois.iana.org 43 | grep refer
```

The formats were never standardized, so your parser accepts three keys and two ways of writing the target.

### Steps

1. In `referral.rs`, give a target a type, and write the two functions. No sockets here.

   ```rust,ignore
   pub struct Target {
       pub host: String,
       pub port: u16,
   }

   impl Target {
       /// `host`, `host:port` or `whois://host[:port]/`.
       pub fn parse(text: &str) -> Option<Self> {
           todo!()
       }
   }

   /// The first valid referral in a reply.
   pub fn find(reply: &str) -> Option<Target> {
       todo!()
   }
   ```

2. Unit test them with the forms in the spec, including that a missing port means 43.
3. After printing a reply, look for a referral. If there is one, print the `% referred to` line and query it. Your `--server` and `--port` are just the first target.
4. Each server gets a fresh deadline.

### Check

Two `nc` servers, in two terminals:

```bash
printf 'refer: 127.0.0.1:4344\r\n' | nc -l 127.0.0.1 4343
```

```bash
printf 'final answer\r\n' | nc -l 127.0.0.1 4344
```

```console
$ nicname query host.lab --server 127.0.0.1 --port 4343
refer: 127.0.0.1:4344
% referred to 127.0.0.1:4344
final answer
```

Run the harness with `--stage referral`.

### Hints

<details>
<summary>Hint 1</summary>

[`str::lines`](https://doc.rust-lang.org/std/primitive.str.html#method.lines), [`split_once`](https://doc.rust-lang.org/std/primitive.str.html#method.split_once), [`trim`](https://doc.rust-lang.org/std/primitive.str.html#method.trim) and [`eq_ignore_ascii_case`](https://doc.rust-lang.org/std/primitive.str.html#method.eq_ignore_ascii_case) cover the whole job. [`find_map`](https://doc.rust-lang.org/std/iter/trait.Iterator.html#method.find_map) gives you "the first line that parses".
</details>

<details>
<summary>Hint 2</summary>

Split at the **first** colon of the line to get the key. The value may contain more colons.
</details>

<details>
<summary>Hint 3</summary>

A bracketed IPv6 target and a `name:port` target need different handling; deal with the `[` case first. [`strip_prefix`](https://doc.rust-lang.org/std/primitive.str.html#method.strip_prefix) helps.
</details>

### Pitfalls

- Matching `refer` anywhere in a line. The reply is free text, and `reference:` is not a referral.
- Forgetting that the key can be indented.

### Go further

Which other keys do the servers you use write? Add them behind a flag and compare with your system's `whois`.

## Stage 5: Distrust referrals (`referral-limits`)

### Goal

A wrong, hostile or circular referral cannot trap your client (**R11** to **R14**).

### Concepts

- **Cycles.** A may refer to B and B to A, by mistake or on purpose. In the real `.com` data, the registry's record for `example.com` names IANA, which you already asked.
- **A limit on depth** catches what a list of visited servers does not: an endless chain of **different** names.
- **Who chooses where you connect?** Whoever wrote the reply. That is why [the grammar](SPEC.md#referrals) is strict about characters and schemes. A program that follows addresses given by strangers can be steered at services inside your own network; this is called server-side request forgery.
- **Partial success.** The first answer is still useful when the second server is down.

### Steps

1. Add `--max-referrals`.
2. Remember each server asked, and compare as the spec defines "the same".
3. Make `Target::parse` refuse anything outside the grammar, and test each refusal.
4. Print each reply as soon as you have it, so a later failure cannot take it away.

### Check

```bash
printf 'refer: 127.0.0.1:4343\r\n' | nc -l 127.0.0.1 4343
```

```console
$ nicname query loop --server 127.0.0.1 --port 4343
refer: 127.0.0.1:4343
```

Run the harness with `--stage referral-limits`.

### Hints

<details>
<summary>Hint 1</summary>

Normalize a target (lower case, no trailing dot) into something you can keep in a [`HashSet`](https://doc.rust-lang.org/std/collections/struct.HashSet.html), or just a `Vec`: it never grows past eleven.
</details>

<details>
<summary>Hint 2</summary>

A loop with a mutable "next target" is easier to bound and to read than recursion.
</details>

### Pitfalls

- Counting the first server as a referral: `--max-referrals 1` must reach two servers.
- Warning about the limit when the reply had no further referral anyway.

### Go further

Refuse a referral that resolves to a loopback or private address when the first server's address was public. Which methods of [`Ipv4Addr`](https://doc.rust-lang.org/std/net/struct.Ipv4Addr.html) and [`Ipv6Addr`](https://doc.rust-lang.org/std/net/struct.Ipv6Addr.html) help, and why must you check the resolved address rather than the name?

## Stage 6: Load the records (`records`)

### Goal

`nicname check --records <FILE>` accepts good files and says what is wrong with bad ones (**R15** to **R17**).

### Concepts

- **Parse, do not validate.** `serde` gives you a loose structure with two optional fields. Turn it into a type that cannot be wrong, so the server never has to ask again whether a record has a text **or** a referral. An `enum` says that exactly.
- **Data files are input.** A control character in `text` would be sent to every client's terminal.

### Steps

1. Define the serde structure for the file, with [`deny_unknown_fields`](https://serde.rs/container-attrs.html#deny_unknown_fields). The `[[record]]` syntax is a [TOML array of tables](https://toml.io/en/v1.0.0#array-of-tables).
2. Convert it into your own type:

   ```rust,ignore
   pub enum Answer {
       Text(String),
       Refer { written: String, target: Target },
   }
   ```

3. Read the file with a size limit. Do not trust its metadata alone.
4. Reject duplicates and count. Add the `check` subcommand.

### Check

Save the sample from [Records file](SPEC.md#records-file) as `records.toml`:

```console
$ nicname check --records records.toml
records: 2
$ nicname check --records nowhere.toml
error: cannot read nowhere.toml: No such file or directory (os error 2)
```

Run the harness with `--stage records`.

### Hints

<details>
<summary>Hint 1</summary>

[`Read::take`](https://doc.rust-lang.org/std/io/trait.Read.html#method.take) bounds how much you read from a file.
</details>

<details>
<summary>Hint 2</summary>

A map keyed by the lower-cased name finds duplicates now and answers queries later. [`to_ascii_lowercase`](https://doc.rust-lang.org/std/primitive.str.html#method.to_ascii_lowercase) matches the spec's rule.
</details>

<details>
<summary>Hint 3</summary>

Matching on the pair of optional fields covers all four cases, and the compiler checks that you did.
</details>

### Pitfalls

- Rejecting the line feeds and tabs in `text` along with other control characters.
- Reporting record 0 for the first record.

### Go further

Report every bad record, not only the first.

## Stage 7: Answer queries (`serve`)

### Goal

`nicname serve` answers from the records: an exact match or no match (**R18** to **R20**). One client at a time is fine for now.

### Concepts

- **Lines from a socket.** A request may arrive in pieces, or with more behind it. Read until you have seen LF. [`BufRead::read_until`](https://doc.rust-lang.org/std/io/trait.BufRead.html#method.read_until) does this, but think about what limits it before stage 9.
- **Half-close.** After the reply, [shut down](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.shutdown) the sending side so the client sees EOF.
- **Lookup is a pure function** from query to reply bytes. Keep sockets out of it and you can test it completely.

### Steps

1. Add the `serve` subcommand with `--host`, `--port` and `--records`.
2. Load the records **before** you bind.
3. Separate creating the server from running it, so that a test can bind port 0 and ask which port it got.
4. Log `listening on HOST:PORT` with the address you bound.
5. Trim the query, look it up, and send the reply with CR LF line endings. The query may arrive in any case.
6. Test your server with your client.

### Check

```console
$ nicname serve --records records.toml
[2026-12-25T09:00:00Z INFO  nicname::server] listening on 127.0.0.1:4343
```

In another terminal:

```console
$ printf 'example.test\r\n' | nc 127.0.0.1 4343
domain:       EXAMPLE.TEST
organisation: Example Organisation
status:       ACTIVE
$ whois -h 127.0.0.1 -p 4343 nothing.example
% No match for "nothing.example"
```

Run the harness with `--stage serve`.

### Hints

<details>
<summary>Hint 1</summary>

[`str::lines`](https://doc.rust-lang.org/std/primitive.str.html#method.lines) handles both a text ending in a newline and one that does not.
</details>

<details>
<summary>Hint 2</summary>

Build the whole reply in one `Vec<u8>` or `String`, then `write_all` it once.
</details>

### Pitfalls

- Waiting for EOF before replying. The client is waiting for **you**: deadlock.
- Ending the server when one `accept` or write fails (**R27**). Log it and carry on. After a failed `accept`, sleep briefly so a repeating error cannot spin the loop.

### Go further

Make `text` records answer a second key, such as `status`, with a query like `status example.test`.

## Stage 8: Refer to other servers (`referring-server`)

### Goal

A query under a delegated name gets a referral (**R20**). Your client can now walk your own hierarchy.

### Concepts

- **Delegation.** The server for `lab` need not know `host.lab`; it needs to know who does. This is the idea underneath DNS, which you will meet again in tutorial 31.
- **Longest suffix wins**, and a suffix must begin at a dot. Read the table in [Lookup](SPEC.md#lookup) and write it as a unit test first.

### Steps

1. Extend your lookup: exact name, then each shorter suffix after a dot, then no match.
2. Send `refer: ` and the target exactly as the file has it.

### Check

Two records files, two servers:

```bash
printf '[[record]]\nname = "lab"\nrefer = "127.0.0.1:4344"\n' > root.toml
```

```bash
printf '[[record]]\nname = "host.lab"\ntext = "domain: HOST.LAB\\n"\n' > lab.toml
```

```bash
nicname serve --records root.toml
```

```bash
nicname serve --records lab.toml --port 4344
```

```console
$ nicname query host.lab --server 127.0.0.1 --port 4343
refer: 127.0.0.1:4344
% referred to 127.0.0.1:4344
domain: HOST.LAB
```

Run the harness with `--stage referring-server`.

### Hints

<details>
<summary>Hint 1</summary>

[`split_once`](https://doc.rust-lang.org/std/primitive.str.html#method.split_once) on `'.'`, applied again to what is left, visits the suffixes from longest to shortest.
</details>

### Pitfalls

- Testing with `ends_with`, so that `atest` matches `test`.
- Treating a `text` record as a suffix.

### Go further

Add a third level and follow it. What `--max-referrals` do you need?

## Stage 9: Treat clients as hostile (`hostile`)

### Goal

Slow, rude, oversized and numerous clients cannot break or block the server (**R21** to **R27**).

### Concepts

- **A bounded line read.** `read_until` will keep collecting for as long as no LF arrives. You must stop at 257 bytes.
- **One deadline for the line**, not one timeout per read, as in stage 2, now on the server's side.
- **Drain before close.** Closing a socket with unread input causes a **reset**, which can destroy your reply on its way. You solved this in tutorial 03: shut down, read and discard with a deadline, then close.
- **A thread per connection, with a ceiling.** A guard whose [`Drop`](https://doc.rust-lang.org/std/ops/trait.Drop.html) gives the place back cannot forget.

### Steps

1. Spawn a thread per connection with [`thread::Builder`](https://doc.rust-lang.org/std/thread/struct.Builder.html).
2. Take a place from a shared count before spawning; drop the connection if there is none.
3. Write the line reader: deadline, limit, and four outcomes (a line, too long, closed early, timed out). An `enum` makes the caller handle each.
4. Validate the line **before** converting it to text. Reuse the rule from your `Query` type where you can, but note the server trims and the client refuses.
5. Set a write timeout. Drain for at most 1 second.
6. Add `--timeout` and `--max-connections`.

### Check

```console
$ printf 'example.test\r\n%01000d' 0 | nc 127.0.0.1 4343
domain:       EXAMPLE.TEST
organisation: Example Organisation
status:       ACTIVE
$ printf '%0300d\r\n' 0 | nc 127.0.0.1 4343
% Error: query too long
```

Run `nicname serve --records records.toml --timeout 2`, then `nc 127.0.0.1 4343` and type nothing: `nc` should end after two seconds. Run the harness with `--stage hostile`.

### Hints

<details>
<summary>Hint 1</summary>

Read into a fixed array and append to a small `Vec`. After each read, search only for the first LF; what follows it can be thrown away.
</details>

<details>
<summary>Hint 2</summary>

The LF may arrive in the same read that takes you over the limit. Check the length of the **line**, not only of the buffer.
</details>

<details>
<summary>Hint 3</summary>

The `fetch_update` method of [`AtomicUsize`](https://doc.rust-lang.org/std/sync/atomic/type.AtomicUsize.html) changes a value only if your closure agrees, without another thread getting in between.
</details>

### Pitfalls

- Removing every trailing CR, so that a CR inside the query slips through or `x\r\r\n` is accepted. Remove exactly one.
- A `read_to_end` to discard input lets a client fill your memory.
- Running the drain on the accept thread.
- On macOS, `set_read_timeout` fails with `Invalid argument` once you have shut down your side and the client has closed too. During the drain that means there is nothing left to do, not that something went wrong.

### Go further

Limit how many connections one IP address may hold at once.

## Stage 10: Read a configuration file (`config`)

### Goal

Settings can come from a flag, the environment or a TOML file, in that order (**R28**).

### Concepts

As in tutorial 03. Note that `--port` means different things to `query` and `serve`, and reads different tables.

### Steps

1. Attach environment variable names to your `clap` arguments, and make them `Option<T>` without clap defaults, so that the file can win.
2. Define the file structure with `serde` and reject unknown keys in every table.
3. Write the merge as a pure function and test it. Each setting is: command line or environment, else file, else default.
4. Check file values against the same ranges as the flags, and name the key in the message.

### Check

Save as `nicname.toml`:

```toml
[client]
server = "127.0.0.1"
port = 4343
```

```console
$ nicname query example.test --config nicname.toml
domain:       EXAMPLE.TEST
organisation: Example Organisation
status:       ACTIVE
```

Run the harness with `--stage config`.

### Hints

<details>
<summary>Hint 1</summary>

[`Option::or`](https://doc.rust-lang.org/std/option/enum.Option.html#method.or) then [`unwrap_or`](https://doc.rust-lang.org/std/option/enum.Option.html#method.unwrap_or) is the whole precedence chain.
</details>

<details>
<summary>Hint 2</summary>

Keep `toml`'s error as the source of yours, and print the whole chain (`{:#}` with `anyhow`): it names the unknown key and the line.
</details>

### Pitfalls

- Requiring `--records` in `clap`, so that the file can never supply it.

### Go further

Add `--print-config` to show the effective settings.

## Stage 11: Stop cleanly on Ctrl-C (`shutdown`)

### Goal

Ctrl-C stops the server from accepting, lets open connections finish, and exits with status 0 (**R29**).

### Concepts

`accept` blocks, and a shared [`AtomicBool`](https://doc.rust-lang.org/std/sync/atomic/type.AtomicBool.html) only helps if the loop wakes often enough to look at it. A listener can be made [non-blocking](https://doc.rust-lang.org/std/net/struct.TcpListener.html#method.set_nonblocking), with a short sleep when there is nothing to accept.

### Steps

1. Let `main` install the `ctrlc` handler and hand the library the flag.
2. Check it in the accept loop.
3. After the loop, wait until the open-connection count is zero. Every connection already has a deadline, so this ends.

### Check

```console
$ nicname serve --records records.toml
[2026-12-25T09:00:00Z INFO  nicname::server] listening on 127.0.0.1:4343
^C
$ echo $?
0
```

Run the whole suite by leaving out `--stage`.

### Hints

<details>
<summary>Hint 1</summary>

[`thread::scope`](https://doc.rust-lang.org/std/thread/fn.scope.html) joins its threads for you and lets them borrow from the server.
</details>

<details>
<summary>Hint 2</summary>

On some systems an accepted stream inherits non-blocking mode from the listener. Set it back, or your read timeouts will not behave.
</details>

### Pitfalls

- [`std::process::exit`](https://doc.rust-lang.org/std/process/fn.exit.html) in the handler cuts off replies in flight.
- Installing the handler for `query` too.

## Finishing

Before you call it done, go through the [acceptance criteria](SPEC.md#acceptance-criteria):

```bash
cargo fmt --check
```

```bash
cargo clippy --all-targets -- -D warnings
```

```bash
cargo test
```

Then search your code for `unwrap`, `expect`, `[` indexing, `as` and `panic!`. For each, ask what input could reach it.
