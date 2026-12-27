# 48. BGP speaker

You will build `marcher`, a speaker of the Border Gateway Protocol: the protocol by which the networks that make up the internet tell each other which addresses they can reach. `marcher` keeps sessions with its neighbours, learns their routes, picks the best one to each destination and passes its choices on. It manages no packets and never touches your machine's routing table.

When you are done, you describe your neighbours in a file and watch routes come and go:

```console
$ marcher run --config marcher.toml
best 198.51.100.0/24 via self from local path - origin igp med - pref 100
[2026-12-26T17:00:00Z INFO  marcher] listening on 127.0.0.1:1179
peer alpha up
best 203.0.113.0/24 via 127.0.0.1 from alpha path 65001 origin igp med - pref 100
show peers
peer alpha established
end
announce 10.20.0.0/16
best 10.20.0.0/16 via self from local path - origin igp med - pref 100
```

**Level:** Advanced · **Protocol:** BGP-4, [RFC 4271](https://www.rfc-editor.org/rfc/rfc4271) and its updates

## You will learn

- **A protocol state machine** with timers, administrative events and both sides able to open the connection
- **One owner for shared state**: threads that only read and write, and a core that decides, joined by channels
- **Route tables**: what each neighbour said, what you chose, and what you told each neighbour
- **A best-path decision** whose result must not depend on the order of events
- **Graded error handling**: when bad input should end a session, and when it should cost only one route
- **Policy as a safety feature**: exchanging nothing until you are told to

## Before you start

- [Tutorial 37](https://github.com/1funct0ry/draugr/blob/main/tutorials/37-redis/README.md), or the same ground: a threaded server with deadlines, a configuration file and a clean shutdown.
- [Tutorial 19](https://github.com/1funct0ry/draugr/blob/main/tutorials/19-sntp/README.md), or the same ground: fixed binary layouts in big-endian order.
- Comfort with prefixes such as `10.0.0.0/8` and what "the first 8 bits" means.
- A stable Rust toolchain, 1.85 or newer, on macOS or Linux.
- `nc` and `xxd` for the early checks. [BIRD](https://bird.network.cz/) or [FRRouting](https://frrouting.org/) are optional, for meeting a real router at the end.
- A clone of the Draugr repository, which holds the test harness.

This guide does not assume you have code from earlier tutorials. You start from an empty directory.

> Keep the speaker on `127.0.0.1` and peer only with programs and routers that are yours. A route announced to a router connected to real networks can pull other people's traffic towards you.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
