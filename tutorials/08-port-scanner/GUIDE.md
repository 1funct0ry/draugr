# 08. Port scanner: guide

Seven stages. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R9** refer to it.

> **Only scan machines that are yours, or that you have written permission to test.** Keep to `127.0.0.1` while you build.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new pscan
```

```bash
cd pscan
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
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | The configuration file (stage 6) |
| [`ctrlc`](https://docs.rs/ctrlc) | Running your code on Ctrl-C (stage 7) |

There is no thread pool crate. Building one is the point.

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs     parse arguments, set up logging, call the library, print, choose the exit code
  lib.rs      declares the modules
  ports.rs    the port list; no I/O
  probe.rs    one attempt on one address: state and banner
  scan.rs     the workers, the queue and the results
  config.rs   the configuration file and precedence
```

Keep the package name `pscan`, so that the logs read as in the spec.

To run the harness, stay in the Draugr repository and point it at your binary:

```bash
cargo run -p draugr-harness -- 8 --bin /path/to/pscan/target/debug/pscan --stage probe
```

`--stage` runs every stage up to and including the one named, so earlier work stays checked. Run `cargo build` in your project first.

Run these in your project as you go, not only at the end:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

## Stage 1: Probe one port (`probe`)

### Goal

`pscan scan 127.0.0.1 --ports 8000` says whether port 8000 is open. With `--all` it also says when it is closed (**R1**, **R9**, **R13**, **R15**, **R16**).

### Concepts

- **The handshake is the test.** A connect call succeeds only after the other side has agreed ([the three segments](https://www.rfc-editor.org/rfc/rfc9293#section-3.5)). You do not need to send anything.
- **"Refused" is an answer.** For a client, a refused connection is a failure. For a scanner, it is a result. Read [`std::io::ErrorKind`](https://doc.rust-lang.org/std/io/enum.ErrorKind.html) and sort its variants into "tells me about the port" and "something is wrong here".

### Steps

1. Define the command line with `clap`'s derive API: a top-level struct with `--version` and `--help`, and a subcommand enum with `scan`, which takes a host, `--ports` (`-p`) and `--all`. For now `--ports` is a single number.
2. Turn on `env_logger` in `main`, at `info` when `RUST_LOG` is unset.
3. In the library, define an enum for the three states, and give it the text the output needs by implementing [`Display`](https://doc.rust-lang.org/std/fmt/trait.Display.html).
4. Write a function that takes one [`SocketAddr`](https://doc.rust-lang.org/std/net/enum.SocketAddr.html), tries to connect, and returns a state **or an error**.
5. In `main`, print the line to stdout with [`writeln!`](https://doc.rust-lang.org/std/macro.writeln.html), and handle what it returns.

### Check

Start something that listens:

```bash
nc -l 127.0.0.1 8000
```

and probe it from another terminal:

```console
$ pscan scan 127.0.0.1 --ports 8000
8000 open
```

`nc` exits, because its one connection has ended. Probe again:

```console
$ pscan scan 127.0.0.1 --ports 8000 --all
8000 closed
```

Then run the harness with `--stage probe`.

### Hints

<details>
<summary>Hint 1</summary>

The function has two ways to fail that are not the same thing: the port's answer, which belongs in the `Ok` value, and a problem of your own, which belongs in `Err`.
</details>

<details>
<summary>Hint 2</summary>

[`TcpStream::connect`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.connect) will do for this stage. Dropping the stream closes the connection.
</details>

### Pitfalls

- A wildcard arm that turns every error into `closed`.
- `println!`, which panics when stdout is closed.

### Go further

Watch the handshake and the reset with `sudo tcpdump -i lo0 -n tcp port 8000` (on Linux, `-i lo`) and match the flags to the spec.

## Stage 2: Port lists and ranges (`ports`)

### Goal

`--ports 443,80,8000-8010` scans them all, once each, in ascending order (**R2**, **R3**).

### Concepts

- **Parse, don't validate.** Turn the text into a collection that can only hold good values, once, at the edge of the program. Nothing later needs to check again.
- **A collection that sorts and removes duplicates for you** is in [`std::collections`](https://doc.rust-lang.org/std/collections/index.html).
- [`NonZeroU16`](https://doc.rust-lang.org/std/num/type.NonZeroU16.html) is a port number that cannot be 0, if you want the type to say so.

### Steps

1. In `ports.rs`, define a type for a parsed list and implement [`FromStr`](https://doc.rust-lang.org/std/str/trait.FromStr.html) for it, with an error type of your own that says which item was wrong.
2. `clap` can use your `FromStr` directly as the type of the argument. It then reports your error and exits with status 2.
3. Give `--ports` its default.
4. Scan the ports one after another and print each result.
5. Unit test the table in the spec, good rows and bad ones.

### Check

```console
$ pscan scan 127.0.0.1 --ports 9-11,9 --all
9 closed
10 closed
11 closed
```

A reversed range is a usage error:

```console
$ pscan scan 127.0.0.1 --ports 20-10
error: invalid value '20-10' for '--ports <PORTS>': range 20-10 is reversed

For more information, try '--help'.
```

The wording after the last colon is yours. Run the harness with `--stage ports`.

### Hints

<details>
<summary>Hint 1</summary>

[`split`](https://doc.rust-lang.org/std/primitive.str.html#method.split) on commas, then [`split_once`](https://doc.rust-lang.org/std/primitive.str.html#method.split_once) on the hyphen.
</details>

<details>
<summary>Hint 2</summary>

`u16`'s own parser accepts a leading `+`, which the grammar does not. Check what characters an item holds before you parse it.
</details>

### Pitfalls

- A loop up to 65535 whose counter is a `u16` and steps past the end. An [inclusive range](https://doc.rust-lang.org/std/ops/struct.RangeInclusive.html) does not have this problem.
- Silently skipping an empty item.

### Go further

Accept names for common groups, such as `web` for 80 and 443, from a table of your own.

## Stage 3: Timeouts and failures (`states`)

### Goal

A silent port is reported as `filtered` after `--timeout-ms`, an unknown host is an error, and the scan is announced and summed up on stderr (**R5** to **R11**, **R18**).

### Concepts

- **Silence.** A firewall that drops your `SYN` sends nothing back. Your system keeps resending it, for a minute or more. [`TcpStream::connect_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.connect_timeout) lets you give up when you choose.
- **Names and addresses.** `connect_timeout` takes a `SocketAddr`, not a host name, so you must resolve first, with [`ToSocketAddrs`](https://doc.rust-lang.org/std/net/trait.ToSocketAddrs.html). One name can give several addresses; the spec says which one to use. Do it once, not once per port.
- **Connecting to yourself.** Read [that section of the spec](SPEC.md#connecting-to-yourself). [`local_addr`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.local_addr) and [`peer_addr`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.peer_addr) let you notice.

### Steps

1. Add `--timeout-ms`, with its range enforced by `clap` (see `value_parser` ranges). Use a [`Duration`](https://doc.rust-lang.org/std/time/struct.Duration.html) from there on.
2. Resolve the host before the scan. Define a `thiserror` enum for the failures a scan can have, and carry the host or the address in each.
3. Switch to `connect_timeout` and map the remaining error kinds to states.
4. Apply the self-connection rule. Put the comparison in a small function of its own, so that you can unit test it.
5. Log the two messages of **R18**.

### Check

```console
$ pscan scan no-such-host.invalid --ports 80
error: cannot resolve no-such-host.invalid: failed to lookup address information: ...
```

Your log lines and wording will differ. To see `filtered`, you need a port that stays silent; the harness makes one for you. Run it with `--stage states`.

### Hints

<details>
<summary>Hint 1</summary>

To resolve a name without caring about the port, pair it with port 0 and set the real port on each `SocketAddr` later with [`set_port`](https://doc.rust-lang.org/std/net/enum.SocketAddr.html#method.set_port).
</details>

<details>
<summary>Hint 2</summary>

`ErrorKind` has separate variants for an unreachable host and an unreachable network. A timed-out `connect_timeout` is `TimedOut`.
</details>

### Pitfalls

- Using `(host, port)` inside the loop, which asks the resolver for every port.
- Taking the first address of `localhost` to be `127.0.0.1`. It is often `::1`.

### Go further

Add `--ipv6`, to prefer IPv6 addresses, and scan `::1`.

## Stage 4: Scan many ports at once (`pool`)

### Goal

Up to `--workers` ports are scanned at the same time, and the output is as before (**R3**, **R11**, **R12**).

### Concepts

A scanner spends almost all its time waiting, so threads help far beyond the number of cores. But one thread per port means 65,535 threads and as many open files. A **pool** is a fixed number of workers that each take a job, do it, and come back for another.

- **Handing out work.** Workers need to share one source of ports, each port going to exactly one of them. [`std::sync::mpsc`](https://doc.rust-lang.org/std/sync/mpsc/index.html) gives you a channel with many senders and **one** receiver. Think about how several workers can take turns with that one receiver, or what else they could share: [`Mutex`](https://doc.rust-lang.org/std/sync/struct.Mutex.html), [`atomic`](https://doc.rust-lang.org/std/sync/atomic/index.html).
- **Getting results back.** A second channel carries results the other way. It ends by itself when the last sender is dropped.
- **Borrowing in threads.** [`std::thread::scope`](https://doc.rust-lang.org/std/thread/fn.scope.html) lets workers borrow from the function that starts them, so you may not need [`Arc`](https://doc.rust-lang.org/std/sync/struct.Arc.html).

Here is a scoped pair of threads reporting over a channel, in another setting:

```rust
use std::sync::mpsc;
use std::thread;

fn main() {
    let shelves = [vec!["atlas", "bible"], vec!["codex"]];
    let (found, books) = mpsc::channel();
    thread::scope(|scope| {
        for shelf in &shelves {
            let found = found.clone();
            scope.spawn(move || {
                for book in shelf {
                    found.send(book.len()).ok();
                }
            });
        }
        drop(found);
        println!("{} letters in all", books.iter().sum::<usize>());
    });
}
```

### Steps

1. Add `--workers` with its range.
2. In `scan.rs`, start the workers: no more than there are ports.
3. Give them the ports, and have each send back the port with its result.
4. Collect the results, put them in order, and return them.
5. Make an error from any worker end the scan (**R11**): the others should stop taking ports.

### Check

```console
$ pscan scan 127.0.0.1 --ports 1-20000 --workers 100
[... INFO ...] scanning 127.0.0.1 (127.0.0.1): 20000 ports
[... INFO ...] scan finished: 1 open, 19999 closed, 0 filtered
5432 open
```

What is open depends on your machine. Now give it more workers than your system allows open files:

```console
$ (ulimit -n 64; pscan scan 127.0.0.1 --ports 1-20000 --workers 1000)
[... INFO ...] scanning 127.0.0.1 (127.0.0.1): 20000 ports
error: cannot scan 127.0.0.1:136: Too many open files (os error 24)
```

The port named will vary, and a lucky run may finish. What it must **not** do is report ports as closed that it never managed to try. Run the harness with `--stage pool`.

### Hints

<details>
<summary>Hint 1</summary>

The simplest queue needs no channel: the list of ports is fixed before the workers start, so they only need to agree on how far along it they are.
</details>

<details>
<summary>Hint 2</summary>

If you do use a channel as the queue, look at how long the lock on the receiver is held. Held during a connect, it lets only one worker work at a time.
</details>

<details>
<summary>Hint 3</summary>

A loop over a receiver ends only when every sender is gone, including the one your main thread made the clones from.
</details>

### Pitfalls

- A scan that hangs at the end, because a sender is still alive.
- Printing from the workers, which gives output in a random order.
- `unwrap` on a `lock` or `send`. Decide what a failure means and handle it.

### Go further

Measure a scan of 65,535 ports with 1, 10, 100 and 1000 workers. Explain the shape of the curve.

## Stage 5: Read the banner (`banner`)

### Goal

With `--banner`, an open port's line includes what the service said first (**R14**, **R19** to **R21**).

### Concepts

- **Who speaks first.** Mail and FTP servers greet you. A web server waits. Silence after connecting is normal.
- **A deadline for the whole banner.** [`set_read_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.set_read_timeout) limits one `read`. A server that sends a byte now and then would keep you for ever.
- **Untrusted output.** These bytes come from a stranger and are going to your terminal.

### Steps

1. Add `--banner` and `--banner-timeout-ms`.
2. In `probe.rs`, after a successful connect, read into a buffer of fixed size until one of the four boundaries in [Framing](SPEC.md#framing).
3. Write a separate function from those bytes to the printable banner, and unit test it.
4. Add the banner to your result type and to the output line.

### Check

```bash
printf '220 ready\r\n' | nc -l 127.0.0.1 2525
```

```console
$ pscan scan 127.0.0.1 --ports 2525 --banner
2525 open 220 ready
```

Then run the harness with `--stage banner`.

### Hints

<details>
<summary>Hint 1</summary>

Before each `read`, work out how much time is left until the deadline, using [`Instant`](https://doc.rust-lang.org/std/time/struct.Instant.html). Setting a timeout of zero is an error, so "nothing left" must end the loop first.
</details>

<details>
<summary>Hint 2</summary>

Reading into what is left of a 256-byte array bounds both the memory and the banner, with no extra counting.
</details>

### Pitfalls

- Waiting for a line feed that never comes, and then throwing away what did arrive.
- Letting a read error turn an open port into a failed scan.
- Using `read_line`, which has no limit.

### Go further

Some services answer only when asked. Add a flag that sends `\r\n` after a short silence, and think about why the spec leaves it out.

## Stage 6: Configuration file and environment (`config`)

### Goal

Every setting can come from a file or the environment, with flags winning (**R4**, **R5**).

### Concepts

**Precedence** is easiest when each source produces the same kind of thing, a set of values that may each be absent, and you combine them with [`Option::or`](https://doc.rust-lang.org/std/option/enum.Option.html#method.or) before applying defaults.

### Steps

1. Add `--config`, and `env = "..."` on the arguments that have a variable. `clap` then gives you flag-over-environment for free.
2. Remove the `clap` defaults, so that you can tell "not given" from "given the default value". Say what the defaults are in the help text.
3. In `config.rs`, deserialize the file with [`#[serde(deny_unknown_fields)]`](https://serde.rs/container-attrs.html#deny_unknown_fields) on every struct.
4. Validate the file's values by the same rules as the flags, including the port list.
5. Merge into one struct of settings with no `Option` left, and hand that to the library.

### Check

```toml
# pscan.toml
[scan]
ports = "8000-8010"
all = true
```

```bash
pscan scan 127.0.0.1 --config pscan.toml
```

```bash
PSCAN_PORTS=22 pscan scan 127.0.0.1 --config pscan.toml
```

The first prints eleven lines, the second one. Run the harness with `--stage config`.

### Hints

<details>
<summary>Hint 1</summary>

[`#[serde(try_from = "String")]`](https://serde.rs/container-attrs.html#try_from) lets your port list type be a field of the file struct.
</details>

<details>
<summary>Hint 2</summary>

The [`NonZeroU16`](https://doc.rust-lang.org/std/num/type.NonZeroU16.html) family and a `range` check after deserializing cover the numbers. An exit status of 2 means telling configuration errors apart from scan errors in `main`.
</details>

### Pitfalls

- A file value that is only checked when nothing overrides it.
- A `bool` flag that overrides the file's `true` with its own absent `false`.

### Go further

Print the settings in effect with `--show-config`, saying where each came from.

## Stage 7: Stop cleanly on Ctrl-C (`shutdown`)

### Goal

Ctrl-C during a long scan stops it and shows what was found so far (**R22**).

### Concepts

- By default, Ctrl-C kills the process and your results with it. [`ctrlc`](https://docs.rs/ctrlc) runs a function of yours instead.
- A blocked `connect_timeout` cannot be interrupted from another thread. It does not need to be: it is bounded. What you can control is whether a worker starts **another**.
- **A shared flag** is an [`AtomicBool`](https://doc.rust-lang.org/std/sync/atomic/struct.AtomicBool.html).

### Steps

1. Create the flag, and install the handler **before** the scan is announced.
2. Pass the flag to the scan. Workers check it before taking a port.
3. Have the scan tell you how many ports were done. Whether Ctrl-C was pressed is a separate question: it may arrive when every port has already been started.
4. In `main`, print the results as usual, then log the message of **R22** and return status 130.

### Check

```console
$ pscan scan 127.0.0.1 --ports 1-65535 --workers 1
[... INFO ...] scanning 127.0.0.1 (127.0.0.1): 65535 ports
^C[... INFO ...] interrupted: 31542 of 65535 ports scanned
```

The count depends on when you press. A fast machine may finish first; scan several times if you need to. Run the harness with `--stage shutdown`.

### Hints

<details>
<summary>Hint 1</summary>

If stage 4 already stops the workers after an error, this is the same mechanism with a second reason to use it.
</details>

### Pitfalls

- Calling `std::process::exit` from the handler, which loses the results.
- Counting ports that were never attempted as `closed`.

### Go further

For a long scan, show progress on stderr: ports done, rate and time left. Keep stdout as it is, and draw nothing when stderr is not a terminal ([`IsTerminal`](https://doc.rust-lang.org/std/io/trait.IsTerminal.html)).

## Finishing

Your program is done when:

- `cargo run -p draugr-harness -- 8 --bin <path>` passes every stage.
- You have unit tests for the port list, the error-to-state mapping, the banner cleaning and the self-connection rule.
- You have an integration test that scans a `TcpListener` bound to port 0. Read about [integration tests](https://doc.rust-lang.org/book/ch11-03-test-organization.html#integration-tests).
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
- There is no `unwrap` or `expect` outside tests.
- `pscan scan --help` tells a new user everything the flags do, and the defaults.
