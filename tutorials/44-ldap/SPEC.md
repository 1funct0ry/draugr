# 44. LDAP directory server: specification

## Scope

You build one program, `yggdrasil`, named after the tree of Norse myth. It is a **directory server** that speaks a subset of **LDAP version 3**: a tree of entries, each with a name and a set of attributes, which clients search and change over TCP. The same program has a small search client and two offline helpers.

The protocol is [RFC 4511](https://www.rfc-editor.org/rfc/rfc4511). Names are written as in [RFC 4514](https://www.rfc-editor.org/rfc/rfc4514), search filters as in [RFC 4515](https://www.rfc-editor.org/rfc/rfc4515), authentication follows [RFC 4513](https://www.rfc-editor.org/rfc/rfc4513) §5.1, the server describes itself as in [RFC 4512](https://www.rfc-editor.org/rfc/rfc4512) §5.1, "Who am I?" is [RFC 4532](https://www.rfc-editor.org/rfc/rfc4532), and the data file uses [RFC 2849](https://www.rfc-editor.org/rfc/rfc2849) (LDIF). Everything you need is explained here; you do not have to open any of them.

**Implemented:** Bind (anonymous and simple password), Unbind, Search with every filter shape, Add, Modify, Delete, Modify DN (including moving subtrees), Compare, Abandon, the "Who am I?" extended operation, the root DSE, Notice of Disconnection, and `{SSHA}` password hashes.

**Left out:**

- **TLS**, both StartTLS and LDAPS. Passwords cross the network in clear text, so keep the server on `127.0.0.1`.
- **SASL** authentication.
- **A schema.** Object classes are not checked beyond requiring `objectClass`, attributes need no declaration, and there is no subschema entry.
- **Controls**, including paged results. Extensible match filters are decoded but never match.
- **Aliases and referrals.** `derefAliases` is checked and then ignored; so is `timeLimit`.
- Attribute options (`cn;lang-fr`), alternative attribute names (`commonName` is not `cn`), DN values written in `#` hex form, and IPv6.

The RFCs define what goes over the network. The command line, matching rules, access rules, file handling, limits and the choices where the RFCs leave room are this tutorial's own, so that replies can be compared byte for byte.

## Command line

```text
yggdrasil dn <DN>
yggdrasil filter <FILTER>
yggdrasil passwd [--salt <HEX>]
yggdrasil serve  [--host <IP>] [--port <PORT>] [--suffix <DN>] [--root-dn <DN>]
                 [--data <FILE>] [--require-bind] [--size-limit <N>]
                 [--max-entries <N>] [--max-connections <N>]
                 [--idle-timeout <SECONDS>] [--max-message <BYTES>] [--config <FILE>]
yggdrasil search [--host <HOST>] [--port <PORT>] [--bind-dn <DN>] --base <DN>
                 [--scope base|one|sub] [--size-limit <N>] [--types-only]
                 [--timeout-ms <MS>] [--config <FILE>] <FILTER> [ATTRIBUTE]...
yggdrasil --help | --version
```

| Flag | Command | Environment variable | Default | Allowed |
|---|---|---|---|---|
| `--host` | serve, search | `YGGDRASIL_HOST` | `127.0.0.1` | serve: an IPv4 address. search: an IPv4 address or host name |
| `--port` | serve, search | `YGGDRASIL_PORT` | `1389` | 1 to 65535 |
| `--suffix` | serve | `YGGDRASIL_SUFFIX` | `dc=example,dc=com` | a non-empty DN |
| `--root-dn` | serve | `YGGDRASIL_ROOT_DN` | `cn=admin,` followed by the suffix | a non-empty DN |
| none | serve | `YGGDRASIL_ROOT_PASSWORD` | none: nobody can bind as the root DN | non-empty, plain or `{SSHA}` |
| `--data` | serve | `YGGDRASIL_DATA` | none: kept in memory | a file path |
| `--require-bind` | serve | none | off | |
| `--size-limit` | serve | none | `500` | 1 to 100000 |
| `--max-entries` | serve | none | `10000` | 1 to 1000000 |
| `--max-connections` | serve | none | `64` | 1 to 1024 |
| `--idle-timeout` | serve | none | `300` | 1 to 3600 |
| `--max-message` | serve | none | `262144` | 1024 to 16777216 |
| `--bind-dn` | search | none | none: no Bind is sent | a non-empty DN |
| none | search | `YGGDRASIL_PASSWORD` | none | non-empty |
| `--base` | search | none | required | a DN, may be `""` |
| `--scope` | search | none | `sub` | `base`, `one`, `sub` |
| `--size-limit` | search | none | `0`: no limit | 0 to 2147483647 |
| `--timeout-ms` | search | none | `5000` | 50 to 60000, for the whole exchange |
| `--config` | serve, search | `YGGDRASIL_CONFIG` | none | path to a TOML file |

Port 389 is the standard LDAP port and needs administrator rights, so the default here is 1389. There is deliberately no flag for a password: other users of the machine can read your command line.

`--bind-dn` without `YGGDRASIL_PASSWORD`, or with an empty one, is a usage error. (A Bind with a name and an empty password does not prove anything, yet looks like success.)

### `dn`

Prints the **normalized form** of a distinguished name (see [Names](#names)) and exits 0. An invalid name prints nothing on stdout, a message containing `invalid DN` on stderr, and exits 1.

```console
$ yggdrasil dn 'CN=Ada  Lovelace , OU=People,DC=Example,DC=com'
cn=ada lovelace,ou=people,dc=example,dc=com
```

### `filter`

Parses a [filter string](#filter-strings) and prints the BER encoding of the `Filter`, as lower-case hex pairs separated by single spaces, on one line. An invalid filter prints a message containing `invalid filter` on stderr and exits 1.

```console
$ yggdrasil filter '(&(objectClass=person)(cn=A*)(!(mail=*)))'
a0 2a a3 15 04 0b 6f 62 6a 65 63 74 43 6c 61 73 73 04 06 70 65 72 73 6f 6e a4 09 04 02 63 6e 30 03 80 01 41 a2 06 87 04 6d 61 69 6c
```

#### Filter strings

A filter is one pair of parentheses around `&` or `|` followed by one or more filters, or `!` followed by one filter, or a single **item**:

| Item | Meaning |
|---|---|
| `attr=value` | equality |
| `attr>=value`, `attr<=value`, `attr~=value` | ordering and approximate |
| `attr=*` | present |
| `attr=a*b*c` | substrings: initial `a`, any `b`, final `c`; each end may be empty, a middle piece may not |

`attr` is an attribute name, formed like a [DN type](#names). In a value, `(`, `)`, `*`, `\` and NUL are written as `\` and two hex digits. Those are the only escapes. Spaces are part of the value. Nesting deeper than 32 is rejected, and extensible match (`:=`) is not supported.

### `passwd`

Reads one password from standard input (the first line, without its `\n` or `\r\n`) and prints a `{SSHA}` value for it. Without `--salt`, 8 random bytes are used. `--salt` takes 4 to 64 bytes as hex pairs and exists so that output can be tested. An empty password is a usage error.

```console
$ echo secret | yggdrasil passwd --salt 0102030405060708
{SSHA}lHFzXul4wnzRItssVcTnvXWRjNgBAgMEBQYHCA==
```

### `search`

Connects, binds if `--bind-dn` is given, searches, sends Unbind and closes. Each entry is printed to stdout as an [LDIF record](#ldif) followed by an empty line, in the order received. Nothing else goes to stdout.

### Logs

`serve` logs `listening on <address>:<port>` at `info` once the socket is bound. All logs and errors go to stderr. `RUST_LOG` controls logging; without it the level is `info`. Passwords are never logged.

## Configuration

`--config` (or `YGGDRASIL_CONFIG`) names a TOML file. No file is read unless one is named.

```toml
# yggdrasil.toml
[server]
host = "127.0.0.1"
port = 1389
suffix = "dc=example,dc=com"
root_dn = "cn=admin,dc=example,dc=com"
root_password = "{SSHA}lHFzXul4wnzRItssVcTnvXWRjNgBAgMEBQYHCA=="
data = "directory.ldif"
require_bind = false
size_limit = 500
max_entries = 10000
max_connections = 64
idle_timeout = 300
max_message = 262144

[client]
host = "127.0.0.1"
port = 1389
timeout_ms = 5000
```

`serve` uses `[server]` and `search` uses `[client]`. Every table and key is optional. An unknown table or key, a wrong type or a value outside the allowed range is an error that names the key. A relative `data` path is relative to the working directory.

For each setting, the first present wins: **flag, environment variable, configuration file, default**. `--require-bind` or `require_bind = true` turns that rule on.

## Protocol

### Overview

LDAP runs over **TCP**. The **client** speaks first; there is no greeting. It sends requests, each in an **LDAPMessage** carrying a **message ID**, and the server answers with messages carrying the same ID. A Search is answered by any number of entry messages and then one "done" message. Unbind and Abandon are never answered.

A connection starts **anonymous**. A Bind request changes who the connection is. Unbind, or closing the connection, ends it.

This server handles the requests of one connection strictly in the order they arrive, finishing each before reading the next.

### Message format

#### Tag, length, value

LDAP messages are encoded with a subset of ASN.1 **BER**. Every item is a **tag** byte, a **length**, and that many bytes of **contents**. A **constructed** item contains further items, one after another.

**Length.** Below 128, one byte holds it: `05`. Otherwise the first byte is `0x80` plus the number of length bytes that follow, big-endian: 200 is `81 c8`, 1000 is `82 03 e8`.

- You write the shortest form.
- You accept a longer form than needed, such as `82 00 0c`, with at most 4 length bytes.
- The byte `80` alone ("indefinite length") is forbidden.

Every tag LDAP uses is one byte; a tag whose low five bits are all ones is invalid.

The basic types:

| Type | Tag | Contents |
|---|---|---|
| BOOLEAN | `01` | 1 byte; `00` is false, anything else true. You write `ff` for true |
| INTEGER | `02` | 1 to 4 bytes, two's complement, big-endian; you write as few as possible |
| OCTET STRING | `04` | any bytes; used for all text |
| ENUMERATED | `0a` | as INTEGER |
| SEQUENCE | `30` | items in a fixed order |
| SET | `31` | items in any order |

LDAP often replaces a basic tag with its own, so the tag says which field or choice this is while the contents keep the basic form. `4a` is a DN string (the whole Delete request), and `80` inside a Bind is a password.

#### The envelope

```text
LDAPMessage ::= SEQUENCE {          30
    messageID   INTEGER,            02      1 to 2147483647 from a client
    protocolOp  CHOICE,             one of the tags below
    controls    [0] OPTIONAL        a0
}
```

| Tag | Operation | Tag | Operation |
|---|---|---|---|
| `60` | BindRequest | `61` | BindResponse |
| `42` | UnbindRequest | | |
| `63` | SearchRequest | `64` | SearchResultEntry |
| | | `65` | SearchResultDone |
| `66` | ModifyRequest | `67` | ModifyResponse |
| `68` | AddRequest | `69` | AddResponse |
| `4a` | DelRequest | `6b` | DelResponse |
| `6c` | ModifyDNRequest | `6d` | ModifyDNResponse |
| `6e` | CompareRequest | `6f` | CompareResponse |
| `50` | AbandonRequest | | |
| `77` | ExtendedRequest | `78` | ExtendedResponse |

The client also accepts `73`, a SearchResultReference, and ignores it.

Items left over at the end of a SEQUENCE after all the fields you know are **ignored**, so that the protocol can grow.

#### Results

Most responses are an **LDAPResult**:

```text
resultCode        ENUMERATED     0a
matchedDN         OCTET STRING   04
diagnosticMessage OCTET STRING   04
```

This server always sends an **empty** diagnosticMessage. matchedDN is empty except with `noSuchObject`, as described under [Missing entries](#missing-entries).

A successful Bind response with message ID 1, byte by byte:

```text
30 0c                 LDAPMessage, 12 bytes
   02 01 01           messageID 1
   61 07              BindResponse, 7 bytes
      0a 01 00        resultCode 0, success
      04 00           matchedDN ""
      04 00           diagnosticMessage ""
```

| Code | Name | Meaning here |
|---|---|---|
| 0 | success | done |
| 2 | protocolError | the request is understood but not acceptable |
| 4 | sizeLimitExceeded | more entries matched than may be sent |
| 5 | compareFalse | Compare: no value matches |
| 6 | compareTrue | Compare: a value matches |
| 7 | authMethodNotSupported | Bind with something other than a simple password |
| 11 | adminLimitExceeded | a server limit would be passed |
| 12 | unavailableCriticalExtension | a critical control |
| 16 | noSuchAttribute | the attribute or value is not there |
| 17 | undefinedAttributeType | not a valid attribute name |
| 20 | attributeOrValueExists | the value is already there |
| 21 | invalidAttributeSyntax | a value of the wrong form |
| 32 | noSuchObject | no such entry |
| 34 | invalidDNSyntax | a name that does not parse |
| 49 | invalidCredentials | wrong name or password |
| 50 | insufficientAccessRights | not allowed |
| 52 | unavailable | the server is closing the connection |
| 53 | unwillingToPerform | the server refuses |
| 65 | objectClassViolation | an entry without `objectClass` |
| 66 | notAllowedOnNonLeaf | the entry has children |
| 67 | notAllowedOnRDN | would remove a value used in the name |
| 68 | entryAlreadyExists | the name is taken |
| 80 | other | the change could not be saved |

### Framing

TCP is a byte stream. A message ends where its outer length says it ends, and the next begins at the following byte. To read one:

1. The first byte must be `30`. If it is not, the stream is garbage.
2. Read the length. It may take 1 to 5 bytes, and may arrive split.
3. If the length is **greater than `--max-message`**, do not read the contents: refuse now.
4. Read exactly that many bytes.

One read may return part of a message or several messages; both are normal.

### Invalid messages

The server sends a **Notice of Disconnection** with result `protocolError` and closes the connection when:

- the first byte of a message is not `30`, or its length is invalid or too large;
- the message ID is missing, or not from 1 to 2147483647;
- the operation tag is not one of the request tags above;
- any part of the message does not decode: a wrong tag, a missing field, a length that passes the end of its container, an empty or over-long integer;
- a filter is nested more than 32 deep.

The notice is an ExtendedResponse with **message ID 0** and the name `1.3.6.1.4.1.1466.20036` under tag `8a`:

```text
30 24                 LDAPMessage
   02 01 00           messageID 0: not an answer to anything
   78 1f              ExtendedResponse
      0a 01 02        resultCode 2, protocolError
      04 00           matchedDN
      04 00           diagnosticMessage
      8a 16 31 2e 33 2e 36 2e 31 2e 34 2e 31 2e 31 34 36 36 2e 32 30 30 33 36
                      responseName "1.3.6.1.4.1.1466.20036"
```

A connection that ends in the middle of a message is closed without a notice.

A message that **decodes** but holds a number outside its allowed set (scope 3, a modify operation 7, a negative size limit) gets the ordinary response of that operation with `protocolError`, and the connection stays open.

### Controls

```text
a0 ..  30 ..  04 <oid>  [01 01 ff]  [04 <value>]
```

The server supports none. If any control has criticality true, the operation is not performed and its response carries `unavailableCriticalExtension`. Non-critical controls are ignored. Unbind and Abandon have no response, so their controls are always ignored.

### Names

A **distinguished name** (DN) is a path from an entry to the root, leaf first:

```text
uid=ada,ou=people,dc=example,dc=com
```

Each part between commas is a **relative distinguished name** (RDN). An RDN is one `type=value` pair, or several joined by `+`. The empty string is the name of the root.

To parse:

- Split into RDNs at unescaped `,`, each RDN into pairs at unescaped `+`, each pair at its first `=`.
- Spaces that are not escaped are dropped from both ends of a type and of a value.
- A **type** is a letter followed by letters, digits and `-`, or a dotted number such as `2.5.4.3` (at least two numbers).
- In a **value**, `\` followed by one of `space " # + , ; < = > \` stands for that character, and `\` followed by two hex digits stands for that byte. Any other `\` is an error.
- Unescaped `"`, `;`, `<`, `>` and NUL are errors. So is a value that begins with an unescaped `#`.
- After unescaping, a value must be valid UTF-8 and contain something other than spaces.
- An RDN may not contain the same pair twice (after normalizing).
- A name is at most 1024 bytes and 32 RDNs.

To **print** a name, join pairs with `+` and RDNs with `,`, with no spaces, escaping in values:

| Character | Written as |
|---|---|
| `"` `+` `,` `;` `<` `>` `\` | `\` then the character |
| a space or `#` at the start of a value, a space at the end | `\` then the character |
| bytes `0x00` to `0x1F` and `0x7F` | `\` then two lower-case hex digits |
| anything else, including `=` and non-ASCII text | itself |

The **normalized form** decides whether two names are the same: types in lower case; values in lower case, with leading and trailing spaces removed and every run of spaces reduced to one; the pairs of a multi-valued RDN sorted by their printed text (`type=value`); then printed as above.

| Written | Normalized |
|---|---|
| `OU=People, DC=Example,DC=COM` | `ou=people,dc=example,dc=com` |
| `cn=Smith\, J,o=X` | `cn=smith\, j,o=x` |
| `cn=Smith\2c J,o=X` | `cn=smith\, j,o=x` |
| `sn=Lovelace+cn=Ada,o=x` | `cn=ada+sn=lovelace,o=x` |

The server never keeps a name exactly as received. It keeps each entry's RDN **printed** as above but not normalized (case and inner spaces as written), and an entry's name is its RDN followed by its parent's name. The suffix entry's name is its whole DN, printed. So an add of `uid=Ada , OU=people,dc=example,dc=com` under an existing `ou=People,dc=example,dc=com` creates `uid=Ada,ou=People,dc=example,dc=com`.

### Attributes and matching

An entry is an ordered list of attributes, each a name and a list of values. A name is formed like a DN type. Names are compared ignoring ASCII case and returned as first written. Attributes keep the order they were first added, and values the order they were added. An attribute with no values left is removed.

How values compare depends on the attribute name:

| Attribute | Equality | `>=` `<=` | Substrings |
|---|---|---|---|
| `userPassword` | the exact bytes | never | never |
| `uidNumber`, `gidNumber` | as numbers. A value is `-` or nothing, then digits, fitting in 64 bits | as numbers | never |
| `member`, `uniqueMember`, `manager`, `owner`, `seeAlso`, `roleOccupant` | as normalized DNs | never | never |
| every other | normalized text | byte order of the normalized text | normalized text |

**Normalized text**: if the bytes are valid UTF-8, lower case them, remove leading and trailing spaces and reduce each run of spaces to one; otherwise leave them as they are.

Two values of an attribute may not be equal under its rule. A stored value of a number or DN attribute must have the right form.

### Commands and replies

Each example shows the request and the reply. `C:` is the client, `S:` the server.

#### Bind

```text
BindRequest ::= 60 {
    version         INTEGER            3
    name            OCTET STRING       a DN, or empty
    authentication  80 <password>      (simple)    or  a3 {...} (SASL)
}
BindResponse ::= 61 { LDAPResult }
```

Any Bind first makes the connection anonymous again, whatever happens next. Then, in this order:

| Condition | Result |
|---|---|
| a critical control | 12 |
| version is not 3 | 2 protocolError |
| authentication is not tag `80` | 7 authMethodNotSupported |
| empty name and empty password | 0: anonymous |
| a name and an empty password | 53 unwillingToPerform |
| an empty name and a password | 49 |
| the name does not parse | 34 |
| the name is the root DN | 0 if the password matches the root password, else 49 |
| otherwise | 0 if the entry exists and a `userPassword` value matches, else 49 |

A wrong password, a missing entry and an entry with no password all give the same answer, with an empty matchedDN.

A password **matches** a stored value beginning `{SSHA}` if the rest is base64 of 20 bytes of digest followed by a salt, and `SHA-1(password followed by salt)` equals the digest. A `{SSHA}` value that does not have that form matches nothing. Any other stored value matches if it is byte for byte equal.

```text
C: 30 2c 02 01 01 60 27 02 01 03 04 1a 63 6e 3d 61 64 6d 69 6e 2c 64 63 3d 65 78 61 6d 70 6c 65 2c 64 63 3d 63 6f 6d 80 06 73 65 63 72 65 74
                 bind, version 3, "cn=admin,dc=example,dc=com", password "secret"
S: 30 0c 02 01 01 61 07 0a 01 00 04 00 04 00
```

An anonymous Bind is `30 0c 02 01 01 60 07 02 01 03 04 00 80 00`.

#### Unbind

```text
UnbindRequest ::= 42 (empty)
C: 30 05 02 01 03 42 00
S: (closes the connection)
```

#### Abandon

```text
AbandonRequest ::= 50 <message ID as integer contents>
C: 30 06 02 01 04 50 01 02        abandon message 2
S: (nothing)
```

Because requests are handled one at a time, there is never anything left to abandon.

#### Search

```text
SearchRequest ::= 63 {
    baseObject    OCTET STRING
    scope         ENUMERATED       0 base, 1 one level, 2 whole subtree
    derefAliases  ENUMERATED       0 to 3, ignored
    sizeLimit     INTEGER          0 means none
    timeLimit     INTEGER          0 or more, ignored
    typesOnly     BOOLEAN
    filter        Filter
    attributes    SEQUENCE OF OCTET STRING
}
SearchResultEntry ::= 64 {
    objectName    OCTET STRING
    attributes    SEQUENCE OF SEQUENCE { type OCTET STRING, vals SET OF OCTET STRING }
}
SearchResultDone ::= 65 { LDAPResult }
```

The server does this, stopping at the first failure:

1. Critical control: 12. A number out of range: 2.
2. The base does not parse: 34.
3. Base `""` with scope base: answer with the [root DSE](#the-root-dse).
4. `--require-bind` is set and the connection is anonymous: 50.
5. The base entry does not exist (and base `""` with another scope never does): 32.
6. Visit the entries in scope in [tree order](#tree-order). For each one for which the filter is TRUE: if the limit has already been reached, stop and answer 4; otherwise send it.
7. Answer 0.

Scope **base** is the base entry alone, **one** its immediate children (not itself), **sub** the base and everything below. The limit is the smaller of the request's sizeLimit (if not 0) and the server's `--size-limit`. Exactly as many matches as the limit is success.

Which attributes an entry is sent with:

| Requested list | Sent |
|---|---|
| empty, or contains `*` | all attributes |
| only `1.1` | none |
| names | those the entry has, among the names. `1.1` and `+` add nothing |

Attributes are sent in the **entry's** order, not the request's. Unknown names are ignored. With typesOnly true, each attribute is sent with an empty set (`31 00`).

A search of the suffix for everything, with one entry in the directory:

```text
C: 30 36 02 01 02 63 31                                   message 2, search
      04 11 64 63 3d 65 78 61 6d 70 6c 65 2c 64 63 3d 63 6f 6d     base
      0a 01 02  0a 01 00  02 01 00  02 01 00  01 01 00    sub, never deref, no limits
      87 0b 6f 62 6a 65 63 74 43 6c 61 73 73              filter (objectClass=*)
      30 00                                               all attributes
S: 30 4b 02 01 02 64 46
      04 11 64 63 3d 65 78 61 6d 70 6c 65 2c 64 63 3d 63 6f 6d
      30 31
         30 1b 04 0b 6f 62 6a 65 63 74 43 6c 61 73 73 31 0c 04 03 74 6f 70 04 05 64 63 4f 62 6a
         30 12 04 02 64 63 31 0c 04 07 65 78 61 6d 70 6c 65 04 01 45
S: 30 0c 02 01 02 65 07 0a 01 00 04 00 04 00
```

The entry there has `objectClass` values `top` and `dcObj`, and `dc` values `example` and `E`.

#### Filters

```text
Filter ::= CHOICE
    and               a0 { Filter ... }          one or more
    or                a1 { Filter ... }          one or more
    not               a2 { Filter }              exactly one
    equalityMatch     a3 { attr, value }
    substrings        a4 { attr, SEQUENCE { 80 initial? 81 any... 82 final? } }
    greaterOrEqual    a5 { attr, value }
    lessOrEqual       a6 { attr, value }
    present           87 <attr>
    approxMatch       a8 { attr, value }
    extensibleMatch   a9 { ... }
```

`attr` and `value` are OCTET STRINGs (`04`). A substring filter needs at least one piece, each of at least one byte, at most one `80` which must come first, and at most one `82` which must come last; anything else does not decode. An empty `and` or `or` does not decode.

A filter is **TRUE**, **FALSE** or **Undefined** for an entry, and only TRUE selects it.

| Filter | TRUE | FALSE | Undefined |
|---|---|---|---|
| and | all are TRUE | any is FALSE | otherwise |
| or | any is TRUE | all are FALSE | otherwise |
| not | child is FALSE | child is TRUE | child is Undefined |
| present | the attribute is there | it is not | |
| equality, approx | a value equals | none does, or no such attribute | the assertion has the wrong form |
| substrings | a value contains the pieces in order, without overlap | none does | the attribute's rule has no substrings |
| `>=`, `<=` | a value is greater or equal (less or equal) | none is | the rule has no ordering, or the assertion has the wrong form |
| extensibleMatch | | | always |

"Wrong form" means an assertion that is not a number for a number attribute, or not a DN for a DN attribute. An invalid attribute name also makes the item Undefined.

For substrings, the pieces are lower-cased and their runs of spaces reduced, but **not** trimmed (`* smith` keeps its space). `80` must start the value, `82` must end it, and each `81` must be found after the previous piece.

#### The root DSE

The entry with the empty name describes the server. It is returned by a search with base `""` and scope base if the filter is TRUE for it, to anyone.

| Attribute | Value | Returned when |
|---|---|---|
| `objectClass` | `top` | the list is empty, or has `*`, or names it |
| `namingContexts` | the suffix, printed | the list has `+` or names it |
| `supportedExtension` | `1.3.6.1.4.1.4203.1.11.3` | the list has `+` or names it |
| `supportedLDAPVersion` | `3` | the list has `+` or names it |
| `vendorName` | `draugr` | the list has `+` or names it |

The last four are **operational** attributes, which is why `*` does not include them. They are sent in the order of the table. A filter sees all five.

```text
C: 30 35 02 01 02 63 30 04 00 0a 01 00 0a 01 00 02 01 00 02 01 00 01 01 00
      87 0b 6f 62 6a 65 63 74 43 6c 61 73 73
      30 10 04 0e 6e 61 6d 69 6e 67 43 6f 6e 74 65 78 74 73
S: 30 30 02 01 02 64 2b 04 00 30 27 30 25 ...             one entry, shown below
S: 30 0c 02 01 02 65 07 0a 01 00 04 00 04 00
```

The complete entry message for `namingContexts` alone:

```text
30 30                 LDAPMessage
   02 01 02           messageID 2
   64 2b              SearchResultEntry
      04 00           objectName ""
      30 27           attributes
         30 25        one attribute
            04 0e 6e 61 6d 69 6e 67 43 6f 6e 74 65 78 74 73         "namingContexts"
            31 13     values
               04 11 64 63 3d 65 78 61 6d 70 6c 65 2c 64 63 3d 63 6f 6d
```

#### Add

```text
AddRequest ::= 68 {
    entry       OCTET STRING
    attributes  SEQUENCE OF SEQUENCE { type, SET OF value }
}
AddResponse ::= 69 { LDAPResult }
```

Checks, in order:

| Condition | Result |
|---|---|
| a critical control | 12 |
| not bound as the root DN | 50 |
| the name does not parse | 34 |
| the name is empty | 53 |
| the name is neither the suffix nor below it | 32, matchedDN empty |
| the entry exists | 68 |
| the parent does not exist (the suffix needs none) | 32 |
| for each attribute in request order: an invalid name | 17 |
| ... no values | 2 |
| ... the same attribute listed twice | 20 |
| ... a value of the wrong form | 21 |
| ... two equal values | 20 |
| no `objectClass` | 65 |
| `--max-entries` entries already exist | 11 |
| more than 1000 values in all | 11 |

Each pair of the RDN must be among the entry's values. A missing one is added after the request's values (at the end, if the attribute is new), and it must have the right form (21).

```text
C: 30 59 02 01 02 68 54                     add "ou=people,dc=example,dc=com"
      04 1b 6f 75 3d 70 65 6f 70 6c 65 2c 64 63 3d 65 78 61 6d 70 6c 65 2c 64 63 3d 63 6f 6d
      30 35
         30 23 04 0b 6f 62 6a 65 63 74 43 6c 61 73 73 31 14 04 12 6f 72 67 61 6e 69 7a 61 74 69 6f 6e 61 6c 55 6e 69 74
         30 0e 04 02 6f 75 31 08 04 06 70 65 6f 70 6c 65
S: 30 0c 02 01 02 69 07 0a 01 00 04 00 04 00
```

#### Missing entries

Whenever the result is `noSuchObject`, matchedDN is the name of the nearest ancestor that does exist, or empty if none does. If `dc=example,dc=com` exists but `ou=people` does not, adding under `ou=people` answers:

```text
S: 30 1d 02 01 02 69 18 0a 01 20 04 11 64 63 3d 65 78 61 6d 70 6c 65 2c 64 63 3d 63 6f 6d 04 00
                              32    matchedDN "dc=example,dc=com"
```

#### Modify

```text
ModifyRequest ::= 66 {
    object    OCTET STRING
    changes   SEQUENCE OF SEQUENCE {
                  operation     ENUMERATED     0 add, 1 delete, 2 replace
                  modification  SEQUENCE { type, SET OF value }
              }
}
ModifyResponse ::= 67 { LDAPResult }
```

Checks in order: 12; a number out of range (2); not the root DN (50); the name (34); empty name (53); no such entry (32). Then the changes are applied **in order to a copy**, and the first failure abandons them all:

| Change | Rules |
|---|---|
| any | invalid attribute name: 17 |
| add | no values: 2. A value of the wrong form: 21. A value already present: 20 |
| delete | attribute absent: 16. No values: remove the attribute. Else remove each value; one that is absent: 16 |
| replace | A wrong form: 21. Two equal values: 20. No values: remove the attribute if present, else nothing. Else replace all values, keeping the attribute's place |

Afterwards the entry must still have `objectClass` (65), still have every pair of its RDN (67), and have at most 1000 values (11).

```text
C: 30 4c 02 01 03 66 47                     modify "uid=ada,ou=people,dc=example,dc=com"
      04 23 75 69 64 3d 61 64 61 2c 6f 75 3d 70 65 6f 70 6c 65 2c 64 63 3d 65 78 61 6d 70 6c 65 2c 64 63 3d 63 6f 6d
      30 20 30 1e
         0a 01 02                           replace
         30 19 04 04 6d 61 69 6c 31 11 04 0f 61 64 61 40 65 78 61 6d 70 6c 65 2e 63 6f 6d
S: 30 0c 02 01 03 67 07 0a 01 00 04 00 04 00
```

#### Delete

```text
DelRequest ::= 4a <the DN>                  no inner OCTET STRING
DelResponse ::= 6b { LDAPResult }
```

Checks in order: 12; 50; 34; empty name 53; 32; the entry has children 66.

```text
C: 30 28 02 01 05 4a 23 75 69 64 3d 61 64 61 2c 6f 75 3d 70 65 6f 70 6c 65 2c 64 63 3d 65 78 61 6d 70 6c 65 2c 64 63 3d 63 6f 6d
S: 30 0c 02 01 05 6b 07 0a 01 00 04 00 04 00
```

#### Modify DN

Renames an entry, and optionally moves it, with everything below it.

```text
ModifyDNRequest ::= 6c {
    entry          OCTET STRING
    newrdn         OCTET STRING       one RDN
    deleteoldrdn   BOOLEAN
    newSuperior    80 <DN>  OPTIONAL  the new parent
}
ModifyDNResponse ::= 6d { LDAPResult }
```

Checks in order:

| Condition | Result |
|---|---|
| a critical control | 12 |
| not the root DN | 50 |
| entry does not parse | 34 |
| entry is empty | 53 |
| newrdn is not exactly one valid RDN | 34 |
| no such entry | 32 |
| the entry is the suffix entry | 53 |
| newSuperior does not parse | 34 |
| newSuperior does not exist | 32 |
| newSuperior is the entry or below it | 53 |
| a different entry has the new name | 68 |
| some name below would pass 32 RDNs or 1024 bytes | 53 |

Then, on the entry: if deleteoldrdn is true, remove the values named by the old RDN and not by the new one; add the new RDN's values that are not present. An attribute that loses its last value is gone, so adding to it again puts it at the end of the entry. The result must have `objectClass` (65), the right forms (21) and no more than 1000 values (11). Nothing changes unless everything succeeds.

Renaming an entry to its own name with different case is allowed: only the name changes.

```text
C: 30 35 02 01 06 6c 30                     rename to uid=al, delete the old value
      04 23 75 69 64 3d 61 64 61 2c 6f 75 3d 70 65 6f 70 6c 65 2c 64 63 3d 65 78 61 6d 70 6c 65 2c 64 63 3d 63 6f 6d
      04 06 75 69 64 3d 61 6c
      01 01 ff
S: 30 0c 02 01 06 6d 07 0a 01 00 04 00 04 00
```

#### Compare

```text
CompareRequest ::= 6e { entry OCTET STRING, ava SEQUENCE { attr, value } }
CompareResponse ::= 6f { LDAPResult }
```

Checks in order: 12; `--require-bind` and anonymous (50); the name (34); empty name (53); no such entry (32); invalid attribute name (17); `userPassword` the connection may not see (50); the attribute is absent (16); the value has the wrong form (21). Then 6 (compareTrue) if a value equals under the attribute's rule, else 5 (compareFalse).

```text
C: 30 36 02 01 04 6e 31
      04 23 75 69 64 3d 61 64 61 2c 6f 75 3d 70 65 6f 70 6c 65 2c 64 63 3d 65 78 61 6d 70 6c 65 2c 64 63 3d 63 6f 6d
      30 0a 04 03 75 69 64 04 03 41 44 41   uid = "ADA"
S: 30 0c 02 01 04 6f 07 0a 01 06 04 00 04 00
```

#### Extended: Who am I?

```text
ExtendedRequest  ::= 77 { 80 <oid>, 81 <value> OPTIONAL }
ExtendedResponse ::= 78 { LDAPResult, 8a <oid> OPTIONAL, 8b <value> OPTIONAL }
```

The only request understood is `1.3.6.1.4.1.4203.1.11.3` without a value. The response has no `8a`, and `8b` holds `dn:` and the bound DN printed, or is empty for an anonymous connection. For the root DN that is the configured root DN; for a user, the entry's name. Every other extended request, including StartTLS, gets `protocolError` with neither `8a` nor `8b`, and the connection stays open.

```text
C: 30 1e 02 01 02 77 19 80 17 31 2e 33 2e 36 2e 31 2e 34 2e 31 2e 34 32 30 33 2e 31 2e 31 31 2e 33
S: 30 0e 02 01 02 78 09 0a 01 00 04 00 04 00 8b 00                                 anonymous
S: 30 2b 02 01 02 78 26 0a 01 00 04 00 04 00 8b 1d 64 6e 3a 63 6e 3d ...           "dn:cn=admin,..."
```

### States

| State | Entered by | May read | May write |
|---|---|---|---|
| anonymous | connecting; a failed or anonymous Bind | unless `--require-bind` | no |
| bound as a user | Bind with an entry's password | yes | no |
| bound as root | Bind with the root password | yes | yes |

The root DSE, Bind, Who am I, Abandon and Unbind are allowed in every state. The state holds the *name*: if a bound user's entry is later deleted, the connection stays as it is.

**`userPassword` is private.** It is visible only to the root and to the entry itself. For anyone else it is left out of search results, and any filter item naming it, including present, is Undefined.

### Tree order

Entries are visited parent first, then each child with its whole subtree, the children sorted by the byte order of their normalized RDNs. Under `ou=people`: `cn=Zoe` comes before `uid=ada` because `c` sorts before `u`.

### Timing

- The server allows `--idle-timeout` seconds to receive the next **complete** message, counted from the connection's start or from the end of the previous request. When it passes, it sends a Notice of Disconnection with `unavailable` (52) and closes. A peer sending one byte at a time does not extend it.
- A connection beyond `--max-connections` is accepted, sent that same notice, and closed.
- Writes time out after 10 seconds.
- On Ctrl-C the server stops accepting, finishes the requests being handled, sends the notice with `unavailable` to each open connection, and exits 0.
- The client allows `--timeout-ms` for connecting and the whole exchange.

### LDIF

The data file and the client's output use LDIF:

```text
version: 1

dn: dc=example,dc=com
objectClass: top
objectClass: dcObj
dc: example

```

**Writing.** A record is a `dn:` line, then one `name: value` line per value, then an empty line. A value is written `name:` if empty. It is written `name:: <base64>` if it has a byte outside `0x20` to `0x7E`, begins with a space, `:` or `<`, or ends with a space; the same goes for `dn`. Lines are not folded. The data file starts with `version: 1` and an empty line, and lists entries in tree order; the client's output has no version line. With types only, each attribute is one line `name:`.

**Reading** the data file:

- Lines end in LF or CRLF.
- A line that begins with one space continues the previous line (that space removed). A continuation with nothing before it is an error.
- A line beginning `#` is a comment, and so are its continuations.
- `version: 1` may appear once, before the first record.
- Records are separated by one or more empty lines. A record begins with `dn:` or `dn::` and has at least one attribute.
- After `:` or `::`, leading spaces are skipped.
- `name:< url` and `changetype:` are not supported: an error.

Each record must pass the checks of [Add](#add) (access aside), so a parent comes before its children, and every entry is at or below the suffix.

### Example session

An administrator loads a directory and reads it back.

```text
C: 30 2c 02 01 01 60 27 02 01 03 04 1a <cn=admin,dc=example,dc=com> 80 06 secret       bind
S: 30 0c 02 01 01 61 07 0a 01 00 04 00 04 00
C: 30 4b 02 01 02 68 46 04 11 <dc=example,dc=com> 30 31 ...                            add the suffix
S: 30 0c 02 01 02 69 07 0a 01 00 04 00 04 00
C: 30 36 02 01 03 63 31 04 11 <dc=example,dc=com> ... 87 0b <objectClass> 30 00        search
S: 30 4b 02 01 03 64 46 04 11 <dc=example,dc=com> 30 31 ...                            one entry
S: 30 0c 02 01 03 65 07 0a 01 00 04 00 04 00                                           done
C: 30 05 02 01 04 42 00                                                                unbind
S: (closes)
```

### Error and edge-case examples

| Sent by the client | What happens |
|---|---|
| `GET / HTTP/1.1` | notice with protocolError, close |
| `30 84 7f ff ff ff` | notice at once (too large), close |
| `30 80` | notice (indefinite length), close |
| `30 05 02 01 00 42 00` | notice (message ID 0), close |
| `30 05 02 01 01 7a 00` | notice (unknown operation), close |
| `30 0c 02 01` then the client closes | closed, nothing sent |
| `30 82 00 05 02 01 01 42 00` | a long length that is allowed: an Unbind |
| one byte of an anonymous Bind every 20 ms | answered when the last byte arrives |
| Bind, Who am I and Unbind in one write | two responses in order, then close |
| Bind with version 2 | `30 0c 02 01 01 61 07 0a 01 02 04 00 04 00` |

## Behavior

- **R1** `dn` prints the normalized form of a valid name and rejects an invalid one, following [Names](#names).
- **R2** `filter` encodes every supported filter string as specified, including escapes.
- **R3** `filter` rejects invalid filter strings.
- **R4** `serve` frames messages by their length, across any split or joining of reads, and accepts long-form lengths.
- **R5** An invalid or oversized message gets a Notice of Disconnection and the connection closes; the server keeps serving others.
- **R6** Unbind closes the connection; Abandon gets no reply.
- **R7** Bind follows its table; each Bind resets the connection to anonymous first.
- **R8** Who am I reports the bound name; other extended requests get `protocolError`.
- **R9** A critical control gets `unavailableCriticalExtension` and changes nothing.
- **R10** The root DSE is served as specified.
- **R11** Add creates entries, applying its checks in order.
- **R12** `noSuchObject` carries the nearest existing ancestor in matchedDN.
- **R13** Search scopes, tree order, attribute selection, typesOnly and size limits work as specified.
- **R14** Filters are evaluated with the matching rules and three-valued logic.
- **R15** Modify applies all its changes or none.
- **R16** Compare answers true, false or an error.
- **R17** Delete removes a leaf only.
- **R18** Modify DN renames and moves subtrees.
- **R19** With `--data`, the directory is loaded at start and every successful change is saved before it is acknowledged; a bad file stops the start.
- **R20** `passwd` produces `{SSHA}` values, and users can bind with their passwords.
- **R21** `userPassword` is private, and `--require-bind` closes reading to anonymous connections.
- **R22** `search` sends exactly the specified requests, prints LDIF and exits with the right code.
- **R23** Settings follow flag, environment, file, default; bad settings exit 2.
- **R24** Connection, idle and entry limits are enforced, and Ctrl-C shuts down cleanly.

## Limits and timeouts

| Limit | Value |
|---|---|
| message contents | `--max-message` (server); 16 MiB (client) |
| filter nesting | 32 |
| name | 1024 bytes, 32 RDNs |
| values per entry | 1000 |
| entries | `--max-entries` |
| entries per search | `--size-limit` and the request's limit |
| connections | `--max-connections` |
| time to receive a message | `--idle-timeout` seconds |
| write | 10 seconds |

## Errors and exit codes

| Code | Meaning |
|---|---|
| 0 | success, including clean shutdown |
| 1 | `dn` or `filter`: invalid input. `serve`: cannot bind, or bad data file. `search`: invalid filter, network or protocol failure, timeout, or a Notice of Disconnection |
| 2 | usage or configuration error |
| 3 | `search`: the server answered with a result other than success |

- A bad data file is reported as `<path>:<line>: <reason>` and the server does not start.
- If saving fails, the change is not applied and the result is 80.
- For exit 3, `search` prints the entries it received and then `result: <name> (<code>)` on stderr, using the names of the [result table](#results), and `result: code (<code>)` for a code not in it. A failed Bind is reported the same way, and no search is sent.
- A Notice of Disconnection is reported as `server closed the session: <name> (<code>)`.

### What the client sends

Message IDs count up from 1: Bind (only with `--bind-dn`), Search, Unbind. Names, the password and attribute names are sent as typed. The Search has derefAliases 0 and timeLimit 0. The server's replies must carry the ID of the request being answered; anything else, or a message that does not decode, is a protocol failure. After the search's done message, whatever its result, send Unbind.

```text
$ YGGDRASIL_PASSWORD=secret yggdrasil search --bind-dn cn=admin,dc=example,dc=com --base dc=example,dc=com '(dc=*)' dc
dn: dc=example,dc=com
dc: example

```

## Acceptance criteria

1. Every stage of `cargo run -p draugr-harness -- 44 --bin <path>` passes.
2. `ldapwhoami`, `ldapadd`, `ldapsearch`, `ldapcompare`, `ldapmodify`, `ldapmodrdn` and `ldapdelete` from OpenLDAP work against the server with `-x -H ldap://127.0.0.1:1389`.
3. A server restarted with the same `--data` file has the same entries.
4. No input from a client or server makes the program panic, grow without bound, or hang.
5. `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
