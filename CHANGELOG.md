# Changelog

Versions follow [SemVer](https://semver.org); below 1.0 a breaking change raises the middle number.

## 0.7.0

- **Needs Soulshale 0.1.0-beta.45 or newer.** On beta.44 this version does not start. The WASM build needs WebAssembly layer 0.1.10 or newer.
- **`/delchunks` keeps homes in the WASM build too:** with `chunks.keep-homes` switched on it leaves out the chunks around beds, respawn anchors and the places where players have died or left the game, also of players who are offline.
- **`/delchunks` deletes nothing while files of players cannot be read,** if `chunks.keep-homes` is switched on, and says how many: nobody knows where these players have their homes. Before, their homes counted as free. The log of the server names the files. This holds for both builds.
- **Fixed: `/delchunks` deleted the chunks around the spawn of an extra world or of the Nether,** if a plugin such as SoulWorlds had set it there. `chunks.keep-spawn` keeps them now, in both builds. `/restorechunks` brings such chunks back.

## 0.6.0 (2027-01-01)

- **`/delchunks` and `/restorechunks` work in the WASM build,** once an operator has typed `/wasm grant souledit trim.delete` and `/wasm grant souledit trim.manage`. With `chunks.keep-homes` switched on it deletes nothing and says so: it does not learn where beds are and where players have died or left the game.
- **The pages in SoulPanel are no longer a draft:** SoulEdit and SoulPanel now talk over version 1.0 of their interface, to which later versions only add. Each can be updated on its own, and SoulPanel 0.1 still shows the pages.

## 0.5.0 (2026-12-31)

- **Needs Soulshale 0.1.0-beta.42 or newer.** On beta.41 this version does not start. The WASM build needs WebAssembly layer 0.1.7 or newer.
- **`//fixlighting` computes the light of the selected chunks anew,** for worlds from other programs with dark or bright spots that stay. It takes the permission `souledit.region.fixlighting`, loads the chunks it needs, and changes no blocks, so there is nothing to undo. The server works in the background; the answer says for how many chunks.
- The preview of a large brush goes away with less work for the server.
- `//regen`, `//feature` and `//structure` leave no items on the ground any more where a plant or a dripstone cannot stay. Blocks with contents still drop them.

## 0.4.0 (2026-12-28)

- **Needs Soulshale 0.1.0-beta.41 or newer.** On beta.40 this version does not start. The WASM build needs WebAssembly layer 0.1.6 or newer.
- **The WASM build says at the start which grants are missing** and what does not work without them, and `/wasm info souledit` lists them.
- **`/restore` and `/snapshot` in the WASM build read the backups that the server makes,** incremental ones and `.zip`, once an operator has typed `/wasm grant souledit backups.read`. Until then it finds only those in its own folder, as before, and says so. For chunks that stay as they are it says why and what an operator can do about it. Chunks from older versions of the game that the server has upgraded come back, too.
- **`/restore` reads backups from Minecraft 1.2 on,** from before the blocks had names: blocks, chests, signs, with `-e` entities and with `-b` biomes. What chests hold and most entities come from 1.9 on; the answer counts what is missing from older ones. Fences, panes, walls and stairs join with `//perf neighbors on`, or by `//update` afterwards. The WASM build needs the grant `data.upgrade`.
- `.schematic` files from before Minecraft 1.8 keep the flowers in their pots, and all text on their signs, also numbers and what is in quotation marks.
- Times in the edit log and in the names of backups are those of the server's clock, in the WASM build too. It took UTC before.
- `souledit.preset.builder` costs one question to the permission plugin for all it brings, instead of one for each permission.
- An RCON client reads all answers to its commands, also how an edit ended if that takes no longer than 5 seconds.
- **`//regen` brings back the ground as the world was generated,** with trees, ores and structures, with `-b` the biomes too, with another seed if you name one, and with `-c` only into the clipboard. Springs flow again and fences join. The server generates it beside its ticks; protection, masks, limits and `//undo` work as with every edit. The limit `max-regen-chunks` is 4096, and `chunks.regen-side` sets how many chunks are made together. The WASM build needs the grant `worldgen.areas`. [How it works](docs/for-operators.md#generating-chunks-anew-features-and-structures)
- **`//feature` and `//structure` place what the game generates,** such as `//feature amethyst_geode` or `//structure village_plains`, also from data packs, with chests, spawners and villagers, and one `//undo` takes all of it back. `/brush feature` scatters features on the ground. The WASM build needs the grant `worldgen.areas`.
- Long patterns are read faster, a third less work for one with 200 blocks: for commands, brushes and other plugins that call SoulEdit.
- The pages in the browser can be translated like all other texts: titles, explanations, refusals and questions. They answer in the first language of the browser if there is a file for it in `lang/`. The configuration file stays English.
- An agent or plugin that asks for a player who has only just joined is told that their session is still being loaded and to try again (`busy`), no longer that they are not in the game.

## 0.3.0 (2026-12-27)

- **Needs Soulshale 0.1.0-beta.40 or newer.** On beta.39 this version does not start. The WASM build needs WebAssembly layer 0.1.5 or newer. SoulEdit finds plugins with patterns, masks and brushes also if it is switched on while the server runs, without `/souledit reload`.
- **Your own languages:** put `<language>.json` into `plugins/souledit/lang/`, and players whose game is set to it read SoulEdit in it, with numbers and plurals as usual there. SoulEdit itself comes in English. [How to add a language](https://github.com/hthoene/SoulKit/blob/main/docs/translating.md)
- The new setting `messages.default-language` says what players read whose own language has no texts, such as `de` for `lang/de.json`.
- `//history`, `/tool inspect` and `/snapshot list` say more exactly how long ago something was, such as `2 d 7 h ago`. The times of `//frb` and `/delchunks -o` are typed as before, `1w3d`; behind a number the units are suggested, and a missing one is named. Your own texts under `history.edits.seconds`, `minutes`, `hours` and `days` no longer count: these are `common.ago` and `common.span.…` now.
- `souledit.preset.builder` gives builders everything harmless on a creative server with one permission. What you deny to a player stays denied, and it can hold in one world only. [What it brings](docs/reference.md#for-builders).
- `//perf neighbors on` lets the blocks around your edits react once an edit is through: fences connect, water flows, sand falls, redstone switches. `side-effects.neighbors = true` makes that the default for everybody, and `//update` does it for a selection. `//undo` takes back the edit, not what the blocks around did then.
- `/schem load` reads `.schematic` files from before Minecraft 1.13 with their blocks, chests, signs and entities. Fences, panes, walls and stairs join when you paste with `//perf neighbors on`, or by `//update`. Contents and entities come along from Minecraft 1.9 on; what is older or broken is left out by itself, and the message counts it. The WASM build needs the grant `data.upgrade`.
- `brushes.json`, the brushes saved for everybody, is no longer written over when you edit it while the server runs: `/souledit reload` reads it, and what a newer version of SoulEdit has written into it stays.
- The mask `#opacity[1][14]` finds blocks by how much light they take, from 0 for air and glass to 15 for stone.
- `/butcher`, `/remove` and other edits tell protection plugins which type an entity has: a region that spares animals does not spare monsters, and one can protect item frames and minecarts by their own rules.
- **AI agents can build:** with [SoulMCP](https://github.com/hthoene/SoulMCP), or any plugin that follows the same agreement, an agent looks at an area, builds in steps that one undo takes back, copies, pastes, uses schematics, and undoes and repeats its own builds. What belongs to somebody in SoulGuard or SoulPlots is left out unless a person agrees. The new setting `api.max-changed-blocks-of-agents` (5000000) limits a build. [For operators](docs/for-operators.md#ai-agents-that-build).
- **Agents can build for a player, within an area, and with biomes and entities.** For a player who has allowed it an agent builds as they would themself, with their limits, regions, plots and undo, but without rights of operators. The plugin that lets the agent in says so, by version 1.4 of the agreement for agents. A step can set a biome or paste the entities and biomes of a clipboard. A region or plot claimed while a build runs now counts, too.
- **An agent changes nothing where it is not known what is protected.** Without `services.provide` for the WASM build of SoulGuard or SoulPlots, an agent that built for a player also built in the regions and plots of others. Without `plugins.call.soulguard` or `plugins.call.soulplots` for the WASM build of SoulEdit, it could do so without a player, too. Now it is refused and reads which grant is missing. The native builds were not affected.
- **The settings and the limits of groups as pages of SoulPanel,** as a draft: the pages may still change in any release. All settings stand under a title in six groups, with range, unit, explanation and default. Groups (`souledit.limit.<name>`) are made, changed and removed there, and what a group does not set shows the value for everybody. A change counts at once, like after `/souledit reload`, or says that it waits for a restart. It stands in `config.toml`, and what somebody has changed there by hand meanwhile is not written over. Without SoulPanel nothing changes. [For operators](docs/for-operators.md#pages-in-soulpanel).
- **A group with a dot in its name needs quotes:** `[limits."vip.gold"]`. Without them it was taken for the same group before; now `/souledit reload` and the start name it as a mistake.
- **`/se reload` says which changed settings wait for a restart:** those of `[engine]` and `clipboard.memory-mb`. `docs/reference.md` names unit, "none" and restart beside each setting. What is wrong with an address in `web.destinations` is told without details, since the address can hold a secret.

- **A new world under an old name has a history of its own.** After deleting a world and making one with the same name, `//undo` and `//frb` wrote blocks of the old one into it. Now edits and deleted chunks belong to the identity of a world. Once the old world is back, so is its history, also under another name, such as after `/worlds restore … as <name>`. If a world has lost its identity in a move, the console says so and `/souledit takeback <world>` brings the history back. The edits so far belong to the worlds that are there at the first start; nothing has to be converted. More in `docs/for-operators.md`.
- **New ground has a history of its own, too.** After `/worlds regen` of [SoulWorlds](https://github.com/hthoene/SoulWorlds), or when it brings back an earlier state of a world, `//undo` no longer writes blocks of the former ground into the new one. Once the former ground is back, so is its history.

For authors of plugins. What other plugins use already stays as it is.

- **Selections of every kind:** the functions `selection.get` and `selection.set` read and set what a player has selected, spheres, cylinders, ellipsoids and convex bodies included. Only a `fuzzy` selection cannot be set, since its blocks come from a search.
- **The event `souledit:selection`** tells that a selection has changed, by clicks, commands or a plugin. Without a listener clicking costs what it did.
- Plugins in Java use all of this, too; `examples/arena/java` shows how. The interface `souledit` has version 1.1. The placeholder `%souledit_selection%` and the event `souledit:select` stay.

## 0.2.1 (2026-12-25)

Three corrections for servers on which players pay for blocks (`[inventory] enable = true`) or that use `blocks.disallowed`. If yours is one of them, update soon. Nothing else has changed.

### Before you update

- **Nothing to convert:** `config.toml`, histories, clipboards and schematics of 0.2.0 go on working. Put the new file in place of the old one and start the server again. Needs Soulshale 0.1.0-beta.39 or newer, as 0.2.0 did.
- If you have listed containers under `never`, set `free = []` or taken `souledit.region.move` away because of these faults, you can undo that afterwards.
- `blocks.disallowed` now holds for pasting, stacking and all other edits, too. Whoever is to go on placing such blocks needs the permission `souledit.anyblock`.

### Fixed

- **`//undo` no longer doubles items.** Whoever paid for blocks could turn a filled chest with `//replace`, take the items out, and `//undo` filled the chest again. The same went for every block that holds something, for copper chests that were waxed or scraped, and for minecarts with chests, item frames and armour stands after `//move -e`; also with `//redo`. Now a block or entity that is still there keeps what is in it at that moment. Without payment `//undo` goes on restoring contents as they were.
  *Until you update:* list what holds items under `never`, such as `never = ["chest", "trapped_chest", "barrel", "#minecraft:shulker_boxes", "#minecraft:copper_chests", "hopper", "dispenser", "dropper", "furnace", "blast_furnace", "smoker", "brewing_stand", "crafter", "decorated_pot", "chiseled_bookshelf", "#minecraft:wooden_shelves", "#minecraft:campfires", "lectern", "jukebox"]`, and take the permission `souledit.region.move` from those who pay. Edits made before can still be undone, so clear the histories of those players with `/clearhistory <player>`.
- **`blocks.disallowed` holds for everything that places blocks,** not only for patterns that name them: pasting, `#clipboard` and `#fullcopy`, schematics, stacking, moving, brushes, images, `/restore`, `//redo`, and what other plugins do for a player. Such blocks are left out, and the message names them. `//undo` still brings back what was there. Lava costs nothing with `[inventory]`, so one copied block of it was enough to fill a hole with it although it was forbidden. With `water` in the list waterlogged blocks come without their water, and water plants such as kelp stay out, where there was no water before.
  *Until you update:* set `free = []`; then nobody who pays can place water, lava or fire.
- **Items from an `//undo` no longer vanish when the player dies.** They come after the respawn, also when the player leaves or the server stops before that.

### Known limits

- After a crash of the server `//undo` can in rare cases still bring back old contents of a container, if somebody has broken and placed that block again by hand since the edit.
- The known limits of 0.2.0 remain.

## 0.2.0 (2026-12-25)

Several clipboards, any angle, transforms, backups with `/restore`, a preview for brushes, paying with items, files from the web and functions for other plugins. The files of 0.1.0 (`config.toml`, histories, clipboards, schematics) go on working.

### Before you update

- **Needs Soulshale 0.1.0-beta.39 or newer,** as 0.1.0 did. The WASM build needs WebAssembly layer 0.1.4, which beta.39 brings along.
- **`/worldedit`, `/we` and `/fawe` are gone:** type `/souledit` or `/se`, such as `/se reload`, also in command blocks, menus and scripts. `commands.familiar-names` now only says whether the tools also answer without `/tool`, such as `/tree`. All other commands stay.
- Containers that a schematic holds without their contents are empty after `//paste`. Before, they kept what the container in their place had.
- **Messages look different:** `SoulEdit »` stands in front, text is grey, values are white, and what you can click or type is gold. In `[colors]` former defaults give way to the new ones; what you have set stays, and your old file is kept as `config.before-2.toml`. The log names set colours that no longer exist: `heading-line`, `description`, `label`, `place` and `schematic`. `messages.prefix` changes the name in front, or leaves it out.
- **Your own texts** in `lang/` stay, but some have fewer values now: `common.confirm`, `schematic.load.done`, `schematic.load.with-entities`, `schematic.loadall.one`, `schematic.loadall.done` and `snapshot.chosen` name their command themselves. What stands between backticks can be typed or clicked.
- A click on `//confirm`, a shape, a snapshot or a switch only writes the command into the chat field; you send it yourself.
- The new settings come into your `config.toml` by themselves at the first start. What reaches out of the game or costs players something is off until you set it: files from the web, sharing builds and paying with items.
- **Other plugins may have SoulEdit edit** from now on. `api.enabled = false` switches that off, `api.denied-plugins` shuts single ones out.

### Known limits

- **After a change of biomes alone, a crash can lose more than that change.** On Soulshale 0.1.0-beta.39 a chunk in which only biomes were changed, with `//setbiome`, `//replacebiome` or the biome brush, may be saved only when it unloads. If the server crashes before that, the biomes are as before, and what was built in that chunk afterwards can be missing too. A normal stop saves everything. The fault is Soulshale's and is fixed after beta.39.
- **Not there yet, waiting for Soulshale:** updates of the blocks around an edit (`//update`, `//perf neighbors`), the mask `#opacity`, one permission for all that builders need ([a list to copy](docs/for-operators.md#a-set-for-builders)), `.schematic` files from before Minecraft 1.13, `//regen`, `//feature` and `//structure`. [The whole list](docs/from-worldedit.md#not-there-yet)
- The known problems of 0.1.0 with Soulshale 0.1.0-beta.39 remain: black patches after large edits, `//copy` and `//count` right after an edit in new terrain, and the line `a callback failed: status 3` of the WASM build. [What they are](CHANGELOG.md#010-2026-12-24)
- Java plugins that need WorldEdit do not find it with SoulEdit.

### Clipboard and schematics

- Several clipboards at once: `/schem loadall <folder>` loads all schematics of a folder, and each `//paste` or stroke of a clipboard brush takes one of them at random, with `-r` turned at random too. `//rotate` and `//flip` turn all of them, `/schem unload` takes one out, `/schem clear` all. The limit `max-clipboards` is 100.
- `//place` pastes the clipboard as it was copied, whatever `//rotate` and `//flip` have done. `//lazycopy` and `//lazycut` copy and cut with entities.
- `//rotate` takes any angle, also `22.5`, without gaps in the result; several turns add up, so four times 45 is exactly 180. `//revolve` takes any count from 1 to 360. Quarter turns are as exact and fast as before.
- The pattern `#fullcopy` puts a whole build at every block a command or brush touches: your clipboard, a schematic, or a random one of a folder, as in `/brush scatter #fullcopy[trees/][true]`. `[true][true]` behind the name turns and mirrors each at random. Its air is left out.
- `/schem load` reads `.litematic` files of the client mod Litematica from Minecraft 1.13 on: all regions with chests, signs and entities, upgraded if they are of an older version. Saving stays with the other formats.
- `/schem list` takes `mine`, `global` and `-f <format>`; `/schem show` is another name of it. `/schem delete *` deletes all schematics you have saved, after `//confirm`.

### Files from the web

- `/schem load`, `/schem loadall`, `//image`, `/brush populateschematic`, the pattern `#fullcopy` and the brushes with images take web addresses, such as `/schem load https://example.com/house.schem`: only with `https`, the permission `souledit.web` and from servers named in `web.allowed-hosts`, which is empty by default. Servers in your own network are never asked. For players without `souledit.nbt`, command blocks, signs that run commands and the like come without their commands. [How it works](docs/for-operators.md#files-from-the-web). Native build only.
- `/schem share` and `/download` send the clipboard to a place of your own and show players the link. [What has to answer there](docs/for-operators.md#sharing-builds); none is set by default. Native build only.

### Backups and who changed what

- `/restore` brings the selection back from a backup of the world, with `-b` its biomes and with `-e` its entities; `/undo` takes it back. `/snapshot list` shows the backups, `/snapshot use`, `sel`, `before` and `after` choose one, also with dates such as `"last friday"`, and `/souledit tz` sets your time zone for them.
- It reads Soulshale's own backups, also the incremental ones, copies of folders, `.zip`, `.tar`, `.tar.gz` and `.tar.zst`, from Minecraft 1.13 on. The new settings are in `[snapshots]`; the folder is `backups` by default. The WASM build sees only backups in its own folder. Region files of Soulshale's own format are read with the ending `.swr` and with `.vwr`, which they had up to 0.1.0-beta.39.
- `/tool inspect` (`//inspect`) tells which edits have changed a block, with player, age and command: right click asks about the block, left click about the free place at its side. `tools.inspect-lines` sets how many are listed.
- `//frb <player> <radius> <time>` takes back what a player, or with `*` anybody, has changed around you in that time, such as `//frb Alex 20 3d4h`. What somebody has changed since stays, and `//undo` takes the rollback back. It also finds the edits from before this version, as long as they are in a history.

### Edits, transforms and patterns

- `//gtransform` moves, turns, scales or scatters what all your edits place, `/transform` what the brush in your hand places: `#offset`, `#spread`, `#rotate`, `#scale`, `#pattern`, `#linear` and `#linear3d`, also several at once as `#rotate[0][45][0]&#offset[0][5][0]` or one at random for each block. `/transforms` lists them with examples.
- `//caves` digs a network of winding tunnels and rooms into the selection. Water, lava and the blocks next to them stay, and so does what the new setting `caves.keep` lists, by default bedrock. The defaults of its ten numbers are in `[defaults]`.
- `//image <image> [randomize] [complexity] [width,height]` lays a PNG file from the folder `heightmaps` on the ground as pixel art, in the blocks whose colours fit best, its upper edge in the north. See-through parts leave the blocks. A table of block colours makes the result much better.
- `#anglecolor` darkens the ground the steeper it is. The mask `#brightness[1][15]` finds blocks that give light, `#surfaceangle[30][90][3]` the top three blocks of steep ground. `#saturate` and `#averagecolor` take a fourth value for how strongly the colour counts, and `#~` is short for `#relative`.
- Finer colours for `#color`, `#lighten`, `#darken`, `#saturate`, `#desaturate` and `#averagecolor`: with `scripts/block-colors.py` you make a table of block colours from your own copy of the game, and `max-complexity` works with it. [How to do it](docs/for-operators.md#finer-colours-for-colour-patterns). Without a table the colours of maps stay.
- Colour patterns no longer put chorus flowers, which vanish, mangrove roots, waxed copper grates, pistons, budding amethyst and reinforced deepslate.

### Brushes

- `/visualize` (`/vis`, `/scroll visual`) shows only you what the next click with your brush changes: 1 a block at the target, 2 all blocks that would change in glass, with the same random choices as the click. `brush.preview-block`, `preview-ticks` and `preview-blocks` adjust it.
- `/brush spline <pattern> -o` joins whole shapes: click several lines or loops of blocks, then the last one again, and a smooth hull connects them, such as a tube, a trunk or a tail. `brush.outline-reach` sets how far an outline may reach from your click.

### For the server

- Players can pay for blocks with items: with `inventory.enable = true` an edit places only what the player has in the inventory, lists what was missing, and `//undo` gives the items back. `give-back`, `free`, `never` and `free-in-creative` adjust it, and `souledit.inventory.unrestricted`, which operators have, edits for nothing. It is off by default. [How it works](docs/for-operators.md#building-with-items-from-the-inventory).
- Players with the client mod WorldEdit CUI see their selection in every shape without `//drawsel`. `outline.client-mod = false` switches it off, `/souledit cui` greets the mod again. Nothing is sent to players without it.
- `/souledit report` writes a file to attach when you ask for help: versions, changed settings, running edits and the last errors, without names of players, addresses or paths. It is not sent anywhere.
- `//nbtinfo` shows the data of the block you look at, and a click copies it; it needs `souledit.nbt`. `//getlighting` tells the light there and where you stand. `//registry block_tag log` finds ids and tags of anything the server has a list of.
- `log.file` names a file that gets the commands of `log.commands` with their time. `butcher.max-radius` bounds `/butcher` and `/brush butcher` for everybody.
- `-o` of `/delchunks` also takes years, `1y`.

### Other plugins

- **Other plugins can have SoulEdit edit,** whether native, WASM or Java: fill and replace with any pattern and mask, for themselves or for a player with protection, limits and `//undo`, ask how far an edit is, cancel it, take it back and repeat it. They load and save schematics, copy areas, paste, turned by any angle if they like, put clipboards together block by block, and hand them to players or take them over. Authors take the crate `souledit-api`; the [reference](docs/api.md) lists all functions, `examples/arena` is a whole plugin. The new settings are in `[api]`.
- **Patterns and masks of other plugins:** a plugin can add its own, and everybody types them like ours, as `#name[argument]` or `#plugin:name[argument]`, in every edit, brush and `//gmask`. `/patterns` and `/masks` list them with the name of their plugin.
- **Brushes of other plugins:** `/brush name` or `/brush plugin:name` binds one, and size, material, masks, transforms, `/visualize`, limits, protection and `//undo` work as with ours. No tick waits for the plugin. Players need `souledit.brush.plugin`.

## 0.1.0 (2026-12-24)

The first version: world editing with the commands builders know from WorldEdit and FastAsyncWorldEdit. [Installation and first steps](README.md), [reference](docs/reference.md), [changing over from WorldEdit or FastAsyncWorldEdit](docs/from-worldedit.md), [for server operators](docs/for-operators.md).

- **Still very untested,** and actively developed. Back up your worlds, and please report what does not work as an [issue](https://github.com/hthoene/SoulEdit/issues).
- **Needs Soulshale 0.1.0-beta.39 or newer;** 0.1.0-beta.38 is too old. The WASM build needs the WebAssembly layer 0.1.4, which beta.39 installs by itself.
- **Take the native build, `souledit.soul`.** The WASM build does the same, but computes on one thread and with less memory.
- **Not there yet:** `.schematic` and `.litematic` files, `//regen`, `//feature`, `//structure`, and updates of the blocks around an edit (`//perf neighbors`). Java plugins that need WorldEdit do not find it with SoulEdit.
- **Known problem: black patches after large edits.** On Soulshale 0.1.0-beta.39, players who watch a large edit can keep patches of black light, above all where something is built into a large pit later. Only what they see is wrong, not the world: leave the server and join again. The fault is Soulshale's and is fixed after beta.39.
- **Known problem: `//copy` and `//count` right after an edit in new terrain.** If the edit has just generated chunks far from all players, Soulshale 0.1.0-beta.39 can take some of them for never generated for a few moments, until they are saved. They are left out then, and a message says how many. Wait a few seconds and repeat the command. The world itself is right, and edits are not affected.
- **Known problem of the WASM build:** when a scoreboard or another plugin asks for a placeholder SoulEdit does not have, such as a misspelt one, the console shows `a callback failed: status 3` each time. It does no harm. The fault is the WebAssembly layer's and is reported.

### Commands in general

- `/souledit version` shows version, build and server, `/souledit status` which edits run and wait, how fast they are and what they cost in time per tick, memory and disk, `/souledit reload` reads settings and texts again.
- `//help` lists the commands and explains each one; `/searchitem` finds blocks and items.
- `//wea` switches whether protected areas hold up your edits, for whoever has `souledit.bypass.regions.switch`.
- `//fast`, `//limit`, `//perf`, `//world`, `/placement` and `/toggleplace` change how your edits work, `//confirm` runs a command that asked first.
- `/patterns` and `/masks` list all patterns and masks and explain each with an example.
- `//calc` calculates a formula with variables, loops and functions. Masks and patterns take formulas too: `=y<64`, `=(x+z)%2<1?1:3`.

### Selection

- `//wand` gives the selection wand; `//pos1`, `//pos2`, `//pos`, `//hpos1`, `//hpos2` and `//chunk` select without it. `/toggleeditwand` switches the wand off and on.
- `//sel` switches between cuboid, extend, poly, ellipsoid, sphere, cyl, convex and fuzzy; `//expand`, `//contract`, `//shift`, `//outset` and `//inset` change the selection, `//size` describes it. The shape `fuzzy` selects all connected blocks of the clicked kind or, as `fuzzy=<mask>`, all that match.
- `//wer` selects the region a protection plugin lets you edit, such as your own region of SoulGuard.
- `//drawsel` shows the outline of your selection. Only you see it, and no client mod is needed.
- `//count` counts the blocks of the selection that match a mask, `//distr` lists which blocks it is made of, with `-c` those of the clipboard, and `//trim` shrinks it to what is built there. They load the chunks they need, without generating new ones.

### Edits, undo and limits

- Edits load the chunks they need by themselves, without holding up ticks, and generate those that never were; `chunks.generate-missing = false` leaves them out.
- `/undo` and `/redo` take edits back and repeat them, several at once with `/undo 5`, also after a restart of the server. The contents of chests are kept. `/clearhistory` deletes the history. With `//fast on` edits cannot be undone. `max-history-days` and `max-history-mb` hold for operators and the console too.
- `/undo` also takes back biomes set with the pattern `$<biome>`.
- `//history` lists the edits you can undo.
- `//gmask <mask>` limits all of your edits to matching blocks: commands, brushes, tools and the super pickaxe; `//gsmask <mask>` limits which blocks they place. Without a mask they are off again. Both last over a restart, `//limits` shows them, and an edit that changes nothing because of them says so.
- Limits per group: the limits of `[limits.<name>]` replace those of `[limits.default]` for players with `souledit.limit.<name>`, so a group can also be stricter; with several groups the most generous value counts. `//limits` shows a player what holds, `//limits <player>` an operator that of others.
- `/undo`, `/redo`, `/clearhistory` and `//cancel` suggest the players in the game and mark a name that is not among them.

### Blocks of the selection

- `//walls` and `//faces` set the sides of the selection, `//overlay` covers its surface. `//move` moves the selected blocks and `//stack` repeats them, with the contents of chests and the texts of signs, with `-e` entities and with `-b` biomes.
- `//smooth` evens out the terrain in the selection, `//snowsmooth` also shows its heights with layers of snow, and `//naturalize` turns the ground into grass, dirt and stone; `naturalize.ground` in `config.toml` says what counts as ground.
- `//lay` replaces the surface of the selection, `//center` sets its middle, `//hollow` leaves a shell of what is in it, `//line` and `//curve` draw through its points.
- `//deform` moves blocks by a formula, from the world or with `-l` from the clipboard. `//fall` lets blocks fall, `//revolve` repeats the selection around you.
- `//forest` and `//flora` let trees and plants grow on the ground of the selection.
- `//setbiome` and `//replacebiome` change biomes block by block, `/biomeinfo` shows those of the selection, `/biomelist` all of the server. Changed biomes count for `max-changes` and in the messages.

### Clipboard and schematics

- `//copy`, `//cut` and `//paste` copy, move and repeat builds, with the contents of chests and the texts of signs. `//rotate` and `//flip` turn and mirror them in between, `/clearclipboard` empties the clipboard, `//size -c` describes it, and the pattern `#clipboard` repeats it. `-e` takes entities along, `-b` biomes. The clipboard outlasts a relog and a restart. `clipboard.memory-mb` limits the memory for all of them; what does not fit goes to disk, up to `clipboard.max-file-mb` for each.
- `/schem save` and `/schem load` keep builds as files that other editors read, with the contents of chests, entities and biomes: Sponge versions 3 and 2 and Minecraft's structure files, version 1 for loading. `/schem list`, `/schem move` and `/schem delete` look after the files, `/schem formats` lists the formats. Files of older versions of the game, from Minecraft 1.13 on, are upgraded with all that is in them; `load-older`, `upgrade-workers` and `upgrade-memory-mb` set whether and how fast, and `//cancel` ends it. History and saved clipboards also survive an update of the game. `[schematics]` in `config.toml` sets the folder, a folder for each player and links; `max-schematics` and `max-schematic-mb` limit what a player keeps.

### Shapes, nature and surroundings

- `//sphere`, `//cyl`, `//cone` and `//pyramid` build shapes where you are, `//hsphere`, `//hcyl` and `//hpyramid` hollow ones. `//generate` (`//g`) builds any shape from a formula and can choose the blocks with it, `//generatebiome` sets the biome in one.
- `/forestgen` lets trees grow around you, `/pumpkins` puts pumpkin patches there. `//ore` puts veins into the selection, `//ores` those of all usual ores; the section `[ores]` of `config.toml` lists them.
- `//fill` and `//fillr` fill holes, `//drain` removes water and lava, `/fixwater` and `/fixlava` make still sources of flowing ones.
- `/removeabove`, `/removebelow` and `/removenear` remove blocks around you, `/replacenear` replaces them. `/snow`, `/thaw` and `/green` change the ground, `/extinguish` puts out fires.
- `/butcher` removes hostile mobs, others too with its flags, and `/remove` things such as items, arrows and boats; `/undo` brings them back with their data. NPCs of plugins stay, and so do mobs a protection plugin guards, also with the brush `butcher`. `butcher.default-radius` sets the radius when none is typed.
- `/chunkinfo` tells about the chunk you are in, `/listchunks` lists those of the selection.
- `/delchunks` deletes the chunks of the selection, with `-o 30d` only those not saved for that long, and the server generates them anew. It asks for `//confirm` first and tells how many chunks stay and why. `/restorechunks` brings them back within 14 days, as long as nobody has been there. Both need the native build. [More for operators](docs/for-operators.md#deleting-chunks).
- `/thru` goes through a wall and `/jumpto` to the block in view. `//wand -n` gives a wand that does both.
- `/ascend` and `/descend` go up and down by floors, `/ceil` goes to the ceiling and `/up` straight up. Glass below your feet or flight keeps you there; `navigation.hold` in `config.toml` says which, `-g` and `-f` choose for once. `/unstuck` gets you out of a block.

### Brushes and tools

- `/brush sphere`, `/brush cylinder` and `/brush smooth` bind a brush to the item in your hand; a right click works wherever you look, also while a huge edit runs. `/mask`, `/material`, `/size`, `/range` and `/tracemask` change the brush, `/brush none` removes it. Brushes are kept over a restart.
- More brushes: `set` fills a shape, `surface`, `splatter` and `scatter` paint the ground, `raise`, `lower`, `gravity`, `erode`, `dilate`, `morph` and `blendball` shape terrain, `line` and `spline` draw from click to click, `forest` lets trees grow, `biome` sets the biome, `extinguish` puts out fires and `butcher` removes hostile mobs, others too with its flags.
- The rare brushes: `height`, `heightmap`, `flatten`, `cliff`, `pull`, `deform`, `snow`, `snowsmooth` and `layer` shape and cover terrain, `stencil`, `paint`, `apply`, `recursive`, `circle`, `rock` and `shatter` paint and build, `surfacespline`, `catenary` and `sweep` draw from click to click, `copypaste` and `populateschematic` place objects, `command` and `scattercommand` run commands with the player's own rights. Images are PNG files in `plugins/souledit/heightmaps/`.
- `/primary` and `/secondary` give each mouse button a brush, `/smask` says which blocks a brush may place, `/target` where it works, `/scroll` what the mouse wheel changes. `/savebrush`, `/loadbrush`, `/deletebrush` and `//listbrush` keep brushes under a name, with `-g` for everybody.
- A brush in the off hand: `-h` with the brush settings means the item there, and it works while the main hand holds no block, brush, tool or wand. `/targetoffset` moves the target up or down, and with `/scroll clipboard <folder>` the mouse wheel chooses the schematic to paste.
- `/brush clipboard` pastes the clipboard at every click, with `-r` turned at random, with `-e` and `-b` entities and biomes too.
- `/tool` binds tools to the item in your hand: `tree`, `repl`, `cycler`, `floodfill`, `deltree`, `stacker`, `lrbuild`, `info`, `selwand`, `farwand` and `navwand`. `/tool none` removes them. The short names, such as `/tree`, work too unless `commands.familiar-names` is off.
- `//` switches the super pickaxe on, with which a left click breaks blocks at once; `/superpickaxe single`, `area` and `recursive` choose how many. Broken blocks drop their items unless the settings say otherwise.

### Patterns and masks

- Patterns and masks take blocks from the player: `hand`, `offhand` and `slot1` to `slot9` stand for the block of an item, `pos1` for the one at the first position, with its state and data. Brushes and tools keep the blocks they were given.
- More patterns: noise (`#simplex`, `#perlin`, `#voronoi`, `#rmf`), colours (`#color`, `#lighten`, `#darken`, `#saturate`, `#desaturate`, `#averagecolor`), `#all`, `#linear2d`, `#surfacespread`, `#solidspread`, `#relative`, `#!x`, `#!y`, `#!z`, `#buffer` and `#buffer2d`. More masks: light (`#light`, `#skylight`, `#blocklight`, `#haslight`, `#nolight`), slope (`/[0d][45d]`), distance (`{[2][8]`), `#simplex`, `#wall`, `#clipboard`, `#xaxis`, `#yaxis` and `#zaxis`. `patterns.fixed-noise` decides whether noise has the same patches in every edit.
- Data of block entities in patterns, such as `chest{Items:[]}`, needs the permission `souledit.nbt`.

### Settings and messages

- Settings are in `plugins/souledit/config.toml`. Texts can be changed and translated in `plugins/souledit/lang/`.
- New settings reach an existing `config.toml`: SoulEdit adds them at the start with explanation and default. Your values, comments and order stay.
- Among the settings are blocks nobody may use (`blocks.disallowed`, `souledit.anyblock` allows them), permissions nobody has (`permissions.off`), commands in the log (`log.commands`), results of clicks in the chat (`messages.clicks`), the look of the outline, the layers of `//naturalize`, when progress is shown, how long `//confirm` waits and from how many blocks on an edit asks for it, and the limits of `/tool deltree`, `/tool info`, `/thru`, `/forestgen`, `/pumpkins`, `//flora` and of waiting clicks.
- What commands take for an argument that is left out can be set in `[defaults]` of `config.toml`, such as the radius of `/snow` or the kind of tree of `//forest`. The help shows the values in force, and one above a player's limit is cut to the limit.
- Messages have the colours builders know from WorldEdit: results, hints, mistakes and lists are told apart at a glance. `[colors]` in `config.toml` changes the colour of each kind.
- Whoever points at something clickable in the chat reads what a click does. Colours in `[colors]` can also be bold: `name = "gold bold"`.
- `docs/reference.md` lists all commands, permissions, patterns, masks and settings, `docs/from-worldedit.md` helps with changing over, `docs/for-operators.md` explains limits, memory and disk.

### Other plugins and the WASM build

- Edits, undo and redo leave protected areas untouched when a protection plugin is installed, and tell you how many blocks were skipped. `region-restrictions` in `config.toml` switches this off, `souledit.bypass.regions` skips it for a player.
- Placeholders for scoreboards, tab lists and other plugins: size and volume of the selection, progress and speed of the running edit, waiting edits, blocks changed last, clipboard, limits and more, such as `%souledit_selection_volume%`. [All of them](docs/reference.md#placeholders).
- Your own texts in `lang/` can have placeholders of other plugins, in braces: `{luckperms_prefix}`. What players type is never read as one.
- Other plugins can read a player's selection with the placeholders `souledit_selection` and `souledit_world` and set it with the event `souledit:select`, also in the WASM build.
- Plugins can use the engine as a library, without SoulEdit on the server: the crate `souledit-world` runs edits, and a history file also serves as a backup whose old content is read by section. `crates/souledit-world/examples/clearing.rs` is a whole plugin with it.
- The WASM build works in pieces of 2 ms: a brush appears within one or two ticks, also in the middle of a huge edit, and forests, formulas and floods no longer hold up the server for long. It asks for 128 MiB of memory.
