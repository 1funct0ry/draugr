# 44. LDAP directory server

You will build `yggdrasil`, a server for **LDAP**, the protocol behind company address books, single sign-on and the user accounts of most large networks. It holds a tree of entries, answers searches with real filters, checks passwords, and saves every change to disk.

When you are done, one terminal runs the server:

```console
$ YGGDRASIL_ROOT_PASSWORD=secret yggdrasil serve --data directory.ldif
[2026-12-26T09:00:00Z INFO  yggdrasil::server] listening on 127.0.0.1:1389
```

and another uses it, with the standard OpenLDAP tools or with your own client:

```console
$ ldapwhoami -x -H ldap://127.0.0.1:1389 -D cn=admin,dc=example,dc=com -w secret
dn:cn=admin,dc=example,dc=com
$ yggdrasil search --base dc=example,dc=com '(&(uidNumber>=999)(cn=*love*))' cn
dn: uid=ada,ou=people,dc=example,dc=com
cn: Ada Lovelace

```

**Level:** Intermediate · **Protocol:** LDAPv3, [RFC 4511](https://www.rfc-editor.org/rfc/rfc4511), with search filters from [RFC 4515](https://www.rfc-editor.org/rfc/rfc4515)

## You will learn

- **BER at scale**: a binary protocol where every message is a tree of tags and lengths, both decoded and encoded, on a TCP stream
- **Search filters**: a recursive grammar, parsed from text, sent as bytes and evaluated with **three-valued logic**
- **Trees in a sorted map**: names as keys, so that subtrees are ranges and moving one is a re-keying
- **Canonical forms**: deciding when two differently written names are the same name
- **Atomic updates**: change a copy, save it, then swap it in
- **Access control**: passwords, and data that some connections must not even be able to guess at

## Before you start

- [Tutorial 43](https://github.com/1funct0ry/draugr/blob/main/tutorials/43-snmp/README.md), or the same ground: tags, lengths and integers in BER, parsed without panics.
- [Tutorial 16](https://github.com/1funct0ry/draugr/blob/main/tutorials/16-kv-store/README.md) and [tutorial 17](https://github.com/1funct0ry/draugr/blob/main/tutorials/17-chat/README.md), or the same ground: threads sharing state behind locks, and graceful shutdown.
- A stable Rust toolchain with edition 2024, Rust 1.88 or newer.
- The OpenLDAP command line tools (`ldapsearch` and friends), for checking against real software. macOS has them; on Debian and Ubuntu install `ldap-utils`. They are optional.
- A clone of the Draugr repository, which holds the test harness.

This guide does not assume you have code from earlier tutorials. You start from an empty directory.

> There is no TLS in this tutorial, so passwords cross the network in clear text. Keep the server on `127.0.0.1`.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
