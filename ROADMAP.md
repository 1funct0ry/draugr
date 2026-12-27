# Roadmap

Draft order of the Draugr tutorials: 66 utilities in three levels of 22. Each one builds on those before it.

| Level                         | Tutorials | Focus                                              |
|-------------------------------|-----------|----------------------------------------------------|
| [Beginner](#beginner)         | 01-22     | Sockets, simple protocols, first concurrent servers |
| [Intermediate](#intermediate) | 23-44     | Stateful sessions, binary formats, persistence     |
| [Advanced](#advanced)         | 45-66     | Large protocols, async, distributed systems        |

Tutorials 01-48 use `std` for networking and concurrency. Tutorials 49-66 use `mio`, `tokio` and the async ecosystem.

Larger protocols are implemented as a documented subset; each `SPEC.md` states what is in and out.

## Beginner

| #  | Utility                          | Spec                 | Main new ideas                              |
|----|----------------------------------|----------------------|---------------------------------------------|
| 01 | Echo server + client             | RFC 862              | TCP, `Read`/`Write`, CLI, errors            |
| 02 | Discard + chargen                | RFC 863, 864         | Buffers, throughput, disconnects            |
| 03 | Quote of the day                 | RFC 865              | Threads per connection, config file         |
| 04 | Daytime/time server + client     | RFC 867, 868         | UDP, byte order, timeouts                   |
| 05 | UDP ping                         | RFC 862              | Loss, sequence numbers, round-trip stats    |
| 06 | netcat clone                     | none                 | Half-close, two-way copy                    |
| 07 | File transfer                    | own protocol         | Length-prefixed framing, checksums          |
| 08 | Port scanner                     | none                 | `connect_timeout`, thread pool, channels    |
| 09 | Ident server + client            | RFC 1413             | Request parsing, error replies              |
| 10 | WHOIS client + server            | RFC 3912             | DNS resolution, referrals                   |
| 11 | Finger client + server           | RFC 1288             | Line protocols, input sanitizing            |
| 12 | Gopher server + client           | RFC 1436             | Menus, serving files, path safety           |
| 13 | DICT server + client             | RFC 2229             | Status codes, multi-line responses          |
| 14 | HTTP client (curl-like)          | RFC 9110, 9112       | Headers, chunked bodies, redirects          |
| 15 | HTTP static file server          | RFC 9110, 9112       | Keep-alive, content types, limits           |
| 16 | Key-value store                  | own protocol         | Shared state, `Mutex`, `RwLock`             |
| 17 | Chat server                      | own protocol         | Broadcast, graceful shutdown                |
| 18 | Syslog sender + collector        | RFC 5424, 5426, 6587 | Structured messages, UDP and TCP transports |
| 19 | SNTP client + server             | RFC 5905             | Binary layouts, clock offset                |
| 20 | TCP port forwarder               | none                 | Relaying, connection limits                 |
| 21 | LAN peer discovery               | own protocol         | Broadcast, multicast, presence              |
| 22 | POP3 client                      | RFC 1939             | Client state machines, dot-stuffing         |

## Intermediate

| #  | Utility                          | Spec                 | Main new ideas                                |
|----|----------------------------------|----------------------|-----------------------------------------------|
| 23 | TFTP client + server             | RFC 1350             | Reliability over UDP, retransmission          |
| 24 | SMTP server                      | RFC 5321, 5322       | Session state, spooling, limits               |
| 25 | POP3 server                      | RFC 1939             | Mailbox locking, serving the SMTP spool       |
| 26 | Mail sender with attachments     | RFC 2045, 4954       | MIME, encodings, SMTP AUTH                    |
| 27 | IMAP server                      | RFC 9051             | Tagged commands, literals, flags              |
| 28 | NNTP server                      | RFC 3977             | Article storage and indexing                  |
| 29 | FTP server + client              | RFC 959, 2428        | Separate control and data connections         |
| 30 | IRC server                       | RFC 2812             | Channels, routing, keepalives                 |
| 31 | DNS resolver + server            | RFC 1034, 1035       | Binary parsing, compression, caching          |
| 32 | DHCP server + test client        | RFC 2131, 2132       | Leases, broadcast, persistence                |
| 33 | SOCKS5 proxy                     | RFC 1928, 1929       | Negotiation, authentication, backpressure     |
| 34 | HTTP caching proxy               | RFC 9110, 9111       | `CONNECT`, cache freshness and validation     |
| 35 | WebSocket server + client        | RFC 6455             | Upgrade handshake, framing, masking           |
| 36 | Memcached clone                  | memcached text       | LRU eviction, compare-and-swap                |
| 37 | Redis clone                      | RESP                 | Incremental framing, expiry, persistence      |
| 38 | STOMP message broker             | STOMP 1.2            | Queues, topics, acknowledgements              |
| 39 | RPC framework                    | JSON-RPC 2.0         | Request IDs, pipelining, dispatch             |
| 40 | STUN client + server             | RFC 8489             | NAT, address discovery                        |
| 41 | RADIUS server + test client      | RFC 2865             | Shared secrets, attribute encoding            |
| 42 | Modbus TCP simulator + client    | Modbus TCP           | Industrial protocols, register models         |
| 43 | SNMP agent + manager             | RFC 1901, 3416       | ASN.1 BER encoding, object identifiers        |
| 44 | LDAP directory server            | RFC 4511, 4515       | BER at scale, search filters, trees           |

## Advanced

### Large protocols with `std`

| #  | Utility                          | Spec                 | Main new ideas                                |
|----|----------------------------------|----------------------|-----------------------------------------------|
| 45 | BitTorrent client                | BEP 3, 15            | Peer-to-peer, piece scheduling, hashing       |
| 46 | Git clone client                 | Git pack protocol    | Packet lines, packfiles, delta decoding       |
| 47 | Network block device server      | NBD protocol         | Concurrent requests, data integrity           |
| 48 | BGP speaker                      | RFC 4271             | Peering state machine, route tables           |

### Async and distributed systems

| #  | Utility                          | Spec                 | Main new ideas                                |
|----|----------------------------------|----------------------|-----------------------------------------------|
| 49 | Event-loop echo server           | none                 | `mio`, readiness, non-blocking I/O            |
| 50 | Async echo and chat              | own protocol         | `tokio`, tasks, `select!`, cancellation       |
| 51 | Load balancer / reverse proxy    | RFC 9110             | Health checks, pooling, metrics               |
| 52 | TLS terminating proxy            | RFC 9846             | `tokio-rustls`, certificates, SNI             |
| 53 | Encrypted DNS forwarder          | RFC 7858, 8484       | DNS over TLS and HTTPS                        |
| 54 | mDNS service discovery           | RFC 6762, 6763       | Multicast DNS, socket options                 |
| 55 | CoAP server + client             | RFC 7252             | Constrained devices, confirmable messages     |
| 56 | MQTT broker                      | MQTT 3.1.1           | Delivery guarantees, `ratatui` dashboard      |
| 57 | AMQP broker                      | AMQP 0-9-1           | Exchanges, bindings, channel multiplexing     |
| 58 | XMPP server                      | RFC 6120             | Streaming XML, SASL, federation concepts      |
| 59 | SIP registrar + RTP sender       | RFC 3261, 3550       | Signalling, media timing, jitter              |
| 60 | HTTP/2 server                    | RFC 9113, 7541       | Stream multiplexing, flow control, HPACK      |
| 61 | QUIC file transfer               | RFC 9000             | `quinn`, streams, connection migration        |
| 62 | SQL server front end             | PostgreSQL protocol  | Extended queries, authentication              |
| 63 | Partitioned log broker           | Kafka protocol       | Append-only logs, offsets, consumer groups    |
| 64 | Cluster membership agent         | SWIM paper           | Gossip, failure detection                     |
| 65 | Replicated key-value store       | Raft paper           | Consensus, log replication, fault testing     |
| 66 | Sharded transactional store      | own protocol         | Consistent hashing, two-phase commit          |
