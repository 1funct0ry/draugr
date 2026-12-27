# 62. SQL server front end: specification

## Scope

You build `pachy`, a small database server that speaks the **PostgreSQL frontend/backend protocol**, version 3.0. `psql` and ordinary PostgreSQL drivers can connect to it, log in, create tables, and run prepared statements against it. Behind the protocol is a deliberately tiny in-memory SQL engine: the protocol is the subject, and the engine is only there to give it something to say.

This page teaches everything you need. The official references are the [protocol chapter](https://www.postgresql.org/docs/current/protocol.html) of the PostgreSQL manual (section numbers below, such as §54.2, are its own), [SCRAM, RFC 5802](https://www.rfc-editor.org/rfc/rfc5802) and [SCRAM-SHA-256, RFC 7677](https://www.rfc-editor.org/rfc/rfc7677). Where `pachy` chooses something the manual leaves open, or differs from PostgreSQL, the rule is marked *(our choice)*.

**Implemented:**

| Area | What |
|---|---|
| Start-up | `SSLRequest` and `GSSENCRequest` (both refused), `StartupMessage`, protocol version negotiation |
| Authentication | `trust`, cleartext `password`, `md5`, `SCRAM-SHA-256` |
| Simple query | `Query`, several statements at once |
| Extended query | `Parse`, `Bind`, `Describe`, `Execute`, `Close`, `Flush`, `Sync`, row limits, pipelining |
| Values | `int4`, `int8`, `text`, `bool`, `NULL`; text and binary formats |
| Sessions | transactions, `SET`/`SHOW`, query cancellation, `Terminate` |
| SQL | `CREATE TABLE`, `DROP TABLE`, `INSERT`, `SELECT` with one equality filter, `DELETE`, `BEGIN`/`COMMIT`/`ROLLBACK`, `version()`, `pg_sleep()` |

**Left out:**

- TLS and GSSAPI encryption, `SCRAM-SHA-256-PLUS`, OAuth, Kerberos, certificate login.
- `COPY`, `LISTEN`/`NOTIFY`, replication, the function call sub-protocol.
- Protocol 3.2 (long cancel keys).
- Everything else about SQL: joins, `UPDATE`, ordering, indexes, expressions, comments, quoted identifiers, system catalogs. `psql` commands such as `\d` need the catalogs, so they do not work.
- **Saving anything to disk.** Everything is lost when `pachy` stops.

> With `--auth password` the password crosses the network in clear text, and `trust` asks for none. Keep `pachy` on `127.0.0.1`.

## Command line

```text
pachy serve [--host <HOST>] [--port <PORT>] [--auth <METHOD>] [--config <FILE>]
            [--max-connections <N>] [--max-message <BYTES>]
            [--auth-timeout <SECS>] [--timeout <SECS>]
            [--max-tables <N>] [--max-rows <N>] [--max-prepared <N>]
            [--test-nonce <TEXT>] [--test-salt <HEX>]
pachy verifier [--test-salt <HEX>]
pachy --help | --version
```

| Flag of `serve` | Meaning | Environment variable | Default | Allowed |
|---|---|---|---|---|
| `--host` | Address to listen on | `PACHY_HOST` | `127.0.0.1` | IP address or host name |
| `--port` | Port to listen on | `PACHY_PORT` | `5432` | 0 to 65535; 0 lets the system choose |
| `--auth` | [How users log in](#authentication) | `PACHY_AUTH` | `scram-sha-256` | `scram-sha-256`, `md5`, `password`, `trust` |
| `--max-connections` | Sessions at once | `PACHY_MAX_CONNECTIONS` | `100` | 1 to 4096 |
| `--max-message` | Largest [message length field](#framing) accepted | `PACHY_MAX_MESSAGE` | `1048576` | 1024 to 67108864 |
| `--auth-timeout` | Seconds from connecting to the first `ReadyForQuery` | `PACHY_AUTH_TIMEOUT` | `10` | 1 to 3600 |
| `--timeout` | Seconds for a started message to arrive in full, and for each write | `PACHY_TIMEOUT` | `10` | 1 to 3600 |
| `--max-tables` | Tables that may exist | `PACHY_MAX_TABLES` | `64` | 1 to 10000 |
| `--max-rows` | Rows in one table | `PACHY_MAX_ROWS` | `10000` | 1 to 10000000 |
| `--max-prepared` | Prepared statements, and separately portals, per session | `PACHY_MAX_PREPARED` | `100` | 1 to 100000 |
| `--test-nonce` | **Testing only.** The server's part of the SCRAM nonce | none | random | printable ASCII without `,` |
| `--test-salt` | **Testing only.** The salt for `md5` and for SCRAM built from a plain password | none | random | 32 hex digits (16 bytes); `md5` uses the first 4 |
| `--config` | A TOML file | `PACHY_CONFIG` | none | a path |

A real server must choose fresh random nonces and salts, or a recorded login can be replayed. The two `--test-` flags exist so that the tests can predict every byte. `pachy` logs a warning when either is used.

`pachy verifier` reads one line, a password, from standard input, and prints the [SCRAM verifier](#the-verifier) for it on standard output, followed by a newline. Its only flag is `--test-salt`. An empty password is an error.

`pachy serve` writes nothing to standard output. Logs and errors go to standard error. `RUST_LOG` controls logging; without it the level is `info`. A password or verifier is never logged.

## Configuration

`serve` reads a TOML file only if `--config` or `PACHY_CONFIG` names one. A named file that cannot be read is an error.

```toml
# pachy.toml
[server]
host = "127.0.0.1"
port = 5432
auth = "scram-sha-256"
max_connections = 100
max_message = 1048576
auth_timeout = 10
timeout = 10

[database]
max_tables = 64
max_rows = 10000
max_prepared = 100

[[users]]
name = "alice"
password = "secret"

[[users]]
name = "bob"
verifier = "SCRAM-SHA-256$4096:AAECAwQFBgcICQoLDA0ODw==$THoPhoTAuqyoQsK4dUHncUzgfD8fdmhsgKZhWVqNP5U=:7YiHMMi2OcXGRogub03Ek06JRZ9bkhTOdCzHa5iPLiQ="
```

All tables and keys are optional. An unknown table or key, a value of the wrong type, or a value outside the allowed range is an error.

**Users.** Each `[[users]]` entry has a `name` and exactly one of `password` or `verifier`. Names and passwords may not be empty, and two entries may not share a name. The environment variables `PACHY_USER` and `PACHY_PASSWORD`, set together, add one more user, or replace the user of that name. There is no default user. With `--auth` other than `trust`, having no user is an error. With `--auth md5`, a user that has only a verifier is an error, because MD5 needs the password itself.

For each setting, the first of these that is present wins: **flag, environment variable, configuration file, default**.

## Protocol

### Overview

There are two roles. The **server**, which PostgreSQL calls the *backend*, listens on TCP; 5432 is the [assigned port](https://www.iana.org/assignments/service-names-port-numbers/service-names-port-numbers.xhtml?search=postgresql) and needs no special rights. A **client**, the *frontend*, connects and **speaks first**.

A session goes through these phases:

```text
client                                        server
  | --- SSLRequest (optional) ----------------> |
  | <-------------------------------------- 'N' |
  | --- StartupMessage -----------------------> |
  | <------------- authentication request ----- |
  | --- password or SASL messages ------------> |
  | <------------------------ AuthenticationOk  |
  | <------------- ParameterStatus (several)    |
  | <------------------------- BackendKeyData   |
  | <------------------------- ReadyForQuery    |
  |          ... queries, any number ...        |
  | --- Terminate ----------------------------> |
  |                  (TCP closes)               |
```

After `ReadyForQuery` the client may send queries in two styles: **simple** (one message with SQL text) and **extended** (several messages that prepare a statement, bind values to it, and run it).

### Message format

All integers are **big-endian**. A **String** is its bytes followed by one zero byte (§54.6).

Every message, with one exception, is:

```text
+------+-------------------+-------------------------+
| type |   length (int32)  |  body (length - 4 bytes) |
+------+-------------------+-------------------------+
  1 byte       4 bytes
```

The **length counts itself and the body, but not the type byte**. A `Sync` has no body, so it is the five bytes `53 00 00 00 04`.

The exception is the very first message of a connection (`StartupMessage`, `SSLRequest`, `GSSENCRequest`, `CancelRequest`), which **has no type byte**: it is a length (counting itself) followed by a code.

| Offset | Size | Field | Meaning |
|---|---|---|---|
| 0 | 4 | length | Bytes in the whole message |
| 4 | 4 | code | `0x00030000` (protocol 3.0), `80877103` (SSL), `80877104` (GSS), `80877102` (cancel) |
| 8 | length − 8 | body | Depends on the code |

The same letter means different things in the two directions: `D` is `Describe` from a client and `DataRow` from the server, `E` is `Execute` or `ErrorResponse`, and so on.

### Framing

Read the type byte, then the four length bytes, then exactly `length − 4` bytes. TCP gives you any part of this at a time, and several messages at once.

- A first message whose length is below 8 or above **10000** closes the connection with no reply.
- A later message whose length is below 4 or above `--max-message` gets [`FATAL` `08P01`](#errorresponse-and-noticeresponse) `invalid message length`, and the connection closes.
- A body that does not parse (a missing zero byte, a count that runs past the end, bytes left over) gets `FATAL` `08P01` `invalid message format`, and the connection closes.
- A type byte the server does not know gets `FATAL` `08P01` `invalid frontend message type N`, where `N` is the byte in decimal, and the connection closes.

### The first message

**`SSLRequest`** (`00 00 00 08 04 d2 16 2f`) and **`GSSENCRequest`** (`00 00 00 08 04 d2 16 30`): the server answers with the single byte `N` (`4e`), meaning no encryption. The client then sends its `StartupMessage` on the same connection. Each may be sent once, in either order.

**`CancelRequest`**: see [Cancelling a query](#cancelling-a-query).

**`StartupMessage`**: the code is the protocol version, the high 16 bits the major number and the low 16 bits the minor. The body is pairs of Strings, name then value, ended by one extra zero byte that must be the last byte of the message.

```text
00 00 00 21                                      length 33
00 03 00 00                                      protocol 3.0
75 73 65 72 00  61 6c 69 63 65 00                "user" "alice"
64 61 74 61 62 61 73 65 00  61 70 70 00          "database" "app"
00                                               end of the list
```

- `user` is required and not empty. Without it: `FATAL` `28000` `no PostgreSQL user name specified in startup packet`.
- `database` and all other parameters are accepted and ignored.
- A body that is not made of pairs ended by a final zero byte: `FATAL` `08P01` `invalid startup packet layout: expected terminator as last byte`.

**Version negotiation** (§54.2.1). If the major number is not 3: `FATAL` `0A000` `unsupported frontend protocol M.N: server supports 3.0`. If the major number is 3 but the minor is above 0, or if any parameter name begins with `_pq_.`, the server first sends **`NegotiateProtocolVersion`** and then carries on in version 3.0:

| Offset | Size | Field |
|---|---|---|
| 0 | 1 | type `v` |
| 1 | 4 | length |
| 5 | 4 | the newest protocol version the server has: `0x00030000` |
| 9 | 4 | number of option names that follow |
| 13 | … | each `_pq_.` name the server did not recognize, as a String |

The manual calls the first field a minor version number; PostgreSQL itself sends the whole version, and `pachy` does the same. For a request of 3.2 with the option `_pq_.foo`:

```text
76 00 00 00 15  00 03 00 00  00 00 00 01  5f 70 71 5f 2e 66 6f 6f 00
```

### Authentication

Every authentication message from the server has type `R`, and its first four body bytes say which it is.

| Code | Name | Rest of the body |
|---|---|---|
| 0 | `AuthenticationOk` | nothing |
| 3 | `AuthenticationCleartextPassword` | nothing |
| 5 | `AuthenticationMD5Password` | 4 salt bytes |
| 10 | `AuthenticationSASL` | mechanism names as Strings, then one zero byte |
| 11 | `AuthenticationSASLContinue` | SASL data, no terminator |
| 12 | `AuthenticationSASLFinal` | SASL data, no terminator |

The client answers with messages of type `p`. Which layout `p` has depends on what the server asked for.

A failed login is always `FATAL` `28P01` `password authentication failed for user "NAME"`, then close. An **unknown user** goes through exactly the same exchange as a known one, with an invented salt, and fails at the end with the same error, so that nobody can find out which names exist. (The invented SCRAM salt for one name stays the same while the server runs.)

A message of another type in this phase is `FATAL` `08P01` `invalid frontend message type N`.

#### trust

The server sends `AuthenticationOk` at once. Any user name is accepted.

#### password

The server sends `R` code 3. The client sends the password as a String:

```text
S: 52 00 00 00 08 00 00 00 03
C: 70 00 00 00 0b 73 65 63 72 65 74 00          'p', length 11, "secret"
S: 52 00 00 00 08 00 00 00 00                   AuthenticationOk
```

Compare without returning early at the first wrong byte.

#### md5

The server sends `R` code 5 with a fresh salt. The client sends a String equal to `md5` followed by

```text
hex( MD5( hex( MD5(password ‖ username) ) ‖ salt ) )
```

where `‖` joins bytes and `hex` is 32 lower-case digits. For user `alice`, password `secret`, salt `01 02 03 04`:

```text
S: 52 00 00 00 0c 00 00 00 05 01 02 03 04
C: 70 00 00 00 28 "md598a0412b9c31436fc53776e863350083" 00
S: 52 00 00 00 08 00 00 00 00
```

MD5 is [deprecated in PostgreSQL](https://www.postgresql.org/docs/current/auth-password.html): anyone who steals the stored hash can log in with it. It is here because old clients still use it.

#### SCRAM-SHA-256

SCRAM proves that both sides know the password without ever sending it. Read [RFC 5802 §3](https://www.rfc-editor.org/rfc/rfc5802#section-3) for why it is built this way.

```text
SaltedPassword = PBKDF2-HMAC-SHA-256(password, salt, iterations)   -- 32 bytes
ClientKey      = HMAC(SaltedPassword, "Client Key")
StoredKey      = SHA-256(ClientKey)
ServerKey      = HMAC(SaltedPassword, "Server Key")
AuthMessage    = client-first-message-bare + "," + server-first-message + ","
                 + client-final-message-without-proof
ClientProof    = ClientKey XOR HMAC(StoredKey, AuthMessage)
ServerSignature = HMAC(ServerKey, AuthMessage)
```

`HMAC(key, text)` is HMAC-SHA-256. To check a proof, the server computes `HMAC(StoredKey, AuthMessage)`, XORs the client's proof with it to recover a `ClientKey`, and checks that its SHA-256 equals `StoredKey`. The server therefore never needs the password or `ClientKey`, only the **verifier**.

PostgreSQL applies SASLprep to passwords. `pachy` uses the bytes as they are *(our choice)*, which is the same for ASCII passwords. The iteration count is 4096 for passwords from the configuration.

The exchange is:

| Step | Message | Content |
|---|---|---|
| 1 | S `R` 10 | `SCRAM-SHA-256` |
| 2 | C `p` (**`SASLInitialResponse`**) | String mechanism name, int32 length of the data, then *client-first* |
| 3 | S `R` 11 | *server-first* |
| 4 | C `p` (**`SASLResponse`**) | *client-final*, only the data |
| 5 | S `R` 12 | *server-final* |
| 6 | S `R` 0 | |

The data is ASCII text made of `name=value` attributes:

```text
client-first  = gs2-header client-first-bare
gs2-header    = ("n" | "y") "," ","
client-first-bare = "n=" user "," "r=" cnonce ["," ext]
server-first  = "r=" cnonce snonce "," "s=" base64(salt) "," "i=" iterations
client-final  = "c=" base64(gs2-header) "," "r=" cnonce snonce "," "p=" base64(ClientProof)
server-final  = "v=" base64(ServerSignature)
```

- `cnonce` is one or more printable ASCII characters other than `,`. `snonce` is 18 random bytes in base64, or `--test-nonce`.
- The `user` in *client-first* is ignored: the name from the `StartupMessage` counts. `libpq` sends it empty.
- A `gs2-header` of `p=...` asks for channel binding, which needs TLS; it is a malformed message here. `c=` must be the base64 of the header the client sent (`biws` for `n,,`, `eSws` for `y,,`).
- A mechanism other than `SCRAM-SHA-256`: `FATAL` `08P01` `client selected an invalid SASL authentication mechanism`.
- Anything that does not parse, or a nonce or `c=` that does not match, or a proof that is not 32 bytes: `FATAL` `08P01` `malformed SCRAM message`.
- A well-formed proof that does not verify: the `28P01` above.

A complete exchange with user `alice`, password `secret`, `--test-salt 000102030405060708090a0b0c0d0e0f` and `--test-nonce SERVERNONCE`:

```text
S: R 10  "SCRAM-SHA-256\0\0"
C: p     "SCRAM-SHA-256\0" 00 00 00 1c "n,,n=,r=rOprNGfwEbeRWgbNEkqO"
S: R 11  "r=rOprNGfwEbeRWgbNEkqOSERVERNONCE,s=AAECAwQFBgcICQoLDA0ODw==,i=4096"
C: p     "c=biws,r=rOprNGfwEbeRWgbNEkqOSERVERNONCE,p=q0wSh2TY2VVNWb8BYNVIkg3ENo84npdGWSTXXid+ER8="
S: R 12  "v=Yzy31xQwyVAiXqWq/EQNCieOE932Go3zuJr9q/fwHEw="
S: R 0
```

The first message is, byte for byte:

```text
52 00 00 00 17 00 00 00 0a 53 43 52 41 4d 2d 53 48 41 2d 32 35 36 00 00
|  |           |           "SCRAM-SHA-256" 0, then 0 to end the list
|  |           code 10
|  length 23
'R'
```

#### The verifier

The text PostgreSQL stores for a SCRAM password, and the text `pachy verifier` prints:

```text
SCRAM-SHA-256$<iterations>:<base64 salt>$<base64 StoredKey>:<base64 ServerKey>
```

A verifier in the configuration may use any iteration count from 1 to 1000000 and any salt. For password `secret` with the test salt above:

```console
$ echo secret | pachy verifier --test-salt 000102030405060708090a0b0c0d0e0f
SCRAM-SHA-256$4096:AAECAwQFBgcICQoLDA0ODw==$THoPhoTAuqyoQsK4dUHncUzgfD8fdmhsgKZhWVqNP5U=:7YiHMMi2OcXGRogub03Ek06JRZ9bkhTOdCzHa5iPLiQ=
```

### After authentication

The server sends, in this order:

1. `AuthenticationOk` (as above). If `--max-connections` sessions already exist, `FATAL` `53300` `sorry, too many clients already` follows it instead of the rest.
2. Six **`ParameterStatus`** messages (type `S`: String name, String value), in this order:

| Name | Value |
|---|---|
| `server_version` | `18.0` |
| `server_encoding` | `UTF8` |
| `client_encoding` | `UTF8` |
| `DateStyle` | `ISO, MDY` |
| `integer_datetimes` | `on` |
| `standard_conforming_strings` | `on` |

3. **`BackendKeyData`** (type `K`): int32 process ID, then a 4-byte secret. The ID is 1 for the first session that authenticates, 2 for the next, and so on. The secret is random.
4. **`ReadyForQuery`** (type `Z`): one status byte.

| Status | Meaning |
|---|---|
| `I` | Idle: not in a transaction block |
| `T` | In a transaction block |
| `E` | In a failed transaction block |

With `trust` and one client, the whole reply to the `StartupMessage` is:

```text
52 00 00 00 08 00 00 00 00                                       AuthenticationOk
53 00 00 00 18 "server_version" 00 "18.0" 00                     ParameterStatus
53 00 00 00 19 "server_encoding" 00 "UTF8" 00
53 00 00 00 19 "client_encoding" 00 "UTF8" 00
53 00 00 00 17 "DateStyle" 00 "ISO, MDY" 00
53 00 00 00 19 "integer_datetimes" 00 "on" 00
53 00 00 00 23 "standard_conforming_strings" 00 "on" 00
4b 00 00 00 0c 00 00 00 01 xx xx xx xx                          BackendKeyData, ID 1
5a 00 00 00 05 49                                                ReadyForQuery, idle
```

**`Terminate`** (type `X`, `58 00 00 00 04`) ends a session: the server closes the connection without a reply. A client that just closes is treated the same, and any open transaction is rolled back.

### ErrorResponse and NoticeResponse

Both have the same body: a list of fields, each one **type byte and a String**, ended by a zero byte. `ErrorResponse` has type `E`, `NoticeResponse` type `N`. `pachy` sends four fields, in this order (§54.8):

| Field | Meaning | Values |
|---|---|---|
| `S` | Severity, possibly translated | `ERROR`, `FATAL`, `WARNING` |
| `V` | Severity, never translated | the same |
| `C` | SQLSTATE code | five characters, [appendix A](https://www.postgresql.org/docs/current/errcodes-appendix.html) |
| `M` | Message for people | free text for `ERROR`; fixed for `FATAL` |

`ERROR` ends the current statement and the session goes on. `FATAL` ends the session. The `M` text of every `FATAL` is given on this page word for word. The text of an `ERROR` or a `WARNING` is yours to write; the code is not.

```text
45 00 00 00 2d                                      'E', length 45
53 45 52 52 4f 52 00                                S "ERROR"
56 45 52 52 4f 52 00                                V "ERROR"
43 34 32 50 30 31 00                                C "42P01"
4d 6e 6f 20 73 75 63 68 20 74 61 62 6c 65 20 22 75 22 00     M "no such table \"u\""
00                                                  end of fields
```

| Code | Name | Raised when |
|---|---|---|
| `08P01` | protocol_violation | a message is malformed or out of place; a `Bind` has the wrong number of values or formats |
| `0A000` | feature_not_supported | an unsupported version, parameter type or message |
| `22003` | numeric_value_out_of_range | a number does not fit its type |
| `22021` | character_not_in_repertoire | text that is not UTF-8 |
| `22P02` | invalid_text_representation | a string that is not a number or a boolean |
| `22P03` | invalid_binary_representation | a binary value of the wrong length |
| `25001` | active_sql_transaction | `BEGIN` inside a transaction (warning) |
| `25P01` | no_active_sql_transaction | `COMMIT` or `ROLLBACK` outside one (warning) |
| `25P02` | in_failed_sql_transaction | any other statement in a failed block |
| `26000` | invalid_sql_statement_name | no such prepared statement |
| `28000` | invalid_authorization_specification | no user name |
| `28P01` | invalid_password | the login failed |
| `34000` | invalid_cursor_name | no such portal |
| `40001` | serialization_failure | a commit lost to a concurrent one |
| `42601` | syntax_error | SQL that does not parse |
| `42622` | name_too_long | an identifier longer than 63 bytes |
| `42701` | duplicate_column | the same column twice |
| `42703` | undefined_column | no such column |
| `42704` | undefined_object | `SHOW` of an unknown name |
| `42804` | datatype_mismatch | a value of the wrong type |
| `42P01` | undefined_table | no such table |
| `42P03` | duplicate_cursor | a named portal already exists |
| `42P05` | duplicate_prepared_statement | a named statement already exists |
| `42P07` | duplicate_table | the table already exists |
| `42P18` | indeterminate_datatype | a parameter number is skipped |
| `53300` | too_many_connections | the server is full |
| `54000` | program_limit_exceeded | a limit on tables, rows, statements or parameters |
| `55000` | object_not_in_prerequisite_state | a finished statement is run again |
| `57014` | query_canceled | the statement was cancelled |
| `57P01` | admin_shutdown | the server is stopping |

### The SQL language

Keywords and identifiers are not case sensitive. An identifier is a letter or `_` followed by letters, digits and `_`, at most 63 bytes, and is folded to lower case. White space is space, tab, CR and LF. These words are reserved and cannot be names: `select from where and insert into values create drop table delete true false null`. There are no comments and no quoted identifiers.

```text
script     = [statement] {";" [statement]}
statement  = create | drop | insert | select | delete | txn | set | show
create     = "CREATE" "TABLE" name "(" name type {"," name type} ")"
type       = "int" | "integer" | "int4" | "bigint" | "int8" | "text" | "bool" | "boolean"
drop       = "DROP" "TABLE" name
insert     = "INSERT" "INTO" name ["(" name {"," name} ")"] "VALUES" row {"," row}
row        = "(" value {"," value} ")"
select     = "SELECT" ("*" | item {"," item}) ["FROM" name [filter]]
item       = name | value | "version" "(" ")" | "pg_sleep" "(" seconds ")"
delete     = "DELETE" "FROM" name [filter]
filter     = "WHERE" name "=" value
value      = integer | string | "TRUE" | "FALSE" | "NULL" | "$" digits
integer    = ["-"] digits
string     = "'" {any character except "'" | "''"} "'"
txn        = "BEGIN" | "START" "TRANSACTION" | "COMMIT" | "END" | "ROLLBACK" | "ABORT"
set        = "SET" name ("=" | "TO") (value | name)
show       = "SHOW" name
```

In a string `''` is one quote, and a backslash is an ordinary character. `*` and column names need `FROM`; `pg_sleep` must be the only item and have no `FROM`. `seconds` is a number from 0 to 3600, possibly with a decimal point. A table has at most 32 columns.

**Types and their wire form:**

| Type | OID | Size | Text form | Binary form |
|---|---|---|---|---|
| `bool` | 16 | 1 | `t` or `f` | one byte, 1 or 0 |
| `int8` | 20 | 8 | decimal | 8 bytes, signed |
| `int4` | 23 | 4 | decimal | 4 bytes, signed |
| `text` | 25 | −1 | the bytes | the bytes |
| `void` | 2278 | 4 | empty | empty |

The **size** is what `RowDescription` carries; −1 means variable. `void` is only the result of `pg_sleep`.

Text **input** for `bool` accepts `t`, `true`, `1`, `f`, `false`, `0`, in any case. Text input for numbers accepts an optional `-` and digits.

**Values and columns.** An integer literal is `int4` if it fits, else `int8`; one that does not fit `int8` is `22003`. A string literal is `text`, unless it is compared with or inserted into a column of another type, when it is read as that type (`22P02` if it cannot be). An integer fits an `int4` or `int8` column if it is in range (`22003`), and nothing else. `TRUE` and `FALSE` fit only `bool`. `NULL` fits any column. Any other combination is `42804`. `column = NULL` matches no row, and neither does a `NULL` in the column.

**Result columns.** A selected column is named after itself. A constant or parameter is named `?column?` *(our choice; PostgreSQL names booleans differently)*, `version()` is `version` and `pg_sleep()` is `pg_sleep`. Their types are the constant's type, `text` for `NULL` and untyped parameters, `text` for `version()` and `void` for `pg_sleep()`. `version()` returns text beginning `PostgreSQL 18.0 (pachy `.

**Rows come back in the order they were inserted.** A `SELECT` without `FROM` returns one row.

**Command tags**, sent in `CommandComplete`:

| Statement | Tag |
|---|---|
| `CREATE TABLE`, `DROP TABLE` | `CREATE TABLE`, `DROP TABLE` |
| `INSERT` | `INSERT 0 n` (the `0` is historical) |
| `SELECT` | `SELECT n` |
| `DELETE` | `DELETE n` |
| `BEGIN`, `START TRANSACTION` | the same words |
| `COMMIT`, `END` | `COMMIT`, or `ROLLBACK` in a failed block |
| `ROLLBACK`, `ABORT` | `ROLLBACK` |
| `SET`, `SHOW` | `SET`, `SHOW` |

`SET` accepts any name and value and does nothing. `SHOW` knows the six [ParameterStatus](#after-authentication) names, without regard to case, and returns one `text` column named as you typed it in lower case.

### Simple query

`Query` is type `Q` with a String of SQL. The server answers with, **for each statement in turn**:

- for a statement returning rows: `RowDescription`, one `DataRow` per row, `CommandComplete`;
- for any other: `CommandComplete`;

and then, once, `ReadyForQuery`. The `RowDescription` of `pg_sleep` goes out before the sleep, so a cancelled one is `T` then `E`. A `$n` in a simple query is `42601` *(our choice)*. A query with no statement at all (empty, blank or only `;`) is answered by `EmptyQueryResponse` (type `I`, no body) and `ReadyForQuery`.

The whole string is **parsed before anything runs**: a syntax error in the last statement means none ran. At the first error the server sends `ErrorResponse`, skips the remaining statements and sends `ReadyForQuery`.

**`RowDescription`** (type `T`): int16 number of columns, then for each:

| Size | Field | `pachy` sends |
|---|---|---|
| String | name | |
| 4 | table OID | 0 *(our choice; PostgreSQL identifies the table)* |
| 2 | column number | 0 *(our choice)* |
| 4 | type OID | see above |
| 2 | type size | see above |
| 4 | type modifier | −1 |
| 2 | format | 0 text, 1 binary |

**`DataRow`** (type `D`): int16 number of values, then for each an int32 length and that many bytes. A length of **−1** means `NULL`, and no bytes follow. A length of 0 is an empty string.

**`CommandComplete`** (type `C`): the tag as a String.

A simple query transcript:

```text
C: Q "SELECT id, name FROM users\0"
S: T 2 columns: id (int4), name (text)
S: D "1" "ada"
S: D "2" NULL
S: C "SELECT 2\0"
S: Z I
```

```text
C: 51 00 00 00 1f "SELECT id, name FROM users" 00

S: 54 00 00 00 32 00 02
      69 64 00           00 00 00 00 00 00 00 00 00 17 00 04 ff ff ff ff 00 00    "id"
      6e 61 6d 65 00     00 00 00 00 00 00 00 00 00 19 ff ff ff ff ff ff 00 00    "name"
S: 44 00 00 00 12 00 02  00 00 00 01 31  00 00 00 03 61 64 61                     1, "ada"
S: 44 00 00 00 0f 00 02  00 00 00 01 32  ff ff ff ff                              2, NULL
S: 43 00 00 00 0d 53 45 4c 45 43 54 20 32 00                                      "SELECT 2"
S: 5a 00 00 00 05 49
```

### Transactions

Outside a `BEGIN`, each `Query` message is **one implicit transaction**: all its statements take effect together, or, at the first error, none. In the extended protocol, everything between two `Sync` messages is one implicit transaction.

`BEGIN` turns the current transaction into a **block**, which lasts until `COMMIT` or `ROLLBACK`, possibly many messages later. Statements run before the `BEGIN` in the same message become part of the block. An error inside a block puts it in the **failed** state (`ReadyForQuery` shows `E`): every statement except `COMMIT`, `END`, `ROLLBACK` and `ABORT` gets `25P02`, and `COMMIT` then answers `ROLLBACK`.

`BEGIN` inside a block sends a `WARNING` `25001` notice before its `CommandComplete`. `COMMIT` or `ROLLBACK` outside a block sends a `WARNING` `25P01` notice before its `CommandComplete`; in the middle of an implicit transaction it also ends that transaction, and what follows begins a new one.

**Isolation** *(our choice)*. A transaction's changes are invisible to other sessions until it commits. It sees its own changes, and for tables it has not changed, the latest committed rows. The first time it changes a table (or creates or drops one), it notes what that name held. At commit, if another transaction has since committed a change to any of those names, the commit fails with `40001`, nothing of the transaction takes effect, and the block is over.

```text
A: BEGIN; INSERT INTO t VALUES (1)      B: BEGIN; INSERT INTO t VALUES (2)
A: COMMIT          -> COMMIT            B: COMMIT          -> 40001
```

### Extended query

The extended protocol splits a query into steps (§54.2.3):

1. **`Parse`** turns SQL text with placeholders `$1`, `$2`, ... into a named **prepared statement**.
2. **`Bind`** gives a prepared statement values, producing a named **portal**: a statement ready to run.
3. **`Execute`** runs a portal, possibly a few rows at a time.
4. **`Sync`** ends the group.

An empty name means the **unnamed** statement or portal, which the next `Parse` or `Bind` of the unnamed one silently replaces. A `Query` message destroys both.

The server does not send `ReadyForQuery` until `Sync`, and it **may hold replies back** until `Sync` or `Flush`.

| Client message | Type | Body | Success reply |
|---|---|---|---|
| `Parse` | `P` | String statement, String query, int16 *n*, *n* × int32 type OID | `ParseComplete` `1` |
| `Bind` | `B` | see below | `BindComplete` `2` |
| `Describe` | `D` | byte `S` or `P`, String name | see below |
| `Execute` | `E` | String portal, int32 row limit | rows, then `CommandComplete`, `PortalSuspended` or `EmptyQueryResponse` |
| `Close` | `C` | byte `S` or `P`, String name | `CloseComplete` `3` |
| `Flush` | `H` | empty | none |
| `Sync` | `S` | empty | `ReadyForQuery` `Z` |

`ParseComplete`, `BindComplete`, `CloseComplete`, `NoData` (`n`), `PortalSuspended` (`s`) and `EmptyQueryResponse` (`I`) have no body.

#### Parse

The query holds **one statement at most**, else `42601`. An empty one is allowed. Parsing also checks table and column names and converts literals, so those errors come from `Parse`.

- A named statement must not exist (`42P05`). It lasts until `Close` or the end of the session.
- The number of parameters is the larger of the highest `$n` and the number of OIDs given; more than 100 is `54000`.
- An OID of 0, or none, lets the server choose: the type of the column the parameter is compared with or inserted into; `text` if it is only selected. If a parameter appears twice, the first place decides.
- A parameter number that the query skips, with no OID given, is `42P18`.
- The server accepts OIDs 0, 16, 20, 23 and 25; any other is `0A000`. A given OID must suit every place the parameter is used: `int4` and `int8` suit each other, else it must be the column's type (`42804`).
- A `Parse` of the unnamed statement that fails still destroys the old one.

```text
C: 50 00 00 00 32  73 31 00  "SELECT name FROM users WHERE id = $1" 00  00 01  00 00 00 17
   'P'  length 50  "s1"      query                                        1 OID  int4
S: 31 00 00 00 04
```

#### Bind

| Size | Field |
|---|---|
| String | portal name |
| String | statement name |
| 2 | *C*, the number of parameter format codes |
| 2 × *C* | format codes, 0 text or 1 binary |
| 2 | *P*, the number of parameter values |
| per value | int32 length (−1 for `NULL`), then that many bytes |
| 2 | *R*, the number of result format codes |
| 2 × *R* | format codes |

*C* and *R* may be 0 (everything is text), 1 (the one code applies to all), or exactly the number of parameters or result columns. Errors: unknown statement `26000`; an existing named portal `42P03`; *P* different from the number of parameters, or a bad *C*, *R* or code `08P01`; a value that does not convert `22P02`, `22003`, `22P03` (binary `int4` not 4 bytes, `int8` not 8, `bool` not 1 byte of 0 or 1) or `22021`.

```text
C: 42 00 00 00 1a    'B', length 26
   00                portal ""
   73 31 00          statement "s1"
   00 01 00 01       one format code: binary
   00 01             one value
   00 00 00 04 00 00 00 01       int4 1
   00 01 00 00       one result format: text
S: 32 00 00 00 04
```

#### Describe

For a **statement** (`S`), the reply is **`ParameterDescription`** (type `t`: int16 count, then an int32 type OID each), followed by `RowDescription` with every format 0 (formats are not chosen yet), or `NoData` if it returns no rows. For a **portal** (`P`), it is `RowDescription` with the formats from `Bind`, or `NoData`. An unknown statement is `26000`, an unknown portal `34000`.

#### Execute

Runs a portal. **It never sends `RowDescription`.** The row limit 0 (or negative) means all rows.

- A `SELECT` sends at most *limit* `DataRow`s. If the limit is above 0 and exactly that many were sent, it sends `PortalSuspended`, even if none remain. Otherwise it sends `CommandComplete`, whose tag counts the rows of **this** `Execute` only. Another `Execute` of a finished portal sends `SELECT 0`.
- The rows are fixed at the first `Execute`.
- Any other statement runs completely. A second `Execute` of it is `55000`.
- An empty statement gives `EmptyQueryResponse`.
- An unknown portal is `34000`. The statement's table is looked up again, so it may be `42P01` by now.

#### Close

Closes a statement or portal. It is **not an error if it does not exist**. Closing a statement closes the portals made from it.

#### Sync and errors

`Sync` commits the implicit transaction (or rolls it back, after an error), then sends `ReadyForQuery`. A commit that fails sends `ErrorResponse` first. Outside a block, `Sync` destroys all portals; so does anything that ends a block. Statements remain.

When an error happens while handling an extended-protocol message, the server sends `ErrorResponse` and then **reads and throws away every message until `Sync`** (but `Terminate` still ends the session). This is what makes **pipelining** safe: a client may send many `Parse`, `Bind` and `Execute` messages at once without waiting.

In a failed block, `Parse` and `Bind` of anything but `COMMIT`, `END`, `ROLLBACK`, `ABORT` or an empty statement is `25P02`, as is `Execute` of such a portal.

#### Limits on statements and portals

A `Parse` or `Bind` that would make a session hold more than `--max-prepared` statements, or portals, counting the unnamed one, is `54000`.

A transcript that pipelines two inserts (`t` has one `int` column, and the unnamed statement is used):

```text
C: P "" "INSERT INTO t VALUES ($1)" 0     B "" "" [] ["5"] []     E "" 0
C: B "" "" [] ["x"] []                    E "" 0                  S
S: 1  2  C "INSERT 0 1"
S: E 22P02
S: Z I                                     the first insert is rolled back too
```

A row limit across two `Execute` messages, over a three-row table:

```text
C: P "" "SELECT a FROM t" 0   B "" "" [] [] []   E "" 2   E "" 2   S
S: 1 2 D"1" D"2" s D"3" C"SELECT 1" Z I
```

### Other messages

- `FunctionCall` (`F`) is not supported: `ERROR` `0A000`, then `ReadyForQuery`.
- `CopyData` (`d`), `CopyDone` (`c`) and `CopyFail` (`f`) outside a copy are ignored.
- A `p` after authentication, or any other unknown type, is the `FATAL` `08P01` of [Framing](#framing).
- Text that is not valid UTF-8 in SQL, a name or a parameter is `22021`.

### Cancelling a query

The client opens a **second connection** and sends, instead of a `StartupMessage`:

| Offset | Size | Field |
|---|---|---|
| 0 | 4 | 16 |
| 4 | 4 | 80877102 (`04 d2 16 2e`) |
| 8 | 4 | process ID |
| 12 | 4 | secret, from `BackendKeyData` |

The server **sends nothing** and closes. If the ID and secret match a session that is running a statement, that statement stops with `57014`, and, as with any error, the rest of its message is skipped. Only `pg_sleep` runs long enough to be caught. A request that matches nothing, or arrives when the session is idle, has no effect, and does not affect a later statement.

```text
00 00 00 10  04 d2 16 2e  00 00 00 01  9f 3a 5c 11
```

A cancel connection does not count towards `--max-connections`.

### States

| State | Accepts | On anything else |
|---|---|---|
| Start-up | SSL or GSS request (once each), `StartupMessage`, `CancelRequest` | close |
| Authenticating | `p` | `FATAL` `08P01` |
| Ready | `Q`, `P`, `B`, `D`, `E`, `C`, `H`, `S`, `F`, `d`, `c`, `f`, `X` | `FATAL` `08P01` |
| Skipping (after an extended error) | `S` ends it; `X` closes | discarded |

### Timing

- `--auth-timeout` runs from accepting the socket until the first `ReadyForQuery`. When it expires, the server closes without a message.
- Once one byte of a message has arrived, the rest must arrive within `--timeout`, else the server closes. An idle session may stay for ever.
- A write that makes no progress for `--timeout` closes the connection.
- Messages are answered in the order they arrived. Sessions do not wait for one another, except to read and write the shared data, which never waits for a client.

### Stopping

On Ctrl-C the server stops accepting, ends every session that has reached `ReadyForQuery` with `FATAL` `57P01` `terminating connection due to administrator command`, including sessions inside `pg_sleep`, and closes the others. Open transactions are lost. It exits with status 0 within 5 seconds, even if a client is not reading.

## Behavior

1. **R1** `--help` lists the flags and the subcommands; `--version` prints the name and version.
2. **R2** `serve` logs `listening on HOST:PORT` with the address actually bound. A busy port is exit status 1; a bad flag or value is 2.
3. **R3** `SSLRequest` and `GSSENCRequest` are answered with `N`, and the connection continues.
4. **R4** A first message with a bad length closes the connection with no reply.
5. **R5** With `trust`, a `StartupMessage` gets `AuthenticationOk`, the six parameters, `BackendKeyData` and `ReadyForQuery`, however its bytes are split.
6. **R6** A missing user, a bad layout and a wrong major version get the `FATAL` errors above.
7. **R7** A newer minor version or a `_pq_.` option gets `NegotiateProtocolVersion`, and the session continues.
8. **R8** `Terminate` closes the session.
9. **R9** `Query` is framed correctly: split, several in one read, empty queries answered with `EmptyQueryResponse`.
10. **R10** Syntax errors are `42601`; unknown types, bad lengths and bad bodies are handled as under [Framing](#framing); `F` is `0A000`.
11. **R11** `SELECT` of constants and `version()` returns correct row descriptions, rows and tags.
12. **R12** `CREATE TABLE`, `INSERT`, `SELECT` and `DROP TABLE` work, and data is shared between sessions.
13. **R13** Unknown and duplicate tables and columns, type mismatches, bad numbers and limits give their codes.
14. **R14** `WHERE` and `DELETE` work, with `NULL` matching nothing.
15. **R15** Several statements in one message are answered in order, as one implicit transaction; `SET` and `SHOW` work.
16. **R16** Transaction blocks, the failed state, warnings and the status byte behave as above.
17. **R17** Transactions are isolated, and a conflicting commit is `40001`.
18. **R18** `Parse`, `Bind`, `Describe`, `Execute` and `Sync` work for statements without parameters.
19. **R19** Parameters are typed, described and bound in text form, with their errors.
20. **R20** Binary parameters and results work for every type.
21. **R21** Errors skip to `Sync`; `Close`, `Flush`, named statements and pipelining work.
22. **R22** Row limits, `PortalSuspended` and portal lifetimes are correct.
23. **R23** `password` authentication, including unknown users.
24. **R24** `md5` authentication.
25. **R25** `SCRAM-SHA-256` authentication, including the errors.
26. **R26** `pachy verifier` prints a verifier, and a configured verifier logs in.
27. **R27** A `CancelRequest` with the right key stops `pg_sleep`; a wrong key does nothing.
28. **R28** `--max-connections`, `--max-message`, `--max-tables`, `--max-rows`, `--max-prepared`, `--auth-timeout` and `--timeout` are enforced.
29. **R29** Flags, environment and file are merged with the precedence above; bad configuration is status 2.
30. **R30** Ctrl-C behaves as under [Stopping](#stopping).

## Limits and timeouts

| What | Limit |
|---|---|
| First message | 10000 bytes |
| Later messages | `--max-message` |
| Sessions | `--max-connections` |
| Open sockets, sessions and start-ups together | twice `--max-connections` plus 16; extra ones are closed at once *(our choice)* |
| Tables, rows per table | `--max-tables`, `--max-rows` (`54000`) |
| Columns per table, parameters per statement | 32, 100 (`54000`) |
| Prepared statements, portals | `--max-prepared` each (`54000`) |
| Start-up, partial message, write | `--auth-timeout`, `--timeout`, `--timeout` |

## Errors and exit codes

| Status | Meaning | Examples |
|---|---|---|
| 0 | Success | stopped on Ctrl-C, verifier printed |
| 1 | The system refused | cannot bind the address |
| 2 | Something is wrong with what you gave the program | unknown flag, value out of range, bad configuration, empty password |

Error messages go to standard error, say what was being attempted, and never include a Rust panic.

## Acceptance criteria

- `cargo run -p draugr-harness -- 62 --bin <path to pachy>` passes every stage.
- `psql` connects with each authentication method, creates a table, inserts and selects, and cancels `SELECT pg_sleep(60)` with Ctrl-C.
- A driver that uses prepared statements and binary values (for example [`tokio-postgres`](https://docs.rs/tokio-postgres)) works unchanged.
- Unit tests cover message encoding and decoding (including truncated input), the SQL parser, the SCRAM computation against [RFC 7677 §3](https://www.rfc-editor.org/rfc/rfc7677#section-3), and the transaction rules, all without sockets.
- Integration tests run the server on a port chosen by the system.
- No lock is held across an `await`.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
- No `unwrap`, `expect` or panic is reachable from input or I/O.
