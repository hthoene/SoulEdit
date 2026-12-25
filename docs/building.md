# Building and changing SoulEdit

You need [Rust](https://rustup.rs) (the toolchain of `rust-toolchain.toml` installs itself), git, bash and Python 3.11 or newer.

## Build

```sh
scripts/package.sh            # dist/souledit.soul for this system and dist/souledit.wasm
scripts/release.sh            # dist/release/: both for all systems, licences, checksums, notes (Linux)
scripts/server.py run         # a test server with the plugin; add --wasm for the other build
```

The test server is Soulshale 0.1.0-beta.39. `SERVER=<program>` takes another one, `LAYER=<folder>` another WebAssembly layer.

## Check

```sh
scripts/quick-check.sh        # before every push; needs cargo-deny (cargo install --locked cargo-deny)
scripts/check.sh              # everything, with both packages
scripts/server.py test        # both builds on a real server, with players
scripts/bench.py              # speed, tick time and memory against the targets (Linux)
scripts/bench.sh              # the same after the benchmarks of the core
```

## Add a command

A new command is one file in `crates/souledit-commands/src/<area>/`, its name in the `area!` list of that folder, and its texts in `lang/<area>/en_us.json`. Its description begins with `Command::with(names, permission, run)`. Registration, permission, help and packaging follow from that.

`UPDATE_REFERENCE=1 cargo test --package=souledit-commands reference` writes [reference.md](reference.md) again; the check fails while it is out of date.

## Use the engine in another plugin

The crate `souledit-world` runs edits of `souledit-core` without SoulEdit on the server. [`clearing.rs`](../crates/souledit-world/examples/clearing.rs) is a whole plugin with it.

## Read on

- [Conventions](CONVENTIONS.md): the rules for code, texts and changes
- [Architecture](architecture.md): crates, edit engine, how something new is added
