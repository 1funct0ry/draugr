# 58. XMPP server: specification

## Scope

You build `palaver`, an **instant messaging server** that speaks [XMPP](https://www.rfc-editor.org/rfc/rfc6120), the Extensible Messaging and Presence Protocol. Clients connect over TCP, sign in, learn who else is online, and send each other messages. Existing XMPP libraries and clients can use it.

This page teaches everything you need. The references are [RFC 6120](https://www.rfc-editor.org/rfc/rfc6120) (the core protocol; section numbers below such as §4.2 are its own), [RFC 6121](https://www.rfc-editor.org/rfc/rfc6121) (messaging and presence, cited as IM §8) and [RFC 7622](https://www.rfc-editor.org/rfc/rfc7622) (addresses).

**Implemented:**

| Area | What |
|---|---|
| Streams | Opening, features, restarts, closing, stream errors (§4) |
| Security | STARTTLS (§5), SASL with the `PLAIN` mechanism ([RFC 4616](https://www.rfc-editor.org/rfc/rfc4616), §6) |
| Binding | Server-chosen and client-chosen resources (§7) |
| Stanzas | `message`, `presence`, `iq`; routing and stanza errors (§8, §10) |
| Presence | Availability, priority, directed presence, departure (IM §4) |
| Roster | A read-only contact list holding every account (IM §2.1) |
| Ping | [XEP-0199](https://xmpp.org/extensions/xep-0199.html) |

**Left out.** `palaver` is a subset, not a conforming server.

- **Server-to-server streams (federation).** You learn how addresses decide where a stanza goes; a stanza for another domain is refused with `remote-server-not-found`.
- `SCRAM-SHA-1`, which §13.8 requires of real servers, and `SASL EXTERNAL`.
- Changing the roster, and presence subscriptions.
- Offline message storage: a message nobody can receive is refused.
- Stringprep and PRECIS address preparation (RFC 7622). `palaver` only lower-cases.
- DNS SRV lookup, compression, multi-user chat and every other extension.

Where `palaver` chooses something the RFC leaves open, or differs from it, the rule is marked *(our choice)*.

## Command line

```text
palaver [--host <HOST>] [--port <PORT>] [--domain <NAME>]
        (--cert <FILE> --key <FILE> | --plaintext)
        [--config <FILE>] [--max-connections <N>] [--max-resources <N>]
        [--max-stanza <BYTES>] [--queue <N>] [--handshake-timeout <SECS>]
        [--idle-timeout <SECS>] [--timeout <SECS>]
palaver parse [--max-stanza <BYTES>]
palaver --help | --version
```

| Flag | Meaning | Environment variable | Default | Allowed |
|---|---|---|---|---|
| `--host` | Address to listen on | `PALAVER_HOST` | `127.0.0.1` | IP address or host name |
| `--port` | Port to listen on | `PALAVER_PORT` | `5222` | 0 to 65535; 0 lets the system choose |
| `--domain` | The domain the server serves | `PALAVER_DOMAIN` | `localhost` | a valid [domain part](#addresses) |
| `--cert` | Certificate chain, PEM | `PALAVER_CERT` | none | a path |
| `--key` | Private key, PEM | `PALAVER_KEY` | none | a path |
| `--plaintext` | Run without TLS | none | off | loopback addresses only |
| `--max-connections` | Clients served at once | `PALAVER_MAX_CONNECTIONS` | `1024` | 1 to 65535 |
| `--max-resources` | Sessions one account may have | `PALAVER_MAX_RESOURCES` | `5` | 1 to 100 |
| `--max-stanza` | Longest stanza, in bytes | `PALAVER_MAX_STANZA` | `65536` | 10000 to 1048576 |
| `--queue` | Stanzas waiting to be written, per client | `PALAVER_QUEUE` | `256` | 16 to 65536 |
| `--handshake-timeout` | Seconds from connecting to a bound resource | `PALAVER_HANDSHAKE_TIMEOUT` | `30` | 1 to 3600 |
| `--idle-timeout` | Seconds a bound client may send nothing | `PALAVER_IDLE_TIMEOUT` | `600` | 0 to 86400; 0 means for ever |
| `--timeout` | Seconds for each write, for the TLS handshake, and for a started stanza to arrive in full | `PALAVER_TIMEOUT` | `10` | 1 to 3600 |
| `--config` | A TOML file | `PALAVER_CONFIG` | none | a path |

The server needs **at least one account**, from the [configuration file](#configuration). It also needs exactly one of two modes:

- **TLS**: `--cert` and `--key`, both. Clients must use STARTTLS before they can sign in.
- **Plaintext**: `--plaintext` (or `plaintext = true`), for learning and testing. `--host` must then be a loopback address (every address it resolves to), because passwords cross the wire readable.

Anything else (neither, both, one of `--cert` and `--key`, plaintext on a non-loopback address, unreadable certificate or key, no account) is an error with exit status 2.

`palaver` writes nothing to standard output, except for `parse`, `--help` and `--version`. Logs and errors go to standard error. `RUST_LOG` controls logging; without it the level is `info`. Once ready, the server logs `listening on <address>:<port>`. A password is never logged.

### `palaver parse`

Reads an XML stream from standard input and prints one line per event, in the [canonical form](#canonical-form):

| Event | Line |
|---|---|
| The root start tag arrives | `OPEN <root ...>` |
| A child of the root is complete | `STANZA <...>` |
| The root end tag arrives | `CLOSE` |

`parse` checks XML rules only: it does not care what the elements are called or which namespaces they use. It stops at the first error, with `error: <condition>: <detail>` on standard error and exit status 1; lines for earlier events have already been printed. `<condition>` is a [stream error condition](#stream-errors). If standard input ends before `CLOSE`, the error is `error: incomplete: ...`.

```console
$ printf "<a x=\"1\"><b>hi &amp; bye</b> <c></c></a>" | palaver parse
OPEN <a x='1'>
STANZA <b>hi &amp; bye</b>
STANZA <c/>
CLOSE
```

## Configuration

`--config` (or `PALAVER_CONFIG`) names a TOML file. No file is read unless one is named; a named file that cannot be read is an error. Paths in it are relative to the current directory.

```toml
# palaver.toml
[server]
host = "127.0.0.1"
port = 5222
domain = "localhost"
cert = "cert.pem"
key = "key.pem"
plaintext = false
max_connections = 1024
handshake_timeout = 30
idle_timeout = 600
timeout = 10

[limits]
max_resources = 5
max_stanza = 65536
queue = 256

[users]
alice = "wonderland"
bob = "builder"
```

All tables and keys are optional, but the server needs a `[users]` entry. User names are [local parts](#addresses) and are lower-cased; two that differ only in case are an error. Passwords must not be empty. An unknown table or key, a wrong type, or a value outside its range is an error.

For each setting the first of these wins: **flag, environment variable, configuration file, default**. The `--plaintext` flag can only turn plaintext on.

## Protocol

### Overview

There are two roles. The **server** listens on TCP; 5222 is the [registered port](https://www.iana.org/assignments/service-names-port-numbers/service-names-port-numbers.xhtml?search=xmpp-client) for clients and needs no special rights. The **client** connects and **speaks first**.

Each direction of the connection is one long **XML document** called a **stream**, sent piece by piece for as long as the connection lasts. The root element is `<stream:stream>`. Its complete children are the messages of the protocol: **first-level elements**. The end tag `</stream:stream>` says "I will send no more".

```text
client                                               server
  | --- <stream:stream> ------------------------------> |
  | <------------------ <stream:stream> <features/> --- |   features: STARTTLS
  | --- <starttls/> ----------------------------------> |
  | <------------------------------------ <proceed/> --- |
  | ================ TLS handshake ==================== |
  | --- <stream:stream> ------------------------------> |   a new stream
  | <------------------ <stream:stream> <features/> --- |   features: SASL
  | --- <auth/> --------------------------------------> |
  | <------------------------------------ <success/> --- |
  | --- <stream:stream> ------------------------------> |   a new stream again
  | <------------------ <stream:stream> <features/> --- |   features: bind
  | --- <iq type='set'><bind/></iq> ------------------> |
  | <------------------------ <iq type='result'/> ----- |
  |             ... message, presence, iq ...           |
  | --- </stream:stream> -----------------------------> |
  | <------------------------------ </stream:stream> -- |
  |                    (TCP closes)                     |
```

In plaintext mode the two STARTTLS steps do not exist, and the first features offer SASL.

After STARTTLS and after SASL success the stream **restarts** (§4.3.3): both sides forget everything about the old XML document, and the client opens a new one on the same connection. Neither side sends an end tag for the old one.

### XML rules

XMPP uses a restricted XML (§11).

**Accepted:**

- UTF-8 only. A multi-byte character may be split across reads.
- An XML declaration (`<?xml ... ?>`) only as the very first thing of a stream, before the root. It is ignored, except that an `encoding` other than UTF-8 (in any letter case) is `unsupported-encoding`.
- Elements, attributes in single or double quotes, self-closing tags, text.
- The five predefined references `&amp;` `&lt;` `&gt;` `&apos;` `&quot;`, and character references `&#65;` and `&#x41;`.
- `<![CDATA[ ... ]]>` inside an element, which is taken as text.
- White space between first-level elements (ignored; clients send a space or newline to keep a connection alive).

**Restricted**, condition `restricted-xml`: comments, `<!DOCTYPE` and other `<!` declarations, processing instructions (including a declaration anywhere but at the start), and any other entity reference.

**Not well-formed**, condition `not-well-formed`: a mismatched or unexpected end tag; a repeated attribute on one element; a missing quote or `=`; `<` in an attribute value; a bare `&`; a control character other than tab, line feed and carriage return, literal or by reference; a reference to a code point that is not a character; text before the root element; anything but white space after the root end tag. A byte order mark is text before the root.

**Names** begin with an ASCII letter, `_`, `:` or any non-ASCII character, and continue with those, ASCII digits, `-` or `.`.

Text other than white space directly inside the root, between first-level elements, is `bad-format`; so is CDATA there.

In an attribute value, a literal tab, line feed or carriage return becomes a space. Written as a reference (`&#10;`) it stays itself. Text is kept exactly as sent *(our choice: no line-ending normalization)*.

**Limits**, condition `policy-violation`: a first-level element, or the root start tag, longer than `max_stanza` bytes (counted from its `<` through its final `>`); elements nested more than 32 deep, where a first-level element is depth 1. The error is raised as soon as the limit is passed, without waiting for the end. White space between elements does not count.

### Canonical form

`palaver` does not forward the client's bytes. It parses, and writes the element again in one fixed form, so that what it sends is always well-formed and predictable *(our choice)*:

- Attributes in the order received, as `name='value'`, one space before each.
- In attribute values, `&` `<` `>` `'` are written `&amp;` `&lt;` `&gt;` `&apos;`; tab, line feed and carriage return are written `&#9;` `&#10;` `&#13;`.
- In text, `&` `<` `>` are written `&amp;` `&lt;` `&gt;`; line feed and carriage return are written `&#10;` `&#13;`. Quotes and tabs stay.
- An element with no text and no children is written `<name .../>`. CDATA becomes ordinary text.
- Names, prefixes and namespace declarations are kept as sent.

`<message to="bob@localhost"><body><![CDATA[1<2]]></body></message>` becomes `<message to='bob@localhost'><body>1&lt;2</body></message>`.

### Framing

There is no length prefix and no delimiter: **XML structure is the framing**. A first-level element ends at the `>` that closes it. One read may hold half a tag, or three stanzas and the start of a fourth. A parser must accept input in pieces of any size, down to one byte, and produce each element as soon as its final `>` arrives, without waiting for more.

### Stream header

The client sends (§4.7):

```text
<?xml version='1.0'?><stream:stream to='localhost' version='1.0' xmlns='jabber:client' xmlns:stream='http://etherx.jabber.org/streams'>
```

| Attribute | Meaning | If wrong |
|---|---|---|
| element name | `stream:stream` | `bad-namespace-prefix` if it is `stream` with another prefix or none; `bad-format` otherwise |
| `xmlns:stream` | `http://etherx.jabber.org/streams` | `invalid-namespace` |
| `xmlns` | `jabber:client` | `invalid-namespace` |
| `to` | the server's domain, compared without case | `host-unknown` (also when missing) |
| `version` | major number `1` | `unsupported-version` (also when missing) |
| `from` | optional; the client's address | copied into `to` of the reply |

The checks apply in the order of the table. Other attributes are ignored.

The server answers with its own header, then at once its features:

```text
<?xml version='1.0'?><stream:stream from='localhost' id='9c1f0e2a77b4d315' version='1.0' xml:lang='en' xmlns='jabber:client' xmlns:stream='http://etherx.jabber.org/streams'>
```

`id` is at least 16 random hexadecimal digits, different for every stream, restarts included. When the client sent `from`, the reply has `to='<that value>'` between `id` and `version`. The header and features are exactly as shown, with nothing between them.

### Features

| State of the connection | Features element |
|---|---|
| TLS mode, not yet encrypted | `<stream:features><starttls xmlns='urn:ietf:params:xml:ns:xmpp-tls'><required/></starttls></stream:features>` |
| Ready to sign in | `<stream:features><mechanisms xmlns='urn:ietf:params:xml:ns:xmpp-sasl'><mechanism>PLAIN</mechanism></mechanisms></stream:features>` |
| Signed in | `<stream:features><bind xmlns='urn:ietf:params:xml:ns:xmpp-bind'/></stream:features>` |

### States

| State | Accepted first-level elements | Then |
|---|---|---|
| **Start** (TLS mode) | `starttls`; `auth` is refused with `encryption-required` | TLS handshake, restart, **Sasl** |
| **Sasl** | `auth`, `response`, `abort` | restart, **Bind** |
| **Bind** | `iq` with `bind` | **Active** |
| **Active** | `message`, `presence`, `iq` | until the stream closes |

A first-level element is identified by its name and, for the TLS and SASL elements, its `xmlns` attribute. A stanza is `message`, `presence` or `iq` without prefix, with no `xmlns` attribute or `xmlns='jabber:client'`.

| Received | In a state where it is not accepted |
|---|---|
| A stanza before **Active** | stream error `not-authorized` |
| `starttls` in plaintext mode, or when already encrypted | `<failure xmlns='urn:ietf:params:xml:ns:xmpp-tls'/></stream:stream>`, then close (§5.4.2.2) |
| Anything else | stream error `unsupported-stanza-type` |
| `<stream:error>` from the client | the server answers `</stream:stream>` and closes |

`iq` before binding that is not a bind request is a stanza like any other: `not-authorized`.

### STARTTLS

```text
C: <starttls xmlns='urn:ietf:params:xml:ns:xmpp-tls'/>
S: <proceed xmlns='urn:ietf:params:xml:ns:xmpp-tls'/>
C: (TLS ClientHello)
```

After `<proceed/>` the TLS handshake starts immediately. When it is done the client sends a new stream header inside TLS.

**Plaintext injection.** Anything the client sent in clear after `<starttls/>`, other than white space, must never be treated as if it had come through TLS. If such bytes have already arrived when the server handles `<starttls/>`, it answers with stream error `policy-violation` and no `<proceed/>`. White space received with `<starttls/>` is thrown away.

A failed or slow handshake closes the connection with no XML.

### SASL PLAIN

The client's **initial response** is base64 of three fields separated by zero bytes: the authorization identity (usually empty), the user name, and the password.

```text
C: <auth xmlns='urn:ietf:params:xml:ns:xmpp-sasl' mechanism='PLAIN'>AGFsaWNlAHdvbmRlcmxhbmQ=</auth>
S: <success xmlns='urn:ietf:params:xml:ns:xmpp-sasl'/>
```

The text decodes to `\0alice\0wonderland`:

```text
00 61 6c 69 63 65 00 77 6f 6e 64 65 72 6c 61 6e 64
^^ ^^^^^^^^^^^^^^ ^^ ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
|  user "alice"   |  password "wonderland"
separator after the empty authorization identity
```

A client may send `<auth ... mechanism='PLAIN'/>` with no text. The server then sends the empty challenge `<challenge xmlns='urn:ietf:params:xml:ns:xmpp-sasl'/>`, and the client answers `<response xmlns='urn:ietf:params:xml:ns:xmpp-sasl'>AGFsaWNlAHdvbmRlcmxhbmQ=</response>`. A new `auth` during this exchange starts over.

The user name is lower-cased before it is looked up. The authorization identity must be empty or `<user>@<domain>`.

A failure is `<failure xmlns='urn:ietf:params:xml:ns:xmpp-sasl'><CONDITION/></failure>`, and the stream stays open:

| Condition | When, checked in this order |
|---|---|
| `encryption-required` | TLS mode and not yet encrypted |
| `invalid-mechanism` | `mechanism` is missing or not `PLAIN` |
| `aborted` | the client sent `abort` |
| `incorrect-encoding` | the text is not valid base64 (a single `=` means empty) |
| `malformed-request` | not exactly three fields, not UTF-8, an empty user or password, or `response` without a challenge |
| `invalid-authzid` | an authorization identity that is not the user's own |
| `not-authorized` | unknown user or wrong password; the two look the same |

After the third failure on one connection (all conditions count) the server sends the failure and then the stream error `policy-violation`.

Compare passwords in a way whose duration does not depend on where the first difference is.

### Resource binding

One account may be signed in from several places. Each session is a **resource**, and `alice@localhost/phone` is its **full JID** (§7).

```text
C: <iq type='set' id='b1'><bind xmlns='urn:ietf:params:xml:ns:xmpp-bind'><resource>phone</resource></bind></iq>
S: <iq type='result' id='b1'><bind xmlns='urn:ietf:params:xml:ns:xmpp-bind'><jid>alice@localhost/phone</jid></bind></iq>
```

- No `resource` child, or an empty one: the server makes one up, 16 random hexadecimal digits.
- The resource is in use by another session of the account: the server gives `<requested>-<8 random hexadecimal digits>` instead (§7.7.2.2, first option).
- A resource longer than 1023 bytes or holding a control character: `bad-request`.
- The account already has `max_resources` sessions: `resource-constraint`.
- `iq` of type `set` with `bind` but no `id`: `bad-request`.

Refusals are stanza errors, and the client may try again:

```text
S: <iq type='error' id='b1'><error type='modify'><bad-request xmlns='urn:ietf:params:xml:ns:xmpp-stanzas'/></error></iq>
```

A second bind on an active session is answered with `not-allowed`.

### Addresses

A **JID** is `[local@]domain[/resource]`. Split at the first `/`; then split what is left at the first `@` (§1.4 of RFC 7622).

- Each part present must be 1 to 1023 bytes.
- A local part must not contain white space, control characters or `" & ' / : < > @`.
- A domain must not contain white space, control characters or `@`.
- A resource must not contain control characters.

Local part and domain are compared lower-cased; the resource is case sensitive. `bob@localhost` is a **bare JID**, `bob@localhost/phone` a **full JID**.

### Stanzas

The three stanza kinds share the attributes `to`, `from`, `id` and `type` (§8.1).

**`from` is set by the server.** Whatever the client wrote, the delivered stanza has no other `from` than the sender's full JID, added as the **last** attribute. If the client wrote a `from` that is neither its own bare JID nor its full JID, that is stream error `invalid-from`.

**`to` is left as written.** A bare JID stays bare.

A stanza must use only namespace prefixes that it declares itself (on the element or an ancestor inside the stanza); the prefix `xml` needs no declaration. Otherwise: stream error `bad-namespace-prefix` *(our choice, so that a forwarded stanza is complete on its own)*. This covers element and attribute names.

Delivery order between two clients is the order of sending (§10.1).

#### Stanza errors

The stanza is returned to its sender; the stream stays open (§8.3). The reply has only an `error` child:

```text
<message type='error' id='m1' from='bob@elsewhere.example' to='alice@localhost/phone'><error type='cancel'><remote-server-not-found xmlns='urn:ietf:params:xml:ns:xmpp-stanzas'/></error></message>
```

The attributes are, in this order: `type='error'`; `id`, if the stanza had one; `from`, the `to` the client wrote, if it wrote one; `to`, the sender's full JID. In **Bind** state there is no JID yet, so `to` is omitted.

A stanza of type `error`, or an `iq` of type `result`, is **never** answered with an error; it is dropped.

| Condition | `error type` | When |
|---|---|---|
| `jid-malformed` | `modify` | `to` is not a JID |
| `remote-server-not-found` | `cancel` | the domain of `to` is not the server's |
| `bad-request` | `modify` | see `iq`, `presence` and binding |
| `service-unavailable` | `cancel` | nobody can take it, or the server does not offer it |
| `not-allowed` | `cancel` | a second bind, or changing the roster |
| `resource-constraint` | `wait` | too many resources |

The checks on `to` come first, then those of the stanza kind.

#### message

`type` is `chat`, `error`, `groupchat`, `headline` or `normal`; a missing or unknown type is `normal` (IM §5.2.2). The server does not interpret the children.

A session is **available** once it has sent [presence](#presence). Where `to` points:

| `to` | `chat`, `normal` | `headline` | `groupchat` | `error` |
|---|---|---|---|---|
| absent, or the sender's bare JID | treat as the sender's bare JID | | | |
| a bare JID | every available resource with priority 0 or more; none: `service-unavailable` | same, but none: drop | `service-unavailable` | same, but none: drop |
| a full JID that is connected | that session | that session | that session | that session |
| a full JID that is not connected | `chat`: as the bare JID. `normal`: `service-unavailable` | drop | `service-unavailable` | drop |
| the domain itself | `service-unavailable` | drop | `service-unavailable` | drop |

An account that does not exist behaves like one with nothing connected. Delivering to every available resource is our choice among the options of IM §8.5.2.1.1.

```text
C: <message to='bob@localhost' type='chat' id='m1'><body>hi</body></message>
S (to bob): <message to='bob@localhost' type='chat' id='m1' from='alice@localhost/phone'><body>hi</body></message>
```

#### presence

Presence with no `to` announces the sender's own availability (IM §4). Every account is every other account's contact *(our choice: a small team server)*, so presence goes to **every available session of every account, the sender's own included**, as a copy with `from` set and then `to` set to that recipient's bare JID:

```text
C: <presence><show>away</show></presence>
S (to bob): <presence from='alice@localhost/phone' to='bob@localhost'><show>away</show></presence>
S (to alice): <presence from='alice@localhost/phone' to='alice@localhost'><show>away</show></presence>
```

For these copies, any `to` is removed and `to` is added after `from`.

- No `type`: the session becomes available. `<priority>` holds an integer from -128 to 127 (white space around it is ignored; no child means 0). Anything else is `bad-request`, and nothing changes.
- When a session becomes available (and was not already), the server also sends **it** the latest presence of every other available session, in order of full JID, each with `to` set to the new session's bare JID. This comes after the session's own copy.
- `type='unavailable'`: broadcast the same way to all available sessions, the sender's included; the session is then no longer available. If it was not available, nothing happens.
- When an available session ends in any way (stream closed, connection lost, error, timeout) without having said so, the server broadcasts `<presence type='unavailable' from='...' to='...'/>` for it. The session that ended gets nothing.
- With a `to` (**directed presence**), and no `type` or `type='unavailable'`: deliver it, as written plus `from`, to that session (full JID) or to every available session of that account (bare JID). Nobody there: drop. It does not change availability.
- `subscribe`, `subscribed`, `unsubscribe`, `unsubscribed` and `probe`: ignored.
- `type='error'`: delivered like directed presence if it has a `to`, else ignored.
- Any other `type`: `bad-request`.

#### iq

`iq` is a request and its answer (§8.2.3). `type` must be `get`, `set`, `result` or `error`; `get` and `set` need an `id` and exactly one child element. Otherwise `bad-request` (a missing or unknown type too).

| `to` | Handled by |
|---|---|
| absent, the domain, or the sender's own bare JID | the server |
| another account's bare JID | the server: `service-unavailable` |
| a full JID that is connected | forwarded to that session |
| a full JID that is not connected | `service-unavailable` |

A `result` or `error` that cannot be forwarded, or that is addressed to the server, is dropped.

The server answers two requests of type `get`, both as `<iq type='result' id='...' from='...' to='...'>`, with `from` present only when the request had a `to`, and repeating it:

**Ping** (XEP-0199). The child is `ping` with `xmlns='urn:xmpp:ping'`:

```text
C: <iq type='get' id='p1' to='localhost'><ping xmlns='urn:xmpp:ping'/></iq>
S: <iq type='result' id='p1' from='localhost' to='alice@localhost/phone'/>
```

**Roster** (IM §2.1). The child is `query` with `xmlns='jabber:iq:roster'`. The answer lists every other account, in alphabetical order:

```text
C: <iq type='get' id='r1'><query xmlns='jabber:iq:roster'/></iq>
S: <iq type='result' id='r1' to='alice@localhost/phone'><query xmlns='jabber:iq:roster'><item jid='bob@localhost' subscription='both'/><item jid='carol@localhost' subscription='both'/></query></iq>
```

With a single account the query is `<query xmlns='jabber:iq:roster'/>`. A roster `set` is `not-allowed`. Every other request is `service-unavailable`:

```text
C: <iq type='get' id='v1' to='localhost'><query xmlns='jabber:iq:version'/></iq>
S: <iq type='error' id='v1' from='localhost' to='alice@localhost/phone'><error type='cancel'><service-unavailable xmlns='urn:ietf:params:xml:ns:xmpp-stanzas'/></error></iq>
```

### Federation

In real XMPP, `bob@elsewhere.example` means: find the server of `elsewhere.example` (DNS SRV records, §3.2), open a second kind of stream to it (`xmlns='jabber:server'`, port 5269), prove each domain to the other, and pass the stanza on. Each server only trusts a `from` in its peer's proven domain (§8.1.1.2). `palaver` implements the first decision (is this domain mine?) and stops there.

### Closing

`</stream:stream>` from the client: the server answers `</stream:stream>`, closes the connection, and treats the session as ended (§4.4). If the client just closes the TCP connection, the session ends the same way. A client that half-closes (sends no more) may still receive the answers to what it sent, then the connection closes.

### Stream errors

A stream error ends the stream (§4.9). The server sends, then closes the connection:

```text
<stream:error><not-well-formed xmlns='urn:ietf:params:xml:ns:xmpp-streams'/></stream:error></stream:stream>
```

If the error happens before the server has sent its header for the current stream, it sends the header first (with `from` set to its domain), without features.

| Condition | When |
|---|---|
| `bad-format` | wrong root element; text between stanzas |
| `bad-namespace-prefix` | wrong stream prefix; undeclared prefix in a stanza |
| `connection-timeout` | a [timeout](#timing) |
| `host-unknown` | `to` in the header is not this server |
| `invalid-from` | a forged `from` |
| `invalid-namespace` | wrong stream or content namespace |
| `not-authorized` | a stanza before the client is signed in and bound |
| `not-well-formed` | broken XML |
| `policy-violation` | a size or depth limit; three failed sign-ins; data injected after `starttls` |
| `resource-constraint` | too many connections; a client that does not read |
| `restricted-xml` | forbidden XML feature |
| `system-shutdown` | the server is stopping |
| `unsupported-encoding` | not UTF-8 |
| `unsupported-stanza-type` | unknown first-level element |
| `unsupported-version` | stream version is not 1.x |

### Timing

- **Handshake**: a connection that has no bound resource `handshake_timeout` seconds after connecting gets `connection-timeout`.
- **Started element**: once the first byte of a first-level element (or the root tag) has arrived, the rest has `timeout` seconds.
- **Idle**: a bound session from which nothing, white space included, arrives for `idle_timeout` seconds gets `connection-timeout`.
- **Writes and TLS**: each write and the TLS handshake have `timeout` seconds; then the connection is closed.
- **Shutdown**: on Ctrl-C the server stops accepting, sends `system-shutdown` on every open stream, closes, and exits 0, within `timeout` seconds.

### Slow consumers

Stanzas for a client wait in a queue of `queue` entries. When a stanza must be queued and the queue is full, the client is too slow: the server closes that connection (sending `resource-constraint` if the client takes it within a second) and its presence goes unavailable as usual. The stanza that did not fit is lost. Other clients are never delayed.

### Too many connections

With `max_connections` connections open, a further one receives the server header followed by `resource-constraint` and is closed. The server does not wait for its header.

### A complete session

Plaintext mode, accounts `alice` and `bob`. `bob` is already signed in and available as `bob@localhost/home`. All lines are sent without any line break; the client may add white space between elements.

```text
C: <?xml version='1.0'?><stream:stream to='localhost' version='1.0' xmlns='jabber:client' xmlns:stream='http://etherx.jabber.org/streams'>
S: <?xml version='1.0'?><stream:stream from='localhost' id='9c1f0e2a77b4d315' version='1.0' xml:lang='en' xmlns='jabber:client' xmlns:stream='http://etherx.jabber.org/streams'><stream:features><mechanisms xmlns='urn:ietf:params:xml:ns:xmpp-sasl'><mechanism>PLAIN</mechanism></mechanisms></stream:features>
C: <auth xmlns='urn:ietf:params:xml:ns:xmpp-sasl' mechanism='PLAIN'>AGFsaWNlAHdvbmRlcmxhbmQ=</auth>
S: <success xmlns='urn:ietf:params:xml:ns:xmpp-sasl'/>
C: <?xml version='1.0'?><stream:stream to='localhost' version='1.0' xmlns='jabber:client' xmlns:stream='http://etherx.jabber.org/streams'>
S: <?xml version='1.0'?><stream:stream from='localhost' id='51d0a7c3e8f21b06' version='1.0' xml:lang='en' xmlns='jabber:client' xmlns:stream='http://etherx.jabber.org/streams'><stream:features><bind xmlns='urn:ietf:params:xml:ns:xmpp-bind'/></stream:features>
C: <iq type='set' id='b1'><bind xmlns='urn:ietf:params:xml:ns:xmpp-bind'><resource>phone</resource></bind></iq>
S: <iq type='result' id='b1'><bind xmlns='urn:ietf:params:xml:ns:xmpp-bind'><jid>alice@localhost/phone</jid></bind></iq>
C: <presence/>
S: <presence from='alice@localhost/phone' to='alice@localhost'/><presence from='bob@localhost/home' to='alice@localhost'/>
C: <message to='bob@localhost' type='chat'><body>hi</body></message>
C: </stream:stream>
S: </stream:stream>
```

Meanwhile `bob` receives:

```text
S: <presence from='alice@localhost/phone' to='bob@localhost'/>
S: <message to='bob@localhost' type='chat' from='alice@localhost/phone'><body>hi</body></message>
S: <presence type='unavailable' from='alice@localhost/phone' to='bob@localhost'/>
```

### Error and delivery examples

| The client sends | The server sends, after its header |
|---|---|
| `<stream:stream to='other.example' ...>` | `<stream:error><host-unknown .../></stream:error></stream:stream>` |
| `<message><body></message>` when signed in | `not-well-formed` |
| `<!-- hello -->` | `restricted-xml` |
| `<message/>` before signing in | `not-authorized` |
| a stanza of 20000 bytes with `max_stanza = 10000` | `policy-violation` |
| `<hello/>` | `unsupported-stanza-type` |
| `<message><x:y/></message>` with `x` undeclared | `bad-namespace-prefix` |

**Split across reads.** The client sends `<iq type='get' id='p1'><pi`, then `ng xmlns='urn:xmpp:pi`, then `ng'/></iq>`, with pauses. The server replies once, after the last part.

**Several in one read.** The client sends `<iq type='get' id='p1'><ping xmlns='urn:xmpp:ping'/></iq><iq type='get' id='p2'><ping xmlns='urn:xmpp:ping'/></iq>` in one write. The server answers both, in order.

**Out of state.** After binding, `<auth .../>` is `unsupported-stanza-type`.

**Truncated.** The client closes the connection in the middle of a stanza. The server sends nothing, drops the half stanza and ends the session.

## Behavior

- **R1** `parse` prints `OPEN`, `STANZA` and `CLOSE` lines in canonical form, and ignores white space between elements.
- **R2** `parse` handles references, CDATA, both quote styles, attribute white space, the XML declaration, and multi-byte text.
- **R3** Restricted and ill-formed input gives the matching condition, `incomplete` for a cut-off stream, and exit 1.
- **R4** `parse` and the server enforce `max_stanza` and the depth limit.
- **R5** The server listens, logs the address, answers the stream header with its header and features, and closes on `</stream:stream>`.
- **R6** A bad header gives the matching stream error, preceded by the server's header.
- **R7** XML errors on a stream give stream errors; input split at any point works.
- **R8** SASL PLAIN signs a client in and restarts the stream; every failure condition applies, and the third closes.
- **R9** Stanzas and unknown elements out of state get the errors in [States](#states).
- **R10** Resource binding, including generated and conflicting resources and the per-account limit.
- **R11** `iq`: ping, unsupported requests, `bad-request`, forwarding between sessions.
- **R12** `from` is replaced, a forged one is `invalid-from`, namespace prefixes are checked, and stanzas are forwarded in canonical form.
- **R13** Addresses: `jid-malformed`, `remote-server-not-found`, case rules.
- **R14** Message delivery follows the table, and errors are never answered with errors.
- **R15** Presence: broadcast, probing on arrival, priority, directed presence.
- **R16** A departing session is announced as unavailable.
- **R17** The roster.
- **R18** STARTTLS, with no sign-in before it, and no plaintext injection.
- **R19** Connection, size, queue and time limits; a slow consumer does not delay others.
- **R20** Configuration, precedence, validation and exit codes.
- **R21** Ctrl-C sends `system-shutdown` and exits 0.

## Limits and timeouts

| Limit | Default |
|---|---|
| First-level element | 65536 bytes |
| Nesting depth | 32 |
| Connections | 1024 |
| Sessions per account | 5 |
| Queued stanzas per client | 256 |
| Failed sign-ins per connection | 3 |
| Handshake, idle, write | 30 s, 600 s, 10 s |

## Errors and exit codes

| Status | Meaning | Examples |
|---|---|---|
| 0 | Success | stopped on Ctrl-C; `parse` reached `CLOSE` |
| 1 | The system refused, or the input is bad | cannot bind the address; `parse` found an error |
| 2 | Something is wrong with what you gave the program | unknown flag, value out of range, bad configuration, unreadable certificate |

Error messages go to standard error, say what was being attempted, and never include a Rust panic.

## Acceptance criteria

- `cargo run -p draugr-harness -- 58 --bin <path to palaver>` passes every stage.
- A client library (for example [slixmpp](https://slixmpp.readthedocs.io), in Python) can connect with STARTTLS, sign in, see who is online and exchange messages.
- Unit tests cover the parser (including every split of a sample stream into two pieces), addresses, and every routing rule, without sockets or sleeping.
- Integration tests run the server on a port chosen by the system.
- No task waits on a network write while it holds, or is, the shared state.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
- No `unwrap`, `expect` or panic is reachable from input or I/O.
