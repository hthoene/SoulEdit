# SoulEdit

World editing for [Soulshale](https://soulshale.org) servers: the commands Minecraft builders know, as a native plugin written in Rust. Its goal is that even huge edits do not hold up the server's ticks.

**State:** at the beginning. The general commands and the selection work; most edit commands follow.

## Install

SoulEdit needs Soulshale 0.1.0-beta.37 or newer. Install **one** of the two builds and restart the server:

| File | Copy it into | Runs on |
|---|---|---|
| `souledit.soul` (native, the fast one) | `plugins/` | the system it was built on |
| `souledit.wasm` (WebAssembly, in a sandbox) | `plugins/wasm/` | every system |

| Command | Permission | Default | What it does |
|---|---|---|---|
| `/souledit <help\|version\|reload\|status>` (`/se`) | `souledit.help`, `souledit.version`, `souledit.reload`, `souledit.status` | operators | help, build and server, reading settings again, state |
| `//help [command]` | `souledit.help` | operators | lists the commands or explains one |
| `//wand`, `//pos1`, `//pos2`, `//hpos1`, `//hpos2`, `//chunk` | `souledit.selection.*` | operators | select an area by clicks, coordinates or view |
| `//sel`, `//expand`, `//contract`, `//shift`, `//outset`, `//inset`, `//size` | `souledit.selection.*` | operators | choose the shape, change and describe the selection |
| `//drawsel` | `souledit.selection.draw` | operators | shows the outline of the selection |

All commands, permissions, patterns, masks and settings: [reference](docs/reference.md).

Settings are in `plugins/souledit/config.toml`, each with its default and what it does. To change a text or add a language, put it into `plugins/souledit/lang/<language>.json`, for example `{"souledit.general.fast.off": "Fast mode is over."}` in `en_us.json`. `/souledit reload` reads both again.

## Build

You need [Rust](https://rustup.rs) (the toolchain of `rust-toolchain.toml` installs itself), git, bash and Python 3.11 or newer.

```sh
scripts/package.sh            # dist/souledit.soul and dist/souledit.wasm
scripts/server.py run         # a test server with the plugin; add --wasm for the other build
```

## Develop

```sh
scripts/quick-check.sh        # before every push; needs cargo-deny (cargo install --locked cargo-deny)
scripts/check.sh              # everything, with both packages
scripts/server.py test        # both builds on a real server, with players
scripts/bench.py              # speed, tick time and memory against the targets (Linux)
scripts/bench.sh              # the same after the benchmarks of the core
```

- [Conventions](docs/CONVENTIONS.md): the rules for code, texts and changes
- [Architecture](docs/architecture.md): crates, edit engine, how something new is added
- [Specification](docs/specification.md): what every command does

A new command is one file in `crates/souledit-commands/src/<area>/`, its name in the `area!` list of that folder, and its texts in `lang/<area>/en_us.json`. Its description begins with `Command::with(names, permission, run)`. Registration, permission, help and packaging follow from that. `UPDATE_REFERENCE=1 cargo test --package=souledit-commands reference` writes `docs/reference.md` again; the check fails while it is out of date.

Another plugin can use the engine without SoulEdit on the server: the crate `souledit-world` runs edits of `souledit-core`, and `crates/souledit-world/examples/clearing.rs` is a whole plugin with it.

## Licence

[Apache License 2.0](LICENSE). SoulEdit is not affiliated with Mojang, Microsoft or any other world editing plugin.
