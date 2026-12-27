# 32. DHCP server and test client: specification

## Scope

You build one program, `lessor`, that is both a server and a test client for the **Dynamic Host Configuration Protocol** (DHCP). A machine that has just joined a network has no IP address. DHCP is how it asks for one: a server lends it an address for a limited time, called a **lease**, together with the settings it needs, such as the subnet mask, the router and the DNS servers.

DHCP is defined by [RFC 2131](https://www.rfc-editor.org/rfc/rfc2131) (the protocol) and [RFC 2132](https://www.rfc-editor.org/rfc/rfc2132) (the options). Later RFCs change details, and this spec includes three of them: [RFC 6842](https://www.rfc-editor.org/rfc/rfc6842) (the server echoes the client identifier), [RFC 3396](https://www.rfc-editor.org/rfc/rfc3396) (split options are joined) and the 300 byte minimum message of [RFC 1542](https://www.rfc-editor.org/rfc/rfc1542).

**Implemented:** all eight message types; allocation from an address pool; offers, leases, renewal, release, decline and inform; the lease database on disk; the options a client needs to configure itself; a client with retransmission and exponential backoff; a configuration file and a clean shutdown.

**Left out:**

- **Relay agents.** A message whose `giaddr` field is not zero is dropped. So `lessor` serves only its own network segment.
- **Unicast to a client that has no address yet.** RFC 2131 section 4.1 asks a server to address the reply to the client's hardware address. That needs ARP or raw sockets, which `std` does not have. The same section allows a broadcast instead, and `lessor` broadcasts.
- **Probing an address before offering it** (with ICMP echo, section 2.2) and the client's ARP check before using it (section 4.4.1). Both need raw sockets.
- **Configuring the machine.** The client prints what it was given. It never changes an interface, a route or a resolver.
- **The renewing daemon.** The client does one exchange and exits. It sends renewals when you ask, not on a timer.
- **Hardware other than Ethernet.** `htype` must be 1 and `hlen` 6.
- **BOOTP** clients (messages with no message type option), static reservations, client classes, vendor options, boot files, and IPv6 ([DHCPv6](https://www.rfc-editor.org/rfc/rfc8415) is a different protocol).
- **Option overload on output.** The server's replies are always small enough not to need it. It does read overloaded messages.
- **The exact lease expiry rule of section 4.3.1** for a `DHCPDISCOVER` from a client that already holds a lease. `lessor` decides the lease time the same way for everyone.

The RFCs define what goes over the network. The command line, the output, the files, the defaults, the limits, the message texts, the order of options and the destination rule for test clients are this tutorial's own rules.

> **Warning.** A second DHCP server on a network hands out wrong settings and can cut every machine on it off. Run `lessor` on `127.0.0.1`, which is the default, or on an isolated network that you own, such as a virtual machine's host-only network. Never run it on a shared or office network.

## Command line

```text
lessor serve    [--host <IP>] [--port <PORT>] [--client-port <PORT>] [--server-id <IP>]
                [--pool-start <IP>] [--pool-end <IP>] [--subnet-mask <IP>]
                [--router <IP>]... [--dns <IP>]... [--domain <NAME>]
                [--lease-time <SECS>] [--offer-time <SECS>]
                [--lease-file <FILE>] [--config <FILE>]
lessor discover [client options] [--request <IP>] [--lease-time <SECS>]
lessor lease    [client options] [--request <IP>] [--lease-time <SECS>]
lessor renew    <ADDRESS> [client options] [--lease-time <SECS>]
lessor verify   <ADDRESS> [client options]
lessor inform   <ADDRESS> [client options]
lessor release  <ADDRESS> [client options] [--server-id <IP>]
lessor decline  <ADDRESS> [client options] [--server-id <IP>]
lessor leases   [--lease-file <FILE>] [--config <FILE>]
lessor --help | --version

client options:
                [--server <IP>] [--port <PORT>] [--bind <IP>] [--bind-port <PORT>]
                [--mac <MAC>] [--client-id <TEXT>] [--hostname <NAME>] [--broadcast]
                [--timeout-ms <MS>] [--retries <N>] [--config <FILE>]
```

| Command | Effect | Messages |
|---|---|---|
| `serve` | Lend addresses from a pool | |
| `discover` | Ask what a server would offer, and take nothing | `DHCPDISCOVER` → `DHCPOFFER` |
| `lease` | Get an address | `DISCOVER`, `OFFER`, `REQUEST`, `ACK` |
| `renew` | Extend the lease on `ADDRESS` | `REQUEST` → `ACK` |
| `verify` | Ask, as after a reboot, whether `ADDRESS` is still yours | `REQUEST` → `ACK` |
| `inform` | You already have `ADDRESS`; ask only for the settings | `INFORM` → `ACK` |
| `release` | Give `ADDRESS` back | `RELEASE` |
| `decline` | Report that `ADDRESS` is already in use by someone else | `DECLINE` |
| `leases` | Print the lease file, without any network traffic | |

### Server flags

| Flag | Environment variable | Default | Allowed |
|---|---|---|---|
| `--host` | `LESSOR_HOST` | `127.0.0.1` | an IPv4 address to listen on |
| `--port` | `LESSOR_PORT` | `6767` | 1 to 65535 |
| `--client-port` | none | `6868` | 1 to 65535, the port DHCP clients use |
| `--server-id` | none | the value of `--host` | an IPv4 address; required when `--host` is `0.0.0.0` |
| `--pool-start` | none | `192.168.50.100` | first address to lend |
| `--pool-end` | none | `192.168.50.199` | last address to lend |
| `--subnet-mask` | none | `255.255.255.0` | a contiguous mask |
| `--router` | none | none | at most 4 addresses; repeat the flag |
| `--dns` | none | none | at most 4 addresses; repeat the flag |
| `--domain` | none | none | 1 to 64 printable ASCII characters, no spaces |
| `--lease-time` | `LESSOR_LEASE_TIME` | `3600` | 1 to 31536000 seconds |
| `--offer-time` | none | `60` | 1 to 3600 seconds, how long an offer is held |
| `--lease-file` | `LESSOR_LEASE_FILE` | `lessor.leases` | a path |
| `--config` | `LESSOR_CONFIG` | none | path to a TOML file |

These must also hold, or `serve` exits with code 2: the pool start is not above the pool end; both are in the same subnet under the mask; the pool holds at most 65536 addresses; neither the server identifier nor any router lies inside the pool.

### Client flags

| Flag | Environment variable | Default | Allowed |
|---|---|---|---|
| `--server` | `LESSOR_SERVER` | `127.0.0.1` | an IPv4 address to send to |
| `--port` | `LESSOR_PORT` | `6767` | 1 to 65535, the server's port |
| `--bind` | none | `127.0.0.1` | the local address |
| `--bind-port` | none | `0` | 0 to 65535, the local port; 0 lets the system choose |
| `--mac` | `LESSOR_MAC` | `02:00:00:00:00:01` | six hex pairs separated by `:` |
| `--client-id` | none | none | 1 to 63 bytes of text, sent as option 61 |
| `--hostname` | none | none | 1 to 63 printable ASCII characters, no spaces |
| `--broadcast` | none | off | set the broadcast flag in the message |
| `--request` | none | none | the address you would like (option 50) |
| `--lease-time` | none | none | the lease you would like, in seconds (option 51) |
| `--server-id` | none | the value of `--server` | the server a release or decline is meant for |
| `--timeout-ms` | none | `4000` | 50 to 64000, the first wait for a reply |
| `--retries` | none | `3` | 0 to 8 |

If `--server` is `255.255.255.255`, the client turns on broadcasting on its socket.

### Output

Standard output carries results only. Logs and errors go to stderr, and `RUST_LOG` controls logging (default level `info`).

`discover`, `lease`, `renew`, `verify` and `inform` print what the server sent, one `name: value` line each, in this order. A line is left out when the reply has no such value.

```text
address: 192.168.50.100
server: 127.0.0.1
subnet-mask: 255.255.255.0
router: 192.168.50.1
dns: 192.168.50.1 1.1.1.1
domain: lab.test
lease-time: 3600
renew-after: 1800
rebind-after: 3150
```

`address` comes from `yiaddr` (`inform` has none), `server` from option 54, `router` and `dns` from options 3 and 6 with addresses separated by one space, `domain` from option 15 with every byte that is not printable ASCII shown as `?`, and the last three from options 51, 58 and 59.

`release` prints `released <ADDRESS>` and `decline` prints `declined <ADDRESS>`.

`leases` prints one line per record, sorted by address, with fields separated by one space: `<address> <client> <state> <hostname> <seconds-left>`. `state` is `bound`, `expired` (a bound record whose time has passed), `released` or `declined`. `seconds-left` is `0` unless the state is `bound` or `declined`. An empty or missing file prints nothing.

## Configuration

`--config` (or `LESSOR_CONFIG`) names a TOML file. No file is read unless one is named. A named file that cannot be read is an error.

```toml
# lessor.toml
[server]
host = "127.0.0.1"
port = 6767
client_port = 6868
server_id = "127.0.0.1"
pool_start = "192.168.50.100"
pool_end = "192.168.50.199"
subnet_mask = "255.255.255.0"
routers = ["192.168.50.1"]
dns = ["192.168.50.1", "1.1.1.1"]
domain = "lab.test"
lease_time = 3600
offer_time = 60
lease_file = "lessor.leases"

[client]
server = "127.0.0.1"
port = 6767
mac = "02:00:00:00:00:01"
timeout_ms = 4000
retries = 3
```

`serve` and `leases` use `[server]`; the other commands use `[client]`. Both tables and every key are optional. An unknown table or key, a value of the wrong type or a value outside the allowed range is an error that names the file and the key.

For each setting, the first of these that is present wins: **flag, environment variable, configuration file, default**. A `--router` or `--dns` flag replaces the whole list from the file.

## Protocol

### Overview

There are two roles. A **server** waits for datagrams on UDP port **67**. A **client** listens on UDP port **68**. Both ports need administrator rights, so `lessor` uses **6767** and **6868** by default.

The client always speaks first. Every message, in both directions, has the same layout. An option inside it says which of eight **message types** it is. The usual first conversation is four datagrams, often remembered as DORA:

```text
client                                        server
  |  DHCPDISCOVER  "is there a server?"         |
  |-------------------------------------------->|
  |  DHCPOFFER     "you can have .100"          |
  |<--------------------------------------------|
  |  DHCPREQUEST   "I take .100, from you"      |
  |-------------------------------------------->|
  |  DHCPACK       "it is yours for 3600 s"     |
  |<--------------------------------------------|
```

On a real network the client's messages are **broadcast**, sent to every machine at once (`255.255.255.255`), because the client has neither an address nor the server's. That is why `DHCPREQUEST` names the chosen server: other servers that made an offer see that they were not picked. There is no connection and no closing handshake. A lease that is never renewed simply runs out.

### Message format

A message is one UDP datagram. All integers are **big-endian**.

```text
 0                   1                   2                   3
 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1
+---------------+---------------+---------------+---------------+
|     op (1)    |   htype (1)   |   hlen (1)    |   hops (1)    |
+---------------+---------------+---------------+---------------+
|                            xid (4)                            |
+-------------------------------+-------------------------------+
|           secs (2)            |           flags (2)           |
+-------------------------------+-------------------------------+
|                          ciaddr (4)                           |
+---------------------------------------------------------------+
|                          yiaddr (4)                           |
+---------------------------------------------------------------+
|                          siaddr (4)                           |
+---------------------------------------------------------------+
|                          giaddr (4)                           |
+---------------------------------------------------------------+
|                          chaddr (16)                          |
+---------------------------------------------------------------+
|                          sname (64)                           |
+---------------------------------------------------------------+
|                          file (128)                           |
+---------------------------------------------------------------+
|                    magic cookie (4), options                  |
+---------------------------------------------------------------+
```

| Offset | Size | Field | Meaning and allowed values |
|---|---|---|---|
| 0 | 1 | `op` | 1 = request (from a client), 2 = reply (from a server) |
| 1 | 1 | `htype` | hardware type; 1 = Ethernet |
| 2 | 1 | `hlen` | length of the hardware address; 6 |
| 3 | 1 | `hops` | 0; used by relay agents |
| 4 | 4 | `xid` | transaction ID, a random number chosen by the client and copied into replies |
| 8 | 2 | `secs` | seconds since the client began; `lessor` sends 0 |
| 10 | 2 | `flags` | the top bit (`0x8000`) is the **broadcast** flag; the rest is 0 |
| 12 | 4 | `ciaddr` | the client's address, only when it already has one and is using it |
| 16 | 4 | `yiaddr` | "your" address: the one the server gives |
| 20 | 4 | `siaddr` | address of a boot server; `lessor` sends 0 |
| 24 | 4 | `giaddr` | relay agent address; 0 here |
| 28 | 16 | `chaddr` | client hardware address, first `hlen` bytes; the rest is 0 |
| 44 | 64 | `sname` | server name, or more options (see overload); `lessor` sends zeros |
| 108 | 128 | `file` | boot file name, or more options; `lessor` sends zeros |
| 236 | 4 | cookie | `63 82 53 63`, which marks what follows as options |
| 240 | | options | see below |

#### Options

After the cookie comes a list of options. Each is a **code** byte, a **length** byte and that many bytes of value. Two codes are only one byte long, with no length: **0** (pad, ignored) and **255** (end).

| Code | Name | Length | Value |
|---|---|---|---|
| 0 | pad | none | |
| 1 | subnet mask | 4 | address |
| 3 | router | 4 per address | addresses |
| 6 | DNS servers | 4 per address | addresses |
| 12 | host name | 1 or more | text |
| 15 | domain name | 1 or more | text |
| 50 | requested IP address | 4 | address |
| 51 | lease time | 4 | seconds, unsigned |
| 52 | option overload | 1 | 1: `file` holds options; 2: `sname`; 3: both |
| 53 | message type | 1 | see [Message types](#message-types) |
| 54 | server identifier | 4 | the server's address |
| 55 | parameter request list | 1 or more | option codes the client wants |
| 56 | message | 1 or more | text explaining a `DHCPNAK` |
| 58 | renewal time, T1 | 4 | seconds |
| 59 | rebinding time, T2 | 4 | seconds |
| 61 | client identifier | 2 or more | opaque bytes that name the client |
| 255 | end | none | |

Codes not in this table are skipped, using their length.

#### Reading options

1. Read the options field first, up to the end option.
2. If it held option 52, read `file` (values 1 and 3), then `sname` (values 2 and 3), each in the same way, from the first byte of the field.
3. Each region that is read must contain an end option. What follows the end option is ignored.
4. When a code appears more than once, its values are joined in the order read, and the result is treated as one option ([RFC 3396](https://www.rfc-editor.org/rfc/rfc3396)). Lengths are checked after joining.

### Framing

One datagram is one message. UDP never splits or merges datagrams, so there is no framing to do, but the program must check every length it reads against the end of the datagram.

- Every message `lessor` sends is padded with zero bytes after the end option to at least **300 bytes**.
- It accepts messages from **240** to **1500** bytes. A shorter or longer datagram is dropped. It does not require padding on input.

### Message types

Option 53 holds one of these.

| Value | Name | Direction | Meaning |
|---|---|---|---|
| 1 | `DHCPDISCOVER` | client → server | find servers |
| 2 | `DHCPOFFER` | server → client | here is an address you could have |
| 3 | `DHCPREQUEST` | client → server | I want this address |
| 4 | `DHCPDECLINE` | client → server | that address is already in use |
| 5 | `DHCPACK` | server → client | yes, with these settings |
| 6 | `DHCPNAK` | server → client | no |
| 7 | `DHCPRELEASE` | client → server | I am done with my address |
| 8 | `DHCPINFORM` | client → server | I have an address; send me the settings |

### What the client sends

Every client message has `op` 1, `htype` 1, `hlen` 6, `hops` 0, a random `xid`, `secs` 0, its MAC in `chaddr`, zeros in `yiaddr`, `siaddr`, `giaddr`, `sname` and `file`, and the flags `0x8000` only with `--broadcast`. Its options come in the order of this table, ending with option 255.

| Message | `ciaddr` | 53 | 61 | 50 | 54 | 51 | 12 | 55 |
|---|---|---|---|---|---|---|---|---|
| `discover`, and the first step of `lease` | 0 | 1 | a | if `--request` | no | a | a | yes |
| `REQUEST` of `lease` | 0 | 3 | a | the offered address | from the offer | a | a | yes |
| `renew` | `ADDRESS` | 3 | a | no | no | a | a | yes |
| `verify` | 0 | 3 | a | `ADDRESS` | no | no | a | yes |
| `inform` | `ADDRESS` | 8 | a | no | no | no | a | yes |
| `release` | `ADDRESS` | 7 | a | no | `--server-id` | no | no | no |
| `decline` | 0 | 4 | a | `ADDRESS` | `--server-id` | no | no | no |

"a" means: present when the matching flag is given. The value of option 61 is one zero byte (the "type" for "not a hardware address") followed by the text of `--client-id`. Option 55 is always the four codes `1, 3, 6, 15`.

The `REQUEST` of `lease` uses the same `xid` as the `DISCOVER`.

#### Which replies the client accepts

A datagram is accepted only if it parses, has `op` 2, the client's `xid` and `chaddr`, a message type that answers the request, and option 54. An `OFFER` also needs a non-zero `yiaddr`. If the reply carries option 61, it must equal the one the client sent, and if the client sent none, the reply must have none. Every other datagram is ignored, and the client goes on waiting. An `OFFER` answers `DISCOVER`; an `ACK` or `NAK` answers `REQUEST`; an `ACK` answers `INFORM`. In `lease`, the `ACK` or `NAK` must also name the same server as the offer.

### What the server sends

Every reply has `op` 2, `htype` 1, `hlen` 6, `hops` 0, `secs` 0, and the client's `xid`, `flags`, `giaddr` and `chaddr`; `siaddr`, `sname` and `file` are zeros.

| Field | `OFFER` | `ACK` to `REQUEST` | `ACK` to `INFORM` | `NAK` |
|---|---|---|---|---|
| `ciaddr` | 0 | from the request | from the request | 0 |
| `yiaddr` | the address | the address | 0 | 0 |

The options come **in this order**, ending with 255:

| Option | `OFFER` | `ACK` to `REQUEST` | `ACK` to `INFORM` | `NAK` |
|---|---|---|---|---|
| 53 message type | 2 | 5 | 5 | 6 |
| 54 server identifier | yes | yes | yes | yes |
| 51 lease time | yes | yes | no | no |
| 58 T1 | yes | yes | no | no |
| 59 T2 | yes | yes | no | no |
| 1, 3, 6, 15 settings | yes | yes | yes | no |
| 56 message | no | no | no | yes |
| 61 echoed | if the client sent it | if the client sent it | if the client sent it | if the client sent it |

**Which settings, in which order.** A setting can be sent only if the server has it: the subnet mask always, routers, DNS servers and the domain only when configured.

- If the client sent option 55, send the settings it lists, **in its order**, each once. If both the mask (1) and the router (3) are sent, move the mask in front of the router ([RFC 2132 section 3.3](https://www.rfc-editor.org/rfc/rfc2132#section-3.3)).
- Without option 55, send all the server has, in the order 1, 3, 6, 15.

**Lease time.** The granted time is the client's option 51, limited to at most `--lease-time` and at least 1. Without option 51 it is `--lease-time`. T1 is half the granted time and T2 seven eighths of it, both rounded down.

**NAK texts** (option 56), one of:

| Text | When |
|---|---|
| `address not available` | the requested address is outside the pool, declined, or held or offered to someone else |
| `wrong network` | the address is not in the server's subnet |
| `address does not match lease` | the server's record for this client names another address |

### Where the reply goes

Let *source* be the address and port the request came from.

1. If the source port is **not** the client port (`--client-port`), reply to the source. A real client always sends from the client port, so this rule only ever applies to test programs, which bind any port they like. It is what lets you try everything on `127.0.0.1`.
2. Otherwise, a `NAK` is broadcast to `255.255.255.255` on the client port.
3. Otherwise, if `ciaddr` is not zero, send to `ciaddr` on the client port.
4. Otherwise broadcast to `255.255.255.255` on the client port, whether or not the broadcast flag is set.

A reply that cannot be sent is logged and the server carries on.

### Identifying a client

A client is identified by the value of option 61 if it sends one, and by its hardware address otherwise. In logs, in the lease file and in `leases` output these are written `id:<hex>`, for example `id:00616263`, and `mac:02:00:00:00:00:01`, both in lower case.

### Choosing an address

An address is **free for a client** if it is in the pool, is not declined, is not bound (unexpired) to another client, and is not on offer to another client. For a `DISCOVER`, take the first that applies:

1. the address of the client's current offer or unexpired lease;
2. the address in the client's expired or released record, if free;
3. the address in option 50, if free;
4. the lowest free address that has no record at all;
5. the free address whose record ran out or was released longest ago, taking the lowest if two are equal.

If there is none, send nothing and log `no free address`. When an address goes to a new client, the old record for it is removed.

An offer is held in memory for `--offer-time` seconds. It does not go into the lease file, and it does not change a lease the client already has.

### Handling `DHCPREQUEST`

Which fields are present tells you why the client asks ([section 4.3.2](https://www.rfc-editor.org/rfc/rfc2131#section-4.3.2)).

| Option 54 | Option 50 | `ciaddr` | Client state | Server action |
|---|---|---|---|---|
| this server | present | 0 | **selecting** | `ACK` if the requested address is free for the client, else `NAK address not available` |
| another server | any | any | selecting someone else | forget this server's offer to the client; send nothing |
| absent | present | 0 | **rebooting** (`verify`) | see below |
| absent | absent | not 0 | **renewing** or rebinding | see below |
| any other combination | | | invalid | drop |

**Rebooting.** In order:

1. If option 50 is not in the server's subnet: `NAK wrong network`.
2. If the server has no record for this client: **send nothing**. Another server may know it.
3. If the record names another address: `NAK address does not match lease`.
4. If the address is not free for the client (for example declined): `NAK address not available`.
5. Otherwise `ACK`.

**Renewing.** In order:

1. If the server has a record for this client: `NAK address does not match lease` if it names an address other than `ciaddr`; otherwise `ACK` if the address is free for the client, else `NAK address not available`.
2. If there is no record and another client holds `ciaddr` (bound and unexpired): `NAK address not available`.
3. Otherwise send nothing.

Every `ACK` to a `REQUEST` creates or replaces the client's record: the address, `bound`, the client's host name, and an expiry of the current time rounded **up** to a whole second plus the granted time. A record is expired once the clock reaches that second, so a lease is never cut short. A client has at most one record, so its old one goes. The offer to the client is forgotten.

**The record is written to disk before the `ACK` is sent.** If it cannot be written, send nothing and log the error.

### Handling the other messages

- **`DHCPDECLINE`.** Needs option 54 naming this server and option 50. If option 50 is the address in the client's record or offer, the record is replaced by a `declined` record for that address, with no client, which expires 86400 seconds from now. Nothing is sent.
- **`DHCPRELEASE`.** Needs option 54 naming this server. If `ciaddr` is the address of the client's `bound` record, the record becomes `released`, expiring now. Nothing is sent.
- **`DHCPINFORM`.** Needs a non-zero `ciaddr`. Reply with an `ACK` carrying settings only. Nothing is recorded.

A message that does not meet these conditions is dropped.

### The lease file

A text file, one record per line, sorted by address, each line ending with a line feed:

```text
<address> <client> <state> <expires> <hostname>
192.168.50.100 mac:02:00:00:00:00:01 bound 4102444800 laptop
192.168.50.101 id:00616263 released 1766736000 -
192.168.50.102 - declined 4102444800 -
```

`state` is `bound`, `released` or `declined`. `expires` is a Unix time in seconds. A missing client or host name is `-`. A host name is recorded only if it is 1 to 63 printable ASCII characters without spaces; otherwise `-`.

The file is replaced as a whole: write a new file beside it, flush it to disk, then rename it over the old one, so that a crash leaves either the old contents or the new ones. It is read once, when the server starts. A missing file means no records. A line that does not have this form, or two lines with the same address or the same client, make `serve` and `leases` fail with exit code 1, naming the line number. Records for addresses outside the pool are kept but never used.

### States

The server keeps one small state machine per address.

```text
            DISCOVER                    REQUEST (ACK)
   free ───────────────► offered ───────────────────────► bound
    ▲                       │                              │
    │   offer time passes,  │        RELEASE ──► released ─┤
    │   or another server   │        lease time passes ──► expired
    └───────────────────────┘        DECLINE ──► declined
```

`released` and `expired` addresses are free again, but the server remembers whose they were. A `declined` address returns after 86400 seconds. A message that makes no sense in the current state is answered with a `NAK` or ignored, as described above; it never changes a record.

### Timing

The server only reacts; it has no timers except the expiry of offers and leases, which it checks against the clock when it needs to.

The **client** is responsible for retransmission ([section 4.1](https://www.rfc-editor.org/rfc/rfc2131#section-4.1)). For each request:

- Send it, and wait for `--timeout-ms` plus a random amount from minus to plus `min(1000, wait / 4)` milliseconds.
- If no acceptable reply came, send the **same bytes** again and double the wait (before the random part), but not beyond 64000 ms.
- After `--retries` retransmissions, give up.

With the defaults the waits are about 4, 8, 16 and 32 seconds. A datagram that is ignored does not restart the wait. In `lease`, the `REQUEST` starts again from `--timeout-ms`. `release` and `decline` are sent once, since nothing answers them.

### Example sessions

Dumps show 16 bytes per line. A line with `*` stands for lines of zeros, as in `xxd` or `hexdump`.

#### A first lease

The client runs `lessor lease --hostname laptop` against a server started with `--router 192.168.50.1 --dns 192.168.50.1 --domain lab.test`. The `xid` happens to be `12 34 56 78`.

**C: `DHCPDISCOVER`** (300 bytes)

```text
00000000  01 01 06 00 12 34 56 78  00 00 00 00 00 00 00 00
00000010  00 00 00 00 00 00 00 00  00 00 00 00 02 00 00 00
00000020  00 01 00 00 00 00 00 00  00 00 00 00 00 00 00 00
00000030  00 00 00 00 00 00 00 00  00 00 00 00 00 00 00 00
*
000000e0  00 00 00 00 00 00 00 00  00 00 00 00 63 82 53 63
000000f0  35 01 01 0c 06 6c 61 70  74 6f 70 37 04 01 03 06
00000100  0f ff 00 00 00 00 00 00  00 00 00 00 00 00 00 00
00000110  00 00 00 00 00 00 00 00  00 00 00 00 00 00 00 00
00000120  00 00 00 00 00 00 00 00  00 00 00 00
0000012c
```

| Bytes | Field |
|---|---|
| `01 01 06 00` | `op` request, Ethernet, 6 byte address, 0 hops |
| `12 34 56 78` | `xid` |
| `00 00 00 00` | `secs`, `flags` |
| 16 bytes of `00` | `ciaddr`, `yiaddr`, `siaddr`, `giaddr` |
| `02 00 00 00 00 01` + 10 × `00` | `chaddr` |
| 192 × `00` | `sname`, `file` |
| `63 82 53 63` | magic cookie |
| `35 01 01` | option 53: `DISCOVER` |
| `0c 06 6c 61 70 74 6f 70` | option 12: `laptop` |
| `37 04 01 03 06 0f` | option 55: mask, router, DNS, domain |
| `ff` | end |
| the rest | padding to 300 bytes |

**S: `DHCPOFFER`** (300 bytes)

```text
00000000  02 01 06 00 12 34 56 78  00 00 00 00 00 00 00 00
00000010  c0 a8 32 64 00 00 00 00  00 00 00 00 02 00 00 00
00000020  00 01 00 00 00 00 00 00  00 00 00 00 00 00 00 00
00000030  00 00 00 00 00 00 00 00  00 00 00 00 00 00 00 00
*
000000e0  00 00 00 00 00 00 00 00  00 00 00 00 63 82 53 63
000000f0  35 01 02 36 04 7f 00 00  01 33 04 00 00 0e 10 3a
00000100  04 00 00 07 08 3b 04 00  00 0c 4e 01 04 ff ff ff
00000110  00 03 04 c0 a8 32 01 06  04 c0 a8 32 01 0f 08 6c
00000120  61 62 2e 74 65 73 74 ff  00 00 00 00
0000012c
```

| Bytes | Field |
|---|---|
| `02 01 06 00` | `op` reply |
| `12 34 56 78 00 00 00 00` | the client's `xid`, `secs` 0, its `flags` |
| `00 00 00 00` | `ciaddr` |
| `c0 a8 32 64` | `yiaddr` 192.168.50.100 |
| 8 × `00` | `siaddr`, `giaddr` |
| `02 00 00 00 00 01` + 10 × `00` | `chaddr` |
| 192 × `00`, `63 82 53 63` | `sname`, `file`, cookie |
| `35 01 02` | option 53: `OFFER` |
| `36 04 7f 00 00 01` | option 54: server 127.0.0.1 |
| `33 04 00 00 0e 10` | option 51: 3600 s |
| `3a 04 00 00 07 08` | option 58: T1 1800 s |
| `3b 04 00 00 0c 4e` | option 59: T2 3150 s |
| `01 04 ff ff ff 00` | option 1: 255.255.255.0 |
| `03 04 c0 a8 32 01` | option 3: router 192.168.50.1 |
| `06 04 c0 a8 32 01` | option 6: DNS 192.168.50.1 |
| `0f 08 6c 61 62 2e 74 65 73 74` | option 15: `lab.test` |
| `ff` | end |

**C: `DHCPREQUEST`**: the header of the `DISCOVER`, then these options and padding.

```text
63 82 53 63  35 01 03  32 04 c0 a8 32 64  36 04 7f 00 00 01
0c 06 6c 61 70 74 6f 70  37 04 01 03 06 0f  ff
```

**S: `DHCPACK`**: the bytes of the `OFFER`, except option 53, which is `35 01 05`.

The client prints:

```text
address: 192.168.50.100
server: 127.0.0.1
subnet-mask: 255.255.255.0
router: 192.168.50.1
dns: 192.168.50.1
domain: lab.test
lease-time: 3600
renew-after: 1800
rebind-after: 3150
```

#### Renewing, verifying, informing, releasing

Only the parts that differ from the messages above are shown. All have the same 236 byte header layout.

| Exchange | Client sends | Server answers |
|---|---|---|
| `renew 192.168.50.100` | `ciaddr c0 a8 32 64`; options `35 01 03  37 04 01 03 06 0f  ff` | `ACK` with `ciaddr` and `yiaddr c0 a8 32 64` |
| `verify 192.168.50.100` | options `35 01 03  32 04 c0 a8 32 64  37 04 01 03 06 0f  ff` | `ACK` with `yiaddr c0 a8 32 64`, `ciaddr` 0 |
| `inform 192.168.50.7` | `ciaddr c0 a8 32 07`; options `35 01 08  37 04 01 03 06 0f  ff` | `ACK` with `yiaddr` 0 and options `35 01 05  36 04 7f 00 00 01  01 04 ff ff ff 00  ...  ff`, no 51, 58 or 59 |
| `release 192.168.50.100` | `ciaddr c0 a8 32 64`; options `35 01 07  36 04 7f 00 00 01  ff` | nothing |
| `decline 192.168.50.100` | options `35 01 04  32 04 c0 a8 32 64  36 04 7f 00 00 01  ff` | nothing |

### Error and edge-case examples

#### A refusal

The client requests `10.0.0.5` after a reboot (`verify 10.0.0.5`) from a server whose pool is in `192.168.50.0/24`.

**S: `DHCPNAK`**: `op` 2, the client's `xid` and `chaddr`, all four addresses zero, and then:

```text
63 82 53 63  35 01 06  36 04 7f 00 00 01
38 0d 77 72 6f 6e 67 20 6e 65 74 77 6f 72 6b  ff
```

Option 56 is `wrong network`. The client prints `server refused: wrong network` on stderr and exits with code 3.

#### A client identifier

With `--client-id abc` the client adds `3d 04 00 61 62 63` after option 53, and every reply ends `3d 04 00 61 62 63 ff`.

#### Dropped datagrams

Nothing is sent for any of these, and the server carries on:

| Datagram | Why |
|---|---|
| 239 bytes | shorter than the fixed header and cookie |
| 1501 bytes | too long |
| `op` 2 | a reply, not a request |
| `htype` 6 or `hlen` 16 | not Ethernet |
| `giaddr` not zero | relayed |
| cookie `00 00 00 00` | not DHCP |
| options `35 01 01` with no `ff` | unterminated |
| options `35 01 01 0c 40 61 ff` | option 12 claims 64 bytes, past the end |
| no option 53 | plain BOOTP |
| `35 01 00`, `35 01 09`, `35 02 01 01` | unknown type or wrong length |
| `35 01 02` | a client may not send an `OFFER` |
| `32 02 c0 a8` | option 50 must be 4 bytes |
| `3d 01 00`, or option 61 over 64 bytes | client identifier out of range |

#### Delivery

A message cannot be split across datagrams or share one with another message, so there is no partial read. Two datagrams sent back to back are two requests, handled one after the other and each answered. A datagram that was cut off on the way is just a short or unterminated one, and is dropped. A lost datagram is the client's problem: it retransmits, and the server answers a repeated `DISCOVER` or `REQUEST` the same way as the first.

## Behavior

- **R1** `--help` lists the commands and `--version` prints the name and version. No command, an unknown flag or a value out of range is a usage error.
- **R2** `serve` listens on UDP at `--host` and `--port` and logs `listening on <address>:<port>`. If it cannot, it exits with code 1, naming the address.
- **R3** Client messages have the layout and option order of [What the client sends](#what-the-client-sends), padded to 300 bytes, with a random `xid`.
- **R4** The client accepts only the replies described in [Which replies the client accepts](#which-replies-the-client-accepts).
- **R5** The client prints replies as described in [Output](#output).
- **R6** The server answers a `DISCOVER` with an `OFFER` as laid out in [What the server sends](#what-the-server-sends).
- **R7** The server drops every invalid datagram listed above and keeps serving.
- **R8** Options are read with overload and with repeated codes joined.
- **R9** Settings are sent as described under *Which settings, in which order*.
- **R10** The client identifier identifies the client and is echoed.
- **R11** Addresses are chosen as in [Choosing an address](#choosing-an-address); offers are held for `--offer-time`.
- **R12** `DHCPREQUEST` is handled as in [Handling `DHCPREQUEST`](#handling-dhcprequest).
- **R13** The lease time, T1 and T2 follow the rules above.
- **R14** Records are kept in the lease file, written before the `ACK`, and survive a restart.
- **R15** `leases` prints the records.
- **R16** `lease` performs the four step exchange with one `xid`.
- **R17** `renew` and `verify` send and report their exchanges.
- **R18** A `NAK` makes the client print `server refused: <message>` on stderr and exit with code 3.
- **R19** `release` and `decline` work at both ends.
- **R20** `inform` works at both ends.
- **R21** The client retransmits and gives up as in [Timing](#timing).
- **R22** Settings come from flags, environment, file and defaults, in that order, and are validated.
- **R23** Replies are addressed as in [Where the reply goes](#where-the-reply-goes).
- **R24** Ctrl-C makes `serve` exit with code 0.

## Limits and timeouts

| Limit | Value |
|---|---|
| Datagram size accepted | 240 to 1500 bytes |
| Datagram size sent | at least 300 bytes |
| Client identifier (option 61) | 2 to 64 bytes |
| Host name kept | 63 bytes |
| Domain name configured | 64 bytes |
| Routers, DNS servers | 4 each |
| Pool | 65536 addresses |
| Outstanding offers | one per client, at most one per pool address |
| Client wait | 4000 ms, doubling to at most 64000 ms |

These keep every reply within the 548 bytes that any client must accept, so `lessor` needs neither option overload nor the maximum message size option when sending. Because offers and records are tied to pool addresses, memory use is bounded however many datagrams arrive.

## Errors and exit codes

| Code | Meaning | Example message on stderr |
|---|---|---|
| 0 | success, or a clean shutdown | |
| 1 | a network or file error, or no reply | `error: no reply from 127.0.0.1:6767` |
| 2 | wrong usage or configuration | `error: pool start 192.168.50.9 is above pool end 192.168.50.2` |
| 3 | the server refused (`NAK`) | `server refused: address not available` |

A bad datagram never stops the server; it is logged at `debug` level.

## Acceptance criteria

- Every stage of the test harness passes.
- `lessor lease` against `lessor serve` on `127.0.0.1` prints a lease, and `lessor leases` shows it.
- After the server is restarted, the same client gets the same address.
- With no server, `lessor lease --timeout-ms 200 --retries 2` sends three identical messages and exits with code 1.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
