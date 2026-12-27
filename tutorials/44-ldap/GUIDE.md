# 44. LDAP directory server: guide

Fourteen stages. Stages 1 and 2 are pure functions: names and filters. Stages 3 to 5 get the server talking. Stages 6 to 10 build the directory itself, stages 11 and 12 make it safe to keep, stage 13 writes the client and stage 14 finishes the program. Each adds one behavior and leaves you with a program that compiles and runs. The [specification](SPEC.md) is the authority; requirement ids such as **R14** refer to it.

## Setup

Create the project **outside** the Draugr repository:

```bash
cargo new yggdrasil
```

```bash
cd yggdrasil
```

Add these dependencies to `Cargo.toml`:

```toml
[dependencies]
anyhow = "1.0.105"
base64 = "0.23.1"
clap = { version = "4.6.10", features = ["derive", "env"] }
ctrlc = { version = "3.5.4", features = ["termination"] }
env_logger = "0.11.13"
getrandom = "0.4.4"
log = "0.4.35"
serde = { version = "1.0.230", features = ["derive"] }
sha1 = "0.11.0"
thiserror = "2.0.24"
toml = "1.2.3"
```

| Crate | Why |
|---|---|
| [`clap`](https://docs.rs/clap) | Command line parsing |
| [`thiserror`](https://docs.rs/thiserror), [`anyhow`](https://docs.rs/anyhow) | Library errors, and context in the binary |
| [`log`](https://docs.rs/log), [`env_logger`](https://docs.rs/env_logger) | Diagnostics on stderr |
| [`base64`](https://docs.rs/base64) | LDIF values and password hashes |
| [`sha1`](https://docs.rs/sha1), [`getrandom`](https://docs.rs/getrandom) | `{SSHA}` passwords (stage 12) |
| [`serde`](https://serde.rs), [`toml`](https://docs.rs/toml) | The configuration file (stage 14) |
| [`ctrlc`](https://docs.rs/ctrlc) | Running your code on Ctrl-C (stage 14) |

There is no LDAP or ASN.1 crate. That is what you are writing.

Aim for this shape. You do not need every file on day one.

```text
src/
  main.rs       parse arguments, set up logging, call the library, choose the exit code
  lib.rs        declares the modules
  dn.rs         distinguished names: parse, print, normalize
  ber.rs        tags, lengths, integers and strings
  filter.rs     the filter type: from text, to bytes, from bytes
  msg.rs        reading one message off a stream; building responses
  server.rs     listener, connections, the operations
  directory.rs  the tree: add, search, modify, rename, matching rules
  ldif.rs       reading and writing LDIF
  password.rs   {SSHA}
  client.rs     the search command
  config.rs     settings and precedence
```

To run the harness, stay in the Draugr repository and point it at your binary:

```bash
cargo run -p draugr-harness -- 44 --bin /path/to/yggdrasil/target/debug/yggdrasil --stage dn
```

`--stage` runs every stage up to and including the one named, so earlier work stays checked. Run `cargo build` in your project first.

Run these in your project as you go:

```bash
cargo fmt
```

```bash
cargo clippy --all-targets -- -D warnings
```

## Stage 1: Distinguished names (`dn`)

### Goal

`yggdrasil dn` prints the normalized form of a name, or rejects it (**R1**).

### Concepts

- **DN and RDN.** A path, leaf first. See [Names](SPEC.md#names).
- **Escaping.** A comma inside a value is not a separator.
- **Canonical form.** Everything later compares names, so decide once what "the same name" means. Keep two things apart: how a name is *printed* and how it is *compared*.

### Steps

1. Set up `clap` with a `dn` subcommand, a library that returns a `thiserror` error, and a binary that turns it into exit code 1.
2. Define types for a parsed name. One possible shape:

   ```rust,ignore
   pub struct Ava { pub kind: String, pub value: String }
   pub struct Rdn(pub Vec<Ava>);
   pub struct Dn(pub Vec<Rdn>);

   impl std::str::FromStr for Dn {
       type Err = DnError;
       fn from_str(text: &str) -> Result<Self, Self::Err> {
           todo!()
       }
   }
   ```

3. Parse in layers: cut into RDNs, then into pairs, then type and value. Each cut must skip escaped separators.
4. Unescape the value into bytes, and only then ask whether they are UTF-8.
5. Write printing (with escaping) and normalizing as two methods. Normalizing uses printing.

### Check

```bash
yggdrasil dn 'CN=Ada  Lovelace , OU=People,DC=Example,DC=com'
```

```text
cn=ada lovelace,ou=people,dc=example,dc=com
```

Run the harness with `--stage dn`.

### Hints

<details>
<summary>Hint 1</summary>

[`str::split`](https://doc.rust-lang.org/std/primitive.str.html#method.split) cannot know about backslashes. A small scanner that remembers "the previous byte started an escape" can, and it can return slices of the original string.
</details>

<details>
<summary>Hint 2</summary>

Trimming after unescaping would eat the space in `cn=a\ `. Think about what you need to remember while unescaping so that you know which trailing spaces are removable.
</details>

### Pitfalls

- `\2c` is one byte, but `\C4\8D` is one character made of two. Collect bytes, not `char`s.
- Slicing a `&str` at a byte offset inside a multi-byte character panics. Every separator here is ASCII, which tells you where slicing is safe.

### Go further

Write a property test by hand: for a list of awkward values, printing then parsing gives the value back.

## Stage 2: Search filters as bytes (`filter`)

### Goal

`yggdrasil filter` turns a filter string into its BER encoding (**R2**, **R3**).

### Concepts

- **Prefix notation and recursion.** The string syntax is under [Filter strings](SPEC.md#filter-strings), the bytes under [Filters](SPEC.md#filters).
- **Tag, length, value**, this time writing it. Lengths are only known once the contents exist.

### Steps

1. Define a `Filter` enum with one variant per shape in the [specification](SPEC.md#filters). It will serve three purposes: parsed from text now, decoded from bytes in stage 5, evaluated in stage 8. Keep values as `Vec<u8>`.
2. Write a recursive descent parser over bytes. Let each function return what it parsed *and* the input left over.
3. Write an encoder for one TLV, then the encoding of each variant on top of it.
4. Count the depth and refuse to go past 32.

### Check

```bash
yggdrasil filter '(|(sn=Jensen)(cn=Babs J*))'
```

```text
a1 1e a3 0c 04 02 73 6e 04 06 4a 65 6e 73 65 6e a4 0e 04 02 63 6e 30 08 80 06 42 61 62 73 20 4a
```

Run the harness with `--stage filter`.

### Hints

<details>
<summary>Hint 1</summary>

Decide the operator by looking at the last character *before* the `=`.
</details>

<details>
<summary>Hint 2</summary>

Split a value on raw `*` first and unescape the pieces afterwards. An escaped star is written `\2a`, so it holds no `*` to confuse you.
</details>

<details>
<summary>Hint 3</summary>

Encode children into a `Vec<u8>` first; then you know the length of the parent. No two passes and no patching.
</details>

### Pitfalls

- Recursing before checking the depth. A thousand `(!` will overflow a thread's stack.
- Long values need the long length form. Test a value of 200 bytes.

## Stage 3: Messages on a stream (`frame`)

### Goal

`yggdrasil serve` accepts connections, reads whole messages however they arrive, obeys Unbind, ignores Abandon and hangs up properly on garbage (**R4** to **R6**).

### Concepts

- **Framing** by a length prefix that itself has a variable length. See [Framing](SPEC.md#framing).
- **The envelope** and the **Notice of Disconnection**, under [Invalid messages](SPEC.md#invalid-messages).
- **One thread per connection**.

### Steps

1. Add `serve` with `--host`, `--port` and `--max-message`. Bind a [`TcpListener`](https://doc.rust-lang.org/std/net/struct.TcpListener.html), log `listening on ...`, and spawn a thread per connection.
2. Write a function that reads one message's contents from any [`BufRead`](https://doc.rust-lang.org/std/io/trait.BufRead.html) or `Read`: tag, first length byte, further length bytes, contents. It must report "clean end", "cut off" and "not BER" in ways you can tell apart.
3. Write a reader over a byte slice that hands out one TLV at a time. All decoding goes through it.
4. Decode the message ID and the operation tag. Handle `42` and `50`. Anything you cannot handle gets the notice.
5. Build the notice once, with your encoder.

### Check

Use `nc` with `printf` to send bytes, and `xxd` to see the reply:

```bash
printf '\x30\x80' | nc 127.0.0.1 1389 | xxd -p
```

The output starts `302402010078` and ends with the hex of `1.3.6.1.4.1.1466.20036`. Run the harness with `--stage frame`.

### Hints

<details>
<summary>Hint 1</summary>

[`read_exact`](https://doc.rust-lang.org/std/io/trait.Read.html#method.read_exact) copes with split delivery, but turns a clean close and a close in the middle into the same error. How can you treat the very first byte differently?
</details>

<details>
<summary>Hint 2</summary>

Check the length against the limit **before** `vec![0; len]`.
</details>

### Pitfalls

- Closing a socket that still has unread input can reset the connection and destroy the notice you just wrote. Shut down the write side with [`shutdown`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.shutdown) after writing.
- A panic in a connection thread silently drops that client. There should be nothing to panic on.

### Go further

Unit test the message reader with a `Read` implementation that returns one byte per call.

## Stage 4: Binding and Who am I (`bind`)

### Goal

Clients can authenticate as anonymous or as the root DN and ask who they are (**R7** to **R9**).

### Concepts

- **LDAPResult**, the shape of nearly every reply. See [Results](SPEC.md#results).
- **Connection state.** See [States](SPEC.md#states).
- **Controls** and criticality.

### Steps

1. Add `--suffix`, `--root-dn` and the `YGGDRASIL_ROOT_PASSWORD` variable.
2. Write one function that builds an LDAPResult for a given response tag and code. Every later operation uses it.
3. Make an enum for who the connection is, owned by the connection thread.
4. Decode BindRequest and follow the [Bind table](SPEC.md#bind) row by row. Compare the root DN by its normalized form.
5. Add the extended operation.
6. Decode the optional controls after the operation, for every request.

It helps to separate three steps: decode bytes into a `Request` enum, run it, encode the outcome. A decode failure then has exactly one consequence, the notice.

### Check

```bash
ldapwhoami -x -H ldap://127.0.0.1:1389 -D cn=admin,dc=example,dc=com -w secret
```

```text
dn:cn=admin,dc=example,dc=com
```

Without `-D` and `-w` it prints `anonymous`. Run the harness with `--stage bind`.

### Hints

<details>
<summary>Hint 1</summary>

The authentication choice is one TLV. Match on its tag: you do not need to understand what is inside a SASL bind to refuse it.
</details>

### Pitfalls

- A failed Bind leaves the connection anonymous, not as it was.
- A name with an empty password must not succeed.

## Stage 5: The root DSE (`rootdse`)

### Goal

A client can ask the server what it is (**R10**), which means decoding a whole SearchRequest and sending entries.

### Concepts

- **Search** request and responses. See [Search](SPEC.md#search) and [The root DSE](SPEC.md#the-root-dse).
- **Operational attributes**: present, but only when asked for.

### Steps

1. Decode SearchRequest, including the filter. Write the decoder as the mirror of your stage 2 encoder, with the same depth limit.
2. Check the numbers, then handle base `""` with scope base. Other bases can answer `noSuchObject` for now.
3. Represent an entry as a list of attributes, and write "encode a SearchResultEntry from an entry and a selection". The root DSE is just an entry you build on the spot.
4. You need a first piece of filter evaluation: present and equality are enough here.

### Check

```bash
ldapsearch -x -H ldap://127.0.0.1:1389 -LLL -b '' -s base '+'
```

```text
dn:
namingContexts: dc=example,dc=com
supportedExtension: 1.3.6.1.4.1.4203.1.11.3
supportedLDAPVersion: 3
vendorName: draugr

```

Run the harness with `--stage rootdse`.

### Hints

<details>
<summary>Hint 1</summary>

Unit test `decode(encode(f)) == f` for every filter shape; derive `PartialEq` and it is a few lines.
</details>

### Pitfalls

- `87` (present) is primitive: its contents are the attribute name itself, with no inner `04`.
- `not` wraps a whole filter TLV inside `a2`.

## Stage 6: Adding entries (`add`)

### Goal

The root can add entries and anyone can read one back with a base search (**R11**, **R12**).

### Concepts

- **The tree as a sorted map.** See [Tree order](SPEC.md#tree-order). What should the key be, so that an entry's descendants sit right after it?
- **Readers and writers.** Many connections search at once; one changes at a time.

### Steps

1. Make a `Directory` type that owns the entries in a [`BTreeMap`](https://doc.rust-lang.org/std/collections/struct.BTreeMap.html), with no knowledge of sockets or BER.
2. Share it with [`Arc`](https://doc.rust-lang.org/std/sync/struct.Arc.html) and [`RwLock`](https://doc.rust-lang.org/std/sync/struct.RwLock.html).
3. Implement Add with the checks in the order of [the table](SPEC.md#add). Return the result code as an error value; `matchedDN` travels with it.
4. Put the matching rules in one place: given an attribute name, how is a value normalized? Add needs it to find duplicates.
5. Extend search to a base-scope lookup, and build the printed name of an entry from its RDN and its ancestors'.
6. Add `--max-entries`.

### Check

Save this as `example.ldif`:

```text
dn: dc=example,dc=com
objectClass: domain
dc: example

dn: ou=people,dc=example,dc=com
objectClass: organizationalUnit

dn: uid=ada,ou=people,dc=example,dc=com
objectClass: inetOrgPerson
cn: Ada Lovelace
sn: Lovelace
uidNumber: 1000
mail: ada@example.com
```

```bash
ldapadd -x -H ldap://127.0.0.1:1389 -D cn=admin,dc=example,dc=com -w secret -f example.ldif
```

```text
adding new entry "dc=example,dc=com"

adding new entry "ou=people,dc=example,dc=com"

adding new entry "uid=ada,ou=people,dc=example,dc=com"

```

Run the harness with `--stage add`.

### Hints

<details>
<summary>Hint 1</summary>

A `Vec<String>` of normalized RDNs, **root first**, is an `Ord` key whose order is exactly the order the spec asks for.
</details>

<details>
<summary>Hint 2</summary>

Attributes keep their order and there are few of them per entry. A `Vec` searched linearly is fine, and simpler than a map.
</details>

### Pitfalls

- The suffix entry has no parent in your map, even if its name has two parts.
- Comparing keys as joined strings instead of lists: `a,x` and `a+b,x` stop sorting as a tree.

## Stage 7: Scopes, order and attributes (`search`)

### Goal

One-level and subtree searches, attribute selection, `typesOnly` and size limits (**R13**).

### Concepts

- **Range queries.** A subtree is a contiguous run of keys.
- **Not holding a lock while writing to a socket.** A slow client must not stop everyone else.

### Steps

1. Find the entries in scope with [`BTreeMap::range`](https://doc.rust-lang.org/std/collections/struct.BTreeMap.html#method.range).
2. Apply the attribute selection rules when you encode an entry.
3. Apply the smaller of the two limits, and add `--size-limit`.
4. Encode the matching entries while holding the read lock, release it, then write.

### Check

```bash
ldapsearch -x -H ldap://127.0.0.1:1389 -LLL -b dc=example,dc=com -s one 1.1
```

```text
dn: ou=people,dc=example,dc=com

```

Run the harness with `--stage search`.

### Hints

<details>
<summary>Hint 1</summary>

`range(base..)` followed by [`take_while`](https://doc.rust-lang.org/std/iter/trait.Iterator.html#method.take_while) on "starts with the base" gives the subtree. The scopes then differ only by key length.
</details>

<details>
<summary>Hint 2</summary>

To answer `sizeLimitExceeded` you must see one match *more* than you send.
</details>

### Pitfalls

- A [`BufWriter`](https://doc.rust-lang.org/std/io/struct.BufWriter.html) or one write per message are both fine; one write per field is not.

## Stage 8: Evaluating filters (`filters`)

### Goal

Every filter shape gives the right answer (**R14**).

### Concepts

- **Three-valued logic**: TRUE, FALSE, Undefined. See [Filters](SPEC.md#filters) and [Attributes and matching](SPEC.md#attributes-and-matching).
- **Matching rules** decide equality and order, not the bytes.

### Steps

1. Choose a type for the three values. `Option<bool>` works; an enum of your own reads better.
2. Write the combination rules for `and`, `or` and `not` first, with unit tests of their truth tables.
3. For an item: is the attribute name valid? Does the rule support this operation? Is the assertion well formed? Only then look at the entry's values.
4. Implement substrings by consuming the value from left to right.

### Check

```bash
ldapsearch -x -H ldap://127.0.0.1:1389 -LLL -b dc=example,dc=com '(&(uidNumber>=999)(cn=*love*))' cn
```

```text
dn: uid=ada,ou=people,dc=example,dc=com
cn: Ada Lovelace

```

Then try `'(!(uidNumber=abc))'`: it finds nothing. Run the harness with `--stage filters`.

### Hints

<details>
<summary>Hint 1</summary>

For `and`: one FALSE decides, whatever else there is. What decides `or`?
</details>

<details>
<summary>Hint 2</summary>

After matching a piece, continue the search in what is *after* it. Then pieces can never overlap, and the final piece is tested against what is left.
</details>

### Pitfalls

- Comparing numbers as text: `"200" > "1000"`.
- Treating a missing attribute as Undefined. It is FALSE, so its `not` is TRUE.

## Stage 9: Modify and Compare (`modify`)

### Goal

Entries change, all or nothing, and values can be tested without being read (**R15**, **R16**).

### Concepts

- **Atomicity.** Either every change in the request happens or none. See [Modify](SPEC.md#modify).

### Steps

1. Decode both requests.
2. Clone the entry, apply the changes to the clone one by one, run the checks on the final state, and only then put it back.
3. Compare reuses the matching rule from stage 8.

### Check

```bash
printf 'dn: uid=ada,ou=people,dc=example,dc=com\nchangetype: modify\nadd: title\ntitle: Countess\n' | ldapmodify -x -H ldap://127.0.0.1:1389 -D cn=admin,dc=example,dc=com -w secret
```

```text
modifying entry "uid=ada,ou=people,dc=example,dc=com"

```

```bash
ldapcompare -x -H ldap://127.0.0.1:1389 uid=ada,ou=people,dc=example,dc=com uid:ADA
```

```text
TRUE
```

Run the harness with `--stage modify`.

### Hints

<details>
<summary>Hint 1</summary>

The [`?`](https://doc.rust-lang.org/book/ch09-02-recoverable-errors-with-result.html) operator inside a function that works on a clone gives you "abandon everything" for free.
</details>

### Pitfalls

- `ldapcompare` exits with status 6 for TRUE. That is the result code, not a failure.
- An attribute emptied by a delete must disappear, not linger with no values.

## Stage 10: Delete and Modify DN (`rename`)

### Goal

Leaves can be deleted, and whole subtrees renamed and moved (**R17**, **R18**).

### Concepts

- **Re-keying.** Because a key contains all ancestors, moving an entry changes the key of everything below it. See [Modify DN](SPEC.md#modify-dn).

### Steps

1. Delete: does the entry have anything below it?
2. Modify DN: do every check in the table first, including the ones about descendants, without touching anything.
3. Then change the entry itself, and move the subtree to its new keys.

### Check

```bash
ldapmodrdn -x -H ldap://127.0.0.1:1389 -D cn=admin,dc=example,dc=com -w secret -r ou=people,dc=example,dc=com ou=crew
```

```bash
ldapsearch -x -H ldap://127.0.0.1:1389 -LLL -b dc=example,dc=com 1.1
```

```text
dn: dc=example,dc=com

dn: ou=crew,dc=example,dc=com

dn: uid=ada,ou=crew,dc=example,dc=com

```

Run the harness with `--stage rename`.

### Hints

<details>
<summary>Hint 1</summary>

Collect the old keys into a `Vec` first; you cannot change a map while iterating over it. Each new key is the new prefix followed by the old key's tail.
</details>

### Pitfalls

- Moving an entry under itself would detach the subtree from the tree.
- Renaming `cn=bob` to `cn=Bob` finds "an entry with that name": the entry itself.

## Stage 11: Saving the directory (`persist`)

### Goal

With `--data`, the directory survives a restart (**R19**).

### Concepts

- **LDIF**, the text form of a directory. See [LDIF](SPEC.md#ldif).
- **Atomic file replacement**: write a new file beside the old one, sync it, rename it over.

### Steps

1. Write the LDIF writer: entries to bytes, with the rule for when a value needs base64.
2. Read in two passes: join continuation lines and drop comments, then split into records.
3. Load each record through your existing Add, so that a file obeys the same rules as a client. Report the line number on failure.
4. Make every change follow one path: lock for writing, apply to a copy, save the copy, replace the original. If saving fails, answer `other` and keep the original.

### Check

Start the server with `--data directory.ldif`, run the `ldapadd` from stage 6, stop it, start it again and search. Then look at the file:

```bash
head -5 directory.ldif
```

```text
version: 1

dn: dc=example,dc=com
objectClass: domain
dc: example
```

Run the harness with `--stage persist`.

### Hints

<details>
<summary>Hint 1</summary>

[`std::fs::rename`](https://doc.rust-lang.org/std/fs/fn.rename.html) replaces the target on the same file system in one step. [`File::sync_all`](https://doc.rust-lang.org/std/fs/struct.File.html#method.sync_all) comes before it.
</details>

<details>
<summary>Hint 2</summary>

Cloning the whole directory sounds wasteful. You are about to write all of it to disk anyway.
</details>

### Pitfalls

- Answering success before the file is safe.
- A value with a trailing space, written plainly, is a value an editor will silently change.

### Go further

Instead of rewriting everything, append each change to a journal and replay it at start. What happens if the server dies halfway through a line?

## Stage 12: Passwords and access control (`access`)

### Goal

Users bind with their own passwords, stored as salted hashes, and nobody can learn another user's (**R20**, **R21**).

### Concepts

- **Salted hashing.** `{SSHA}` is the common LDAP form. SHA-1 is fast, which is bad for passwords; real deployments now prefer slow hashes such as Argon2.
- **Leaks through filters.** Hiding an attribute in results is not enough if `(userPassword=a*)` still answers.

### Steps

1. Add `passwd`, reading the password from stdin.
2. Verify both `{SSHA}` and plain values, and use it for the root password too.
3. Bind as a user: find the entry, try each `userPassword` value.
4. Decide, per entry, whether this connection may see the secret, and pass that decision to filter evaluation, attribute selection and Compare.
5. Add `--require-bind`.

### Check

```bash
echo secret | yggdrasil passwd --salt 0102030405060708
```

```text
{SSHA}lHFzXul4wnzRItssVcTnvXWRjNgBAgMEBQYHCA==
```

Run the harness with `--stage access`.

### Hints

<details>
<summary>Hint 1</summary>

The digest is 20 bytes; everything after it is the salt. [`split_at_checked`](https://doc.rust-lang.org/std/primitive.slice.html#method.split_at_checked) handles a value that is too short.
</details>

<details>
<summary>Hint 2</summary>

Compare digests by folding over all the bytes, not by stopping at the first difference.
</details>

<details>
<summary>Hint 3</summary>

If a filter item on a hidden attribute is Undefined, then neither it nor its `not` selects anything. That is why the logic has three values.
</details>

### Pitfalls

- Different answers for "no such user" and "wrong password" tell an attacker which names exist.
- Hashing is work. Do it without holding a write lock.

## Stage 13: The search client (`client`)

### Goal

`yggdrasil search` queries any LDAP server and prints LDIF (**R22**).

### Concepts

- **The other side of the same protocol.** Your decoder now faces a server you should not trust. See [What the client sends](SPEC.md#what-the-client-sends).

### Steps

1. Add the subcommand. Parse the filter with stage 2 before you connect.
2. Reuse the message reader and encoder.
3. Set one deadline for the whole exchange. Connect with [`connect_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.connect_timeout) and give each read the time that is left.
4. Print each entry as it arrives, with your LDIF writer.
5. Map failures to exit codes 1, 2 and 3.

### Check

With your server running and the data from stage 6:

```bash
yggdrasil search --base dc=example,dc=com '(uid=ada)' cn mail
```

```text
dn: uid=ada,ou=people,dc=example,dc=com
cn: Ada Lovelace
mail: ada@example.com

```

Run the harness with `--stage client`.

### Hints

<details>
<summary>Hint 1</summary>

[`ToSocketAddrs`](https://doc.rust-lang.org/std/net/trait.ToSocketAddrs.html) turns a host name and port into addresses. Try each.
</details>

<details>
<summary>Hint 2</summary>

A value holding an escape sequence must not reach the terminal raw. Your LDIF rule already takes care of it, if the client uses the same writer.
</details>

### Pitfalls

- [`println!`](https://doc.rust-lang.org/std/macro.println.html) panics when the output pipe closes. Use [`writeln!`](https://doc.rust-lang.org/std/macro.writeln.html) and handle the error.

## Stage 14: Settings, limits and shutdown (`production`)

### Goal

A configuration file, bounded connections, idle timeouts and a clean Ctrl-C (**R23**, **R24**).

### Concepts

- **Precedence** of flags, environment, file and defaults. See [Configuration](SPEC.md#configuration).
- **A deadline, not a timeout.** A read timeout restarts with every byte.
- **Waking blocked threads** at shutdown.

### Steps

1. Load TOML into structs with `Option` fields and [`deny_unknown_fields`](https://serde.rs/container-attrs.html#deny_unknown_fields), and combine the four sources in one place.
2. Count open connections and add `--max-connections`.
3. Add `--idle-timeout` as a deadline per message, and a write timeout.
4. On Ctrl-C, set a flag, stop accepting, wake the connection threads, let each send its notice, and join them.
5. Read through your code for `unwrap`, `expect` and indexing on input.

### Check

```bash
yggdrasil serve --idle-timeout 1 --port 1390
```

```bash
nc 127.0.0.1 1390 | xxd -p
```

After a second the notice arrives and `nc` sees the close. Run the harness with no `--stage` to check everything.

### Hints

<details>
<summary>Hint 1</summary>

`clap` can read environment variables itself, which gives you "flag beats environment". Then only the file and the default remain.
</details>

<details>
<summary>Hint 2</summary>

A thread blocked in `read` wakes if another handle to the same socket ([`try_clone`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.try_clone)) shuts down the read side. It can still write.
</details>

<details>
<summary>Hint 3</summary>

For `accept`, a [non-blocking listener](https://doc.rust-lang.org/std/net/struct.TcpListener.html#method.set_nonblocking) polled with a short sleep is simple and good enough. Check what mode the accepted sockets are in on your system.
</details>

### Pitfalls

- [`set_read_timeout`](https://doc.rust-lang.org/std/net/struct.TcpStream.html#method.set_read_timeout) rejects a zero duration.
- A connection that is removed from the count only on the happy path leaks a slot on every error.

### Go further

- The **paged results control** (RFC 2696), so that a client can read a large result in pieces.
- **StartTLS** with `rustls`.
- An **index** on attribute values, so that equality searches stop visiting every entry.
