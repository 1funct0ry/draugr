# 59. SIP registrar and RTP sender

You will build `switchboard`, a small voice-over-IP system in one program: a registrar that remembers where users are, user agents that register, call and answer, and the machinery that carries the sound in timed packets. SIP does the talking about the call; RTP carries the call itself.

When you are done, you start the registrar in one terminal:

```bash
switchboard serve --config switchboard.toml
```

let Bob wait for a call in a second:

```bash
SWITCHBOARD_PASSWORD=builder switchboard answer sip:bob@127.0.0.1 --out heard.ul --once
```

and call him from a third, with two seconds of audio:

```console
$ switchboard call sip:bob@127.0.0.1 --from sip:alice@127.0.0.1 --file hello.ul
redirected to sip:bob@127.0.0.1:62909
answered by sip:bob@127.0.0.1:62909
sent 100 packets, 16000 bytes
call ended
```

Bob's terminal shows how well it arrived, and `heard.ul` is byte for byte what you sent:

```console
registered
received 100 packets, lost 0, out of order 0, jitter 0.4 ms
```

**Level:** Advanced · **Protocols:** [SIP](https://www.rfc-editor.org/rfc/rfc3261) (RFC 3261), [RTP and RTCP](https://www.rfc-editor.org/rfc/rfc3550) (RFC 3550), [SDP](https://www.rfc-editor.org/rfc/rfc8866) (RFC 8866)

## You will learn

- **Signalling and media**: why setting up a call and carrying it are separate protocols on separate ports
- **Reliability over UDP** in the application: retransmission timers, transaction matching and answering copies the same way twice
- **Digest authentication**, proving you know a password without sending it
- **State with a lifetime**: registrations that expire and must be refreshed
- **Media timing**: sending on a steady clock with `tokio::time`, without drifting
- **Jitter and loss**: measuring a stream, and rebuilding it when packets arrive out of order
- **One task, many sources**: `select!` over sockets, timers and Ctrl-C

## Before you start

- [Tutorial 50](https://github.com/1funct0ry/draugr/blob/main/tutorials/50-async-echo-chat/README.md), or the same ground: `select!`, timers and graceful shutdown in tokio.
- [Tutorial 05](https://github.com/1funct0ry/draugr/blob/main/tutorials/05-udp-ping/README.md) helps: UDP loss, sequence numbers and timing first appear there.
- Tools used in checks: `nc`. Python 3 is handy for checking a hash.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
