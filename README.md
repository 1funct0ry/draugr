# draugr

Graded, hands-on tutorials for network and distributed programming in idiomatic Rust. You build each tool yourself, from a specification and a staged guide, and check it with a black-box test harness. No solutions are included.

- [Roadmap](ROADMAP.md): 66 utilities in three levels
- [Introduction](site/src/introduction.md): how to work through a tutorial

The tutorials are being written one at a time.

## Running the site locally

The tutorials are published in two forms, both built from the same Markdown files: a **designed website** and an **mdBook** version. Run all commands below from the repository root.

### Prerequisites

- A stable Rust toolchain with edition 2024 (Rust 1.85 or newer), from [rustup](https://rustup.rs)
- mdBook 0.4.40, the version CI uses:

  ```bash
  cargo install mdbook --version 0.4.40 --locked
  ```

- Python 3, or any other static file server
- Bash, for the build script (macOS, Linux or WSL)

### Shortcuts

With `make` installed, the [Makefile](Makefile) wraps the commands described below:

| Command | What it does |
|---|---|
| `make build` | Builds both sites into `dist/` |
| `make serve` | Builds, then serves them at <http://127.0.0.1:8000/> (`PORT=8080` to change) |
| `make dev` | Book only, with live reload, at <http://localhost:3000/> (`DEV_PORT=3001` to change) |
| `make clean` | Removes the built sites |

### Both sites, as published

Build everything into `dist/`:

```bash
./scripts/build-pages.sh
```

The first run compiles the site generator, so it takes longer. Then serve the folder:

```bash
python3 -m http.server --bind 127.0.0.1 -d dist 8000
```

Open <http://127.0.0.1:8000/>. Press Ctrl-C to stop the server.

| Address | What you see |
|---|---|
| <http://127.0.0.1:8000/> | Redirects to the designed website |
| <http://127.0.0.1:8000/web/index.html> | The designed website |
| <http://127.0.0.1:8000/book/index.html> | The mdBook version |

There is no live reload here. After editing, run `./scripts/build-pages.sh` again and refresh the browser. The script deletes and recreates `dist/`, so restart the server too if pages stop loading.

### Book only, with live reload

This is the quickest way to write or read a tutorial:

```bash
mdbook serve site --open
```

It opens <http://localhost:3000/> and rebuilds the pages when you save a file.

### Troubleshooting

| Problem | What to do |
|---|---|
| `Address already in use` | Another program has the port. Use another one: `mdbook serve site -p 3001`, or change `8000` in the Python command |
| `http://127.0.0.1:3000/` does not load | `mdbook serve` listens on `localhost`, which may be the IPv6 address only. Open <http://localhost:3000/>, or add `-n 127.0.0.1` |
| `mdbook: command not found` | Check that `~/.cargo/bin` is on your `PATH` |
| A page is blank or shows `{{#include ...}}` | Read the build output for `[ERROR]`: a path in a file under `site/src/` is wrong |

## Development

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```
