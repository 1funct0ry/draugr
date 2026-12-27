# 46. Git clone client: specification

## Scope

You build one program, `sprig`, that copies a **Git** repository from a server, so completely that real `git` accepts the result: `git fsck` finds nothing wrong, `git log` shows the history and `git status` says the working tree is clean.

`sprig` can:

- create an empty repository, and store and read single objects (`init`, `hash-object`, `cat-file`),
- unpack a **packfile**, the format Git uses to move many objects at once (`unpack`),
- list what a server has (`ls-remote`),
- clone it (`clone`).

It speaks Git's **pack protocol**, version 0, over the `git://` transport on TCP, and writes the on-disk formats Git documents:

| Topic | Git documentation |
|---|---|
| Packet lines | [gitprotocol-common](https://git-scm.com/docs/gitprotocol-common) |
| Ref advertisement, wants, side-band | [gitprotocol-pack](https://git-scm.com/docs/gitprotocol-pack), [gitprotocol-capabilities](https://git-scm.com/docs/gitprotocol-capabilities) |
| Packfiles and deltas | [gitformat-pack](https://git-scm.com/docs/gitformat-pack) |
| The index | [gitformat-index](https://git-scm.com/docs/gitformat-index) |
| Loose objects | [gitformat-loose](https://git-scm.com/docs/gitformat-loose) |

You do not need to open any of them to do the tutorial.

**Left out:**

- **Fetch, pull, push** and commit. `sprig` clones; `git` can do the rest afterwards.
- **SSH and HTTP transports**, so also authentication and encryption.
- **Protocol version 2.** Every Git server still speaks version 0 when the client does not ask for more.
- **Shallow and partial clones**, thin packs, `multi_ack` negotiation (a clone has nothing to negotiate).
- **Pack index files** (`.idx`). `sprig` explodes the pack into loose objects, which `git` reads just as well. `git gc` packs them again.
- **SHA-256** repositories, and SHA-1 collision detection, which real Git has.
- **Submodule contents**, `.gitattributes`, line ending conversion, reflogs, `packed-refs`.
- **Windows** file systems.

Where this document is stricter than Git, or chooses where Git leaves room, the rule is this tutorial's own.

> `git://` has no authentication and no encryption. Anyone on the path can change what you receive. Use it on your own machine or a network you trust. A server you clone from is a **stranger**: it chooses file names that you will write to your disk.

## Command line

```text
sprig init [DIR]
sprig hash-object [-w] [-t <TYPE>] <FILE>
sprig cat-file (-t | -s | -p) <OID>
sprig unpack <PACKFILE>
sprig ls-remote <URL>
sprig clone [--quiet] <URL> [DIR]
sprig --help | --version

flags for every command:
  [--timeout-ms <MS>] [--max-pack-bytes <BYTES>] [--max-object-bytes <BYTES>] [--config <FILE>]
```

The flags for every command may come before or after the command name. `hash-object -w`, `cat-file` and `unpack` work on the repository in the **current directory**, that is, on `./.git`. They do not search parent directories.

| Flag | Environment variable | Default | Allowed | Meaning |
|---|---|---|---|---|
| `--timeout-ms` | `SPRIG_TIMEOUT_MS` | `30000` | 100 to 600000 | Longest wait to connect, and for any one read or write |
| `--max-pack-bytes` | `SPRIG_MAX_PACK_BYTES` | `536870912` | 32 to 4294967295 | Largest pack accepted from a server |
| `--max-object-bytes` | `SPRIG_MAX_OBJECT_BYTES` | `67108864` | 1 to 4294967295 | Largest object, or delta, held in memory |
| `--config` | `SPRIG_CONFIG` | none | a path | TOML file, see below |

`TYPE` is `blob` (the default), `tree`, `commit` or `tag`. `OID` is an **object id**: 40 hexadecimal digits, either case.

`SPRIG_LOG` sets the log level (`error`, `warn`, `info`, `debug`). Logs and messages go to stderr; only data goes to stdout.

### URLs

```text
git://<host>[:<port>]<path>
```

- `host` is a host name or IPv4 address. IPv6 literals are left out.
- `port` is 1 to 65535 and defaults to 9418.
- `path` starts with `/`.
- The whole URL holds no space, control character, `"`, `\`, `#` or `;`, so that it can be written to a configuration file as it is.

Anything else is a usage error.

## Configuration

```toml
timeout_ms = 30000
max_pack_bytes = 536870912
max_object_bytes = 67108864
```

Every key is optional. An unknown key, a value outside its range, a file that is not TOML or a file that cannot be read is an error: exit 1, with a message containing `config`.

Precedence, highest first: **flag, environment variable, file, default**.

## Objects

Git stores four kinds of **object**. Each has a type, a length and contents.

| Type | Contents |
|---|---|
| `blob` | the bytes of one file, nothing else |
| `tree` | one directory: names, modes and object ids |
| `commit` | a tree, parent commits, author, committer, message |
| `tag` | an annotated tag: the object it names, a tagger, a message |

### Object ids

The id of an object is the **SHA-1** of a header followed by the contents:

```text
<type> SP <length in decimal> NUL <contents>
```

The blob holding `hello\n` is the eleven bytes `blob 6\0hello\n`, and its id is `ce013625030ba8dba906f756967f9e9ca394464a`.

### Loose objects

An object stored by itself is called **loose**. Its file is the header and contents above, compressed as one **zlib** stream ([RFC 1950](https://www.rfc-editor.org/rfc/rfc1950)), at:

```text
.git/objects/<first 2 digits of the id>/<other 38 digits>
```

Digits are lower case. Any compression level is correct; the id does not depend on it.

### Trees

The contents of a tree are entries laid end to end, with nothing between them:

```text
<mode, octal ASCII> SP <name bytes> NUL <20 bytes: the id, raw, not hex>
```

| Mode | Meaning |
|---|---|
| `100644` | file |
| `100755` | executable file |
| `120000` | symbolic link; the blob holds the target |
| `40000` | directory, the id names a tree (no leading zero) |
| `160000` | submodule, the id names a commit in another repository |

`100664`, found in old repositories, means the same as `100644`. Any other mode is corrupt. A name is any bytes without NUL; it need not be UTF-8.

A tree with `README.md`, the link `link`, the script `run.sh` and the directory `src`, 133 bytes:

```text
31 30 30 36 34 34 20 52 45 41 44 4d 45 2e 6d 64 00        "100644 README.md\0"
fc 72 a5 c1 09 4e 20 3e ef cd 1c 71 0f 06 09 57 eb bb aa c4
31 32 30 30 30 30 20 6c 69 6e 6b 00                       "120000 link\0"
42 06 1c 01 a1 c7 00 97 d1 e4 57 9f 29 a5 ad f4 0a bd ec 95
31 30 30 37 35 35 20 72 75 6e 2e 73 68 00                 "100755 run.sh\0"
41 63 03 6e fa 65 bd 4a 46 9e 75 22 67 49 8f 01 ea 36 a5 5c
34 30 30 30 30 20 73 72 63 00                             "40000 src\0"
16 d2 54 49 8a ff ba d1 bf 1b 30 9e e0 ec 53 7d b1 a3 f7 89
```

### Commits and tags

Both are text. You need only the first line of a commit, `tree <id>`, to check files out. Everything else is stored and printed untouched.

```text
tree 439473af181748634f7657f8e08b0fd5e3353f32
author Ada <ada@example.org> 1700000000 +0000
committer Ada <ada@example.org> 1700000000 +0000

first
```

## Protocol

### Overview

The **client** (`sprig`) connects over TCP, by default to port 9418, and speaks first. The server is `git daemon` or anything that behaves like it.

```text
client                                   server
  |  request: upload-pack, path, host      |
  |--------------------------------------->|
  |        ref advertisement, flush        |
  |<---------------------------------------|
  |  ls-remote: flush, then close          |
  |  clone: want ..., flush, done          |
  |--------------------------------------->|
  |             NAK, then the pack         |
  |<---------------------------------------|
  |              both close                |
```

"Upload-pack" is named from the server's side: the server uploads a pack to you.

### Packet lines

Almost everything is sent as **packet lines** (pkt-lines):

```text
<length: 4 hex digits> <payload: length - 4 bytes>
```

The length counts its own four bytes. `0006a\n` carries the two bytes `a\n`. Hex digits are lower case when you send, either case when you read.

`0000` is the **flush packet**. It carries nothing and ends a section. It is not the same as an empty payload (`0004`), which you never send and, if you receive one, ignore.

The longest packet is 65520 (`fff0`). A length of `0001`, `0002`, `0003` or more than 65520, or one that is not four hex digits, is a protocol error. So is a connection that ends inside a packet, or ends where another packet was due.

A text payload usually ends in one `\n`. Remove it if it is there; do not require it.

A packet `ERR <text>` may arrive wherever a packet is due before the pack. Report it: a message containing `remote error` and the text, exit 1.

### The request

One packet, sent as soon as the connection opens:

```text
git-upload-pack <path> NUL host=<host>[:<port>] NUL
```

`<path>` and `<host>[:<port>]` are copied from the URL, so `:<port>` appears only if the URL has it. No `\n`. For `git://127.0.0.1:9418/demo.git`:

```text
C: 0032git-upload-pack /demo.git\0host=127.0.0.1:9418\0
```

### The ref advertisement

The server answers with one packet for each **ref** (a name for an object id), then a flush:

```text
<oid> SP <ref name>
```

The first packet also carries, after a NUL, the server's **capabilities**, separated by spaces:

```text
S: 00c00fb7ad49916e12c413a4fa3fbe852f5e42f730e6 HEAD\0multi_ack thin-pack side-band side-band-64k ofs-delta no-progress include-tag symref=HEAD:refs/heads/main object-format=sha1 agent=git/2.50.1\n
S: 0040c9b3d6cae653a8a57706e3876ddd29a1da66162c refs/heads/feature\n
S: 003d0fb7ad49916e12c413a4fa3fbe852f5e42f730e6 refs/heads/main\n
S: 003aeb14c36563ba3b6111b39ea1a61bf1868fc0691a refs/tags/v1\n
S: 003d0fb7ad49916e12c413a4fa3fbe852f5e42f730e6 refs/tags/v1^{}\n
S: 0000
```

- A server may first send one packet `version 1`. Skip it.
- A name ending in `^{}` is not a ref. It says which object the annotated tag on the line before points to.
- An **empty repository** sends one line with an id of forty zeros and the name `capabilities^{}`, so that the capabilities have somewhere to go. There are no refs.

The capabilities that matter here:

| Capability | Meaning |
|---|---|
| `side-band-64k` | The server can send the pack inside packet lines, mixed with progress and errors |
| `ofs-delta` | The server may encode a delta's base as a distance back in the pack |
| `agent=<text>` | The server's software version |
| `symref=HEAD:<ref>` | `HEAD` is a symbolic ref to `<ref>`: the default branch |
| `object-format=<name>` | Hash in use. Anything but `sha1` is an error containing `unsupported` |

Ignore every other capability.

#### Ref names

Ref names become file paths on your disk, so check each one. After removing one `^{}` from the end, a name must be `HEAD`, or all of:

- it starts with `refs/`,
- no component (the text between `/`) is empty, starts with `.` or ends with `.lock`,
- it does not contain `..` or `@{`, and does not end with `.` or `/`,
- it holds no byte below `0x21`, no `0x7F`, and none of `~ ^ : ? * [ \ "`.

`capabilities^{}` with the zero id is allowed as described above. Anything else is an error containing `bad ref name`, and nothing is printed or written. A line that is not 40 hex digits, a space and a name is a protocol error.

### `ls-remote`

After the flush that ends the advertisement, `ls-remote` sends one flush packet, meaning "I want nothing", closes, and prints every ref in the order received:

```text
<oid> TAB <name>
```

`^{}` lines are printed too. An empty repository prints nothing and succeeds.

### Wants

`clone` asks for every distinct id named by `HEAD`, a `refs/heads/` ref or a `refs/tags/` ref (not the `^{}` lines), in the order first seen. Other refs are ignored.

```text
want SP <oid> [SP <capability> ...] \n     first want
want SP <oid> \n                           every other want
0000
done\n
```

The first want lists the capabilities you choose, **only those the server advertised**, in this order:

1. `side-band-64k`
2. `ofs-delta`
3. `agent=sprig/1.0`, if the server sent any `agent=`

With none of them, the first want is just the id.

```text
C: 005awant 0fb7ad49916e12c413a4fa3fbe852f5e42f730e6 side-band-64k ofs-delta agent=sprig/1.0\n
C: 0032want c9b3d6cae653a8a57706e3876ddd29a1da66162c\n
C: 0032want eb14c36563ba3b6111b39ea1a61bf1868fc0691a\n
C: 0000
C: 0009done\n
```

A real clone lets the two sides find common commits before `done`. You have none, so you send `done` at once.

### The response

The server sends the packet `NAK\n` ("we share nothing"), then the pack. Any other first packet, except `ERR`, is a protocol error.

**With `side-band-64k`**, the pack is cut into packets. The first payload byte is the **channel**:

| Channel | The rest of the payload is | What you do |
|---|---|---|
| 1 | pack data | append it to the pack |
| 2 | progress text | print it to stderr, unless `--quiet` |
| 3 | a fatal error message | fail with `remote error` and the text |

Any other channel, or a packet with no channel byte, is a protocol error. A flush ends the data. Channel 1 pieces can be any size and split the pack anywhere.

```text
S: 0008NAK\n
S: 0024\x02Enumerating objects: 11, done.\n
S: ....\x01PACK\0\0\0\x02\0\0\0\x0b...
S: 0000
```

**Without it**, the raw bytes of the pack follow `NAK\n` directly, not in packets, and end when the server closes the connection.

Text from the server can hold terminal escape sequences. Before printing progress or an error, replace every byte below `0x20` other than `\n` and `\r`, and `0x7F`, with `?`. Put `remote: ` at the start of each line of progress; `\r` also ends a line.

### Timing

`--timeout-ms` limits the connection attempt and each single read and write. A transfer that keeps moving may take any length of time. A timeout is an error containing `timed out`. There are no retries.

## The pack format

```text
+------+-------------+-------------+---------+-----+---------+-----------------+
| PACK | version (4) | objects (4) | entry 1 | ... | entry n | SHA-1 (20 bytes)|
+------+-------------+-------------+---------+-----+---------+-----------------+
```

| Offset | Size | Field | Value |
|---|---|---|---|
| 0 | 4 | signature | the ASCII bytes `PACK` |
| 4 | 4 | version | big-endian, 2 or 3 |
| 8 | 4 | object count | big-endian |
| 12 | | entries | exactly *count* of them |
| end - 20 | 20 | checksum | SHA-1 of every byte before it |

### Entry header

Each entry starts with its type and size, in one or more bytes:

```text
first byte:   M t t t s s s s     M: more size bytes follow
next bytes:   M s s s s s s s     t: type       s: size bits
```

The first byte holds the **lowest** 4 bits of the size. Each following byte holds the next 7 bits, above those already read.

| Type | Meaning | After the header comes |
|---|---|---|
| 1 | commit | zlib data |
| 2 | tree | zlib data |
| 3 | blob | zlib data |
| 4 | tag | zlib data |
| 6 | offset delta | the distance to the base, then zlib data |
| 7 | ref delta | the base's 20 byte id, then zlib data |
| 0, 5 | invalid | |

The size is that of the data **after inflating**. For a delta it is the size of the delta instructions, not of the object they build.

Examples: a blob of 29 bytes is `bd 01`; a blob of 3000 bytes is `b8 bb 01`.

The pack does not say how long the compressed data is. The next entry starts where the zlib stream ends.

### Offset delta: the distance

The distance counts back from the first header byte of this entry to the first header byte of the base. It is written **most significant first**, 7 bits to a byte, top bit meaning "more follows", with a twist: each continuation adds one, so that no number has two spellings.

A single byte with the top bit clear is simply the number. With more bytes, the value built so far is raised by one each time, before it moves up 7 bits to make room for the next byte's low 7 bits.

`1f` is 31. `80 00` is 128. `81 2c` is 300.

A distance that does not land exactly on the start of an earlier entry is an error.

### Ref delta: the base

The base is any object with that id: earlier in the pack, **later** in the pack, or already in the repository. It may itself be a delta. If it is found nowhere, fail with a message containing `missing base`.

### Delta instructions

The inflated data of a delta is:

```text
<base size> <result size> <instruction> <instruction> ...
```

Both sizes are little-endian base 128: 7 bits to a byte, **low bits first**, top bit meaning more follows. Note that this is neither of the two encodings above.

Each instruction starts with one byte:

**Copy** from the base (top bit set):

```text
1 s3 s2 s1 o4 o3 o2 o1    then the offset bytes, then the size bytes
```

The four `o` bits say which offset bytes follow, the three `s` bits which size bytes; lowest first. A byte that is absent is zero and **keeps its place**: with only `o1` and `o3` set, the two bytes are bits 0 to 7 and 16 to 23. A size of zero means **65536**.

**Insert** new bytes (top bit clear, value 1 to 127): that many literal bytes follow, and are appended to the result.

The byte `0x00` is reserved and is an error.

The result has the type of its base. The base size must equal the base's length, every copy must lie inside the base, and the result must have exactly the stated size.

### Annotated example

A pack of two objects, 83 bytes: a blob, and a second blob stored as a delta on it.

```text
00  50 41 43 4b                        "PACK"
04  00 00 00 02                        version 2
08  00 00 00 02                        2 objects
0c  bd 01                              blob, size 13 + (1 << 4) = 29
0e  78 da cb c9 cc 4b 55 c8 cf 4b      zlib stream, 29 bytes, inflating to
    e5 ca 01 31 4a ca f3 a1 8c 8c      "line one\nline two\nline three\n"
    a2 d4 54 2e 00 9b df 0a 2b
2b  6a                                 offset delta, size 10
2c  1f                                 base is 31 bytes back: 0x2b - 31 = 0x0c
2d  78 da 93 95 9e c0 c7 64 c4 35      zlib stream, inflating to the 10 bytes below
    51 88 1b 00 0a 11 01 c3
3f  40 83 86 6c b6 99 39 8c e2 c7      SHA-1 of bytes 0x00 to 0x3e
    59 b4 c6 27 6a 31 33 b6 96 6f
```

The delta, inflated:

```text
1d                  base size 29
1b                  result size 27
90 0e               copy: offset absent (0), size byte 1 = 14   "line one\nline "
02 32 0a            insert 2 bytes                              "2\n"
91 12 0b            copy: offset 18, size 11                    "line three\n"
```

Result: `line one\nline 2\nline three\n`, blob `66d7f366884e472636eac412840c3a09403e9fa1`.

## Commands

### `init`

Creates `DIR/.git` (`DIR` defaults to `.`, and is created if needed) holding:

- `HEAD`: `ref: refs/heads/main\n`
- `config`, exactly (the indented lines start with one tab):

  ```ini
  [core]
  	repositoryformatversion = 0
  	filemode = true
  	bare = false
  	logallrefupdates = true
  ```

- empty directories `objects/`, `refs/heads/` and `refs/tags/`.

Prints nothing on stdout. If `DIR/.git` exists, fails with `already exists` and changes nothing.

### `hash-object` and `cat-file`

`hash-object` prints the id that the file's bytes would have as an object of the given type, and a `\n`. With `-w` it also stores the loose object, unless it is already there. It does not check that the bytes make sense for the type. Without `-w` it needs no repository.

`cat-file -t` prints the type, `-s` the length of the contents, each with `\n`. `-p` prints:

- for a blob, commit or tag: the contents, byte for byte, with nothing added,
- for a tree: one line per entry, `<mode> <type> <oid> TAB <name>\n`, with the mode padded on the left with `0` to six digits, the type `tree`, `commit` (mode 160000) or `blob`, and every name byte below `0x20`, and `0x7F`, written as `\x` and two hex digits.

```console
$ sprig cat-file -p 439473af181748634f7657f8e08b0fd5e3353f32
100644 blob fc72a5c1094e203eefcd1c710f060957ebbbaac4	README.md
120000 blob 42061c01a1c70097d1e4579f29a5adf40abdec95	link
100755 blob 4163036efa65bd4a469e752267498f01ea36a55c	run.sh
040000 tree 16d254498affbad1bf1b309ee0ec537db1a3f789	src
```

When an object is read it is checked: it inflates, the header is well formed, the length matches and the SHA-1 is the id. A failure, or a tree that does not parse, is `corrupt object`. An object that is not there is `no such object`. Without `./.git`, fail with `not a repository`.

### `unpack`

Reads a pack from a file and stores every object in `./.git` as a loose object. Prints one line per entry, in pack order, giving the **result** of a delta:

```text
<oid> SP <type> SP <size>
```

The signature, version and checksum of the whole file are verified **before anything is stored**. The count must match the entries exactly, with only the checksum after the last. Errors in the pack contain `bad pack` (or `missing base`, or `too large`). Objects stored before a bad entry was found may remain; nothing refers to them.

### `clone`

`DIR` defaults to the last component of the URL's path, after removing trailing `/` and then one `.git`. If nothing usable is left (empty, `.` or `..`), that is a usage error. If `DIR` exists and is not an empty directory, fail with `already exists` **without connecting**.

Then, in order:

1. Get the advertisement and send the wants.
2. Receive the pack and store its objects. The pack need not be kept.
3. Check that every wanted id is now in the repository (`missing object` if not).
4. Write the refs and configuration.
5. Check out the files and write the index.

Progress and messages go to stderr; stdout stays empty.

#### What is written

As `init` does, plus:

| Advertised | File under `.git/` | Contents |
|---|---|---|
| each `refs/heads/<b>` | `refs/remotes/origin/<b>` | the id and `\n` |
| each `refs/tags/<t>` | `refs/tags/<t>` | the id and `\n` |
| the default branch `<d>` | `refs/heads/<d>` | its id and `\n` |
| the default branch `<d>` | `refs/remotes/origin/HEAD` | `ref: refs/remotes/origin/<d>\n` |
| the default branch `<d>` | `HEAD` | `ref: refs/heads/<d>\n` |

The **default branch** is:

1. the target of `symref=HEAD:...`, if it is an advertised `refs/heads/` ref, else
2. among the branches with the same id as `HEAD`: `main`, else `master`, else the first, else
3. none. Then `HEAD` holds `HEAD`'s id and `\n` (a **detached** HEAD), and `refs/heads/` and `refs/remotes/origin/HEAD` are not written.

To `config`, add (tabs as before; `<url>` as given on the command line):

```ini
[remote "origin"]
	url = <url>
	fetch = +refs/heads/*:refs/remotes/origin/*
[branch "<d>"]
	remote = origin
	merge = refs/heads/<d>
```

Without a default branch, leave out the `[branch]` section.

#### An empty repository

Send a flush, as `ls-remote` does. Create the repository with `HEAD` pointing at `main` and the configuration above with `<d>` = `main`. No refs, no index, no files. Print a warning containing `empty repository` and succeed.

#### Checkout

Check out the tree of the commit that `HEAD` names.

- `100644` and `100664`: a file that is not executable.
- `100755`: an executable file.
- `120000`: a symbolic link whose target is the blob's bytes.
- `40000`: a directory, then its entries.
- `160000`: an empty directory.

A blob or tree that the pack did not bring is `missing object`. Trees nested deeper than 128 are `corrupt object`.

Before writing anything from a tree, refuse with `unsafe path` if any entry name:

- is empty, `.` or `..`,
- contains `/`,
- equals `.git`, ignoring ASCII case,
- equals another name in the same tree, ignoring ASCII case.

The last rule is stricter than Git. On a file system that ignores case, two names that differ only in case are one file, and a link written first would redirect the second write anywhere the server likes.

#### The index

`.git/index` records what was checked out, so that Git knows which files changed. Version 2, all numbers big-endian:

```text
"DIRC"  u32 version = 2  u32 entry count  <entries>  <20 bytes: SHA-1 of all before>
```

One entry for each file, symbolic link and submodule (not for directories), **sorted by the bytes of the full path**, such as `src/main.rs`:

| Offset | Size | Field | Value |
|---|---|---|---|
| 0 | 8 | ctime | seconds, nanoseconds of the file's status change |
| 8 | 8 | mtime | seconds, nanoseconds of last modification |
| 16 | 4 | dev | device |
| 20 | 4 | ino | inode |
| 24 | 4 | mode | `0x000081a4` (100644), `0x000081ed` (100755), `0x0000a000` (120000), `0x0000e000` (160000) |
| 28 | 4 | uid | owner |
| 32 | 4 | gid | group |
| 36 | 4 | size | length of the file or link target; 0 for a submodule |
| 40 | 20 | id | object id, raw |
| 60 | 2 | flags | length of the path, at most `0xFFF`; higher bits zero |
| 62 | n | path | relative to the top, `/` between components, no leading `/` |
| 62+n | 1 to 8 | padding | NUL bytes until the entry's length is a multiple of 8, at least one |

The file system values come from the file as written (for a link, the link itself), cut to 32 bits. Git compares them to decide whether to read a file again. Wrong values make Git slower, not wrong.

An entry for `run.sh` (18 bytes of content) is 72 bytes:

```text
.. .. .. .. (24 bytes of ctime, mtime, dev, ino)
00 00 81 ed                  mode 100755
.. .. .. .. .. .. .. ..      uid, gid
00 00 00 12                  size 18
41 63 03 6e fa 65 bd 4a 46 9e 75 22 67 49 8f 01 ea 36 a5 5c
00 06                        path length
72 75 6e 2e 73 68            "run.sh"
00 00 00 00                  padding to 72
```

## Error and edge-case examples

| The server sends | `sprig` does |
|---|---|
| `zz12hello` | `protocol error`, exit 1 |
| `0001`, or `fff1` | `protocol error`, exit 1 |
| the first 20 bytes of the advertisement, then closes | `protocol error`, exit 1 |
| `003cERR access denied or repository not exported: /demo.git\n` | `remote error: access denied ...`, exit 1 |
| `000ahello\n0000` as the advertisement | `protocol error`, exit 1 |
| a ref named `refs/heads/../../config` | `bad ref name`, exit 1 |
| nothing at all | `timed out`, exit 1 |
| the advertisement in four pieces, or all of `NAK` and the pack in one write | works |
| channel 3 `out of disk\n` | `remote error: out of disk`, exit 1, nothing left behind |

## Behavior

Numbered requirements. Each harness test names those it checks.

- **R1** `init` creates the repository described, and refuses to overwrite one.
- **R2** `hash-object` prints Git's object id; a bad type is a usage error.
- **R3** `hash-object -w` writes a zlib loose object at the right path, once.
- **R4** `cat-file` reads loose objects. Commands that need a repository say when there is none; a missing object is reported; a bad id or a missing mode flag is a usage error.
- **R5** A damaged object is `corrupt object`, and nothing is printed.
- **R6** No object or delta larger than `--max-object-bytes` is held: `too large`, checked before the memory is used.
- **R7** `cat-file -p` prints trees as listed lines, and other objects raw.
- **R8** URLs are validated; a failed connection is an error.
- **R9** Packet lines are read correctly however the bytes are split, and a `version 1` line is skipped.
- **R10** `ls-remote` sends the request, prints the refs, sends a flush and closes.
- **R11** An empty repository lists nothing.
- **R12** `ERR` is reported; malformed or truncated packets and lines are protocol errors.
- **R13** Unsafe ref names are refused.
- **R14** A silent peer times out.
- **R15** The pack header, count and end are verified.
- **R16** Entry headers and zlib data are decoded, and bad types and sizes refused.
- **R17** A pack with a wrong checksum is refused before any object is stored.
- **R18** `unpack` stores and lists every object.
- **R19** Offset deltas are resolved, including chains.
- **R20** Copy and insert instructions are applied exactly.
- **R21** Invalid delta instructions, sizes and offsets are errors, never crashes.
- **R22** Ref deltas find their base anywhere, or fail with `missing base`.
- **R23** `clone` chooses its directory and never touches a non-empty one.
- **R24** Wants and capabilities are exactly as described.
- **R25** The pack is received with and without side-band.
- **R26** Side-band errors fail the clone; progress is shown safely.
- **R27** Refs, `HEAD` and `config` are written as described.
- **R28** A wanted or needed object that did not arrive is `missing object`.
- **R29** An empty repository clones.
- **R30** Every file mode is checked out as its kind of file.
- **R31** File contents and link targets are exact.
- **R32** Unsafe tree entry names are refused.
- **R33** The index is version 2, sorted, padded and checksummed.
- **R34** Index entries hold the right mode, size, id and path.
- **R35** A failed clone leaves no trace: a directory it created is removed; one that was already there is left empty.
- **R36** Ctrl-C during a clone does the same and exits 130.
- **R37** A pack larger than `--max-pack-bytes` is refused: `too large`.
- **R38** Configuration follows the precedence above, and bad files are errors.
- **R39** `--help` and `--version` work; no command is a usage error.

## Limits and timeouts

| What | Limit |
|---|---|
| Packet line | 65520 bytes |
| Pack from a server | `--max-pack-bytes`, counted as it arrives |
| Object or delta in memory | `--max-object-bytes` |
| Refs in one advertisement | 65536, then `too large` |
| Tree depth | 128 |
| Each connect, read, write | `--timeout-ms` |

The object count in a pack header is a claim. Do not allocate memory from it.

## Errors and exit codes

| Code | Meaning |
|---|---|
| 0 | success |
| 1 | any failure at run time: files, network, the server, bad data, bad configuration file |
| 2 | usage error: unknown flag or command, bad value, bad URL, bad id |
| 130 | interrupted by Ctrl-C |

Every error is one message on stderr, beginning `sprig:`.

## Acceptance criteria

1. All harness stages pass.
2. Against your own `git daemon`, `sprig clone` of a repository with several branches, an annotated tag and a few hundred commits succeeds, and in the clone `git fsck` reports no errors, `git status` reports a clean tree and `git log` matches the source.
3. `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
4. No input, from a file or the network, makes `sprig` panic.
