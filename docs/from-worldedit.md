# Changing over from WorldEdit or FastAsyncWorldEdit

Commands, aliases, arguments, patterns and masks are the ones you know. Only `/we`, `/worldedit` and `/fawe` do not exist: type `/souledit` or `/se`, such as `/se reload`. Permissions begin with `souledit` instead of `worldedit`, settings are in a new file, and schematics are copied by hand.

**Stay with the Java plugin for now if** you

- have Java plugins that need it: **they do not find WorldEdit with SoulEdit**, because it is not a Java plugin and does not imitate one. WorldEdit itself goes on running on Soulshale's layer for Java plugins,
- let players edit **only inside their own regions or plots**, as FastAsyncWorldEdit does with `region-restrictions`. SoulEdit leaves out what others have protected, but edits everywhere else,
- depend on something that is [not there yet](#not-there-yet).

## Step by step

1. Make a backup of the server.
2. Stop it. Take the jar of WorldEdit or FastAsyncWorldEdit out of `plugins/`, but keep its folder. Both at once do not work well: each would answer to the same commands and to the same wand.
3. Install SoulEdit as the [README](../README.md#install) says and start the server.
4. Copy your [schematics](#schematics).
5. Give the [permissions](#permissions). Only operators have any before that.
6. Look through [settings](#settings), above all the limits: **everybody but operators has some here.** [For server operators](for-operators.md) explains them.

Histories, clipboards and selections do not come along. Undo what has to be undone before you change over.

## Schematics

| From | To |
|---|---|
| `plugins/WorldEdit/schematics/` | `plugins/souledit/schematics/` |
| `plugins/FastAsyncWorldEdit/schematics/` | `plugins/souledit/schematics/` |

For the WASM build it is `plugins/wasm/souledit/schematics/`. Subfolders come along as they are. `schematics.folder` names another folder, `schematics.per-player = true` gives every player one of their own, named by UUID.

| File | Loads |
|---|---|
| `.schem` (Sponge versions 1, 2 and 3) of this version of the game | yes, with chests, signs, entities and biomes |
| `.schem` of an older version of the game, from Minecraft 1.13 on | yes, everything in it is upgraded. Many full chests take a while; the progress is shown, and `//cancel` ends it |
| `.nbt` of structure blocks | the same |
| `.schematic`, from before Minecraft 1.13 | yes, only loading; the WASM build needs [a grant](for-operators.md#the-wasm-build) for it. Turn on `//perf neighbors on` before you paste, or use `//update` after it, so that fences, panes, walls and stairs join. Chests, signs and entities come along in files from Minecraft 1.9 on. What only an older version has stored like that is left out and counted; the blocks are there |
| `.litematic` of Litematica, from Minecraft 1.13 on | yes, all regions with chests, signs and entities. Only loading: `/schem save` writes the formats above |

**A file SoulEdit refuses** can be loaded and saved again with a current version of WorldEdit; the new file then loads here. `/schem save` writes Sponge version 3, which others read as well; `/schem save <name> sponge.2` is for older programs.

Files you have copied belong to nobody, so only players with `souledit.schematic.overwrite` can replace, move or delete them.

## Permissions

SoulEdit does not read `worldedit.*` or `fawe.*`. **For most commands put `souledit` in place of `worldedit`.** So `worldedit.region.set` becomes `souledit.region.set`. These have other names:

| WorldEdit, FastAsyncWorldEdit | SoulEdit |
|---|---|
| none needed: `//sel`, `/tool none`, `/brush none`, `/toggleplace`, `/we version`, `/we cui` | `souledit.selection.sel`, `souledit.tool.none`, `souledit.brush.none`, `souledit.placement`, `souledit.version`, `souledit.cui` |
| `worldedit.wand`, `worldedit.wand.toggle` | `souledit.selection.wand`, `souledit.selection.wand.toggle` |
| `worldedit.setwand` | `souledit.tool.selwand`, `souledit.tool.navwand` |
| `worldedit.analysis.count`, `worldedit.analysis.distr` | `souledit.selection.count`, `souledit.selection.distr` |
| `worldedit.drawsel` | `souledit.selection.draw` |
| `worldedit.revolve` | `souledit.region.revolve` |
| `worldedit.clipboard.load`, `worldedit.clipboard.save` | `souledit.schematic.load`, `souledit.schematic.save` |
| `worldedit.clipboard.share`, `worldedit.schematic.share` | `souledit.schematic.share` |
| `worldedit.clipboard.download` | `souledit.clipboard.download` |
| `worldedit.schematic.*.other` | `souledit.schematic.others` for folders of others, `souledit.schematic.overwrite` for their files |
| `worldedit.generation.shape.biome` | `souledit.generation.biome` |
| `worldedit.biome.set` for `//replacebiome` | `souledit.biome.replace` |
| `worldedit.fill`, `fill.recursive`, `drain`, `fixlava`, `fixwater`, `removeabove`, `removebelow`, `removenear`, `replacenear`, `snow`, `thaw`, `green`, `extinguish`, `butcher`, `remove`, `calc` | `souledit.utility.fill`, `souledit.utility.fillr`, `souledit.utility.drain` and so on |
| `worldedit.chunkinfo`, `worldedit.listchunks`, `worldedit.delchunks` | `souledit.chunk.info`, `souledit.chunk.list`, `souledit.chunk.delete` |
| `worldedit.searchitem` | `souledit.search` |
| `worldedit.patterns`, `worldedit.masks` | `souledit.help` |
| `worldedit.navigation.ceiling` | `souledit.navigation.ceil` |
| `worldedit.navigation.jumpto.command`, `.tool`; `worldedit.navigation.thru.command`, `.tool` | `souledit.navigation.jumpto`, `souledit.navigation.jumpto.wand`; `souledit.navigation.thru`, `souledit.navigation.thru.wand` |
| `worldedit.tool.data-cycler`, `flood-fill`, `replacer`, `stack` | `souledit.tool.cycler`, `floodfill`, `repl`, `stacker` |
| `worldedit.brush.ex`, `worldedit.brush.copy` | `souledit.brush.extinguish`, `souledit.brush.clipboard` |
| `worldedit.brush.morph` for `erode` and `dilate` | `souledit.brush.erode`, `souledit.brush.dilate` |
| `worldedit.brush.targetmask` | `souledit.brush.options.tracemask` |
| `worldedit.setnbt` | `souledit.nbt` |
| `worldedit.override.bedrock`, `worldedit.override.data-cycler` | `souledit.superpickaxe.bedrock`, `souledit.tool.cycler.any` |
| `fawe.cancel`, `fawe.confirm` | `souledit.cancel`, `souledit.confirm` |
| `fawe.limit.<group>`, `fawe.limit.unlimited` | `souledit.limit.<group>`, `souledit.limit.unrestricted` |
| `fawe.bypass` | `souledit.bypass.regions` with `souledit.limit.unrestricted` |
| `fawe.permpack.basic` | [`souledit.preset.builder`](for-operators.md#a-set-for-builders) |
| `fawe.admin` for `//wea` | `souledit.bypass.regions.switch` |
| `fawe.worldeditregion` | `souledit.selection.allowed` |
| `fawe.worldguard`, `fawe.plotsquared` and the like | none: protection counts for everybody who has no `souledit.bypass.regions` |
| `worldedit.snapshots.restore`, `worldedit.snapshots.list` | `souledit.snapshot.restore`, `souledit.snapshot.list` |
| `worldedit.inventory.unrestricted` | `souledit.inventory.unrestricted` |
| `worldedit.report` | `souledit.report` |
| `worldedit.timeout`, `worldedit.reorder`, `worldedit.watchdog`, `worldedit.scripting.*` | none: what they were for is not here |

All permissions with what they allow: [reference](reference.md#permissions).

## Settings

They stand in `plugins/souledit/config.toml`, each with its default and an explanation. Nothing is converted; most servers have changed only a few. WorldEdit's settings have the names of its documentation here, `config.yml` puts them into sections and writes them with hyphens.

| WorldEdit | SoulEdit |
|---|---|
| `defaultChangeLimit`, `maxChangeLimit` | `max-changes` in `[limits.default]`, here 10,000,000 instead of none |
| `maxRadius`, `maxBrushRadius` | `max-radius` (here 256 instead of none), `max-brush-radius` |
| `maxPolygonalPoints`, `maxPolyhedronPoints` | `max-points` |
| `disallowedBlocks` | `blocks.disallowed`, empty by default; holds for clipboards and all other edits, too, as `universal-disallowed-blocks` of FAWE |
| `wandItem`, `navigationWand`, `navigationWandMaxDistance` | `wand.item`, `wand.navigation-item`, `wand.navigation-range` |
| `maxSuperPickaxeSize`, `superPickaxeDrop`, `superPickaxeManyDrop` | `superpickaxe.max-range`, `superpickaxe.drops`, `superpickaxe.drops-many` |
| `navigationUseGlass` | `navigation.hold` |
| `allowedDataCycleBlocks` | `tools.cycler-blocks` |
| `saveDir`, `allowSymlinks` | `schematics.folder`, `schematics.allow-symlinks` |
| `butcherDefaultRadius`, `butcherMaxRadius` | `butcher.default-radius`, `butcher.max-radius`; the latter also holds for operators and the brush |
| `logCommands`, `logFile` | `log.commands`; they stand in the server's log, and also in the file of `log.file` if you name one |
| `defaultLocale` | none: every player reads the language of their client, if there is a file for it |
| `calculationTimeout`, `maxCalculationTimeout` | none: formulas stop after a number of steps |
| `snapshotRepo` | `snapshots.folder`, here `backups` instead of none |
| `useInventory` | `inventory.enable`; [what is different](for-operators.md#building-with-items-from-the-inventory) |
| `useInventoryOverride` | the permission `souledit.inventory.unrestricted` |
| `useInventoryCreativeOverride` | `inventory.free-in-creative` |
| `scriptsDir`, `scriptTimeout` | none: what they were for is not here |

| FastAsyncWorldEdit | SoulEdit |
|---|---|
| limits of a group, with `fawe.limit.<group>` | `[limits.<group>]`, with `souledit.limit.<group>` |
| `region-restrictions` | `protection.region-restrictions`. It leaves out what is protected against the player; it does not hold players inside their own regions |
| history on disk and how long it is kept | always on disk, `max-history-days` and `max-history-mb` |
| clipboards on disk | by itself, as soon as `clipboard.memory-mb` is full |
| schematics for each player | `schematics.per-player` |
| settings of the queue and of threads | mostly not needed; `[engine]` has the time per tick, the memory and the workers |

## What is different

Everything else is meant to work as you know it. If something does not, please [tell us](https://github.com/hthoene/SoulEdit/issues).

| Difference | Reason |
|---|---|
| `/souledit` or `/se` instead of `/worldedit`, `/we` and `/fawe` | SoulEdit goes by its own name |
| Permissions are called `souledit.*`, and commands that need none elsewhere have one | it is a plugin of its own |
| Settings in TOML instead of YAML | a mistake is named with its line, and all our plugins share one way |
| Limits for everybody but operators, among them 10 million changed blocks and radius 256 | tick time, memory and disk of the server |
| The history has a limit for operators and the console too | nobody else would ever delete it from the disk |
| Blocks around an edit do not react: sand floats, water stands, fences keep their connections. As in FastAsyncWorldEdit | speed |
| `//fast` writes no history, so such edits cannot be undone. As in FastAsyncWorldEdit. It ends with a relog | speed; nobody shall forget it by mistake |
| `//frb` takes back only blocks that still are as those edits have left them, and `//undo` takes back a `//frb`. `//inspect` and `//frb` know the edits of SoulEdit only; changes by hand are the job of a logging plugin | nothing others have built since is lost |
| Selection, clipboard, history, brushes and settings outlive a relog and a restart, for 14 days | loss of data |
| `/undo` also brings back entities, biomes, trees and what `/butcher` has removed | loss of data |
| `/redo` brings back what the undo replaced, also where others have built since | items would be lost or doubled |
| `/undo` and `/redo` leave out areas the player may not edit now | an old edit would overwrite what somebody has protected since |
| `/butcher` without a radius reaches as far as `max-radius` for players with that limit; it and `/remove` spare what the player may not damage and NPCs of plugins | the limit would mean nothing; animals and shopkeepers of others |
| Replacing, moving and deleting schematics of others needs `souledit.schematic.overwrite` | a file that is gone has no undo |
| `/schem load <address>`, `#fullcopy[<address>]`, `//image` and brushes take web addresses only from servers the operator names, with `https` and the permission `souledit.web`, and not in the WASM build | players could make the server fetch any address, also inside its own network |
| `/schem share` and `/download` send only to a [place of your own](for-operators.md#sharing-builds). None is set | WorldEdit's service is there for WorldEdit |
| `perlin`, `voronoi`, `ridgedmulti` and the noise patterns give similar shapes, not the same ones | our own work |
| Shares in noise patterns and in the mask `#simplex` are shares of the blocks | otherwise some blocks of a list would hardly show |
| Colour patterns know the 61 tones of maps and are coarser, until you [make a table](for-operators.md#finer-colours-for-colour-patterns) | nothing extracted from Minecraft is in the plugin |
| Patterns and masks look at most 128 blocks away, `//deform` fetches blocks from at most 65,536 chunks, veins of `//ore` have at most 1,000 blocks, caves of `//caves` lead at most 16 chunks away | memory and speed |
| `pos1` in patterns needs a loaded chunk nearby | loading one for a single word would hold up the server |
| Formulas stop after a number of steps, not after a time, so there is no `//timeout` | the same formula gives the same result on a busy server |
| No blocks are forbidden by default | they are set silently, so they neither drop nor cause lag |
| Mistakes show what you typed with the faulty place marked | it says where to look |
| Messages have a look of their own, with `SoulEdit »` in front. The sections `messages` and `colors` in `config.toml` change it | all our plugins look the same |
| `/brush spline` draws a curve through the points you click; with `-o` it joins the lines and loops of blocks you click with a hull, which FastAsyncWorldEdit documents without a flag | most use the curve |
| What a click with a tool or brush has done stands above the hotbar; `messages.clicks = "chat"` puts it into the chat | many clicks would push everything else away |

Section 20 of the [specification](specification.md#20-differences-from-the-originals) has all of it in detail, also what we chose where the public documentation leaves something open.

## Not there yet

| What | State |
|---|---|
| Contents of chests and entities from before Minecraft 1.9, in `.schematic` files and for `/restore` | not planned: Soulshale upgrades them from 1.9 on. The blocks and the text on signs come, and so does what is stored as in 1.9; the answer counts the rest |
| `//regen`, `//feature`, `//structure`, `/brush feature` in the WASM build | need [a grant](for-operators.md#the-wasm-build): the generator takes the server's time and memory |
| `/delchunks`, `/restorechunks` in the WASM build | need [two grants](for-operators.md#the-wasm-build): they delete what players have built |
| `/restore` from the server's own backups in the WASM build | needs [a grant](for-operators.md#the-wasm-build): backups hold everything players have built and stored |
| The action `item` of `/brush paint` and `/brush apply` | not planned: what an item changes cannot be known beforehand, so neither limits, protection nor `//undo` could cover it |
| Scripts (`/cs`) | open: those there are call WorldEdit's own classes, so they would not run here |
| `//setblocklight`, `//setskylight`, `//removelight` | not planned: the server computes light itself. The block `light` does it: `//replace air light[level=12]` |
| `/asset` | not planned: it sends to a service of FastAsyncWorldEdit |
| `/cfi`, `//reorder`, `//watchdog`, `//timeout`, `//tips`, `/we trace`, `threads` | not planned: not working there either, or for the inner workings of the other programs |

Section 21 of the [specification](specification.md#21-after-the-first-version) gives the reasons.
