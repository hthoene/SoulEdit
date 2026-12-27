<p align="center">
  <img src="docs/assets/logo.svg" width="112" alt="SoulEdit logo">
</p>

<h1 align="center">SoulEdit</h1>

<p align="center">
  <b>World editing for Soulshale servers.</b><br>
  The commands, patterns, masks and brushes builders know, in a native plugin written in Rust. Huge edits run beside the game.
</p>

<p align="center">
  <a href="https://github.com/hthoene/SoulEdit/releases"><img src="https://img.shields.io/github/v/release/hthoene/SoulEdit?sort=semver&label=release&color=e2ac3f" alt="Latest release"></a>
  <a href="https://github.com/hthoene/soulshale/releases"><img src="https://img.shields.io/badge/Soulshale-newer%20than%200.1.0--beta.40-e2ac3f" alt="Needs a Soulshale newer than 0.1.0-beta.40"></a>
  <img src="https://img.shields.io/badge/Minecraft-26.4.1-62b47a" alt="Minecraft 26.4.1">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-blue" alt="License: Apache 2.0"></a>
</p>

<p align="center">
  <a href="https://soulshale.org"><img src="https://img.shields.io/badge/website-soulshale.org-e2ac3f" alt="Website of Soulshale"></a>
  <a href="docs/reference.md"><img src="https://img.shields.io/badge/docs-in%20this%20repository-e2ac3f" alt="Documentation"></a>
  <a href="https://discord.soulshale.org"><img src="https://img.shields.io/badge/Discord-join-5865f2?logo=discord&logoColor=white" alt="Discord"></a>
</p>

<p align="center">
  <a href="#what-it-does">What it does</a> ·
  <a href="#install">Install</a> ·
  <a href="#first-steps">First steps</a> ·
  <a href="#speed">Speed</a> ·
  <a href="#documentation">Documentation</a> ·
  <a href="#help">Help</a>
</p>

> [!WARNING]
> **SoulEdit is still very untested.** It is actively developed to give Soulshale servers a full replacement for WorldEdit. If something does not work as you expect, please [open an issue](https://github.com/hthoene/SoulEdit/issues).

> **Built with AI.** SoulEdit is developed with AI. A person decides what is built and what is released, and every change has to pass the automatic checks first.

## What it does

SoulEdit changes thousands or millions of blocks with one command. It replaces WorldEdit and FastAsyncWorldEdit, but is not connected to either of them.

```text
//set 70%stone,30%andesite
SoulEdit » 1,204 blocks changed in 0.3 s.
```

- **Edits of any size run beside the game:** set, replace, walls, smooth, move, stack, shapes from formulas, trees, ores and more. A brush works at once, also in the middle of a huge edit.
- **Undo** reaches back over a relog, a restart and a crash, with the contents of chests, entities and biomes. `/restore` brings a place back from a backup of the world.
- **Selections** of eight shapes, with a wand, by coordinates or by view, and an outline that needs no client mod.
- **Clipboard and schematics** with rotating and mirroring, in the formats other editors read, and files of Litematica.
- **Limits** for each permission group, and other players' protected areas stay as they are.

### Good to know

| What | How it is |
|---|---|
| **Not there yet** | few things: [the whole list](docs/from-worldedit.md#not-there-yet) |
| **Java plugins that need WorldEdit** | do not find it with SoulEdit: [changing over](docs/from-worldedit.md) |

## Install

1. **Back up your worlds.** SoulEdit is young.
2. Check that the server is a [Soulshale](https://github.com/hthoene/soulshale/releases) newer than 0.1.0-beta.40.
3. Download **one** of the two files from the [releases](https://github.com/hthoene/SoulEdit/releases), copy it into its folder and restart the server.

| File | Folder | Good to know |
|---|---|---|
| `souledit.soul` | `plugins/` | **Take this one.** Native, the fast one |
| `souledit.wasm` | `plugins/wasm/` | WebAssembly, in a sandbox. [What it cannot do](docs/for-operators.md#the-wasm-build) |

Both run on Linux and macOS (x86_64 and ARM64) and on Windows (x86_64), not on Soulshale's builds for 32-bit systems. The WASM build needs a WebAssembly layer newer than 0.1.5, which that server installs by itself.

## First steps

You need to be an operator or have the [permissions](docs/for-operators.md#who-may-do-what).

1. **Select:** `//wand` gives a wooden axe. A left click with it sets the first corner, a right click the second. `//size` tells how large the box is, `//drawsel` shows it.
2. **Fill it:** `//set stone`, or `//set 70%stone,30%andesite` for a mix. `//replace dirt grass_block` changes only the dirt, `//walls oak_planks` builds the sides.
3. **Take it back:** `/undo`, and `/redo` to have it again. `/undo 5` takes back five edits.
4. **Copy a build:** select it and stand where you want to hold it, then `//copy`. Go somewhere else and type `//paste`. `//rotate 90` or `//flip` in between turns or mirrors it. `/schem save house` keeps it as a file, `/schem load house` brings it back.
5. **Paint with a brush:** take any item in your hand and type `/brush sphere stone 3`. A right click puts a ball of stone where you look, from afar too. `/mask grass_block` lets the brush change only grass, `/brush none` removes it.
6. **Stop:** `//cancel` ends an edit that turns out too large.

`//help` lists all commands and `//help //stack` explains one.

**Settings** are in `plugins/souledit/config.toml`, each with its default and what it does. To change a text or add a language, put it into `plugins/souledit/lang/<language>.json`, for example `{"souledit.general.fast.off": "Fast mode is over."}` in `en_us.json`. `/souledit reload` reads both again.

## Speed

| What | Measured |
|---|---:|
| `//set stone` over 10 million blocks | **3.8 s** |
| Longer ticks meanwhile | 12 to 14 ms |
| A brush beside an edit of 100 million blocks appears | within 3 ticks in 95 % of the clicks |

<sub>23 Dec 2026, Soulshale 0.1.0-beta.37, native build, Ryzen 9 5950X that was busy with other work, so provisional. [All targets and conditions](docs/architecture.md#92-performance-targets).</sub>

## Documentation

| Page | What is in it |
|---|---|
| [Reference](docs/reference.md) | All commands, brushes, tools, patterns, masks, permissions and settings |
| [Changing over from WorldEdit or FastAsyncWorldEdit](docs/from-worldedit.md) | Permissions, settings, schematics, what is different and what is missing |
| [For server operators](docs/for-operators.md) | Who may do what, limits, tick time, memory, disk, protected areas, WASM |
| [For authors of other plugins](docs/api.md) | Having SoulEdit edit from Rust, WASM or Java |
| [Changelog](CHANGELOG.md) | What each version has brought |

These pages describe `main`.

## More for your server

| | Plugin | What it brings |
|---|---|---|
| <img src="https://raw.githubusercontent.com/hthoene/SoulGuard/main/docs/assets/logo.svg" width="32" alt=""> | [SoulGuard](https://github.com/hthoene/SoulGuard) | Region protection: who may build, use and fight where |
| <img src="https://raw.githubusercontent.com/hthoene/SoulPlots/main/docs/assets/logo.svg" width="32" alt=""> | [SoulPlots](https://github.com/hthoene/SoulPlots) | Plots: worlds in which every player gets a place of their own |
| <img src="https://raw.githubusercontent.com/hthoene/SoulWorlds/main/docs/assets/logo.svg" width="32" alt=""> | [SoulWorlds](https://github.com/hthoene/SoulWorlds) | Many worlds on one server, with portals and separate inventories |
| <img src="https://raw.githubusercontent.com/hthoene/SoulMCP/main/docs/assets/logo.svg" width="32" alt=""> | [SoulMCP](https://github.com/hthoene/SoulMCP) | AI agents such as Claude Code and Codex look after your server, on your terms |
| <img src="https://raw.githubusercontent.com/hthoene/SoulPanel/main/docs/assets/logo.svg" width="32" alt=""> | [SoulPanel](https://github.com/hthoene/SoulPanel) | Set up your plugins in the browser: type a command, open the link |

All of them work alone and know each other. More plugins: [soulshale.org/plugins](https://soulshale.org/plugins).

## Help

- [Report a problem](https://github.com/hthoene/SoulEdit/issues) or tell us what is missing
- [Discord](https://discord.soulshale.org): questions and news about Soulshale and its plugins

## For developers

[Building and changing SoulEdit](docs/building.md) has the commands and shows how a new command is added. The [specification](docs/specification.md) says what every command does in detail, the [architecture](docs/architecture.md) how the edit engine works, and the [conventions](docs/CONVENTIONS.md) hold the rules for code, texts and changes.

Another plugin can use the engine without SoulEdit on the server, through the crate `souledit-world`: [a whole plugin with it](crates/souledit-world/examples/clearing.rs). Shared building blocks for plugins are in [SoulKit](https://github.com/hthoene/SoulKit).

## Licence

[Apache License 2.0](LICENSE). SoulEdit is not affiliated with Mojang, Microsoft, EngineHub, IntellectualSites or any other world editing plugin.
