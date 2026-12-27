# 65. Replicated key-value store

You will build `conclave`, a key-value store that runs on three (or five) servers at once and keeps them in agreement with the **Raft** consensus algorithm. Kill a server, or cut it off from the others, and the store carries on. A write it said `OK` to is not lost.

When you are done, you start three nodes, each in its own terminal (shown here for node 1):

```console
$ conclave serve --id 1 --port 7801 --data data/n1 --peers 2=127.0.0.1:7802,3=127.0.0.1:7803
2026-12-27T18:00:00.000000Z  INFO conclave: listening on 127.0.0.1:7801
2026-12-27T18:00:00.400000Z  INFO conclave::raft: became leader of term 1
```

and use them as one store:

```console
$ export CONCLAVE_CLUSTER=127.0.0.1:7801,127.0.0.1:7802,127.0.0.1:7803
$ conclave set color blue
$ conclave status
127.0.0.1:7801 leader 1 1 2 2
127.0.0.1:7802 follower 1 1 2 2
127.0.0.1:7803 follower 1 1 2 2
$ kill %1          # or press Ctrl-C where node 1 runs
$ conclave get color
blue
$ conclave status
127.0.0.1:7801 unreachable
127.0.0.1:7802 leader 2 2 3 3
127.0.0.1:7803 follower 2 2 3 3
```

**Level:** Advanced · **Algorithm:** [*In Search of an Understandable Consensus Algorithm*](https://raft.github.io/raft.pdf) (Ongaro and Ousterhout, extended version), with a [wire protocol of this tutorial's own](SPEC.md#protocol)

## You will learn

- **Consensus**: how several machines agree on one sequence of events, although any of them may stop and any message may be lost
- **Terms and leader election**, with randomised timers
- **Log replication**: a consistency check that keeps copies identical, and repair when they are not
- **Safety rules** that look optional until you see the run in which data disappears without them
- **Durability**: what must reach the disk before you may answer, and surviving a crash in mid-write
- **Linearizability**: reads that are never stale, and writes that happen exactly once although clients retry
- **Fault testing**: keeping the logic apart from clocks and sockets, so that you can run a whole cluster inside a test and break it on purpose

## Before you start

- [Tutorial 50](https://github.com/1funct0ry/draugr/blob/main/tutorials/50-async-echo-chat/README.md), or the same ground: tasks, `select!`, channels, timeouts and graceful shutdown in tokio.
- [Tutorial 16](https://github.com/1funct0ry/draugr/blob/main/tutorials/16-kv-store/README.md) for the store itself, and [47](https://github.com/1funct0ry/draugr/blob/main/tutorials/47-nbd-server/README.md) if you have not yet thought about what `fsync` promises.
- Tools used in checks: `nc` and `kill`.

Set aside more time than the size of the program suggests. There is not much code, and every line of the rules matters.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
