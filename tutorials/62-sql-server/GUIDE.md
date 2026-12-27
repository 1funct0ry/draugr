# 62. SQL server front end: guide

Twenty stages. Stages 1 to 3 get messages moving, 4 to 8 give you a small database behind them, 9 to 13 build the extended protocol, 14 to 16 add authentication, and 17 to 20 make it fit to run. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R5** refer to it.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new pachy
```

```bash
cd pachy
```

Add these dependencies to `Cargo.toml`:

```toml
[dependencies]
anyhow = "1.0.105"
base64 = "0.23.1"
clap = { version = "4.6.10", features = ["derive", "env"] }
getrandom = "0.4.4"
hmac = "0.13.0"
md-5 = "0.11.0"
pbkdf2 = "0.13.0"
serde = { version = "1.0.230", features = ["derive"] }
sha2 = "0.11.3"
thiserror = "2.0.24"
tokio = { version = "1.55.0", features = ["rt-multi-thread", "macros", "net", "io-util", "io-std", "time", "sync", "signal"] }
tokio-util = { version = "0.7.20", features = ["rt"] }
toml = "1.2.3"
tracing = "0.1.45"
tracing-subscriber = { version = "0.3.24", features = ["env-filter"] }
```

| Crate | Why |
|---|---|
| [`tokio`](https://docs.rs/tokio), [`tokio-util`](https://docs.rs/tokio-util) | Sockets, tasks, timers, signals, cancellation |
| [`clap`](https://docs.rs/clap) | Command line and environment variables |
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | The configuration file (stage 19, users from stage 14) |
| [`thiserror`](https://docs.rs/thiserror), [`anyhow`](https://docs.rs/anyhow) | Errors in the library, context in the binary |
| [`tracing`](https://docs.rs/tracing), [`tracing-subscriber`](https://docs.rs/tracing-subscriber) | Diagnostics on stderr |
| [`sha2`](https://docs.rs/sha2), [`hmac`](https://docs.rs/hmac), [`pbkdf2`](https://docs.rs/pbkdf2) | The primitives of SCRAM |
| [`md-5`](https://docs.rs/md-5), [`base64`](https://docs.rs/base64), [`getrandom`](https://docs.rs/getrandom) | MD5 login, encoding, random salts and nonces |

No PostgreSQL protocol crate and no SQL parser crate. Framing, the messages and a small parser are the subject; the hash functions are not.

A shape to aim for. You do not need every file on day one.

```text
src/
  main.rs        arguments, logging, runtime, exit code
  lib.rs         declares the modules
  wire.rs        reading and writing messages; no sockets in the types
  sql.rs         text to statements
  db.rs          tables and transactions; knows nothing of the protocol
  session.rs     one connection: start-up, login, simple and extended queries
  auth.rs        password, md5 and SCRAM calculations
  server.rs      listener, limits, cancellation, shutdown
  config.rs      settings and precedence
```

Two boundaries make the rest easy. **`db.rs` never sees a byte of protocol**: it takes a parsed statement and returns columns and rows, or an error with a SQLSTATE. **`session.rs` is generic over its stream** ([`AsyncRead`](https://docs.rs/tokio/latest/tokio/io/trait.AsyncRead.html) + [`AsyncWrite`](https://docs.rs/tokio/latest/tokio/io/trait.AsyncWrite.html)), so a test can drive it with [`tokio::io::duplex`](https://docs.rs/tokio/latest/tokio/io/fn.duplex.html) instead of a socket.

Run the harness from the Draugr repository:

```bash
cargo run -p draugr-harness -- 62 --bin /path/to/pachy/target/debug/pachy --stage listen
```

`--stage` runs every stage up to and including the one named. Run `cargo build` first, and these as you go:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

Install `psql` now; you will want it from stage 2 onwards. With Docker and nothing installed, this works on macOS and Windows (on Linux add `--network host` and use `127.0.0.1`):

```bash
docker run --rm -it postgres:18 psql -h host.docker.internal -U alice
```

## Stage 1: Command line, listener and refusing encryption (`listen`)

### Goal

`pachy serve` binds its port and answers requests for encryption with `N` (**R1** to **R4**).

### Concepts

- **A first message without a type byte.** See [Message format](SPEC.md#message-format). The first four bytes are a length that counts itself, the next four say what this is.
- **Subcommands.** `clap`'s [`Subcommand`](https://docs.rs/clap/latest/clap/_derive/index.html#subcommands) gives you `serve` and `verifier`.

### Steps

1. Define `serve` and `verifier` with `clap`. Declare every `serve` flag now; most are used later. `--auth` is a [`ValueEnum`](https://docs.rs/clap/latest/clap/trait.ValueEnum.html), so a bad value is exit status 2 for free.
2. Set up `tracing_subscriber` to write to stderr.
3. Bind, log `listening on HOST:PORT` with the address you got, and accept in a loop, one task per connection.
4. In the task, read the four length bytes, check the range, read the rest, and look at the code.
5. For the two encryption codes, write `N` and read the next first message.

### Check

```console
$ printf '\000\000\000\010\004\322\026\057' | nc -w 1 127.0.0.1 5432 | xxd
00000000: 4e                                       N
```

Then run the harness with `--stage listen`.

### Hints

<details>
<summary>Hint 1</summary>

[`read_u32`](https://docs.rs/tokio/latest/tokio/io/trait.AsyncReadExt.html#method.read_u32) and [`read_exact`](https://docs.rs/tokio/latest/tokio/io/trait.AsyncReadExt.html#method.read_exact) cope with any split.
</details>

<details>
<summary>Hint 2</summary>

Check the length **before** you allocate a buffer for it.
</details>

### Pitfalls

- Allocating whatever a stranger's length says.
- Treating the length as not counting its own four bytes.

### Go further

Read about PostgreSQL 17's [direct TLS](https://www.postgresql.org/docs/current/protocol-flow.html#PROTOCOL-FLOW-SSL) and why it saves a round trip.

## Stage 2: The start-up handshake with trust (`startup`)

### Goal

`psql` connects with `--auth trust` and shows a prompt (**R5** to **R8**).

### Concepts

- **The server talks in bursts.** Authentication, parameters, key data and ready are separate messages that belong to one write.
- **Version negotiation**: [Version negotiation](SPEC.md#the-first-message).

### Steps

1. Parse the name and value pairs, strictly: they must end with exactly one extra zero.
2. Write a message builder: type byte, a length you fill in at the end, then the body. Everything you send from now on uses it.
3. Send the replies of [After authentication](SPEC.md#after-authentication). Give each session the next process ID and a random 4-byte secret.
4. Then read typed messages in a loop. For now, `X` ends the session.
5. Turn a `FATAL` error into a message and a close, from one place.

### Check

```console
$ psql -h 127.0.0.1 -U alice
psql (18.7, server 18.0)
Type "help" for help.

alice=> \q
```

Your `psql` version may differ; connecting at all is the point.

### Hints

<details>
<summary>Hint 1</summary>

Keep the output in a `Vec<u8>` and write it once, when the session is about to wait. It also gives you `Flush` for free in stage 12.
</details>

<details>
<summary>Hint 2</summary>

An `AtomicU32` is enough for the process IDs.
</details>

### Pitfalls

- Counting the type byte in the length.
- Forgetting to flush, so `psql` waits for ever.

### Go further

Log the `application_name` and `database` the client sent.

## Stage 3: Framing and the Query message (`query`)

### Goal

Empty queries work, errors are sent as `ErrorResponse`, and bad framing ends the session cleanly (**R9**, **R10**).

### Concepts

- **Framing**: [Framing](SPEC.md#framing).
- **Two severities.** After an `ERROR` you send `ReadyForQuery` and carry on; after a `FATAL` you close.

### Steps

1. Write one function that reads a whole message: type, length, body, with the size limit.
2. Write a cursor over a body that returns a String, an integer or bytes, or "malformed", and checks that nothing is left over. Every message you parse uses it.
3. Make an error type with a severity, a code and a message.
4. Handle `Q`: if the SQL has no statement, send `EmptyQueryResponse`; otherwise for now send `42601`. Then `Z`.
5. Handle `F`, ignore `d`, `c`, `f`.

### Check

```console
$ psql -h 127.0.0.1 -U alice -c 'nonsense'
ERROR:  syntax error: unknown statement
```

Your wording may differ.

### Hints

<details>
<summary>Hint 1</summary>

Let the cursor return `Result`, so `?` turns any short body into the one "invalid message format" error.
</details>

### Pitfalls

- Indexing a slice with a length from the network. Use [`get`](https://doc.rust-lang.org/std/primitive.slice.html#method.get) and handle `None`.
- Sending `ReadyForQuery` after a `FATAL`.

## Stage 4: SELECT constants (`select`)

### Goal

`SELECT 1, 'two', NULL` returns a row (**R11**).

### Concepts

- **Lex, then parse.** Turn the text into tokens (words, numbers, strings, punctuation, `$n`), then read the tokens with a small recursive descent parser. See [The SQL language](SPEC.md#the-sql-language).
- **`RowDescription` before `DataRow`**, and `NULL` is length −1: [Simple query](SPEC.md#simple-query).

### Steps

1. Write the lexer, then a parser for `SELECT` without `FROM`. Unit-test both: they are the easiest code in the project to test.
2. Define a value type (null, int4, int8, text, bool) and a column type with its OID and size.
3. Build `RowDescription`, `DataRow` and `CommandComplete`.

### Check

```console
$ psql -h 127.0.0.1 -U alice -c "select 1, 'it''s', true, null"
 ?column? | ?column? | ?column? | ?column? 
----------+----------+----------+----------
        1 | it's     | t        | 
(1 row)
```

### Hints

<details>
<summary>Hint 1</summary>

`i64::from_str` handles `-9223372036854775808` if you keep the sign with the digits.
</details>

<details>
<summary>Hint 2</summary>

Separate "which columns" (names and types) from "which rows". The extended protocol asks for the first without the second.
</details>

### Pitfalls

- Parsing and executing as you go. Parse the whole string first; stage 7 depends on it.
- Panicking on `select 'unterminated`.

## Stage 5: CREATE TABLE, INSERT, SELECT and DROP TABLE (`tables`)

### Goal

Tables, shared by all sessions (**R12**, **R13**).

### Concepts

- **Check everything, then change.** An `INSERT` of three rows where the third is bad must add none.
- **Sharing**: one database behind an [`Arc<Mutex<_>>`](https://doc.rust-lang.org/std/sync/struct.Mutex.html). Lock, work, unlock; never `await` while holding it.

### Steps

1. Model a table as columns and rows.
2. Write the conversion from a literal to a column's type ([Values and columns](SPEC.md#the-sql-language)) in one function. Everything that stores or compares a value uses it.
3. Implement the four statements and their errors and limits on names and columns.

### Check

```console
$ psql -h 127.0.0.1 -U alice -c 'create table users (id int, name text)'
CREATE TABLE
$ psql -h 127.0.0.1 -U alice -c "insert into users values (1,'ada'), (2,null)"
INSERT 0 2
$ psql -h 127.0.0.1 -U alice -c 'select * from users'
 id | name 
----+------
  1 | ada
  2 | 
(2 rows)
```

### Hints

<details>
<summary>Hint 1</summary>

A `HashMap<String, Table>` keyed by the lower-cased name.
</details>

<details>
<summary>Hint 2</summary>

`std::sync::Mutex` is fine here: the critical sections are short and have no `await`. Handle a poisoned lock instead of unwrapping.
</details>

### Pitfalls

- Holding the lock while you write the reply to a slow client. Build the result, unlock, then send.

### Go further

Store rows behind an `Arc` so that a `SELECT` clones cheaply.

## Stage 6: WHERE, DELETE and NULL (`filters`)

### Goal

One equality filter, in `SELECT` and `DELETE` (**R14**).

### Concepts

- **Three-valued logic in miniature.** `NULL = NULL` is not true. PostgreSQL's [comparison rules](https://www.postgresql.org/docs/current/functions-comparison.html) explain why.

### Steps

1. Extend the parser.
2. Convert the filter's literal to the column's type once, then compare.

### Check

`select * from users where id = 2` returns one row; `where id = null` returns none.

### Pitfalls

- Deleting while iterating by index. [`Vec::retain`](https://doc.rust-lang.org/std/vec/struct.Vec.html#method.retain) does it safely.

## Stage 7: Several statements, SET and SHOW (`multi`)

### Goal

`a; b; c` replies statement by statement, and clients that send `SET` are content (**R15**).

### Concepts

- **One implicit transaction per `Query`.** An error undoes the whole message. See [Transactions](SPEC.md#transactions). The clean way to get this is the mechanism of the next stage; design it now.

### Steps

1. Split on `;` in the parser, not on the text: a `;` inside a string is data.
2. Run statements against a **copy-on-write view** of the database: a per-session map from table name to the version of the table this transaction has made. Reads look there first. At the end, move the changes into the shared database; on error, drop the map.
3. Add `SET` and `SHOW`.

### Check

```console
$ psql -h 127.0.0.1 -U alice -c 'show server_version'
 server_version 
----------------
 18.0
(1 row)
```

### Hints

<details>
<summary>Hint 1</summary>

A change is "this name now holds this table" or "this name now holds nothing". `Option<Table>` says both.
</details>

### Pitfalls

- `CommandComplete` messages of statements before the failing one have already gone out, and that is correct.

## Stage 8: Transaction blocks and isolation (`transactions`)

### Goal

`BEGIN`, `COMMIT` and `ROLLBACK` work, with the status byte, warnings and `40001` (**R16**, **R17**).

### Concepts

- **Three states**, idle, in a block, failed, shown in every `ReadyForQuery`. See [Transactions](SPEC.md#transactions).
- **Optimistic concurrency.** Nobody waits for anybody. A transaction checks at commit that what it changed is still what it started from.

### Steps

1. Keep the overlay and the block flag in the session.
2. Give each table in the shared database a version that changes on every committed write. Record the version (or absence) you started from when you first touch a name.
3. At commit, under one lock: check every entry, then apply every entry.
4. Send `NoticeResponse` for the two warnings.
5. Make a disconnect discard the overlay. In Rust this usually needs no code; make sure that is true for you.

### Check

Two `psql` sessions:

```text
A: begin; insert into users values (3,'x');
B: select * from users;          -- still 2 rows
A: commit;
B: select * from users;          -- 3 rows
```

Then make both insert inside blocks, and commit both.

### Hints

<details>
<summary>Hint 1</summary>

A global counter for versions avoids the case where a table is dropped, re-created and ends up with the old number.
</details>

<details>
<summary>Hint 2</summary>

The block state is a small enum. Put the rule "what runs in a failed block" in one function that both the simple and the extended paths call.
</details>

### Pitfalls

- Checking entry one, applying it, then failing on entry two.
- Forgetting that a syntax error also fails a block.

### Go further

Under this scheme two inserts into one table conflict. Read how PostgreSQL uses [row versions](https://www.postgresql.org/docs/current/mvcc-intro.html) to let both succeed.

## Stage 9: Parse, Bind, Describe, Execute and Sync (`extended`)

### Goal

The extended protocol works for statements without parameters (**R18**).

### Concepts

- **Prepared statements and portals**: [Extended query](SPEC.md#extended-query). Read all of it before writing any code.
- **Nothing is replied until you are ready**: you buffer and flush at `Sync`.

### Steps

1. Store statements and portals in two maps in the session; `""` is just another key.
2. `Parse`: parse the SQL, check names against the database, store.
3. `Bind`: create a portal from a statement.
4. `Describe`: reuse the column computation from stage 4.
5. `Execute`: rows and tag, **without** `RowDescription`.
6. `Sync`: end the implicit transaction, send `ReadyForQuery`.

### Check

`psql` 18 can drive the extended protocol. Type this at its prompt:

```text
alice=> select * from users where id = 1 \bind \g
 id | name 
----+------
  1 | ada
(1 row)
```

`\bind` sends the statement with `Parse`, `Bind`, `Describe`, `Execute` and `Sync`. See also `\parse` and `\bind_named` in the [`psql` manual](https://www.postgresql.org/docs/current/app-psql.html).

### Hints

<details>
<summary>Hint 1</summary>

One `match` over the message type, each arm returning `Result<(), Error>`, lets one place decide what an error does.
</details>

### Pitfalls

- Sending `RowDescription` from `Execute`.
- Sending `ReadyForQuery` after every message.

## Stage 10: Parameters (`parameters`)

### Goal

`$1` placeholders are typed, described and bound as text (**R19**).

### Concepts

- **Types flow from context.** `a = $1` gives `$1` the type of `a`. A driver asks with `Describe` before it binds, so your answer decides how it encodes the value.

### Steps

1. Let the parser accept `$n` where it accepts values.
2. At `Parse`, walk the statement and assign a type to each number, honoring the client's OIDs.
3. At `Bind`, decode each value by that type. Then a portal is just a statement with every `$n` replaced by a value, which your executor already runs.

### Check

```text
alice=> select name from users where id = $1 \bind 1 \g
 name 
------
 ada
(1 row)
```

### Hints

<details>
<summary>Hint 1</summary>

The simple protocol has no parameters. Let your executor take a slice of parameter values and give it an empty one.
</details>

### Pitfalls

- `$0` and `$99999999999`: bound the number while lexing.
- A `NULL` is length −1; do not allocate −1 bytes.

## Stage 11: Binary parameters and results (`binary`)

### Goal

Every type works in both formats (**R20**).

### Concepts

- **Format codes**: none, one for all, or one each. See [Bind](SPEC.md#bind).
- **Network byte order**: [`to_be_bytes`](https://doc.rust-lang.org/std/primitive.i32.html#method.to_be_bytes) and [`from_be_bytes`](https://doc.rust-lang.org/std/primitive.i32.html#method.from_be_bytes).

### Steps

1. Expand a format list into one code per column or parameter in one function.
2. Give your value type an encode and a decode for each format.
3. Put the result formats in the portal; `Describe` of a portal reports them.

### Check

Write a round-trip unit test for every type and format. Then run the harness with `--stage binary`. A driver is the best end-to-end check: [`tokio-postgres`](https://docs.rs/tokio-postgres) asks for binary results. Try it from a scratch project, not from `pachy`.

### Hints

<details>
<summary>Hint 1</summary>

`<[u8; 4]>::try_from(slice)` rejects a wrong length without a panic.
</details>

### Pitfalls

- Text `t` versus binary `1` for a boolean.

## Stage 12: Errors, Close, Flush and pipelining (`recovery`)

### Goal

A failed pipeline skips to `Sync` and the session stays usable (**R21**).

### Concepts

- **The skip rule**: [Sync and errors](SPEC.md#sync-and-errors). It exists so that a client can send many statements without waiting and still know what ran.
- **Failed blocks** also restrict `Parse`, `Bind` and `Execute`.

### Steps

1. Add a "skipping" flag to the session: set by any extended-protocol error, cleared by `Sync`.
2. Implement `Close` and `Flush`.
3. Roll back the implicit transaction when you reach `Sync` after an error.
4. Check that a `Query` destroys the unnamed statement and portal, and that a failing unnamed `Parse` does too.

### Check

Harness stage `recovery`. With a driver, prepare a statement, run it with a bad value, then run it with a good one.

### Hints

<details>
<summary>Hint 1</summary>

Check the flag before the `match` on the message type, letting `S` and `X` through.
</details>

### Pitfalls

- Sending two `ErrorResponse`s for one pipeline.
- Using the skip rule for errors in a simple `Query`, which has no `Sync`.

## Stage 13: Row limits and portals (`portals`)

### Goal

`Execute` with a limit suspends and resumes (**R22**).

### Concepts

- **A portal is a cursor.** It remembers where it got to. See [Execute](SPEC.md#execute).
- **Lifetimes**: portals die with the transaction.

### Steps

1. Give a portal a state: not started, sending (rows and a position), finished.
2. On the first `Execute`, compute all rows; then send from the position.
3. Destroy portals when a transaction ends, and when their statement is closed.

### Check

Harness stage `portals`. Drivers use row limits to read large results in batches, for example `tokio-postgres`'s [`query_portal`](https://docs.rs/tokio-postgres/latest/tokio_postgres/struct.Transaction.html#method.query_portal) inside a transaction.

### Hints

<details>
<summary>Hint 1</summary>

[`std::mem::take`](https://doc.rust-lang.org/std/mem/fn.take.html) helps when you need to move the state out of the map, change it and put it back.
</details>

### Pitfalls

- Counting all rows sent so far in `SELECT n`. It counts only this `Execute`.

## Stage 14: Users and cleartext password (`password`)

### Goal

A configuration file and environment variables define users, and `--auth password` checks them (**R23**).

### Concepts

- **Fail safe.** No users and a method that needs them is a startup error, not an open server.
- **Constant-time comparison** and not revealing which names exist: [Authentication](SPEC.md#authentication).

### Steps

1. Parse the `[[users]]` tables with `serde` and [`deny_unknown_fields`](https://serde.rs/container-attrs.html#deny_unknown_fields). Merge `PACHY_USER` and `PACHY_PASSWORD`.
2. Ask for the password after the start-up message, and only after checking it send `AuthenticationOk`.
3. Give an unknown user the same questions.
4. Never log a password, even at `debug`. Check your `Debug` derives.

### Check

```console
$ PACHY_USER=alice PACHY_PASSWORD=secret pachy serve --auth password
$ PGPASSWORD=wrong psql -h 127.0.0.1 -U alice
psql: error: connection to server at "127.0.0.1", port 5432 failed: FATAL:  password authentication failed for user "alice"
```

### Hints

<details>
<summary>Hint 1</summary>

Comparing hashes of both passwords with XOR over the whole length takes the same time whatever the input.
</details>

<details>
<summary>Hint 2</summary>

Implement `Debug` by hand for the type that holds a password.
</details>

### Pitfalls

- `==` on secrets.
- Reading the user list after listening: a bad file must stop the program before it accepts anyone.

## Stage 15: MD5 authentication (`md5`)

### Goal

`--auth md5` works (**R24**).

### Concepts

- **Why a salt.** The password is never on the wire, and an old answer does not work against a new salt. Why the scheme is still weak: [md5](SPEC.md#md5).

### Steps

1. Take 4 bytes from [`getrandom`](https://docs.rs/getrandom/latest/getrandom/fn.fill.html), or from `--test-salt`.
2. Compute the expected string and compare it, in constant time.

### Check

```console
$ PGPASSWORD=secret psql -h 127.0.0.1 -U alice -c 'select 1'
```

It should connect with `--auth md5`; `libpq` follows what the server asks for.

### Hints

<details>
<summary>Hint 1</summary>

[`Md5::digest`](https://docs.rs/md-5/latest/md5/) returns bytes; format each as two lower-case hex digits.
</details>

### Pitfalls

- Hashing the raw bytes of the inner digest instead of its hex text.

## Stage 16: SCRAM-SHA-256 (`scram`)

### Goal

`--auth scram-sha-256`, now the default, works with `psql`, and `pachy verifier` prints verifiers (**R25**, **R26**).

### Concepts

- **The server stores a verifier, not a password.** Read [SCRAM-SHA-256](SPEC.md#scram-sha-256) and then [RFC 5802 §5](https://www.rfc-editor.org/rfc/rfc5802#section-5).
- **A state machine over the SASL messages**: what the server must remember between the first and second client messages.

### Steps

1. Write the pure functions: verifier from password, salt and iterations; and check of a proof. Test them against the values in [RFC 7677 §3](https://www.rfc-editor.org/rfc/rfc7677#section-3) before touching the protocol. If the numbers match, the rest is string handling.
2. Parse the attributes strictly.
3. Run the exchange. Build `AuthMessage` from the exact bytes received and sent, not from a re-serialization.
4. Give unknown users a salt derived from the name and a secret chosen at start.
5. Add `verifier`: read one line, print one line.

### Check

```console
$ echo secret | pachy verifier
SCRAM-SHA-256$4096:...
$ PGPASSWORD=secret psql -h 127.0.0.1 -U alice -c 'select 1'
```

`psql` verifies the server's signature, so a successful login means you computed both halves correctly.

### Hints

<details>
<summary>Hint 1</summary>

[`pbkdf2_hmac::<Sha256>`](https://docs.rs/pbkdf2/latest/pbkdf2/fn.pbkdf2_hmac.html) and [`Hmac<Sha256>`](https://docs.rs/hmac) do the heavy work.
</details>

<details>
<summary>Hint 2</summary>

The `Mac` trait and the `KeyInit` trait must be in scope for `new_from_slice` and `update`.
</details>

### Pitfalls

- Splitting an attribute on every `=`: base64 ends in `=`. Split once.
- 4096 rounds of PBKDF2 take time. It is fine here, but note that it runs on a runtime thread; [`spawn_blocking`](https://docs.rs/tokio/latest/tokio/task/fn.spawn_blocking.html) is the alternative.

### Go further

Add `SCRAM-SHA-256-PLUS` once you have TLS ([tutorial 52](https://github.com/1funct0ry/draugr/blob/main/tutorials/52-tls-proxy/README.md)).

## Stage 17: pg_sleep and cancellation (`cancel`)

### Goal

Ctrl-C in `psql` stops a long statement (**R27**).

### Concepts

- **Out-of-band cancellation**: [Cancelling a query](SPEC.md#cancelling-a-query). The second connection is how you interrupt a busy first one.
- **Cancellation in async code**: race the work against a signal with [`select!`](https://docs.rs/tokio/latest/tokio/macro.select.html).

### Steps

1. Parse `pg_sleep`. It returns `void`.
2. Keep a shared registry from process ID to secret and a way to signal that session.
3. While a session sleeps, `select!` between the timer and the signal. A signal that arrives while nothing runs must not linger.
4. Handle the cancel message on a new connection: look up, compare the secret, signal, close, say nothing.
5. Remove entries when a session ends.

### Check

```console
$ psql -h 127.0.0.1 -U alice -c 'select pg_sleep(60)'
^CCancel request sent
ERROR:  canceling statement due to user request
```

Your message may differ.

### Hints

<details>
<summary>Hint 1</summary>

[`Notify`](https://docs.rs/tokio/latest/tokio/sync/struct.Notify.html) stores a permit if nobody is waiting; a [`CancellationToken`](https://docs.rs/tokio-util/latest/tokio_util/sync/struct.CancellationToken.html) stays cancelled for ever. Choose one and arrange for a fresh start at each statement. A generation number is another way.
</details>

<details>
<summary>Hint 2</summary>

[`tokio::sync::watch`](https://docs.rs/tokio/latest/tokio/sync/watch/index.html) lets the sleeper see only changes made after it started looking.
</details>

### Pitfalls

- A cancel that arrives while idle killing the next statement.
- Answering the cancel connection.

### Go further

Add `--statement-timeout`, using the same mechanism.

## Stage 18: Limits and timeouts (`limits`)

### Goal

No client can exhaust the server or hold up the others (**R28**).

### Concepts

- **Every buffer has a bound**, every wait a deadline. See [Limits and timeouts](SPEC.md#limits-and-timeouts).
- **Which deadline applies when**: see [Timing](SPEC.md#timing). Waiting for the next message is allowed to take for ever; finishing one is not.

### Steps

1. Limit sessions with a count or a semaphore, taken after login, so that cancel requests get in.
2. Limit sockets before login too.
3. Wrap the whole start-up in one deadline.
4. After the first byte of a message, put the rest under `--timeout`.
5. Write with a deadline for each chunk that makes progress.
6. Add the table, row and prepared limits.

### Check

```bash
time nc 127.0.0.1 5432
```

Type nothing. `nc` returns after about ten seconds, when the server gives up on the login. Then run the harness with `--stage limits` and watch your memory use.

### Hints

<details>
<summary>Hint 1</summary>

[`Semaphore::try_acquire_owned`](https://docs.rs/tokio/latest/tokio/sync/struct.Semaphore.html#method.try_acquire_owned) returns a permit that is released on drop.
</details>

<details>
<summary>Hint 2</summary>

Read the first byte with no deadline, and the rest inside [`timeout`](https://docs.rs/tokio/latest/tokio/time/fn.timeout.html).
</details>

### Pitfalls

- Buffering the whole result of a huge `SELECT` for a client that reads nothing. Flush as you go and let the socket push back.

## Stage 19: Configuration (`config`)

### Goal

Every setting can come from a flag, the environment or the file (**R29**).

### Concepts

- **Precedence is a fold**: flag, else environment, else file, else default. With `clap`'s `env` feature, an `Option` flag covers the first two.
- **Reject what you do not know.**

### Steps

1. Add `[server]` and `[database]` tables.
2. Merge, then validate ranges once, in one place, so a bad value is refused wherever it came from.
3. Validate users and verifiers at start.
4. Exit 2 with a message naming the file or setting.

### Check

```console
$ printf '[server]\nprot = 1\n' > bad.toml
$ pachy serve --config bad.toml; echo $?
```

You should see your error naming the unknown field, then `2`.

### Hints

<details>
<summary>Hint 1</summary>

A `clap` `default_value` looks like a flag was given. Keep defaults in your merge step.
</details>

### Pitfalls

- A range check in `clap` only, so the file can set values that the flag cannot.

## Stage 20: Graceful shutdown (`shutdown`)

### Goal

Ctrl-C tells every client why, then the program exits (**R30**).

### Concepts

- **Cancel, then wait.** A [`CancellationToken`](https://docs.rs/tokio-util/latest/tokio_util/sync/struct.CancellationToken.html) tells the tasks and a [`TaskTracker`](https://docs.rs/tokio-util/latest/tokio_util/task/task_tracker/struct.TaskTracker.html) waits for them, with a deadline.

### Steps

1. Install the [`ctrl_c`](https://docs.rs/tokio/latest/tokio/signal/fn.ctrl_c.html) handler before you log that you are listening.
2. Stop accepting and cancel the token.
3. Every place a session waits (next message, sleep, start-up) also waits for the token.
4. A logged-in session sends the `FATAL` and closes; the others just close.
5. Wait for the tasks, but not for ever.

### Check

Open `psql`, press Ctrl-C on the server, then type a query:

```console
alice=> select 1;
FATAL:  terminating connection due to administrator command
server closed the connection unexpectedly
```

Then run the whole harness:

```bash
cargo run -p draugr-harness -- 62 --bin /path/to/pachy/target/debug/pachy
```

### Hints

<details>
<summary>Hint 1</summary>

A read that is cancelled in the middle of a message loses those bytes; here you are about to close, so it does not matter.
</details>

### Pitfalls

- Waiting for a writer that is stuck on a client that does not read.

### Go further

Make Ctrl-C wait a few seconds for running statements before cancelling them.

## Where next

You have a server that other people's software can talk to. Real ones add storage: a write-ahead log, indexes and a planner. Try `\d` in `psql` and look at the query it sends with `psql -E` against a real PostgreSQL, to see how much catalog a client expects.
