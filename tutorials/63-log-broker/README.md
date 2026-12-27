# 63. Partitioned log broker

You will build `annal`, a message broker in the style of Apache Kafka. Instead of queues that forget a message once it is read, it keeps **logs**: producers append, consumers read from any position as often as they like, and consumer groups share the work and remember how far they got. It speaks the Kafka protocol, so existing Kafka client libraries can use it, and it comes with its own small client.

When you are done, you start the broker:

```bash
annal serve
```

and in another terminal:

```console
$ annal topic create orders --partitions 3
created orders
$ printf 'alice:book\nbob:pen\ncarol:lamp\nalice:mug\n' | annal produce orders --key-separator :
1 0
0 0
2 0
1 1
$ annal consume orders --partition 1 --print-meta
1	0	alice	book
1	1	alice	mug
$ annal consume orders --partition 2 --group billing
lamp
$ annal consume orders --partition 2 --group billing
$
```

**Level:** Advanced · **Protocol:** [Kafka protocol](https://kafka.apache.org/protocol) (a subset: one version each of 13 APIs, record batch format 2)

## You will learn

- **The append-only log** as a data structure: offsets, segments, retention, and why sequential files are fast and simple
- **Recovering from a crash**: checksums, torn writes, and truncating what cannot be trusted
- **Partitioning**: how a key picks a partition, and what ordering you do and do not get
- **A request/response binary protocol with versioned APIs**, including how two programs agree on versions
- **Long polling**: answering a request later, when there is something to say
- **Consumer groups**: a distributed state machine with leaders, generations, rebalances and timeouts
- **Committed offsets** and what "at least once" delivery means

## Before you start

- [Tutorial 50](https://github.com/1funct0ry/draugr/blob/main/tutorials/50-async-echo-chat/README.md), or the same ground: tokio tasks, `select!`, channels, timeouts and graceful shutdown.
- [Tutorial 57](https://github.com/1funct0ry/draugr/blob/main/tutorials/57-amqp-broker/README.md) is a useful contrast: a broker built around queues. [Tutorial 62](https://github.com/1funct0ry/draugr/blob/main/tutorials/62-sql-server/README.md) practises length-prefixed binary protocols.
- No Kafka experience is needed.
- Tools used in checks: `nc`, `xxd` and the harness. No Kafka installation is required.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
