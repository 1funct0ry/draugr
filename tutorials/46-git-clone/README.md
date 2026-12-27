# 46. Git clone client

You will build `sprig`, a program that clones a Git repository. No Git library and no `git` underneath: you speak the wire protocol, take apart the packfile, rebuild every object from its deltas and lay out `.git` and the working tree yourself. The test is simple and unforgiving: real `git` must accept what you wrote.

```console
$ git daemon --export-all --base-path=. --listen=127.0.0.1 --port=9418 &
$ sprig clone git://127.0.0.1/project copy
Cloning into 'copy'...
remote: Enumerating objects: 412, done.
remote: Counting objects: 100% (412/412), done.
$ cd copy && git fsck && git status
On branch main
Your branch is up to date with 'origin/main'.

nothing to commit, working tree clean
```

**Level:** Advanced · **Protocol:** [Git pack protocol](https://git-scm.com/docs/gitprotocol-pack), version 0 over `git://`

## You will learn

- **Content addressing**: naming data by its hash, and checking it on the way in
- **Packet lines and multiplexing**: one connection carrying data, progress and errors
- **Parsing a format with no index**: finding where compressed entries end
- **Delta decoding**: rebuilding objects from copy and insert instructions, in any order of bases
- **Writing another program's files**: loose objects, refs and the binary index, byte for byte
- **Treating file names as hostile input**: the bugs that have let a `git clone` run code

## Before you start

- [Tutorial 07](https://github.com/1funct0ry/draugr/blob/main/tutorials/07-file-transfer/README.md), or the same ground: length-prefixed framing, checksums and publishing files safely.
- [Tutorial 31](https://github.com/1funct0ry/draugr/blob/main/tutorials/31-dns/README.md), or the same ground: parsing a binary format from untrusted bytes.
- Daily use of `git`. You need to know what a commit, a branch and a tag are.
- A stable Rust toolchain with edition 2024, Rust 1.88 or newer.
- `git` with `git daemon` (check with `git daemon --help`). The harness's link, mode and Ctrl-C checks need macOS or Linux.
- A clone of the Draugr repository, which holds the test harness.

This guide does not assume you have code from earlier tutorials. You start from an empty directory.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
