# For server operators

- [Who may do what](#who-may-do-what)
- [Limits for groups](#limits-for-groups)
- [Tick time](#tick-time)
- [Memory](#memory)
- [What is on the disk](#what-is-on-the-disk)
- [Deleting chunks](#deleting-chunks)
- [Finer colours for colour patterns](#finer-colours-for-colour-patterns)
- [Files from the web](#files-from-the-web)
- [Sharing builds](#sharing-builds)
- [Protected areas and SoulGuard](#protected-areas-and-soulguard)
- [Building with items from the inventory](#building-with-items-from-the-inventory)
- [Other plugins that edit](#other-plugins-that-edit)
- [AI agents that build](#ai-agents-that-build)
- [Placeholders](#placeholders)
- [The WASM build](#the-wasm-build)
- [Switching things off, keeping an eye on it](#switching-things-off-keeping-an-eye-on-it)

All settings named here are in `plugins/souledit/config.toml`, with explanations. `/souledit reload` reads them again; where it says so, a change needs a restart. A mistake in the file is named with its line, and the old settings stay.

## Who may do what

Operators may do everything, everybody else nothing until a permission plugin says otherwise. Each command has a permission of its own: [reference](reference.md#permissions). With a permission plugin that knows wildcards, such as LuckPerms, `souledit.region.*` gives all of an area.

### A set for builders

`souledit.preset.builder` gives what is harmless on a creative server: selecting, editing, clipboard, shapes, brushes, tools, biomes, moving about, their own `//undo`, and loading and saving schematics. [All it brings](reference.md#for-builders).

- **What you deny stays denied.** Whoever has the preset but not `souledit.brush.butcher` in the permission plugin does not get that brush. A permission in `permissions.off` is not given either.
- **It follows your permission plugin:** at once when that says that something has changed, and with every change of world. So a group can have the preset in one world only.
- **Per world, not per place.** SoulEdit gives the permissions for the whole world a player is in. A permission plugin that allows or denies them only in a part of a world does not get asked for them there.
- Whoever has `souledit.*` needs no preset. Operators have everything anyway.
- It needs a Soulshale newer than 0.1.0-beta.44.

It brings none of these, so give them one by one. **Think twice about them:**

| Permission | Why |
|---|---|
| `souledit.limit.unrestricted` | no limits but those of the history |
| `souledit.bypass.regions` | edits in protected areas |
| `souledit.bypass.regions.switch` | the same, switched on with `//wea` |
| `souledit.inventory.unrestricted` | blocks for nothing where others [pay with items](#building-with-items-from-the-inventory) |
| `souledit.nbt` | data in patterns: chests with any items, command blocks with commands. With `souledit.web` also commands in files from the web |
| `souledit.web` | loading files that others have made, once you name servers for it: chests in them are full of whatever items their authors wanted. [What stays out](#files-from-the-web) |
| `souledit.fast` | edits that cannot be undone |
| `souledit.history.*.others`, `souledit.cancel.others` | taking back and stopping what others do |
| `souledit.tool.inspect`, `souledit.history.rollback` | seeing who has changed a block with SoulEdit, and taking back with `//frb <player> <radius> <time>` what somebody has changed in an area |
| `souledit.schematic.overwrite`, `souledit.schematic.others` | replacing and deleting files of others |
| `souledit.brush.preset.global` | saving and deleting brushes for everybody |
| `souledit.tool.cycler.any` | `/tool cycler` on blocks that `tools.cycler-blocks` does not name |

## Limits for groups

`[limits.default]` holds for everybody but operators. A table of its own holds for whoever has the permission with its name:

```toml
[limits.builder]            # souledit.limit.builder
max-changes = 50000000
max-brush-radius = 15

[limits.guest]              # souledit.limit.guest
max-changes = 100000
max-radius = 30
max-history-mb = 50
```

- **The group replaces the default,** so it can also be stricter. What it does not name comes from `[limits.default]`.
- **With several groups** the most generous value of each limit counts.
- **`-1`** means no limit. `souledit.limit.unrestricted` lifts all but `max-history-days` and `max-history-mb`.
- **`//limits`** shows a player what holds, `//limits <player>` an operator what holds for others. With `//limit` players set a lower limit for themselves.

All limits and their defaults: [reference](reference.md#limitsdefault). `confirm.blocks` asks before edits above a size; nobody is asked by default.

## Tick time

Edits are computed beside the ticks and written in slices, at most `engine.tick-budget-ms` (8 ms) per tick and world. They take at most half of what is left of the tick up to `engine.target-tick-ms` (40 ms). The server needs about as much time again on other threads, for light and for sending the blocks.

- **The server stutters while somebody edits:** lower `tick-budget-ms`. Edits take longer then.
- **Edits are too slow, and there is time left in the ticks:** raise it.
- **Edits are too slow and `side-effects.neighbors` is on:** the server updates every changed block one by one then. Switch it off and use `//update` where blocks have to react.
- **`engine.workers`** says how many threads compute, by default half of the processor's cores and at most 8.

These settings need a restart. Measured numbers with their conditions are in the [architecture, section 9.2](architecture.md#92-performance-targets).

## Memory

| What | Setting | Default | WASM |
|---|---|---|---|
| All running edits together, however large they are | `engine.memory-mb` | 256 MB | 32 MB |
| Clipboards of all players together | `clipboard.memory-mb` | 64 MB | 16 MB |

These are upper bounds, not what is taken at once; without work the plugin needs a few MB. What does not fit goes to the disk. The server itself needs memory too for an edit, above all while light changes over large areas.

## What is on the disk

Everything is in `plugins/souledit/`, with the WASM build in `plugins/wasm/souledit/`:

| Folder, file | Holds | Goes away |
|---|---|---|
| `config.toml`, `lang/` | settings and your own texts | never by itself |
| `block-colors.txt` | [finer colours](#finer-colours-for-colour-patterns), if you have made them | never by itself |
| `schematics/` | saved builds | never by itself; `max-schematics` and `max-schematic-mb` limit what a player saves |
| `sessions/<uuid>/` | selection, brushes, clipboard and history of a player | `session.keep-days` (14) after the last visit |
| `brushes.json` | brushes saved for everybody with `/savebrush -g`, once there are any | with `/deletebrush -g` |
| `sessions/edits.log` | the list of all edits for `/tool inspect` and `//frb`, some 80 bytes for each. If it is lost, it is made anew from the histories | nothing; lines of edits that are gone go by themselves |
| `deleted-chunks.json` | which chunks were deleted, once there are any | with the last history from before that |
| `worlds.json` | which worlds have had which name, so that [each keeps its own history](#a-new-world-under-an-old-name) | never by itself |
| `temp/` | what running edits do not keep in memory, what `/restore` unpacks, and files on their way from the web or to it | with the edit, or at the next start |

- **History:** each player keeps edits for `max-history-days` (7) and up to `max-history-mb` (1,024 MB), operators and the console too; the oldest go first. An edit of 10 million blocks takes about 2 to 14 MB. If the disk is full, an edit stops instead of going on without a history.
- **Clipboards:** up to `clipboard.max-file-mb` (1,024 MB) for each.
- **With many players or a small disk** lower `max-history-mb`, `clipboard.max-file-mb` and `max-schematic-mb`. At worst, every player who was there within `keep-days` takes all three.
- **After a crash** a player can still take back what an edit had written: the history reaches the disk before the world changes.
- **Moving to another server:** copy the whole folder while the server is stopped.

## A new world under an old name

The history belongs to a world, not to its name. Each world has an identity, a UUID in its folder that the server makes. If you delete a world and make a new one with the same name, `//undo`, `//redo`, `//frb`, `/tool inspect` and `/restorechunks` leave the edits of the old one alone, and `//undo` says that the edit was made in another world. Nothing is deleted: once the old world is there again, such as from a backup, its edits are there as well, as long as the limits of the history keep them. That holds under another name, too, such as after `/worlds restore … as <name>` or when you have renamed the folder. A copy made with `/worlds clone` has an identity of its own and begins with an empty history.

- **When the identity changes although it is the same world:** some ways of copying a world leave its identity out (`data/paper/metadata.dat`, in older worlds `uid.dat`). The console then says that this is another world than before. `/souledit takeback <world>` gives it the history of the one that had the name before; the same command changes that back. It needs the permission `souledit.takeback`.
- **When two worlds have one identity,** because somebody has copied the folder by hand: if the first one is open, the second begins with an empty history, and the console says so once. If only the copy is open, it counts as the first one under a new name and takes the history along.
- **When the ground changes although the identity stays:** SoulWorlds says so after `/worlds regen` and when it brings back an earlier state of the same world. The history then begins anew, and the former one is there again once SoulWorlds has brought the former ground back, under whatever name. Here, too, `/souledit takeback <world>` changes it. Edits in the moment between the opening of the new world and its history count for the former one.
- **After the update** the edits so far belong to the worlds that are there at the first start.
- **If `worlds.json` is damaged** it is kept beside as `worlds.json.damaged`, the console says so, and the edits from before count for the worlds that are there then.

## Deleting chunks

`/delchunks` deletes the chunks of the selection with everything in them, and the server generates them anew. It works in no world whose chunks a plugin generates, and the WASM build needs [grants](#the-wasm-build) for it. The permission `souledit.chunk.delete` should go to few.

- **Bringing them back:** `/restorechunks`, not `//undo`. The server keeps what was deleted in the folder `trim/` beside the worlds, for `chunks.restore-days` (14) and up to `chunks.restore-mb` (4,096 MB); the last deletion stays whatever its size. Chunks somebody has visited since exist again and are not replaced.
- **The disk gets no freer at first:** until then the chunks take as much as before. `restore-days = 0` frees it at once, and nothing brings them back. Below `chunks.min-free-mb` (1,024 MB) nothing more is deleted.
- **What stays:** chunks near players, chunks something keeps loaded, chunks with a running edit, protected ones, and those near the spawn (`chunks.keep-spawn`), also one that a plugin has set in this world. The answer tells how many for each reason.
- **What is not looked after:** beds, respawn anchors, portals and lodestones. `chunks.keep-homes = 2` keeps the surroundings of beds and of places where players have died or left the game; portals and lodestones go in any case. If the server cannot read the files of some players (`players/data` in the world), nobody knows where their homes are: then nothing is deleted, and the answer says how many files. The log of the server names them. Restore them from a backup or move them away.
- **New terrain fits the old** only where neither the seed nor the generator has changed since; otherwise there are edges.
- **`//undo` and `//redo`** leave out chunks that were deleted after the edit, and say so.
- **After a crash or a stop in the middle** Soulshale puts the files in order when the world opens, so no chunk is lost and none is both in the world and in the store. Which of the last region are gone shows only there; `/restorechunks` brings them back like the others.
- **How many at once:** `max-delete-chunks` (1,000) in `[limits.default]`, no limit for operators. `confirm.delete-chunks = false` stops asking for `//confirm`.

## Generating chunks anew, features and structures

`//regen` makes the blocks of the selection as the world's generator makes them, `//feature` and `//structure` place a geode or a village. Unlike `/delchunks` these are edits: history, limits, masks and protected areas count, and `//undo` takes them back. The WASM build needs [a grant](#the-wasm-build) for them.

- **Load:** the server generates beside its ticks, a square of `chunks.regen-side` (16) chunks after the other, some seconds each. Even a small selection takes one whole square. 512×512 blocks in full height took 22 to 24 seconds on a busy machine, 42 with another seed and biomes; the memory of the server grew by at most 125 MB, and its ticks took the thread of the world 5 ms at the 95th percentile (11 ms with the other seed, which changes nearly every block). `//cancel` ends it within a moment, and the world stays as it was.
- **How many at once:** `max-regen-chunks` (4,096) in `[limits.default]`, no limit for operators. `max-block-entities` counts for all three commands, `max-entities` for the entities of features, structures and `//regen -c`. The clipboard limits do not count for `//regen` without `-c`.
- **What differs from before:** single blocks where features of neighbouring chunks meet, in dense forests whole trees, and the loot of chests. Springs flow again and fences join, as in a new chunk; `//undo` does not take back what has flowed or fallen since.
- **Worlds of other generators:** a plugin's generator has to allow it. Where it does not, the commands say so and change nothing. In the plot worlds of SoulPlots `/plot clear` brings the ground back.
- **`//regen` is not in the [set for builders](#a-set-for-builders):** it overwrites everything in the selection. `//feature` and `//structure` are.

## Finer colours for colour patterns

`#color`, `#lighten`, `#darken`, `#saturate`, `#desaturate`, `#averagecolor` and `#anglecolor` choose blocks by the colours of maps. Those are 61 tones, so many blocks count as equal. `//image` chooses its blocks the same way, so an image looks much better with a table of measured colours. With one the patterns tell nearly all full blocks apart, and `max-complexity` in `#lighten[true][40]` leaves out blocks that look uneven. SoulEdit does not come with that table, since it is made from the textures of the game. You make it from your own copy, once for each version of the game:

1. Download [`block-colors.py`](../scripts/block-colors.py), a single file. It needs Python 3.9 or newer and nothing else.
2. Find a client of the version your server runs: `versions/<version>/<version>.jar` in the folder `.minecraft` of a computer where that version has been started. The file of a server has no textures.
3. Run it. This takes some seconds and writes `block-colors.txt` into the current folder:

   ```
   python3 block-colors.py 26.4.1.jar
   ```

4. Put `block-colors.txt` beside `config.toml` and type `/souledit reload`.

- **Mistakes in the table** are named by that command and in the log at the start, with their line. The rest of the table counts.
- **After an update of the server** SoulEdit says that the table is from another version. It goes on using it; new blocks have the colours of maps until you make a new one.
- **Blocks with a colour of their biome,** such as grass, keep the colours of maps, as do mushroom blocks and others that are no plain cube.
- **Back to the colours of maps:** delete the file and type `/souledit reload`.
- **It costs nothing** in edits without these patterns, and little memory: the table has about 10 KB.

## Bringing a selection back from a backup

`/restore` takes the selection back to how it was in a backup of the world, for example after griefing. `/snapshot list` shows which backups there are. SoulEdit makes none itself and never writes to them.

- **Which ones:** everything in `snapshots.folder`, by default `backups` in the folder of the server, where Soulshale puts its own. The WASM build sees only its own folder and [asks the server for the others](#the-wasm-build). Copies of folders, `.zip`, `.tar`, `.tar.gz` and `.tar.zst` work too, also those of other servers, from Minecraft 1.2 on. What chests hold and most entities come back from 1.9 on, and from 1.8 what was stored the same way.
- **Put the time into the name**, such as `world-2026-01-31_18-30.zip`. Otherwise the time of the file counts, and that changes when somebody copies it. `snapshots.time-zone` is the zone of these names, that of the server by default.
- **Which world it is** says the folder of the world inside the backup, such as `world/`. A copy of only what is in that folder needs the world's name at the start of its own, as above.
- **Take `.zip` or plain copies** if you can choose. A `.tar.gz` has to be read from its start each time, which takes about as long as unpacking it.
- **Room on the disk:** only the needed parts of packed backups are unpacked, up to `snapshots.max-unpacked-mb` (4,096 MB), and deleted again after the edit.
- **Whom to give it to:** `souledit.snapshot.restore` brings back the content of chests too, as full as they were in the backup even if somebody has emptied them since, so items can be doubled with it. Limits, protected areas and `/undo` hold as for every edit.
- **With the WASM build** the folder has to lie in `plugins/wasm/souledit/`, since the sandbox shows the plugin nothing else.

## Files from the web

`/schem load`, `/schem loadall`, `//image`, the pattern `#fullcopy` and the brushes for schematics and images can take a web address instead of a file. That is off until you name the servers:

```toml
[web]
allowed-hosts = ["builds.example.com", "*.schematics.example.org"]
```

Players also need the permission `souledit.web`.

- **Name only servers whose files you trust.** What counts is who can put files there, not whose server it is. A big site where anybody can upload anything is one server too, and so is your own [place for shared builds](#sharing-builds) if it takes files from others.
- **Commands stay out** of files from the web for players without `souledit.nbt`: command blocks and signs lose their data, and so does everything else that has a command somewhere inside, such as a spawner, a hive or a chest with such an item. Entities of that kind are left out, and structure, jigsaw and test blocks are empty. The rest of the build stays, and the player reads how many blocks and entities it was about. Items, however rare, do come along.
- **Files in the folder `schematics` are not looked through.** What you put there yourself comes as it is, commands included.
- **A name means only itself.** `*.example.org` means everything below `example.org`, but not `example.org`. Only `https` works, on port 443 unless you name another one: `builds.example.com:8443`.
- **Your own network stays out of reach.** If a name leads to a private or local address, the server is not asked, even if you have allowed it. Players read that it cannot be reached; the log says why. SoulEdit can only judge the address, though: it does not know that a machine with a public IPv4 or IPv6 address is yours. So name none that answers your own network differently from strangers.
- **Bounds:** `max-file-mb`, `max-unpacked-mb`, `timeout-seconds` and `max-transfers`, which counts a file until it is read. `//cancel` ends a download. Nothing is kept: to have a schematic for longer, players save it with `/schem save`.
- **A certificate of your own authority** needs `certificates = "authority.pem"`. The authorities of the system hold anyway. In a slim container there may be none: then install its package `ca-certificates`. On macOS those of `/etc/ssl/cert.pem` hold, not what was added to the keychain.
- **Addresses in brushes are no secret.** `//listbrush` shows the whole line of a saved brush, and that of one saved for everybody (`/savebrush -g`) to all who may list them. So no key should stand in such an address.

## Sharing builds

`/schem share` and `/download` send the clipboard to a program of yours, which stores the file and answers with a link. There is none by default, and SoulEdit knows no public service.

```toml
[web]
destinations = { site = "https://builds.example.com/upload?key=a-long-secret" }
```

Players see the name `site` and the link, never the address, so a secret can stand in it. The address has the same rules as those above: `https`, and no server in your own network. With several places players choose one, `/schem share castle site`; without a choice the first one by name counts.

**Before you set one,** three things to know:

- **Who can share:** `/schem share` needs `souledit.schematic.share`, `/download` needs `souledit.clipboard.download`. The latter is part of `souledit.clipboard.*`, which the [list for builders](#a-set-for-builders) contains: with a destination, all of them can share. Take `souledit.clipboard.download` from those who should not.
- **What a file reveals:** where in the world the build stood, what is in its chests and other blocks, and with entities their data and ids. If the player types no name, the file is called after the player.
- **Nobody can take a build back in the game.** There is no command for it; only your program can delete a file.

**The request** is a single one:

```http
POST /upload?key=a-long-secret HTTP/1.1
Host: builds.example.com
User-Agent: SoulEdit
Content-Type: application/octet-stream
Content-Length: 18231
SoulEdit-Name: castle.schem
SoulEdit-Format: sponge.3

<the file>
```

| Header | Value |
|---|---|
| `SoulEdit-Name` | name of the file with its extension. Everything but letters, digits, `-`, `_` and `.` is written as in URLs, in UTF-8: `B%C3%BCcherei.schem` |
| `SoulEdit-Format` | `sponge.3`, `sponge.2` or `structure` |

**The answer** has the status 200 or 201 and the link as its text, nothing else, with at most 2,048 bytes:

```http
HTTP/1.1 201 Created
Content-Type: text/plain

https://builds.example.com/castle-7f3a.schem
```

- The link has to begin with `https://`. Redirects are not followed. Players are told the number of any other status.
- **Your program should** check the secret, refuse files above a size of its own, choose the file names itself instead of taking `SoulEdit-Name` as a path, and delete old files. The player's name stands in the name of the file if they give none.
- **To load shared builds again,** the server has to stand in `allowed-hosts` too. Do that only if nobody but your own server can upload there, which is what the secret is for. If the program also takes files from strangers, for example through a page of its own, every one of them can have your players load what they made. Then keep those files under another name or port that you do not allow.

## Protected areas and SoulGuard

SoulEdit asks Soulshale before it changes anything, and Soulshale asks whatever protection plugins there are. [SoulGuard](https://github.com/hthoene/SoulGuard) needs no setting for it, in either plugin.

- **Blocks the player may not break and place stay as they are.** Protection plugins can also refuse only editing tools, as [SoulPlots](https://github.com/hthoene/SoulPlots) does for players who are merely added to a plot. That holds with commands, brushes, tools, `/undo` and `/redo`. The message tells how many. Entities stay too if the player may not hurt them.
- **Outside of regions everybody with the permission for a command may edit.** SoulGuard keeps them inside their own regions with `regions.edits-only-inside-regions = "member"` or `"owner"`. `//wer` selects the region one may edit.
- **Without a check** edit players with `souledit.bypass.regions` or after `//wea`, the console and command blocks. `protection.region-restrictions = false` switches it off for all.
- **Regions from a selection:** `/rg define` takes what is selected with `//wand`, `/rg select` makes a region the selection.
- **It costs next to nothing** with a plugin that answers for whole boxes, as SoulPlots does. Others are asked about each changed block, which takes time beside the ticks and not in them.
- **SoulGuard's WASM build** needs the grant `services.provide`, or SoulEdit does not hear about its regions: `/wasm grant soulguard services.provide`.

Other plugins read and set selections and hear when one changes, as the [reference for authors](api.md#the-selection-of-a-player) describes.

## Building with items from the inventory

On a survival server players can edit with what they have:

```toml
[inventory]
enable = true
```

- **An edit places only what the player has** and takes it out of the inventory. The rest stays as it was, and the message lists the items that were missing. `//undo` gives back the items of the blocks that still stand there; what is in a chest stays as it is.
- **Operators do not pay**, because they have `souledit.inventory.unrestricted`. Take it from them to try it out. `free-in-creative = true` spares everybody in creative mode.
- **What an edit removes is gone.** With `give-back = true` its items go into the inventory as far as they fit. Then `//cut` digs out whole hills for nothing, so set `max-changes` as well.
- **`free` and `never`** list blocks that cost nothing and blocks that nobody who pays can place, such as `never = ["spawner", "#beds"]`. Water, lava and fire are free.
- **Contents of chests, texts of signs and entities are not pasted** by those who pay.
- **Nobody loses items** when they leave or the server stops in the middle of an edit: they get the rest when they are back, within `session.keep-days`. Only a crash can cost the items of the edits that were running.

## Other plugins that edit

Plugins can have SoulEdit edit, for themselves or for a player. `[api]` in `config.toml` says what they may:

- **Switching it off:** `api.enabled = false` for all, `api.denied-plugins = ["some-plugin"]` for some.
- **Limits:** `api.max-changed-blocks` holds for each edit a plugin makes for itself, `api.max-open-orders` for how many it may have at a time. If the edit is for a player, that player's limits and protected areas hold, and they [pay with items](#building-with-items-from-the-inventory) where that is on, unless the plugin asks to leave protection or payment aside.
- **Clipboards and files:** plugins load, copy and save schematics, in the folder for schematics of SoulEdit and, both being native, in their own (`plugins/<plugin>`), nowhere else. Their clipboards count within `clipboard.memory-mb` and go after `api.clipboard-minutes` without use.
- **Who does what:** `api.log-changes = true` writes each order into the server's log. `/souledit status` lists the edits of plugins under the plugin's id.
- **Patterns and masks of their own:** what plugins add stands in `/patterns` and `/masks` with the name of the plugin, and everybody who may edit can use it. If two plugins have the same name, the first one there has the short one; `#plugin:name` always works. If a plugin answers wrongly or is switched off, the edit ends, names the plugin, and `//undo` takes back what was done. A plugin that makes edits slow gets a line in the log. Those of plugins in `api.denied-plugins` are not taken.
- **Brushes of their own** are bound with `/brush name` or `/brush plugin:name` and stand in the list of `/brush`. Whoever has `souledit.brush.plugin` may use them. Size, masks, limits, protected areas, payment and `//undo` are as for the brushes of SoulEdit. A slow plugin holds up only its own brushes. If its plugin is gone, a brush stays bound and says so at a click.
- **Plugins in the WASM build** need `/wasm grant <plugin> plugins.call.souledit` first. If SoulEdit itself is the WASM build, it needs `/wasm grant souledit plugins.call.<plugin>` for the patterns, masks and brushes of a plugin. If you switch it on while the server runs, `/souledit reload` makes it look for them.

The [reference for authors](api.md) lists all functions.

## AI agents that build

A plugin that lets AI agents onto the server, such as [SoulMCP](https://github.com/hthoene/SoulMCP), finds functions of SoulEdit with which they build: look at an area, build in several steps that one undo takes back, undo, redo, copy, and schematics. SoulEdit needs no setting for it; without such a plugin nothing runs.

- **Who may:** that plugin decides which agents may build, and in which worlds.
- **What belongs to somebody** is left out: regions with owners or members of SoulGuard, plots with an owner of SoulPlots, and what other plugins protect. The agent learns how many blocks and whose. It can ask to change them all the same, and then a person has to agree. What is claimed while a build runs counts within a few seconds. Regions without owners and members count as the server's, so agents may build there; give them an owner to keep agents out.
- **WASM builds need grants for that,** and without them an agent is refused and told which one is missing: `/wasm grant soulguard services.provide`, the same for `soulplots`, and for SoulEdit's own WASM build `/wasm grant souledit plugins.call.soulguard` and `plugins.call.soulplots`.
- **Limits:** `api.max-changed-blocks-of-agents` (5000000) for each build, `api.max-open-orders`, and the limits for everybody in `[limits]`. `blocks.disallowed` holds, too.
- **An area:** that plugin can say that an agent builds only within a box of one world. SoulEdit then changes no block, biome or entity outside of it, and generates no chunk there. The agent learns that something was left out.
- **For a player:** that plugin can say that an agent builds for a player who is in the game and has allowed it. Then it builds as they would themself: with the permissions of the same commands, their limits (those for agents hold as well), their regions and plots, their `//gmask`, and if blocks cost something, with their items. The build is in their history, so `//undo` takes it back; the agent can take back only builds of its own, and only when they are next. It stops when the player leaves. **Rights of operators do not count:** whoever passes regions or plots as an operator has the agent build only where strangers may, and in places where they are owner or member by name, not through a group. Blocks in `blocks.disallowed` stay forbidden, and asking to change what belongs to others is not possible.
- **Biomes and entities** come along when the agent asks for them, with the same limits, protection and undo.
- **Undo:** each agent has a history of its own that no player's `//undo` touches, and none of players is touched by agents. It takes room as that of a player does.
- **Switching it off:** `api.denied-plugins = ["soulmcp"]`, or `api.enabled = false` for all plugins.

## Pages in SoulPanel (draft)

With SoulPanel, the settings of SoulEdit and the limits of groups can be changed in a browser. This is a **draft**: pages and what they need may still change in any release. SoulEdit needs no setting for it, and without SoulPanel nothing runs.

- **Settings:** all of `config.toml`, by topic, with title, explanation, range and default. A change counts at once, as after `/souledit reload`. Those that count only after a restart say so.
- **Limits for groups:** make a group, set what it may, or remove it. What it does not set comes [from the limits for everybody](#limits-for-groups) and is shown as such. The page writes `[limits.<name>]`; the right `souledit.limit.<name>` you still give in your plugin for rights. A new name has only a-z, 0-9, `_` and `-`. To rename a group, make a new one and remove the old one, since its players need another right, too.
- **By hand as well:** you can go on editing `config.toml`. If somebody has changed a value there meanwhile, the page says so and does not write over it. Comments and order stay.
- **Secrets are not shown:** the addresses in `web.destinations` can hold one, so the page only says whether some are set.
- **Who may:** SoulPanel decides who sees and changes pages. Settings and limits that give power over the server are marked, so that it can ask for more. `api.denied-plugins = ["soulpanel"]` shuts it out, `api.enabled = false` all plugins.
- **The WASM build** needs no grant for the pages.

## Placeholders

**Values of SoulEdit** for scoreboards, tab lists and other plugins that show placeholders. They come through Soulshale's placeholder service, so nothing has to be installed or switched on for SoulEdit:

```
Selection: %souledit_selection_size% (%souledit_selection_volume% blocks)
Edit: %souledit_edit_progress% %, %souledit_edits_waiting% waiting
```

Each is about the player who sees it: selection, running edit, clipboard, limits. `server_running`, `server_waiting` and `server_speed` are about all. The list: [reference](reference.md#placeholders). They read what is known anyway and cost edits nothing.

**Values of other plugins in SoulEdit's texts:** in your own texts in `plugins/souledit/lang/<language>.json` they stand in braces, since `%` marks what SoulEdit itself puts in:

```json
{ "souledit.common.edit.done": "{luckperms_prefix} %s blocks changed in %s s" }
```

- They are filled in for the player who gets the message; the console gets what they are without a player.
- One that nobody knows stays as it is written, so you see what is missing.
- What a player types, such as the name of a schematic, is never read as a placeholder. A placeholder cannot contain a `%s` either.
- A value is shown as plain text: colour codes in it do not become colours.

In its own texts the WASM build cannot fill in its own values: they stay as they are written. The WebAssembly layer lets no plugin ask itself.

## The WASM build

Take the native build unless you want the plugin in a sandbox. Both come from the same code and do the same; the WASM build

- computes on one thread and has smaller defaults: 32 MB for edits, 16 MB for clipboards in memory and 256 MB for each on disk. It asks for 128 MB in all. For larger values raise `memory` below `[limits.souledit]` in `plugins/wasm/permissions.toml`,
- **cannot delete chunks without two grants:** `/delchunks` and `/restorechunks` say so. `/wasm grant souledit trim.delete` and `/wasm grant souledit trim.manage` allow it,
- **cannot use the generator without a grant:** `//regen`, `//feature`, `//structure` and `/brush feature` say so. `/wasm grant souledit worldgen.areas` allows it. In a world with whose generation a plugin has to do it takes the native build,
- **has no access to the web:** loading from addresses, `/schem share` and `/download` say so,
- **finds the backups that the server makes only with a grant,** and says so. `/wasm grant souledit backups.read` allows it; `/restore` and `/snapshot` then offer them beside those in its own folder, `plugins/wasm/souledit/backups` by default, where all other copies have to lie. The server reads them for it: chunks from before Minecraft 1.20 only with `storage.upgrade-old-worlds = true` in `soulshale.toml` (the default), none from before 1.12, at most four backups at once, and none if `commands.blocked` has `soulshale backup list`,
- **cannot load `.schematic` files or restore backups from before Minecraft 1.13 without a grant,** and says so. `/wasm grant souledit data.upgrade` allows it. While the server upgrades such a file, its ticks may wait,
- **cannot write commands without a grant.** A command block, or a sign that runs a command, in an edit, a clipboard, a schematic or an undo makes the server refuse the change, and the edit stops with a message. `/wasm grant souledit commands.run` allows it,
- **finds other plugins only with a grant:** `plugins.call.soulguard` and `plugins.call.soulplots` for [AI agents that build](#ai-agents-that-build), `plugins.call.<plugin>` for [what other plugins add](#other-plugins-that-edit),
- needs a WebAssembly layer newer than 0.1.8, which such a server installs by itself. After a crash the layer starts the plugin again after 10 seconds, 1 minute and 5 minutes, and then leaves it off until somebody types `/wasm reload souledit`. With the native build it takes a restart of the server.

The console says once at the start which grants are missing and what does not work without them. `/wasm info souledit` lists all.

Install only one of the two builds. They keep their files in different folders: when you change from one to the other, move `config.toml`, `lang`, `schematics` and `sessions` along.

## Switching things off, keeping an eye on it

- **Commands nobody shall use:** `permissions.off = ["souledit.brush.butcher", "souledit.superpickaxe.*"]` takes them from everybody, operators and the console included.
- **Blocks nobody shall use:** `blocks.disallowed = ["bedrock", "#minecraft:beds"]`; `souledit.anyblock` is the exception. Patterns with them are refused; pasting, stacking and all other edits leave them out. `water` also holds for waterlogged blocks, which come dry, and for water plants. Ice turns into water when it is broken, so name it, too.
- **Names another plugin needs:** `commands.familiar-names = false` gives up the tools without `/tool`, such as `/tree`, with the next `/souledit reload`.
- **Who types what:** `log.commands = true` writes every command into the server's log, and with `log.file = "commands.log"` also into this file in SoulEdit's folder. The file only grows; other programs may move it away while the server runs.
- **When something is wrong:** `/souledit report` writes a file into `reports/` that you can attach when you ask for help: versions, changed settings, running edits and the last errors. It holds no names, addresses or paths, and it is not sent anywhere.
- **Command blocks and functions** may use SoulEdit only with `senders.command-blocks = true`. They do so without any check of permissions.
- **What runs now:** `/souledit status` lists the running edits, the longest first, with whose they are and how far, and says how many wait. Below stand their speed, their time per tick on the thread of the world where they take the most (`engine.tick-budget-ms` is the limit), their memory with its limit (`engine.memory-mb`), and the disk space of all sessions. The line `Server` is the server's whole tick, everything else in it included. `//cancel <player>` stops the edit of a player.
