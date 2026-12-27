# 55. CoAP server and client

You will build `mote`, a server and a client for CoAP, the protocol that sensors, lamps and meters use when HTTP is too heavy. A request and its answer are two small UDP datagrams, and the reliability that TCP would give you is now your job.

When you are done, you run a server:

```console
$ mote serve --resource sensors/temp=22.5
2026-12-26T17:00:00.000000Z  INFO mote::server: listening on 127.0.0.1:5683
```

and talk to it:

```console
$ mote discover coap://127.0.0.1
</sensors/temp>;ct=0

$ mote get coap://127.0.0.1/sensors/temp
22.52.05 Content
etag 00000001

$ mote put coap://127.0.0.1/sensors/temp --payload 23.0 --if-match 00000001
2.04 Changed

$ mote get coap://127.0.0.1/delay/2000
done2.05 Content

$ mote ping coap://127.0.0.1
pong
```

**Level:** Advanced · **Protocol:** CoAP, [RFC 7252](https://www.rfc-editor.org/rfc/rfc7252), with resource discovery in [RFC 6690](https://www.rfc-editor.org/rfc/rfc6690) format

## You will learn

- **Reliability over UDP with tokio**: retransmission timers, exponential back-off with a random start, and giving up
- **Deduplication**: making a request that is not idempotent happen once, although the network delivers it twice
- **Two kinds of identity**: a Message ID for the datagram, a token for the question
- **A compact binary encoding**: delta-coded options and variable-length numbers
- **REST without HTTP**: methods, response codes, content formats, ETags and conditional requests
- **Many exchanges on one socket**: routing each incoming datagram to whoever waits for it
- **Testing timers** with tokio's paused clock

## Before you start

- [Tutorial 50](https://github.com/1funct0ry/draugr/blob/main/tutorials/50-async-echo-chat/README.md), or the same ground: tasks, `select!`, channels, timeouts and graceful shutdown in tokio.
- [Tutorial 23](https://github.com/1funct0ry/draugr/blob/main/tutorials/23-tftp/README.md) and [tutorial 31](https://github.com/1funct0ry/draugr/blob/main/tutorials/31-dns/README.md) are good practice for retransmission and binary parsing.
- Tools used in checks: `xxd` and `printf`, which come with macOS and Linux. Any CoAP client, such as `coap-client` from libcoap, is a nice extra.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
