# 43. SNMP agent and manager

You will build `ratatosk`, both ends of **SNMP**, the protocol that monitoring systems use to ask routers, switches, printers and servers how they are doing. The agent answers questions, the manager asks them, and the agent can speak up on its own.

When you are done, one terminal runs the agent:

```console
$ ratatosk agent --write-community private --trap 127.0.0.1:1162
[2026-12-26T09:00:00Z INFO  ratatosk::agent] listening on 127.0.0.1:1161
```

and another asks it things:

```console
$ ratatosk get 1.3.6.1.2.1.1.1.0
1.3.6.1.2.1.1.1.0 = STRING: "ratatosk SNMP agent"
$ ratatosk set --community private 1.3.6.1.2.1.1.5.0 s lab-router
1.3.6.1.2.1.1.5.0 = STRING: "lab-router"
$ ratatosk walk 1.3.6.1.2.1.11
1.3.6.1.2.1.11.1.0 = Counter32: 3
1.3.6.1.2.1.11.3.0 = Counter32: 0
1.3.6.1.2.1.11.4.0 = Counter32: 0
1.3.6.1.2.1.11.5.0 = Counter32: 0
1.3.6.1.2.1.11.6.0 = Counter32: 0
```

The standard Net-SNMP tools (`snmpget`, `snmpwalk`, `snmpset`) work against it too, because every byte follows the real protocol.

**Level:** Intermediate · **Protocol:** SNMPv2c, [RFC 1901](https://www.rfc-editor.org/rfc/rfc1901) and [RFC 3416](https://www.rfc-editor.org/rfc/rfc3416)

## You will learn

- **ASN.1 BER**: tag, length, value, the encoding under SNMP, LDAP and X.509 certificates
- **Object identifiers**: base-128 numbers and lexicographic order
- **Recursive parsing of hostile input**, with a depth limit
- **A sorted map as a protocol engine**: GetNext and GetBulk as range queries
- **Two-phase updates**: validate everything, then change everything
- **Request and reply over UDP**, seen from a client that must not trust what comes back

## Before you start

- [Tutorial 31](https://github.com/1funct0ry/draugr/blob/main/tutorials/31-dns/README.md), or the same ground: binary parsing over UDP without panics.
- [Tutorial 19](https://github.com/1funct0ry/draugr/blob/main/tutorials/19-sntp/README.md), or the same ground: a client that matches replies and retries.
- A stable Rust toolchain with edition 2024, Rust 1.88 or newer.
- The Net-SNMP command line tools, for checking against real software. macOS has them; on Debian and Ubuntu install `snmp` and, for the receiver, `snmptrapd`. They are optional.
- A clone of the Draugr repository, which holds the test harness.

This guide does not assume you have code from earlier tutorials. You start from an empty directory.

> Keep the agent on `127.0.0.1`. A community string is a password sent in the clear.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
