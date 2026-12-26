# Conventions

These rules hold for every plugin of this project. Part 1 is the same text in every repository, SoulKit has the original; part 2 holds what is special to this one. Words: **must** is checked by a script or in review, **should** allows exceptions with a reason.

## Priorities

When goals collide, the higher one wins:

1. **Correct and safe:** no lost or duplicated items, no crash of the server, no damaged world.
2. **Speed and tick time.**
3. **Memory:** saved wherever it costs no speed. Bounds are measured and large enough not to throttle.
4. **Short code.** Simple beats clever, unless a benchmark shows the difference.

---

# Part 1: every plugin

## Original work

- Everything in this repository is our own work: code, texts, help, documentation, algorithms.
- **Must not:** open, copy, port or translate source code of plugins with a similar purpose (such as WorldEdit, FastAsyncWorldEdit, WorldGuard) or of Minecraft. This also holds for code that a tool or an assistant offers from memory.
- Allowed sources: public command names, public user documentation, observable behaviour, public format and protocol descriptions, papers on algorithms (named in the doc comment).
- Outside crates only under a permissive licence, checked by `cargo deny`. A new one needs a reason in the change: what it does, why we do not write it ourselves, whether it builds for `wasm32-wasip2`.
- Never commit Minecraft's code, assets or extracted data.

## Language

Everything in the repository is in English: code, comments, documentation, texts for players, commit messages and branch names. Texts for players live in language files, so that an admin can change them or add a language.

One exception: translations, as `lang/<language>.json` beside `en_us.json`. The file has the name of the language alone, `de.json`, which players from all its countries read; one with a country, `pt_br.json`, holds only what differs there. A language ships once somebody who speaks it has read it, whoever or whatever wrote it.

## Structure

- **Layers:** core, commands, plugin. The core knows neither Soulshale nor threads nor clocks. The commands know the core. Only the plugin crate knows Soulshale, and it holds no logic that could be tested without a server.
- **One topic per module, one owner per piece of state.** Others go through functions of the owner.
- **Shared parts** live in the library SoulKit. What only one plugin needs stays in the plugin; what a second one needs moves to SoulKit instead of being copied.
- **Growing:** something new (a command, a shape, a flag) is one file plus one line in the list of its area. If it needs a change in the engine or in a central list, the seam is wrong: talk about it first.
- **No abstraction ahead of need.** A trait needs two implementations or a test that needs the second one. Name later seams in the plan, do not build them.
- **Size:** source files at most 1,500 lines, functions at most 150. Split along a topic.
- `lib.rs` and `mod.rs` hold declarations, lists and documentation, no logic.

## Names

- Types say what they are (`BlockSet`), functions what they do (`write_sections`). No `Manager`, `Helper`, `Util`.
- Units belong in the name when the type does not say them: `budget_ns`, `limit_mb`.
- Positions have types: block, section and chunk positions are never mixed as bare numbers.
- `new` cannot fail, `parse`, `load` and `open` return a `Result`, `is_`/`has_` return `bool`.
- `x`, `y`, `z` and `dx`, `dz` are fine. Other short names only within a few lines.
- Two `bool` parameters in one function are one too many: use an `enum`.
- Permission nodes: `<plugin>.<area>.<name>`, lower case, hyphens. Text keys: `<plugin>.<area>.<name>`.

## Errors

- **No crash points** on any path that players, commands, files, configuration, other plugins or the server can reach: no `unwrap`, `expect`, `panic!`, `todo!`, `unimplemented!`, no index and no arithmetic with an outside value that was not checked before.
- Where an invariant makes failure impossible: `#[allow(clippy::expect_used, reason = "...")]`, and the reason proves it. Tests, benches and build scripts are exempt.
- Each crate has its own error `enum`. An error carries data, not finished sentences. The texts for players are made at the edge from a key and arguments.
- An error for a player says what is wrong and what to type instead. An error for the log says what failed, for whom, and what happens now.
- Never swallow an error. `let _ =` on a `Result` needs a comment.
- Check first, then change. When something fails halfway, the state is either the old one or clearly marked as incomplete.

## Unsafe

- Every crate without unsafe code declares `#![forbid(unsafe_code)]`. Core and commands always do.
- Elsewhere only where nothing safe works, each block with a `// SAFETY:` comment that says why it holds.
- "Faster" is only a reason together with a benchmark in the same change.

## Working with Soulshale

- **Look it up, never guess:** the documentation, the SDK source, the ABI definitions of the pinned version.
- **Bugs and gaps** are reported to Soulshale with a reproduction or use case. No workaround in our code. What depends on them waits and says so.
- **No main thread.** Callbacks run on the owner of their subject. The context is valid only during the call.
- **Never block an owner:** no files, no waiting, no long computing in a callback.
- **Never hold a lock of our own during a call into the server.** Copy out, release, call.
- **Numbers of blocks, keys and biomes** are valid for one server run. Files store names.
- **Items and entities:** name every path on which something could be duplicated or lost (success, cancel, error, stop, undo), and test it.
- The oldest supported server release decides the pinned SDK version.

## Native and WASM

- Both come from the same code. The native build is the main product.
- The difference lies in one file, `target.rs` of `soulkit-server`. No other file asks for the target; a value a plugin itself wants to differ comes from `by_target`.
- The native build pays nothing for WASM: no trait object for the difference, no check at run time, no smaller limit, no clock query that only WASM needs.
- Pieces of background work must always end; for WASM they stay below 5 ms.

## Performance

- **Per tick:** nothing without work. A task runs only while it has something to do; an event is subscribed only if it is used.
- **On an owner:** copy in, copy out. Compute in the background.
- **Every loop over blocks, players or entities has a bound**, and work per tick has a time budget.
- **Per block:** no allocation, no lock, no hash map, no formatting, no indirect call. Dispatch once per section or per edit.
- **Memory:** every queue and cache has a bound and says what happens when it is full. Buffers are reused. A bound that slows things down is set by measurement, not by taste.
- **Lengths from outside** are checked before memory is reserved.
- **Claims need numbers:** a change that is meant to be faster or smaller states before and after, same machine, same scenario. A change to a marked hot path states them as well.
- No SIMD, unsafe or hand-made cache before a profile shows the place.

## Comments and documentation

- Names and types say what, comments say **why**: a reason, a limit, a surprising rule of the game.
- Every public item has a doc comment of one sentence or more. Modules start with what they are responsible for.
- No comments on history, tickets or people. No commented-out code. `TODO` only with a condition that ends it.
- Documentation changes together with behaviour. References for commands and permissions are generated.

## Tests

- **What can be tested without a server is tested without one.** Unit tests stand next to the code, tests over several modules in `tests/`.
- A bug fix comes with a test that fails without it.
- Test behaviour, not the structure inside. The name says the expectation: `undo_restores_block_entities`.
- **Fast paths** are compared with a slow, obviously correct version on random input. The seed is printed on failure.
- **Parsers and file readers** also get random and damaged input: no panic, bounded memory.
- No sleeping, no dependence on time, order or network. Clocks and random seeds are passed in.
- Never remove, skip or weaken a test to make a change pass or a check faster.

## Lints

- `[workspace.lints]` in `Cargo.toml` is the only place for lint settings; every crate has `[lints] workspace = true`.
- `clippy::pedantic` without warnings, plus the lints against crash points and undocumented unsafe.
- Every `allow` has a `reason`, sits at the smallest possible place and never at a whole crate.
- Formatting is that of `rustfmt`, unchanged.

```toml
[workspace.lints.rust]
unsafe_op_in_unsafe_fn = "deny"
missing_debug_implementations = "warn"
missing_docs = "warn"

[workspace.lints.clippy]
pedantic = { level = "warn", priority = -1 }
undocumented_unsafe_blocks = "warn"
unwrap_used = "warn"
expect_used = "warn"
panic = "warn"
todo = "warn"
unimplemented = "warn"
allow_attributes_without_reason = "warn"
# Pure functions are obvious here; the attribute on each would be clutter.
must_use_candidate = "allow"
# Errors are described where they matter, not on every function.
missing_errors_doc = "allow"
missing_panics_doc = "allow"
# `shape::ShapeBounds` reads better than `shape::Bounds` at the place of use.
module_name_repetitions = "allow"
# Coordinates.
many_single_char_names = "allow"
similar_names = "allow"
```

`clippy.toml`: `allow-unwrap-in-tests`, `allow-expect-in-tests` and `allow-panic-in-tests` are `true`, `too-many-lines-threshold = 150`.

## Checks

| Script | When | What |
|---|---|---|
| `scripts/quick-check.sh` | before every push | the conventions of `scripts/lint.py` (provenance, size of files, no question for the target, SDK and WASM guest on the same commit, no WASM crate in the native build, shared files as in SoulKit), formatting, licences, clippy for native and `wasm32-wasip2`, tests of the crates the change can affect, documentation |
| `scripts/check.sh` | before landing and releases | all of that with all tests, security advisories, both packages with thin LTO (`PROFILE=checks`, into `target/checks/dist/`, never for a release), the types of what is shipped for Windows (`scripts/windows.sh`) |
| `scripts/package.sh` | release, trying out | builds the `.soul` package and the WASM component into `dist/`; `PROFILE=trial` before it, or before `scripts/server.py run` and `test`, builds much faster code for trying out, never for releases and measurements |
| `scripts/server.py` | changes to the plugin crate, release | `run`: a server with the plugin; `test`: both builds load and answer; `measure`: tick time and peak memory of commands |
| `scripts/bench.sh` | changes to hot paths, release | speed of the core, then `server.py measure` |

- The scripts read the plugin's name and id from the manifest, so the next repository takes them over unchanged. `scripts/lint.py` compares the shared files, among them part 1 of this text, with the SoulKit commit the repository builds with.
- A branch ahead of Soulshale may name an SDK no WASM layer fits yet. It then has `wasm-waits = true` under `[workspace.metadata.soulshale]` in `Cargo.toml`: no WASM build, everything else as always. `scripts/lint.py` wants the line gone as soon as the guest fits, and it never reaches `main`.
- Checks stay fast by caching, by running in parallel and by skipping what a change cannot affect, never by checking less.

## Configuration, texts, permissions

- **As much as possible is a setting:** limits, defaults, behaviour, messages, colours, and switching features off. Whoever writes a fixed value asks whether a server operator might want another one; then it goes into `config.toml`. The default is what the original does, except for the look of messages.
- **One look for all chat messages:** [chat-design.md](https://github.com/hthoene/SoulKit/blob/main/docs/chat-design.md) has the rules for colours, the name in front, refusals and lists, also where the original does it differently. SoulKit follows most of them by itself; a rule that does not fit is changed there, not left out in one plugin.
- **No settings** are values that protect data or bound the memory, unless every value the check admits is safe. A comment at the value says so.
- **Settings cost nothing on hot paths:** they are read once per command or edit and handed on.
- `config.toml` is read into typed settings with defaults and checks. Every key has a comment in the default file. The file has a `config-version`. Settings of a new version are added to existing files; what an admin has written stays.
- A wrong value never stops the server: the message names key and line, the old or default value stays in force.
- No text for players in code. Every key exists in a file `en_us.json` below `lang/`; a test checks this.
- Every action has a permission node with a safe default, checked when it is carried out and not only when it is set up.

## Commits and changes

- One topic per change. No unrelated clean-up.
- Subject in the imperative, up to 72 characters, without a full stop: `Keep block entities when only the state changes`.
- Then one to three sentences on the technical reason. No ticket numbers, no people, no private data, no story of how it came about.
- Branch names say what changes: `flood-fill-bounds`.
- Notable changes for users go into `CHANGELOG.md`. Versions follow SemVer; commands, permissions, configuration and file formats count as interface.
- Licence: Apache-2.0, `license = "Apache-2.0"` in every `Cargo.toml`.

---

# Part 2: SoulEdit

- **Crates:** `souledit-core`, `souledit-world`, `souledit-commands`, `souledit-web`, `souledit-no-web`, `souledit-api`, `souledit`. Whatever talks to a server on the web is in `souledit-web`, which the WASM build does not have. `souledit-world` belongs to the layer that knows Soulshale, but to no plugin: others use it as a library, so what is public there stays small and documented. Who may depend on what is in section 1 of the architecture plan.
- **Our own names:** commands, aliases and arguments are those people know from the original plugin, but no command or alias stands for that plugin's own name, not even behind a setting: no `/worldedit`, `/we`, `/fawe`, `/worldguard`, `/wg`, `/plotsquared`, `/p2`, `/ps`, `/2` or `/plotme`. A plugin goes by its own name: `/souledit`, `/soulguard`, `/soulplots`.
- **One place writes the world:** the module `world` of `souledit-world`. Every write goes through the engine and carries the id of its edit.
- **History before world:** no code path changes blocks or entities before the old content is recorded, except with `//fast on`.
- **An edit reads the world as it was before the edit.** An operation declares its reach and never reads beyond it.
- **Order never matters.** Random numbers and noise are functions of seed and position. The result is the same for any number of workers.
- **Section-wise:** masks, patterns and shapes work on `BlockSet` and `Section`. Index order is `(y * 16 + z) * 16 + x`.
- **Hot paths**, whose changes state numbers before and after: `engine`, `common::section`, `common::shape`, `mask`, `pattern`, `expr`, `op`, `history` and the module `world` of `souledit-world`; also a new version of SoulKit, which has the positions.
- **Every named mask, pattern, shape and brush** gets tests of its meaning; the general checks of the registries run by themselves.
- **Commands** are described with `Command::with`, return an `Outcome` and never call the server.
- **The specification** (`docs/specification.md`) decides on behaviour. Whoever deviates changes it in the same commit.
- **The interface for other plugins** is `souledit-api`. A new field or function gets its description there, `UPDATE_REFERENCE=1 cargo test --package=souledit-api` writes `docs/api.md` again, and the crate's version follows SoulKit's rules for interfaces, not SoulEdit's version.
- **Checks of our own:** `scripts/server.py test` tries both builds with players, with the checks of `scripts/scenarios.py`. `scripts/side_by_side.py` shares them out among real servers, in any order, so each check has to select what it needs and leave nothing behind. `scripts/bench.py` runs the scenarios there against the targets, three times each, and writes every value with its conditions to `target/bench/`; `scripts/bench.sh` measures the core before. `scripts/interface.py` tries the interface for other plugins with `examples/arena`. Only `scripts/scenarios.py` and `scripts/interface.py` know what the plugin does. `scripts/tester` holds the player and the probe that writes down every tick.
