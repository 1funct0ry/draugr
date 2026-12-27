# 64. Cluster membership agent

You will build `murmur`, an agent that keeps every machine in a cluster up to date about which others are there. No server, no leader: members ping each other at random and pass news along with the pings, and each one still learns within seconds who has joined, left or died. It is the protocol, SWIM, that tools such as Consul are built on.

When you are done, you start three of them, each in its own terminal:

```console
$ murmur agent
$ murmur agent --bind 127.0.0.1:7947 --join 127.0.0.1:7946
$ murmur agent --bind 127.0.0.1:7948 --join 127.0.0.1:7946
```

Then you kill the third one without warning. The first reports:

```console
$ murmur agent
join 127.0.0.1:7947
join 127.0.0.1:7948
suspect 127.0.0.1:7948
failed 127.0.0.1:7948
```

and any of the survivors can be asked for the list:

```console
$ murmur members
127.0.0.1:7946 alive 0
127.0.0.1:7947 alive 0
127.0.0.1:7948 failed 0
```

**Level:** Advanced · **Protocol:** [SWIM paper](https://www.cs.cornell.edu/projects/Quicksilver/public_pdfs/SWIM.pdf), with a wire format defined in the [specification](SPEC.md)

## You will learn

- **Failure detection** that costs each member the same however large the cluster grows
- **Indirect probing**: asking others before you believe the worst
- **Gossip**: spreading news on messages you were sending anyway, and knowing when to stop
- **Suspicion and incarnation numbers**: how a slow member gets to defend itself, and how old rumours are told from new ones
- **Event loops over one UDP socket** with several independent timers
- **Separating a protocol from its clock and socket**, so that you can test it without either

## Before you start

- [Tutorial 50](https://github.com/1funct0ry/draugr/blob/main/tutorials/50-async-echo-chat/README.md), or the same ground: tokio, `select!`, timers and graceful shutdown.
- [Tutorial 05](https://github.com/1funct0ry/draugr/blob/main/tutorials/05-udp-ping/README.md) for UDP, loss and sequence numbers. [Tutorial 21](https://github.com/1funct0ry/draugr/blob/main/tutorials/21-lan-discovery/README.md) is a helpful contrast: presence by broadcast.
- Tools used in checks: `nc` and `xxd`.
- A Unix-like system (macOS or Linux), for signals.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md). The paper is short and readable; you do not need it, but you will enjoy it after stage 9.
