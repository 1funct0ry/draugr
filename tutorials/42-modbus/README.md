# 42. Modbus TCP simulator and client

You will build `sluice`: a pretend industrial device, and the tool that talks to it. It speaks Modbus TCP, which pumps, meters, inverters and building controllers have used for decades and still do.

When you are done, one terminal runs the device, loaded from a file that says what is in it and which values move by themselves:

```console
$ sluice serve --config pump.toml
[2026-12-26T09:00:00Z INFO  sluice::server] listening on 127.0.0.1:1502
```

and another operates it:

```console
$ sluice read holding 107 3
107 555
108 0
109 100
$ sluice write holding 10 21.5 --type f32
$ sluice read holding 10 --type f32
10 21.5
$ sluice read holding 5000
sluice: exception 02 (illegal data address)
$ sluice watch input 0 --interval 500
0 200
0 205
0 210
```

`watch` prints a line only when a value changes, and keeps going until you press Ctrl-C.

**Level:** Intermediate · **Protocol:** [Modbus Application Protocol V1.1b3 and Messaging on TCP/IP V1.0b](https://www.modbus.org/modbus-specifications)

## You will learn

- **Register models**: a device as four tables of bits and 16-bit words, and how 32-bit numbers are spread across them
- **A binary protocol with a length prefix**: one header, ten functions, exact byte layouts
- **Validation order**: which error wins when a request is wrong twice, and why a refused write must change nothing
- **Simulation**: values that change on their own while clients read and write them
- **Evicting connections**: making room by closing the one that has been quiet longest
- **A careful client**: matching responses to requests, checking everything a device says, and reconnecting

## Before you start

- [Tutorial 07](https://github.com/1funct0ry/draugr/blob/main/tutorials/07-file-transfer/README.md), or the same ground: length-prefixed framing with `read_exact`.
- [Tutorial 16](https://github.com/1funct0ry/draugr/blob/main/tutorials/16-kv-store/README.md), or the same ground: state shared between threads behind a lock.
- A stable Rust toolchain with edition 2024, Rust 1.88 or newer.
- `nc` (netcat) and `xxd` for the checks. The harness's Ctrl-C checks need macOS or Linux.
- A clone of the Draugr repository, which holds the test harness.

This guide does not assume you have code from earlier tutorials. You start from an empty directory.

> Modbus has no passwords and no encryption. Keep the server on `127.0.0.1`, and never point the client at equipment you are not authorised to operate.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
