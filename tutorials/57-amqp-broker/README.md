# 57. AMQP broker

You will build `warren`, a message broker that speaks AMQP 0-9-1, the protocol RabbitMQ made popular. Producers hand messages to an exchange, bindings decide which queues get a copy, and consumers take them from the queues. Existing client libraries talk to it without knowing it is yours.

When you are done, you run the broker:

```console
$ warren
2026-12-27T17:00:00.000000Z  INFO warren::server: listening on 127.0.0.1:5672
```

and point an ordinary AMQP client at it. This one is Python's `pika`:

```python
import pika

conn = pika.BlockingConnection(pika.ConnectionParameters("127.0.0.1", 5672))
ch = conn.channel()
ch.exchange_declare("logs", "topic")
queue = ch.queue_declare("", exclusive=True).method.queue
ch.queue_bind(queue, "logs", "disk.#")
for key in ("disk.sda.full", "net.eth0.down", "disk"):
    ch.basic_publish("logs", key, key.encode())
while True:
    method, props, body = ch.basic_get(queue, auto_ack=True)
    if method is None:
        break
    print(method.routing_key)
conn.close()
```

```console
disk.sda.full
disk
```

**Level:** Advanced · **Protocol:** [AMQP 0-9-1](https://www.rabbitmq.com/resources/specs/amqp0-9-1.pdf), with RabbitMQ's [errata](https://www.rabbitmq.com/amqp-0-9-1-errata)

## You will learn

- **Exchanges and bindings**: publishing to a name, and letting rules decide which queues receive
- **Topic matching** that stays fast on hostile patterns
- **Channel multiplexing**: many independent conversations on one TCP connection, each with its own state and errors
- **A binary protocol with nesting**: frames, typed field tables, bit fields, and messages spread over several frames
- **Two scopes of failure**: closing a channel or closing the connection
- **A broker as a task**: one owner for all shared state, reached by channels instead of locks
- **Backpressure** from a slow consumer back to its queue, without stalling anyone else

## Before you start

- [Tutorial 50](https://github.com/1funct0ry/draugr/blob/main/tutorials/50-async-echo-chat/README.md), or the same ground: tasks, `select!`, channels, timeouts and graceful shutdown in tokio.
- [Tutorial 38](https://github.com/1funct0ry/draugr/blob/main/tutorials/38-stomp-broker/README.md) helps: queues, acknowledgments and prefetch first appear there.
- Tools used in checks: `nc`, `xxd`, and Python 3 with [`pika`](https://pika.readthedocs.io).

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
