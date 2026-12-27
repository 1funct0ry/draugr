# 58. XMPP server

You will build `palaver`, an instant messaging server that speaks XMPP. People sign in over an encrypted connection, see who else is online, and message each other. Existing client libraries talk to it without knowing it is yours.

When you are done, you write a small configuration file and start the server:

```console
$ cat palaver.toml
[users]
alice = "wonderland"
bob = "builder"
$ palaver --config palaver.toml --cert cert.pem --key key.pem
2026-12-27T17:00:00.000000Z  INFO palaver: listening on 127.0.0.1:5222
```

and point an ordinary XMPP client at it. This one is Python's `slixmpp`:

```python
import asyncio
import slixmpp


class Echo(slixmpp.ClientXMPP):
    def __init__(self):
        super().__init__("bob@localhost", "builder")
        self.ca_certs = "cert.pem"
        self.add_event_handler("session_start", self.start)
        self.add_event_handler("message", self.message)

    async def start(self, event):
        self.send_presence()
        await self.get_roster()
        print("ready")

    def message(self, msg):
        if msg["type"] == "chat":
            print(f"{msg['from'].bare}: {msg['body']}")
            msg.reply(f"you said: {msg['body']}").send()


client = Echo()
client.connect("127.0.0.1", 5222)
asyncio.get_event_loop().run_forever()
```

**Level:** Advanced · **Protocol:** [RFC 6120](https://www.rfc-editor.org/rfc/rfc6120) (XMPP core), parts of [RFC 6121](https://www.rfc-editor.org/rfc/rfc6121) (messaging and presence)

## You will learn

- **Streaming XML**: parsing a document that never ends, from pieces of any size, without reading past what has arrived
- **Writing your own parser** for a restricted language, and why a server rebuilds what it forwards instead of copying bytes
- **STARTTLS**: turning a plain connection into an encrypted one half way through, safely
- **SASL**: an authentication framework that is separate from the protocol carrying it
- **Stream restarts** and a connection that moves through states
- **Routing** by address between many clients, and presence: telling everyone who is there
- **Federation concepts**: how an address says which server is responsible for it

## Before you start

- [Tutorial 50](https://github.com/1funct0ry/draugr/blob/main/tutorials/50-async-echo-chat/README.md), or the same ground: tasks, `select!`, channels, timeouts and graceful shutdown in tokio.
- [Tutorial 52](https://github.com/1funct0ry/draugr/blob/main/tutorials/52-tls-proxy/README.md) helps: certificates and `tokio-rustls` first appear there.
- Tools used in checks: `nc`, `openssl`, and Python 3 with [`slixmpp`](https://slixmpp.readthedocs.io).

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
