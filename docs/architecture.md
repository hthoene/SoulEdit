# SoulEdit: architecture plan

Basis: the [behaviour specification](specification.md) ("the specification") and measurements of Soulshale's plugin interface ("the measurements"). The scope of the first version is decided: the recommendations of section 22 and the list of section 21 of the specification hold; what is on that list may come later (7.3).

Work packages have a number and often a letter (4, 6a, 14b, N1); section 10 lists them.

**Marks in this document**

| Mark | Meaning |
|---|---|
| **[M]** | Measured with Soulshale beta.37 on a Ryzen 9 5950X under heavy load: CPU times are reliable, wall times rough. |
| **[A]** | Assumption, not measured. Section 11 lists all of them with the ticket that confirms them. |
| **[S1]** … | Needs something from Soulshale, section 8. |

## Contents

1. Crates and modules
2. Edit engine
3. History
4. Data types
5. Native and WASM
6. Commands, sessions, permissions, configuration, texts, other plugins
7. Growing: how something new is added
8. Dependencies on Soulshale
9. Tests, benchmarks, performance targets
10. Order of the work
11. Open assumptions
12. Risks
13. The interface for other plugins
14. Designs for after the first version

---

## 0. The plan in ten sentences

1. Four crates: the engine and its data types, what runs it on a Soulshale server, the commands, and a thin plugin crate that connects them. Other plugins use the first two as a library.
2. The world's thread only copies: it reads old sections and writes finished ones. Everything else happens in the background.
3. Reading costs 2 ns per block, writing 56 ns **[M]**. So writing is the bottleneck, and all of the budget logic is about writing.
4. The unit of work on the world's thread is a section (16×16×16), not a chunk: a chunk of 16 to 24 full sections costs 3.6 to 5.5 ms, too much for one step.
5. The engine spends at most 8 ms per tick on a world, less when the tick is slow, and serves brushes first.
6. All running edits together stay below one fixed memory bound, 256 MiB, however large they are; normally they need about 8. Speed comes before memory: bounds are measured so that they never slow an edit down. Old sections are kept until nobody needs them; what does not fit is read back from the history file.
7. The history is on disk before the world changes. The world is compared with it directly before each write, so nothing that happened in between is lost.
8. Patterns, masks and shapes work on whole sections: bit sets of 4096 blocks and palettes instead of single blocks.
9. WASM uses the same pipeline. One module, chosen at compile time, decides where background work runs and how large its pieces are.
10. New commands, patterns, masks, shapes, brushes and formats are one file each plus one line in the list of their area.

---

## 1. Crates and modules

```mermaid
flowchart TD
    plugin["souledit (cdylib)<br/>commands and events of the server"]
    web["souledit-web (rlib, native only)<br/>files from the web and to it"]
    api["souledit-api (rlib)<br/>what other plugins call"]
    world["souledit-world (rlib)<br/>world access, executor, order of edits"]
    commands["souledit-commands (rlib)<br/>commands, sessions, brushes, texts"]
    core["souledit-core (rlib)<br/>engine, data types, shapes, patterns, history, formats"]
    kit["soulkit (library)<br/>commands, settings, messages, files, positions"]
    server["soulkit-server (library)<br/>brings the SDK and, on wasm32 only, the guest"]
    kitapi["soulkit-api (library)<br/>functions, orders and events between plugins"]
    plugin --> commands --> core --> kit
    plugin --> world --> core
    plugin --> core
    plugin --> web --> commands
    world --> server
    commands --> kit
    plugin --> server --> kit
    plugin --> api --> kitapi
    server --> kitapi
```

| Crate | Responsibility | May depend on | Must not |
|---|---|---|---|
| `souledit-core` | Block data, shapes, masks, patterns, expressions, operations, the edit engine as a state machine, history, clipboard, schematic formats, NBT | small permissive crates: `soulkit` without its features; `lz4_flex`, `flate2` (pure Rust backend), `crc32fast`, `rustc-hash`, `png` | Soulshale, clocks, threads, global state; `unsafe` (`forbid`) |
| `souledit-commands` | Commands and their logic, argument types of our own, sessions, brushes and tools, limits, settings, message keys | `souledit-core`, `soulkit`, `serde`, `serde_json` | Soulshale; `unsafe` (`forbid`) |
| `souledit-world` | Implements the ports of the core with the SDK, for any plugin: world access, running edits, block tables, protection | `souledit-core`, `soulkit-server`, which hands on the SDK | `souledit-commands`; names, permissions, settings and texts of a plugin; game logic, parsing, algorithms |
| `souledit-web` | Implements the port `web::Web` of the commands: resolves names, checks where they lead, fetches and sends files | `souledit-commands`, `ureq`, `rustls`, `rustls-native-certs` | Soulshale; deciding who may ask for what; `unsafe` (`forbid`) |
| `souledit-no-web` | Takes its place in the WASM build: the same function, which answers that there is nobody | `souledit-commands` | everything else |
| `souledit-api` | For authors of other plugins: requests and answers of section 13, and the calls that send them. Its version is that of the interface, not that of SoulEdit | `soulkit-api`, the SDK | every other crate of this repository: whoever calls SoulEdit does not build its engine |
| `souledit` | Implements the ports of the commands: commands, clicks, placeholders, outline, orders for edits, functions for other plugins | the others, `soulkit`, `soulkit-server` | game logic, parsing, algorithms |

Files are read and written with `std::fs` in all crates; it works natively and in the WASM folder `/data`. Paths come from the plugin crate.

### Modules

| `souledit-core` | Holds |
|---|---|
| `common::pos` | block, section and chunk positions, boxes, the index order `(y * 16 + z) * 16 + x`; from SoulKit |
| `common::state` | `StateId`, `StateTable` (names, properties, facts), `StateSet`, rotation and mirror tables |
| `common::section` | `Section`, `BlockSet`, buffer pool |
| `common::shape` | cuboid, ellipsoid, cylinder, polygon, hull, … |
| `common::nbt` | binary NBT with limits on depth and size, SNBT |
| `parse` | what the grammars of masks and patterns share: reader, errors with their place, suggestions, the context of an edit |
| `mask`, `pattern` | grammar, compiled form, one file per named mask and pattern |
| `expr` | expressions: text to operations in one pass, evaluation per block and per section, coordinate systems, failures of an edit |
| `op` | operations: set, replace, smooth, move, hollow, … one file each |
| `engine` | plan, window, sequencer, slice, budget, area locks, memory permits, payment |
| `prices` | what each block state costs in items |
| `history` | record format, storage, recorder of an edit, undo and redo as operation and recorder, list of edits, pruning |
| `clipboard`, `format` | clipboard storage and transforms; one file per schematic format |
| `snapshot` | backups of worlds: finding them, reading folders, archives, region files and chunks, and the operation that brings a selection back |
| `sim` | a world in memory for tests, behind the feature `testing` |

| `souledit-commands` | Holds |
|---|---|
| `run`, `host` | how our commands run: `Call`, `Outcome`, `Failure`, `//confirm`; what they ask of the server |
| `settings`, `limits` | the settings of `config.toml`, limit groups |
| `permissions`, `reference` | permissions that belong to no command; the test that writes `docs/reference.md` from the descriptions and compares it |
| `session` | session, bindings, persistence |
| `deletion` | what `/delchunks` and `/restorechunks` do, on whatever deletes chunks (`Ground`); the records of what is gone |
| `web` | which addresses may be asked, the bounds of a transfer, files from the web and to it as part of a task |
| `region`, `selection`, `clipboard`, `schematic`, `snapshot`, `generation`, `brush`, `tool`, `utility`, `biome`, `chunk`, `navigation`, `history`, `general` | one folder per area of the specification, one file per command or brush |

| `souledit-world` | Holds |
|---|---|
| `tables` | filling the `StateTable` |
| `world` | the only place that reads and writes the world; protection |
| `runtime` | one engine per world and the task that calls it, the order of each session's edits over all worlds; chunk requests and tickets follow with 6b |

| `souledit` | Holds |
|---|---|
| `server` | the server as the sender of a command sees it, and the answers to commands |
| `mobs`, `facts` | which entities are what kind of mob; what `//chunkinfo` tells |
| `input`, `players` | commands and clicks; sessions that come and go |
| `purse` | the inventories of players that pay for edits |
| `outline` | display of the selection |
| `foreign` | functions and orders of other plugins, the event at the end of an edit (13.5) |

### What comes from SoulKit

[SoulKit](https://github.com/hthoene/SoulKit) is the library of all plugins of this project. SoulEdit has no copies of what is in it.

| Part | What SoulEdit uses | What stays here |
|---|---|---|
| `soulkit::command` | descriptions, arguments, the reading of a line, faults with their place, suggestions, help | `Command::with` our own handler: a command gets a `Call` with session and settings and answers with our `Outcome`; masks, patterns, trees and formulas as argument types |
| `soulkit::config` | `settings!`, reading with line numbers, the written file, reloading | the settings; the table for each limit group |
| `soulkit::message`, `texts`, `files` | messages, changed texts, files that survive a crash | our texts in `lang/`; one of ours with a key of the library replaces it |
| `soulkit::{pos, polygon}` | positions, boxes, the outline of polygons | `BlockSet`, sections, all shapes |
| `soulkit_server` | names, permissions, suggestions, texts, what is known of a sender, background work, saving, the difference between native and WASM | edits, the world, protection, the outline |

SoulEdit uses the parts one by one and not `Kit`, because its commands need more than an answer: an edit with a history, a confirmation, a session that has to be loaded first. What a second plugin needs as well moves to SoulKit, never into a copy.

### Public seams

| Seam | Between | Shape |
|---|---|---|
| `WorldAccess` | engine and adapter | trait with a generic parameter, used inside one slice: read and write the sections of a chunk with their blocks, block entities and biomes. Entities follow with 6b. |
| `Executor` | engine and adapter | trait in `engine`, a type parameter of the engine: run a job, now, workers; the size of a piece is a constant |
| `Operation` | commands and engine | what to compute, with its bounds and reach (2.2) |
| `OldWorld` | engine and operations, masks, patterns | the world before the edit, asked by section |
| `Shape`, `Mask`, `Pattern` | the areas and operations | one call per section (2.3) |
| `Selection`, `Region` | sessions, commands and shapes | clicked points and their changes; a shape made from them, with volume and outline |
| `Outcome` | commands and adapter | what a command wants: an edit, a query, a change of the session, a message, a teleport |
| `Host` | commands and adapter | permissions, view, held item, online players, texts, protection |

**Decision: four crates, and one for other plugins.**
- *Two crates* (Soulshale's suggestion): works, but commands and engine then see each other's internals, and SoulGuard, which needs shapes and NBT, would pull in every command.
- *Many small crates* (one per area): more manifests, slower full builds, and the borders are not proven yet.
- Core, commands and plugin keep the layers honest because the compiler checks them. Splitting further later is cheap.
- *The engine on a server inside the plugin crate*, as it was first: a second plugin could then only copy it. As a crate of its own it costs nothing: with the link-time optimization of a release the same code comes out.

**Other plugins use `souledit-core` and `souledit-world` as a library**, by a tag of this repository and with the same commit of SoulKit, without SoulEdit on the server. The documentation of `souledit-world` lists its functions and the calls a plugin has to make; `examples/clearing.rs` there is a whole plugin with a backup. The check builds it for both targets, and a test finds names, permissions and texts of a plugin in the crate. What a plugin needs from a history file without an undo is in 3.4.

**Decision: commands return an `Outcome` instead of calling the server.** Every command can then be tested without a server, and the adapter stays small. The price is one more type; direct calls would have been shorter to write.

---

## 2. Edit engine

### 2.1 The way of an edit

```mermaid
sequenceDiagram
    participant P as Player
    participant W as World thread
    participant B as Background
    participant D as History file
    P->>W: //replace stone dirt
    W->>W: parse, permission, limits, copy the inputs
    W-->>P: command returns at once
    loop per chunk column, within the memory window
        W->>B: old sections (chunks.read)
        B->>B: shape, mask, pattern to new sections
        B->>D: old and new content
        D-->>B: written
        B->>W: ready sections
        W->>W: compare with the world, then write, within the budget
    end
    W->>W: add entities, updates (only if asked for)
    B->>D: closing record
    W-->>P: 1,204,331 blocks changed in 2.1 s
```

| Stage | Where | What |
|---|---|---|
| 1. Accept | world thread, in the command | Parse, check permission and volume, take copies of selection, pattern, mask and clipboard (shared, no block is copied). Put the edit into the session's queue. |
| 2. Plan | background | Order of the chunk columns, reach, passes. |
| 3. Fetch | world thread | Request missing chunks, read old sections with `chunks::read`. |
| 4. Compute | background, in parallel | One job per chunk column: new sections, changed positions, the encoded history record. |
| 5. Sequence | background | Results are put back into plan order. The change limit is counted here, so it always stops at the same block. |
| 6. Record | background | Append to the history file. |
| 7. Apply | world thread | Compare, write, count. |
| 8. Follow-up | world thread | Add entities (2.10); updates of the game if switched on (2.12). |
| 9. Finish | background | Closing record, message, next edit of the session. |

**Decision: read on the world's thread with `chunks::read`, not with captures.** Captures are the usual advice for large reads. The measurements decide otherwise:

| | on the world's thread | in the background |
|---|---|---|
| `chunks::read`, 16 sections | 0.13 ms per chunk **[M]** | nothing: palette and indices arrive in the form we compute with |
| capture and `nbt()` | below 0.001 ms per chunk **[M]** | 0.9 ms per chunk **[M]**, then parse the NBT |

Reading is 4 % of the cost of writing, so captures would save almost nothing and cost a second code path. They also hold the block entities of the last save instead of the live ones (found while planning S2), which would lose or duplicate container contents. Captures become interesting again for counting in huge unloaded areas and once writing is much faster **[S3]**; then with `capture_read` **[S2]**.

**Decision: write in our own task on the world's owner, not with `write_queued`.** `write_queued` runs up to 20 ms per tick with no way to choose less, and measured tick times went to a p95 of 85 to 153 ms **[M]**.

### 2.2 Operations and their reach

An operation says what it needs; the engine decides when and where it runs. There are four kinds of drivers, one for each kind of the specification (19.1).

| Driver | For | The operation answers | Way through the world |
|---|---|---|---|
| **Block** | set, replace, walls, shapes, paste, generate, deform, the second half of move and stack | the new section for one section position | columns in sweep order, all in parallel |
| **Column** | overlay, lay, naturalize, smooth, snowsmooth, flora, fall, ore | the new column of a chunk from the top down | as Block; smoothing first needs only the heights of the neighbours |
| **Search** | copy, count, the first half of move and stack, everything built on flood | after each step, which chunks it wants to see next, or that it goes on with those it has | the engine reads up to 64 chunks at once and hands them over; the search ends with a result, with an operation that changes the world, or both |
| - **Flood** | hollow, drain, fill, fixwater, deltree, fuzzy selection | which blocks of a section can be entered | a search from section to section with one bit per block; the result is a set of blocks that a Block operation then fills |
| **Box** | morph, scatter, small things of several passes | all new sections at once | a Block operation that reads its whole box (`area`): the first worker computes all, the others take their section from it. So a brush click needs no tick more than others |
| **Placement** | forests, trees, features, pumpkin patches | the blocks of all things that start in a chunk, which may lie up to its `spread` beyond | as Column: the first worker that needs the things of a chunk computes them, the chunks around use them too, then they are dropped. Small ones read everything around at once, as Box does. Trees come from Soulshale's `plan_feature`, which works on a copy and thus in the background |

**Reach** is part of the operation:

| Reach | Meaning | Examples | Old sections are kept |
|---|---|---|---|
| `NONE` | only the block itself | `//set`, `//replace stone dirt` | until the section is written |
| `blocks(n)` | n blocks around it | neighbour masks, `#offset`, `#spread` | until the neighbours are computed |
| `columns(n)` | whole columns, n blocks around | `//smooth`, `//overlay` | until the neighbouring columns are computed |
| `area(b)` | anywhere in a box | `//deform` | until no open column reads them |

A reach can combine these, and says whether biomes or the light are read and whether the sections have to be computed in a fixed order (`in_order`, for formulas with memory shared by the whole edit); so the reach of operation, mask and pattern together loses nothing. Up to 128 blocks, the farthest that masks and patterns may look, the engine keeps the chunks around each chunk; what looks farther is a box around the bounds of the operation.

**Few chunks in a wide box** (a move over a thousand blocks, a diagonal stack, the undo of both): the operation lists its chunks, and the engine leaves out what lies between them.

**Keeping old sections.** Each old section carries the number of open columns that still read it. At zero it is freed. The world itself may be written as soon as its own section was read, because readers use the kept copy. With an area, or many rows of chunks at once, the kept copies can exceed the memory. Then they are packed and, if that is not enough, written to a temporary file (2.9).

- *Alternative: read from the world again.* Wrong, it may already be changed.
- *Alternative: copy the whole region first.* Simple, but the memory grows with the edit.

**A search** holds its bounds against later edits like a Block operation, unless it changes nothing and says so (fuzzy selection, survey). A flood asks for the chunks in the order it reaches them, so where a limit ends it does not depend on threads.

**A survey** is the search of all commands that only read a shape (`op::Survey`): it goes through the chunks, 512 sections in a step, applies the mask and shows a `Look` which blocks of each section match. A `Look` keeps the result: a number (`//count`), a number for each state, counted by the palette (`//distr`), or the box around all (`//trim`). It can say that a box cannot change its result any more; `//trim` begins with the outer chunks and so never reads those inside the box it knows. `ClipboardSurvey` shows the same looks the blocks of a clipboard. A new reading command is a new `Look`.

**Several passes** (`morph`) run on a dense box in memory (`Operation::whole`); the radius limit keeps it small. `//smooth 20` needs no blocks between passes, only the heights of the columns within its reach.

### 2.3 Section-wise evaluation

Three data types carry the speed:

- `Section`: one state everywhere, or a palette of states and 4096 indices. While it waits, the indices are packed into 4, 8 or 16 bits; for computing they are unpacked into a buffer of the worker, in the form `chunks::read` and `write` use.
- `BlockSet`: 4096 bits, one per block of a section. "And", "or" and "not" are 64 machine words.
- `StateSet`: one bit per block state of the server, 4 KiB for 32,000 states. Built once per edit.

For each section, in this order; each step can end the work:

1. **Shape** answers with a `BlockSet`, computed in rows of 16. Empty: done. Whether a set is empty or full costs 64 words to find out, so there is no separate answer for it.
2. **Mask** gets the set and returns the part that matches. Parts that only look at the block's state are merged into one `StateSet` when the edit starts, and are tested against the **palette**: usually 1 to 30 entries instead of 4096 blocks. No entry matches: done. All match: nothing to do per block.
3. **Pattern** fills the set. A single block needs one new palette entry. The new section starts as "keep" everywhere, so only what changes is put in.
4. **Compare** with the old section: unchanged blocks do not count and are written as "keep".

Neighbour masks shift bit sets: `>grass_block` is the set of grass blocks moved up by one, across section borders. Random numbers are a hash of seed and position, computed per row.

**Decision: masks, patterns and shapes are trait objects called once per section, not a closed `enum` and not generics.** One indirect call per 4096 blocks costs below 0.001 ns per block. Generics over every combination would explode compile time and binary size, and a central `enum` would be the list with many hands on it that section 7 avoids. Inside a section everything is concrete and inlined.

### 2.4 Writing and the time budget

Facts **[M]**: 52 to 56 ns per changed block (16 sections of mixed blocks per call), 7 ns per unchanged one, 73 to 95 ns when light changes. The follow-up on other threads (light, sending) costs **about as much again**: a block costs 108 to 111 ns in all without players and 137 to 158 ns with one player watching. A single section per call costs 83 ns per block.

| Setting | Default | Reason |
|---|---|---|
| `engine.tick-budget-ms` | 8 | With 10 ms, ticks took 22 ms on average and 42 ms at p95 **[M]**; with 25 ms 38 and 65. Eight leaves room for a normal server. |
| `engine.target-tick-ms` | 40 | A tick shall not get longer than this; the closer it is, the smaller the budget. |
| `engine.min-budget-ms` | 1 | So that edits end even on an overloaded server. |

They hold from the next start on, as `engine.workers` and `engine.memory-mb` do.

- **The slice** is a task on the world's owner that runs every tick, only while that world has work.
- **How much fits:** the engine knows the number of changes and block entities of every ready section. It keeps a running average of the cost and takes as many sections of one chunk into a call as fit into the rest of the budget, at least one and at most 16. It can overshoot by one section, about 0.3 ms.
- **Sending:** a call that changes 6,144 blocks or more is followed by `chunks::refresh`, so players get the chunk once instead of every block. Compressed, a changed block takes 2.2 bytes and a chunk of mixed ground 8 KiB; the server's work is the same **[M]**. Chunks of normal terrain are larger, hence not 4,096.
- **Control:** the server tells how much of the tick is left up to 40 ms (`tick_time_left`). A slice takes at most half of what is left up to the target, so that other plugins get some too, and never more than the maximum or less than the minimum.
- **Order in a slice:** interactive edits first, then history reads, then bulk edits in turn between sessions, by cost and not by count. Bulk edits always get at least a quarter, so a crowd of brushes cannot stop them. Interactive edits always get at least half of the configured maximum, also when slow ticks have shrunk the budget: they are small, and stepping back helps nobody there. What a brush has computed while bulk edits write is written in the same slice.
- **Worlds** tick in parallel, so each has its own budget. Background workers are shared.

A chunk whose sections do not fit into one tick is finished in the next. Players may see a horizontal edge for one tick.

**Decision: the section as the unit.** A whole chunk per call would be simpler and is the usual advice, but a full chunk of 24 sections costs 5.5 ms plus follow-up. With one brush and one such chunk in a tick the budget would be gone twice over.

**What the budget meant for speed before Soulshale swapped whole sections** (what holds today is T1 in 9.2)**:** 8 ms per tick were 140,000 blocks per tick or 2.8 million per second, and with changing light 75,000 to 90,000 blocks or 1.5 to 1.8 million **[M]**. This was below the goal "like FastAsyncWorldEdit" for very large edits, and more threads on our side do not help. The cause was on Soulshale's side: a bulk write collected every changed position in a list and worked off each block on its own. A fast path that swaps a section and sends it as a whole was therefore our most important request **[S3]**.

### 2.5 Brushes

An edit is **interactive** if a click started it and it covers at most 32,768 positions; all others are bulk.

```mermaid
flowchart LR
    c["Click<br/>tick n"] --> r["In the same callback:<br/>find the target, read the few sections"]
    r --> k["Background, reserved worker:<br/>compute, append to history"]
    k --> a["Slice of tick n+1:<br/>first in line, write"]
    a --> v["Visible"]
```

- The target is found by walking through sections along the view, since the trace mask can be any mask. Unloaded chunks end the view.
- With two or more workers one is reserved for interactive jobs, so a brush never waits behind a huge edit. In the WASM build there is one worker; there the slice computes the brush itself if no worker has done so (5).
- The write takes at most 1.8 ms for 32,768 blocks **[M]**.
- For interactive edits the history record is written before the world changes, but flushed to the medium right after instead of before (3.2).
- **While a huge edit covers the same area** a brush does not wait for it, wherever it is at that moment (2.6).

### 2.6 Overlapping edits

Each world has a table of columns in use. An edit registers its columns, grown by its reach, when it starts. It gives a column back as soon as the column is written and no longer read.

- An edit whose columns are free starts at once. Otherwise it waits only for the columns it shares, in order of arrival. A later edit never overtakes an earlier one on the same column, so there are no deadlocks: waiting always points to an earlier edit.
- One exception: an interactive edit does not wait for a bulk edit. In each chunk column it goes wholly before or wholly after it, depending on how far the bulk edit is there when the click comes. After that nothing depends on timing any more.

| The bulk edit has | The brush | How |
|---|---|---|
| read nothing of the column | comes before it | The bulk edit reads the column only when the brush has written it. |
| read its whole area, but computed nothing yet | comes before it | The bulk edit reads these columns once more. |
| read the column for others, but not computed it (wide reach) | comes after it | The column is computed out of turn, urgently. |
| computed the column, but not written it | comes after it | The brush reads the world with the new content laid over it. What the bulk edit has for a section is written right before the brush writes there, and nothing more. |
| written the column | comes after it | Nothing to do. |

So the history of both is right without a correction, and each of them can be taken back first. If the bulk edit is cancelled, or its formula fails, it still writes the few columns a brush has built upon. A change limit counts a column computed out of turn at once, so there the edit may end at other blocks, but never above the limit.

A brush waits as before, and tries again each tick, for: searches (they have seen what nobody knows), formulas that have to be computed in order, brushes that carry entities, a bulk edit that itself still waits for an earlier one there, and other brushes on the same columns.

- Edits of one session run one after another, as the specification says, also when they are in different worlds. Interactive edits of a session wait for its own bulk edit.

### 2.7 Cancel, limits, errors, stop

| Case | What happens |
|---|---|
| `//cancel` | A flag per edit, read before each job and each write. Ready but unwritten sections are dropped, except where a brush has built upon them (2.6). The closing record names the last written one. |
| Change limit reached | Counted in plan order; the last section is cut at the exact block. The message says "incomplete". |
| World unloaded | The write answers an error, the edit ends, the history stays. |
| Chunk cannot be loaded | Three tries, then the column is skipped and named in the message. |
| Disk full, write error | The edit stops before the next world change. Nothing is written without its history. |
| A formula fails | Nothing computed after the failure is written. The edit ends before the next write; the message names the formula, the place in it and the blocks changed so far. |
| Error or panic in a job | The job is caught, the edit ends as an error, the plugin goes on. Panics are bugs and are logged with the operation. On WASM a panic cannot be caught: the layer stops the plugin and starts it again, and the history covers what was written. |
| Server stop | `disable` stops new work, waits at most 2 seconds for running jobs, writes the closing records and saves the sessions. On WASM it does these jobs itself, since no worker runs meanwhile. |
| Crash | Section 3.3. |

### 2.8 Loading chunks

An edit simply tries to read. Only when a chunk is not there does it ask for it and for the next ones, 64 chunks ahead; so loaded chunks cost nothing extra. At most 64 requests per world are in flight (WASM 16) through `World::hold_chunk`; edits that load at the same time share them. Meanwhile the edit writes what it has, and other edits go on.

- **Holds, no tickets.** The server keeps a requested chunk until the edit lets go of it, so it is loaded once, also without a player in the world. No chunk starts to tick for us: a plugin ticket would make a chunk tick its entities and pull its neighbours in. The server gives a plugin 512 holds in all worlds together. The edits of one world stay within that; if those of several worlds need more, the rest is requested without a hold and stays only for a few ticks.
- **Chunks that go all the same**, for example because a player had loaded them and left. The edit asks once more for all chunks that wait to be written, together, and goes on when they are there.
- **Letting go.** A written chunk that was loaded for an edit is saved and unloaded at once instead of after the delay. At most 448 such chunks stay for other reasons, for example because they were only read; with the 64 under way these are all holds. When no edit is left, everything goes, also what is still under way. Chunks reserved for `/delchunks` go at once, since the server deletes none that is held.
- **Chunks that do not come.** Without `chunks.generate-missing`, and always for reading commands, a chunk that never was is left out after one request; one that cannot be loaded after three. The message gives their number.
- **Whole edits**, 1,024 chunks with 2,048 changed blocks each, flat world, Soulshale's `dev` at 7a8447e8f, trial build, machine at a load of 32 to 40 **[M]**: 500 to 600 chunks per second if they are new, 980 to 1,280 for `//set` and `//undo` if they come from disk, with a player elsewhere or without any. The same edits without holds took as long there (890 to 1,470); beta.37 managed 84 to 160.

### 2.9 Memory model

**The order: speed and tick time first, then memory.** Memory is saved wherever that costs no speed, and every bound is large enough not to throttle. A smaller structure that makes the engine slower is not used.

**The rule: one fixed upper bound for all running edits together, `engine.memory-mb`, 256 by default (WASM 32), independent of the size of the edits.** It is a pool of permits in bytes. Whoever wants to keep data takes permits first. The bound is a ceiling, not a reservation: only wide reach and many edits at once come near it.

```mermaid
flowchart LR
    pool(["Permits: 256 MiB"])
    read["Read a column"] --> q1["to compute"] --> comp["Compute"] --> q2["to record"] --> hist["History file"] --> q3["to write"] --> world["World"]
    pool -- "taken before reading" --> read
    world -- "given back after writing<br/>and last reader" --> pool
    hist -. "read back what<br/>did not fit" .-> comp
```

- **Back pressure:** no permits, no further read. All queues between the stages lie inside the pool, so neither a slow disk nor a slow world can let one of them grow.
- **Reading only as far ahead as needed:** the engine reads at most what it can write in the next 10 ticks. At 140,000 blocks per tick that is some 20 full columns, typically below 8 MiB.
- **Cost of a column:** reserved with the worst case, 8 KiB per section for the old and as much for the new content. An edit whose waiting old sections take more than a quarter of the pool, that is 64 MiB or 8,192 sections, packs them, always in the background and never on the world's thread, and the difference is returned at once. Usual terrain needs 4 bits per block, 2 KiB per section; a section of one state needs 32 bytes. All smaller edits, and what is computed right away, are not packed at all and cost nothing extra.
- **To disk** go packed sections as soon as those in memory take three quarters of the pool, that is for `//deform` over some hundred million blocks. The last quarter always remains for work in progress, so such an edit cannot block itself or others. Each edit has its own file in `plugins/souledit/temp/edits/`, deleted with the edit; what a crash leaves goes with the next start. Jobs read single sections back when they need them, mostly from the system's cache of the disk. On a real server with `memory-mb = 16`, `//smooth 20` over 33 million random blocks put 10 MiB into the file, took 6 s, and the server did not grow **[M]**.
- *Alternative: the history file.* It holds a section only once its change is computed, while an area is read as a whole before that, and nothing with `//fast on`.
- **How the bounds are chosen:** N2 runs T1, T2, T5 and a large `//move` with 32 to 512 MiB, read-ahead of 5 to 40 ticks and 64 to 1,024 held chunks. The default is the smallest value that is at most 2 % slower than the best one. **Result [M]:** no reason to change a default. Three runs of the same value differ by far more than 2 %, and neither the bound of the memory, a read-ahead of 5, 20 or 40 ticks, nor 16 or 256 chunks computed at once stood out from that. Edits of 10 million equal blocks peak at 5 to 10 MiB with every bound, so they never reach it. Only `//move` over itself was slower with 32 MiB (median 2.6 s) than with 64 (2.1 s) and 128 to 512 (1.8 to 1.9 s). To be repeated on a quiet machine after **[S3]**.
- **No blockade:** every running edit is guaranteed the few columns its reach needs at once. If that is not possible for one more edit, it waits instead of starting.
- **Reused buffers:** each worker has one set of buffers, each world one read and one write buffer of the SDK (576 KiB for 24 sections). After warm-up a block operation allocates nothing per section.

| Part | Holds | Bound |
|---|---|---|
| Selection | corners or points; `fuzzy` one bit per block of touched sections, full sections only as a mark | 24 bytes to 2 KiB; `fuzzy` at `max-volume` 6.3 MiB, counts in the pool |
| Shape, mask, pattern | compiled tree and `StateSet`s, once per edit; intermediate sets in the worker's buffer | usually below 100 KiB per edit |
| World before the edit | old sections until the last reader, packed if they are many; beyond that a temporary file | pool |
| Flood | one bit per block of visited sections | 6.3 MiB at 50 million blocks, pool |
| Smoothing | heights of the open chunks, 1 KiB per chunk | pool |
| Placement | block lists of the open chunks, 12 bytes per block | the open chunks |
| History | the record being written | pool, flushed at the latest every 16 MiB |
| Undo and redo | records on their way from file to world | pool |
| Clipboard | packed sections, those beyond the bound on disk | 64 MiB for all players together (WASM 16), 4.4; for each clipboard on disk the places of its sections and its last 128 sections read |
| Schematics | streams, never the whole file | 1 MiB per running load or save, one per player; upgrading files of older versions `upgrade-memory-mb` (200) for all together |
| Snapshots | the chunks read, one record at a time (128 MiB at most, normally below 1); the places of the files in the archive | the pool for what is read; needed files of packed archives go to `temp/backups/`, up to `snapshots.max-unpacked-mb` |
| Brush | its box, at most 32,768 positions plus reach | below 1 MiB, pool, always guaranteed |
| Block tables | facts, names and properties of all states | 4 MiB **[A]**, once |
| Player without activity | session with bindings and settings | 16 KiB **[A]**; offline players: nothing, only files |

**What the server holds for us:**

| Part | Bound |
|---|---|
| Chunks held by our tickets | the columns in the pool plus the requests in flight (64, WASM 16) |
| Chunks we loaded and finished | asked to unload with saving (`chunks::unload`) instead of waiting for the usual delay, if this costs no noticeable tick time **[A]**. At most 512 such chunks at a time, those under way among them; beyond that the oldest goes. |
| Captures | none, the engine does not use them |
| Changed positions for sending | one tick's worth, about 140,000 |

### 2.10 Entities

An edit can carry an `EntityOperation` beside its blocks, or with `Operation::nothing` instead of them. It says where to look, gets what stands there, and names the entities to remove and those to add.

```mermaid
flowchart LR
    look["Look, chunk by chunk"] --> plan["Plan and record"] --> remove["Remove"] --> blocks["Blocks"] --> plan2["Plan and record"] --> add["Add"]
    remove -. "what differs" .-> history["History"]
    add -. "what differs" .-> history
```

- **Before and after the blocks:** what is removed goes first, so no painting falls off its wall and drops itself. What is added comes when all blocks are there.
- **Nothing is lost or doubled:** the entities are recorded before the world changes. An entity lives on until its turn, so the server's answer at the moment of removal counts: if it had changed, or was gone, the record is corrected. An edit that ends early names those it did not come to. An entity whose id is in the world already is never added a second time.
- **Contents do not drop:** the data read right before the removal holds what is in a chest minecart, so the server is told to discard it (`DISCARD_CONTENTS`).
- **Entities that depend on the blocks:** an operation can wait for the edit's search (`waits_for_search`). It sees the entities before the search, and those to be removed are asked for after it, when a copy knows whether it holds everything. It is told which ones really went, as they were then (`went`); a move adds exactly these, so what somebody took out of a minecart in between is not there twice.
- **Riders** belong to the entity they ride, with all their data. An entity stays if one of its riders is not to be removed. Players are never touched, nor is what the server does not save, such as NPCs of plugins: it could not be brought back.
- **Unloaded chunks** are loaded as for blocks, or passed over for commands that mean loaded chunks only (`Within::Loaded`). The server adds the entities of a chunk up to two ticks after its blocks and answers `NOT_LOADED` until then; the engine tries again in the next tick.
- **Protection and time:** the allowed area (6.7) counts for the block an entity stands in, and `Allowed::may_remove` asks about the entity itself. The server reads, removes and adds entities as lists. A step within the tick's budget removes those of one chunk or adds up to 64.

### 2.11 Rehearsals and the preview of a brush

`Engine::rehearse` finds out what an edit would change. It runs stages 1 to 4 of the edit, with protection, limit and payment, and notes the changed positions where an edit records and writes (`engine/rehearsal.rs`, `engine/running/rehearsing.rs`). No record, no lock on chunks, no write, no loading of chunks; payment only looks what is there. Each session has at most one, a newer one drops an older, and no edit waits for one. Its jobs come behind clicks and before bulk edits. Beyond the wanted number of positions it ends early.

`/visualize` is built on it:

- **When:** a task per player runs only while one of their bindings has a preview. Every `brush.preview-ticks` (4) it traces the view; if target, item, session, settings and the edits of the world are as before, nothing else happens. So a player who stands still costs one trace, and one without a preview nothing (`souledit-commands/src/preview.rs`, `souledit/src/preview.rs`).
- **The same result as the click:** the binding holds the seed of the next click. The rehearsal uses it, the click takes it, and the next look draws a new one. `#buffer` is asked without remembering.
- **Showing:** fake blocks for that player, `brush.preview-block` (glass). Only the difference to the last picture is sent, and all of it after a click, as the client has blocks of the world again. A change of more than `brush.preview-blocks` (4,096) shows the frame of its box, as the outline does. Blocks the player stands in are left out, or they would be stuck.
- **Taking it away:** the real blocks are read and sent as soon as the picture changes, and when the plugin is switched off. If a rehearsal takes longer than one look, the old picture goes first. In another world the client has forgotten them anyway.
- **Brushes of other plugins:** the look gives a question instead of an edit (`Next::Ask`), with the seed of the next click. The answer becomes the edit to rehearse. While the plugin still thinks about a former target, the block at the target is shown and nothing more is asked (13.5).
- **Left out:** brushes that run commands or change entities, and the click with which `copypaste` copies; they show the block at the target.

### 2.12 Updates of the game

Only if `//perf neighbors on`, the setting or `//update` asks for them (`engine/updating.rs`, `engine/running/updating.rs`). An edit without them pays one look at an empty field per written chunk.

1. **Noting.** Each written chunk goes to a background job, which notes the blocks that are not "keep", or for `//update` those of the selection. It asks once per section where the player may edit, for these blocks and the six around each, and takes out what touches a denied one.
2. **Waiting.** A section is packed as the words of its bit set that differ from the one before: 20 bytes for a box, 524 for a random mix. The marks take permits like old sections that wait, and go to a file of the edit when these take three quarters of the pool.
3. **Running.** When all blocks and entities are there and the jobs are back, `SHAPES` for all chunks in the order of the plan, then `NEIGHBORS` for all. `SHAPES` only reaches the marked blocks themselves, but a torch that lost its hold stands beside one. So the job that fetches the marks adds the six blocks around each for this pass, also in the chunks beside, and leaves out those that touch a denied one. Along a border between two chunks some blocks are updated twice, which changes nothing the second time. The marks of 64 chunks are fetched ahead by jobs. A call takes as many blocks as fit into what is left of the budget by the cost learned so far, at least 256, at most 65,536 as the server allows. Between two calls the engine looks at its budget, and brushes go first.

- **Chunks:** the 3x3 around a chunk have to be loaded, or they are requested and held as in 2.8. So chunks loaded for the edit stay after they are written, as far as there are holds. If a chunk beside it does not come, the blocks at that side get no updates and the message names the chunk.
- **Other edits:** the updates wait for earlier edits that still work around the chunk, but hold up no later one. If they change what a later edit has read, that edit finds it out before it writes, as with any change from outside (3).
- **Ending:** a cancelled or failed edit drops what is left. The limit of changes cuts the marks of `//update` at the exact block before the first pass; the blocks added for `SHAPES` do not count.
- **History:** nothing of what the updates do is recorded.

### 2.13 Light anew

`//fixlighting` is an edit whose `Updates` are `Light` (`engine/running/relighting.rs`). It counts as written from the start, so it reads no blocks and holds up no other edit, and goes through the chunks of the plan in which its shape has blocks:

- **One chunk per step:** once it is loaded, `WorldAccess::relight` puts it into the server's queue, which costs next to nothing. Chunks that are missing are requested and held as in 2.8, never generated.
- **A full queue:** the server lets 1,024 chunks of a world wait, for all plugins together. Then the edit goes on with the next slice.
- **Around it:** the server keeps a chunk until its light is done and reads the blocks of those beside it by itself, so none of them is requested.
- **Order:** it waits for earlier edits that still work on the chunk. Blocks that change later bring their own light. `/delchunks` leaves its chunks alone, as with updates.

---

## 3. History

### 3.1 Files

```
plugins/souledit/sessions/<uuid>/
  session.json          settings, selection, bindings; which file holds the clipboard and how it is turned; the schematics that are more clipboards
  clipboard/clipboard-7 the last clipboard, 4.4
  history/index         the list of edits and which are taken back; each change is appended
  history/000042.seh    one edit
  history/spare         16 KiB that are given back when the disk is full
plugins/souledit/sessions/edits.log
                        a line for each edit of all sessions, 3.5
```

An edit file is only ever appended to. All numbers are little-endian.

The index saves looking through all files at the start. Appending costs the same however many edits there are, which matters with a brush. It may be lost: an edit it does not name is found and read again. The spare file leaves room to close and take back an edit that ended because the disk was full.

| Record | Content |
|---|---|
| Info | edit id (UUID), player, time, seed, data version of the game, box, world, command |
| Names | new block states and biomes as text; later records refer to them by number, in the order of the names |
| Sections | chunk position; per section the changed positions, old and new content as palette and indices; block entities old and new; biomes old and new |
| True old, true new | what a section really held where the first record says otherwise (3.2, 3.3) |
| Entities | added and removed ones with their full data. The last record of an id counts; one without data was not added or not there to be removed |
| Payment | who has paid for the edit and how, 3.6 |
| Moves | the sections in which a paid edit is taken back, 3.6 |
| End | number of changes, complete or not, sections recorded but never written |

The file starts with a magic number and the format version. The head of each record names its chunk and heights without compression, so a chunk is found without unpacking the others.

Every record carries its length and a CRC-32 and is compressed on its own with LZ4.

With `//fast on` nothing is recorded, and the comparison of 3.2 is skipped too.

**Decision: store old and new.** Redo has to repeat "exactly the same content", and undo must not depend on the present state of the world. New content is nearly free in the common case: `//set stone` is one palette entry per section.

**Decision: LZ4 in pure Rust (`lz4_flex`), not zstd.** zstd would be smaller, but its usual crate is C code, which needs a second compiler for WASM and `unsafe` at the border. Measured with layered ground and ores: 0.14 bytes per changed block for `//set`, 0.3 for a random mix of four states, 1.4 for a sparse `//replace`. An edit of 10 million blocks takes 2 to 14 MB, so many of them fit into the default of 1,024 MB per player.

**Decision: one file per edit instead of one large log or a database.** Pruning is deleting a file, a damaged file costs one edit, and nothing has to be rewritten.

### 3.2 Order of writing

```mermaid
flowchart TD
    read["Old content read earlier"] --> rec["Record written to the file"]
    rec --> flush["Flushed in groups"]
    flush --> slice["Slice: read the section again"]
    slice --> same{"Same as recorded?"}
    same -- yes --> write["Write to the world"]
    same -- no --> fix["Correction record, back into the queue"]
    fix --> slice
```

The history must be on disk before the world changes, yet the old content must be that of the last moment, and the world's thread must never wait for a disk. The plan solves this with a comparison: the content read for computing is recorded ahead of time, and directly before writing the section is read once more and compared, within one uninterrupted step. The extra read costs 2 ns per block **[M]**.

- In almost every case nothing changed, and the section is written.
- If something did (a player built there, a chest was emptied, redstone), the true content is recorded as a correction and the section comes again in the next tick. Only its chunk waits; those behind it are written meanwhile. This matters where it happens in nearly every chunk: grass under fresh stone turns to dirt while the edit runs.
- After three rounds, for example at a redstone clock, it is written at once, and the correction follows directly.
- Block entities are part of the comparison. Otherwise a player could empty a chest between reading and writing, and undo would bring the items back a second time.
- Reading returns the block entities of the whole chunk, whichever sections were asked for. The adapter filters them by height, and replaces only those in written sections.

**Flushing to the medium:** in groups, at the latest every 16 MiB or 200 ms, before the sections are released for writing. Only interactive edits are released after the write to the file and flushed afterwards, since flushing takes several milliseconds on many disks. A crash of the server loses nothing in either case; only a power failure within that moment can cost the undo of the last brush strokes.

### 3.3 Undo, redo, crash, limits

- **One history per folder:** the first edit, undo or redo of a session opens it in the background; every later edit starts without that step. While an edit of a player who has left still runs, the player gets the same open history after coming back, never a second one.
- **Several steps:** `//undo 5` gives five orders, so that others of the session keep their place. Each finds out which edit it takes back when its turn comes. A missing world is noticed before that edit counts as begun.
- **A chosen edit:** `History::find` looks for an edit by its id, `replay_one` takes it back or repeats it wherever it stands, without the chunks deleted since. Only orders of other plugins do that (13.3); `//undo` and `//redo` keep to the order.
- **Undo** and **redo** are edits of the engine: an operation that reads its blocks from the file, and a recorder. They have no limits and no mask but the allowed area (6.7). They write whole contents, not differences, so repeating one is harmless.
- **What an undo replaces is what the redo brings back, and the other way round.** Computing compares the world with what the edit had left. Where something else is there now, its content is added to the file as the true new (undo) or true old (redo) content before the world changes. A chest filled after the edit thus returns with its items on redo, and one emptied after an undo does not come back full with the next undo.
- **Ended early:** a further `//undo` finishes an undo that was cancelled or hit by a crash. A redo that ended early counts as an edit that ended early: `//undo` takes back what it did. Both remember that some positions are in their final state already and leave the record of those alone. The same mark serves positions that were left out.
- **A damaged file** is found before the first block changes, because the whole file is checked first. The edit is refused as a whole, and the next `//undo` goes on with the one before it.
- **After a crash** a file without closing record is recognised at the start. A torn record at the end is cut off. The records may name sections that were never written; undoing them writes what is there already. After a cancelled edit the closing record names them, and undo leaves them alone.
- **Entities** go the same way (2.10): undo removes those that were added and adds those that were removed, redo the other way round. They are found by their ids. What one was when it was removed is what the opposite brings back; one that was gone by then does not come back.
- **Limits:** after each edit the oldest ones are deleted beyond `max-history-days` and `max-history-mb`. If the running edit alone exceeds the limit, it stops as incomplete.
- **Another game version:** states are looked up by name. Those of an older data version are upgraded, block entities and entities when they are read; what cannot be upgraded keeps its data as it was. An edit that is redone or undone under a new version gets another Info record, and the version of a record is that of the last Info record before it, so nothing is upgraded twice. Saved clipboards go the same way.
- **Protection:** the player who runs `//undo` or `//redo` is checked like for any other edit. Positions they may not edit are left out before the write and counted for the message. The engine does that for all edits (6.7).

**The name of a world is not the world.** Edits, the list of all edits and `deleted-chunks.json` name a world by a key (`commands/identities.rs`). The first world of an id has the id itself, so all files from before stay right; every other one has `<id>#<uuid>`. `worlds.json` holds for each id the identities it has had and their keys. Everything that is noted passes through `Identities::key`, everything that is read back through `Identities::id`, which knows a key only while its world has an id. When an identity opens under an id that does not know it, `loaded` looks for it under the others and moves its entries there, if no open world has them; the keys stay, so a key can name another id than the one its world has. Nothing else is written, and after a crash before `worlds.json` is saved the next start finds the same again. So an edit of a former world counts as one of a world that is not loaded. `/souledit takeback` swaps two keys and touches no history.

**New ground is another world, too.** SoulWorlds keeps the identity of a world whose ground it makes anew, or brings back from earlier. `souledit/renewed.rs` hears that from the event `soulworlds:world-fields`: the world gets a further key `<id>#<uuid>-<number>`, and the former one notes under which number SoulWorlds keeps that ground, as a deleted world does. When ground with that number is back, its key counts again.

**Deleted chunks** are not in the history: Soulshale keeps them whole in its undo store, and `/restorechunks` asks for them there. `deleted-chunks.json` holds, for each deletion, the chunks and the time. An undo or redo leaves out the chunks deleted after its edit: writing old blocks into new terrain would leave neither.

- **Order:** the record is written before the server deletes, one region at a time, and corrected afterwards. After a crash it names chunks that may still be there; undo leaves out too much then, never too little.
- **A chunk that is back** counts again for the edits from before its deletion, and no longer for those from between the two.
- **Edits:** the engine reserves the chunks of a region, on the owner of the world. Chunks a running or waiting edit needs are not given out; an edit that comes later waits for the reservation to end. A waiting undo asks the records only when its turn comes.
- **Thread:** the calls wait for files and ticks, so they run on a thread of their own, the only one of its kind. It exists only while there is something to do and is not joined at the end: the server answers it that the world is gone.

### 3.4 Old content for other purposes

`OldContent` reads from the file of an edit what was there before, for example as a backup of a region that is emptied. It needs that file alone, neither the index nor the other edits, and changes nothing in it.

- `History::old_content` opens an edit of a list, wherever undo and redo stand, `OldContent::read` any such file. Both check the whole file first; in memory stay the places of the chunks, 24 bytes for each record.
- `each_section` gives the sections of a chunk between two heights, with later corrections, `lay_over` puts them over sections that an operation computes, `removed_entities` gives the entities. Several jobs can call them at once; they share the file only while one reads.
- Sections that were recorded but never written are included, unlike with an undo: what was there is right for them too, and whoever has replaced the region in another way needs it. `is_complete` says whether the edit came to its end.
- `KeepLimits::edits` limits how many files a history keeps. SoulEdit has no such limit.

### 3.5 Rollback by player, place and time

```mermaid
flowchart LR
    ledger["Ledger:<br/>one line for each edit"] -- "player, time, box" --> files["Edit files:<br/>heads of the records"]
    files -- "chunk, height" --> inspect["Inspection:<br/>/tool inspect"]
    files --> rollback["Rollback: a search"] --> op["RolledBack:<br/>an edit like any other"]
```

- **The ledger:** `sessions/edits.log`, one line of 76 bytes for each closed edit of all sessions: id, session, number of its file, time, world, box, how many edits were closed while it ran, CRC. Only appended to, by the job that closes the edit, after the index of the session. The tick does nothing for it, and an edit writes nothing else and waits for nothing. Session and world are hashes: the name of the session comes from its folder, and the info of the file has the id and the world.
- **Not in memory:** a question reads it from the end in the background, 4,096 lines at once, and stops at the time asked for. *Alternative: an index by chunk.* Faster to ask, but each brush click would have to update it; asking is rare.
- **Lost or partial:** the head of the file says whether all edits are in it. If not, or without a file, the first question reads the infos of all edit files, as does `//frb #import`. Lines that are there stay as they are. At its start the plugin adds edits that ended in a crash, and writes the file anew when most lines have no file any more.
- **`Inspection`** goes through the edits whose box holds the block, the newest first. In each file it reads the heads of the records and then one record.
- **`Rollback`** is a search (2.9) that begins once all earlier edits that touch the area are over and closed; later ones wait for it as for every search. It collects the edits that match and all newer ones of others in the area, then ends with the column operation `RolledBack`. A column, because a record holds a chunk.
- **Peeling:** in each chunk `RolledBack` goes through these edits, the newest first, with the world as it is. Where a block with its data and biome is what a meant edit has left, it becomes what was there before, and the next older one is asked. Where it is something else, or what an edit of somebody else has left, the position is settled. So an emptied chest does not fill again, and what others have changed stays.
- **Edits that ran at the same time** may have come first in one chunk and last in another. They are asked together, up to eight rounds, until none gets on.
- **Undone in part, or ended by a crash:** where such an edit does not fit but the block is what was there before it, the older ones are asked. Undone edits are left out by the index of their session, without opening it for writing.
- **Bounds:** 64 files open at once, the ones used last; 64 MiB for the places of the records, beyond that nothing is done and the message says so. A damaged file costs only its own edit.
- **Speed** among 100,000 edits of ten players on an SSD (`benches/ledger.rs`): `/tool inspect` 4 ms, finding the edits for a rollback 10 ms with radius 20 and 63 ms with radius 100 (some 3,000 edits opened), reading the ledger anew 2.2 s. Closing an edit of 125 blocks takes 4.5 ms with the ledger and 4.6 ms without, nearly all of it waiting for the disk.

### 3.6 Paying from the inventory

`prices.rs`, `engine/paying.rs`, `engine/running/paying.rs`, `history/paid.rs`, `souledit/purse.rs`.

```mermaid
flowchart LR
    compute["Compute: a bill per section"] --> count["Change limit"]
    count --> ask["Ask the purse, up to 8 columns"]
    ask --> keep["Unpaid positions become keep"]
    keep --> record["Record"] --> write["Write"]
    write --> close["End: return what was not placed"]
```

- **Where:** after the change limit has been counted and before anything is recorded. There all columns pass in a fixed order, so the same blocks are paid whatever the number of workers. `Edit::payment` holds the `Terms` and a `Purse`, a trait like `Allowed`. An edit without one only carries an empty pointer per column.
- **Asking:** the bills are computed in the background with the blocks. The purse is asked for the sum of up to eight columns and answers how many of each item it has taken. `souledit/purse.rs` does it in one task on the owner of the player, so nobody else reaches into the inventory in between. Meanwhile the columns wait in the window. An item that has run out is not asked for again.
- **Prices** (`Prices`): a table by state, made in the background from the item registry the other way round and the properties that count. It is kept for the settings in force and for those of the last edits that are taken back.
- **At the write** the bill is made again for sections where the comparison of 3.2 finds other blocks. The till then holds what is over, and where something dearer has appeared the position is left alone instead of asking a second time.
- **Never twice:** items are taken before anything is written, and `Till::close` returns what is over exactly once, whatever ended the edit. The adapter keeps each return in a list until the task on the player's owner has handed it over. If that task never runs, the return goes into the session file (`owed`). At the next join it is taken out of the file first and handed over then. A dead player gets nothing, since what they receive is lost with the respawn: the return goes into the session file and is handed over at `PlayerRespawn`.
- **History:** the record `Payment` names the payer, what became of removed blocks (nothing, given, dropped) and the blocks that were free. The record `Moves` notes for each section whether the edit is taken back there. It is written before the world changes and corrected at the end, so an undo that was cancelled goes on exactly where it stopped and pays nothing back twice. Only edits that were paid have these records.
- **Undo** charges what the edit has given and gives back what it has charged, to the one who has paid; **redo** charges at today's prices. Positions where another block of the same item has appeared are left alone, otherwise a turned stair would come back as an item and stay as a block.
- **Contents:** an undo or redo with payment compares neither the data of blocks that the server keeps at a change of state (`StateTable::keeps_data`) nor writes them, so what is in a chest now stays (`Careful` in `history/replay.rs`). Moved entities are brought back as they are now, by their id; those that are gone stay gone.
- **Forbidden blocks** (`engine/allowed.rs`) are taken out in the background, where the new blocks of a column are complete, whatever they come from and before the bill is made. `Edit::forbidden` is empty for whoever may place everything, for an empty list and for an undo; then nothing is looked at.
- **Orders of other plugins** with `player` pay as that player's commands do, unless `pay` is `false` (13.3).
- **Tests** (`history/tests/paying.rs`): items before and after are equal, counting those in blocks, contents and entities, for each end of an edit, for undo and redo in turn, for two edits with one inventory, and for random edits, changes from outside and cancellations.

---

## 4. Data types

### 4.1 Block states

- `StateId` is a `u16`, the server's number for this run. The largest value means "keep". The adapter checks at the start that all states fit.
- `StateTable` is filled once in the background after `enable`: blocks and their first state number from `block_type`, properties from the state's text, collision and full cube from `state_shape`, light it gives from `block_state_info`, light it takes and colour on maps from `block_state_facts`, for all states in one call. The colours for patterns are apart from it, in `BlockColors`: those of the operator's table (`common::state::measured`), else those of maps. `State` reads the table with the settings and hands it to each `Context`; which blocks can stand for a colour is only found when a pattern asks. Tags come from `tag_entries` and are read again on `RESOURCES_RELOADED`, for blocks and biomes: the server keeps its registries and with them all numbers until it stops, so numbers in clipboards, bindings and history stay right. The table is immutable and shared; a reload builds a new one from the old blocks and the new tags, and running edits keep theirs. `Running` holds the current one behind a lock that is taken once per command or click, never by an edit. Until it is ready (target 100 ms **[A]**), commands answer "SoulEdit is starting".
- Text is used in files and messages, numbers never leave the process.

### 4.2 Rotation and mirroring

A rule per property, written by ourselves: `facing`, `axis`, `rotation`, the four sides of fences, `shape` of rails and stairs, `half`, `type` of chests, `hinge`, `orientation`. A state is turned when it is asked for, once per palette entry (60 ns), so no tables from state to state are kept. Compared with the server's own code for all 37,840 states, every turn around y and both mirrors, they agree except where the game leaves a build broken: it does not turn fire and chorus plants, and when mirroring it keeps the side of chests and shelves, the corner of most stairs and the direction of anvils. There ours do what the build needs. The comparison is with `transform_states`, which answers since 0.1.0-beta.40 **[S12]**.

### 4.3 Biomes

Since Minecraft 26.4 the server keeps biomes **per block**. `chunks::write` accepts 64 cells or 4096 blocks per section. A section's biomes are a palette and optional indices, just like its blocks, and mostly a single value.

### 4.4 Clipboard

- Sections as above, on the section grid of the place they were copied from, so that a copy only packs what it reads; "nothing" for blocks outside the copied shape, plus block entities without position. Entities keep the place they were copied from, biomes are optional. `ContentBuilder` takes sections in any order, from a copy as from a file.
- Place and origin are known when the command is accepted, the content is filled once when the copy has run. What refers to it before waits in the queue behind the copy.
- **Immutable and shared.** `//copy` during a running paste creates a new one; the paste keeps the old.
- `//rotate` and `//flip` change only a small transform, which is applied while pasting. Repeating them loses nothing and costs nothing.
- **`//move`, `//stack` and `//revolve` are a copy and pastes in one edit:** they read the region into a clipboard of their own, packed and within the same memory bound, and put it where it belongs. So source and target may overlap in any way, and what is left behind is only taken away where it was copied. *Alternative: read the source with a wide reach.* It needs no second reading, which is 4 % of the cost of writing, but a second implementation of what the clipboard does.
- **Any angle** (`common::slant`): a `Pose` is a `Turn` and, where that is not enough, a `Slant`, the matrix of the exact directions; the `Turn` is then the nearest one, for block states. Turns add up in the matrix. As soon as all its entries are within 10⁻⁹ of a quarter turn the slant is dropped, and the tile for quarter turns runs as if there had never been one.
- **From the target to the source** (`Slanted`): this tile takes for each block of the target section the source its middle lies in, so there are no holes. *Alternative: from the source to the target.* It leaves holes. It adds whole numbers, multiples of 2⁻³², so a block has the same source whichever section it is computed in, and copies a quarter turn apart are the same. Where several blocks have the same source, `Lattice::home` names the one that gets its data.
- What only knows quarter turns, such as the formats of schematics, gets a slanted clipboard straightened (`Straightening`): copied block by block into one that is not turned, in small steps and within `clipboard.memory-mb` and the disk, as a copy.
- A paste rarely meets the section grid. Each target section collects rows from up to eight source sections. A paste reads from a `Tile`, not from the clipboard type; the pattern `#clipboard` uses the same one.
- 1 million mixed blocks: copied in 0.1 to 0.3 s, pasted in 0.6 to 2.7 s on a busy machine **[M]**.
- **On disk:** a section that does not fit into `clipboard.memory-mb` goes to a file of the session (`Vault`, `ClipFile`), compressed on its own with a checksum, and is read back when a paste needs it; the last 128 read stay. Sections in memory are pasted from there, whatever lies on disk. *Alternative: all in files, the memory as a cache over them.* It would cost every copy a write before it can be pasted.
- **After a restart:** a few seconds after a copy its remaining sections are appended to that file, then the names of all states and biomes and an index (`Storing`). `session.json` names the file only once it is whole; the one before is deleted after that. A clipboard from an earlier run stays on disk and is read section by section (`Opening` reads only the index). A player who has left costs no memory.
- Saving works in steps of a millisecond or two like the schematics; when the plugin stops, it goes on where it was, without a pause.
- What `//move`, `//stack` and `//revolve` put on disk lies in `plugins/souledit/temp/copies/`. A file nobody uses any more is deleted in the background, what a crash leaves with the next start.
- **Several clipboards** (`Clipboards`): the first one is a clipboard like any other, the rest come from schematics. `session.clipboard()` gives the first, so nothing that needs one certain clipboard knows of the others. Its blocks are always there: `/schem loadall` reads them at once, `/schem unload` those of the next one before it takes the first out, and after a restart they come from the disk as always. `Clipboards::pick` gives the one for a paste by random bits; only `//paste`, `//place` and `/brush clipboard` call it. A brush keeps the list it was bound with.
- **Reading late** (`FromFile`): of the others only the outline of the file is read (4.5), at most 32 KiB at a time, which gives place and size and refuses wrong and too large files. The operation of the paste is wrapped (`once_filled`): it begins with the steps that read the file, as those of a search, and goes on with the paste. So it is one edit with one undo, `//cancel` ends it, and later edits of the session wait. Length and time of change of the file have to be those of `loadall`.
- **Memory of the others:** blocks from files count in `clipboard.memory-mb`. Before something new is read or copied, those that nobody uses go until half of it is free, the longest unused first; they are read again when they are needed. `session.json` stores their names, places and turns under `more-clipboards`; a file without that is one clipboard.

### 4.5 Schematics

A format is a reader and a writer over a stream, with the clipboard's sections as source or target: nothing has to be unpacked as a whole. Every length from a file is checked against the limits before memory is reserved, also after unpacking.

- **Two passes.** The first keeps only the small values of a file, its *outline*: a format recognises its files from it and finds sizes, version and palettes wherever they stand, since the order of values in a file is free. The second reads the content. A palette that comes behind its blocks costs nothing extra: sections hold the file's own numbers until they are packed.
- **Files with several regions** (`.litematic`): the outline gives box and length of the palette of each, so all numbers get a range of their own before the first block comes. Each region fills its box in the common one (`Rows`); where it lies over an earlier one, its air leaves what is there.
- **Steps.** Loading and saving are state machines whose steps take a millisecond or less (at most 32 KiB unpacked or 32 sections). The commands hand them on as a `Task`; the plugin works through it in the background in slices of 20 ms, WASM 2 ms, and edits go first. A command whose edit needs a file, such as `//image`, hands on with `Call::later` what follows: the edit is ordered when the file is read, with the settings and limits of that moment.
- **Memory:** below 0.5 MiB while saving; while loading the clipboard itself, counted in the memory of all clipboards, and as little beside it. No file is read beyond 8 GiB unpacked.
- **10 million mixed blocks**, a file of 3.6 MB: saved in 0.2 s (0.2 to 0.5), loaded in 0.5 s (0.3 to 0.5); WASM 0.4 s (0.3 to 0.4) and 0.5 s (0.4 to 0.6). The world's thread worked at most 4 ms in any tick meanwhile, and no tick was longer than without it. The process grew by at most 19 MiB while loading, the new clipboard included **[M]**.
- **Files:** a new one is written beside its place, synced and then renamed. Who has saved which file stands in `owners.json` of the same folder, read only when somebody saves, moves or deletes.

The version of the data decides about upgrading: the same one loads directly, older ones go through the trait `Upgrade` of the core, which the world crate implements with the server's `DataVersion`. States and biomes are upgraded once per name in the palette. Block entities and entities are read first and then upgraded side by side: a queue hands them out in batches, at most 512 are on the way, helpers run as work that is not urgent, and a budget of bytes (1 % of `upgrade-memory-mb`, since a record takes up to 100 times its size) bounds the memory. Native helpers are background tasks; the WASM build upgrades in the job that loads.

**Blocks that are numbers** (`.schematic`) are read into up to three grids: kinds, data values and, if there are any, the higher bits. Then stacks of 16 × 16 blocks, up to 256 high along the sections of the clipboard, go to the server as chunks of 1.12.2, through the same queue, at most 8 on the way, each with up to 0.7 MiB. Of the block entities only the fields that say what a block is go along; their data is upgraded afterwards like any other, each record by the version its type tells (`upgrade/ancient.rs`, also for chunks of backups from before 1.9). There is no question for the version of `soulshale.data`: a server that does not take data so old refuses it, and what is refused is counted. Leaves and chests need what is beside them, so a stack that has some brings the logs, leaves and chests up to 6 blocks around it. The numbers of a row of stacks are dropped once the next row but one begins, so the blocks are never there twice as a whole. `query`, `type` and `data` in expressions use a table of old numbers that we have derived ourselves from public documentation.

---

## 5. Native and WASM

Both come from the same crates. The seam is one file of `soulkit-server`, `target.rs`; values of our own that differ come from its `by_target`:

| | native | WASM |
|---|---|---|
| Background jobs | `scheduler::run_async`, several at once; Soulshale provides as many plugin threads as it has workers | one job at a time from the same queue; every 2 ms the server gets a turn |
| Workers | half of the cores, 1 to 8 (`engine.workers`) | constant 1 |
| Piece of a job | the whole job | a section, a step of a search, a tree; where every block runs a formula, as many blocks as take 0.25 to 2 ms, 16 at first |
| Reserved worker for brushes | from two workers on | no; brush jobs go first in the queue |
| Plugin threading | `concurrent` | one instance for all worlds |
| Defaults | 256 MiB for edits, 64 for clipboards, 64 chunk requests | 32 and 16 MiB of 128 MiB requested, 16 requests |

- **Why the native build pays nothing:** the engine is generic over the executor and the pieces are constants, so the compiler sees one concrete case. There is no trait object, no check at run time and no shared limit. On native a job runs through without looking at a clock.
- **Why WASM needs small pieces:** a WASM instance runs one call at a time. While a background job runs, the world's callback waits, and the layer stops a plugin whose callback takes 50 ms or whose background call takes 10 s. A piece must therefore be short and always end; a formula may take 100,000 steps per block, hence 16 blocks at first.
- **How a job is cut:** the engine gives long jobs to `Executor::run_pieces`: computing, searching and recording. Such a job is a `Job` that does one piece per call and keeps its place in between. `Executor::PIECE` says how much that is. `Background` of SoulKit goes on for 2 ms, puts what is left back to the front of its queue and starts a new task, so brushes also go between the pieces of a bulk job. Short jobs, such as packing a chunk, stay whole.
- **What an operation does for that:** mostly nothing, a section is short enough. One that runs a formula for each block says `has_parts` and computes a part of a section (`compute_part`); a search answers `Again` when it wants to go on with the chunks it has; an operation on whole columns does long preparations bit by bit in `prepare`, as the placements do with one thing at a time.
- **Nobody waits for a worker that cannot run.** While a call into the plugin runs, no job does. So whoever needs one within a call does waiting jobs itself, urgent ones first (`Executor::help`, nothing on native): the slice for a brush, for which it has time in the tick, and `disable` for its last records. A brush thus often appears in the tick of the click.
- **One instance, not one per world:** with one instance per world, selection, clipboard and queue of a player would exist several times and would have to be exchanged through files. The price is that worlds wait for each other for the length of a slice.
- **What stays long:** a chunk of an operation on whole columns (`//smooth`, `//fall`) is one piece, about 3 ms. A section is one piece too for a formula in the mask of a command that only reads, such as `//count`, and for formulas that share memory (`gmegabuf`), which have to see the blocks in order. With a formula of thousands of steps these hold the ticks up for as long, but end far below the 10 s of the layer.
- **What the layer adds (S18):** up to 0.1.4 it called the plugin once more for each ended task, and that call and the background work overtook the ticks: with a formula with loops p95 was 42 to 384 ms, at most 592 ms. The layer after it lets ticks go first and frees ended tasks when the plugin does not run. A formula with 200 steps of a loop for each of 524,288 places, six times on a machine with a load of 50 to 100: p95 8 to 15 ms, once 52 ms, at most 224 ms; the native build beside it had one tick of 206 ms while idle **[M]**. With layers 0.1.5 and 40aad38 on 2026-12-26, 20 and 200 steps, 16 edits at a load of 16 to 22: p95 4 to 14 ms, the longest tick 27 ms, but for one of 247 ms in which the thread did not work **[M]**. Waits of 250 ms and more count towards the 15 s after which the layer stops a plugin that keeps the server waiting.
- **Work that waits for ticks** (`/delchunks`, `/restorechunks`) has a thread of its own on native. In the sandbox it would keep the plugin from everything else, and the server refuses calls that wait. So it is written once, as `async`: on native every step waits by itself and the thread runs to the end in one go; as WASM it stops at each question to a tick or to the server (`Answer` of `souledit-world`), and the answer has it go on in the background. It reads 16 chunks at a time.
- **The web is there on native only.** Threads, sockets and TLS do not exist in the sandbox, and the WASM package should not carry the code for them. `crates/souledit/Cargo.toml` therefore names `souledit-web` for native and `souledit-no-web` for WASM. Both are the library `souledit_web` with one function, so no line of code asks for the target.
- **Behaviour** is the same, checked by running the same tests against both builds (9.1).
- **Differences the user sees:** speed, smaller defaults, the shared 1 GiB for history and schematics, and that block entities with commands need the operator's grant `commands.run`. If it is missing, Soulshale refuses the whole write; the engine then drops these block entities and says so. `.schematic` files and backups from before 1.13 need `data.upgrade`; without it the file is not loaded and the chunks stay as they are, and the message names the grant. Deleting chunks needs `trim.delete` and `trim.manage`, the generator `worldgen.areas`, the backups of the server `backups.read`: `snapshot` of the core reads them through the trait `Backups`, which `souledit-world` implements, and from there on they are a source like the folders and archives. `[optional-permissions]` in `package/wasm-plugin.toml` lists them all with what they are for, and `grants` of `soulkit-server` tells the console at the start what is missing.
- **Packages:** one `.soul` with a library per platform; the `.wasm` separately. Only one of the two may be installed; the documentation says so.

**Versions:** SDK and WASM guest must name the same Soulshale commit; `scripts/lint.py` compares them. Work package 4 starts with `a609e2e`, against which the guest 0.1.2 is built, so that both formats build from the first day. The engine needs whole replacement of block entities (`soulshale.chunks` 1.5), which came with beta.37, and the wrapper **[S1]**. 6a therefore moves to a newer commit; the WASM build follows as soon as there is a guest for it **[S4]**. Since 2026-12-24 both build on Soulshale's `dev` at `7a8447e8f`, with the guest of layer 0.1.4: older servers do not load the plugin. `scripts/server.py` names that commit in `NEEDS` and takes the newest `dev` build that has it.

**Decision against** a common executor behind a trait object, against `async` (a runtime in both builds, and every engine function would change its form) and against two engines (twice the bugs).

---

## 6. Commands, sessions, permissions, configuration, texts, other plugins

### 6.1 Commands

- Each command is a constant description: names, arguments, flags, permission, sender, priority class, handler. Parser, usage, `//help`, suggestions, permission nodes and the reference in the documentation are generated from it, by SoulKit.
- The server's command tree only knows the name and one argument "rest of the line". Our own parser handles quotes, brackets, flags and positions for error marks.
- Handlers get a snapshot of session and sender and return an `Outcome`.
- Suggestions are answered off the tick, from the event `TabComplete`, which also knows where a text belongs. They only read the session and the tables. The WASM build answers from the command tree, on the tick, because an admin has to allow a WASM plugin the event first.
- Names that start with `/` work for players and the console, suggestions included.
- The server skips a name another plugin has. From `enable` on we only answer for the names we were given.

### 6.2 Sessions

A session is a value behind one lock per player. The lock is held only to copy something out or in, never during a call into the server and never while an edit is computed. It is saved in the background 5 seconds after a change, all changed ones at once, and when the player leaves.

### 6.3 Permissions and limits

- One node per command, registered with the default "operators". Checked when the command runs, for brushes at every click.
- `souledit.*` and similar wildcards are left to the permission plugin. Soulshale asks the provider for the exact node and does not expand wildcards itself. Expanding them ourselves would be unsafe: the server only answers yes or no, so "explicitly denied" and "not mentioned" look the same, and a wildcard would override a denial.
- `souledit.preset.builder` is a set of SoulKit's `PermissionSets`, granted as one list for each player in the background, a tick after something has changed. `permissions.off` holds for it too. The server answers from grants before it asks the permission plugin, so only nodes that nobody has set go into the list. Our own grant would hide a later denial, so asking leaves it out (`permission_states` with `WITHOUT_OWN_GRANTS`). If the list is another one, the new grant comes before the old one ends, so nobody is without their permissions in between; only on a change of world, or when asking fails, it ends at once. Grants fire `PERMISSIONS_CHANGED` with their nodes, ours too: a change of just the nodes we have given last is passed over, any other one that names the preset or a node of it counts, since the grant of another plugin can end. Nodes of other editors are not accepted; a table in the documentation helps with changing over.
- Limits are a table: name, default, what it counts. Groups come from the configuration; the best value of a player's groups counts, that of `limits.default` only without a group. A `Call` asks for the groups once, when a limit is first needed; the engine only gets numbers. Everybody else may change 10 million blocks per edit.

### 6.4 Configuration

`config.toml` is read once into typed settings with checks and defaults, and has a `config-version`. A wrong value names key and line. `/souledit reload` replaces the settings as a whole, or keeps the old ones if anything is wrong. Running edits keep theirs. Settings of a new version are added to the file at the start (SoulKit). What names blocks is compared with the server at the start and at each reload.

### 6.5 Texts

- Keys in code without the plugin's name (`general.version`), texts in `lang/<area>/en_us.json`, in English only. The package script merges the areas into one file, so that tickets do not collide in one large file.
- Soulshale renders a plugin's keys in the language of each player. Admins override single texts or add a language in `plugins/souledit/lang/<locale>.json`. The console is no player, so its texts are filled in by us.
- Errors of parsers carry a position; the message shows the input with the place marked.
- **Colours:** a message names its kind with a `Tone` of SoulKit, never a colour. `commands/colors.rs` makes the section `[colors]` with SoulKit's `color_settings!` and has the defaults of former versions; `Shared::read_texts` hands the palette and the name in front over at the start and at a reload. Which kind has which colour is in section 2.10 of the specification.

### 6.6 Placeholders

Both directions go through Soulshale's `services`, without a dependency on any plugin:

- **Offer:** namespace `souledit`, one line per value in `souledit-commands::placeholder`; the module `exchange` of the plugin crate connects them to the server, and the reference lists them. A provider may be called from any thread and must not wait. So the values come from what is there anyway: the session, the limits, and for running edits the `Board`, on which each world writes once per tick without ever waiting. An edit notes one number when it is over. The size of a selection is kept until it changes; large round ones are counted in the background, and their volume is empty until then.
- **Resolve:** SoulKit's `Texts` does it, only in texts an admin has changed, once per message and never per block. `%` marks arguments there, so placeholders stand in braces, `{luckperms_prefix}`. When the texts are read, each becomes an argument behind those of the message, and its value is sent as that. So neither what a player has typed nor a value is ever searched for placeholders, and texts without any go the usual way.

### 6.7 Protection plugins and SoulGuard

SoulEdit asks Soulshale's standard contract for protection, not SoulGuard directly. SoulGuard registers there like any other protection plugin.

| Stage | Question | Cost |
|---|---|---|
| No provider | none | nothing |
| Nothing changes in a section | none | nothing |
| Every section with changes | `may_area` "edit", in the background, for the smallest box around the changes | about 7,000 instructions per section with SoulPlots, 2 µs |
| The answer is mixed | the same with a mask of the refused blocks | at the borders of what is protected only |
| An entity to be removed | also `may` "damage" | per entity |

**Per section, not once for the whole selection:** a plugin without an answer for boxes is asked block by block, and without a mask Soulshale does that only up to 4,096 blocks. The box holds little more than what changes, so such a plugin is asked about as often as before. And what is protected while a long edit runs counts from the next section on. **Also a single block is asked for as a box:** plugins may refuse to tools what they permit with hands, and only `may_area` tells them that a tool asks.

The engine asks, not the commands: an edit carries an `engine::Allowed`, which the jobs of stage 4 ask after comparing with the old blocks, so only about positions that would change. What it refuses is left out before recording and writing and counted in the summary. `Server::allowed` in the adapter gives it to every edit, brush, undo and redo; `protection.region-restrictions = false`, `souledit.bypass.regions` or `//wea` leaves it away.

**Telling others:** Soulshale is to report every bulk write as an event, with player, edit id and command **[S2]**. Each edit therefore has a UUID that is also stored in the history, and all writes go through one function in `world`, which attaches this information.

### 6.8 Selection outline

Our own display with client-only entities (`client::fake_spawn`, block displays): thin bars along the edges and marked points.

- `souledit-commands/src/outline.rs` turns a selection into at most 400 marks (`MAX_MARKS`), cut around the 32-block cell the player is in, so walking changes them only now and then.
- `souledit/src/outline.rs` runs one background task per player who has it switched on and looks every two ticks. Unless the selection, the world, the cell or the view distance changed, it does nothing more. Otherwise it only sends the marks that differ. Without such a player no task exists.

**The client mod WorldEdit CUI** draws selections by itself. It is told them over its plugin channel, `worldedit:cui`, in the lines of text of its [public description](https://wikivg.booky.dev/User:Pokechu22/WorldEditCUI): `s|cuboid` begins a selection, then come points `p|…`, `e|…` for ellipsoids, `cyl|…` and `mm|…` for cylinders, `p2|…` for polygons, `poly|…` for the triangles of a `convex`.

- **Greeting:** the client begins with `v|<version>`. Round shapes need version 1, `convex` 3; an older mod gets the box. The mod 26.4+01, watched on a test server with Minecraft 26.4.1, greets with `v|4` as soon as it joins and draws all shapes. The description still has the name of the channel from before Minecraft 1.13.
- **`outline::told`** turns a selection into the lines, `Hull::faces` gives the triangles. **`souledit/src/cui.rs`** keeps the players who have greeted and sends them the lines after a command, a click, a background task or a change of world, unless world and version of the selection are the same as last time. It does so off the tick, since some volumes take a while to count.
- **Players without the mod** cost one look into an empty map per command. They are sent nothing, not even that we listen on the channel: only a client whose mods name it (`minecraft:register`) is told that.
- **Untrusted:** of what a client sends only `v|` and a number, at most 16 bytes, has an effect; the rest is dropped without a line in the log. The same greeting within a second is not answered again.
- **WASM** needs no grant of the operator for it.

---

## 7. Growing: how something new is added

SoulEdit is meant to become very extensive. The rule: **something new is one new file plus one line in the list of its own area.** No engine change, no central list.

### 7.1 Recipes

| New | File | One line in | Provides |
|---|---|---|---|
| Command | `commands/<area>/<name>.rs` | that area's `mod.rs` | description with the handler, built with `Command::with` |
| Brush | `commands/brush/<name>.rs` | `brush/mod.rs` | arguments, which settings it accepts, function from a click to an `Operation` |
| Tool | `commands/tool/<name>.rs` | `tool/mod.rs` | left and right click |
| Named pattern | `core/pattern/named/<name>.rs` | `named/mod.rs` | arguments, "fill this set in this section" |
| Named mask | `core/mask/named/<name>.rs` | `named/mod.rs` | arguments, reach, "which of these match" |
| Shape | `core/common/shape/<name>.rs` | `shape/mod.rs` | box, blocks of a section; for selections also what the clicks do |
| Transform | `core/transform/named/<name>.rs` | `transform/named/mod.rs` | name, arguments, where a box lands and comes from, how a chunk is gathered |
| Schematic format | `core/format/<name>.rs` | `format/mod.rs` | recognising, reading, optionally writing |
| Limit | | the table in `commands/limits.rs` | name, default, what it counts |
| Operation | `core/op/<name>.rs` | none, used by its command | one of the four drivers, reach |

The line is a small macro that declares the module and adds it to the list, for example `area! { set, replace, walls }`. Texts go into `lang/<area>/`.

**A command** is `Command::with(names, permission, |given, call| …)`, then what differs from the default: `.within(&GROUP)`, `.text("region.walls")`, `.takes(Input::PARAMS)`, `.player()`, `.familiar(names)`. Its arguments are a structure of `arguments! { struct Input for SoulEdit { … } }`. There is no other form.

**The tone of its messages:** a result has none: its text is grey and what is put into it white. Everything returned as an error becomes red up to its first full stop by itself; what is only told, but went wrong, gets `Tone::Error`. Titles are `.heading()`, names to click `Tone::Accent`, a whole sentence put into another one `Tone::Quiet`. What can be typed stands between backticks in the language file. Lists in pages come from `page`, which does this for the title and the pages, and `Message::dotted` puts ` · ` between parts of a line.

### 7.2 What comes for free

- **From the description:** help with usage, suggestions for every argument type, error messages with position, the permission node, the entry in the generated reference, `/patterns`, `/masks` and `/transforms`.
- **From the engine:** background work, budget, history, undo, cancel, progress, limits, protection.
- **From the registry tests**, which run over all lists: names and aliases are unique, the permission follows the scheme, every text exists and is used, the example in the description parses, every argument has suggestions.
- **From the general checks** for masks, patterns and shapes: a section evaluated as a whole gives the same as in two arbitrary halves; the result does not depend on the order of sections; it never reads beyond the declared reach. For shapes `Full` and `Empty` are checked against single blocks.

So the author writes the logic and the tests of its meaning.

**Cost per block: none.** Lists are searched when a command is parsed. Dispatch happens per edit or per section (2.3).

**Decision: explicit lists, no automatic registration by the linker.** Crates for this rely on linker features that behave differently per platform and in WASM. The one line in a list of the same folder is no burden.

### 7.3 What comes after the first version, and where it fits

In the long run SoulEdit is to replace other editors completely. Section 21 of the specification lists what is missing, with the behaviour of each entry. None of it needs a rebuild. Shared between what is built at the same time are only the lists (one line per addition), `lang/`, `docs/reference.md`, which is written by a test, and `settings.rs`.

Restoring from backups is built, as a column operation whose new content comes from a file; the engine needed no change for it. Beside it stands the interface for other plugins (13). Loading from the web is a download into a file without a name, then the way of a file on the disk: formats know no files, only streams.

**Files from the web** (`web` of `souledit-commands`, and `souledit-web`):
- **One way for all commands:** an argument whose kind is `OrWeb` answers an `Origin`, a name here or an address. `Incoming::new` checks permission, server and the number of transfers. The task that would read the file says with `Task::waits` that something has to be fetched first, `Task::wait` fetches it, and `step` goes on with an open file. A new command that takes addresses needs only these.
- **Patterns** (`#fullcopy`) are read in the middle of a command. `Call::stamped` makes the edit as always and notes which builds are missing; `Call::once_fetched` then puts a task before the finished edit that fetches them (`Fetching`). Brushes take the notes themselves and hand them to `Loading`. An edit without an address only looks at an empty list.
- **A thread for each transfer,** at most `web.max-transfers` and gone afterwards. The jobs in the background take a millisecond a step and share their threads with the edits; whoever waits for a server would hold them up. If there is no thread, the task goes on without the file and says so.
- **Who checks what:** `souledit-commands` decides about the text of an address and the servers, without a network and in all tests. `souledit-web` decides about the addresses a name leads to, in the resolver that the connection takes them from, so nothing can lie between check and use. It holds nothing between two transfers.
- **The end from outside** (`Stop`) closes the socket, so nobody waits for a server that says nothing. `disable` does that for all.
- **Why `ureq`:** it waits on its thread instead of bringing an async runtime along, takes a resolver of our own, can be ended from another thread, and is under MIT or Apache-2.0. TLS comes from `rustls` with `ring`, which builds for all our systems with a C compiler alone. The authorities come from the system, so that none grow old in the plugin.

### 7.4 An interface for other plugins

**Selections, now.** Another plugin on the server, such as SoulGuard, reads and sets the selection of a player at once, on its own thread. Texts carry it (specification 6.3), not a table of functions: that works in the WASM build too, needs no `unsafe` on either side and no common version of a structure, and a text takes some microseconds once per typed command.

- **Reading:** the placeholders `souledit_selection` and `souledit_world`. They read the session and make nothing for players who have none.
- **Setting:** the event `souledit:select`. Its handler sets the selection, starts the outline and the saving as a command does, and marks the event as cancelled, which here means "done".
- **All kinds, and hearing of changes:** the functions and the event of 13.2, since version 1.1 of the interface.
- **Where:** `soulkit::selection` reads and writes the texts, for both sides. `souledit-commands::exchange` translates them from and to a `Selection`, the module `exchange` of the plugin crate connects that to the server. Without a question nothing runs.

**Edits, now; clipboards, patterns, masks and brushes, later.** Section 13: functions that native, WASM and Java plugins call through the server, later whole sections for patterns and masks. What there is stands in the [reference for authors](api.md).

---

## 8. Dependencies on Soulshale

No workarounds on our side: a command that waits is not registered.

| | What | Waits for it | State | Until then |
|---|---|---|---|---|
| **S2** | event for bulk edits, `write_as`, `capture_read` | logging, SoulGuard | reported to Soulshale | no reports |
| **S3** | **Fast bulk write:** swap whole sections, send a section or chunk as a whole | our performance goal for huge edits | there: in beta 40 | - |
| **S4** | WASM layer 0.1.4 released | the WASM build | there: released, and 0.1.0-beta.39 installs it | - |
| **S15** | Run the updates of blocks that are there already | neighbour updates (`//perf neighbors on`, `//update`) | there: `soulshale.chunks` 1.9, `update_blocks`, since 0.1.0-beta.40 | none |
| **S18** | WASM layer: free ended tasks without waiting for the plugin, and let ticks go before background work | ticks of the WASM build while an edit computes a lot | there: in layer 0.1.5 (5) | - |
| **S19** | `registry_tags` and `tag_entries` answer with the tags of reloaded data packs, not with those of the start | new tags without a restart (4.1) | there: since 0.1.0-beta.40 | - |
| **S20** | Which blocks an item would change at a place, as a list, without changing them | action `item` of `/brush paint` and `/brush apply` | refused: the game logic of many items a second time, without a world | left out for good |
| **S21** | How much light a block state takes (0 to 15), and the colour of its map colour | mask `#opacity`, colours of patterns | there: `soulshale.data` 1.11, `block_state_facts`, since 0.1.0-beta.40 | - |
| **S22** | Compute the light of chunks anew | `//fixlighting` (2.13) | there: `soulshale.chunks` 1.19, `relight_chunks`, since 0.1.0-beta.42, in the WASM layer since 0.1.7 | - |
| **S23** | `PLUGIN_DISABLE` also for plugins that a layer runs (WASM, Java) | clipboards and history of plugins that were switched off (13.2) | **new** | they stay until `api.clipboard-minutes` is over, the history stays open |
| **S6** | Generate a chunk apart from the world | `//regen` | there since 0.1.0-beta.41, in the WASM layer since 0.1.6 | - |
| **S7** | Plan any feature or structure as a list of blocks | `//feature`, `//structure`, feature brush | there since 0.1.0-beta.41, in the WASM layer since 0.1.6 | - |
| **S8** | Upgrade block states, block entities and entities of older versions | older schematics, history after an update | there with 0.1.0-beta.39, whole chunks, and data of blocks and entities from 1.9 on (`soulshale.data` 1.12), since 0.1.0-beta.40 | none; older data is left out and counted |
| **S9** | Many permissions given at once, and what they are set to without the asking plugin's own grants | `souledit.preset.builder` | there: `soulshale.commands` 1.15, `grant_many` and `permission_states`, since 0.1.0-beta.40 | - |
| **S10** | Delete chosen chunks | `/delchunks` | there: `soulshale.trim` 1.1, `remove_chosen`, with 0.1.0-beta.39; without waiting, for the WASM build, 1.3 with 0.1.0-beta.42 and layer 0.1.7. The places that stay: `begin_places`, 1.4 after 0.1.0-beta.44 and layer 0.1.8, for both builds. It names the places near a rectangle of chunks, at most 65,536, so a rectangle with more is asked for in halves, down to 32 by 32 chunks, which never have as many. It also counts the files of players that it cannot read, which `places` does not | nothing is deleted if the places are not known |
| **S11** | Command names with `/` and symbols; click in the air for all items; biomes shown without rejoining | all commands; brushes | tried, all work **[M]**, the off hand too | - |
| **S12** | `transform_states` answers | nothing, checks our rules | there: since 0.1.0-beta.40 | own rules for good, compared with it for all states (4.2) |
| **S13** | `plan_feature` for many trees on one area | speed of forests | **new** | a call per tree with a limited height |

**Gaps with use case:**

- **S13:** `plan_feature` copies an area of 48 × 48 × height blocks and builds nine chunks anew for every single tree. A forest has hundreds of trees on the same area. Useful: a list of origins and seeds per call.

**Observations worth reporting:** capturing a template of 64³ blocks takes 56 ms and placing it 62 to 162 ms, each in one call that cannot be split **[M]**. A reported error concerns us as well: captures with old block entities.

---

## 9. Tests, benchmarks, performance targets

### 9.1 What is tested where

| Level | What | How |
|---|---|---|
| Core without a server | shapes, masks, patterns, expressions, operations, formats, NBT | unit tests with cases from the specification; random tests against a slow, obviously correct version block by block |
| Engine without a server | window, order, budget, locks, cancel, limits, memory bound | `sim`: a world in memory with adjustable costs, a clock under our control, and changes from outside at chosen moments. Results must be equal for 1 and 8 workers and for native and WASM pieces. |
| History | crash safety | cut the file after every byte and record; undo must restore the world or refuse, never panic |
| Input from outside | command lines, schematics, NBT, history files | random and damaged input; no panic, no memory beyond the limit |
| Commands without a server | every command: handler, errors, texts | tables of line and expected outcome |
| On a real server | adapter, clicks, permissions, texts, sessions after restart, unloaded chunks, stop during an edit, two worlds | a script starts Soulshale in a temporary folder; console commands and bots (`soulshale-bots`) act, results are read from the world |
| Interface for other plugins | functions, orders, history, limits, protection, plugins that go, stop during an edit | `scripts/interface.py`: SoulEdit and `examples/arena`, each native and WASM, and with `JAVA_HOME` a plugin in Java |
| Both formats | the same server tests with `.soul` and `.wasm` | |

The quick check runs the first five in the affected crates. Server tests and benchmarks run before a release and by hand.

### 9.2 Performance targets

Reference: the machine of the measurements, empty flat or normal world, 20 ticks per second, default settings. Targets on CPU time and memory are binding; wall times need a quiet machine.

**What holds today** was measured on 2026-12-26 at commit d8bd3bf (WASM and memory with the faster reading of patterns on top, which these edits do not feel), a Ryzen 9 5950X shared with other work, with a build of Soulshale's `dev` (2b49b4b63) and layer 40aad38: medians with the lowest and highest in brackets, of six native runs for T1, T3, T4 and T6, five for T2 and T5, three as WASM, in turns with SoulEdit's `main` on Soulshale 0.1.0-beta.40, at a load of 8 to 40. **Times under such a load say what is reached here at least; they neither meet nor miss a target.** Memory and counted instructions hold. The server is a build without link-time optimization, so a release does the same work with fewer instructions. T7c, T8, T9 and stone on grass are from 2026-12-23, Soulshale 0.1.0-beta.37.

| | Target now | Derivation | With S3 |
|---|---|---|---|
| T1 `//set stone`, 10 million blocks, loaded chunks | goal: 5 s. What holds today: 0.75 s (0.7 to 1.6), with changing light 0.75 s (0.6 to 1.3); beta 40 0.8 s for both. Before whole sections were swapped it took 3.8 and 4.8 s, and stone on grass 4.0 s **[M]** | 2 million blocks cost 0.66 billion instructions, of which SoulEdit's own are 4 million **[M]** | 1.5 s **[A]**: is there |
| T2 the same with 100 million | goal: 45 s. What holds today: 7.9 s (6.1 to 12), with changing light 5.6 s (4.9 to 7.1); beta 40 6.3 s (6.0 to 8.8) and 5.4 s (5.0 to 7.2). It was 35 s (34 to 57) and 66 s **[M]** | ten times T1 | 12 s **[A]**: is there |
| T3 tick time during T1 and T2 | goal: average at most 14 ms more, p95 below 40 ms, no tick above 50 ms because of us. What holds today: 10 to 13 ms more, p95 16 to 24 ms (13 to 57); the world's thread worked at most 22 ms in one tick. The longest tick took 92 ms, where the thread did not work **[M]** | 8 ms plus the follow-up of the write | same |
| **T4 brush up to 30,000 blocks, nothing else running** | goal: visible after at most 2 ticks. **What holds today: p95 2 ticks, at most 2, in some runs one click with 3**; radius 15: median 82 ms, p95 105 ms (104 to 107), at most 120 ms. **WASM: p95 1 tick, at most 2**; median 31 ms, p95 55 ms, at most 70 ms **[M]** | section 2.5 | same |
| **T5 the same brush while T2 runs** | goal: p95 at most 2 ticks, p99 at most 3. **What holds today next to the huge edit: p95 and p99 2 ticks**; median 52 ms, p95 96 ms (69 to 119), at most 127 ms. **At its front at the same time: p95 2 ticks, p99 2 (2 to 3)**; median 50 ms, p95 113 ms (86 to 123), at most 138 ms. **WASM: p95 and p99 2 ticks in both places**; median 45 and 47 ms, p95 72 ms (66 to 91), at most 95 and 113 ms **[M]**. Four players at the front of 20 million blocks, on beta 37: p95 2 ticks, p99 3 **[M]** | brushes first, reserved worker, no waiting where they meet (2.6). Before that a brush at the front waited for the huge edit: p95 1.8 s, at most 2.9 s **[M]** | same |
| T6 `//undo` of T1 | goal: 5 s, as T1. What holds today: 0.55 s (0.5 to 1.2); of T2 5.2 s (4.3 to 6.8). It was 3.3 and 36 s **[M]** | no compute | |
| T7 to T7c come second: they may not cost speed in T1 to T6 | | | |
| **T7 peak memory of the server process** during T1, above the value before | goal: at most 64 MiB **[A]**. What holds today: 4 MiB (2 to 15) as long as no light changes; **missed with changing light: 100 MiB (44 to 126, nine runs)**, WASM 98 MiB (83 to 122). Seconds later the process holds less than before the edit, so nothing stays **[M]** | the buffers and the chunks being worked on. The rest is the light the server computes after the write: the same edit without it needs 4 MiB. Beta 40, which has the smaller records per section already, needs as much: 97 MiB (64 to 121) | |
| **T7b the same during T2, and T2 in unloaded chunks** | goal: at most 128 MiB **[A]**, and not more for 200 million. What holds today in loaded chunks: 8 MiB (3 to 12) as long as no light changes; **with changing light just at the goal: 128 MiB (43 to 142, eight runs)**, WASM 125 MiB (98 to 139); it was 1.5 GiB (0.2 to 2.3) **[M]** | our own part is bounded and does not grow with the edit, and now the server's hardly does either. Unloaded chunks: 39 MiB for 100 and 45 MiB for 200 million, WASM 31 and 37 MiB **[M]** | |
| T7c memory of the plugin without work | goal: at most 8 MiB, plus 16 KiB per player online **[A]**. What holds today: 3 MiB (-2 to 4); two servers alike differ by up to 10 MiB **[M]** | 2.9 | |
| T7d allocations in the core per section, after warm-up | 0 for block operations | reused buffers | 0 |
| T8 without work | goal: no task per tick, no event handler that allocates. What holds today: no call in 200 ticks with a player who stands still **[M]** | | |
| T9 network, 10 million blocks | recorded, no target. What a player in the middle gets today: 0.02 bytes per block with changing light, 0.01 without, 0.08 for a mix of two blocks **[M]** | 2.2 bytes per block and player compressed; 5 to 8 KiB per chunk, 0.1 bytes per block, when whole chunks change, since those are sent once (2.4) **[M]** | the same |
| T10 WASM | goal: half of the native speed, no callback above 25 ms. What holds today: T1 1.3 s (1.2 to 1.3), with changing light 1.2 s; T2 9.9 s (9.6 to 12.6), with changing light 12.5 s (8.6 to 12.5); T4 and T5 above. A million blocks, on beta 37: `//move` 1.0 s, `//stack` 0.9 s, `//hollow` and `//deform` 1.0 s, `//drain` 0.9 s, native 0.5 to 0.9 s. No callback took longer than 25 ms in any command tried; the world's thread rarely worked more than 12 ms in a tick. With formulas that compute a lot see S18 in section 5 **[M]** | code at 60 to 80 % of native | |

**The core since SoulKit, in counted instructions** (callgrind, one round of each benchmark, before the switch at 467e2d1, at `main` 3baa642 and at d8bd3bf): the 81 benchmarks that existed before have a median ratio of 1.00. `pattern/kind`, 25 to 36 % slower by the clock at the time, needs 0.3 % more, `history` 0.1 % more at most: that was not work. More work is left in `pattern/linear` (14 %) and `linear3d` (7 %), which can count from an origin and leave out axes since then. Against `main` nothing changed but `shape_fuzzy`, with 145 instructions more per section, since the compiler no longer puts the standard library's hash in line.

**Rare brushes and stalls.** All 20 brushes tried with radius 8 to 15, 15 clicks each, are there after 2 ticks at the median, p95 2 to 3, `shatter` with radius 15 as well; as WASM 1 tick at the median. `surfacespline` drew 40 curves on each of three servers without a tick above 91 ms. Elsewhere single ticks took 120 to 376 ms, on `main` as well as here, native and WASM. Such ticks came again on a busy machine, and the stacks of all threads during them show two causes, neither of them in SoulEdit **[M]**:

- **The machine.** Most of them wait for a processor. The probe used to count that for the tick before, so they looked as if they waited for nothing.
- **Soulshale.** The world's thread waits for a lock of the memory allocator, held by a compute worker in the idle scheduling class that gets no processor while the machine is busy. That happens when the server returns freed memory, every 600 ticks, and when a worker frees blocks of other threads. With all processors busy and a tick rate of 200, so that memory is returned ten times as often, this held up 10 of 89,512 ticks for more than 50 ms, the longest for 690 ms; with `compute-idle = false` in `soulshale.toml` 1 of 89,939, for 75 ms. Reported to Soulshale.

The stall of about a second seen once with `surfacespline` fits the second cause, but was not caught again.

Core, per thread **[A]**: full section with one block below 1 µs; `//replace` with a state mask below 2 µs per section; random mix below 8 ns per block; neighbour mask below 2 ns; simple expression below 40 ns; history record below 15 µs per section.

### 9.3 How they are measured

- **Core, speed:** benchmarks with `criterion`; the numbers of the reference machine are kept in the repository. More than 15 % slower needs a reason in the change.
- **Core, memory:** the benchmarks and one test run with an allocator that counts calls and peak bytes. The test fails if a block operation allocates per section or an edit in `sim` exceeds its pool; this makes the memory bound part of the normal checks.
- **Server:** `scripts/bench.py` starts servers, runs the scenarios of `scripts/scenarios.py` and prints every value with median, range and target. A run begins with a new world and repeats three times. `--wasm` runs the same with the other build. The load of the machine and the time its processes wait for a processor stand beside the results, and `target/bench/` keeps every single value, so that later runs can be compared.
  - A second plugin, the probe, writes down each tick: its length, how long the world's thread worked in it, and how long that thread or the server's waited for a processor. So a slow tick can be told from a busy machine.
  - Memory is `VmHWM` of the process, reset before each edit; the light computed after an edit counts with it.
  - A player program clicks every 4 to 6 ticks, at any point of a tick, with nine brushes of nine colours. The colour tells which click a block belongs to. A tick counts when it begins between the click and the arrival of the last block at the player.
  - `scripts/server.py test` checks with the same players that both builds do what they should.
  - A new scenario is one function and one line in `scenarios.py`, which also lists those that wait for a feature.
  - Bounds that are constants of the engine, such as the read-ahead, are compared by building a package with another value and passing it as `--package`.
- Every change to `engine`, `section`, `mask`, `pattern` or `world` states before and after.

---

## 10. Order of the work

### 10.1 Work packages

| Package | Notes | Parts |
|---|---|---|
| 4 Foundation | Right. Also needs the package script that merges texts, the check of `common`, and the small measuring base (9.3). Lints and scripts without the plugin's name, so that the next repository can take them over. | - |
| 6 Edit engine | Too large for one piece; everything waits for it. | **6a** Block and Column driver, slice, budget, priorities, locks, cancel, progress, with `//set` and `//replace` as proof. **6b** Flood, Placement and `Box`, chunk loading, memory bound, entities, updates. **6c** WASM executor. |
| 7 History | Does not need the engine, only the data types; can be built at the same time. | - |
| 8 Selections | Two topics; needs the command frame. | **8a** shapes in the core. **8b** commands, wand, outline. |
| 9 Patterns and masks | Expressions are missing in the title and are a piece of their own. | **9a** grammar, core and common ones. **9b** expressions, `//calc`. **9c** noise, colours, rare ones. |
| 10 Region commands | Very wide, `//regen` blocks it. | **10a** walls, faces, overlay, move, stack. **10b** the rest. **10c** `//regen`, with S6. |
| 11 Clipboard | | **11a** copy, cut, paste, rotate, flip with block entities. **11b** entities, biomes, large clipboards on disk. |
| 12 Schematics | | **12a** Sponge 2 and 3, structure, list, delete. **12b** older versions. **12c** `.schematic`. |
| 13 Generation | Needs expressions for `//generate`. `//feature` and `//structure` need S7. | those as **13b** |
| **14 Brushes** | Splitting makes the first useful set possible early. | **14a** frame, `sphere`, `cylinder`, `smooth` (with `//smooth`), `clipboard`, settings of the held brush, `/brush none`. **14b** tools. **14c** other common brushes. **14d** rare brushes. |
| 15 Utility and others | Four independent topics. | **15a** navigation. **15b** utility. **15c** biomes, chunks, `/butcher`, `/remove`. `/delchunks` with S10. |
| 16 Permissions and more | Comes too late: every command needs the frame. | **16a** command frame, parser, sessions, permissions, configuration, texts: **directly after 4**. **16b** limit groups, preset, generated reference. |
| 21 Placeholders | Right as it is. | last |

**Further packages**

| New | Content |
|---|---|
| **N1** Core data types and seams | `pos`, `state`, `section`, `nbt`, the traits of section 1, `sim`. The contract all others build on; short and first. |
| **N2** Server tests and benchmarks | the scenarios of section 9 on top of the base from 4 |
| **N3** Soulshale: fast bulk write | S3 as issue and, after agreement, PR |
| **N5** Documentation and release | README, reference, release workflow for all platforms, WASM comparison run |

### 10.2 Dependencies

```mermaid
flowchart LR
    F["4 Foundation"] --> N1["N1 Data types"]
    F --> C["16a Command frame"]
    F --> N2["N2 Server tests"]
    N1 --> E["6a Engine"]
    N1 --> H["7 History"]
    N1 --> P["9a Patterns, masks"]
    N1 --> S["8a Shapes"]
    S --> SC["8b Selection"]
    C --> SC
    E --> M1(("M1<br/>first edit"))
    H --> M1
    P --> M1
    SC --> M1
    M1 --> B["14a First brushes"]
    M1 --> CL["11a Clipboard"]
    M1 --> R["10a Region"]
    M1 --> E2["6b Engine 2"]
    CL --> B
    B --> M2(("M2<br/>first test version"))
    CL --> M2
    R --> M2
    E2 --> M2
```

### 10.3 Four developers at once

| Step | Dev A | Dev B | Dev C | Dev D |
|---|---|---|---|---|
| 0 now | 4 | 19 (S1) | 20 (S2) | N3 (S3) |
| 1 | N1 | 16a | N2 | N3 |
| 2 | 6a | 7 | 9a | 8a, then 8b |
| **M1** | `//wand`, `//pos1`, `//set`, `//replace`, `//undo`, `//redo` on a server, T1 to T3 measured | | | |
| 3 | 6b | **14a** | 11a, then the clipboard brush | 10a |
| **M2** | first version to try, T4 and T5 measured | | | |
| 4 | **14b, 14c** | 12a | 9b, then 13 | 15a, 15b |
| 5 | 6c | 11b, 15c | 16b | 10b |
| 6 | N5 | 12b | 14d | 9c, 21 |
| when unblocked | 10c, 13b | | | |

Brushes thus start directly after the first working edit, with nothing left to move forward: 14a needs engine, shapes, patterns, history and command frame, and all of these are in step 2.

**Without collisions:** each ticket owns folders. Shared are only the traits of N1, the lists (one line per addition) and `lang/` (one folder per area). Changes to the traits of N1 are announced to all and land on their own.

| Folder | Owner in step 2 and 3 |
|---|---|
| `core/engine`, `plugin/world`, `plugin/runtime` | 6a, 6b |
| `core/history` | 7 |
| `core/mask`, `core/pattern` | 9a |
| `core/common/shape`, `commands/selection`, `plugin/outline` | 8a, 8b |
| `commands/brush`, `core/op/smooth` | 14a |
| `core/clipboard`, `commands/clipboard` | 11a |
| `commands/region` | 10a |

---

## 11. Open assumptions

The figures marked **[M]** come from a busy machine (load 30 to 60 with 16 cores); times per block are CPU times.

| Assumption | Matters for | Confirmed by |
|---|---|---|
| The write cost of 56 ns, with light up to 95 ns, and as much again as follow-up hold on a quiet machine and in normal terrain | budget, T1 to T3 | final measurements, N2 |
| 8 ms budget and 40 ms target are good defaults | T3 | N2 with players |
| The fast bulk write brings a factor of about 3 or more | T1, T2, T9 "with S3" | N3 |
| Loading saved chunks from disk is fast enough for 64 requests in flight | edits outside the view distance | 110 to 160 chunks per second on a busy machine **[M]** (2.8), much slower than writing them; whether more requests help shows a quiet machine, N2 |
| One tree costs below 2 ms with a limited height | `//forest`; in the background, so only its speed | 13 |
| The speed of the core per block or section (9.2) | T1, T4 | N1 and 9a |
| Memory figures of 2.9 and T7: tables, sessions, and what a chunk costs in the server | T7, defaults | N1, N2 |
| Chunks can be unloaded quickly after writing | T7b | yes: 1,024 chunks cost 5 to 10 MiB **[M]**; N2 for 100 million blocks |
| Clicks in the air, biomes without rejoining | 16a, 14a | measurements |
| A few hundred client-only entities per player are harmless | outline | 8b |

**None of them changes the structure.** They change numbers, defaults or one module.

---

## 12. Risks

| Risk | Effect | What we do |
|---|---|---|
| Soulshale's bulk write stays at 56 ns per block | huge edits are smooth but slower than the goal; much network traffic | N3 at once and as PR of our own; report the honest figures |
| Follow-up work in the tick is larger in real terrain or with many players | ticks above 50 ms | control by real tick time; N2 before M1 |
| PRs to Soulshale take long | no release although our code is ready | S1 is SDK only and small; build on its commit; drafts exist already |
| The server needs more memory for changed chunks than expected, since they stay until they are saved | T7b missed although our pool holds | limit of held chunks; measure early in N2 |
| Traits of N1 turn out wrong | all four developers are affected | N1 is proven by 6a with `//set` before the others finish; changes land on their own |
| Comparing before writing misses a case | items duplicated or lost | tests with changes from outside at every moment, block entities included |
| WASM limits (50 ms, memory) hit in rare cases | the plugin is stopped by the layer | small pieces that measure themselves, hardly a piece above 5 ms with any command tried on a server; what is left stands in 5 |
| A new game version changes properties | wrong rotation, unknown states | tables from the registries; test that every property has a rule |
| Scope: well over 150 commands, brushes and tools | nothing gets finished | milestones M1 and M2 first, rare ones last |
| Similarity to existing editors | legal trouble | only public behaviour as source, own texts, provenance check in the quick check |

---

## 13. The interface for other plugins

*State: 2026-12-24. SE1 to SE6 of 13.6 are built: other plugins can check texts, have SoulEdit edit, undo and redo, use clipboards and schematics, and add patterns, masks and brushes of their own. The [reference for authors](api.md) is written from the code and says what there is.* Names, versions, encoding, refusals, orders, extensions, crates and settings are the same for all plugins of this project: [SoulKit, section 13](https://github.com/hthoene/SoulKit/blob/main/docs/architecture.md#13-interfaces-for-other-plugins). Here is what SoulEdit offers with them.

### 13.1 What plugins use of the original

From the public documentation for programmers ([WorldEdit](https://worldedit.enginehub.org/en/latest/api/): edit sessions, local sessions, clipboard examples; [FastAsyncWorldEdit](https://intellectualsites.gitbook.io/fastasyncworldedit/api/api-usage)) and from pages of plugins that need it, such as [BetterStructures](https://modrinth.com/plugin/betterstructures). How often each is used is our estimate **[A]**.

| Use | How often | With SoulEdit |
|---|---|---|
| Load a schematic and paste it: islands, arenas, structures, houses | very | `clipboard.load`, `edit.start` with `paste` |
| Read a player's selection to define an area | very | `selection.get` for all kinds; without the interface the placeholder `souledit_selection` |
| Fill or replace an area: mines, arenas | very | `edit.start` with `set` |
| Copy an area, save it as a schematic, put it back later | often | `clipboard.copy`, `clipboard.save` |
| Set blocks one by one within an edit | often | `edit.start` with `blocks`; for more a clipboard filled in parts |
| Take back an edit of the plugin's own; leave the undo to the player | sometimes | `edit.undo`; `history = "player"` |
| Limit blocks, set a mask, switch the history off | sometimes | fields of `edit.start` |
| Set a player's selection; hear that it has changed | sometimes | `selection.set`, event `souledit:selection` |
| Read or set a player's clipboard | sometimes | `clipboard.take`, `clipboard.give` |
| Watch or stop edits: logging, protection | few plugins, but important ones | protection: `may_area`. Logging: an event of the server for bulk writes **[S2]** |
| Patterns, masks and brushes of their own | rare | extension (13.4) |

FastAsyncWorldEdit's documentation asks authors not to edit on the main thread, because closing an edit waits. Here nothing waits, so this trap does not exist.

### 13.2 Functions

API `souledit`, version 1.1: what is about selections came with it. All but `text.check` and `selection.get` are restricted.

| Function | Request | Answer |
|---|---|---|
| `text.check` (open) | `kind` (`pattern`, `mask`), `text` | nothing, or `unreadable` with its place |
| **`edit.start`** (order) | `id`, one step (below), and what is in 13.3 | nothing; for an order that has ended already, what the event said |
| `edit.get` | `id` | `state` (`waiting`, `running`, `ended`), `changed`, `chunks`, `chunks-done`, and after the end what the event says |
| `edit.cancel` | `id` | as `edit.get` |
| `edit.undo`, `edit.redo` (orders) | `id`, `edit`: which one | as `edit.start` |
| **`clipboard.load`** (order) | `id`, `name`, and `file` or `bytes` of a schematic | as `edit.start`; the event tells `clipboard` (name, size, origin, blocks, entities) and `file` |
| `clipboard.save` (order) | `id`, `name`, `file`, `format`, `overwrite` | as `edit.start` |
| `clipboard.copy` (order) | `id`, `name`, `area`, `origin`, `mask`, `entities`, `biomes` | as `edit.start` |
| `clipboard.make` | `name`, `size`, `origin` | what is known of the clipboard, as in the event |
| `clipboard.put` | `name`, `sections`: at most 100 | |
| `clipboard.read` | `name`, `after` | at most 100 sections and 900,000 bytes, `next` for the next call |
| `clipboard.give` | `name`, `player` | |
| `clipboard.take` | `name`, `player` | the clipboard, `count`: how many the player holds |
| `clipboard.list`, `clipboard.drop` | nothing; `name` | all; nothing |
| `selection.get` (open, 1.1) | `player`, `world` | `world`, and if something is selected `selection`: its `kind` and points, `area` as text if there is one, `bounds` once it is complete |
| `selection.set` (1.1) | `player`, `world`, and `area`, `selection` or neither for nothing | |

**Steps** of `edit.start`; an edit has one:

| `do` | Fields |
|---|---|
| `set` | `area`, `pattern`; with `mask` it replaces |
| `paste` | `clipboard`, `world`, `at`, `turn` (degrees), `flip` (`x`, `y`, `z`), `air`, `entities`, `biomes`, `mask` |
| `blocks` | `world`, `sections`: 1 to 100 with their places, each once; 65535 in `blocks` leaves what is there. Containers are empty afterwards. For more, fill a clipboard and paste it |

A field that means nothing for the step is a mistake of the caller, as an unknown one is.

- **`pattern` and `mask` are texts as players type them,** the whole language with formulas and everything that comes later. `#clipboard` in them means the clipboard named in `clipboard`.
- **One step, one edit, one undo.** Several steps as one undo come later, when the engine can do it.
- **Clipboards** have names, one set for each calling plugin, at most 256. They are the immutable, shared ones of 4.4: taking or giving one copies no blocks. They count within `clipboard.memory-mb`, and go when nobody has used them for `api.clipboard-minutes` (10; 0: never) or their plugin goes. For a WASM plugin only the first holds: Soulshale does not tell others yet that one was switched off **[S23]**.
- **A name is one clipboard,** though a player can hold several (`/schem loadall`). A plugin that wants one of many at random picks a name itself, so the interface needs no random choice, no seed and no numbers. `clipboard.take` takes the player's first one and answers how many there are, so that a plugin can say something about the others. `clipboard.give` puts one in the place of all, as `//copy` does.
- **A turned clipboard looks like any other.** Players can turn theirs by any angle, and `turn` of `paste` takes any as well. The angle is never told: size, origin and `clipboard.read` are those of the result, and places count from its lowest corner. So a plugin need not know that angles exist, and what it reads is what a paste would put.
- **It is there when its order has ended,** not before: a `paste` with a name that is still being loaded is refused with `not-found`, and the next step belongs into the function that hears the end. The one before with the same name stays until then, also if the order fails. An order that uses a clipboard keeps it, whatever becomes of the name.
- **Filled by the section** (`make`, `put`): in any order, again if need be, and what nobody fills is no part of it. The first use of any other kind closes it, for clipboards never change under an order; then `put` is refused with `closed`.
- **Files:** relative to SoulEdit's folder for schematics, or with `own:` before the name to `plugins/<calling plugin>/`, which has to be there. No path leads out of these two, and links count only with `schematics.allow-symlinks`. `own:` needs both plugins native: a sandbox shows SoulEdit no other folder, and that of a WASM plugin is elsewhere. Then there is `bytes`, at most 1,000,000 of them, because the server lets 1 MiB through for the whole call. Files of one plugin come one after the other, beside its edits.
- **Limits:** `limits.default` holds, as nobody is there with a group: `max-clipboard-blocks`, the entities, the blocks with data.
- **Event `souledit:done`:** `id`, `plugin`, `player`, `kind`, `end`, `text`, `changed`, `left-out`, `unpaid`, `not-loaded`, `took-ms`.

**Selections (1.1).**

- **All kinds, as they are.** `selection` has the points of each kind, complete or not, and what `selection.get` answers is what `selection.set` takes. The placeholder and `souledit:select` stay, for boxes and polygons and for whoever has no dependency.
- **`fuzzy` cannot be set,** and its blocks are not told: they come from a search in the world and can be millions. A plugin gets their `bounds`.
- **Limits:** 4,096 corners as in the text of a polygon, 1,000 points of a `convex`, whose body is computed on the tick of the call. `max-points` of a player counts for clicks only.
- **`selection.get` is open** like the placeholder, which every plugin can read anyway.
- **Event `souledit:selection`:** `player`, `by`, `world` and the same data. It has fields only, as it is new. SoulEdit compares what was selected before a command, a click or a call with what is selected afterwards and tells what is different, one event for each world, with the next tick (`Tell`). So clicking the same block again tells nothing, nor does a player who joins.
- **Without a listener nothing is noted:** each change of a session looks at one flag (`Sessions::watch_selections`), which follows `HandlersChanged`. With one, the selection as it was is copied before the first change; that of a search is shared, not copied, until blocks are added to it.

**Later, each as an addition:** counting blocks by kind (`//count`, `//distr`), several steps, spheres and cylinders as an area, entities (`//butcher`), biomes apart from a paste, regenerating **[S6]**, files as a stream of parts. An author who needs a command today can have the server run it.

### 13.3 For whom an edit is

| Field of `edit.start` | Without `player` | With `player` |
|---|---|---|
| `protect`: leave out what the player may not change | `false` | `true` |
| `pay`: the player pays for the blocks where `inventory.enable` has players pay (3.6) | `false` | `true` |
| `limit`: most changed blocks | `api.max-changed-blocks` (no limit) | the player's own limit: that of the groups, or the lower one of `//limit` |
| `history` | `"plugin"` | `"player"`: `//undo` takes it back |
| `tell`: the line at the end | | `false` |

- Every field can be set apart from `player`; `history = "none"` records nothing, as with `//fast`. Without a player, `protect`, `pay` and `tell` cannot be `true` and `history` not `"player"`: that is `InvalidArgument` with the name of the field.
- **A limit of the settings** can be lowered by a call, never raised. A higher one is no mistake: the lower of both counts, and the end `limit` tells if it was reached.
- **The player has to be in the game** when the edit is ordered, otherwise the answer is `offline`: limits and permissions of others are not known. While the session of somebody who has just come is still being read it is `busy`, and the same can be asked for again. Whoever leaves afterwards finds the edit in the history.
- **What is personal does not count:** `//gmask`, `//gsmask` and `//fast` of the player are for what they type themselves. `protect` follows `protection.region-restrictions`, `souledit.bypass.regions` and the player's `//wea` as every edit does.
- **Who has paid for an edit** gets the items back with `edit.undo` and pays again with `edit.redo`, if they would have to for a `//redo` of their own; otherwise the plugin would double them. Whoever is not there then pays nothing, and the blocks stay out. The end says in `unpaid` how many items were missing.
- **What texts refer to:** a plugin has no hands, no selection and no place, also when there is a player. `#clipboard` is the one named in `clipboard`. Its area stands for the selection, distances count from the lowest corner of it, and `hand` or `pos1` cannot be read.
- **Permissions are not asked** (SoulKit, 13.7), so all blocks and their data may be used.
- **Order:** edits with a history run one after another for each player, as today, and for each plugin. Without a history nothing depends on the order, so up to eight of a plugin run side by side: a server that lays out twenty arenas does not wait for the slowest. Each has a session of its own in the engine.
- **Edits on the same chunks keep their order in either case.** The engine sees to it (2.6), but only among the edits it has got. So `foreign::Orders` hands an order on when no earlier one of the same plugin that meets it in a chunk could still come after it. An undo or redo may meet anything, because its chunks are known only when its turn comes.
- **The history of a plugin** lies where that of a player does, under a UUID made from the plugin's id, with the bounds in days and MB of `limits.default`. It has version 8, so it is never that of a player. The edit's id is the UUID that the file carries already (3.1), so `edit.undo` works after a restart.
- **`edit.undo` and `edit.redo`** take any edit of the plugin's own history, not only the last one: arenas do not depend on each other. Where a later edit has changed the same blocks, what it left there is replaced as well. An edit that is in that state already ends with `done` and 0 blocks; one that is not in the history, such as one in that of a player, ends with `failed`. As for players, a new edit in the history ends the possibility to repeat what was taken back before it; so does a restart if a later edit still stands.
- **Urgency:** edits of plugins are bulk edits. They share the time of a tick with those of players in turn and never get ahead of a brush.

### 13.4 Patterns, masks and brushes of other plugins

An extension `my-terrain:souledit`, version 1.0, with these functions, all open:

| Function | Request | Answer |
|---|---|---|
| `describe` | | `patterns`, `masks`: `name`, `usage`, `help`; `brushes`: the same, whether they take a `pattern`, and their own `size` |
| `check` | `kind`, `name`, `arguments` | nothing, or `unreadable` with a text for the player |
| `pattern.fill` | `name`, `arguments`, `edit`, `seed`, `world`, `at` (the place of the section), `section` (its blocks), `wanted`: which of them are meant | `section`; 65535 leaves a block |
| `mask.match` | the same | `places`: which ones match |
| `brush.use` | `name`, `arguments`, `seed`, `player`, `world`, `at`, `size`, `pattern` | `edit`: a step as in 13.2, or nothing |

- **Typed** as `#name[argument][…]` like our own, or `#my-terrain:name` if the short name is taken; brushes as `/brush name <pattern> [radius] <arguments>` or `/brush my-terrain:name …`, the pattern only if the brush takes one. They stand in `/patterns`, `/masks`, the list of `/brush` and the suggestions with the name of their plugin.
- **`check` runs once** for the same arguments, when a command or a brush is typed. Clicks with the brush do not ask again. If the plugin is busy at that moment, the arguments count as right for now, and what is wrong with them ends the edit. `pattern.fill` gets the same arguments with each section and keeps, if it likes, what it has made of them under `edit`.
- **Called in the background, by several workers at once, in any order.** So the answer may depend only on the request. A plugin with `threading = "serialized"` works, one section after the other.
- **Only the section itself can be seen.** A field `reach` for neighbours can come later; our `Reach` has a place for it.
- **Never on a tick.** The mask that stops a view (`/tracemask`) is asked while the server waits, so it takes none of another plugin.
- **Not what the settings forbid.** A block that patterns may not name stays as it is, as with `=`.
- **Blocks only.** Contents of chests and biomes stay as the edit leaves them.
- **A brush answers with a step,** not with blocks for each click, so everything else (size limits, protection, payment, history, masks, transforms) is as for our own. The step lies in the world of the click; who it is for and what holds for it are not for the plugin to say, so those fields of `edit.start` are a mistake here.
- **A brush is asked once for each click,** never on a tick, and with `/visualize 2` once for each target. A player has at most one question for clicks and one for the preview open; another click meanwhile gets a line that the plugin is busy.

**Faults:**

| The other plugin | What happens |
|---|---|
| answers an error, or nonsense | the edit ends like one with a broken formula (2.7) and names the plugin |
| is `Busy` | The section goes back into the queue and is tried again with the next tick, with what was answered for it already. The edit ends when neither the chunk nor any other one of the edit has got on for 5 seconds. |
| is `Busy` in work that cannot begin again: searches (`//fill`, `//copy` with a mask), plantings such as `//forest`, brushes that compute their box as a whole, formulas with `gmegabuf` | `Ask::wait` decides: a worker waits up to 5 seconds. Where no job may wait, as in the WASM build, the edit ends at once. |
| is gone | the edit ends; a brush of it stays bound, says so at the next click, and works again once the plugin is back |
| answers a brush with an error, nonsense or a step in another world | nothing changes, and the player reads why above the hotbar |
| is slow with a brush | Only its own brushes wait: two tasks at most ask one plugin about clicks. No tick, no edit and no brush of ours or of another plugin does. |
| is slow | A call cannot be broken off. A section that takes longer than 5 ms on average over 64 of them is one line in the log with the plugin's name (`Pace`). `//cancel` works between two sections. |

**Limits of the server, to be known:**

- A plugin whose calls run one after the other and that names its own pattern in `edit.start` is itself busy during that call, so `check` is left out as above. The edit is not affected.
- Two WASM plugins need a grant each way: the plugin for SoulEdit's functions, SoulEdit for those of the plugin (`/wasm grant souledit plugins.call.<plugin>`).
- WASM plugins do not hear that another plugin is switched off. SoulEdit's WASM build learns it from the next call, which ends the edit in the same way.

**Cost:** 8 KiB each way for each section, 1 to 7 µs **[A]**, so 3 to 17 ms for 10 million blocks, in the background. Writing them costs 560 ms of ticks. Measured without the call, a foreign pattern takes as long as `stone,dirt` (9 and 10 µs for each section). 10 million blocks with `#checker[stone][dirt]` of the example took 2.0 s and 2.35 s with `stone,dirt` (medians of 10 under load 45 to 50), so nothing is lost to the call that would show. What the pattern itself computes comes on top: `#grain`, a random block each time, took 1.85 s and 1.60 s (medians of 14 under load 40 to 76), 50 µs of it in each section for drawing and packing the blocks. An edit without a foreign pattern does not know that there are any: a name is looked up when a text is parsed (7.2).

**Decision: no C table.** The plan before this one had a table of C functions for native plugins. It would save about 1 ns of 56 per block, and would need `unsafe` code in every such plugin and a second way for WASM and Java.

**Whoever needs more,** such as whole chunks with neighbours or its own passes, takes `souledit-core` and `souledit-world` as a library (section 1), as SoulPlots does.

### 13.5 The way through the code

```mermaid
flowchart LR
    call["edit.start"] --> read["souledit-api:<br/>fields to types"]
    read --> order["souledit-commands::foreign:<br/>types to an edit"]
    order --> run["souledit-world:<br/>as for a command"]
    run --> done["souledit::foreign:<br/>event done"]
```

| Part | Holds |
|---|---|
| `crates/souledit-api` | `edit`: requests, answers, `Edit`, `undo`, `redo`. `clipboard`: clipboards, with `put` and `read` in as many calls as it takes. `selection`: a player's selection, with the functions and the event of 13.2 and over the placeholder and the event of 7.4. `extension`: `Extension`, `Pattern`, `Mask`, `Brush` for plugins that add some. The test in `lib` writes `docs/api.md` |
| `souledit-commands/src/foreign/` | without a server. `request`: from a request to the edit a command would give. `orders`: whose turn it is, what is known of each order. `replaying`: undo and redo. `plugin`: the UUID. `clipboards`: those of plugins, by name. `files`: loading and saving as work in steps |
| `souledit-core` | `clipboard/making.rs`: `Making` puts a clipboard together, `Read` takes it apart. `op/given.rs`: the step `blocks` |
| `souledit-core/src/foreign.rs` | `ForeignPattern`, `ForeignMask`: `Pattern` and `Mask` over a trait `Ask` with one call for each section |
| `souledit/src/foreign/` | `mod`: the functions and when they are offered. `orders`: an order on its way to the engine and back. `clipboards`: what is answered at once, and letting go of those nobody uses. `selections`: reading and setting them, and who hears that one has changed. `words`: between the types of the interface and those of the commands. `extensions`: the patterns, masks and brushes of other plugins, `Ask` through the server, and the questions about clicks |
| `souledit-commands/src/brush/plugin.rs` | brushes of other plugins, without a server: binding them, `Question` for a click or its preview, and the edit out of the answer |

The grammar of patterns and masks gets the names of others with the `Context` it is given anyway (`foreign::Others`). `Reach` says that another plugin is asked (`foreign`), and only then does the engine keep what it needs to put a section off (`foreign::Later`). For every other edit nothing changes.

**How an order is carried out.** `T` is what the server needs to carry an order out, `H` a `souledit_world::Handle`, a new one for each order.

```mermaid
sequenceDiagram
    participant F as souledit::foreign
    participant O as foreign::Orders
    participant E as souledit_world::Edits
    F->>O: status(id)
    Note over F: known: answer with it, do nothing
    F->>F: Around::edit: the edit or a refusal
    F->>O: enter(order, (T, H), submit)
    O->>E: submit, when its turn comes: submit_as(Order, H)
    E-->>F: Listener::progress, Listener::finished
    F->>O: progress / finished(summary, submit)
    O->>E: submit: those that have waited for it
    F-->>F: event souledit:done from the Ended
```

| Step | Rule |
|---|---|
| **Taking an order** | `Orders::status` first, then `Around::edit`, then `Orders::enter`. The other way round, a repeated call could be refused (`offline`) although its order is known. `enter` asks for the id again, so two calls at once do no harm. For `edit.undo` and `edit.redo` there is no `Around::edit`: the `Order` has `Keeper::Plugin` and `touched: None`, and `T` a `Replaying`. |
| **`Order`** | `touched` is `Touched::by(world, operation)`. `keeper` is the one of the request or its default (13.3). |
| **`submit`** | Is called without a lock, also from within `finished`. It hands the order to `Edits::submit_as` with exactly the session it is given. |
| **Without a history** (`keeping` is `None`) | Always `Work::Ready`, with the prices made out on the spot if somebody pays: when `submit` returns, the engine must have the edit, or a later one on the same chunks may overtake it. |
| **With a history** | `Work::Ready` if `Keeping::is_open` and nobody pays, otherwise `Work::Prepare`, because `Keeping::recorder` opens files. Undo and redo are always `Work::Prepare` with `Replaying::prepare`. |
| **What the edit carries** | `allowed` is the `Protection` of `protected_for`; without one everything is allowed. `Around::edit` has asked for the setting and the bypass already. `payer` pays if `Server::pays` says that they have to. The line for the player `told` comes from `edit::finished`. |
| **Files** | `Around::load` and `Around::save` answer a `FileWork`. It goes on by a millisecond or two in the background, not through the engine, and ends with `Filed`. Its `H` is a flag that says it is cancelled, because the work may not have begun. Such orders wait for each other and for nothing else. Whoever drops one that is not over (`Edits::stop` does) finishes it with `End::Stopped`. |
| **A copy** | An edit that changes nothing, with `Keeper::Nobody` and the `touched` of its area, so it shows what the orders before it have left. `Copying::end` answers the clipboard. |
| **The clipboard of an order** | `Clipboards::keep` first, then `finished`: whoever hears the end can use it. |
| **The end** | `Orders::finished` exactly once for each order that was taken, whatever became of it: from `Listener::finished`, or by hand for what `cancel` and `stop` give back. If it is missing, everything behind it waits for ever. It answers the `Ended` for the event. For undo and redo it gets `Replaying::problem`, which is why nothing could be done. |
| **`edit.get`** | `Orders::status`. An edit in the history of a player counts as waiting until the first `progress`, for only that says that its turn has come. That is within a second. |
| **Cancelling** | `Orders::cancel`. `Waiting(T)`: it never began; call `finished` with `End::Cancelled`. `HandedOn(session, H)`: `Edits::cancel_one(session, &H)`; its listener hears the rest. It meets the order wherever it is, also on its way, and never another one. `Edits::cancel` would drop the other edits of the player as well. |
| **Telling the end** | `souledit:done` goes out with the next tick, never from within the call that gave the order (`Tell` of SoulKit). |
| **Stopping** | `Orders::stop` first, and `finished` with `End::Stopped` for each `T` it gives back; then `Edits::stop`, whose listeners call `finished` for the others; then the events that are left. `Edits::stop` works on the calling thread itself (`Background::work_here`): Soulshale starts no task of a plugin that is being switched off, so nobody else would come for the jobs. The other way round, each edit that ends would hand on the next. From then on `enter` answers `Refused::Stopping`. |
| **The calling plugin goes** | Its orders go on. `sessions.quit(plugin.sender())`, then save as when a player leaves; it opens again with the next order. |
| **Refusals** | `Refused::wrong_field`: `InvalidArgument` with this field. All others are answers with a word of SoulKit, 13.6; `TooMany` and `Around::max_changed` come from `[api]`. |

**Not solved, and to be known:** the ids are remembered in memory only, 1,024 for each plugin and for an hour. After a restart, `edit.start` with an id used before runs again; `edit.undo` then takes back the later of the two. SoulKit has a list of ended orders too (`Orders` in `soulkit_server::api`), but no queue that heeds chunks, so SoulEdit keeps its own.

**How another plugin is asked.** `souledit/src/foreign/extensions.rs` holds who is there and asks them.

| Part | Rule |
|---|---|
| **Coming and going** | `Extensions` of SoulKit tells it, also for plugins that were there first. `State::change_others` swaps the `Arc` of the `Names`; edits that run keep theirs. The names of a plugin that is gone stay in there, to tell whose they were. |
| **`Asker`** | One for each time a plugin comes. If the plugin goes or is loaded anew, it answers `Gone`, so the edits that began with the old one end instead of mixing both. If SoulEdit itself stops, `Added::stop` makes all of them answer `Busy` and nobody wait, before `Orders::stop`. |
| **Which call** | A worker takes the one that waits (`call_from_thread`): with the one that never waits, a serialized plugin turns away all workers but one, and an edit may starve beside others. `check` comes in the middle of a command and never waits. In the WASM build nothing waits, since the plugin itself would stand still. |
| **`Context`** | `blocks::narrow` and `foreign::Around::context` set `foreign`, the only places that make a `Context` for texts. It is `None` as long as no plugin has added anything. |
| **Lists** | `/patterns`, `/masks`, the list of `/brush` and the suggestions go through `Names::all`. |

**How a click with a brush of another plugin goes.**

```mermaid
sequenceDiagram
    participant C as click, on the tick
    participant A as Asker, in the background
    participant P as the plugin
    C->>C: brush, permission, size, pattern
    C->>A: Outcome::Ask(Question)
    A->>P: brush.use
    P-->>A: a step
    A->>C: Question::then, on a later tick of the player
    C->>C: the step as an edit of the player
```

| Part | Rule |
|---|---|
| **Typing it** | The group `/brush` has a command without a name (SoulKit), which gets the lines that begin with none of ours. So ours are found first and know nothing of the others. |
| **The binding** | Keeps `plugin:name` as the name of the brush, the only names with `:`, and the line as typed; the plugin's own size is written into it if none was typed, so that `/size` and the wheel find it. Never the `Asker`, so it survives a reload, a restart and a plugin that is gone. |
| **Two halves** | `brush::stroke` runs as for ours up to the plugin's part, which asks (`Stroked::asks`). When the answer is there, `Click::go_on` runs the same function again with it. So masks, transforms, limits, history, protection and payment have one place in the code for all brushes. |
| **The answer** | Is read with the rights of the player: a block they may not place stays as it is, `#clipboard` can be one of the plugin. The seed is that of the question. |
| **Whoever has gone elsewhere** | A player in another world by then gets nothing. |
| **Which call** | The native build takes `call_from_thread` in a task of its own, never `call_later`: that runs on the owner the plugin has named, by default the global tick. The WASM build has no threads and takes `call_later`. `Extension` of `souledit-api` names the background. A plugin in Java runs its functions on the main thread of its layer unless it says otherwise. |

#### Functions for agents

`souledit:tools` offers functions that programs for AI agents understand without knowing SoulEdit, by the [agreement of SoulKit](https://github.com/hthoene/SoulKit/blob/main/docs/tools.md): `look`, `build`, `undo`, `redo`, `builds`, `copy`, `schematics`, `load`, `save`. They live in `souledit::foreign::agents` and use the orders above.

- **Few functions, one build:** all steps of a `build` become one operation (`souledit_core::op::Sequence`), so they are one entry in the history, count together for the limits, and touch each chunk once. A step sees what earlier ones have put; what looks at neighbours sees the world before the build.
- **Drawings** (`souledit_core::pattern::Drawing`) are layers of letters with a legend of patterns. Models place walls, doors and roofs with them far more surely than with boxes alone.
- **An agent is somebody of its own:** `Plugin::agent` has the id `<plugin>/<agent>`, which no plugin can have, and with it its own orders, clipboards and history. No event tells the ends of its orders, since the calling plugin follows them.
- **Owned places** are asked for before the edit, from the functions of SoulGuard and SoulPlots, since only they say whose a place is; `souledit_core::owned::Owned` leaves them out and counts for each. SoulPlots is asked for a grid of places as close as its smallest plot. If one of them does not answer, or another plugin protects, too, the protection contract is asked during the edit for nobody in particular. If regions or plots are there but not read yet, nothing is changed.
- **What binds a call**, by version 1.4 of the agreement: an area and a player go into `Around::bound`, the number of blocks into the limit of the edit. `souledit_core::op::Clipped` keeps the operation within the area, so that no chunk outside is touched, and `owners::Keeping` cuts it to the block.
- **For a player** the edit has them as its player, and the protection contract is asked for them section by section, as for their own edits, also if they have switched that off with `//wea`. An operator passes protection everywhere, which must not go over to an agent, and the contract does not say why somebody may. So for whoever has such a right (`behalf::passes`) a block has to be free for nobody in particular, too, or lie in a place where they are owner or member by name and in no other place. This errs on the side of leaving out: a place they have only through a group does not count.
- **What changes meanwhile:** the plugin that has ordered a build asks every second how far it is; at every second of these questions the places are asked for again. When a player leaves, `players` cancels the orders for them.
- **A preview** is the same edit whose permission is taken away at the last moment and counted, so it needs no code of its own.
- **Orders:** every function that takes longer than a moment answers with an order, and `order` says how far it is and stops it.

### 13.6 Work packages

```mermaid
flowchart LR
    SE1["SE1 Orders without a server"] --> SE3
    SE2["SE2 Foreign patterns in the core"] --> SE5
    AP["AP3 of SoulKit"] --> SE3["SE3 Edits"] --> SE4["SE4 Clipboards, files"]
    SE3 --> SE5["SE5 Patterns, masks"] --> SE6["SE6 Brushes"]
```

| Package | Holds | On beta.38 |
|---|---|---|
| **SE1**, built | `souledit-commands::foreign`: types, 13.3, sessions of plugins, several edits side by side without a history | yes |
| **SE2**, built | `souledit-core::foreign` with a test plugin as `Ask`; names in the grammar; faults of 13.4 | yes |
| **SE3**, built | the crate; `text.check`, `edit.*`, the event, settings `[api]`; the example `examples/arena` | from beta.39 on |
| **SE4**, built | `clipboard.*`, `paste`, `blocks` | from beta.39 on |
| **SE5**, built | the extension for patterns and masks; `/patterns`, `/masks` and suggestions | from beta.39 on |
| **SE6**, built | brushes: `brush.use`, `/brush name`, the preview | from beta.39 on |

**Test cases**

- **SE1:** each field with and without `player`; a limit above the allowed one; a player who leaves while the edit runs; `edit.undo` after a restart, of an edit of somebody else, twice; the same id twice; eight edits without a history on overlapping chunks give the same world as one after the other.
- **SE2:** a foreign pattern that repeats `stone` gives exactly the edit of `stone`; whole sections and their halves agree; `Busy` for a while and for ever; an error in the middle, with undo; an answer of the wrong length; a palette number the server does not know; brushes on a chunk of a running edit with a foreign pattern.
- **SE3:** the call returns below 100 µs with a pattern of 200 entries (what holds today: 0.66 million instructions, before the last change to reading patterns 1.03 million; native 50 µs at best and 58 at the median, before 71 and 80; WASM 93 to 96 and 98 to 109, before 144 to 159 and 155 to 168, at a load of 10 to 25 **[M]**); the server stops during an edit; the calling plugin goes while its edit runs.
- **SE4:** paths with `..`, absolute ones, links; a schematic of 1,000,000 bytes in the call and one more byte; a clipboard filled in any order, and one with missing parts; no container copied or lost with `paste` over containers and undo.
- **SE5, SE6:** as native, WASM and Java plugin; the plugin is reloaded during the edit; two plugins with the same name; a click with a brush whose plugin is gone.
- **Speed:** 10 million blocks with a foreign native pattern take at most 5 % longer than with `stone,dirt`; no benchmark of the engine changes.

### 13.7 Open assumptions

| Assumption | Confirmed by |
|---|---|
| Plugins are content with one step for each edit | the first authors |

**Confirmed by SE1:** eight edits of one plugin side by side fit into the engine as sessions of their own, but more than eight orders need a queue before it (13.3), or a later one could overtake an earlier one on the same chunks. A UUID made from the plugin's id never meets that of a player: it has version 8, theirs have 4, 3 without a check of accounts, or 0.

---

## 14. Designs for after the first version

*State: 2026-12-24. What is built is described in the sections above.* For the packages of 7.3 that raise a question of design. What they do is in section 21 of the specification. **[A]** marks assumptions.

### 14.1 Several clipboards

Built; section 4.4 describes them. `#fullcopy` (14.3) takes its choice from `Clipboards::pick` too. **`/scroll clipboard`** needs none of it: it keeps its list in the binding of the brush, loaded as for `populateschematic`.

*Decision: a random one per paste, not all of them on top of each other.* The documentation only says that several are loaded; a random turn as the only flag makes no sense otherwise **[A]**.

### 14.2 Any angle

Built; section 4.4 describes it. The transform `#rotate` (14.3) uses the same lattice.

### 14.3 Transforms and `#fullcopy`

Both are built (`core/transform`, `core/op/relocated.rs`, `core/op/stamped.rs`). A transform is a wrapper around an operation, like `masked`: `Operation::relocated(plan, heights)`. **An edit without one is never wrapped and pays nothing.** The engine knows nothing of it.

```mermaid
flowchart LR
    op["Operation of the command<br/>with its mask and pattern"] --> rel["Relocated:<br/>brush transform, then //gtransform"]
    rel --> gm["Masked:<br/>/mask, //gmask, //gsmask"]
    gm --> rest["protection, limit,<br/>history, writing"]
```

- **Where it is applied:** in one place for all commands and clicks, `Call::new_edit` and its relatives in `commands/edit.rs`; for brushes in `paint`, since `/mask` lies between.
- **Stages:** each transform of a text is a column operation over the one before it: `Relocated` for one transform, `Chosen` and `Joined` for a list. The trait `Transform` says where a box lands and comes from and gathers one chunk; `#pattern` differs only in the last.
- **`Kept`** stands between two stages. It computes a chunk of changes on first request and keeps it packed, up to 32 MiB for each stage; what was not used for longest goes first and is computed again if needed. Without that an uneven shift would compute each section up to eight times.
- **Reach:** that of the operation, grown by the distance of `offset` and `spread`; for `rotate` and `scale` by how far a chunk's changes come from. Above 128 blocks the whole area counts, with the bound of `//deform` (65,536 chunks); beyond it the edit is refused.
- **`rotate` and `scale`** ask from the target to the source, as `Slanted` (4.4), so they leave no holes. **`spread`** goes from the source to the target; where two changes meet, the higher source in the order y, z, x wins, whatever the threads do.
- **A choice** (`t1,t2`) is a hash of seed and source position. Each way is gathered on its own and sees only the sources that chose it; the later way wins.
- **Whole columns** (`//smooth`): the inner operation computes the column of the source, all its sections are kept. **Searches** (`//fill`) are wrapped in what they end with. **`gmegabuf`** needs a fixed order and is refused together with a transform.
- **Data of blocks** moves along; `scale` above 1 puts it only once, as `Slanted` does (4.4).
- **WASM:** a chunk's sources are computed in short jobs before it, through `ColumnOperation::prepare`.
- **`#fullcopy`** is no pattern in the sense of 2.3, since one block becomes many. In a text it parses to a *stamp*, one of 255 state numbers that no block has, and leaves what it stands for in `Context::stamps`. The operation runs as with any block. If its texts left a stamp, `Call::stamped` puts a stage around it, before all transforms: the `Stamper`, a `Transform` whose sources are all changes in reach of the builds. An edit without a stamp is not wrapped.
    - **Order:** for each chunk it lays the builds from the last place in the order x, z, y back to the first, only on blocks nothing lies on yet, and stops once all are covered. So dense builds cost little, and threads do not matter.
    - **Bounds:** the volumes of all builds are counted once for each chunk of places; above `max-volume` the edit fails. Files are read in steps before the first block changes, by a search that ends in the operation; those from the web are there before the edit is ordered (7.3). In WASM `Transform::prepare` lays 32 builds in a job.
    - **Elsewhere:** patterns that ask other positions read their arguments with `Context::elsewhere`, which makes `#fullcopy` an error there. A new pattern of that kind has to do the same.

### 14.4 Rollback by player, place and time

It is built, see 3.5.

### 14.5 Paying from the inventory

It is built, see 3.6.

### 14.6 Preview of a brush

It is built, see 2.11.

### 14.7 The client mod for outlines

It is built, see 6.8.
