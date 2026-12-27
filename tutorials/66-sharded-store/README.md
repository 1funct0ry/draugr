# 66. Sharded transactional store

You will build `tessera`, a key-value store split across several servers. A router places each key on a shard by consistent hashing, and runs transactions that span shards with two-phase commit: all of it happens, or none of it, even if processes are killed half way.

When you are done, you start two shards and a router, each in its own terminal:

```console
$ tessera shard --name s1 --port 7901 --data data/s1
$ tessera shard --name s2 --port 7902 --data data/s2
$ tessera router --data data/router --shard s1=127.0.0.1:7901 --shard s2=127.0.0.1:7902
```

and move money between two accounts that live on different machines, as far as the store is concerned:

```console
$ printf 'SET alice 100\nSET judy 100\nBEGIN\nADD alice -30\nADD judy 30\nCOMMIT\nWHERE alice\nWHERE judy\n' | tessera client
OK
OK
OK
VALUE 70
VALUE 130
OK
SHARD s1
SHARD s2
```

**Level:** Advanced · **Protocol:** `tessera`'s own, defined in the [specification](SPEC.md)

## You will learn

- **Consistent hashing** with virtual nodes, and why adding a server should move only a few keys
- **Two-phase locking** that never waits, and what that buys you
- **Two-phase commit**: votes, the commit point, presumed abort, and why it can block
- **Writing things down in the right order**, so that a crash at any line of your program is recoverable
- **Recovery** as an ordinary code path that runs at every start
- **Moving data** while the store is running, using your own transactions

## Before you start

- [Tutorial 50](https://github.com/1funct0ry/draugr/blob/main/tutorials/50-async-echo-chat/README.md), or the same ground: tasks, `select!`, channels, timeouts and graceful shutdown in tokio.
- [Tutorial 16](https://github.com/1funct0ry/draugr/blob/main/tutorials/16-kv-store/README.md) for the key-value basics, and [37](https://github.com/1funct0ry/draugr/blob/main/tutorials/37-redis/README.md) for an append-only file that is replayed at start.
- Tutorials 64 and 65 (membership and replication) answer the two questions this one leaves open. You do not need their code.
- Tools used in checks: `nc`.

This is the last tutorial, and the guide says less about Rust you already know.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
