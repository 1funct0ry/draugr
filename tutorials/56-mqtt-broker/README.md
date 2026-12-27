# 56. MQTT broker

You will build `herald`, a message broker for MQTT, the protocol that carries most of what sensors, meters and home automation have to say. Devices do not know each other. They publish to a named topic, and the broker passes each message on to whoever subscribed, keeping it for those who are briefly away.

When you are done, you run a broker:

```console
$ herald serve
2026-12-27T09:00:00.000000Z  INFO herald::server: listening on 127.0.0.1:1883
```

subscribe in one terminal, and publish from another:

```console
$ herald sub -t 'home/+/temp' -q 1 -v
home/kitchen/temp 21.5
home/attic/temp 17.0
```

```console
$ herald pub -t home/kitchen/temp -m 21.5 -q 1 --retain
$ herald pub -t home/attic/temp -m 17.0 -q 2
```

Then watch the broker itself:

```console
$ herald stats
version herald 0.1.0
uptime 42
clients/connected 2
sessions/total 2
subscriptions/count 2
retained/count 1
messages/received 2
messages/sent 2
messages/dropped 0
```

`herald dashboard` shows the same numbers live, drawn in the terminal. The broker also serves other people's clients, such as `mosquitto_sub`.

**Level:** Advanced · **Protocol:** [MQTT 3.1.1](https://docs.oasis-open.org/mqtt/mqtt/v3.1.1/os/mqtt-v3.1.1-os.html), the subset in the [specification](SPEC.md)

## You will learn

- **Delivery guarantees**: at most once, at least once and exactly once, and what each costs
- **Sessions that outlive connections**: queues for absent clients, redelivery, takeover
- **A broker as one task that owns all the state**, fed by channels, with no locks
- **Backpressure and bounds**: what a broker does when one reader is slow
- **A topic tree of wildcards**, retained messages and wills
- **A terminal interface** with `ratatui`, tested without a terminal

## Before you start

- [Tutorial 50](https://github.com/1funct0ry/draugr/blob/main/tutorials/50-async-echo-chat/README.md), or the same ground: tasks, `select!`, channels, timeouts and graceful shutdown in tokio.
- [Tutorial 38](https://github.com/1funct0ry/draugr/blob/main/tutorials/38-stomp-broker/README.md), or the same ground: a broker core with no sockets in it, and acknowledgements.
- [Tutorial 37](https://github.com/1funct0ry/draugr/blob/main/tutorials/37-redis/README.md) is good practice for parsing packets as they arrive.
- Rust 1.88 or newer. Optional for the checks: the `mosquitto` clients.
- A clone of the Draugr repository, which holds the test harness.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
