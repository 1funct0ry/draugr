<div class="hero">
<img src="draugr-eyes.svg" alt="" width="128" height="128">

# Draugr

Learn network and distributed programming in Rust by building real command-line tools, from an echo server to a replicated key-value store.

</div>

Each tutorial gives you:

- a **specification** of the program to build,
- a **guide** that walks you through it in small stages, and
- a **test harness** that checks your program from the outside.

The guides never hand you the solution. You write every line.

## How to work through a tutorial

You need a stable Rust toolchain. Clone the repository for the harness, and create your own project **outside** it:

```bash
git clone https://github.com/1funct0ry/draugr.git
```

After each stage, build your program and run the harness from the repository folder, giving the tutorial number and the path to your binary:

```bash
cargo run -p draugr-harness -- 1 --bin /path/to/your/binary
```

Add `--list` to see the stages, or `--stage <id>` to stop after one of them.

Start with the [roadmap](roadmap.md).
