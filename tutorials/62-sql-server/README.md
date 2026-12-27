# 62. SQL server front end

You will build `pachy`, a small in-memory database server that speaks the PostgreSQL wire protocol. You do not need a PostgreSQL client of your own: `psql` and ordinary drivers connect to it as if it were PostgreSQL.

When you are done, you start the server:

```console
$ PACHY_USER=alice PACHY_PASSWORD=secret pachy serve
2026-12-27T17:00:00.000000Z  INFO pachy::server: listening on 127.0.0.1:5432
```

and talk to it with `psql`:

```console
$ PGPASSWORD=secret psql -h 127.0.0.1 -U alice
psql (18.7, server 18.0)
Type "help" for help.

alice=> CREATE TABLE users (id int, name text);
CREATE TABLE
alice=> INSERT INTO users VALUES (1, 'ada'), (2, 'grace');
INSERT 0 2
alice=> SELECT name FROM users WHERE id = 2;
 name  
-------
 grace
(1 row)
```

**Level:** Advanced · **Protocol:** [PostgreSQL frontend/backend protocol](https://www.postgresql.org/docs/current/protocol.html) 3.0, with [SCRAM-SHA-256](https://www.rfc-editor.org/rfc/rfc7677)

## You will learn

- **A length-prefixed binary protocol with phases**, where the same letter means different things in each direction
- **The extended query protocol**: prepared statements, portals, typed parameters, text and binary values
- **Pipelining and error recovery**: skip to `Sync`, then carry on
- **Password authentication done properly**: what a salted challenge protects, and how SCRAM lets a server verify a password it never stores
- **Transactions**: a failed-block state, and optimistic concurrency with a serialization failure
- **Cancelling work** from another connection, safely
- **Compatibility**: being something that other people's software already knows how to talk to

## Before you start

- [Tutorial 50](https://github.com/1funct0ry/draugr/blob/main/tutorials/50-async-echo-chat/README.md), or the same ground: tasks, `select!`, channels, timeouts and graceful shutdown in tokio.
- [Tutorial 37](https://github.com/1funct0ry/draugr/blob/main/tutorials/37-redis/README.md) helps with incremental framing, and [44](https://github.com/1funct0ry/draugr/blob/main/tutorials/44-ldap/README.md) with a server that has its own query language.
- You need no database experience beyond `SELECT` and `INSERT`.
- Tools used in checks: `nc`, `xxd`, and `psql`. Install PostgreSQL's client package (`libpq` on Homebrew, `postgresql-client` on Debian and Ubuntu), or run it from the official Docker image.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
