# 54. mDNS service discovery

You will build `lantern`, which lets programs on a network find each other by name, with no server and no configured addresses. It is how your computer finds printers and speakers, and your program will speak the same protocol as they do.

When you are done, you publish a service:

```console
$ lantern publish Web _http._tcp 8080 path=/
published Web on lantern.local.:8080
```

and, in another terminal, find it:

```console
$ lantern browse _http._tcp
+ Web
^C
$ lantern resolve Web _http._tcp
name Web
host lantern.local.
address 127.0.0.1
port 8080
txt path=/
```

Stop the publisher with Ctrl-C, and a running browser prints `- Web` a second later.

`dig` can question your program directly, and on macOS the system's own `dns-sd` tool sees your service, and you see its services.

**Level:** Advanced · **Protocol:** Multicast DNS ([RFC 6762](https://www.rfc-editor.org/rfc/rfc6762)) and DNS-Based Service Discovery ([RFC 6763](https://www.rfc-editor.org/rfc/rfc6763)), the subset in the [specification](SPEC.md)

## You will learn

- **One socket, many conversations**: multicast in and out, unicast to ordinary DNS tools, on a port other programs share
- **Claiming a name** without a server: probing, tiebreaks, renaming and announcing
- **Being polite on a shared wire**: random delays, rate limits, known-answer suppression and exponential backoff
- **Soft state**: records that live for a while, are refreshed, and vanish
- **Protocol logic as a state machine** driven by messages and deadlines, separate from the sockets

## Before you start

- [Tutorial 31](https://github.com/1funct0ry/draugr/blob/main/tutorials/31-dns/README.md), or the same ground: the DNS message format and name compression.
- [Tutorial 21](https://github.com/1funct0ry/draugr/blob/main/tutorials/21-lan-discovery/README.md), or the same ground: UDP multicast and `socket2`.
- [Tutorial 50](https://github.com/1funct0ry/draugr/blob/main/tutorials/50-async-echo-chat/README.md), or the same ground: tokio, `select!` and timers.
- `dig` for the checks. On macOS, `dns-sd` is optional and already installed.

Everything defaults to the loopback interface, so nothing leaves your machine.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
