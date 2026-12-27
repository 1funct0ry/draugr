# 63. Partitioned log broker: specification

## Scope

You build `annal`, a **log broker** that speaks the [Kafka protocol](https://kafka.apache.org/protocol). Producers append records to **topics**. A topic is split into **partitions**, each an append-only log on disk. Consumers read a partition from any **offset** (a record's position in it), and a **consumer group** shares a topic's partitions among its members and remembers how far it got. Reading does not remove anything.

`annal` is one program with a broker, a small client and a log inspector. Existing Kafka clients can talk to the broker.

This page teaches everything you need. The official references are the [protocol guide](https://kafka.apache.org/protocol), the [message format](https://kafka.apache.org/documentation/#messageformat) and the [message definitions](https://github.com/apache/kafka/tree/trunk/clients/src/main/resources/common/message) in Kafka's source. Where `annal` chooses something Kafka leaves open, or differs from it, the rule is marked *(our choice)*.

**Implemented**, one version of each API:

| API key | Name | Version |
|---|---|---|
| 0 | [Produce](#produce-key-0-version-3) | 3 |
| 1 | [Fetch](#fetch-key-1-version-4) | 4 |
| 2 | [ListOffsets](#listoffsets-key-2-version-1) | 1 |
| 3 | [Metadata](#metadata-key-3-version-4) | 4 |
| 8 | [OffsetCommit](#offsetcommit-key-8-version-2) | 2 |
| 9 | [OffsetFetch](#offsetfetch-key-9-version-1) | 1 |
| 10 | [FindCoordinator](#findcoordinator-key-10-version-0) | 0 |
| 11 | [JoinGroup](#joingroup-key-11-version-0) | 0 |
| 12 | [Heartbeat](#heartbeat-key-12-version-0) | 0 |
| 13 | [LeaveGroup](#leavegroup-key-13-version-0) | 0 |
| 14 | [SyncGroup](#syncgroup-key-14-version-0) | 0 |
| 18 | [ApiVersions](#apiversions-key-18-version-0) | 0 |
| 19 | [CreateTopics](#createtopics-key-19-version-2) | 2 |

**Left out:**

- **Replication.** There is one broker, node `0`. It leads every partition and coordinates every group. Tutorials 64 and 65 are about clusters.
- Idempotent and transactional producers. A real client must be told to turn idempotence off if it has it on by default (the Java producer does: `enable.idempotence=false`).
- SASL, TLS, quotas, ACLs.
- "Flexible" (compact, tagged) message versions, fetch sessions, the newer consumer group protocol.
- Deleting topics, log compaction, retention by time.
- Old message formats (magic 0 and 1). The broker stores compressed batches as they are, but the `annal` client neither writes nor reads them.

> There is no authentication: anyone who can reach the port can read and write everything. Keep `annal` on `127.0.0.1`.

## Command line

```text
annal serve [OPTIONS]
annal topic create <NAME> [--partitions <N>] [--server <HOST:PORT>] [--timeout <SECS>]
annal topic list [--server <HOST:PORT>] [--timeout <SECS>]
annal produce <TOPIC> [--partition <N>] [--key-separator <TEXT>] [--timestamp <MS>]
                      [--server <HOST:PORT>] [--timeout <SECS>]
annal consume <TOPIC> [--partition <N>] [--offset <earliest|latest|N>] [--group <ID>]
                      [--count <N>] [--follow] [--print-meta]
                      [--server <HOST:PORT>] [--timeout <SECS>]
annal dump <FILE>
annal --help | --version
```

### `serve`

| Flag | Meaning | Environment variable | Default | Allowed |
|---|---|---|---|---|
| `--host` | Address to listen on | `ANNAL_HOST` | `127.0.0.1` | IP address or host name |
| `--port` | Port to listen on | `ANNAL_PORT` | `9092` | 0 to 65535; 0 lets the system choose |
| `--advertised-host` | Host that clients are told to connect to | `ANNAL_ADVERTISED_HOST` | the value of `--host` | 1 to 255 bytes |
| `--advertised-port` | Port that clients are told | `ANNAL_ADVERTISED_PORT` | the port actually bound | 1 to 65535 |
| `--data-dir` | Where logs and offsets live; created if missing | `ANNAL_DATA_DIR` | `annal-data` | a path |
| `--partitions` | Partitions of an [auto-created](#metadata-key-3-version-4) topic | `ANNAL_PARTITIONS` | `1` | 1 to 1000 |
| `--auto-create` | Let Metadata create topics | `ANNAL_AUTO_CREATE` | `true` | `true`, `false` |
| `--max-topics` | Topics that may exist | `ANNAL_MAX_TOPICS` | `1000` | 1 to 100000 |
| `--segment-bytes` | Size at which a [segment](#storage) is full | `ANNAL_SEGMENT_BYTES` | `1073741824` | 128 to 2147483647 |
| `--retention-bytes` | Size a partition is trimmed to; 0 keeps everything | `ANNAL_RETENTION_BYTES` | `0` | 0 or more |
| `--flush` | When appended data is forced to disk | `ANNAL_FLUSH` | `never` | `never`, `always` |
| `--max-record-bytes` | Largest record batch | `ANNAL_MAX_RECORD_BYTES` | `1048576` | 61 to 104857600 |
| `--max-request-bytes` | Largest request [size field](#framing) | `ANNAL_MAX_REQUEST_BYTES` | `10485760` | 1024 to 104857600 |
| `--max-connections` | Connections served at once | `ANNAL_MAX_CONNECTIONS` | `1024` | 1 to 4096 |
| `--max-groups` | Consumer groups that may have state | `ANNAL_MAX_GROUPS` | `1000` | 1 to 100000 |
| `--max-group-size` | Members in one group | `ANNAL_MAX_GROUP_SIZE` | `100` | 1 to 10000 |
| `--rebalance-delay-ms` | Wait after the first member joins an empty group | `ANNAL_REBALANCE_DELAY_MS` | `3000` | 0 to 60000 |
| `--min-session-timeout-ms` | Shortest session timeout accepted | `ANNAL_MIN_SESSION_TIMEOUT_MS` | `6000` | 1 to 3600000 |
| `--max-session-timeout-ms` | Longest session timeout accepted | `ANNAL_MAX_SESSION_TIMEOUT_MS` | `1800000` | 1 to 3600000 |
| `--timeout` | Seconds for a started request to arrive in full, and for each write | `ANNAL_TIMEOUT` | `10` | 1 to 3600 |
| `--idle-timeout` | Seconds a connection may be silent between requests | `ANNAL_IDLE_TIMEOUT` | `600` | 1 to 86400 |
| `--config` | A TOML file | `ANNAL_CONFIG` | none | a path |

`serve` writes nothing to standard output. It logs to standard error; `RUST_LOG` controls the level, `info` by default.

### Client commands

All take `--server` (environment `ANNAL_SERVER`, default `127.0.0.1:9092`) and `--timeout` (seconds for connecting, each read and each write, default `10`; a Fetch may take its `max_wait_ms` longer). The client sends `client_id` `"annal"`. It talks only to `--server`, which is right for a one-broker system.

**`topic create`** sends CreateTopics with `--partitions` (default 1) and replication factor 1. On success it prints `created NAME`. An error code goes to standard error as `NAME: ERROR_NAME (number)`, exit status 1.

**`topic list`** asks Metadata for all topics without allowing creation and prints `NAME PARTITIONS` per line, in the order received.

**`produce`** reads standard input to its end. Each line (without its `LF` or `CRLF`) is one record, sent in its own batch with `acks=-1`; for each the client prints `PARTITION OFFSET`. It first asks Metadata for the topic, without allowing creation; a missing topic is an error that names it.

- `--key-separator S`: the text before the first `S` is the key and the rest the value. A line without `S` has a null key.
- The partition is `--partition` if given (one the topic does not have is an error that names it); otherwise, for a record with a key, `crc32c(key) % partitions` *(our choice: Kafka's Java client uses a different hash, murmur2)*; otherwise the lines take partitions in turn, the first line 0.
- `--timestamp MS` stamps every record with that time in milliseconds since 1970, instead of now.

**`consume`** reads one partition (`--partition`, default 0) with Fetch and prints each value followed by `LF`.

- `--offset` is where to start: `earliest` (default), `latest` or a number. `earliest` and `latest` are asked with ListOffsets.
- `--print-meta` prefixes each line with the partition, the offset and the key (empty if null), each followed by a tab.
- Without `--follow` it stops when the next offset reaches the high watermark, the end of the log. With `--follow` it keeps fetching until Ctrl-C, then exits 0.
- `--count N` stops after N records.
- `--group G`: if G has a committed offset for the partition, start there and ignore `--offset`. After printing what each Fetch returned (no more than `--count` allows), commit the offset after the last record printed, with `generation_id` -1 and an empty `member_id`. It does not join the group.
- Records before the requested offset, which a Fetch may return, are skipped.
- A compressed batch is an error.

### `dump`

Reads a [segment file](#storage) without a broker. For each record it prints `OFFSET <tab> TIMESTAMP <tab> KEY <tab> VALUE`; null is printed as empty; keys and values are written as the raw bytes. A compressed batch is one line, `BASE_OFFSET <tab> compressed(count=N)`. At the first invalid batch (too short, wrong magic, wrong CRC, malformed record) it stops, reports the file position of that batch in bytes on standard error and exits 1. Records of earlier batches are already printed.

## Configuration

`serve` reads a TOML file only if `--config` or `ANNAL_CONFIG` names one. A named file that cannot be read is an error.

```toml
# annal.toml
[server]
host = "127.0.0.1"
port = 9092
advertised_host = "127.0.0.1"
advertised_port = 9092
max_connections = 1024
max_request_bytes = 10485760
timeout = 10
idle_timeout = 600

[storage]
data_dir = "annal-data"
segment_bytes = 1073741824
retention_bytes = 0
flush = "never"

[topics]
default_partitions = 1
auto_create = true
max_topics = 1000
max_record_bytes = 1048576

[groups]
rebalance_delay_ms = 3000
min_session_timeout_ms = 6000
max_session_timeout_ms = 1800000
max_groups = 1000
max_group_size = 100
```

The key `default_partitions` is the file's name for `--partitions`. All tables and keys are optional. Precedence: **flags > environment variables > file > defaults**. An unreadable file, an unknown table or key, a wrong type or a value out of range is exit status 2 with a message that names the file.

## Protocol

### Overview

The **broker** listens on TCP, by default port 9092 (the registered Kafka port; no privilege needed). The **client** connects and speaks first. It sends **requests**; the broker sends one **response** for each, **in the order the requests arrived** on that connection. The only exception is a Produce with `acks=0`, which has none. A client may send further requests before earlier ones are answered (pipelining). There is no greeting and no goodbye: either side closes the TCP connection.

A typical consumer session:

```text
ApiVersions            which APIs and versions do you speak?
Metadata               which partitions has this topic, and where are they led?
FindCoordinator        who looks after my group?
JoinGroup, SyncGroup   join, and learn my partitions
OffsetFetch            where did the group get to?
Fetch ... Fetch        read; meanwhile Heartbeat on another connection
OffsetCommit           remember my position
LeaveGroup             goodbye
```

### Framing

Every request and every response is a 4-byte **size**, then that many bytes. All integers are big-endian, and signed unless said otherwise.

- A request whose size is below **10**, or above `--max-request-bytes` (so also any negative size), closes the connection with no reply. Check the size **before** allocating.
- A request body that is shorter than its layout needs, or has bytes left over, or holds a negative or impossible length, closes the connection with no reply. (ApiVersions above version 0 is the exception, [below](#apiversions-key-18-version-0).)
- Messages may arrive split at any point, and one read may hold several.

### Data types

| Type | Layout |
|---|---|
| `int8`, `int16`, `int32`, `int64` | that many bits, two's complement |
| `bool` | `int8`, 0 false, anything else true |
| `string` | `int16` length, then that many bytes of UTF-8 |
| `nullable string` | the same, length -1 means null |
| `bytes` | `int32` length, then that many bytes |
| `nullable bytes` | the same, -1 means null |
| `array of X` | `int32` count, then count × X |
| `nullable array` | the same, -1 means null |

A string that is not valid UTF-8 is a malformed request.

### Headers

Every request starts with this header:

| Field | Type | |
|---|---|---|
| `api_key` | `int16` | which API |
| `api_version` | `int16` | which layout of it |
| `correlation_id` | `int32` | copied into the response |
| `client_id` | `nullable string` | the client's name for itself |

Every response starts with just `correlation_id`.

An API key that `annal` does not implement, or a version of one that it does not offer, closes the connection with no reply, except ApiVersions.

In the byte dumps below, `size` counts everything after itself. The requests come from a client that calls itself `"t"`, and the broker's advertised port is 9092.

### ApiVersions (key 18, version 0)

The client asks what the broker speaks. The request has no body.

Response: `error_code int16`, `api_keys array of { api_key int16, min_version int16, max_version int16 }`. `annal` lists exactly the table in [Scope](#scope), in ascending key order, with `min_version` = `max_version`.

Real clients first send a **higher** version of ApiVersions, whose header and body use a layout you do not implement. For any `api_version` other than 0 you need only the first eight bytes (`api_key`, `api_version`, `correlation_id`): ignore the rest and answer, in the **version 0 layout**, with `error_code` 35 (`UNSUPPORTED_VERSION`) and the same list. The client then asks again with version 0. The connection stays open.

Request:

```text
00 00 00 0b                          size = 11
00 12                                api_key = 18 (ApiVersions)
00 00                                api_version = 0
00 00 00 01                          correlation_id = 1
00 01 74                             client_id = "t"
```

Response:

```text
00 00 00 58                          size = 88
00 00 00 01                          correlation_id = 1
00 00                                error_code = 0
00 00 00 0d                          api_keys: 13 elements
00 00 00 03 00 03                    api_key 0, versions 3 to 3
00 01 00 04 00 04                    api_key 1, versions 4 to 4
00 02 00 01 00 01                    api_key 2, versions 1 to 1
00 03 00 04 00 04                    api_key 3, versions 4 to 4
00 08 00 02 00 02                    api_key 8, versions 2 to 2
00 09 00 01 00 01                    api_key 9, versions 1 to 1
00 0a 00 00 00 00                    api_key 10, versions 0 to 0
00 0b 00 00 00 00                    api_key 11, versions 0 to 0
00 0c 00 00 00 00                    api_key 12, versions 0 to 0
00 0d 00 00 00 00                    api_key 13, versions 0 to 0
00 0e 00 00 00 00                    api_key 14, versions 0 to 0
00 12 00 00 00 00                    api_key 18, versions 0 to 0
00 13 00 02 00 02                    api_key 19, versions 2 to 2
```

A version 3 request (what a modern client sends first) is answered by the same bytes with `error_code` `00 23` (35):

```text
C: size=21  00 12 00 03  00 00 00 09  00 01 74 | 00 04 61 70 70 04 31 2e 30 00
S: size=88  00 00 00 09  00 23  00 00 00 0d  ...the 13 entries...
```

### Metadata (key 3, version 4)

Asks which brokers exist and how topics are partitioned.

Request: `topics nullable array of string`, `allow_auto_topic_creation bool`. A null array asks for **all** topics; an empty array asks for none.

Response:

```text
throttle_time_ms int32                 always 0
brokers array of                       always one
    node_id int32                      0
    host string                        --advertised-host
    port int32                         --advertised-port
    rack nullable string               null
cluster_id nullable string             "annal"
controller_id int32                    0
topics array of
    error_code int16
    name string
    is_internal bool                   false
    partitions array of                ascending; empty if error_code is not 0
        error_code int16               0
        partition_index int32
        leader_id int32                0
        replica_nodes array of int32   [0]
        isr_nodes array of int32       [0]
```

Named topics are answered in request order. All topics are answered sorted by name (byte order).

For a named topic that does not exist:

- an [invalid name](#topic-names) is error 17;
- else if `allow_auto_topic_creation` is true, `--auto-create` is true and there is room under `--max-topics`, the broker creates it with `--partitions` partitions and describes it *(our choice: Kafka first answers `LEADER_NOT_AVAILABLE`)*;
- else error 3.

Request:

```text
00 00 00 13                          size = 19
00 03                                api_key = 3 (Metadata)
00 04                                api_version = 4
00 00 00 02                          correlation_id = 2
00 01 74                             client_id = "t"
00 00 00 01                          topics: 1 element
00 01 74                             name = "t"
00                                   allow_auto_topic_creation = 0
```

Response, for a topic `t` with one partition:

```text
00 00 00 54                          size = 84
00 00 00 02                          correlation_id = 2
00 00 00 00                          throttle_time_ms = 0
00 00 00 01                          brokers: 1 element
00 00 00 00                          node_id = 0
00 09 31 32 37 2e 30 2e 30 2e 31     host = "127.0.0.1"
00 00 23 84                          port = 9092
ff ff                                rack = null
00 05 61 6e 6e 61 6c                 cluster_id = "annal"
00 00 00 00                          controller_id = 0
00 00 00 01                          topics: 1 element
00 00                                error_code = 0
00 01 74                             name = "t"
00                                   is_internal = 0
00 00 00 01                          partitions: 1 element
00 00                                error_code = 0
00 00 00 00                          partition_index = 0
00 00 00 00                          leader_id = 0
00 00 00 01                          replica_nodes: 1 element
00 00 00 00                          replica = 0
00 00 00 01                          isr_nodes: 1 element
00 00 00 00                          in-sync replica = 0
```

### CreateTopics (key 19, version 2)

Request:

```text
topics array of
    name string
    num_partitions int32
    replication_factor int16
    assignments array of { partition_index int32, broker_ids array of int32 }
    configs array of { name string, value nullable string }
timeout_ms int32               ignored: creation is immediate
validate_only bool
```

Response: `throttle_time_ms int32` (0), `topics array of { name string, error_code int16, error_message nullable string }`. Results are in request order. `error_message` is always null *(our choice)*.

For each topic, the first of these that applies:

| Condition | Error |
|---|---|
| The name appears more than once in the request (every entry with it) | 42 |
| Invalid name | 17 |
| The topic exists | 36 |
| `num_partitions` below 1 or above 1000 | 37 |
| `replication_factor` not 1 or -1 | 38 |
| `assignments` not empty | 42 |
| `--max-topics` topics exist | 44 |

`configs` are accepted and ignored. With `validate_only` the results are the same but nothing is created.

#### Topic names

1 to 249 bytes from `a-z A-Z 0-9 . _ -`, and not `.` or `..`. Names become directory names: this rule keeps them inside the data directory.

Request (`t`, 2 partitions):

```text
00 00 00 25                          size = 37
00 13                                api_key = 19 (CreateTopics)
00 02                                api_version = 2
00 00 00 03                          correlation_id = 3
00 01 74                             client_id = "t"
00 00 00 01                          topics: 1 element
00 01 74                             name = "t"
00 00 00 02                          num_partitions = 2
00 01                                replication_factor = 1
00 00 00 00                          assignments: 0 elements
00 00 00 00                          configs: 0 elements
00 00 13 88                          timeout_ms = 5000
00                                   validate_only = 0
```

Response:

```text
00 00 00 13                          size = 19
00 00 00 03                          correlation_id = 3
00 00 00 00                          throttle_time_ms = 0
00 00 00 01                          topics: 1 element
00 01 74                             name = "t"
00 00                                error_code = 0
ff ff                                error_message = null
```

### Record batches

Records travel and are stored in **batches**. A batch is what Produce sends, what the log file holds and what Fetch returns, byte for byte, apart from two header fields.

| Offset | Size | Field | Notes |
|---|---|---|---|
| 0 | 8 | `base_offset` | offset of the first record. The broker overwrites it |
| 8 | 4 | `batch_length` | bytes **after** this field |
| 12 | 4 | `partition_leader_epoch` | the broker overwrites it with 0 |
| 16 | 1 | `magic` | 2 |
| 17 | 4 | `crc` | **CRC-32C** (Castagnoli, not the CRC-32 of zip) of everything from byte 21 to the end, unsigned |
| 21 | 2 | `attributes` | bits 0-2 compression (0 none), bit 3 timestamp type, bit 4 transactional, bit 5 control |
| 23 | 4 | `last_offset_delta` | `records_count` - 1 |
| 27 | 8 | `base_timestamp` | milliseconds since 1970 |
| 35 | 8 | `max_timestamp` | the largest timestamp in the batch |
| 43 | 8 | `producer_id` | -1 (no idempotence) |
| 51 | 2 | `producer_epoch` | -1 |
| 53 | 4 | `base_sequence` | -1 |
| 57 | 4 | `records_count` | |
| 61 | | the records | compressed as a whole if compression is set |

The header is 61 bytes, so the whole batch is `batch_length + 12`. The CRC does not cover `base_offset` or `partition_leader_epoch`, which is why the broker can change them without recomputing it. The record at position *i* has offset `base_offset + offset_delta`, and the next batch starts at `base_offset + last_offset_delta + 1`.

Each record uses **varints**: an integer is first *zig-zag* encoded (0, -1, 1, -2, 2 become 0, 1, 2, 3, 4), then written 7 bits at a time, least significant first, with the top bit of every byte but the last set. A 32-bit varint is at most 5 bytes, a 64-bit one at most 10.

```text
length varint              bytes after this field
attributes int8            0
timestamp_delta varlong    added to base_timestamp
offset_delta varint        added to base_offset
key_length varint          -1 for null
key
value_length varint        -1 for null
value
headers_count varint
    header_key_length varint, header_key, header_value_length varint, header_value
```

A record with null key and value `hello`, in a batch of its own with timestamp 1700000000000, as a client sends it (73 bytes):

```text
00 00 00 00 00 00 00 00              base_offset = 0
00 00 00 3d                          batch_length = 61
ff ff ff ff                          partition_leader_epoch = -1
02                                   magic = 2
e6 41 a4 4b                          crc = 0xe641a44b
00 00                                attributes = 0
00 00 00 00                          last_offset_delta = 0
00 00 01 8b cf e5 68 00              base_timestamp = 1700000000000
00 00 01 8b cf e5 68 00              max_timestamp = 1700000000000
ff ff ff ff ff ff ff ff              producer_id = -1
ff ff                                producer_epoch = -1
ff ff ff ff                          base_sequence = -1
00 00 00 01                          records_count = 1
16                                   record length = 11 (varint)
00                                   record attributes = 0
00                                   timestamp_delta = 0
00                                   offset_delta = 0
01                                   key_length = -1 (null)
0a                                   value_length = 5
68 65 6c 6c 6f                       value = "hello"
00                                   headers_count = 0
```

### Produce (key 0, version 3)

Request:

```text
transactional_id nullable string     must be null
acks int16                           -1, 0 or 1
timeout_ms int32                     ignored
topic_data array of
    name string
    partition_data array of
        index int32
        records nullable bytes       exactly one record batch
```

Response:

```text
responses array of
    name string
    partition_responses array of
        index int32
        error_code int16
        base_offset int64            offset given to the first record; -1 on error
        log_append_time_ms int64     always -1
throttle_time_ms int32               always 0
```

Topics and partitions are answered in request order. Each partition stands alone: one that fails does not stop the others. Produce never creates a topic.

**Appending** a valid batch: set `base_offset` to the partition's next offset and `partition_leader_epoch` to 0, and append the batch unchanged otherwise. It must be written (and, with `--flush always`, synced to disk) before the response is sent.

**Checks** for each partition, the first failing one decides:

| # | Condition | Error |
|---|---|---|
| 1 | `transactional_id` is not null | 42 |
| 2 | `acks` is not -1, 0 or 1 | 21 |
| 3 | unknown topic or partition | 3 |
| 4 | `records` is null or empty | 87 |
| 5 | longer than `--max-record-bytes` | 10 |
| 6 | fewer than 17 bytes | 2 |
| 7 | `magic` is not 2 | 43 |
| 8 | `batch_length + 12` is larger than what was sent, or the batch is under 61 bytes | 2 |
| 9 | bytes follow the batch | 87 |
| 10 | wrong CRC | 2 |
| 11 | `attributes` bit 4 or 5 set, or `producer_id` not -1 | 87 |
| 12 | `records_count` below 1, or `last_offset_delta` is not `records_count - 1` | 87 |

`annal` does not look inside the records *(our choice: Kafka does, when they are not compressed)*.

With `acks=0` **nothing is sent back**. If such a request has any error, the broker closes the connection, the only way left to tell the client.

Request, carrying the batch above:

```text
00 00 00 6f                          size = 111
00 00                                api_key = 0 (Produce)
00 03                                api_version = 3
00 00 00 04                          correlation_id = 4
00 01 74                             client_id = "t"
ff ff                                transactional_id = null
ff ff                                acks = -1
00 00 13 88                          timeout_ms = 5000
00 00 00 01                          topic_data: 1 element
00 01 74                             name = "t"
00 00 00 01                          partition_data: 1 element
00 00 00 00                          index = 0
00 00 00 49                          records: length = 73
00 00 00 00 00 00 00 00 00 00 00 3d  one record batch (decoded above)
ff ff ff ff 02 e6 41 a4 4b 00 00 00
00 00 00 00 00 01 8b cf e5 68 00 00
00 01 8b cf e5 68 00 ff ff ff ff ff
ff ff ff ff ff ff ff ff ff 00 00 00
01 16 00 00 00 01 0a 68 65 6c 6c 6f
00
```

Response:

```text
00 00 00 29                          size = 41
00 00 00 04                          correlation_id = 4
00 00 00 01                          responses: 1 element
00 01 74                             name = "t"
00 00 00 01                          partition_responses: 1 element
00 00 00 00                          index = 0
00 00                                error_code = 0
00 00 00 00 00 00 00 00              base_offset = 0
ff ff ff ff ff ff ff ff              log_append_time_ms = -1
00 00 00 00                          throttle_time_ms = 0
```

### Fetch (key 1, version 4)

Request:

```text
replica_id int32               -1 from a consumer; ignored
max_wait_ms int32              how long the broker may wait for min_bytes
min_bytes int32
max_bytes int32                for the whole response
isolation_level int8           0 or 1; no difference here
topics array of
    topic string
    partitions array of
        partition int32
        fetch_offset int64
        partition_max_bytes int32
```

Response:

```text
throttle_time_ms int32                      0
responses array of
    topic string
    partitions array of
        partition_index int32
        error_code int16
        high_watermark int64                offset the next record will get; -1 on error
        last_stable_offset int64            same as high_watermark
        aborted_transactions nullable array null (count -1)
        records nullable bytes              whole batches; length 0 if none, never null
```

**Which batches.** Starting with the batch that *contains* `fetch_offset` (so the client may see earlier records and must skip them), add whole batches in order while they fit both the partition's `partition_max_bytes` and what is left of `max_bytes`. Take partitions in request order. The first non-empty batch of the whole response is included however large it is, so a consumer can always make progress; after it, a batch that does not fit is left out, along with those behind it in that partition. `max_bytes` above `--max-request-bytes` counts as `--max-request-bytes`.

**Errors.** `fetch_offset` below the [earliest](#storage) offset or above the high watermark is 1. An unknown topic or partition is 3. `fetch_offset` equal to the high watermark is not an error: there is nothing there yet.

**Waiting.** If the batches found total less than `min_bytes`, the broker waits and looks again when data is appended. It answers when there are `min_bytes`, or when `max_wait_ms` has passed (with whatever there is), or at once if any partition has an error. `max_wait_ms` is limited to 30000. Requests behind a waiting Fetch on the same connection wait too; other connections are not affected.

Request (`max_wait_ms` 500):

```text
00 00 00 37                          size = 55
00 01                                api_key = 1 (Fetch)
00 04                                api_version = 4
00 00 00 05                          correlation_id = 5
00 01 74                             client_id = "t"
ff ff ff ff                          replica_id = -1
00 00 01 f4                          max_wait_ms = 500
00 00 00 01                          min_bytes = 1
00 10 00 00                          max_bytes = 1048576
00                                   isolation_level = 0
00 00 00 01                          topics: 1 element
00 01 74                             topic = "t"
00 00 00 01                          partitions: 1 element
00 00 00 00                          partition = 0
00 00 00 00 00 00 00 00              fetch_offset = 0
00 10 00 00                          partition_max_bytes = 1048576
```

Response, after the Produce above:

```text
00 00 00 7a                          size = 122
00 00 00 05                          correlation_id = 5
00 00 00 00                          throttle_time_ms = 0
00 00 00 01                          responses: 1 element
00 01 74                             topic = "t"
00 00 00 01                          partitions: 1 element
00 00 00 00                          partition_index = 0
00 00                                error_code = 0
00 00 00 00 00 00 00 01              high_watermark = 1
00 00 00 00 00 00 00 01              last_stable_offset = 1
ff ff ff ff                          aborted_transactions: null array = -1
00 00 00 49                          records: length = 73
00 00 00 00 00 00 00 00 00 00 00 3d  the stored batch
00 00 00 00 02 e6 41 a4 4b 00 00 00
00 00 00 00 00 01 8b cf e5 68 00 00
00 01 8b cf e5 68 00 ff ff ff ff ff
ff ff ff ff ff ff ff ff ff 00 00 00
01 16 00 00 00 01 0a 68 65 6c 6c 6f
00
```

### ListOffsets (key 2, version 1)

Asks where a partition begins or ends, or where a time is.

Request: `replica_id int32`, `topics array of { name string, partitions array of { partition_index int32, timestamp int64 } }`.

Response: `topics array of { name string, partitions array of { partition_index int32, error_code int16, timestamp int64, offset int64 } }`.

| `timestamp` asked | `timestamp` returned | `offset` returned |
|---|---|---|
| -1 (latest) | -1 | the high watermark |
| -2 (earliest) | -1 | the earliest offset |
| 0 or more | `base_timestamp` of the first batch whose `max_timestamp` is at least that | its `base_offset` |
| 0 or more, after every batch | -1 | -1 |
| other negative | -1 | -1, error 42 |

An unknown topic or partition is error 3 with -1 and -1. *(Our choice: Kafka finds the exact record, not the batch.)*

```text
00 00 00 26                          size = 38
00 02                                api_key = 2 (ListOffsets)
00 01                                api_version = 1
00 00 00 06                          correlation_id = 6
00 01 74                             client_id = "t"
ff ff ff ff                          replica_id = -1
00 00 00 01                          topics: 1 element
00 01 74                             name = "t"
00 00 00 01                          partitions: 1 element
00 00 00 00                          partition_index = 0
ff ff ff ff ff ff ff ff              timestamp (latest) = -1
```

```text
00 00 00 25                          size = 37
00 00 00 06                          correlation_id = 6
00 00 00 01                          topics: 1 element
00 01 74                             name = "t"
00 00 00 01                          partitions: 1 element
00 00 00 00                          partition_index = 0
00 00                                error_code = 0
ff ff ff ff ff ff ff ff              timestamp = -1
00 00 00 00 00 00 00 01              offset = 1
```

### FindCoordinator (key 10, version 0)

Request: `key string`, the group id. Response: `error_code int16`, `node_id int32`, `host string`, `port int32`. The answer is always error 0 and this broker's advertised address.

```text
00 00 00 0e                          size = 14
00 0a                                api_key = 10 (FindCoordinator)
00 00                                api_version = 0
00 00 00 07                          correlation_id = 7
00 01 74                             client_id = "t"
00 01 67                             key (group id) = "g"
```

```text
00 00 00 19                          size = 25
00 00 00 07                          correlation_id = 7
00 00                                error_code = 0
00 00 00 00                          node_id = 0
00 09 31 32 37 2e 30 2e 30 2e 31     host = "127.0.0.1"
00 00 23 84                          port = 9092
```

### Consumer groups

A group divides partitions among its members so that each partition is read by one of them. **The broker never decides who gets what.** It gathers the members, picks one as **leader**, hands the leader everyone's subscription, and passes the leader's answer back. The subscription and assignment bytes are opaque to `annal`.

One round is a **generation**, numbered from 1:

1. Every member sends **JoinGroup**. The broker holds the responses until all have joined, then answers them all together.
2. Every member sends **SyncGroup**; the leader's carries the assignments. The broker holds the followers' responses until the leader's arrives.
3. Members send **Heartbeat** regularly. An answer of `REBALANCE_IN_PROGRESS` means: join again.

#### Group states

| State | Meaning | Becomes |
|---|---|---|
| Empty | no members | PreparingRebalance when someone joins |
| PreparingRebalance | collecting JoinGroups | CompletingRebalance when the round completes; Empty if no members remain |
| CompletingRebalance | waiting for the leader's SyncGroup | Stable when it arrives; PreparingRebalance if membership changes |
| Stable | everyone has an assignment | PreparingRebalance if membership or a subscription changes |

A rebalance (entering PreparingRebalance) starts when: a new member joins; a member rejoins with a different `protocols` list; the **leader** rejoins while the group is Stable; or a member leaves or expires. A follower that rejoins with an unchanged list while Stable or CompletingRebalance is answered at once with the current generation.

**The round completes**:

- from **Empty** (including a group that became empty): `--rebalance-delay-ms` after the first JoinGroup, so that members starting together land in one generation;
- otherwise: as soon as every current member has sent JoinGroup again. A member that has not done so within the **longest session timeout** of the group's members is removed, and the round completes without it.

On completion the generation goes up by one. The **leader** is the member that was leader, if it is still there, else the one that has been a member longest. The **protocol** is the first name in the leader's list that every member also listed.

#### Sessions

Each member has the `session_timeout_ms` it joined with. It **expires**, and is removed, if the broker hears no JoinGroup, SyncGroup or Heartbeat from it for that long. A member whose JoinGroup or SyncGroup the broker is holding cannot expire; its time starts again when it is answered. Removal starts a rebalance, or makes the group Empty. SyncGroups being held when a rebalance starts are answered with error 27.

A connection that closes does not by itself remove a member.

#### Member ids

A new member sends an empty `member_id` and gets `CLIENT_ID-N`, where N counts the members this broker has created since it started, from 1 *(our choice: Kafka appends a random UUID)*. A null `client_id` counts as `member`.

Group state is kept in memory only. After a restart every member gets `UNKNOWN_MEMBER_ID` and joins afresh. Committed offsets survive.

### JoinGroup (key 11, version 0)

Request:

```text
group_id string
session_timeout_ms int32
member_id string               empty for a new member
protocol_type string           "consumer" from consumers
protocols array of             assignment strategies, most preferred first
    name string
    metadata bytes             the subscription, opaque
```

Response:

```text
error_code int16
generation_id int32            -1 on error
protocol_name string           empty on error
leader string                  empty on error
member_id string               your id; on error, the one you sent
members array of               every member, for the leader only; else empty
    member_id string
    metadata bytes             of the chosen protocol
```

The leader sees members in the order they first joined.

| Condition, in this order | Error |
|---|---|
| empty `group_id`, or longer than 255 bytes | 24 |
| session timeout outside the configured range | 26 |
| empty `protocol_type` or no protocols | 23 |
| a `member_id` the group does not know | 25 |
| `protocol_type` differs from the group's, or no protocol name is shared with all members | 23 |
| a new member and the group has `--max-group-size` | 81 |
| a new group and `--max-groups` have state | 81 |

```text
00 00 00 2f                          size = 47
00 0b                                api_key = 11 (JoinGroup)
00 00                                api_version = 0
00 00 00 08                          correlation_id = 8
00 01 74                             client_id = "t"
00 01 67                             group_id = "g"
00 00 17 70                          session_timeout_ms = 6000
00 00                                member_id = ""
00 08 63 6f 6e 73 75 6d 65 72        protocol_type = "consumer"
00 00 00 01                          protocols: 1 element
00 05 72 61 6e 67 65                 name = "range"
00 00 00 02 6d 61                    metadata: length 2, "ma"
```

Response to the only member, which is therefore the leader:

```text
00 00 00 2a                          size = 42
00 00 00 08                          correlation_id = 8
00 00                                error_code = 0
00 00 00 01                          generation_id = 1
00 05 72 61 6e 67 65                 protocol_name = "range"
00 03 74 2d 31                       leader = "t-1"
00 03 74 2d 31                       member_id = "t-1"
00 00 00 01                          members: 1 element
00 03 74 2d 31                       member_id = "t-1"
00 00 00 02 6d 61                    metadata: length 2, "ma"
```

### SyncGroup (key 14, version 0)

Request: `group_id string`, `generation_id int32`, `member_id string`, `assignments array of { member_id string, assignment bytes }` (empty from followers).

Response: `error_code int16`, `assignment bytes` (empty on error).

| Condition | Error |
|---|---|
| unknown group or member | 25 |
| `generation_id` is not the current one | 22 |
| the group is PreparingRebalance | 27 |

In CompletingRebalance the leader's request supplies the assignments: the group becomes Stable and every held SyncGroup is answered. A member the leader did not mention gets empty bytes; names that are not members are ignored. In Stable, any member gets its stored assignment again.

```text
00 00 00 27                          size = 39
00 0e                                api_key = 14 (SyncGroup)
00 00                                api_version = 0
00 00 00 09                          correlation_id = 9
00 01 74                             client_id = "t"
00 01 67                             group_id = "g"
00 00 00 01                          generation_id = 1
00 03 74 2d 31                       member_id = "t-1"
00 00 00 01                          assignments: 1 element
00 03 74 2d 31                       member_id = "t-1"
00 00 00 03 61 6c 6c                 assignment: length 3, "all"
```

```text
00 00 00 0d                          size = 13
00 00 00 09                          correlation_id = 9
00 00                                error_code = 0
00 00 00 03 61 6c 6c                 assignment: length 3, "all"
```

### Heartbeat (key 12, version 0)

Request: `group_id string`, `generation_id int32`, `member_id string`. Response: `error_code int16`: 25 for an unknown group or member, else 22 for a wrong generation, else 27 while PreparingRebalance, else 0.

```text
00 00 00 17                          size = 23
00 0c                                api_key = 12 (Heartbeat)
00 00                                api_version = 0
00 00 00 0a                          correlation_id = 10
00 01 74                             client_id = "t"
00 01 67                             group_id = "g"
00 00 00 01                          generation_id = 1
00 03 74 2d 31                       member_id = "t-1"
```

```text
00 00 00 06                          size = 6
00 00 00 0a                          correlation_id = 10
00 00                                error_code = 0
```

### LeaveGroup (key 13, version 0)

Request: `group_id string`, `member_id string`. Response: `error_code int16`: 25 for an unknown group or member, else 0. The member is removed at once.

```text
00 00 00 13                          size = 19
00 0d                                api_key = 13 (LeaveGroup)
00 00                                api_version = 0
00 00 00 0d                          correlation_id = 13
00 01 74                             client_id = "t"
00 01 67                             group_id = "g"
00 03 74 2d 31                       member_id = "t-1"
```

```text
00 00 00 06                          size = 6
00 00 00 0d                          correlation_id = 13
00 00                                error_code = 0
```

### OffsetCommit (key 8, version 2)

Stores how far a group has read. By convention the committed offset is that of the **next** record to read.

Request:

```text
group_id string
generation_id int32          -1 from a client that is not a member
member_id string             empty from a client that is not a member
retention_time_ms int64      ignored
topics array of
    name string
    partitions array of
        partition_index int32
        committed_offset int64
        committed_metadata nullable string
```

Response: `topics array of { name string, partitions array of { partition_index int32, error_code int16 } }`. There is no throttle time in this version.

Errors for the whole request, given to every partition:

| Condition | Error |
|---|---|
| empty or over-long `group_id` | 24 |
| the group has no members, but `generation_id` is not -1 or `member_id` not empty | 25 |
| the group has members and `member_id` is not one of them | 25 |
| wrong `generation_id` | 22 |
| the group is CompletingRebalance | 27 |

Otherwise each partition stands alone: unknown topic or partition is 3. A commit during PreparingRebalance, with the generation that is ending, is accepted: it is a member's last chance to record its work. Commits are on disk before the response is sent (synced with `--flush always`).

The example is a client that is not a member (generation -1), committing to a group that has no members: after the LeaveGroup above, say.

```text
00 00 00 35                          size = 53
00 08                                api_key = 8 (OffsetCommit)
00 02                                api_version = 2
00 00 00 0b                          correlation_id = 11
00 01 74                             client_id = "t"
00 01 67                             group_id = "g"
ff ff ff ff                          generation_id = -1
00 00                                member_id = ""
ff ff ff ff ff ff ff ff              retention_time_ms = -1
00 00 00 01                          topics: 1 element
00 01 74                             name = "t"
00 00 00 01                          partitions: 1 element
00 00 00 00                          partition_index = 0
00 00 00 00 00 00 00 01              committed_offset = 1
00 00                                committed_metadata = ""
```

```text
00 00 00 15                          size = 21
00 00 00 0b                          correlation_id = 11
00 00 00 01                          topics: 1 element
00 01 74                             name = "t"
00 00 00 01                          partitions: 1 element
00 00 00 00                          partition_index = 0
00 00                                error_code = 0
```

### OffsetFetch (key 9, version 1)

Request: `group_id string`, `topics array of { name string, partition_indexes array of int32 }`.

Response: `topics array of { name string, partitions array of { partition_index int32, committed_offset int64, metadata nullable string, error_code int16 } }`.

A partition with nothing committed, existing or not, is offset -1, empty metadata, error 0. A null metadata that was committed comes back empty.

```text
00 00 00 1d                          size = 29
00 09                                api_key = 9 (OffsetFetch)
00 01                                api_version = 1
00 00 00 0c                          correlation_id = 12
00 01 74                             client_id = "t"
00 01 67                             group_id = "g"
00 00 00 01                          topics: 1 element
00 01 74                             name = "t"
00 00 00 01                          partition_indexes: 1 element
00 00 00 00                          partition = 0
```

```text
00 00 00 1f                          size = 31
00 00 00 0c                          correlation_id = 12
00 00 00 01                          topics: 1 element
00 01 74                             name = "t"
00 00 00 01                          partitions: 1 element
00 00 00 00                          partition_index = 0
00 00 00 00 00 00 00 01              committed_offset = 1
00 00                                metadata = ""
00 00                                error_code = 0
```

### Error codes

| Code | Name | Code | Name |
|---|---|---|---|
| 0 | `NONE` | 26 | `INVALID_SESSION_TIMEOUT` |
| 1 | `OFFSET_OUT_OF_RANGE` | 27 | `REBALANCE_IN_PROGRESS` |
| 2 | `CORRUPT_MESSAGE` | 35 | `UNSUPPORTED_VERSION` |
| 3 | `UNKNOWN_TOPIC_OR_PARTITION` | 36 | `TOPIC_ALREADY_EXISTS` |
| 10 | `MESSAGE_TOO_LARGE` | 37 | `INVALID_PARTITIONS` |
| 17 | `INVALID_TOPIC_EXCEPTION` | 38 | `INVALID_REPLICATION_FACTOR` |
| 21 | `INVALID_REQUIRED_ACKS` | 42 | `INVALID_REQUEST` |
| 22 | `ILLEGAL_GENERATION` | 43 | `UNSUPPORTED_FOR_MESSAGE_FORMAT` |
| 23 | `INCONSISTENT_GROUP_PROTOCOL` | 44 | `POLICY_VIOLATION` |
| 24 | `INVALID_GROUP_ID` | 56 | `KAFKA_STORAGE_ERROR` |
| 25 | `UNKNOWN_MEMBER_ID` | 81 | `GROUP_MAX_SIZE_REACHED` |
| | | 87 | `INVALID_RECORD` |

A disk error while appending or reading is 56 for that partition, and is logged.

### A complete session

A producer and a consumer against a fresh broker, on one connection. `C:` is the client; each line is one whole message without its size field, shown as its fields.

```text
C: ApiVersions v3 cid=0                 S: cid=0 error=35 [13 APIs]
C: ApiVersions v0 cid=1                 S: cid=1 error=0  [13 APIs]
C: Metadata cid=2 ["t"] create=true     S: cid=2 brokers=[0 127.0.0.1:9092] t: 1 partition
C: Produce cid=3 acks=-1 t/0 <batch>    S: cid=3 t/0 error=0 base_offset=0
C: FindCoordinator cid=4 "g"            S: cid=4 error=0 node 0 127.0.0.1:9092
C: JoinGroup cid=5 g "" [range]         (held for --rebalance-delay-ms)
                                        S: cid=5 gen=1 range leader=t-1 you=t-1 members=[t-1]
C: SyncGroup cid=6 g 1 t-1 [t-1: <a>]   S: cid=6 error=0 assignment=<a>
C: OffsetFetch cid=7 g t/0              S: cid=7 t/0 offset=-1
C: Fetch cid=8 t/0 offset=0             S: cid=8 t/0 hw=1 <batch, base_offset 0, epoch 0>
C: Heartbeat cid=9 g 1 t-1              S: cid=9 error=0
C: OffsetCommit cid=10 g 1 t-1 t/0=1    S: cid=10 t/0 error=0
C: LeaveGroup cid=11 g t-1              S: cid=11 error=0
C: (closes)
```

The dumps above show the bytes of each message.

### Delivery and error examples

A request split across three reads is one request:

```text
C: 00 00 00 0b 00        (pause)
C: 12 00 00 00 00        (pause)
C: 00 07 00 01 74
S: the ApiVersions response with correlation_id 7
```

Two requests in one write get two responses in order. `C:` sends the 15-byte ApiVersions request with `cid=2`, directly followed by the same with `cid=3`; `S:` answers 2, then 3.

| Input | Result |
|---|---|
| `7f ff ff ff` (size over the limit) | close, no reply |
| `ff ff ff ff` (negative size) | close, no reply |
| `00 00 00 04 00 12 00 00` (size under 10) | close, no reply |
| `api_key` 999 | close, no reply |
| Metadata `api_version` 99 | close, no reply |
| `client_id` length runs past the end | close, no reply |
| Metadata whose topic count is 1000000 in a 20-byte request | close, no reply, and no allocation for it |
| Connection closed halfway through a request | nothing happens |
| Produce with a damaged batch | error 2 for that partition, connection stays open |
| Heartbeat for a group that does not exist | error 25 |

## Storage

```text
<data-dir>/
    orders-0/00000000000000000000.log
    orders-0/00000000000000001532.log
    orders-1/00000000000000000000.log
    (committed offsets, in a file or files of your own design)
```

- A partition of a topic is the directory `TOPIC-N`. Topic names may contain `-`; the number is after the **last** one. A topic is created by making all its directories, each with an empty first segment.
- A **segment** is a file named after the offset of its first record, 20 digits, `.log`. It holds nothing but record batches, back to back, exactly as Fetch returns them.
- Before appending, if the newest segment is not empty and adding the batch would make it longer than `--segment-bytes`, start a new segment.
- **Retention**: after appending, while the partition's segments total more than `--retention-bytes` (if not 0), delete the oldest, but never the newest. The **earliest offset** of a partition is the base of its oldest segment.
- **Start-up**: the topics are the directories found. Read each partition's segments in order and check every batch: complete, magic 2, right CRC, and `base_offset` equal to the one expected (for the first batch of the first segment, the number in its name). At the first batch that fails, **truncate** that file there, delete all later segments of the partition, log a warning and carry on. A crash in the middle of a write then loses only the unfinished tail.
- Committed offsets are kept in a format of your choice that survives restart, including a crash in the middle of writing it.

Run one broker per data directory.

## Behavior

1. **R1** `--help` lists the subcommands and `serve --help` its flags; `--version` prints the name and version.
2. **R2** `serve` logs `listening on HOST:PORT` with the address actually bound. A busy port is exit status 1; a bad flag or value is 2.
3. **R3** Requests are framed by size, however the bytes are delivered; bad sizes close the connection.
4. **R4** ApiVersions lists the APIs; other versions of it get error 35.
5. **R5** Unknown keys, versions and malformed bodies close the connection.
6. **R6** Connections are served concurrently.
7. **R7** Metadata describes the broker and topics as above.
8. **R8** CreateTopics creates partitioned topics.
9. **R9** CreateTopics gives the errors above.
10. **R10** Metadata auto-creates topics when both sides allow it.
11. **R11** `dump` prints records.
12. **R12** `dump` reports damaged input without panicking.
13. **R13** Produce appends batches, assigning consecutive offsets per partition.
14. **R14** `acks` behaves as described.
15. **R15** Bad batches are refused with the right code and nothing is appended.
16. **R16** Fetch returns whole batches from the one containing the offset.
17. **R17** Fetch reports out-of-range offsets and unknown partitions.
18. **R18** `max_bytes` and `partition_max_bytes` are honoured, with progress guaranteed.
19. **R19** ListOffsets finds the earliest, latest and timestamped offsets.
20. **R20** Topics and records survive a restart.
21. **R21** Logs are split into segments.
22. **R22** Retention removes old segments.
23. **R23** A damaged tail is truncated at start-up.
24. **R24** Fetch waits according to `max_wait_ms` and `min_bytes`.
25. **R25** Ctrl-C stops the broker within 5 seconds, exit status 0, even with requests waiting.
26. **R26** `topic create` and `topic list` work.
27. **R27** `produce` sends lines and prints where they landed.
28. **R28** `produce` chooses partitions as described.
29. **R29** Client network and protocol failures are exit status 1 with a message.
30. **R30** `consume` reads from the chosen offset.
31. **R31** `consume --follow` waits for more.
32. **R32** FindCoordinator names this broker.
33. **R33** OffsetCommit and OffsetFetch store and return offsets.
34. **R34** Committed offsets survive a restart.
35. **R35** `consume --group` resumes.
36. **R36** A lone member joins, leads and syncs.
37. **R37** JoinGroup gives the errors above.
38. **R38** SyncGroup and Heartbeat check member and generation.
39. **R39** Commits from group members are checked.
40. **R40** A round from Empty waits for the initial delay.
41. **R41** Membership and subscription changes cause rebalances.
42. **R42** Followers receive the leader's assignment.
43. **R43** Requests during a rebalance are answered as described.
44. **R44** LeaveGroup removes a member and rebalances.
45. **R45** Silent members expire.
46. **R46** Configuration precedence.
47. **R47** Bad configuration is exit status 2.
48. **R48** `--max-connections`, `--max-request-bytes`, `--timeout`, `--idle-timeout`, `--max-group-size` and `--max-topics` are enforced.

## Limits and timeouts

| What | Limit | When exceeded |
|---|---|---|
| Request size | `--max-request-bytes` | close |
| Record batch | `--max-record-bytes` | error 10 |
| Connections | `--max-connections` | the new one is closed at once |
| Topics, partitions per topic | `--max-topics`, 1000 | 44, 37 |
| Groups, members | `--max-groups`, `--max-group-size` | 81 |
| Group id | 255 bytes | 24 |
| Partial request, write | `--timeout` | close |
| Silence between requests | `--idle-timeout` | close |
| Fetch wait | 30000 ms | the wait is shortened |

Arrays in a request cannot hold more elements than there are bytes left: check counts against that before reserving memory. The time a request is being held (a waiting Fetch, JoinGroup or SyncGroup) is not idle time.

## Errors and exit codes

| Status | Meaning | Examples |
|---|---|---|
| 0 | Success | stopped on Ctrl-C, lines produced |
| 1 | Something failed while running | cannot bind, broker unreachable, error code from the broker, damaged file |
| 2 | Something is wrong with what you gave the program | unknown flag, value out of range, bad configuration |

Error messages go to standard error, say what was being attempted, and never include a Rust panic.

## Acceptance criteria

- `cargo run -p draugr-harness -- 63 --bin <path to annal>` passes every stage.
- A standard Kafka client library (for example [librdkafka](https://github.com/confluentinc/librdkafka), with its default settings) can create a topic, produce, and consume it with a consumer group of two members that share the partitions.
- Unit tests cover the codec (including truncated input), varints, batch checks, log recovery and the group state machine, all without sockets.
- Integration tests run the broker on a port chosen by the system.
- No lock is held across an `await`.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
- No `unwrap`, `expect` or panic is reachable from input, files or I/O.
