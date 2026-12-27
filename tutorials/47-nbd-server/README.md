# 47. Network block device server

You will build `slab`, a server that lends out disks over the network. A client sees each disk image as a block device and reads and writes it sector by sector, many requests at a time. `slab` speaks NBD, the protocol behind the Linux `nbd` driver and QEMU's network disks, so real tools can use it.

When you are done, you make a disk and serve it:

```console
$ slab create disk.img 64M
[2026-12-26T16:40:37Z INFO  slab] created disk.img (67108864 bytes)
$ slab serve --export disk=disk.img
[2026-12-26T16:40:37Z INFO  slab] listening on 127.0.0.1:10809
```

and use it from another terminal with QEMU's tools:

```console
$ qemu-img info nbd://127.0.0.1:10809/disk
image: nbd://127.0.0.1:10809/disk
file format: raw
virtual size: 64 MiB (67108864 bytes)
...
$ qemu-io -f raw nbd://127.0.0.1:10809/disk -c 'write -P 0xab 4096 64k' -c 'read -P 0xab 4096 64k'
wrote 65536/65536 bytes at offset 4096
64 KiB, 1 ops; 00.00 sec (15.871 MiB/sec and 253.9360 ops/sec)
read 65536/65536 bytes at offset 4096
64 KiB, 1 ops; 00.00 sec (443.262 MiB/sec and 7092.1986 ops/sec)
```

**Level:** Advanced · **Protocol:** [NBD (`proto.md`)](https://github.com/NetworkBlockDevice/nbd/blob/master/doc/proto.md)

## You will learn

- **Concurrent requests on one connection**: cookies, replies out of order, one writer for many workers, and a limit that creates backpressure
- **Positional file I/O**: reading and writing at an offset from several threads without a shared cursor
- **Data integrity**: what `fsync` promises, checking ranges without overflow, applying a write whole or not at all, and locking a file against a second writer
- **A binary protocol in two phases**: negotiation, then a stream of fixed headers
- **Refusing without losing your place** in a byte stream

## Before you start

- [Tutorial 37](https://github.com/1funct0ry/draugr/blob/main/tutorials/37-redis/README.md), or the same ground: a threaded server with deadlines, a connection limit, a configuration file and a clean shutdown.
- [Tutorial 19](https://github.com/1funct0ry/draugr/blob/main/tutorials/19-sntp/README.md), or the same ground: fixed binary layouts in big-endian order.
- A stable Rust toolchain, **1.89 or newer** (for file locking), on macOS or Linux.
- `nc` and `xxd` for the early checks. [QEMU](https://www.qemu.org/download/)'s `qemu-img`, `qemu-io` and `qemu-nbd` are optional but make the later checks much more fun (`brew install qemu`, or your distribution's `qemu-utils` package).
- A clone of the Draugr repository, which holds the test harness.

This guide does not assume you have code from earlier tutorials. You start from an empty directory.

> Keep the server on `127.0.0.1`. It has no passwords: anyone who reaches it can read and overwrite your disks. Serve only image files you made for this tutorial.

Read the [specification](SPEC.md), then follow the [guide](GUIDE.md).
