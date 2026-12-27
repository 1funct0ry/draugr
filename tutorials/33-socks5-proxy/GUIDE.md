# 33. SOCKS5 proxy: guide

Fifteen stages. Stages 1 and 2 set up the program, stages 3 to 8 speak SOCKS5 and relay, and stages 9 to 15 make it something you could leave running. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R9** refer to it.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new socksd
```

```bash
cd socksd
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
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | The configuration file (stage 15) |
| [`ctrlc`](https://docs.rs/ctrlc) | Running your code on Ctrl-C (stage 14) |

Do not add a SOCKS crate: the protocol is the lesson. Threads from `std` are enough; there is no async runtime.

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs       parse arguments, set up logging, call the library, choose the exit code
  lib.rs        declares the modules
  settings.rs   options, users and their validation
  config.rs     the configuration file and precedence
  protocol.rs   the SOCKS5 messages: bytes in, values out, and back
  rules.rs      which destinations are allowed
  server.rs     listening, the handshake, connecting
  relay.rs      copying between two connections
  limit.rs      counting open connections
```

To run the harness, stay in the Draugr repository and point it at your binary:

```bash
cargo run -p draugr-harness -- 33 --bin /path/to/socksd/target/debug/socksd --stage check
```

`--stage` runs every stage up to and including the one named, so earlier work stays checked. Run `cargo build` in your project first.

Run these in your project as you go, not only at the end:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

For a destination to reach through your proxy, use a small web server in a second terminal:

```bash
mkdir -p site && echo 'hello through the proxy' > site/hello.txt
```

```bash
python3 -m http.server 8000 --bind 127.0.0.1 --directory site
```

## Stage 1: Read the settings and print them (`check`)

### Goal

`socksd check` reads options from flags and the environment, refuses bad ones, and prints the result (**R1** to **R3**).

### Concepts

- **Parse once, at the edge.** Turn text into types that can only hold valid values. Code further in never has to ask again.
- **Secure by default.** A proxy that accepts anyone, on any interface, is found and abused. The safe setup should need no options; the risky one should need you to say so.
- **A secret is a type.** If a password lives in a plain `String`, one `{:?}` in a log line publishes it.

Read [Command line](SPEC.md#command-line) and [`check` output](SPEC.md#check-output).

### Steps

1. Define the command line with `clap`'s derive API: `--help`, `--version`, and two subcommands, `serve` and `check`, that share their options. `serve` may report "not yet" for now.
2. Parse `--listen` into a [`SocketAddr`](https://doc.rust-lang.org/std/net/enum.SocketAddr.html), and users into a type of your own. A shape to aim at:

   ```rust,ignore
   pub struct User { /* name and password; no derived Debug */ }

   impl std::str::FromStr for User {
       type Err = UserError; // yours, with `thiserror`
       fn from_str(text: &str) -> Result<Self, Self::Err> {
           todo!()
       }
   }
   ```

3. Check every range, the count of users and repeated names, and [the open proxy rule](SPEC.md#the-open-proxy-rule).
4. Print the ten lines.
5. Make `main` return an [`ExitCode`](https://doc.rust-lang.org/std/process/struct.ExitCode.html): 2 for anything wrong with what was typed.
6. Unit test the user parser and the open proxy rule.

### Check

```console
$ socksd check --user bob:hunter2 --user alice:s3cret --allow-port 443 --allow-port 80
listen 127.0.0.1:1080
max_connections 128
handshake_timeout 10
connect_timeout 10
idle_timeout 300
grace 10
deny_private false
open false
allow_ports 80 443
users alice bob
```

```console
$ socksd check --listen 0.0.0.0:1080
error: ... refusing to listen on 0.0.0.0:1080 without users; add one or pass --open
```

(The wording of the error is yours.) Run the harness with `--stage check`.

### Hints

<details>
<summary>Hint 1</summary>

[`str::split_once`](https://doc.rust-lang.org/std/primitive.str.html#method.split_once) splits at the first colon.
</details>

<details>
<summary>Hint 2</summary>

`--open` and `--open=false` both have to work, and "not given" must stay different from "false" for stage 15. Look at an `Option<bool>` with clap's [`num_args`](https://docs.rs/clap/latest/clap/struct.Arg.html#method.num_args), [`default_missing_value`](https://docs.rs/clap/latest/clap/struct.Arg.html#method.default_missing_value) and [`require_equals`](https://docs.rs/clap/latest/clap/struct.Arg.html#method.require_equals).
</details>

<details>
<summary>Hint 3</summary>

clap's [`value_delimiter`](https://docs.rs/clap/latest/clap/struct.Arg.html#method.value_delimiter) splits one value at commas. Use it for ports, and think about why not for users.
</details>

<details>
<summary>Hint 4</summary>

A [`BTreeSet`](https://doc.rust-lang.org/std/collections/struct.BTreeSet.html) or [`BTreeMap`](https://doc.rust-lang.org/std/collections/struct.BTreeMap.html) sorts and removes repeats for you.
</details>

### Pitfalls

- Letting `clap` supply default values. In stage 15 you must tell "not given" from "given as the default".
- An error message that echoes a bad `--user` value, password included.
- Counting characters where the limit is in bytes.

### Go further

Read passwords from a file that only its owner may read, and refuse one that others can. [`PermissionsExt`](https://doc.rust-lang.org/std/os/unix/fs/trait.PermissionsExt.html) has the mode bits.

## Stage 2: Listen for clients (`listen`)

### Goal

`socksd serve` binds its address and logs it, or exits with status 1 (**R4**).

### Concepts

- **Log the address you got**, not the one you asked for. With port 0 the system chooses.
- **One thread per connection.** A proxy spends nearly all its time waiting, and a blocked thread is the simplest way to wait. Tutorial 49 shows the other way.

### Steps

1. Turn on `env_logger` in `main`, at `info` for `serve` when `RUST_LOG` is unset.
2. Bind, then log `listening on ADDRESS`.
3. Accept in a loop and give each connection its own thread. For now the thread may just close it.
4. A failed bind is exit status 1, with a message naming the address.

### Check

```console
$ socksd serve
[... INFO  socksd::server] listening on 127.0.0.1:1080
```

Run the harness with `--stage listen`.

### Hints

<details>
<summary>Hint 1</summary>

[`TcpListener::local_addr`](https://doc.rust-lang.org/std/net/struct.TcpListener.html#method.local_addr) tells you where you are listening.
</details>

<details>
<summary>Hint 2</summary>

[`std::thread::Builder`](https://doc.rust-lang.org/std/thread/struct.Builder.html) returns an error when a thread cannot start. `thread::spawn` panics.
</details>

### Pitfalls

- Ending the program because one `accept` failed. Log it, wait a moment and carry on. An immediate retry after "too many open files" spins a whole CPU core.

### Go further

Listen on several addresses, one loop each. What would the `listening on` line and `--listen` have to become?

## Stage 3: Answer the greeting (`greeting`)

### Goal

The proxy reads the client's list of methods and picks `00`, or refuses (**R5**, **R8**).

### Concepts

- **Negotiation.** The client offers, the server chooses. New methods can be added without breaking old programs, because each side ignores what it does not know.
- **Read exactly.** `NMETHODS` tells you how long the message is. Read two bytes, then that many: no fixed-size read, no waiting for a newline.
- **`RST` destroys data.** Closing a socket with unread input resets the connection, and the client may never see your `05 FF`.

Read [Framing](SPEC.md#framing), [Greeting](SPEC.md#greeting) and [Closing after a failure](SPEC.md#closing-after-a-failure).

### Steps

1. In `protocol.rs`, read a greeting from anything that implements [`Read`](https://doc.rust-lang.org/std/io/trait.Read.html), so that you can test it without sockets:

   ```rust,ignore
   pub fn read_greeting<R: std::io::Read>(from: &mut R) -> Result<Greeting, ProtocolError> {
       todo!()
   }
   ```

2. Make the errors say which kind of failure happened: some are answered, some are not. An enum with `thiserror` fits.
3. In `server.rs`, choose the method and send the two bytes.
4. Write the "close after a failure" routine once. Later stages all use it.
5. Unit test with a byte slice: a whole greeting, one that stops early, and one followed by extra bytes. What is left in the slice afterwards?

### Check

```console
$ printf '\x05\x01\x00' | nc 127.0.0.1 1080 | xxd
00000000: 0500                                     ..
$ printf '\x05\x01\x02' | nc 127.0.0.1 1080 | xxd
00000000: 05ff                                     ..
```

The first one stays open for now; press Ctrl-C if `nc` does not return. Run the harness with `--stage greeting`.

### Hints

<details>
<summary>Hint 1</summary>

[`Read::read_exact`](https://doc.rust-lang.org/std/io/trait.Read.html#method.read_exact) loops over short reads for you, and reports an early end as `UnexpectedEof`.
</details>

<details>
<summary>Hint 2</summary>

`&[u8]` implements `Read`, and reading from it moves the slice forward. That makes it a ready-made test input.
</details>

<details>
<summary>Hint 3</summary>

For the drain: [`shutdown`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.shutdown) the write side, set a read timeout, and read into a throwaway buffer. Two limits apply, time and size. Why does a read timeout alone not limit the time?
</details>

### Pitfalls

- A [`BufReader`](https://doc.rust-lang.org/std/io/struct.BufReader.html) on the client socket. It reads ahead, and in stage 6 the bytes it holds will go missing. If you use one, you must hand over its buffer; reading the socket directly is simpler.
- One `read` call, assumed to hold the whole message.

### Go further

The longest greeting is 257 bytes. Can you read any greeting without allocating memory?

## Stage 4: Read the request and refuse what you do not serve (`request`)

### Goal

The proxy parses the request and answers bad or unsupported ones with the right reply code (**R7**, **R8**).

### Concepts

- **The type byte decides the length.** `ATYP` says how to read what follows. An unknown one leaves you no way to find the end.
- **Read it all, then judge.** `BIND` is refused, but its address is still read: the message is part of the stream.
- **Network byte order**: the port's high byte comes first.

Read [Request](SPEC.md#request) and [Reply](SPEC.md#reply).

### Steps

1. Define what a destination is, so that impossible values cannot be made:

   ```rust,ignore
   pub enum Host {
       Ip(std::net::IpAddr),
       Name(String),
   }

   pub struct Destination {
       pub host: Host,
       pub port: u16,
   }
   ```

2. Read the request in the order of the [table of checks](SPEC.md#request).
3. Make the reply codes an `enum`, and write one function that encodes a reply to bytes. Unit test it against the spec's examples.
4. Send failures through your closing routine. A valid `CONNECT` may be closed without a reply for now.
5. Implement [`Display`](https://doc.rust-lang.org/std/fmt/trait.Display.html) for a destination, with IPv6 in brackets. You need it for logs.

### Check

A greeting followed by a `BIND` request:

```console
$ printf '\x05\x01\x00\x05\x02\x00\x01\x7f\x00\x00\x01\x1f\x40' | nc 127.0.0.1 1080 | xxd
00000000: 0500 0507 0001 0000 0000 0000            ............
```

Run the harness with `--stage request`.

### Hints

<details>
<summary>Hint 1</summary>

`u16::from_be_bytes`, and `From<[u8; 4]>` for [`Ipv4Addr`](https://doc.rust-lang.org/std/net/struct.Ipv4Addr.html), `From<[u8; 16]>` for [`Ipv6Addr`](https://doc.rust-lang.org/std/net/struct.Ipv6Addr.html).
</details>

<details>
<summary>Hint 2</summary>

Check the bytes of a name before turning them into a `String`. After the check, the conversion cannot fail in a way you need to panic about.
</details>

### Pitfalls

- Indexing into a buffer with a length taken from the network without checking it. `buffer[..len]` panics when `len` is too large.

### Go further

Fuzz your parser: feed it random byte slices in a unit test and check that it only ever returns, never panics.

## Stage 5: Connect to an IPv4 destination (`connect`)

### Goal

For a valid `CONNECT` to an IPv4 address, the proxy connects and reports the address of its side of that connection (**R9**).

### Concepts

- **The proxy becomes a client.** Each session has two sockets.
- **Reply after the fact.** `05 00` promises that the connection exists, so it cannot be sent earlier.
- **`BND.ADDR` is the local address** of the outgoing socket, not the destination. A multi-homed proxy tells the client which of its addresses it used.

### Steps

1. Connect with [`TcpStream::connect_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.connect_timeout).
2. Ask the new socket for its [`local_addr`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.local_addr) and encode the reply.
3. Keep both sockets open. For now, wait until the client closes.
4. For a failure, reply `01`. Stage 8 does better.

### Check

With the web server running:

```console
$ (printf '\x05\x01\x00\x05\x01\x00\x01\x7f\x00\x00\x01\x1f\x40'; sleep 1) | nc 127.0.0.1 1080 | xxd
00000000: 0500 0500 0001 7f00 0001 d431            ...........1
```

The last two bytes are the port the system chose, so yours differ. Run the harness with `--stage connect`.

### Hints

<details>
<summary>Hint 1</summary>

A `SocketAddr` is an enum of `V4` and `V6`. Matching on [`local.ip()`](https://doc.rust-lang.org/std/net/enum.IpAddr.html) gives you both the `ATYP` and the bytes, with `octets()`.
</details>

### Pitfalls

- Sending the reply with several small `write` calls. Build the bytes, then `write_all` once.

### Go further

Log at `debug` how long each connect took.

## Stage 6: Pass the bytes through (`relay`)

### Goal

After the reply, bytes flow both ways at once, and each direction ends by itself (**R10**, **R11**, **R19**).

### Concepts

- **Two blocking reads need two threads.** While one waits for the client, the destination may already be talking.
- **Half-close.** `read` returning 0 means "no more from this side", not "goodbye". The answer may still be coming.
- **Small writes.** By default TCP may hold back a small packet in the hope of more ([Nagle's algorithm](https://www.rfc-editor.org/rfc/rfc9293#section-3.7.4)). A proxy should not add delay of its own.

Read [Relay](SPEC.md#relay).

### Steps

1. In `relay.rs`, write one copy direction over anything that implements `Read` and `Write`, counting the bytes that were written:

   ```rust,ignore
   pub fn copy<R: std::io::Read, W: std::io::Write>(
       from: &mut R,
       to: &mut W,
       total: &mut u64,
   ) -> std::io::Result<()> {
       todo!()
   }
   ```

2. Run both directions at once and wait for **both**.
3. When a direction ends with end of stream, shut down the **write** side of the other socket. When it ends with an error, shut down both sockets completely.
4. Turn Nagle's algorithm off on both with [`set_nodelay`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.set_nodelay).
5. Unit test `copy` with a reader that hands out a few bytes at a time and sometimes returns `Interrupted`.

### Check

```console
$ curl --socks5-hostname 127.0.0.1:1080 http://127.0.0.1:8000/hello.txt
hello through the proxy
```

Your proxy is now a proxy. Add `-v` to see `curl` greet it. Run the harness with `--stage relay`.

### Hints

<details>
<summary>Hint 1</summary>

[`std::thread::scope`](https://doc.rust-lang.org/std/thread/fn.scope.html) lets both threads borrow the two streams, and `&TcpStream` implements [`Read` and `Write`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#impl-Read-for-%26TcpStream). No `Mutex` is needed, and one would deadlock.
</details>

<details>
<summary>Hint 2</summary>

The session's own thread can do one of the two copies. One extra thread per session is enough. [`Builder::spawn_scoped`](https://doc.rust-lang.org/std/thread/struct.Builder.html#method.spawn_scoped) does not panic.
</details>

<details>
<summary>Hint 3</summary>

If the "all at once" test fails, find who is holding the bytes that came after the request.
</details>

### Pitfalls

- Using `Shutdown::Both` at the first end of stream. Simple tests pass, and a client that half-closes loses its reply.
- Sending the whole buffer instead of the part that `read` filled.

### Go further

How many threads does your process have with ten sessions open? `ps -M <pid>` on macOS, or `ps -L <pid>` on Linux, shows them.

## Stage 7: Domain names and IPv6 (`addresses`)

### Goal

Names are looked up by the proxy, every address is tried, and IPv6 destinations work (**R12**).

### Concepts

- **Who looks up the name matters.** With `socks5h`, the proxy does: the client's network never sees the query, and names that only the proxy can resolve work.
- **A name is several addresses.** `localhost` often gives `::1` first while the server listens on `127.0.0.1`.

### Steps

1. Turn a destination into a list of socket addresses with [`ToSocketAddrs`](https://doc.rust-lang.org/std/net/trait.ToSocketAddrs.html). An IP destination is a list of one.
2. Try each in turn. Keep the last error.
3. Make sure an IPv6 `local_addr` gives a 22-byte reply. Turn an IPv4-mapped address back into IPv4 if you like, with [`IpAddr::to_canonical`](https://doc.rust-lang.org/std/net/enum.IpAddr.html#method.to_canonical).

### Check

`--socks5-hostname` sends the name to the proxy:

```console
$ curl --socks5-hostname 127.0.0.1:1080 http://localhost:8000/hello.txt
hello through the proxy
```

Run the harness with `--stage addresses`.

### Hints

<details>
<summary>Hint 1</summary>

`("localhost", 80).to_socket_addrs()` returns an iterator. No brackets around an IPv6 address are needed when you pass an `IpAddr`, not text.
</details>

### Pitfalls

- A lookup that succeeds with no addresses at all. That is a failure too.
- `connect_timeout` does not cover the lookup: `std` has no timeout for it.

### Go further

Try IPv6 and IPv4 addresses in parallel, a little apart, and keep the winner. Browsers do; the idea is called "happy eyeballs" ([RFC 8305](https://www.rfc-editor.org/rfc/rfc8305)).

## Stage 8: Say why a connection failed (`failures`)

### Goal

Each way of failing to connect gets its own reply code (**R13**).

### Concepts

- **The protocol is your error message.** The client cannot read your log, only the code.
- **Silence is the slow failure.** A firewall that drops packets gives no error until your timeout does.
- **Map errors in one place.** A function from an [`io::Error`](https://doc.rust-lang.org/std/io/struct.Error.html) to a reply code can be tested without any network.

Read [Reply codes](SPEC.md#reply-codes).

### Steps

1. Write that function, matching on [`ErrorKind`](https://doc.rust-lang.org/std/io/enum.ErrorKind.html).
2. A failed lookup is `04`.
3. Make sure `--connect-timeout` reaches the call, per address.
4. Log `failed PEER -> HOST:PORT: reply NN` with the reason after it.

### Check

With nothing listening on port 9:

```console
$ curl --socks5-hostname 127.0.0.1:1080 http://127.0.0.1:9/
curl: (97) Can't complete SOCKS5 connection to 127.0.0.1. (5)
```

The number in parentheses is your reply code. Run the harness with `--stage failures`.

### Hints

<details>
<summary>Hint 1</summary>

`ErrorKind` has `ConnectionRefused`, `HostUnreachable`, `NetworkUnreachable` and `TimedOut`. Keep a catch-all arm.
</details>

<details>
<summary>Hint 2</summary>

To see a timeout without a firewall, connect to an address in `192.0.2.0/24`, reserved for documentation: on most networks nothing answers.
</details>

### Pitfalls

- `?` on a connect error that returns from the session without sending anything.

### Go further

Some systems report an unreachable network at once, others only after the timeout. Which does yours do, with Wi-Fi off?

## Stage 9: Ask for a username and password (`auth`)

### Goal

With users configured, only they get in (**R6**).

### Concepts

- **The method is the policy.** A server with users must not accept `00`, however the client orders its list.
- **A sub-protocol** with its own version byte, `01`, runs inside the handshake and then hands back.
- **Comparing secrets.** `==` on bytes stops at the first difference, so the time it takes says how much was right. A comparison that always looks at every byte does not.
- **Say little.** "Wrong name" and "wrong password" are one answer.

Read [Authentication](SPEC.md#authentication).

### Steps

1. Choose `02` or `00` from whether users exist.
2. Read the credentials in `protocol.rs`, with the same care as the greeting. Keep names and passwords as bytes until you have compared them.
3. Check them against the list without returning early on a mismatch.
4. On failure send `01 01`, close as in stage 3 and log `authentication failed for PEER`.
5. Remember the name for the session's log line.

### Check

```console
$ socksd serve --user alice:s3cret
```

```console
$ curl --socks5-hostname 127.0.0.1:1080 --proxy-user alice:s3cret http://127.0.0.1:8000/hello.txt
hello through the proxy
$ curl --socks5-hostname 127.0.0.1:1080 --proxy-user alice:wrong http://127.0.0.1:8000/hello.txt
curl: (97) User was rejected by the SOCKS5 server (1 1).
```

(Other versions of `curl` word this differently.) Run the harness with `--stage auth`.

### Hints

<details>
<summary>Hint 1</summary>

Fold over both slices, collecting differences with `|` and `^`, and compare the lengths too. The compiler is free to be clever here; [`std::hint::black_box`](https://doc.rust-lang.org/std/hint/fn.black_box.html) discourages it. It is a hint, not a guarantee: real products use audited code.
</details>

<details>
<summary>Hint 2</summary>

Test every user, even after one has matched, so that the position in the list does not show.
</details>

### Pitfalls

- Logging the attempted name. It is whatever the stranger sent, newlines and terminal escapes included, and people sometimes type their password in the name field.

### Go further

Count failures per client address and slow down or refuse repeat offenders. What would you do when many users share one address?

## Stage 10: Allow only some destinations (`rules`)

### Goal

`--allow-port` and `--deny-private` refuse destinations with reply `02` (**R14**).

### Concepts

- **A proxy lends its position.** From where it sits, `127.0.0.1`, the office network and cloud metadata addresses such as `169.254.169.254` are reachable. Tricking a server into connecting there is called server-side request forgery.
- **Check what you connect to.** A check on the name can be passed by a name that resolves to `127.0.0.1`. A check followed by a *second* lookup can be passed by a name whose answer changes between the two (DNS rebinding).

Read [Destination rules](SPEC.md#destination-rules).

### Steps

1. In `rules.rs`, write a pure function that says whether one [`IpAddr`](https://doc.rust-lang.org/std/net/enum.IpAddr.html) is public. Unit test each row of the spec's table, at its edges.
2. Check the port before looking up the name.
3. Filter the looked-up addresses, then connect to those very addresses.

### Check

```console
$ socksd serve --deny-private
```

```console
$ curl --socks5-hostname 127.0.0.1:1080 http://localhost:8000/
curl: (97) Can't complete SOCKS5 connection to localhost. (2)
```

Run the harness with `--stage rules`.

### Hints

<details>
<summary>Hint 1</summary>

`Ipv4Addr` has `is_private`, `is_loopback`, `is_link_local`, `is_multicast` and `is_broadcast`. Two rows of the table have no stable method; test the octets.
</details>

<details>
<summary>Hint 2</summary>

`Ipv6Addr` has `is_loopback`, `is_unspecified`, `is_multicast`, `is_unique_local` and `is_unicast_link_local`. Apply `to_canonical` first.
</details>

### Pitfalls

- `is_unspecified` for `0.0.0.0` only. The whole of `0.0.0.0/8` is in the table.
- `::ffff:127.0.0.1`, which none of the IPv6 methods calls loopback.

### Go further

Add `--allow-net 10.1.0.0/16` to open a chosen hole in `deny_private`. You will write a small prefix-matching type.

## Stage 11: Give up on slow clients and quiet sessions (`timeouts`)

### Goal

The handshake has one deadline, and a relay with no traffic is closed (**R15**, **R16**).

### Concepts

- **A timeout per read is not a deadline.** A client that sends one byte every few seconds never trips it, and holds your thread for as long as it likes. This is the "slowloris" attack.
- **Idle belongs to the session, not to one direction.** A download sends nothing upwards for minutes.

Read [Timing](SPEC.md#timing).

### Steps

1. Fix a deadline when the connection is accepted. Before each read of the handshake, allow only the time that is left. Wrapping the socket in your own `Read` keeps your parsers unchanged:

   ```rust,ignore
   struct Deadline<'a> {
       stream: &'a std::net::TcpStream,
       until: std::time::Instant,
   }

   impl std::io::Read for Deadline<'_> {
       fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
           todo!()
       }
   }
   ```

2. Remove the read timeout when the handshake is over.
3. For the relay, keep the time of the last byte read or written on either side. When a read times out, look at it: carry on, or end the session.
4. Set a write timeout too. `0` turns the idle timeout off.
5. Record **why** the session ended. Stage 13 prints it.

### Check

```console
$ socksd serve --handshake-timeout 2
```

```console
$ nc 127.0.0.1 1080
```

Type nothing: `nc` ends after two seconds. Run the harness with `--stage timeouts`.

### Hints

<details>
<summary>Hint 1</summary>

[`Instant::saturating_duration_since`](https://doc.rust-lang.org/std/time/struct.Instant.html#method.saturating_duration_since) gives the time left. [`set_read_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.set_read_timeout) rejects a zero duration, so handle that case first.
</details>

<details>
<summary>Hint 2</summary>

A timed-out read gives `WouldBlock` on some systems and `TimedOut` on others.
</details>

<details>
<summary>Hint 3</summary>

An `Instant` cannot go in an atomic, but "milliseconds since the session began" fits an [`AtomicU64`](https://doc.rust-lang.org/std/sync/atomic/struct.AtomicU64.html).
</details>

### Pitfalls

- One thread returning on idle while the other stays blocked. Ending a session means shutting down both sockets.
- Treating a failed `set_read_timeout` as a broken connection. On macOS it fails with "invalid argument" once a socket is finished in **both** directions, even while data is still waiting to be read. Such a socket can no longer block a read, so carry on reading.

### Go further

The lookup in stage 7 has no timeout. How would you give it one, and what happens to the thread you stop waiting for?

## Stage 12: Stay within bounds (`limits`)

### Goal

At most `max_connections` clients at once, and large transfers to slow readers lose nothing and use little memory (**R17**, **R18**).

### Concepts

- **Every session costs** two sockets, two threads and two buffers. Without a limit, strangers decide how much you spend.
- **Check and take in one step**, and give the place back on every way out. A permit that returns itself when dropped cannot be forgotten.
- **Backpressure comes free, if you do not fight it.** When the receiver stops reading, your `write` blocks, you stop calling `read`, and the sender's window closes. An unbounded queue between reader and writer would break this.

Read [Limits and timeouts](SPEC.md#limits-and-timeouts).

### Steps

1. In `limit.rs`:

   ```rust,ignore
   pub struct Limit { /* your fields */ }
   pub struct Permit { /* your fields */ }

   impl Limit {
       pub fn try_acquire(self: &std::sync::Arc<Self>) -> Option<Permit> {
           todo!()
       }
   }

   impl Drop for Permit {
       fn drop(&mut self) {
           todo!()
       }
   }
   ```

2. Take a permit in the accept loop, **before** starting the thread, and move it in. Without one, drop the connection and log `refused PEER`.
3. Check that nothing grows with the amount transferred.

### Check

```bash
head -c 500000000 /dev/zero > site/big
```

```bash
curl --socks5-hostname 127.0.0.1:1080 --limit-rate 20M -o /dev/null http://127.0.0.1:8000/big
```

While it runs, `ps -o rss= -p <pid>` of the proxy should stay at a few megabytes. Run the harness with `--stage limits`.

### Hints

<details>
<summary>Hint 1</summary>

[`AtomicUsize::fetch_update`](https://doc.rust-lang.org/std/sync/atomic/struct.AtomicUsize.html#method.fetch_update) reads, decides and writes as one step.
</details>

<details>
<summary>Hint 2</summary>

If your copy loop reads into a fixed buffer and calls `write_all`, backpressure already works. Understanding why is the task.
</details>

### Pitfalls

- Counting inside the session thread: a thousand clients can be accepted before the first counts itself.
- Holding the permit only during the relay. The handshake is where strangers are.

### Go further

Keep a second, smaller limit on connections still in their handshake, so that they cannot use every place.

## Stage 13: Log how each session went (`report`)

### Goal

Each session and each failed request leaves one line that says what happened (**R20**).

### Concepts

- **One line per event** is what an operator can search and sum.
- **Count what was delivered**, after the write succeeds.
- **The first cause is the reason.** Once you shut both sockets down, the other thread sees errors you caused yourself.

### Steps

1. Keep a count per direction, even when a copy ends in an error. Do not count the handshake.
2. Define the four reasons as an `enum`, and record only the first.
3. Log the `closed ...` line after both directions have finished, and the `failed ...` line for every failure reply.

### Check

```console
$ curl --socks5-hostname 127.0.0.1:1080 http://127.0.0.1:8000/hello.txt
hello through the proxy
```

and the proxy logs a line such as:

```text
closed 127.0.0.1:52744 -> 127.0.0.1:8000 user -: 86 bytes up, 210 bytes down, done
```

Run the harness with `--stage report`.

### Hints

<details>
<summary>Hint 1</summary>

[`OnceLock::set`](https://doc.rust-lang.org/std/sync/struct.OnceLock.html#method.set) keeps the first value and ignores later ones, from any thread.
</details>

### Pitfalls

- A count that is returned only on success. Errors are when you most want to know how far it got.

### Go further

Add the session's duration. Which clock must you not use for it?

## Stage 14: Stop cleanly on Ctrl-C (`shutdown`)

### Goal

Ctrl-C stops new connections, gives relaying sessions `--grace` seconds, closes the rest and exits with status 0 (**R21**).

### Concepts

- **Draining.** Restarting a proxy should not cut off a download that is nearly done.
- **Waking a blocked thread.** `accept` and `read` do not notice a flag. `read` wakes when its socket is shut down; `accept` needs another trick.
- **A registry of open sessions**, so that one place can reach every socket.

### Steps

1. Install a handler with [`ctrlc`](https://docs.rs/ctrlc), **before** you log that you are listening.
2. Stop the accept loop and drop the listener.
3. Wait until no session is left or the grace period passes.
4. Shut down what remains, with the reason `shutdown`, and give those threads a moment to log.
5. Return from `main`. A thread still connecting to a silent destination ends with the process.

### Check

Start `socksd serve --grace 30`, then a slow download through it:

```bash
curl --socks5-hostname 127.0.0.1:1080 --limit-rate 20M -o /dev/null http://127.0.0.1:8000/big
```

Press Ctrl-C in the proxy's terminal. The download goes on, a new `curl` through the proxy is refused, and the proxy exits when the download ends. Run the harness with `--stage shutdown`.

### Hints

<details>
<summary>Hint 1</summary>

[`set_nonblocking`](https://doc.rust-lang.org/std/net/struct.TcpListener.html#method.set_nonblocking) lets the loop check a flag between attempts, with a short sleep. Another way is to connect to your own port to wake `accept`.
</details>

<details>
<summary>Hint 2</summary>

Sharing each stream in an [`Arc`](https://doc.rust-lang.org/std/sync/struct.Arc.html) lets the registry shut it down. A [`try_clone`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.try_clone) kept in the registry also works, but the connection stays open until the clone is dropped too.
</details>

<details>
<summary>Hint 3</summary>

To wait for "empty or time's up", see [`Condvar::wait_timeout_while`](https://doc.rust-lang.org/std/sync/struct.Condvar.html#method.wait_timeout_while). Your permits from stage 12 already know when a connection ends.
</details>

### Pitfalls

- On macOS a socket accepted from a non-blocking listener is non-blocking too. Call `set_nonblocking(false)` on it.
- Keeping the listener alive during the grace period: the system goes on completing connections that you will never accept.

### Go further

Make a second Ctrl-C skip the rest of the grace period.

## Stage 15: Read a configuration file (`config`)

### Goal

Settings and users come from a TOML file, under flags and environment (**R22**).

### Concepts

- **Precedence in one place.** Gather three optional sources, then fill each setting from the first that has it.
- **A list is one setting.** Mixing users from the file with users from a flag would leave no way to remove one.
- **Refuse what you do not understand.** A misspelled `deny_private` that is silently ignored is a hole in your proxy.
- **Validate after merging** what depends on several settings, such as the open proxy rule.

Read [Configuration](SPEC.md#configuration).

### Steps

1. In `config.rs`, define the file with [`serde`](https://serde.rs/derive.html), using [`deny_unknown_fields`](https://serde.rs/container-attrs.html#deny_unknown_fields).
2. Validate everything in the file, even what a flag will override. Then merge.
3. Apply the open proxy rule to the merged result.
4. Unit test the precedence with plain values, without touching the real environment.

### Check

Write this as `socksd.toml`:

```toml
allow_ports = [80, 8000]

[users]
alice = "s3cret"
```

```console
$ socksd check --config socksd.toml
listen 127.0.0.1:1080
max_connections 128
handshake_timeout 10
connect_timeout 10
idle_timeout 300
grace 10
deny_private false
open false
allow_ports 80 8000
users alice
```

Run the harness with `--stage config`, which is every stage.

### Hints

<details>
<summary>Hint 1</summary>

A TOML table of names and passwords is a `BTreeMap<String, String>`.
</details>

<details>
<summary>Hint 2</summary>

[`Option::or`](https://doc.rust-lang.org/std/option/enum.Option.html#method.or) chains two sources; `unwrap_or` with a constant ends the chain.
</details>

### Pitfalls

- A parse error message that quotes the line of the file, password and all. Look at what the `toml` error prints before you pass it on.

### Go further

Store password hashes instead of passwords. Which kind of hash is right for passwords, and why not a fast one?

## Where next

Before you call it done:

- Read your code for `unwrap`, `expect` and indexing that input could reach.
- Write an integration test in `tests/` that starts a destination and your proxy on port 0, signs in and sends a megabyte through with a half-close.
- Point a browser or `ssh -o ProxyCommand` at it on your own machine and use it for a day.

Ideas beyond the tutorial: `UDP ASSOCIATE`, `BIND`, or a `ratatui` view of live sessions and their rates.
