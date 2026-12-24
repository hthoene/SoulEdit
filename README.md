# SoulEdit

World editing for [Soulshale](https://soulshale.org) servers, as a native plugin written in Rust. It replaces WorldEdit and FastAsyncWorldEdit with the commands, patterns, masks and brushes builders know, and huge edits do not hold up the server's ticks. It is not connected to either of them.

> [!WARNING]
> **SoulEdit is still very untested.** It is actively developed to give Soulshale servers a full replacement for WorldEdit. If something does not work as you expect, please [open an issue](https://github.com/hthoene/SoulEdit/issues).

- **Selections** of eight shapes, with a wand, by coordinates or by view, and an outline that needs no client mod.
- **Edits** of any size run beside the game: set, replace, walls, smooth, move, stack, shapes from formulas, trees, ores and more. A brush works at once, also in the middle of a huge edit.
- **Undo** reaches back over a relog, a restart and a crash, with the contents of chests, entities and biomes.
- **Clipboard and schematics** with rotating and mirroring, in the formats other editors read, and files of Litematica.
- **Limits** for each permission group, and other players' protected areas stay as they are.

**State:** the first release is [0.1.0](https://github.com/hthoene/SoulEdit/releases/tag/v0.1.0). This branch, `main`, has more, which comes with the next one: backups (`/restore`), who changed what (`//inspect`, `//frb`), several clipboards at once, any angle for `//rotate`, transforms, `//caves`, `//image`, `/visualize`, brushes in the off hand, `.litematic` files, files from the web, building with items from the inventory, outlines through a client mod, and an interface for other plugins. [All of it](CHANGELOG.md#unreleased)

**Not there yet:** `.schematic` files, `//regen`, `//feature`, `//structure` and updates of the blocks around an edit. [The whole list](docs/from-worldedit.md#not-there-yet)

**Java plugins that need WorldEdit** do not find it with SoulEdit. More in [changing over from WorldEdit or FastAsyncWorldEdit](docs/from-worldedit.md).

## Install

SoulEdit needs [Soulshale 0.1.0-beta.39](https://github.com/hthoene/soulshale/releases) or newer; 0.1.0-beta.38 is too old. Back up your worlds, download **one** of the two builds from the [releases](https://github.com/hthoene/SoulEdit/releases), install it and restart the server:

| File | Copy it into | Runs on |
|---|---|---|
| `souledit.soul` (native, the fast one) | `plugins/` | Linux and macOS on x86_64 and ARM64, Windows on x86_64 |
| `souledit.wasm` (WebAssembly, in a sandbox) | `plugins/wasm/` | the same systems |

The WASM build runs on Soulshale's WebAssembly layer from version 0.1.4 on, which 0.1.0-beta.39 installs by itself.

Soulshale's builds for 32-bit systems cannot run it. **Take the native build** unless you want the sandbox: [what the WASM build cannot do](docs/for-operators.md#the-wasm-build).

## First steps

You need to be an operator or have the [permissions](docs/for-operators.md#who-may-do-what).

1. **Select:** `//wand` gives a wooden axe. A left click with it sets the first corner, a right click the second. `//size` tells how large the box is, `//drawsel` shows it.
2. **Fill it:** `//set stone`, or `//set 70%stone,30%andesite` for a mix. `//replace dirt grass_block` changes only the dirt, `//walls oak_planks` builds the sides.
3. **Take it back:** `/undo`, and `/redo` to have it again. `/undo 5` takes back five edits.
4. **Copy a build:** select it and stand where you want to hold it, then `//copy`. Go somewhere else and type `//paste`. `//rotate 90` or `//flip` in between turns or mirrors it. `/schem save house` keeps it as a file, `/schem load house` brings it back.
5. **Paint with a brush:** take any item in your hand and type `/brush sphere stone 3`. A right click puts a ball of stone where you look, from afar too. `/mask grass_block` lets the brush change only grass, `/brush none` removes it.
6. **Stop:** `//cancel` ends an edit that turns out too large.

`//help` lists all commands and `//help //stack` explains one.

## More

| | |
|---|---|
| [Reference](docs/reference.md) | all commands, brushes, tools, patterns, masks, permissions and settings |
| [Changing over from WorldEdit or FastAsyncWorldEdit](docs/from-worldedit.md) | permissions, settings, schematics, what is different and what is missing |
| [For server operators](docs/for-operators.md) | who may do what, limits, tick time, memory, disk, protected areas, WASM |
| [For authors of other plugins](docs/api.md) | having SoulEdit edit from Rust, WASM or Java |
| [Specification](docs/specification.md) | what every command does in detail, the language of patterns, masks and formulas |

Settings are in `plugins/souledit/config.toml`, each with its default and what it does. To change a text or add a language, put it into `plugins/souledit/lang/<language>.json`, for example `{"souledit.general.fast.off": "Fast mode is over."}` in `en_us.json`. `/souledit reload` reads both again.

## Speed

`//set stone` over 10 million blocks takes 3.8 s and makes ticks 12 to 14 ms longer meanwhile. A brush beside an edit of 100 million blocks appears within 3 ticks in 95 % of the clicks. That was measured with Soulshale 0.1.0-beta.37 on a Ryzen 9 5950X that was busy with other work, so it is provisional: [all targets and conditions](docs/architecture.md#92-performance-targets).

<!-- Numbers from a quiet machine go here once they are measured. -->

## Build

You need [Rust](https://rustup.rs) (the toolchain of `rust-toolchain.toml` installs itself), git, bash and Python 3.11 or newer.

```sh
scripts/package.sh            # dist/souledit.soul for this system and dist/souledit.wasm
scripts/release.sh            # dist/release/: both for all systems, licences, checksums, notes (Linux)
scripts/server.py run         # a test server with the plugin; add --wasm for the other build
```

The test server is Soulshale 0.1.0-beta.39. `SERVER=<program>` takes another one, `LAYER=<folder>` another WebAssembly layer.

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

A new command is one file in `crates/souledit-commands/src/<area>/`, its name in the `area!` list of that folder, and its texts in `lang/<area>/en_us.json`. Its description begins with `Command::with(names, permission, run)`. Registration, permission, help and packaging follow from that. `UPDATE_REFERENCE=1 cargo test --package=souledit-commands reference` writes `docs/reference.md` again; the check fails while it is out of date.

Another plugin can use the engine without SoulEdit on the server: the crate `souledit-world` runs edits of `souledit-core`, and `crates/souledit-world/examples/clearing.rs` is a whole plugin with it.

## Licence

[Apache License 2.0](LICENSE). SoulEdit is not affiliated with Mojang, Microsoft, EngineHub, IntellectualSites or any other world editing plugin.
