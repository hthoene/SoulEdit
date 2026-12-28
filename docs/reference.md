<!-- Written from the code by a test, see its end for how. Do not edit. -->

# Reference

Every command, permission, pattern, mask and setting of SoulEdit. How they work together is in
the [specification](specification.md).

`<name>` has to be typed, `[name]` can be left out, `[name=2]` counts as 2 then, and of `[name…]`
there can be several. Flags such as `-a` can stand anywhere, several together as `-ab`. What is
listed with one slash can also be typed with two.

## General

`/souledit` can also be typed as `/se`.

### `//cancel [player]`

Stops your running edit and drops the waiting ones. Also stops loading or saving a schematic.

- `player` – the name of a player in the game
- Permission: `souledit.cancel`

### `//confirm`

Runs the command that waits for confirmation.

- Permission: `souledit.confirm`

### `/souledit cui`

Greets the client mod WorldEdit CUI again, which shows your selection.

- Permission: `souledit.cui`
- Only for players in the game

### `//fast [on]`

Switches fast mode for your edits.

- `on` – one of: on, off
- Permission: `souledit.fast`

### `/gmask [mask]`

Lets all of your edits change only matching blocks, without a mask all.

- `mask` – a mask: stone, ##wool or #existing
- Permission: `souledit.global-mask`

### `/gsmask [mask]`

Lets all of your edits place only matching blocks, without a mask all.

- `mask` – a mask: stone, ##wool or #existing
- Permission: `souledit.global-mask`

### `//gtransform [transform]`

Moves, turns, scales or scatters the blocks of all your edits, without a transform no more.

- `transform` – a transform, such as #offset[0][5][0] or #rotate[0][45][0]
- Permission: `souledit.global-transform`

### `//help [-s] [-p <page>] [command]`

Lists the commands or explains one.

- `-s` – Lists the commands of a group.
- `-p` – Shows another page. (a whole number from 1 to 100000)
- `command` – the name of a command
- Permission: `souledit.help`

### `//limit [blocks]`

Sets how many blocks an edit of yours may change.

- `blocks` – a whole number from -1 to 9223372036854775807
- Permission: `souledit.limit`

### `//limits [player]`

Shows how large your edits may be, or those of another player.

- `player` – the name of a player in the game
- Permission: `souledit.limits`

### `/masks [-p <page>] [name]`

Lists the masks, or explains the one with this name.

- `-p` – Shows another page. (a whole number from 1 to 100000)
- `name` – a text; put it in quotes if it contains spaces
- Permission: `souledit.help`

### `/patterns [-p <page>] [name]`

Lists the patterns, or explains the one with this name.

- `-p` – Shows another page. (a whole number from 1 to 100000)
- `name` – a text; put it in quotes if it contains spaces
- Permission: `souledit.help`

### `//perf [-h] [effect] [on]`

Shows or switches the side effects of your edits.

- `-h` – Shows all side effects to click on.
- `effect` – one of: neighbors
- `on` – one of: on, off
- Permission: `souledit.perf`

### `/placement <anchor> [count=1] [offset]`

Chooses where commands build that build where you are.

- `anchor` – one of: player, pos1, here, min, max, center, world
- `count` – a whole number from -2147483648 to 2147483647
- `offset` – a direction, x,y,z or ^left,up,forward
- Permission: `souledit.placement`

### `//registry <registry> [-p <page>] [text]`

Lists the ids of a registry of the server, such as block, biome or block_tag, that contain all words.

- `registry` – a registry such as block, or block_tag for its tags
- `-p` – Shows another page. (a whole number from 1 to 100000)
- `text` – a text up to the end of the line
- Permission: `souledit.registry`

### `/souledit reload`

Reads settings, texts and the table of block colours again.

- Permission: `souledit.reload`

### `/souledit report`

Writes a file for whoever helps you with a problem: versions, changed settings, running edits and the last errors.

- Permission: `souledit.report`

### `/searchitem [-b] [-i] [-p <page>] <text>`

Finds blocks and items by words of their id.

- Also: `//search`, `//l`
- `-b` – Finds only blocks.
- `-i` – Finds only items.
- `-p` – Shows another page. (a whole number from 1 to 100000)
- `text` – a text up to the end of the line
- Permission: `souledit.search`

### `/souledit help [-s] [-p <page>] [command]`

Lists the commands or explains one.

- `-s` – Lists the commands of a group.
- `-p` – Shows another page. (a whole number from 1 to 100000)
- `command` – the name of a command
- Permission: `souledit.help`

### `/souledit status`

Shows what SoulEdit is doing and what it costs.

- Permission: `souledit.status`

### `/souledit takeback <world>`

Gives a world the history of the one that had its name before, such as after a move or from a backup.

- `world` – a loaded world
- Permission: `souledit.takeback`

### `/toggleplace`

Switches between building where you stand and at the first position.

- Permission: `souledit.placement`
- Only for players in the game

### `/transforms [-p <page>] [name]`

Lists the transforms, or explains the one with this name.

- `-p` – Shows another page. (a whole number from 1 to 100000)
- `name` – a text; put it in quotes if it contains spaces
- Permission: `souledit.help`

### `/souledit tz <timezone>`

Sets the time zone of the dates in /snapshot, for you.

- `timezone` – a text; put it in quotes if it contains spaces
- Permission: `souledit.timezone`

### `/souledit version`

Shows version, build and server.

- Permission: `souledit.version`

### `//wea [on]`

Switches whether protected areas hold up your edits.

- `on` – one of: on, off
- Permission: `souledit.bypass.regions.switch`
- Only for players in the game

### `//world [world]`

Lets your commands work in another world.

- `world` – a loaded world
- Permission: `souledit.world`

## Selection

### `//chunk [coordinates] [-s] [-c]`

Selects the chunk you are in or another one.

- `coordinates` – x,z or x,y,z; ~ counts from your position
- `-s` – Selects all chunks the selection touches.
- `-c` – Counts the coordinates in chunks.
- Permission: `souledit.selection.chunk`

### `//contract <amount> [reverse] [directions=me]`

Moves sides of the selection inwards: the side opposite to the direction moves in that direction.

- `amount` – a whole number from 0 to 60000000
- `reverse` – a whole number from 0 to 60000000
- `directions` – one or more directions, also diagonal: northeast,up
- Permission: `souledit.selection.contract`

### `//count <mask>`

Counts the blocks of the selection that match a mask.

- `mask` – a mask: stone, ##wool or #existing
- Permission: `souledit.selection.count`

### `//distr [-c] [-d] [-m <mask>] [-p <page>]`

Shows which blocks the selection or the clipboard is made of.

- `-c` – Counts the clipboard instead, as it was copied.
- `-d` – Tells the states of a block apart.
- `-m` – Only counts blocks that match this mask. (a mask: stone, ##wool or #existing)
- `-p` – Shows this page of the last result without counting again. (a whole number from 1 to 100000)
- Permission: `souledit.selection.distr`

### `//drawsel [on]`

Shows or hides the outline of your selection.

- `on` – one of: on, off
- Permission: `souledit.selection.draw`
- Only for players in the game

### `//expand <amount> [reverse] [directions]`

Moves sides of the selection outwards; vert selects the full height.

- `amount` – a number of blocks, or vert for the full height
- `reverse` – a whole number from 0 to 60000000
- `directions` – one or more directions, also diagonal: northeast,up
- Permission: `souledit.selection.expand`

### `//hpos1`

Sets the first point to the block you look at.

- Permission: `souledit.selection.hpos`
- Only for players in the game

### `//hpos2`

Sets the second point to the block you look at.

- Permission: `souledit.selection.hpos`
- Only for players in the game

### `//inset <amount> [-h] [-v]`

Shrinks the selection on all sides.

- `amount` – a whole number from 0 to 60000000
- `-h` – Only on the four horizontal sides.
- `-v` – Only up and down.
- Permission: `souledit.selection.inset`

### `//outset <amount> [-h] [-v]`

Grows the selection on all sides.

- `amount` – a whole number from 0 to 60000000
- `-h` – Only on the four horizontal sides.
- `-v` – Only up and down.
- Permission: `souledit.selection.outset`

### `//pos [points…] [-s <shape>]`

Sets several points at once.

- `points` – coordinates x,y,z; ~ counts from your position
- `-s` – Chooses the shape first. (one of: cuboid, extend, poly, ellipsoid, sphere, cyl, convex, fuzzy)
- Permission: `souledit.selection.pos`

### `//pos1 [coordinates]`

Sets the first point to where you stand or to coordinates.

- `coordinates` – coordinates x,y,z; ~ counts from your position
- Permission: `souledit.selection.pos`

### `//pos2 [coordinates]`

Sets the second point to where you stand or to coordinates.

- `coordinates` – coordinates x,y,z; ~ counts from your position
- Permission: `souledit.selection.pos`

### `//sel [shape] [-d]`

Clears the selection or chooses its shape.

- Also: `/;`, `//desel`, `//deselect`
- `shape` – one of: cuboid, extend, poly, ellipsoid, sphere, cyl, convex, fuzzy
- `-d` – Also uses the shape in worlds without a selection.
- Permission: `souledit.selection.sel`

### `//shift <amount> [directions=me]`

Moves the selection without its blocks.

- `amount` – a whole number from -60000000 to 60000000
- `directions` – one or more directions, also diagonal: northeast,up
- Permission: `souledit.selection.shift`

### `//size [-c]`

Tells how large the selection or the clipboard is.

- `-c` – Describes the clipboard instead.
- Permission: `souledit.selection.size`

### `/toggleeditwand`

Switches the wand off, so that its item works as usual, and on again.

- Permission: `souledit.selection.wand.toggle`
- Only for players in the game

### `//trim [mask=#existing]`

Shrinks the selection to the blocks that match a mask, without one to all but air.

- `mask` – a mask: stone, ##wool or #existing
- Permission: `souledit.selection.trim`

### `//wand [-n]`

Gives you the wand that selects.

- `-n` – Gives the wand to move with.
- Permission: `souledit.selection.wand`
- Only for players in the game

### `//wer`

Selects the region you stand in and may edit.

- Permission: `souledit.selection.allowed`
- Only for players in the game

## Region

### `//center <pattern>`

Sets the middle of the selection: one to eight blocks.

- Also: `//middle`
- `pattern` – a pattern: stone or 70%stone,30%dirt
- Permission: `souledit.region.center`

### `//curve <pattern> [thickness=0] [-h]`

Draws a smooth curve through the points of a convex selection.

- `pattern` – a pattern: stone or 70%stone,30%dirt
- `thickness` – a number from 0 to 4294967295
- `-h` – Leaves the curve hollow.
- Permission: `souledit.region.curve`

### `//deform [-r] [-o] [-c] [-l] <expression>`

Moves the blocks of the selection by a formula that changes x, y and z to the place each block comes from.

- `-r` – Calculates with the coordinates of the world.
- `-o` – Counts blocks from where you stand, or from your /placement.
- `-c` – Counts blocks from the centre of the selection.
- `-l` – Takes the blocks from the clipboard.
- `expression` – a formula, such as 2\*(3+4)^2 or sin(pi/4)
- Permission: `souledit.region.deform`

### `//faces <pattern>`

Sets the six sides of the box around the selection.

- Also: `//outline`
- `pattern` – a pattern: stone or 70%stone,30%dirt
- Permission: `souledit.region.faces`

### `//fall [pattern=air] [-m]`

Lets the blocks of the selection fall until they lie on something.

- `pattern` – a pattern: stone or 70%stone,30%dirt
- `-m` – Lets nothing fall out of the selection.
- Permission: `souledit.region.fall`

### `//fixlighting`

Computes the light of the selected chunks anew from their blocks, for worlds from other programs. There is no //undo for it.

- Permission: `souledit.region.fixlighting`

### `//flora [density=10]`

Plants grass, flowers, cactuses and fungi on the ground of the selection.

- `density` – a number from 0 to 100, default in the setting `flora-density`
- Permission: `souledit.region.flora`

### `//forest [tree=oak] [density=5]`

Lets trees grow on the ground of the selection.

- `tree` – a kind of tree, such as oak, or the id of one from a data pack, default in the setting `forest-tree`
- `density` – a number from 0 to 100, default in the setting `forest-density`
- Permission: `souledit.region.forest`

### `//hollow [thickness=1] [pattern=air]`

Hollows out the objects in the selection and leaves a shell.

- `thickness` – a whole number from 0 to 1000000
- `pattern` – a pattern: stone or 70%stone,30%dirt
- Permission: `souledit.region.hollow`

### `//lay <pattern>`

Replaces the highest block of each column of the selection.

- `pattern` – a pattern: stone or 70%stone,30%dirt
- Permission: `souledit.region.lay`

### `//line <pattern> [thickness=0] [-h]`

Draws a line from the first to the second point, or through all points of a convex selection.

- `pattern` – a pattern: stone or 70%stone,30%dirt
- `thickness` – a number from 0 to 4294967295
- `-h` – Leaves the line hollow.
- Permission: `souledit.region.line`

### `//move [count=1] [offset=me] [pattern=air] [-s] [-a] [-e] [-b] [-m <mask>]`

Moves the blocks of the selection and puts air or another pattern in their place.

- `count` – a whole number from 1 to 60000000
- `offset` – a direction, x,y,z or ^left,up,forward
- `pattern` – a pattern: stone or 70%stone,30%dirt
- `-s` – Moves the selection along.
- `-a` – Does not move air.
- `-e` – Also moves entities.
- `-b` – Also copies the biomes; they stay at the old place too.
- `-m` – Only moves blocks that match this mask. (a mask: stone, ##wool or #existing)
- Permission: `souledit.region.move`

### `//naturalize`

Turns the ground of the selection into grass, three layers of dirt and stone below.

- Permission: `souledit.region.naturalize`

### `//overlay <pattern>`

Covers the highest block of each column of the selection.

- `pattern` – a pattern: stone or 70%stone,30%dirt
- Permission: `souledit.region.overlay`

### `//regen [seed] [-b] [-c]`

Generates the selection anew, with the seed of the world or another one. Single blocks can differ from before.

- `seed` – a seed: a number or any text
- `-b` – Also brings back the biomes.
- `-c` – Copies the result into the clipboard and leaves the world as it is.
- Permission: `souledit.region.regen`

### `//replace [mask=#existing] <pattern>`

Replaces the blocks of the selection that match a mask, without one all but air.

- Also: `//re`, `//rep`
- `mask` – a mask: stone, ##wool or #existing
- `pattern` – a pattern: stone or 70%stone,30%dirt
- Permission: `souledit.region.replace`

### `//revolve <count> [-r] [-e] [-b] [-m <mask>]`

Repeats the selection around you or your /placement in as many copies as you like, evenly spread over the circle. Air is not copied.

- `count` – a whole number from 1 to 360
- `-r` – Goes counter-clockwise.
- `-e` – Also copies entities.
- `-b` – Also copies the biomes.
- `-m` – Only copies blocks that match this mask. (a mask: stone, ##wool or #existing)
- Permission: `souledit.region.revolve`

### `//set <pattern>`

Sets every block of the selection.

- `pattern` – a pattern: stone or 70%stone,30%dirt
- Permission: `souledit.region.set`

### `//smooth [iterations=1] [mask]`

Evens out the terrain in the selection.

- `iterations` – a whole number from 1 to 1000
- `mask` – a mask: stone, ##wool or #existing
- Permission: `souledit.region.smooth`

### `//snowsmooth [iterations=1] [-l <blocks>] [-m <mask>]`

Evens out the terrain in the selection and shows its heights with layers of snow.

- `iterations` – a whole number from 1 to 1000
- `-l` – So many blocks of snow lie below the layers; without it one. (a whole number from 0 to 1000)
- `-m` – Counts blocks that match this mask as ground. (a mask: stone, ##wool or #existing)
- Permission: `souledit.region.snowsmooth`

### `//stack [count=1] [offset=me] [-s] [-a] [-e] [-b] [-r] [-m <mask>]`

Repeats the selection, each copy next to the one before.

- `count` – a whole number from 1 to 60000000
- `offset` – a direction, x,y,z or ^left,up,forward
- `-s` – Selects the last copy.
- `-a` – Does not copy air.
- `-e` – Also copies entities.
- `-b` – Also copies the biomes.
- `-r` – Counts the offset in blocks instead of sizes of the selection.
- `-m` – Only copies blocks that match this mask. (a mask: stone, ##wool or #existing)
- Permission: `souledit.region.stack`

### `//update [effect=neighbors]`

Lets the blocks of the selection react: fences connect, water flows, sand falls. //undo does not take that back.

- `effect` – one of: neighbors
- Permission: `souledit.region.update`

### `//walls <pattern>`

Sets the sides of the selection, without floor and ceiling.

- `pattern` – a pattern: stone or 70%stone,30%dirt
- Permission: `souledit.region.walls`

## Clipboard

### `/clearclipboard`

Empties your clipboard and frees its memory.

- Permission: `souledit.clipboard.clear`

### `//copy [-e] [-b] [-m <mask>]`

Copies the selection, seen from where you stand.

- `-e` – Also copies entities.
- `-b` – Also copies the biomes.
- `-m` – Blocks that do not match this mask become air in the clipboard. (a mask: stone, ##wool or #existing)
- Permission: `souledit.clipboard.copy`

### `//cut [pattern=air] [-e] [-b] [-m <mask>]`

Copies the selection and puts air or another pattern in its place.

- `pattern` – a pattern: stone or 70%stone,30%dirt
- `-e` – Also cuts entities.
- `-b` – Also copies the biomes; they stay in the world.
- `-m` – Only cuts blocks that match this mask. (a mask: stone, ##wool or #existing)
- Permission: `souledit.clipboard.cut`

### `//flip [direction=me]`

Mirrors the clipboard in a direction, without one where you look.

- Also: `//mirror`
- `direction` – a direction: north, up, forward, left …
- Permission: `souledit.clipboard.flip`

### `//lazycopy [-e] [-b] [-m <mask>]`

Copies the selection with its entities, seen from where you stand.

- `-e` – Leaves out entities.
- `-b` – Also copies the biomes.
- `-m` – Blocks that do not match this mask become air in the clipboard. (a mask: stone, ##wool or #existing)
- Permission: `souledit.clipboard.copy`

### `//lazycut [-e] [-b] [-m <mask>]`

Copies the selection with its entities and puts air in its place.

- `-e` – Leaves out entities; they stay in the world.
- `-b` – Also copies the biomes; they stay in the world.
- `-m` – Only cuts blocks that match this mask. (a mask: stone, ##wool or #existing)
- Permission: `souledit.clipboard.cut`

### `//paste [-a] [-e] [-b] [-n] [-o] [-s] [-v] [-m <mask>]`

Pastes the clipboard, as far away from you as it was when you copied it.

- `-a` – Leaves out air.
- `-e` – Also pastes entities.
- `-b` – Also pastes the biomes.
- `-n` – Only selects the box and pastes nothing.
- `-o` – Pastes where the blocks were copied.
- `-s` – Also selects the pasted box.
- `-v` – Also pastes structure voids.
- `-m` – Only pastes blocks of the clipboard that match this mask. (a mask: stone, ##wool or #existing)
- Permission: `souledit.clipboard.paste`

### `//place [-a] [-o] [-s]`

Pastes the clipboard as it was copied, whatever //rotate and //flip have done.

- `-a` – Leaves out air.
- `-o` – Pastes where the blocks were copied.
- `-s` – Also selects the pasted box.
- Permission: `souledit.clipboard.place`

### `//rotate <y> [x=0] [z=0]`

Turns the clipboard around the place you copied it from: clockwise seen from above, then from the east, then from the south.

- `y` – degrees, clockwise; multiples of 90 are exact
- `x` – degrees, clockwise; multiples of 90 are exact
- `z` – degrees, clockwise; multiples of 90 are exact
- Permission: `souledit.clipboard.rotate`

## Schematics

`/schem` can also be typed as `/schematic`.

### `/schem clear`

Empties your clipboard and frees its memory.

- Permission: `souledit.clipboard.clear`

### `/schem delete <name>`

Deletes a schematic, or with \* all that you have saved. There is no way back.

- Also: `/schem d`
- `name` – the name of a schematic, or \* for all that you have saved
- Permission: `souledit.schematic.delete`

### `/download [format=sponge.3]`

Makes a link from which your clipboard can be downloaded as a file.

- `format` – a format: sponge.3, sponge.2, sponge.1, structure, litematic, legacy, default in the setting `download-format`
- Permission: `souledit.clipboard.download`

### `/schem formats`

Lists the formats of schematics and what each has room for.

- Also: `/schem listformats`, `/schem f`
- Permission: `souledit.schematic.formats`

### `/schem list [folder] [-d] [-n] [-p <page>] [-f <format>]`

Lists schematics: all of a folder, those with a text in their name, yours with mine, or with global those of all folders.

- Also: `/schem all`, `/schem ls`, `/schem show`
- `folder` – a folder, a part of the names, mine or global
- `-d` – Oldest first.
- `-n` – Newest first.
- `-p` – Shows this page. (a whole number from 1 to 100000)
- `-f` – Only files of this format. (a format: sponge.3, sponge.2, sponge.1, structure, litematic, legacy)
- Permission: `souledit.schematic.list`

### `/schem load <name> [format]`

Loads a schematic as your clipboard. The format is found by itself.

- `name` – the name of a schematic, also with folders: houses/oak. Put a name with spaces in quotes; or a web address that begins with https://
- `format` – a format: sponge.3, sponge.2, sponge.1, structure, litematic, legacy
- Permission: `souledit.schematic.load`

### `/schem loadall <name> [-r]`

Loads all schematics of a folder as your clipboards. Each paste takes one of them at random.

- `name` – the name of a schematic, or of a folder with some; or a web address that begins with https://
- `-r` – Turns each paste by a random quarter turn.
- Permission: `souledit.schematic.load`

### `/schem move <folder>`

Moves the file your clipboard was loaded from to another folder.

- `folder` – a folder, or . for the outermost one
- Permission: `souledit.schematic.move`

### `/schem save <name> [format=sponge.3] [-f]`

Saves your clipboard as a file, turned and mirrored as it is.

- `name` – the name of a schematic, also with folders: houses/oak. Put a name with spaces in quotes
- `format` – a format: sponge.3, sponge.2, sponge.1, structure, litematic, legacy, default in the setting `schem-save-format`
- `-f` – Replaces the file if there is one.
- Permission: `souledit.schematic.save`

### `/schem share [name] [destination] [format=sponge.3]`

Puts your clipboard online as a file and gives you a link to it. Without a name the file is called after you, with a number.

- `name` – the name of a schematic, also with folders: houses/oak. Put a name with spaces in quotes
- `destination` – one of the places that the settings name
- `format` – a format: sponge.3, sponge.2, sponge.1, structure, litematic, legacy, default in the setting `schem-share-format`
- Permission: `souledit.schematic.share`

### `/schem unload [name] [-p <page>]`

Takes one of your clipboards out. Without a name it lists them.

- `name` – the name of a schematic among your clipboards
- `-p` – Shows this page. (a whole number from 1 to 100000)
- Permission: `souledit.clipboard.clear`

## Snapshots

`/snapshot` can also be typed as `/snap`.

### `/snapshot after <date>`

Chooses the first snapshot after a date for /restore.

- `date` – a date, such as 2026-01-31, "2026-01-31 18:30", yesterday 2am, last friday or 3 days ago
- Permission: `souledit.snapshot.restore`

### `/snapshot before <date>`

Chooses the last snapshot before a date for /restore.

- `date` – a date, such as 2026-01-31, "2026-01-31 18:30", yesterday 2am, last friday or 3 days ago
- Permission: `souledit.snapshot.restore`

### `/snapshot list [-p <page>]`

Lists the snapshots of the world, the newest first.

- `-p` – Shows this page. (a whole number from 1 to 100000)
- Permission: `souledit.snapshot.list`

### `/restore [-b] [-e] [snapshot]`

Brings the blocks of the selection back out of a snapshot: the chosen one or the newest.

- `-b` – Brings the biomes back too.
- `-e` – Brings entities back too, unless they are still in the world.
- `snapshot` – the name of a snapshot as /snapshot list shows it, or latest for the newest one
- Permission: `souledit.snapshot.restore`

### `/snapshot sel <index>`

Chooses a snapshot for /restore by its number in /snapshot list.

- `index` – a whole number from 1 to 100000
- Permission: `souledit.snapshot.restore`

### `/snapshot use <name>`

Chooses a snapshot for /restore by its name, or latest for always the newest one.

- `name` – the name of a snapshot as /snapshot list shows it, or latest for the newest one
- Permission: `souledit.snapshot.restore`

## History

### `/clearhistory [player]`

Deletes the history: no edit before this can be undone or redone.

- `player` – the name of a player in the game
- Permission: `souledit.history.clear`

### `//history [-p <page>] [player]`

Lists your edits that can be undone, the newest first.

- `-p` – Shows another page. (a whole number from 1 to 100000)
- `player` – the name of a player in the game
- Permission: `souledit.history.list`

### `//frb [history] <player> [radius] [time]`

Takes back what a player, or with \* anybody, has changed around you with SoulEdit in the last time, such as //frb Alex 20 3d4h. What somebody has changed since stays. //frb #import reads the list of all edits anew.

- `history` – one of: history
- `player` – the name or UUID of a player, \* for everybody, #console, or #import
- `radius` – a whole number from 1 to 100000
- `time` – a length of time from 0 s to 1000 y, in s, m, h, d, w or y
- Permission: `souledit.history.rollback`

### `/redo [times=1] [player]`

Repeats edits that were undone.

- `times` – a whole number from 1 to 10000
- `player` – the name of a player in the game
- Permission: `souledit.history.redo`

### `/undo [times=1] [player]`

Takes back the last edits, the newest first.

- `times` – a whole number from 1 to 10000
- `player` – the name of a player in the game
- Permission: `souledit.history.undo`

## Generation

### `//caves [size=8] [frequency=40] [rarity=7] [min_y=8] [max_y=127] [systems=1] [system_rarity=25] [pocket_rarity=0] [pocket_min=0] [pocket_max=3]`

Digs a network of caves into the selection. Water, lava and the blocks next to them stay.

- `size` – a whole number from 1 to 16, default in the setting `caves-size`
- `frequency` – a whole number from 0 to 200, default in the setting `caves-frequency`
- `rarity` – a whole number from 1 to 10000, default in the setting `caves-rarity`
- `min_y` – a whole number from -10000 to 10000, default in the setting `caves-min-y`
- `max_y` – a whole number from -10000 to 10000, default in the setting `caves-max-y`
- `systems` – a whole number from 0 to 16, default in the setting `caves-systems`
- `system_rarity` – a number from 0 to 100, default in the setting `caves-system-rarity`
- `pocket_rarity` – a number from 0 to 100, default in the setting `caves-pocket-rarity`
- `pocket_min` – a whole number from 0 to 16, default in the setting `caves-pocket-min`
- `pocket_max` – a whole number from 0 to 16, default in the setting `caves-pocket-max`
- Permission: `souledit.generation.caves`

### `//cone <pattern> <radii> [height=1] [-h] [thickness=1]`

Builds a cone from where you are upwards, with a negative height downwards.

- `pattern` – a pattern: stone or 70%stone,30%dirt
- `radii` – one radius for all axes, or 2 with commas
- `height` – a whole number from -10000 to 10000
- `-h` – Only a wall of the given thickness, open below.
- `thickness` – a whole number from 1 to 10000
- Permission: `souledit.generation.cone`

### `//cyl <pattern> <radii> [height=1] [-h]`

Builds a cylinder from where you are upwards, with a negative height downwards. Two radii make it oval: north-south, east-west.

- `pattern` – a pattern: stone or 70%stone,30%dirt
- `radii` – one radius for all axes, or 2 with commas
- `height` – a whole number from -10000 to 10000
- `-h` – Only the wall, open above and below.
- Permission: `souledit.generation.cylinder`

### `//feature <feature>`

Places a feature of the game where you are, such as a geode or a tree.

- `feature` – a feature of the game or a data pack, such as amethyst_geode
- Permission: `souledit.generation.feature`

### `/forestgen [size=10] [tree=oak] [density=5]`

Lets trees grow in a square around you.

- `size` – a whole number from 0 to 1000000, default in the setting `forestgen-size`
- `tree` – a kind of tree, such as oak, or the id of one from a data pack, default in the setting `forestgen-tree`
- `density` – a number from 0 to 100, default in the setting `forestgen-density`
- Permission: `souledit.generation.forest`

### `//generate [-h] [-r] [-o] [-c] <pattern> <expression>`

Fills the blocks of the selection for which a formula is above 0. x, y and z go from -1 to 1.

- Also: `//gen`, `//g`
- `-h` – Only the outer layer.
- `-r` – Calculates with the coordinates of the world.
- `-o` – Counts blocks from where you are.
- `-c` – Counts blocks from the centre of the selection.
- `pattern` – a pattern: stone or 70%stone,30%dirt
- `expression` – a formula, such as 2\*(3+4)^2 or sin(pi/4)
- Permission: `souledit.generation.shape`

### `//generatebiome [-h] [-r] [-o] [-c] <biome> <expression>`

Sets the biome where a formula is above 0. x, y and z go from -1 to 1.

- Also: `//genbiome`, `//gb`
- `-h` – Only the outer layer.
- `-r` – Calculates with the coordinates of the world.
- `-o` – Counts blocks from where you are.
- `-c` – Counts blocks from the centre of the selection.
- `biome` – a biome, such as plains
- `expression` – a formula, such as 2\*(3+4)^2 or sin(pi/4)
- Permission: `souledit.generation.biome`

### `//hcyl <pattern> <radii> [height=1]`

Builds the wall of a cylinder, open above and below.

- `pattern` – a pattern: stone or 70%stone,30%dirt
- `radii` – one radius for all axes, or 2 with commas
- `height` – a whole number from -10000 to 10000
- Permission: `souledit.generation.cylinder`

### `//hpyramid <pattern> <size>`

Builds the slopes of a pyramid, without a floor.

- `pattern` – a pattern: stone or 70%stone,30%dirt
- `size` – a whole number from 1 to 10000
- Permission: `souledit.generation.pyramid`

### `//hsphere <pattern> <radii> [-r]`

Builds a hollow sphere around you.

- `pattern` – a pattern: stone or 70%stone,30%dirt
- `radii` – one radius for all axes, or 3 with commas
- `-r` – Lifts it until its lowest block is where you are.
- Permission: `souledit.generation.sphere`

### `//image <image> [randomize=true] [complexity=100] [size]`

Lays an image flat on the ground where you are, one block a pixel, its upper edge in the north. What is see-through stays as it is.

- `image` – an image in the folder heightmaps; or a web address that begins with https://
- `randomize` – one of: true, false
- `complexity` – a whole number from 0 to 100
- `size` – width and height in blocks, such as 64,48. Without it the size of the image
- Permission: `souledit.generation.image`

### `//ore <mask> <pattern> <size> <frequency> <rarity> <min_y> <max_y>`

Puts veins into the selection: blocks per vein, how many may start in a chunk, in how many percent of the cases, lowest and highest height.

- `mask` – a mask: stone, ##wool or #existing
- `pattern` – a pattern: stone or 70%stone,30%dirt
- `size` – a whole number from 1 to 1000
- `frequency` – a whole number from 0 to 1000
- `rarity` – a number from 0 to 100
- `min_y` – a whole number from -10000 to 10000
- `max_y` – a whole number from -10000 to 10000
- Permission: `souledit.generation.ore`

### `//ores`

Puts veins of all usual ores into the selection.

- Permission: `souledit.generation.ore`

### `/pumpkins [size=10]`

Puts pumpkin patches on the grass around you.

- `size` – a whole number from 0 to 1000000, default in the setting `pumpkins-size`
- Permission: `souledit.generation.pumpkins`

### `//pyramid <pattern> <size> [-h]`

Builds a pyramid with so many layers where you are.

- `pattern` – a pattern: stone or 70%stone,30%dirt
- `size` – a whole number from 1 to 10000
- `-h` – Only the slopes, without a floor.
- Permission: `souledit.generation.pyramid`

### `//sphere <pattern> <radii> [-h] [-r]`

Builds a sphere around you. Three radii make an ellipsoid: north-south, up-down, east-west.

- `pattern` – a pattern: stone or 70%stone,30%dirt
- `radii` – one radius for all axes, or 3 with commas
- `-h` – Only the outer layer.
- `-r` – Lifts it until its lowest block is where you are.
- Permission: `souledit.generation.sphere`

### `//structure <structure>`

Generates a structure of the game in the chunk where you are, such as a village. Its height follows the generator, not the blocks that are there.

- `structure` – a structure of the game or a data pack, such as igloo
- Permission: `souledit.generation.structure`

## Brushes

`/brush` can also be typed as `/br`.

### `/brush apply <shape> [radius=5] <action>`

Binds a brush that sets blocks or lets trees grow in a whole shape.

- `shape` – one of: sphere, cylinder, cuboid
- `radius` – a number from 0 to 4294967295, default in the setting `brush-apply-radius`
- `action` – set \<pattern> or forest \<type>
- Permission: `souledit.brush.apply`
- Only for players in the game

### `/brush biome <shape> [radius=5] <biome> [-c]`

Binds a brush that sets the biome around the block you look at.

- `shape` – one of: sphere, cylinder, cuboid
- `radius` – a number from 0 to 4294967295, default in the setting `brush-biome-radius`
- `biome` – a biome, such as plains
- `-c` – From the bottom to the top of the world.
- Permission: `souledit.brush.biome`
- Only for players in the game

### `/brush blendball [radius=5] [difference=1] [-a] [-m <mask>]`

Binds a brush that turns each block into the most frequent one around it.

- `radius` – a number from 0 to 4294967295, default in the setting `brush-blendball-radius`
- `difference` – a whole number from 0 to 26
- `-a` – Only compares air with everything else.
- `-m` – Only changes blocks that match this mask. (a mask: stone, ##wool or #existing)
- Permission: `souledit.brush.blendball`
- Only for players in the game

### `/brush butcher [radius=5] [-p] [-n] [-g] [-a] [-b] [-w] [-t] [-f] [-r]`

Binds a brush that removes hostile mobs around the block you look at, at every height.

- Also: `/brush kill`
- `radius` – a number from 0 to 4294967295, default in the setting `brush-butcher-radius`
- `-p` – Also tamed animals.
- `-n` – Also villagers and wandering traders.
- `-g` – Also golems.
- `-a` – Also animals.
- `-b` – Also bats.
- `-w` – Also what lives in water.
- `-t` – Also mobs with a name.
- `-f` – All of -p -n -g -a -b -t.
- `-r` – Also armor stands.
- Permission: `souledit.brush.butcher`
- Only for players in the game

### `/brush catenary <pattern> [slack=1.2] [radius=0] [-h] [-s]`

Binds a brush that hangs a rope between two clicks.

- `pattern` – a pattern: stone or 70%stone,30%dirt
- `slack` – a number from 1 to 100
- `radius` – a number from 0 to 4294967295
- `-h` – Only the outer layer.
- `-s` – The next rope starts where this one ends.
- Permission: `souledit.brush.catenary`
- Only for players in the game

### `/brush circle <pattern> [radius=5]`

Binds a brush that puts a disc at right angles to your view.

- `pattern` – a pattern: stone or 70%stone,30%dirt
- `radius` – a number from 0 to 4294967295, default in the setting `brush-circle-radius`
- Permission: `souledit.brush.circle`
- Only for players in the game

### `/brush cliff [radius=5] [image] [rotation=0] [yscale=1] [-r] [-l] [-s]`

Binds a brush that brings the terrain to the height of the block you look at, with a steep edge.

- `radius` – a number from 0 to 4294967295, default in the setting `brush-flatten-radius`
- `image` – an image in the folder heightmaps, #clipboard for the heights of what you have copied, or a web address that begins with https://
- `rotation` – a number from -360 to 360
- `yscale` – a number from 0 to 1000
- `-r` – Turns the image at random with every click.
- `-l` – Shows the fraction of the heights with layers of snow.
- `-s` – Does not smooth the terrain as well.
- Permission: `souledit.brush.cliff`
- Only for players in the game

### `/brush clipboard [-a] [-e] [-b] [-o] [-v] [-r] [-m <mask>]`

Binds a brush that puts what you have copied on the block you look at.

- Also: `/brush copy`
- `-a` – Leaves out air.
- `-e` – Also pastes entities.
- `-b` – Also pastes the biomes.
- `-o` – Keeps the distance it was copied at instead of centring it.
- `-v` – Also pastes structure voids.
- `-r` – Turns it by a random number of quarters at every click.
- `-m` – Only pastes blocks of the clipboard that match this mask. (a mask: stone, ##wool or #existing)
- Permission: `souledit.brush.clipboard`
- Only for players in the game

### `/brush command <radius> <commands>`

Binds a brush that runs commands at the block you look at.

- Also: `/brush cmd`
- `radius` – a number from 0 to 4294967295
- `commands` – a command with everything behind it
- Permission: `souledit.brush.command`
- Only for players in the game

### `/brush copypaste [depth=5] [-r] [-a]`

Binds a brush that copies an object with a left click and pastes it with a right click.

- `depth` – a whole number from 0 to 1000
- `-r` – Turns the object at random with every click.
- `-a` – Turns the object with you.
- Permission: `souledit.brush.copypaste`
- Only for players in the game

### `/brush cylinder <pattern> [radius=2] [height=1] [-h]`

Binds a brush that puts an upright cylinder on the block you look at.

- Also: `/brush cyl`, `/brush c`
- `pattern` – a pattern: stone or 70%stone,30%dirt
- `radius` – a number from 0 to 4294967295, default in the setting `brush-cylinder-radius`
- `height` – a whole number from -10000 to 10000, default in the setting `brush-cylinder-height`
- `-h` – Only the wall, open above and below.
- Permission: `souledit.brush.cylinder`
- Only for players in the game

### `/brush deform [-r] [-o] <shape> [radius=5] [expression=y-=1]`

Binds a brush that moves the blocks around the one you look at by a formula.

- `-r` – Uses the coordinates of the world.
- `-o` – Counts the coordinates from your placement position.
- `shape` – one of: sphere, cylinder, cuboid
- `radius` – a number from 0 to 4294967295, default in the setting `brush-deform-radius`
- `expression` – a formula, such as 2\*(3+4)^2 or sin(pi/4)
- Permission: `souledit.brush.deform`
- Only for players in the game

### `/brush dilate [radius=5]`

Binds a brush that lets terrain grow.

- `radius` – a number from 0 to 4294967295, default in the setting `brush-dilate-radius`
- Permission: `souledit.brush.dilate`
- Only for players in the game

### `/brush erode [radius=5]`

Binds a brush that wears terrain away.

- `radius` – a number from 0 to 4294967295, default in the setting `brush-erode-radius`
- Permission: `souledit.brush.erode`
- Only for players in the game

### `/brush extinguish [radius=5]`

Binds a brush that puts out fires.

- Also: `/brush ex`
- `radius` – a number from 0 to 4294967295, default in the setting `brush-extinguish-radius`
- Permission: `souledit.brush.extinguish`
- Only for players in the game

### `/brush feature <shape> [radius=5] [density=5] <feature>`

Binds a brush that places a feature of the game on the ground around the block you look at.

- `shape` – one of: sphere, cylinder, cuboid
- `radius` – a number from 0 to 4294967295, default in the setting `brush-feature-radius`
- `density` – a number from 0 to 100, default in the setting `brush-feature-density`
- `feature` – a feature of the game or a data pack, such as amethyst_geode
- Permission: `souledit.brush.feature`
- Only for players in the game

### `/brush flatten [radius=5] [image] [rotation=0] [yscale=1] [-r] [-l] [-s]`

Binds a brush that brings the terrain to the height of the block you look at, less towards the edge.

- `radius` – a number from 0 to 4294967295, default in the setting `brush-flatten-radius`
- `image` – an image in the folder heightmaps, #clipboard for the heights of what you have copied, or a web address that begins with https://
- `rotation` – a number from -360 to 360
- `yscale` – a number from 0 to 1000
- `-r` – Turns the image at random with every click.
- `-l` – Shows the fraction of the heights with layers of snow.
- `-s` – Does not smooth the terrain as well.
- Permission: `souledit.brush.flatten`
- Only for players in the game

### `/brush forest <shape> [radius=5] [density=20] <tree>`

Binds a brush that lets trees grow on the ground around the block you look at.

- `shape` – one of: sphere, cylinder, cuboid
- `radius` – a number from 0 to 4294967295, default in the setting `brush-forest-radius`
- `density` – a number from 0 to 100, default in the setting `brush-forest-density`
- `tree` – a kind of tree, such as oak, or the id of one from a data pack
- Permission: `souledit.brush.forest`
- Only for players in the game

### `/brush gravity [radius=5] [-h <height>]`

Binds a brush that lets the blocks around the one you look at fall.

- Also: `/brush grav`
- `radius` – a number from 0 to 4294967295, default in the setting `brush-gravity-radius`
- `-h` – So many blocks above and below, in place of the radius. (a whole number from 0 to 10000)
- Permission: `souledit.brush.gravity`
- Only for players in the game

### `/brush height [radius=5] [yscale=1] [image] [rotation=0] [-l] [-r] [-s]`

Binds a brush that raises a hill, or lowers the terrain with a negative yscale.

- `radius` – a number from 0 to 4294967295, default in the setting `brush-height-radius`
- `yscale` – a number from -1000 to 1000
- `image` – an image in the folder heightmaps, #clipboard for the heights of what you have copied, or a web address that begins with https://
- `rotation` – a number from -360 to 360
- `-l` – Shows the fraction of the heights with layers of snow.
- `-r` – Turns the image at random with every click.
- `-s` – Does not smooth the terrain as well.
- Permission: `souledit.brush.height`
- Only for players in the game

### `/brush heightmap <image> [radius=5] [intensity=5] [-e] [-f] [-r]`

Binds a brush that raises the terrain as high as an image is bright.

- `image` – an image in the folder heightmaps, #clipboard for the heights of what you have copied, or a web address that begins with https://
- `radius` – a number from 0 to 4294967295, default in the setting `brush-heightmap-radius`
- `intensity` – a number from 0 to 1000
- `-e` – Lowers the terrain instead.
- `-f` – Counts from the block you click: only what is lower is raised, or with -e only what is higher lowered.
- `-r` – Makes every click a little stronger or weaker.
- Permission: `souledit.brush.heightmap`
- Only for players in the game

### `/brush layer <radius> <pattern>`

Binds a brush that replaces the surface by layers, the first one on top.

- `radius` – a number from 0 to 4294967295
- `pattern` – a pattern for each layer: grass_block,dirt,stone
- Permission: `souledit.brush.layer`
- Only for players in the game

### `/brush line <pattern> [radius=0] [-h] [-s] [-f]`

Binds a brush that draws a straight line between two clicks.

- `pattern` – a pattern: stone or 70%stone,30%dirt
- `radius` – a number from 0 to 4294967295
- `-h` – Only the outer layer.
- `-s` – The next line starts where this one ends.
- `-f` – Keeps the height of the first click.
- Permission: `souledit.brush.line`
- Only for players in the game

### `/brush lower <shape> [radius=5]`

Binds a brush that moves the blocks around the one you look at down by one.

- `shape` – one of: sphere, cylinder, cuboid
- `radius` – a number from 0 to 4294967295, default in the setting `brush-raise-radius`
- Permission: `souledit.brush.lower`
- Only for players in the game

### `/brush morph [radius=5] [min_erode=3] [erode_passes=1] [min_dilate=3] [dilate_passes=1]`

Binds a brush that wears terrain away and lets it grow again, with numbers of your choice.

- `radius` – a number from 0 to 4294967295, default in the setting `brush-morph-radius`
- `min_erode` – a whole number from 1 to 6
- `erode_passes` – a whole number from 0 to 1000
- `min_dilate` – a whole number from 1 to 6
- `dilate_passes` – a whole number from 0 to 1000
- Permission: `souledit.brush.morph`
- Only for players in the game

### `/brush paint <shape> [radius=5] [density=100] <action>`

Binds a brush that sets blocks or lets trees grow where blocks touch air.

- `shape` – one of: sphere, cylinder, cuboid
- `radius` – a number from 0 to 4294967295, default in the setting `brush-paint-radius`
- `density` – a number from 0 to 100
- `action` – set \<pattern> or forest \<type>
- Permission: `souledit.brush.paint`
- Only for players in the game

### `/brush populateschematic <mask> <schematic> [radius=30] [points=5] [-r]`

Binds a brush that puts schematics on random places of the surface.

- Also: `/brush populateschem`, `/brush popschem`
- `mask` – a mask: stone, ##wool or #existing
- `schematic` – the name of a schematic, or of a folder with some; or a web address that begins with https://
- `radius` – a number from 0 to 4294967295, default in the setting `brush-populateschematic-radius`
- `points` – a whole number from 1 to 10000, default in the setting `brush-populateschematic-points`
- `-r` – Turns each one at random.
- Permission: `souledit.brush.populateschematic`
- Only for players in the game

### `/brush pull [radius=5]`

Binds a brush that pulls the surface towards you.

- `radius` – a number from 0 to 4294967295, default in the setting `brush-pull-radius`
- Permission: `souledit.brush.pull`
- Only for players in the game

### `/brush raise <shape> [radius=5]`

Binds a brush that moves the blocks around the one you look at up by one.

- `shape` – one of: sphere, cylinder, cuboid
- `radius` – a number from 0 to 4294967295, default in the setting `brush-raise-radius`
- Permission: `souledit.brush.raise`
- Only for players in the game

### `/brush recursive <pattern> [radius=5]`

Binds a brush that replaces the blocks connected to the one you look at and of its kind, or those its mask names.

- `pattern` – a pattern: stone or 70%stone,30%dirt
- `radius` – a number from 0 to 4294967295, default in the setting `brush-recursive-radius`
- Permission: `souledit.brush.recursive`
- Only for players in the game

### `/brush rock <pattern> [radius=10] [roundness=100] [frequency=30] [amplitude=50] [-h]`

Binds a brush that puts a ball with random dents around the block you look at.

- `pattern` – a pattern: stone or 70%stone,30%dirt
- `radius` – a number from 0 to 4294967295, default in the setting `brush-rock-radius`
- `roundness` – a whole number from 0 to 100
- `frequency` – a whole number from 0 to 100
- `amplitude` – a whole number from 0 to 100
- `-h` – Only the outer layer.
- Permission: `souledit.brush.rock`
- Only for players in the game

### `/brush scatter <pattern> [radius=5] [points=5] [distance=1] [-o]`

Binds a brush that puts single blocks at random places of the surface.

- `pattern` – a pattern: stone or 70%stone,30%dirt
- `radius` – a number from 0 to 4294967295, default in the setting `brush-scatter-radius`
- `points` – a whole number from 1 to 10000, default in the setting `brush-scatter-points`
- `distance` – a number from 0 to 4294967295
- `-o` – Puts them on top of the surface.
- Permission: `souledit.brush.scatter`
- Only for players in the game

### `/brush scattercommand <radius> <points> [command_radius=1] <commands>`

Binds a brush that runs commands at random places of the surface.

- Also: `/brush scmd`, `/brush scattercmd`
- `radius` – a number from 0 to 4294967295
- `points` – a whole number from 1 to 1000
- `command_radius` – a number from 0 to 4294967295
- `commands` – a command with everything behind it
- Permission: `souledit.brush.scattercommand`
- Only for players in the game

### `/brush set <shape> [radius=5] <pattern>`

Binds a brush that fills a shape around the block you look at.

- `shape` – one of: sphere, cylinder, cuboid
- `radius` – a number from 0 to 4294967295, default in the setting `brush-set-radius`
- `pattern` – a pattern: stone or 70%stone,30%dirt
- Permission: `souledit.brush.set`
- Only for players in the game

### `/brush shatter <pattern> [radius=10] [count=10]`

Binds a brush that draws cracks into the surface.

- `pattern` – a pattern: stone or 70%stone,30%dirt
- `radius` – a number from 0 to 4294967295, default in the setting `brush-shatter-radius`
- `count` – a whole number from 1 to 1000, default in the setting `brush-shatter-count`
- Permission: `souledit.brush.shatter`
- Only for players in the game

### `/brush smooth [radius=2] [iterations=4] [mask] [-n]`

Binds a brush that evens out the terrain around the block you look at.

- `radius` – a number from 0 to 4294967295, default in the setting `brush-smooth-radius`
- `iterations` – a whole number from 1 to 1000, default in the setting `brush-smooth-iterations`
- `mask` – a mask: stone, ##wool or #existing
- `-n` – Only natural ground counts as terrain, not buildings.
- Permission: `souledit.brush.smooth`
- Only for players in the game

### `/brush snow <shape> [radius=5] [-s]`

Binds a brush that covers the ground around the block you look at with snow.

- `shape` – one of: sphere, cylinder, cuboid
- `radius` – a number from 0 to 4294967295, default in the setting `brush-snow-radius`
- `-s` – Snow that lies there already gets another layer.
- Permission: `souledit.brush.snow`
- Only for players in the game

### `/brush snowsmooth [radius=2] [iterations=4] [-l <blocks>] [-m <mask>]`

Binds a brush that evens out the terrain and shows its heights with layers of snow.

- `radius` – a number from 0 to 4294967295, default in the setting `brush-snowsmooth-radius`
- `iterations` – a whole number from 1 to 1000, default in the setting `brush-snowsmooth-iterations`
- `-l` – So many blocks below the layers become snow as well. (a whole number from 0 to 1000)
- `-m` – What counts as terrain. (a mask: stone, ##wool or #existing)
- Permission: `souledit.brush.snowsmooth`
- Only for players in the game

### `/brush sphere <pattern> [radius=2] [-h] [-f]`

Binds a brush that puts a sphere around the block you look at.

- Also: `/brush s`
- `pattern` – a pattern: stone or 70%stone,30%dirt
- `radius` – a number from 0 to 4294967295, default in the setting `brush-sphere-radius`
- `-h` – Only the outer layer.
- `-f` – Lets the blocks fall onto the ground.
- Permission: `souledit.brush.sphere`
- Only for players in the game

### `/brush spline <pattern> [radius=0] [-h] [-o]`

Binds a brush that draws a smooth curve through the points you click.

- `pattern` – a pattern: stone or 70%stone,30%dirt
- `radius` – a number from 0 to 4294967295
- `-h` – Only the outer layer.
- `-o` – Joins whole outlines, the lines and loops of blocks you click, with a smooth hull.
- Permission: `souledit.brush.spline`
- Only for players in the game

### `/brush splatter <pattern> [radius=5] [decay_or_seeds=1] [recursion] [solid=true]`

Binds a brush that puts blots on the surface, fewer towards the edge. With a recursion the number before it says how many blots there are, and each grows by so many steps; solid says whether a blot is of one block.

- Also: `/brush splat`
- `pattern` – a pattern: stone or 70%stone,30%dirt
- `radius` – a number from 0 to 4294967295, default in the setting `brush-splatter-radius`
- `decay_or_seeds` – a number from 0 to 1000
- `recursion` – a whole number from 0 to 100
- `solid` – one of: true, false
- Permission: `souledit.brush.splatter`
- Only for players in the game

### `/brush stencil <pattern> [radius=5] [image] [rotation=360] [yscale=1] [-w] [-r]`

Binds a brush that paints an image on the surface.

- `pattern` – a pattern: stone or 70%stone,30%dirt
- `radius` – a number from 0 to 4294967295, default in the setting `brush-stencil-radius`
- `image` – an image in the folder heightmaps, #clipboard for the heights of what you have copied, or a web address that begins with https://
- `rotation` – a number from -360 to 360
- `yscale` – a number from 0 to 1000
- `-w` – Only paints where the image is white.
- `-r` – Turns the image at random with every click.
- Permission: `souledit.brush.stencil`
- Only for players in the game

### `/brush surface <pattern> [radius=5]`

Binds a brush that replaces the blocks that touch air.

- `pattern` – a pattern: stone or 70%stone,30%dirt
- `radius` – a number from 0 to 4294967295, default in the setting `brush-surface-radius`
- Permission: `souledit.brush.surface`
- Only for players in the game

### `/brush surfacespline <pattern> [radius=0] [tension=0] [bias=0] [continuity=0] [quality=10]`

Binds a brush that draws a smooth curve through the points you click along the ground.

- Also: `/brush sspl`
- `pattern` – a pattern: stone or 70%stone,30%dirt
- `radius` – a number from 0 to 4294967295
- `tension` – a number from -1 to 1
- `bias` – a number from -1 to 1
- `continuity` – a number from -1 to 1
- `quality` – a number from 0 to 4294967295
- Permission: `souledit.brush.surfacespline`
- Only for players in the game

### `/brush sweep [copies=-1]`

Binds a brush that pastes your clipboard along a curve through the points you click.

- `copies` – a whole number from -1 to 10000
- Permission: `souledit.brush.sweep`
- Only for players in the game

### `/mask [mask] [-h]`

Lets the brush in your hand change only matching blocks, without a mask all.

- `mask` – a mask: stone, ##wool or #existing
- `-h` – The brush in your off hand.
- Permission: `souledit.brush.options.mask`
- Only for players in the game

### `/brush mask [mask] [-h]`

Lets the brush in your hand change only matching blocks, without a mask all.

- `mask` – a mask: stone, ##wool or #existing
- `-h` – The brush in your off hand.
- Permission: `souledit.brush.options.mask`
- Only for players in the game

### `/material <pattern> [-h]`

Changes the pattern of the brush in your hand.

- Also: `/mat`
- `pattern` – a pattern: stone or 70%stone,30%dirt
- `-h` – The brush in your off hand.
- Permission: `souledit.brush.options.material`
- Only for players in the game

### `/brush material <pattern> [-h]`

Changes the pattern of the brush in your hand.

- Also: `/brush mat`
- `pattern` – a pattern: stone or 70%stone,30%dirt
- `-h` – The brush in your off hand.
- Permission: `souledit.brush.options.material`
- Only for players in the game

### `/primary [-h] [brush]`

Binds a brush to the right button only. Without a brush, commands such as /size are about that button from now on.

- `-h` – The brush in your off hand.
- `brush` – a brush with its arguments, as behind /brush
- Permission: `souledit.brush.options.primary`
- Only for players in the game

### `/brush primary [-h] [brush]`

Binds a brush to the right button only. Without a brush, commands such as /size are about that button from now on.

- `-h` – The brush in your off hand.
- `brush` – a brush with its arguments, as behind /brush
- Permission: `souledit.brush.options.primary`
- Only for players in the game

### `/range [blocks] [-h]`

Sets how far the brush in your hand reaches, without a number as far as possible.

- `blocks` – a whole number from 1 to 1000
- `-h` – The brush in your off hand.
- Permission: `souledit.brush.options.range`
- Only for players in the game

### `/brush range [blocks] [-h]`

Sets how far the brush in your hand reaches, without a number as far as possible.

- `blocks` – a whole number from 1 to 1000
- `-h` – The brush in your off hand.
- Permission: `souledit.brush.options.range`
- Only for players in the game

### `/scroll <what> [values…] [-h]`

Chooses what the mouse wheel changes while the brush is in your hand.

- `what` – one of: none, size, range, target, visual, pattern, mask, clipboard
- `values` – patterns or masks one after the other, for clipboard a schematic or folder
- `-h` – The brush in your off hand.
- Permission: `souledit.brush.options.scroll`
- Only for players in the game

### `/brush scroll <what> [values…] [-h]`

Chooses what the mouse wheel changes while the brush is in your hand.

- `what` – one of: none, size, range, target, visual, pattern, mask, clipboard
- `values` – patterns or masks one after the other, for clipboard a schematic or folder
- `-h` – The brush in your off hand.
- Permission: `souledit.brush.options.scroll`
- Only for players in the game

### `/secondary [-h] [brush]`

Binds a brush to the left button only. Without a brush, commands such as /size are about that button from now on.

- `-h` – The brush in your off hand.
- `brush` – a brush with its arguments, as behind /brush
- Permission: `souledit.brush.options.secondary`
- Only for players in the game

### `/brush secondary [-h] [brush]`

Binds a brush to the left button only. Without a brush, commands such as /size are about that button from now on.

- `-h` – The brush in your off hand.
- `brush` – a brush with its arguments, as behind /brush
- Permission: `souledit.brush.options.secondary`
- Only for players in the game

### `/size <radius> [-h]`

Changes the radius of the brush in your hand.

- `radius` – a number from 0 to 4294967295
- `-h` – The brush in your off hand.
- Permission: `souledit.brush.options.size`
- Only for players in the game

### `/brush size <radius> [-h]`

Changes the radius of the brush in your hand.

- `radius` – a number from 0 to 4294967295
- `-h` – The brush in your off hand.
- Permission: `souledit.brush.options.size`
- Only for players in the game

### `/smask [mask] [-h]`

Lets the brush in your hand place only matching blocks, without a mask all.

- `mask` – a mask: stone, ##wool or #existing
- `-h` – The brush in your off hand.
- Permission: `souledit.brush.options.mask`
- Only for players in the game

### `/brush smask [mask] [-h]`

Lets the brush in your hand place only matching blocks, without a mask all.

- `mask` – a mask: stone, ##wool or #existing
- `-h` – The brush in your off hand.
- Permission: `souledit.brush.options.mask`
- Only for players in the game

### `/target [mode] [-h]`

Chooses which place the brush in your hand works at: 0 the block you look at, 1 a point ahead that is farther the higher you look, 2 a point ahead as far as you are above the ground, 3 the free place in front of the block. Without a number the next one.

- `mode` – a whole number from 0 to 3
- `-h` – The brush in your off hand.
- Permission: `souledit.brush.options.target`
- Only for players in the game

### `/brush target [mode] [-h]`

Chooses which place the brush in your hand works at: 0 the block you look at, 1 a point ahead that is farther the higher you look, 2 a point ahead as far as you are above the ground, 3 the free place in front of the block. Without a number the next one.

- `mode` – a whole number from 0 to 3
- `-h` – The brush in your off hand.
- Permission: `souledit.brush.options.target`
- Only for players in the game

### `/targetoffset [blocks=0] [-h]`

Lets the brush in your hand work so many blocks above the target, with a negative number below. Without a number at the target.

- `blocks` – a whole number from -4064 to 4064
- `-h` – The brush in your off hand.
- Permission: `souledit.brush.options.targetoffset`
- Only for players in the game

### `/brush targetoffset [blocks=0] [-h]`

Lets the brush in your hand work so many blocks above the target, with a negative number below. Without a number at the target.

- `blocks` – a whole number from -4064 to 4064
- `-h` – The brush in your off hand.
- Permission: `souledit.brush.options.targetoffset`
- Only for players in the game

### `/tracemask [mask] [-h]`

Sets the blocks your view stops at with the brush in your hand, without a mask all but air.

- Also: `/targetmask`
- `mask` – a mask: stone, ##wool or #existing
- `-h` – The brush in your off hand.
- Permission: `souledit.brush.options.tracemask`
- Only for players in the game

### `/brush tracemask [mask] [-h]`

Sets the blocks your view stops at with the brush in your hand, without a mask all but air.

- Also: `/brush targetmask`
- `mask` – a mask: stone, ##wool or #existing
- `-h` – The brush in your off hand.
- Permission: `souledit.brush.options.tracemask`
- Only for players in the game

### `/transform [transform] [-h]`

Moves, turns, scales or scatters what the brush in your hand places, without a transform no more.

- `transform` – a transform, such as #offset[0][5][0] or #rotate[0][45][0]
- `-h` – The brush in your off hand.
- Permission: `souledit.brush.options.transform`
- Only for players in the game

### `/brush transform [transform] [-h]`

Moves, turns, scales or scatters what the brush in your hand places, without a transform no more.

- `transform` – a transform, such as #offset[0][5][0] or #rotate[0][45][0]
- `-h` – The brush in your off hand.
- Permission: `souledit.brush.options.transform`
- Only for players in the game

### `/visualize [mode] [-h]`

Chooses what you see of the next click with the brush in your hand: 0 nothing, 1 the block it works at, 2 all blocks it changes. Only you see it. Without a number the next one.

- Also: `/vis`
- `mode` – a whole number from 0 to 2
- `-h` – The brush in your off hand.
- Permission: `souledit.brush.visualize`
- Only for players in the game

### `/brush visualize [mode] [-h]`

Chooses what you see of the next click with the brush in your hand: 0 nothing, 1 the block it works at, 2 all blocks it changes. Only you see it. Without a number the next one.

- Also: `/brush vis`
- `mode` – a whole number from 0 to 2
- `-h` – The brush in your off hand.
- Permission: `souledit.brush.visualize`
- Only for players in the game

### `/deletebrush <name> [-g]`

Forgets a saved brush.

- `name` – the name of a saved brush
- `-g` – Deletes the brush of everybody.
- Permission: `souledit.brush.preset`
- Only for players in the game

### `//listbrush [which] [-d] [-n] [-p <page>]`

Lists the saved brushes, yours and those of everybody, or those with a part of their name.

- `which` – mine, global for those of everybody, or a part of the name
- `-d` – The oldest first.
- `-n` – The newest first.
- `-p` – The page. (a whole number from 1 to 100000)
- Permission: `souledit.brush.preset`

### `/loadbrush <name>`

Binds a saved brush to the item in your hand.

- `name` – the name of a saved brush
- Permission: `souledit.brush.preset`
- Only for players in the game

### `/brush none [-h]`

Removes the brush from the item in your hand.

- Also: `/brush unbind`
- `-h` – The item in your off hand.
- Permission: `souledit.brush.none`
- Only for players in the game

### `/brush <brush>`

Binds a brush that another plugin adds, by its name or as plugin:name.

- `brush` – a brush with its arguments, as behind /brush
- Permission: `souledit.brush.plugin`
- Only for players in the game

### `/savebrush <name> [-f] [-g]`

Saves the brush in your hand with its settings.

- `name` – the name of a saved brush
- `-f` – Replaces a brush with the same name.
- `-g` – Saves it for everybody.
- Permission: `souledit.brush.preset`
- Only for players in the game

## Tools

### `/tool cycler`

Changes the states of a block: left click chooses one, right click goes to its next value.

- Also: `/cycler`
- Permission: `souledit.tool.cycler`
- Only for players in the game

### `/tool deltree`

Removes the floating tree you right click.

- Also: `/deltree`
- Permission: `souledit.tool.deltree`
- Only for players in the game

### `/tool farwand`

Lets the item in your hand select the block you look at, however far away it is.

- Also: `/farwand`
- Permission: `souledit.tool.farwand`
- Only for players in the game

### `/tool floodfill <pattern> <range>`

Replaces the block you right click and all connected ones of its kind.

- Also: `/tool flood`, `/floodfill`, `/flood`
- `pattern` – a pattern: stone or 70%stone,30%dirt
- `range` – a number from 0 to 4294967295
- Permission: `souledit.tool.floodfill`
- Only for players in the game

### `/tool info`

Tells everything about the block you right click.

- Also: `/info`
- Permission: `souledit.tool.info`
- Only for players in the game

### `/tool inspect [-p <page>]`

Tells which edits of SoulEdit have changed the block you right click, or with a left click the free place at that side of it.

- Also: `//inspect`
- `-p` – Shows another page about the block that was clicked last. (a whole number from 1 to 100000)
- Permission: `souledit.tool.inspect`
- Only for players in the game

### `/tool lrbuild <left> <right>`

Builds from afar: each button puts its own pattern on the side you look at, or removes the block if its pattern is air.

- Also: `/lrbuild`
- `left` – a pattern: stone or 70%stone,30%dirt
- `right` – a pattern: stone or 70%stone,30%dirt
- Permission: `souledit.tool.lrbuild`
- Only for players in the game

### `/tool navwand`

Lets the item in your hand move you: left click goes to the block you look at, right click through a wall.

- Also: `/navwand`
- Permission: `souledit.tool.navwand`
- Only for players in the game

### `/tool repl <pattern>`

Replaces the block you right click. A left click takes the block for the next ones.

- Also: `/repl`
- `pattern` – a pattern: stone or 70%stone,30%dirt
- Permission: `souledit.tool.repl`
- Only for players in the game

### `/tool selwand`

Lets the item in your hand select like the wand.

- Also: `/selwand`
- Permission: `souledit.tool.selwand`
- Only for players in the game

### `/tool stacker [range=10] [mask=#air]`

Repeats the block you right click away from the side you click.

- `range` – a whole number from 1 to 1000000, default in the setting `tool-stacker-range`
- `mask` – a mask: stone, ##wool or #existing
- Permission: `souledit.tool.stacker`
- Only for players in the game

### `/tool tree [tree=oak]`

Lets a tree grow on the block you right click.

- Also: `/tree`
- `tree` – a kind of tree, such as oak, or the id of one from a data pack, default in the setting `tool-tree-tree`
- Permission: `souledit.tool.tree`
- Only for players in the game

### `//getlighting`

Tells the light where you stand and at the block you look at.

- Permission: `souledit.tool.info`
- Only for players in the game

### `//nbtinfo`

Shows the data of the block you look at, such as what a chest holds. A click copies it.

- Permission: `souledit.tool.info`
- Only for players in the game

### `/tool none`

Lets the item in your hand work as usual again, whatever tool or brush it was.

- Also: `/tool unbind`, `/none`
- Permission: `souledit.tool.none`, depends on the arguments
- Only for players in the game

## Super pickaxe

`/superpickaxe` can also be typed as `/sp`, `/pickaxe`.

### `// [state]`

Switches the super pickaxe, with which a left click breaks blocks at once.

- Also: `/,`
- `state` – one of: on, off
- Permission: `souledit.superpickaxe`
- Only for players in the game

### `/superpickaxe single`

Lets the super pickaxe break the block you hit.

- Permission: `souledit.superpickaxe`
- Only for players in the game

### `/superpickaxe area <range>`

Lets the super pickaxe break all blocks of the same kind around the one you hit.

- `range` – a whole number from 0 to 1000
- Permission: `souledit.superpickaxe.area`
- Only for players in the game

### `/superpickaxe recursive <range>`

Lets the super pickaxe break connected blocks of the same kind.

- Also: `/superpickaxe recur`
- `range` – a whole number from 0 to 1000
- Permission: `souledit.superpickaxe.recursive`
- Only for players in the game

## Utility

### `/butcher [radius=-1] [-p] [-n] [-g] [-a] [-b] [-w] [-t] [-f] [-r]`

Removes hostile mobs around you, at every height; a radius of -1 means all loaded chunks.

- `radius` – a number from -1 to 30000000
- `-p` – Also tamed animals.
- `-n` – Also villagers and wandering traders.
- `-g` – Also golems.
- `-a` – Also animals.
- `-b` – Also bats.
- `-w` – Also what lives in water.
- `-t` – Also mobs with a name.
- `-f` – All of -p -n -g -a -b -t.
- `-r` – Also armor stands.
- Permission: `souledit.utility.butcher`

### `//calc <expression>`

Calculates a formula.

- Also: `//calculate`, `//eval`, `//evaluate`, `//solve`
- `expression` – a formula, such as 2\*(3+4)^2 or sin(pi/4)
- Permission: `souledit.utility.calc`

### `//drain <radius> [-w]`

Removes the water and lava connected to where you are.

- `radius` – a number from 0 to 4294967295
- `-w` – Also takes the water out of waterlogged blocks.
- Permission: `souledit.utility.drain`

### `/extinguish [radius=40]`

Puts out the fire around you.

- Also: `/ex`, `/ext`
- `radius` – a whole number from 1 to 100000, default in the setting `extinguish-radius`
- Permission: `souledit.utility.extinguish`

### `//fill <pattern> <radius> [depth=1] [direction=down]`

Fills the hole you stand in, layer by layer from where you are.

- `pattern` – a pattern: stone or 70%stone,30%dirt
- `radius` – a number from 0 to 4294967295
- `depth` – a whole number from 1 to 100000
- `direction` – a direction: north, up, forward, left …
- Permission: `souledit.utility.fill`

### `//fillr <pattern> <radius> [depth]`

Fills the hole you stand in with everything that branches off below.

- `pattern` – a pattern: stone or 70%stone,30%dirt
- `radius` – a number from 0 to 4294967295
- `depth` – a whole number from 1 to 100000
- Permission: `souledit.utility.fillr`

### `/fixlava <radius>`

Makes sources of the flowing lava connected to where you are.

- `radius` – a number from 0 to 4294967295
- Permission: `souledit.utility.fixlava`

### `/fixwater <radius>`

Makes sources of the flowing water connected to where you are.

- `radius` – a number from 0 to 4294967295
- Permission: `souledit.utility.fixwater`

### `/green [radius=10] [height] [-f]`

Lets grass grow on the dirt around you.

- `radius` – a number from 0 to 4294967295, default in the setting `green-radius`
- `height` – a whole number from 1 to 100000
- `-f` – Also on coarse dirt.
- Permission: `souledit.utility.green`

### `/remove <things> <radius>`

Removes things that are no mobs, such as items, arrows or boats, around you at every height; with -1 in all loaded chunks.

- Also: `/rem`, `/rement`
- `things` – one of: items, xp, arrows, boats, minecarts, tnt, fallingblocks, paintings, itemframes, armorstands, endcrystals, displays, all
- `radius` – a number from -1 to 30000000
- Permission: `souledit.utility.remove`

### `/removeabove [size=1] [height]`

Removes the blocks above you.

- `size` – a whole number from 1 to 100000
- `height` – a whole number from 1 to 100000
- Permission: `souledit.utility.removeabove`

### `/removebelow [size=1] [height]`

Removes the blocks below you.

- `size` – a whole number from 1 to 100000
- `height` – a whole number from 1 to 100000
- Permission: `souledit.utility.removebelow`

### `/removenear <mask> [radius=50]`

Removes the blocks around you that match a mask.

- `mask` – a mask: stone, ##wool or #existing
- `radius` – a whole number from 1 to 100000, default in the setting `removenear-radius`
- Permission: `souledit.utility.removenear`

### `/replacenear <radius> [mask=#existing] <pattern>`

Replaces the blocks around you that match a mask, without one all but air.

- `radius` – a whole number from 1 to 100000
- `mask` – a mask: stone, ##wool or #existing
- `pattern` – a pattern: stone or 70%stone,30%dirt
- Permission: `souledit.utility.replacenear`

### `/snow [radius=10] [height] [-s]`

Covers the ground around you with snow and freezes water.

- `radius` – a number from 0 to 4294967295, default in the setting `snow-radius`
- `height` – a whole number from 1 to 100000
- `-s` – Adds a layer where snow already lies.
- Permission: `souledit.utility.snow`

### `/thaw [radius=10] [height]`

Melts the snow and ice around you.

- `radius` – a number from 0 to 4294967295, default in the setting `thaw-radius`
- `height` – a whole number from 1 to 100000
- Permission: `souledit.utility.thaw`

## Biomes

### `/biomeinfo [-t] [-p]`

Shows which biomes the selection has and how much of each.

- `-t` – The biome of the block you look at.
- `-p` – The biome you are in.
- Permission: `souledit.biome.info`

### `/biomelist [-p <page>] [filter]`

Lists the biomes of this server, also those of data packs; with words only those whose id contains them.

- Also: `/biomels`
- `-p` – Shows this page. (a whole number from 1 to 100000)
- `filter` – a text up to the end of the line
- Permission: `souledit.biome.list`

### `//replacebiome <from> <biome> [-p]`

Sets the biome where the selection has certain others.

- `from` – biomes and tags of biomes, such as plains,#is_forest, or any mask
- `biome` – a biome, such as plains
- `-p` – Only changes the block you are in.
- Permission: `souledit.biome.replace`

### `//setbiome <biome> [-p]`

Sets the biome of the selection.

- `biome` – a biome, such as plains
- `-p` – Only changes the block you are in.
- Permission: `souledit.biome.set`

## Chunks

### `/chunkinfo`

Tells about the chunk you are in.

- Permission: `souledit.chunk.info`
- Only for players in the game

### `/delchunks [-o <older>]`

Deletes the chunks the selection touches, so that the server generates them anew.

- `-o` – Only those that were not saved for this long, such as 30d. (a length of time from 0 s to 1000 y, in s, m, h, d, w or y)
- Permission: `souledit.chunk.delete`

### `/listchunks [-p <page>]`

Lists the chunks the selection touches.

- `-p` – Shows this page. (a whole number from 1 to 100000)
- Permission: `souledit.chunk.list`

### `/restorechunks [number=1]`

Brings back the chunks that /delchunks has deleted last in this world.

- `number` – a whole number from 1 to 100000
- Permission: `souledit.chunk.restore`

## Navigation

### `/ascend [levels=1]`

Takes you up by floors.

- Also: `/asc`
- `levels` – a whole number from 1 to 4064
- Permission: `souledit.navigation.ascend`
- Only for players in the game

### `/ceil [clearance=0] [-f] [-g]`

Takes you up to the ceiling.

- `clearance` – a whole number from 0 to 4064
- `-f` – Keeps you there by flight, if you may fly.
- `-g` – Keeps you there on a block of glass.
- Permission: `souledit.navigation.ceil`
- Only for players in the game

### `/descend [levels=1]`

Takes you down by floors.

- Also: `/desc`
- `levels` – a whole number from 1 to 4064
- Permission: `souledit.navigation.descend`
- Only for players in the game

### `/jumpto [place]`

Takes you to the block you look at, or to coordinates.

- Also: `/j`
- `place` – x,y,z or world,x,y,z; ~ counts from your position
- Permission: `souledit.navigation.jumpto`
- Only for players in the game

### `/thru`

Takes you through the wall in front of you.

- Permission: `souledit.navigation.thru`
- Only for players in the game

### `/unstuck`

Gets you out of a block, to the next free place above.

- Also: `/!`
- Permission: `souledit.navigation.unstuck`
- Only for players in the game

### `/up <distance> [-f] [-g]`

Takes you straight up and keeps you there.

- `distance` – a whole number from 1 to 4064
- `-f` – Keeps you there by flight, if you may fly.
- `-g` – Keeps you there on a block of glass.
- Permission: `souledit.navigation.up`
- Only for players in the game

## Patterns

Besides these: blocks (`stone`, `oak_log[axis=x]`), lists of them (`stone,dirt`) with shares (`70%stone,30%dirt`), and tags (`##wool`).

| Form | Example | What it is |
|---|---|---|
| `#existing` | `90%#existing,10%stone` | The block that is there |
| `*block[state=value]` | `*oak_log` | A block in a random state |
| `^block[state=value]` | `^stone` | Another kind of block or another state value, the rest stays |
| `$biome`, `#biomebiome` | `$plains` | Another biome, the block stays |
| `#clipboard@[x,y,z]`, `#copy@[x,y,z]` | `#clipboard` | The clipboard over and over |
| `#fullcopy[schematic\|folder\|address\|#copy][rotate=false][flip=false]` | `#fullcopy` | The whole clipboard, a schematic, one from a web address or a random one of a folder at each block, without its air; true turns or mirrors each at random |
| `#all[pattern][pattern]` | `#all[stone][$plains]` | Several patterns together, such as a block and a biome |
| `#mask[mask][pattern][pattern]` | `#mask[#air][stone][dirt]` | The first pattern where the mask matches, else the second |
| `#offset[dx][dy][dz][pattern]` | `#offset[0][3][0][#existing]` | What a pattern gives some blocks further on |
| `#spread[dx][dy][dz][pattern]` | `#spread[2][1][2][#existing]` | What a pattern gives at a random place nearby |
| `#surfacespread[distance][pattern]` | `#surfacespread[3][#existing]` | What a pattern gives at a random place of the surface nearby |
| `#solidspread[dx][dy][dz][pattern]` | `#solidspread[2][1][2][#existing]` | What a pattern gives at a random place nearby if that is solid |
| `#linear[pattern,pattern]` | `#linear[stone,dirt]` | The blocks in turn |
| `#linear2d[pattern,pattern][sx=1][sz=1]`, `#l2d[pattern,pattern][sx=1][sz=1]` | `#linear2d[stone,dirt][2][2]` | The blocks in diagonal stripes seen from above |
| `#linear3d[pattern,pattern][sx=1][sy=1][sz=1]`, `#l3d[pattern,pattern][sx=1][sy=1][sz=1]` | `#linear3d[stone,dirt][2][2][2]` | The blocks in diagonal stripes |
| `#simplex[scale=10][pattern,pattern]` | `#simplex[10][stone,dirt]` | The blocks in round patches |
| `#perlin[scale=10][pattern,pattern]` | `#perlin[10][stone,dirt]` | The blocks in soft patches |
| `#voronoi[scale=10][pattern,pattern]` | `#voronoi[10][stone,dirt]` | The blocks in cells with straight borders |
| `#rmf[scale=10][pattern,pattern]` | `#rmf[10][stone,dirt]` | The blocks along winding ridges |
| `=expression` | `=y%2<1?1:3` | The block with the old number that a formula over x, y and z gives |
| `#relative[pattern]`, `#~[pattern]` | `#relative[#linear3d[stone,dirt]]` | A pattern that counts from the clicked block or from where you build |
| `#!x[pattern]` | `#!x[stone,dirt]` | A pattern that is the same all along x |
| `#!y[pattern]` | `#!y[stone,dirt]` | A pattern that is the same all along y, in columns |
| `#!z[pattern]` | `#!z[stone,dirt]` | A pattern that is the same all along z |
| `#buffer[pattern]` | `#buffer[stone]` | Changes each block only once until the brush is bound again |
| `#buffer2d[pattern]` | `#buffer2d[stone]` | Changes each column only once until the brush is bound again |
| `#color[r][g][b] or [#rrggbb]` | `#color[255][128][0]` | The block with the nearest colour |
| `#lighten[randomize=true][max-complexity=100]` | `#lighten[false][50]` | A lighter block than the one that is there, at most as uneven as max-complexity |
| `#darken[randomize=true][max-complexity=100]` | `#darken[false][50]` | A darker block than the one that is there, at most as uneven as max-complexity |
| `#saturate[r][g][b][a=255] or [#rrggbb][a=255]` | `#saturate[255][128][0]` | The block that is there in another colour; a is how strongly it counts, 0 to 255 |
| `#desaturate[percent]` | `#desaturate[50]` | The block that is there with less colour |
| `#averagecolor[r][g][b][a=255] or [#rrggbb][a=255]` | `#averagecolor[255][128][0]` | The block halfway between the colour that is there and another one; a is how strongly that one counts, 0 to 255 |
| `#anglecolor[distance=1]` | `#anglecolor[2]` | The ground darker the steeper it is, measured over so many blocks; level ground stays |

## Masks

Besides these: blocks and tags as in patterns, `!` for what does not match, a comma for "or" and a space for "and".

| Form | Example | What it is |
|---|---|---|
| `#existing` | `#existing` | Every block but air |
| `#air` | `#air` | Air of every kind |
| `#solid` | `#solid` | Blocks that stop movement |
| `#fullcube` | `#fullcube` | Blocks that fill their whole cube |
| `#liquid` | `#liquid` | Water and lava |
| `#surface`, `#exposed` | `#surface` | Blocks that touch air on some side |
| `#wall` | `#wall` | Blocks that touch air on a side, not only above or below |
| `#region`, `#sel`, `#selection` | `#region` | The selection as it is now |
| `#dregion`, `#dsel`, `#dselection` | `#dregion` | The selection as it is at each edit |
| `#clipboard` | `#clipboard` | Blocks that are as in the clipboard, where it was copied |
| `#offset[dx][dy][dz][mask]` | `#offset[0][-2][0][stone]` | Asks a mask some blocks further on |
| `#id` | `#id` | The same kind of block as the clicked one |
| `#data` | `#data` | The same state values as the clicked block |
| `#iddata` | `#iddata` | The same block with the same state values as the clicked one |
| `$biome` | `$plains` | Blocks in a biome |
| `^[state=value] or =[state=value]` | `^[facing=north]` | Blocks with a state value, or without such a state; with ^= only those that have it |
| `%percent` | `%50` | A random share of the blocks |
| `#simplex[scale=10][min=0][max=100]` | `#simplex[10][0][50]` | Round patches, from min to max percent of the blocks |
| `#light[min][max]` | `#light[0][7]` | Blocks with this much light, 0 to 15 |
| `#skylight[min][max]` | `#skylight[0][7]` | Blocks with this much light from the sky, 0 to 15 |
| `#blocklight[min][max]` | `#blocklight[8][15]` | Blocks with this much light from torches and the like, 0 to 15 |
| `#haslight` | `#haslight` | Blocks with any light |
| `#nolight` | `#nolight` | Blocks without any light |
| `#brightness[min][max]` | `#brightness[1][15]` | Blocks that give this much light themselves, 0 to 15 |
| `#opacity[min][max]` | `#opacity[1][14]` | Blocks that take this much of the light, from 0 for air and glass to 15 for stone |
| `{[min][max]` | `{[2][8]` | Blocks this far from the clicked block or from where you build |
| `#xaxis` | `#xaxis` | The line along x through the clicked block or where you build |
| `#yaxis` | `#yaxis` | The line along y through the clicked block or where you build |
| `#zaxis` | `#zaxis` | The line along z through the clicked block or where you build |
| `/[min][max][-o] or [min d][max d][-o]` | `/[0d][45d]` | Ground this steep in degrees, or with ground so many blocks lower next to it; with [-o] only its top |
| `#surfaceangle[min][max][depth=1]` | `#surfaceangle[30][90][3]` | The top blocks of ground this steep in degrees, depth counted from its surface down |
| `=expression` | `=x^2+z^2<100` | Blocks for which a formula over x, y and z is above 0 |

## Permissions

Operators have all of them by default, nobody else any. With a permission plugin that knows wildcards, `souledit.*` and `souledit.<area>.*` give all below. `souledit.limit.<group>` gives the limits of a group from the settings `[limits.<group>]`.

| Permission | Default | Allows |
|---|---|---|
| `souledit.anyblock` | operators | Placing the blocks of `blocks.disallowed`. |
| `souledit.biome.info` | operators | `/biomeinfo` |
| `souledit.biome.list` | operators | `/biomelist` |
| `souledit.biome.replace` | operators | `//replacebiome` |
| `souledit.biome.set` | operators | `//setbiome` |
| `souledit.brush.apply` | operators | `/brush apply` |
| `souledit.brush.biome` | operators | `/brush biome` |
| `souledit.brush.blendball` | operators | `/brush blendball` |
| `souledit.brush.butcher` | operators | `/brush butcher` |
| `souledit.brush.catenary` | operators | `/brush catenary` |
| `souledit.brush.circle` | operators | `/brush circle` |
| `souledit.brush.cliff` | operators | `/brush cliff` |
| `souledit.brush.clipboard` | operators | `/brush clipboard` |
| `souledit.brush.command` | operators | `/brush command` |
| `souledit.brush.copypaste` | operators | `/brush copypaste` |
| `souledit.brush.cylinder` | operators | `/brush cylinder` |
| `souledit.brush.deform` | operators | `/brush deform` |
| `souledit.brush.dilate` | operators | `/brush dilate` |
| `souledit.brush.erode` | operators | `/brush erode` |
| `souledit.brush.extinguish` | operators | `/brush extinguish` |
| `souledit.brush.feature` | operators | `/brush feature` |
| `souledit.brush.flatten` | operators | `/brush flatten` |
| `souledit.brush.forest` | operators | `/brush forest` |
| `souledit.brush.gravity` | operators | `/brush gravity` |
| `souledit.brush.height` | operators | `/brush height` |
| `souledit.brush.heightmap` | operators | `/brush heightmap` |
| `souledit.brush.layer` | operators | `/brush layer` |
| `souledit.brush.line` | operators | `/brush line` |
| `souledit.brush.lower` | operators | `/brush lower` |
| `souledit.brush.morph` | operators | `/brush morph` |
| `souledit.brush.none` | operators | `/brush none` |
| `souledit.brush.options.mask` | operators | `/mask`, `/brush mask`, `/smask`, `/brush smask` |
| `souledit.brush.options.material` | operators | `/material`, `/brush material` |
| `souledit.brush.options.primary` | operators | `/primary`, `/brush primary` |
| `souledit.brush.options.range` | operators | `/range`, `/brush range` |
| `souledit.brush.options.scroll` | operators | `/scroll`, `/brush scroll` |
| `souledit.brush.options.secondary` | operators | `/secondary`, `/brush secondary` |
| `souledit.brush.options.size` | operators | `/size`, `/brush size` |
| `souledit.brush.options.target` | operators | `/target`, `/brush target` |
| `souledit.brush.options.targetoffset` | operators | `/targetoffset`, `/brush targetoffset` |
| `souledit.brush.options.tracemask` | operators | `/tracemask`, `/brush tracemask` |
| `souledit.brush.options.transform` | operators | `/transform`, `/brush transform` |
| `souledit.brush.paint` | operators | `/brush paint` |
| `souledit.brush.plugin` | operators | `/brush` |
| `souledit.brush.populateschematic` | operators | `/brush populateschematic` |
| `souledit.brush.preset` | operators | `/deletebrush`, `//listbrush`, `/loadbrush`, `/savebrush` |
| `souledit.brush.preset.global` | operators | Saving and deleting brushes for everybody with `-g`. |
| `souledit.brush.pull` | operators | `/brush pull` |
| `souledit.brush.raise` | operators | `/brush raise` |
| `souledit.brush.recursive` | operators | `/brush recursive` |
| `souledit.brush.rock` | operators | `/brush rock` |
| `souledit.brush.scatter` | operators | `/brush scatter` |
| `souledit.brush.scattercommand` | operators | `/brush scattercommand` |
| `souledit.brush.set` | operators | `/brush set` |
| `souledit.brush.shatter` | operators | `/brush shatter` |
| `souledit.brush.smooth` | operators | `/brush smooth` |
| `souledit.brush.snow` | operators | `/brush snow` |
| `souledit.brush.snowsmooth` | operators | `/brush snowsmooth` |
| `souledit.brush.sphere` | operators | `/brush sphere` |
| `souledit.brush.splatter` | operators | `/brush splatter` |
| `souledit.brush.spline` | operators | `/brush spline` |
| `souledit.brush.stencil` | operators | `/brush stencil` |
| `souledit.brush.surface` | operators | `/brush surface` |
| `souledit.brush.surfacespline` | operators | `/brush surfacespline` |
| `souledit.brush.sweep` | operators | `/brush sweep` |
| `souledit.brush.visualize` | operators | `/visualize`, `/brush visualize` |
| `souledit.bypass.regions` | operators | Edits, undo and redo outside the area a protection plugin allows. |
| `souledit.bypass.regions.switch` | operators | `//wea` |
| `souledit.cancel` | operators | `//cancel` |
| `souledit.cancel.others` | operators | Cancelling the edits of others. |
| `souledit.chunk.delete` | operators | `/delchunks` |
| `souledit.chunk.info` | operators | `/chunkinfo` |
| `souledit.chunk.list` | operators | `/listchunks` |
| `souledit.chunk.restore` | operators | `/restorechunks` |
| `souledit.clipboard.clear` | operators | `/clearclipboard`, `/schem clear`, `/schem unload` |
| `souledit.clipboard.copy` | operators | `//copy`, `//lazycopy` |
| `souledit.clipboard.cut` | operators | `//cut`, `//lazycut` |
| `souledit.clipboard.download` | operators | `/download` |
| `souledit.clipboard.flip` | operators | `//flip` |
| `souledit.clipboard.paste` | operators | `//paste` |
| `souledit.clipboard.place` | operators | `//place` |
| `souledit.clipboard.rotate` | operators | `//rotate` |
| `souledit.confirm` | operators | `//confirm` |
| `souledit.cui` | operators | `/souledit cui` |
| `souledit.fast` | operators | `//fast` |
| `souledit.generation.biome` | operators | `//generatebiome` |
| `souledit.generation.caves` | operators | `//caves` |
| `souledit.generation.cone` | operators | `//cone` |
| `souledit.generation.cylinder` | operators | `//cyl`, `//hcyl` |
| `souledit.generation.feature` | operators | `//feature` |
| `souledit.generation.forest` | operators | `/forestgen` |
| `souledit.generation.image` | operators | `//image` |
| `souledit.generation.ore` | operators | `//ore`, `//ores` |
| `souledit.generation.pumpkins` | operators | `/pumpkins` |
| `souledit.generation.pyramid` | operators | `//hpyramid`, `//pyramid` |
| `souledit.generation.shape` | operators | `//generate` |
| `souledit.generation.sphere` | operators | `//hsphere`, `//sphere` |
| `souledit.generation.structure` | operators | `//structure` |
| `souledit.global-mask` | operators | `/gmask`, `/gsmask` |
| `souledit.global-transform` | operators | `//gtransform` |
| `souledit.help` | operators | `//help`, `/masks`, `/patterns`, `/souledit help`, `/transforms` |
| `souledit.history.clear` | operators | `/clearhistory` |
| `souledit.history.clear.others` | operators | Deleting the history of others. |
| `souledit.history.list` | operators | `//history` |
| `souledit.history.list.others` | operators | Seeing the edits of others. |
| `souledit.history.redo` | operators | `/redo` |
| `souledit.history.redo.others` | operators | Repeating the edits of others. |
| `souledit.history.rollback` | operators | `//frb` |
| `souledit.history.undo` | operators | `/undo` |
| `souledit.history.undo.others` | operators | Taking back the edits of others. |
| `souledit.inventory.unrestricted` | operators | Edits that cost no items although `inventory.enable` is on. |
| `souledit.limit` | operators | `//limit` |
| `souledit.limit.unrestricted` | operators | No limits but those of the history. |
| `souledit.limits` | operators | `//limits` |
| `souledit.limits.others` | operators | Seeing the limits of others with `//limits`. |
| `souledit.navigation.ascend` | operators | `/ascend` |
| `souledit.navigation.ceil` | operators | `/ceil` |
| `souledit.navigation.descend` | operators | `/descend` |
| `souledit.navigation.jumpto` | operators | `/jumpto` |
| `souledit.navigation.jumpto.wand` | operators | Left clicks with the wand of `//wand -n`. |
| `souledit.navigation.thru` | operators | `/thru` |
| `souledit.navigation.thru.wand` | operators | Right clicks with the wand of `//wand -n`. |
| `souledit.navigation.unstuck` | operators | `/unstuck` |
| `souledit.navigation.up` | operators | `/up` |
| `souledit.nbt` | operators | Data of block entities in patterns, seeing it with `/tool info` and `//nbtinfo`, and what could run commands in files from the web. |
| `souledit.perf` | operators | `//perf` |
| `souledit.placement` | operators | `/placement`, `/toggleplace` |
| `souledit.preset.builder` | operators | Everything below [For builders](#for-builders) that is not denied to the player. |
| `souledit.region.center` | operators | `//center` |
| `souledit.region.curve` | operators | `//curve` |
| `souledit.region.deform` | operators | `//deform` |
| `souledit.region.faces` | operators | `//faces` |
| `souledit.region.fall` | operators | `//fall` |
| `souledit.region.fixlighting` | operators | `//fixlighting` |
| `souledit.region.flora` | operators | `//flora` |
| `souledit.region.forest` | operators | `//forest` |
| `souledit.region.hollow` | operators | `//hollow` |
| `souledit.region.lay` | operators | `//lay` |
| `souledit.region.line` | operators | `//line` |
| `souledit.region.move` | operators | `//move` |
| `souledit.region.naturalize` | operators | `//naturalize` |
| `souledit.region.overlay` | operators | `//overlay` |
| `souledit.region.regen` | operators | `//regen` |
| `souledit.region.replace` | operators | `//replace` |
| `souledit.region.revolve` | operators | `//revolve` |
| `souledit.region.set` | operators | `//set` |
| `souledit.region.smooth` | operators | `//smooth` |
| `souledit.region.snowsmooth` | operators | `//snowsmooth` |
| `souledit.region.stack` | operators | `//stack` |
| `souledit.region.update` | operators | `//update` |
| `souledit.region.walls` | operators | `//walls` |
| `souledit.registry` | operators | `//registry` |
| `souledit.reload` | operators | `/souledit reload` |
| `souledit.report` | operators | `/souledit report` |
| `souledit.schematic.delete` | operators | `/schem delete` |
| `souledit.schematic.formats` | operators | `/schem formats` |
| `souledit.schematic.list` | operators | `/schem list` |
| `souledit.schematic.load` | operators | `/schem load`, `/schem loadall` |
| `souledit.schematic.move` | operators | `/schem move` |
| `souledit.schematic.others` | operators | Schematics in the folders of others with `schematics.per-player`. |
| `souledit.schematic.overwrite` | operators | Overwriting, moving and deleting the schematics of others. |
| `souledit.schematic.save` | operators | `/schem save` |
| `souledit.schematic.share` | operators | `/schem share` |
| `souledit.search` | operators | `/searchitem` |
| `souledit.selection.allowed` | operators | `//wer` |
| `souledit.selection.chunk` | operators | `//chunk` |
| `souledit.selection.contract` | operators | `//contract` |
| `souledit.selection.count` | operators | `//count` |
| `souledit.selection.distr` | operators | `//distr` |
| `souledit.selection.draw` | operators | `//drawsel` |
| `souledit.selection.expand` | operators | `//expand` |
| `souledit.selection.hpos` | operators | `//hpos1`, `//hpos2` |
| `souledit.selection.inset` | operators | `//inset` |
| `souledit.selection.outset` | operators | `//outset` |
| `souledit.selection.pos` | operators | `//pos`, `//pos1`, `//pos2` |
| `souledit.selection.sel` | operators | `//sel` |
| `souledit.selection.shift` | operators | `//shift` |
| `souledit.selection.size` | operators | `//size` |
| `souledit.selection.trim` | operators | `//trim` |
| `souledit.selection.wand` | operators | `//wand` |
| `souledit.selection.wand.toggle` | operators | `/toggleeditwand` |
| `souledit.snapshot.list` | operators | `/snapshot list` |
| `souledit.snapshot.restore` | operators | `/snapshot after`, `/snapshot before`, `/restore`, `/snapshot sel`, `/snapshot use` |
| `souledit.status` | operators | `/souledit status` |
| `souledit.superpickaxe` | operators | `//`, `/superpickaxe single` |
| `souledit.superpickaxe.area` | operators | `/superpickaxe area` |
| `souledit.superpickaxe.bedrock` | operators | Breaking bedrock with the super pickaxe. |
| `souledit.superpickaxe.recursive` | operators | `/superpickaxe recursive` |
| `souledit.takeback` | operators | `/souledit takeback` |
| `souledit.timezone` | operators | `/souledit tz` |
| `souledit.tool.cycler` | operators | `/tool cycler` |
| `souledit.tool.cycler.any` | operators | `/tool cycler` on blocks that `tools.cycler-blocks` does not name. |
| `souledit.tool.deltree` | operators | `/tool deltree` |
| `souledit.tool.farwand` | operators | `/tool farwand` |
| `souledit.tool.floodfill` | operators | `/tool floodfill` |
| `souledit.tool.info` | operators | `/tool info`, `//getlighting`, `//nbtinfo` |
| `souledit.tool.inspect` | operators | `/tool inspect` |
| `souledit.tool.lrbuild` | operators | `/tool lrbuild` |
| `souledit.tool.navwand` | operators | `/tool navwand` |
| `souledit.tool.none` | operators | `/tool none` |
| `souledit.tool.repl` | operators | `/tool repl` |
| `souledit.tool.selwand` | operators | `/tool selwand` |
| `souledit.tool.stacker` | operators | `/tool stacker` |
| `souledit.tool.tree` | operators | `/tool tree` |
| `souledit.utility.butcher` | operators | `/butcher` |
| `souledit.utility.calc` | operators | `//calc` |
| `souledit.utility.drain` | operators | `//drain` |
| `souledit.utility.extinguish` | operators | `/extinguish` |
| `souledit.utility.fill` | operators | `//fill` |
| `souledit.utility.fillr` | operators | `//fillr` |
| `souledit.utility.fixlava` | operators | `/fixlava` |
| `souledit.utility.fixwater` | operators | `/fixwater` |
| `souledit.utility.green` | operators | `/green` |
| `souledit.utility.remove` | operators | `/remove` |
| `souledit.utility.removeabove` | operators | `/removeabove` |
| `souledit.utility.removebelow` | operators | `/removebelow` |
| `souledit.utility.removenear` | operators | `/removenear` |
| `souledit.utility.replacenear` | operators | `/replacenear` |
| `souledit.utility.snow` | operators | `/snow` |
| `souledit.utility.thaw` | operators | `/thaw` |
| `souledit.version` | operators | `/souledit version` |
| `souledit.web` | operators | Loading schematics and images from the web addresses that `web.allowed-hosts` names. |
| `souledit.world` | operators | `//world` |

## For builders

`souledit.preset.builder` brings these. One that is denied to a player stays denied.

`souledit.biome.info`, `souledit.biome.list`, `souledit.biome.replace`, `souledit.biome.set`, `souledit.brush.apply`, `souledit.brush.biome`, `souledit.brush.blendball`, `souledit.brush.butcher`, `souledit.brush.catenary`, `souledit.brush.circle`, `souledit.brush.cliff`, `souledit.brush.clipboard`, `souledit.brush.command`, `souledit.brush.copypaste`, `souledit.brush.cylinder`, `souledit.brush.deform`, `souledit.brush.dilate`, `souledit.brush.erode`, `souledit.brush.extinguish`, `souledit.brush.feature`, `souledit.brush.flatten`, `souledit.brush.forest`, `souledit.brush.gravity`, `souledit.brush.height`, `souledit.brush.heightmap`, `souledit.brush.layer`, `souledit.brush.line`, `souledit.brush.lower`, `souledit.brush.morph`, `souledit.brush.none`, `souledit.brush.options.mask`, `souledit.brush.options.material`, `souledit.brush.options.primary`, `souledit.brush.options.range`, `souledit.brush.options.scroll`, `souledit.brush.options.secondary`, `souledit.brush.options.size`, `souledit.brush.options.target`, `souledit.brush.options.targetoffset`, `souledit.brush.options.tracemask`, `souledit.brush.options.transform`, `souledit.brush.paint`, `souledit.brush.plugin`, `souledit.brush.populateschematic`, `souledit.brush.preset`, `souledit.brush.pull`, `souledit.brush.raise`, `souledit.brush.recursive`, `souledit.brush.rock`, `souledit.brush.scatter`, `souledit.brush.scattercommand`, `souledit.brush.set`, `souledit.brush.shatter`, `souledit.brush.smooth`, `souledit.brush.snow`, `souledit.brush.snowsmooth`, `souledit.brush.sphere`, `souledit.brush.splatter`, `souledit.brush.spline`, `souledit.brush.stencil`, `souledit.brush.surface`, `souledit.brush.surfacespline`, `souledit.brush.sweep`, `souledit.brush.visualize`, `souledit.cancel`, `souledit.clipboard.clear`, `souledit.clipboard.copy`, `souledit.clipboard.cut`, `souledit.clipboard.download`, `souledit.clipboard.flip`, `souledit.clipboard.paste`, `souledit.clipboard.place`, `souledit.clipboard.rotate`, `souledit.confirm`, `souledit.cui`, `souledit.generation.biome`, `souledit.generation.caves`, `souledit.generation.cone`, `souledit.generation.cylinder`, `souledit.generation.feature`, `souledit.generation.forest`, `souledit.generation.image`, `souledit.generation.ore`, `souledit.generation.pumpkins`, `souledit.generation.pyramid`, `souledit.generation.shape`, `souledit.generation.sphere`, `souledit.generation.structure`, `souledit.global-mask`, `souledit.global-transform`, `souledit.help`, `souledit.history.clear`, `souledit.history.redo`, `souledit.history.undo`, `souledit.limit`, `souledit.limits`, `souledit.navigation.ascend`, `souledit.navigation.ceil`, `souledit.navigation.descend`, `souledit.navigation.jumpto`, `souledit.navigation.jumpto.wand`, `souledit.navigation.thru`, `souledit.navigation.thru.wand`, `souledit.navigation.unstuck`, `souledit.navigation.up`, `souledit.placement`, `souledit.region.center`, `souledit.region.curve`, `souledit.region.deform`, `souledit.region.faces`, `souledit.region.fall`, `souledit.region.fixlighting`, `souledit.region.flora`, `souledit.region.forest`, `souledit.region.hollow`, `souledit.region.lay`, `souledit.region.line`, `souledit.region.move`, `souledit.region.naturalize`, `souledit.region.overlay`, `souledit.region.replace`, `souledit.region.revolve`, `souledit.region.set`, `souledit.region.smooth`, `souledit.region.snowsmooth`, `souledit.region.stack`, `souledit.region.update`, `souledit.region.walls`, `souledit.schematic.delete`, `souledit.schematic.formats`, `souledit.schematic.list`, `souledit.schematic.load`, `souledit.schematic.save`, `souledit.search`, `souledit.selection.allowed`, `souledit.selection.chunk`, `souledit.selection.contract`, `souledit.selection.count`, `souledit.selection.distr`, `souledit.selection.draw`, `souledit.selection.expand`, `souledit.selection.hpos`, `souledit.selection.inset`, `souledit.selection.outset`, `souledit.selection.pos`, `souledit.selection.sel`, `souledit.selection.shift`, `souledit.selection.size`, `souledit.selection.trim`, `souledit.selection.wand`, `souledit.selection.wand.toggle`, `souledit.superpickaxe`, `souledit.superpickaxe.area`, `souledit.superpickaxe.recursive`, `souledit.tool.cycler`, `souledit.tool.deltree`, `souledit.tool.farwand`, `souledit.tool.floodfill`, `souledit.tool.info`, `souledit.tool.lrbuild`, `souledit.tool.navwand`, `souledit.tool.none`, `souledit.tool.repl`, `souledit.tool.selwand`, `souledit.tool.stacker`, `souledit.tool.tree`, `souledit.utility.butcher`, `souledit.utility.calc`, `souledit.utility.drain`, `souledit.utility.extinguish`, `souledit.utility.fill`, `souledit.utility.fillr`, `souledit.utility.fixlava`, `souledit.utility.fixwater`, `souledit.utility.green`, `souledit.utility.remove`, `souledit.utility.removeabove`, `souledit.utility.removebelow`, `souledit.utility.removenear`, `souledit.utility.replacenear`, `souledit.utility.snow`, `souledit.utility.thaw`, `souledit.version`

## Placeholders

What other plugins show of a player, in a scoreboard for example, through Soulshale's placeholder service. Numbers come without separators; a value is empty where nothing can be said. Your own texts can have placeholders of other plugins, too: [for server operators](for-operators.md#placeholders).

| Placeholder | Example | Value |
|---|---|---|
| `%souledit_selection_shape%` | `cuboid` | The shape of the selection, as `//sel` names it. |
| `%souledit_selection_size%` | `10x5x8` | How far it reaches along x, y and z. |
| `%souledit_selection_width%` | `10` | How far it reaches along x. |
| `%souledit_selection_height%` | `5` | How far it reaches along y. |
| `%souledit_selection_length%` | `8` | How far it reaches along z. |
| `%souledit_selection_volume%` | `400` | How many blocks are selected. Large round shapes are counted in the background when somebody first asks; it is empty until then. |
| `%souledit_selection%` | `cuboid minecraft:overworld 0,64,0 9,68,7` | The selection for other plugins, see the [specification](specification.md#63-for-other-plugins). |
| `%souledit_world%` | `minecraft:the_nether` | The world chosen with `//world`; empty without one. |
| `%souledit_edit_progress%` | `42` | How far the running edit is, in percent. While it only reads, how far that is. |
| `%souledit_edit_changed%` | `1250000` | The blocks it has changed so far. |
| `%souledit_edit_seconds%` | `3` | The seconds since it has begun. |
| `%souledit_edit_speed%` | `416666` | The blocks it has changed per second on average. |
| `%souledit_edits_waiting%` | `2` | How many edits of the player wait behind the running one. |
| `%souledit_last_changed%` | `21504` | The blocks changed by the player's last edit, undo or redo that has changed any. |
| `%souledit_clipboard_size%` | `12x4x12` | How large the clipboard is along x, y and z, as it is turned now. |
| `%souledit_clipboard_volume%` | `310` | How many blocks it has. |
| `%souledit_fast%` | `true` | Whether `//fast` is on. |
| `%souledit_superpickaxe%` | `false` | Whether the super pickaxe is on. |
| `%souledit_server_running%` | `3` | How many edits run on the server, of all players. |
| `%souledit_server_waiting%` | `1` | How many edits wait on the server. |
| `%souledit_server_speed%` | `2400000` | The blocks all edits change per second. |
| `%souledit_limit_<limit>%` | `10000000` | What holds for the player, -1 for no limit. `<limit>` is one of `changes`, `volume`, `waiting`, `radius`, `brush_radius`, `iterations`, `clipboard`, `clipboards`, `entities`, `block_entities`, `points`, `delete_chunks`, `regen_chunks`, `history_days`, `history_mb`, `schematics`, `schematic_mb`. |

## Settings

They are in `plugins/souledit/config.toml`; `/souledit reload` reads them again.

### `[commands]`

| Setting | Default | What it does |
|---|---|---|
| `familiar-names` | `true` | Whether the tools also answer without /tool, such as /tree. A name another plugin has already taken stays with it. |

### `[permissions]`

| Setting | Default | What it does |
|---|---|---|
| `off` | `[]` | Permissions nobody has, not even operators, the console and command blocks. Whoever types a command that needs one is told that there is none, and the help leaves it out. With .\* at the end also all below: ["souledit.selection.draw", "souledit.brush.\*"]. |

### `[log]`

| Setting | Default | What it does |
|---|---|---|
| `commands` | `false` | Whether the server's log names every command of SoulEdit with who typed it. |
| `file` | `""` | A file that gets the same lines, each with its time, such as "commands.log". It counts from the folder of this file and only grows. Empty means the server's log alone. |

### `[messages]`

| Setting | Default | What it does |
|---|---|---|
| `prefix` | `"SoulEdit"` | The name in front of messages to players; its colours are in the section "colors". Or a whole beginning with colours of its own, such as "\<gold>Name\</gold> \<gray>:". "": none. |
| `default-language` | `"en_us"` | What players read whose own language has no texts, as its file is called: "de". |
| `clicks` | `"hotbar"` | Where players read what a click with a tool or brush has done: "hotbar" is the line above the hotbar, "chat" the chat. |

### `[confirm]`

| Setting | Default | What it does |
|---|---|---|
| `seconds` | `30` | Seconds within which //confirm has to follow a command that asks for it. Unit: seconds. |
| `blocks` | `0` | Edits that cover more blocks than this ask for it. 0 means that none does. Unit: blocks. `0`: none. |
| `delete-chunks` | `true` | Whether /delchunks asks for it. |
| `delete-schematics` | `true` | Whether /schem delete \* asks for it. |

### `[progress]`

| Setting | Default | What it does |
|---|---|---|
| `show` | `true` | Whether players see above the hotbar how far a long edit is. |
| `after-seconds` | `2` | Seconds an edit has to run before they do. Unit: seconds. |

### `[blocks]`

| Setting | Default | What it does |
|---|---|---|
| `disallowed` | `[]` | Blocks that nobody without the permission souledit.anyblock may place, such as ["bedrock", "#minecraft:beds"]: a pattern with them is refused, and pasting, stacking and all other edits leave them out. Only //undo brings back what was there. With # in front they are tags of the game. |

### `[patterns]`

| Setting | Default | What it does |
|---|---|---|
| `fixed-noise` | `true` | Whether the patches of #simplex, #perlin, #voronoi and #rmf lie at the same places in every edit, so that neighbouring edits fit together. With false each edit has patches of its own. |

### `[senders]`

| Setting | Default | What it does |
|---|---|---|
| `command-blocks` | `false` | Whether command blocks, functions and /execute may run SoulEdit's commands. They do so without any check of permissions. |

### `[colors]`

The colours of messages. Each is black, dark_blue, dark_green, dark_aqua, dark_red, dark_purple, gold, gray, dark_gray, blue, green, aqua, red, light_purple, yellow, white, any other as "#ffaa00", or "none" for the colour of the text around it. With " bold" behind it the text is bold.

| Setting | Default | What it does |
|---|---|---|
| `text` | `"gray"` | Texts. |
| `hint` | `"gray"` | Hints, and the way out behind a refusal. |
| `value` | `"white"` | Values in texts: numbers, names, places. |
| `heading` | `"white"` | Titles of lists. |
| `name` | `"#e6b04a"` | The name in front of messages, and entries of lists that can be clicked. |
| `command` | `"#e6b04a"` | Commands and words to type or click. |
| `separator` | `"dark_gray"` | What separates parts: the sign behind the name, dots, arrows beside pages. |
| `error` | `"red"` | Refusals and mistakes. The faulty word is underlined as well. |

### `[session]`

| Setting | Default | What it does |
|---|---|---|
| `keep-days` | `14` | Days until the selection, clipboard, history and settings of a player who does not come back are deleted. Unit: days. |

### `[side-effects]`

| Setting | Default | What it does |
|---|---|---|
| `neighbors` | `false` | Whether the blocks around an edit react to it: sand falls, water flows, fences connect. Makes edits much slower, and //undo does not take back what the blocks do then. Players switch it for themselves with //perf. |

### `[chunks]`

| Setting | Default | What it does |
|---|---|---|
| `generate-missing` | `true` | Whether edits generate chunks that nobody has ever been to. With false they leave them out and tell their number. Commands that only read never generate any. |
| `regen-side` | `16` | How many chunks along each side //regen generates together. More are faster per chunk and take more memory: about 24 MB for 16. The squares lie on a fixed grid, so another number can change single blocks of the result. Unit: chunks. |
| `restore-days` | `14` | Days for which /restorechunks can bring back what /delchunks has deleted. Until then it takes as much disk as before, in the folder "trim" of the server. 0 means that it cannot be brought back. Unit: days. |
| `restore-mb` | `4096` | Megabytes of disk for that. The oldest deletions go first; the last one stays whatever its size. Unit: MB. |
| `min-free-mb` | `1024` | /delchunks stops when fewer megabytes than this are free on the disk. Unit: MB. |
| `keep-spawn` | `2` | Chunks around the spawn of the world that /delchunks leaves alone, in each direction. In the End it is the exit portal, which does not come back. -1 means that it leaves none alone. Unit: chunks. `-1`: none. |
| `keep-homes` | `-1` | The same around beds, respawn anchors and the places where players have died or left the game. Unit: chunks. `-1`: none. |

### `[fast]`

| Setting | Default | What it does |
|---|---|---|
| `mode` | `"no-history"` | What //fast on does: "no-history" writes edits without a history, so that they cannot be undone; "side-effects" keeps the history and leaves out all side effects of //perf. |

### `[protection]`

| Setting | Default | What it does |
|---|---|---|
| `region-restrictions` | `true` | Whether every edit, also //undo and //redo, leaves out blocks in protected areas that the player may not edit. The permission souledit.bypass.regions has the same effect as false for a single player. |

### `[inventory]`

| Setting | Default | What it does |
|---|---|---|
| `enable` | `false` | Whether players pay for the blocks their edits place with items of their inventory. What they do not have is left out and listed. //undo gives back the items of blocks that still stand there. Operators do not pay unless the permission souledit.inventory.unrestricted is taken from them; the console and command blocks never do. Contents of chests and entities are not pasted by those who pay. |
| `free-in-creative` | `false` | Whether players in creative mode do not pay. |
| `give-back` | `false` | Whether players who pay get the items of the blocks their edits remove, as far as they fit into the inventory. //undo then takes them again, and leaves out what is missing. |
| `free` | `["minecraft:water", "minecraft:lava", "minecraft:fire"]` | Blocks that cost nothing. With # in front they are tags of the game. |
| `never` | `[]` | Blocks that nobody who pays can place, in the same way. |

### `[engine]`

| Setting | Default | What it does |
|---|---|---|
| `tick-budget-ms` | `8` | Milliseconds per tick and world that edits may take on the world's thread. The server needs about as much again on other threads, to compute light and to send the blocks. Unit: ms. **Counts after a restart.** |
| `target-tick-ms` | `40` | Ticks shall not take longer than this many milliseconds: the closer they are, the less time edits get. Unit: ms. **Counts after a restart.** |
| `min-budget-ms` | `1` | Milliseconds per tick that edits always get, so that they end on an overloaded server too. Unit: ms. **Counts after a restart.** |
| `memory-mb` | `0` | Megabytes of blocks that all running edits hold together at most, however large they are. 0 means 256, in the WASM build 32. There it has to fit, together with the clipboards, into the memory of the plugin, 128 MiB unless plugins/wasm/permissions.toml allows more. Unit: MB. **Counts after a restart.** |
| `workers` | `0` | Threads that compute edits. 0 means half of the processor's cores, at most 8. The WASM build always has one. Unit: threads. **Counts after a restart.** |

### `[api]`

What other plugins may do with this one.

| Setting | Default | What it does |
|---|---|---|
| `enabled` | `true` | Whether other plugins may use the functions of this one, and add things to it. Without them it still answers whether something is allowed, fills in placeholders and tells its events. |
| `denied-plugins` | `[]` | The ids of plugins that may not, each in quotes. |
| `max-open-orders` | `64` | How many orders of one plugin may wait or run at a time. An order is what takes longer than a moment. |
| `log-changes` | `false` | Whether each change another plugin makes is a line in the log. |
| `max-changed-blocks` | `-1` | The most blocks that an edit of another plugin may change; then it stops. -1 means no limit. If the edit is for a player, the limits of that player hold instead. Unit: blocks. `-1`: none. |
| `max-changed-blocks-of-agents` | `5000000` | The same for a build of an AI agent, which other plugins such as SoulMCP let in. Unit: blocks. `-1`: none. |
| `clipboard-minutes` | `10` | After how many minutes without use a clipboard of another plugin goes. 0 keeps it until that plugin is switched off. Unit: minutes. |

### `[clipboard]`

| Setting | Default | What it does |
|---|---|---|
| `memory-mb` | `0` | Megabytes of memory that the clipboards of all players and the blocks of running //move and //stack take together at most. What does not fit goes to disk. 0 means 64, in the WASM build 16. Unit: MB. **Counts after a restart.** |
| `max-file-mb` | `0` | Megabytes of disk that a clipboard takes at most. Every player's clipboard is kept there for the next visit. 0 means 1024, in the WASM build 256. Unit: MB. |

### `[schematics]`

| Setting | Default | What it does |
|---|---|---|
| `folder` | `"schematics"` | The folder of the schematics, from the folder of this file. |
| `per-player` | `false` | Whether every player has a folder of their own in it, named by their UUID. Those with souledit.schematic.others also reach the folders of others, with the UUID before the name. |
| `allow-symlinks` | `false` | Whether links in the folder are followed, wherever they lead. |
| `load-older` | `true` | Whether files of older versions of the game are loaded, also .schematic files from before Minecraft 1.13. Their blocks, chests, signs, entities and biomes are upgraded. Many full chests take a while. |
| `upgrade-workers` | `0` | How many of the threads that compute edits upgrade a file at the same time. Edits go first. 0 means as many as there are. The WASM build always has one. Unit: threads. |
| `upgrade-memory-mb` | `200` | Megabytes of memory that the server may need at the same time to upgrade files. 200 are enough for the largest chest, sign or entity that it takes, one with 2 MB of data. With less, the largest ones lose their data. The blocks of a .schematic file come all the same, only slower. Unit: MB. |

### `[web]`

| Setting | Default | What it does |
|---|---|---|
| `allowed-hosts` | `[]` | The servers from which players with the permission souledit.web may load schematics and images, as in /schem load https://example.com/house.schem. Each name means only itself, "\*.example.com" all names below it, and "example.com:8443" a port other than 443. With an empty list nobody loads anything. Name only servers you trust with what lies on them. Servers in your own network are never asked. The WASM build has no access to the web at all. |
| `destinations` | `{}` | Where /schem share and /download send a clipboard, by the name players choose it with: { site = "https://example.com/upload/secret" }. The first one in the order of the names counts when none is named. A program of yours has to answer there; docs/for-operators.md says how. Only the operator sees the address, so it can hold a secret. With none nobody can share. |
| `max-file-mb` | `50` | The most megabytes of a file that is loaded or shared. Unit: MB. |
| `max-unpacked-mb` | `1024` | The most megabytes of a loaded schematic once it is unpacked. Unit: MB. |
| `timeout-seconds` | `60` | Seconds that a file may take on its way. Unit: seconds. |
| `max-transfers` | `4` | How many files may be on their way or, once they have come, be read at once, for all players together. Everybody has one at a time. |
| `certificates` | `""` | A PEM file with certificates of authorities to trust besides those of the system, from the folder of this file. "" means only those of the system. |

### `[snapshots]`

| Setting | Default | What it does |
|---|---|---|
| `folder` | `"backups"` | The folder with the backups of the worlds, out of which /restore brings back a selection. It is only read. From the folder of the server, where the default is the one Soulshale puts its own backups in; for the WASM build from the folder of this file, and it gets those of the server with /wasm grant souledit backups.read. Copies of folders, .zip, .tar, .tar.gz and .tar.zst files work too, if the time is in their name. "" switches /restore and /snapshot off. |
| `time-zone` | `""` | The time zone of the times in the names of the backups, and of dates typed by players who have not chosen one with /souledit tz: a name such as "Europe/Berlin" or a distance such as "+02:00". "" is that of the server. The times in the names of Soulshale's own backups are always in UTC. |
| `load-older` | `true` | Whether backups of older versions of the game can be used, from Minecraft 1.2 on. Their blocks, chests, signs, entities and biomes are upgraded, with the memory of [schematics]. |
| `max-unpacked-mb` | `4096` | Megabytes of disk that a /restore may take until it is over. Backups that are packed have to be unpacked first, but only the parts of them that are needed. Unit: MB. |

### `[wand]`

| Setting | Default | What it does |
|---|---|---|
| `item` | `"minecraft:wooden_axe"` | The item that selects: left click sets the first point, right click the second. |
| `navigation-item` | `"minecraft:compass"` | The item //wand -n gives, to move with. |
| `navigation-range` | `100` | How many blocks away a block may be to which a left click with that wand goes. Unit: blocks. |

### `[selection]`

| Setting | Default | What it does |
|---|---|---|
| `chunk-full-height` | `false` | Whether //chunk selects the whole height of the world instead of 256 blocks. |
| `draw-default` | `false` | Whether players see the outline of their selection without typing //drawsel. |

### `[outline]`

| Setting | Default | What it does |
|---|---|---|
| `line-block` | `"minecraft:red_concrete"` | The block the lines of //drawsel are made of. Changes of this section show with the next change of the selection. |
| `first-block` | `"minecraft:lime_stained_glass"` | The block around the first point. |
| `point-block` | `"minecraft:light_blue_stained_glass"` | The block around all other points. |
| `line-width` | `0.06` | How thick the lines are, in blocks. Unit: blocks. |
| `client-mod` | `true` | Whether players with the client mod WorldEdit CUI see their selection through it, without typing //drawsel. Nothing is sent to players without it. |

### `[trace]`

| Setting | Default | What it does |
|---|---|---|
| `max-range` | `300` | How many blocks away a block may be that a player looks at, for commands such as //hpos1. Unit: blocks. |

### `[brush]`

| Setting | Default | What it does |
|---|---|---|
| `allow-blocks` | `true` | Whether brushes can be bound to blocks. Such a block cannot be placed while it is a brush. |
| `max-waiting` | `10` | How many clicks with brushes and tools wait for the edit of an earlier one. Further ones do nothing. max-waiting of the limits holds too. |
| `image-folder` | `"heightmaps"` | The folder of the images for //image and for brushes such as heightmap, from the folder of this file. The images are PNG files. |
| `max-image-size` | `4096` | The most pixels such an image may have along each side. Unit: pixels. |
| `max-schematics` | `100` | The most schematics that a brush reads from a folder. |
| `copy-reach` | `32` | How many blocks from the clicked one the copypaste brush looks for parts of an object. The memory it needs meanwhile grows with the cube of this. Unit: blocks. |
| `outline-reach` | `128` | How many blocks from the clicked one an outline may reach that /brush spline -o joins. Unit: blocks. |
| `max-commands` | `100` | The most commands that one click with the command brushes runs. |
| `max-saved` | `50` | The most brushes that a player can save with /savebrush. |
| `max-shared` | `200` | The most brushes that can be saved for everybody with /savebrush -g. |
| `preview-ticks` | `4` | How many ticks pass between two looks at where a player with /visualize aims. Unit: ticks. |
| `preview-block` | `"minecraft:glass"` | The block that shows them what the next click changes. |
| `preview-blocks` | `4096` | The most blocks they are shown at once. Of a click that changes more they see the box around it, in the lines of [outline]. Unit: blocks. |
| `natural-blocks` | `["#minecraft:dirt", "#minecraft:grass_blocks", "#minecraft:base_stone_overworld", "#minecraft:base_stone_nether", "#minecraft:sand", "#minecraft:terracotta", "#minecraft:ice", "#minecraft:coal_ores", "#minecraft:copper_ores", "#minecraft:iron_ores", "#minecraft:gold_ores", "#minecraft:redstone_ores", "#minecraft:lapis_ores", "#minecraft:diamond_ores", "#minecraft:emerald_ores", "minecraft:grass_block", "minecraft:podzol", "minecraft:mycelium", "minecraft:mud", "minecraft:moss_block", "minecraft:pale_moss_block", "minecraft:gravel", "minecraft:clay", "minecraft:sandstone", "minecraft:red_sandstone", "minecraft:snow_block", "minecraft:powder_snow", "minecraft:calcite", "minecraft:dripstone_block", "minecraft:sulfur", "minecraft:cinnabar", "minecraft:magma_block", "minecraft:obsidian", "minecraft:soul_sand", "minecraft:soul_soil", "minecraft:crimson_nylium", "minecraft:warped_nylium", "minecraft:end_stone"]` | What /brush smooth -n takes for natural ground: blocks, and with # in front the tags of the game. It leaves out everything else, such as buildings. |

### `[butcher]`

| Setting | Default | What it does |
|---|---|---|
| `default-radius` | `-1` | The radius of /butcher when none is typed. -1 means all loaded chunks of the world. Unit: blocks. |
| `max-radius` | `-1` | How far /butcher and /brush butcher reach at most, for everybody. -1 means no limit but max-radius and max-brush-radius of the player. Unit: blocks. `-1`: none. |

### `[tools]`

| Setting | Default | What it does |
|---|---|---|
| `cycler-blocks` | `[]` | The blocks that /tool cycler works on, such as ["oak_stairs", "lever"]. With an empty list it works on all. The permission souledit.tool.cycler.any has the same effect for a single player. |
| `deltree-max-blocks` | `10000` | How many blocks a tree may have that /tool deltree removes. A larger one stays. Unit: blocks. |
| `deltree-range` | `64` | How far from the clicked block, in each direction, it looks for the tree. Unit: blocks. |
| `info-max-length` | `1000` | How many characters of a block's data /tool info shows. Unit: characters. |
| `inspect-lines` | `10` | How many edits /tool inspect lists on a page. |
| `inspect-radius` | `10` | The radius of the //frb that a click on such a line fills in. Unit: blocks. |

### `[superpickaxe]`

| Setting | Default | What it does |
|---|---|---|
| `max-range` | `5` | How far /superpickaxe area and recursive may reach. Unit: blocks. |
| `drops` | `true` | Whether a block that the super pickaxe breaks drops as an item. |
| `drops-many` | `true` | The same for /superpickaxe area and recursive, which break many blocks at once. |

### `[navigation]`

| Setting | Default | What it does |
|---|---|---|
| `max-wall` | `6` | How thick a wall may be that /thru goes through, and how far away it may begin. Unit: blocks. |
| `max-drop` | `2` | How many blocks lower than before the ground behind the wall may be. Unit: blocks. |
| `hold` | `"glass"` | What keeps players up after /ceil and /up: "glass" puts a block of glass below their feet, "flight" lets them fly, if they may; for others it is glass too. |

### `[naturalize]`

| Setting | Default | What it does |
|---|---|---|
| `ground` | `["#minecraft:dirt", "#minecraft:grass_blocks", "#minecraft:base_stone_overworld"]` | What //naturalize takes for ground and turns into grass, dirt and stone: blocks, and with # in front the tags of the game. |
| `top` | `"minecraft:grass_block"` | The block on top. |
| `soil` | `"minecraft:dirt"` | The block below it. |
| `soil-depth` | `3` | How many layers of that there are. Unit: blocks. |
| `stone` | `"minecraft:stone"` | The block of all deeper layers. |

### `[plants]`

| Setting | Default | What it does |
|---|---|---|
| `height` | `10` | How many blocks above and below you /forestgen and /pumpkins look for ground. Unit: blocks. |
| `pumpkin-density` | `2.0` | In how many percent of the columns with grass /pumpkins starts a patch. Unit: %. |
| `left-out` | `["minecraft:wither_rose"]` | Flowers that //flora does not plant. |

### `[caves]`

| Setting | Default | What it does |
|---|---|---|
| `keep` | `["minecraft:bedrock"]` | What //caves leaves where it is, besides water, lava and the blocks next to them: blocks, and with # in front the tags of the game. |

### `[defaults]`

What commands take for an argument that is left out. The help shows the values from here.

| Setting | Default | What it does |
|---|---|---|
| `brush-apply-radius` | `5` | The radius of /brush apply. |
| `brush-biome-radius` | `5` | The radius of /brush biome. |
| `brush-blendball-radius` | `5` | The radius of /brush blendball. |
| `brush-butcher-radius` | `5` | The radius of /brush butcher. |
| `brush-circle-radius` | `5` | The radius of /brush circle. |
| `brush-flatten-radius` | `5` | The radius of /brush flatten. |
| `brush-cylinder-radius` | `2` | The radius of /brush cylinder. |
| `brush-cylinder-height` | `1` | The height of /brush cylinder; a negative one goes down. |
| `brush-deform-radius` | `5` | The radius of /brush deform. |
| `brush-dilate-radius` | `5` | The radius of /brush dilate. |
| `brush-erode-radius` | `5` | The radius of /brush erode. |
| `brush-extinguish-radius` | `5` | The radius of /brush extinguish. |
| `brush-feature-radius` | `5` | The radius of /brush feature. |
| `brush-feature-density` | `5` | In how many percent of the columns /brush feature places one. |
| `brush-forest-radius` | `5` | The radius of /brush forest. |
| `brush-forest-density` | `20` | In how many percent of the columns /brush forest plants a tree. |
| `brush-gravity-radius` | `5` | The radius of /brush gravity. |
| `brush-height-radius` | `5` | The radius of /brush height. |
| `brush-heightmap-radius` | `5` | The radius of /brush heightmap. |
| `brush-raise-radius` | `5` | The radius of /brush raise and lower. |
| `brush-morph-radius` | `5` | The radius of /brush morph. |
| `brush-paint-radius` | `5` | The radius of /brush paint. |
| `brush-populateschematic-radius` | `30` | The radius of /brush populateschematic. |
| `brush-populateschematic-points` | `5` | At how many places /brush populateschematic pastes. |
| `brush-pull-radius` | `5` | The radius of /brush pull. |
| `brush-recursive-radius` | `5` | The radius of /brush recursive. |
| `brush-rock-radius` | `10` | The radius of /brush rock. |
| `brush-scatter-radius` | `5` | The radius of /brush scatter. |
| `brush-scatter-points` | `5` | How many blocks /brush scatter sets. |
| `brush-set-radius` | `5` | The radius of /brush set. |
| `brush-shatter-radius` | `10` | The radius of /brush shatter. |
| `brush-shatter-count` | `10` | Into how many pieces /brush shatter breaks the ground. |
| `brush-smooth-radius` | `2` | The radius of /brush smooth. |
| `brush-smooth-iterations` | `4` | How often /brush smooth smooths with a click. |
| `brush-snow-radius` | `5` | The radius of /brush snow. |
| `brush-snowsmooth-radius` | `2` | The radius of /brush snowsmooth. |
| `brush-snowsmooth-iterations` | `4` | How often /brush snowsmooth smooths with a click. |
| `brush-sphere-radius` | `2` | The radius of /brush sphere. |
| `brush-splatter-radius` | `5` | The radius of /brush splatter. |
| `brush-stencil-radius` | `5` | The radius of /brush stencil. |
| `brush-surface-radius` | `5` | The radius of /brush surface. |
| `caves-size` | `8` | How many chunks a cave of //caves can lead away from its start. |
| `caves-frequency` | `40` | The most caves of //caves that start in a chunk; mostly there are far fewer. |
| `caves-rarity` | `7` | Caves of //caves start in one of so many chunks. |
| `caves-min-y` | `8` | The lowest height of the caves of //caves. |
| `caves-max-y` | `127` | The highest height of the caves of //caves. |
| `caves-systems` | `1` | The rooms of a cave system of //caves. |
| `caves-system-rarity` | `25` | How many percent of the caves of //caves are systems: rooms with several tunnels. |
| `caves-pocket-rarity` | `0` | How many percent of the other caves of //caves are pockets: groups of short tunnels. |
| `caves-pocket-min` | `0` | The fewest tunnels of a pocket of //caves. |
| `caves-pocket-max` | `3` | The most tunnels of a pocket of //caves. |
| `forestgen-size` | `10` | How far around you /forestgen plants, in blocks. |
| `forestgen-tree` | `"oak"` | The kind of tree of /forestgen. |
| `forestgen-density` | `5` | In how many percent of the columns /forestgen plants a tree. |
| `pumpkins-size` | `10` | How far around you /pumpkins plants, in blocks. |
| `flora-density` | `10` | In how many percent of the columns //flora plants something. |
| `forest-tree` | `"oak"` | The kind of tree of //forest. |
| `forest-density` | `5` | In how many percent of the columns //forest plants a tree. |
| `download-format` | `"sponge.3"` | The format of the files that /download sends. |
| `schem-save-format` | `"sponge.3"` | The format of the files that //schem save writes. |
| `schem-share-format` | `"sponge.3"` | The format of the files that /schem share sends. |
| `tool-stacker-range` | `10` | How many blocks /tool stacker sets in a row. |
| `tool-tree-tree` | `"oak"` | The kind of tree of /tool tree. |
| `extinguish-radius` | `40` | The radius of /extinguish. |
| `green-radius` | `10` | The radius of /green. |
| `removenear-radius` | `50` | The radius of /removenear. |
| `snow-radius` | `10` | The radius of /snow. |
| `thaw-radius` | `10` | The radius of /thaw. |

### `[ores]`

The veins of //ores, each with a name of your choice and the arguments of //ore: which blocks they replace, what they consist of, blocks per vein, how many may start in a chunk, in how many percent of the cases they do, lowest and highest height. If this section is there, only the veins it names count.

| Setting | Default | What it does |
|---|---|---|
| `coal` | `["##stone_ore_replaceables", "coal_ore", 16, 20, 100, 0, 192]` | Coal in stone. |
| `copper` | `["##stone_ore_replaceables", "copper_ore", 10, 15, 100, -16, 112]` | Copper in stone. |
| `deepslate-coal` | `["##deepslate_ore_replaceables", "deepslate_coal_ore", 16, 20, 100, 0, 192]` | Coal in deepslate. |
| `deepslate-copper` | `["##deepslate_ore_replaceables", "deepslate_copper_ore", 10, 15, 100, -16, 112]` | Copper in deepslate. |
| `deepslate-diamond` | `["##deepslate_ore_replaceables", "deepslate_diamond_ore", 6, 6, 100, -64, 16]` | Diamonds in deepslate. |
| `deepslate-emerald` | `["##deepslate_ore_replaceables", "deepslate_emerald_ore", 2, 5, 100, 0, 256]` | Emeralds in deepslate. |
| `deepslate-gold` | `["##deepslate_ore_replaceables", "deepslate_gold_ore", 8, 5, 100, -64, 32]` | Gold in deepslate. |
| `deepslate-iron` | `["##deepslate_ore_replaceables", "deepslate_iron_ore", 8, 14, 100, -64, 72]` | Iron in deepslate. |
| `deepslate-lapis` | `["##deepslate_ore_replaceables", "deepslate_lapis_ore", 6, 4, 100, -64, 64]` | Lapis lazuli in deepslate. |
| `deepslate-redstone` | `["##deepslate_ore_replaceables", "deepslate_redstone_ore", 7, 10, 100, -64, 16]` | Redstone in deepslate. |
| `diamond` | `["##stone_ore_replaceables", "diamond_ore", 6, 6, 100, -64, 16]` | Diamonds in stone. |
| `emerald` | `["##stone_ore_replaceables", "emerald_ore", 2, 5, 100, 0, 256]` | Emeralds in stone. |
| `gold` | `["##stone_ore_replaceables", "gold_ore", 8, 5, 100, -64, 32]` | Gold in stone. |
| `iron` | `["##stone_ore_replaceables", "iron_ore", 8, 14, 100, -64, 72]` | Iron in stone. |
| `lapis` | `["##stone_ore_replaceables", "lapis_ore", 6, 4, 100, -64, 64]` | Lapis lazuli in stone. |
| `redstone` | `["##stone_ore_replaceables", "redstone_ore", 7, 10, 100, -64, 16]` | Redstone in stone. |

### `[limits.default]`

Limits for everybody but operators, who have souledit.limit.unrestricted. Only those of the history hold for operators and the console too. -1 means no limit. More groups can be added as [limits.\<name>]. A player with the permission souledit.limit.\<name> has the limits of that group instead of these, stricter ones too, and with several groups the most generous value of them. What a group does not name comes from here. //limits [player] shows what holds for a player.

| Setting | Default | What it does |
|---|---|---|
| `max-changes` | `10000000` | Changed blocks of an edit. Unit: blocks. `-1`: none. |
| `max-volume` | `50000000` | Blocks an edit may look at: the volume of the selection or shape. Unit: blocks. `-1`: none. |
| `max-waiting` | `10` | Edits of a player that wait behind the running one. `-1`: none. |
| `max-radius` | `256` | Radius of generation and utility commands. Unit: blocks. `-1`: none. |
| `max-brush-radius` | `6` | Size of brushes. Unit: blocks. `-1`: none. |
| `max-iterations` | `20` | Passes of smoothing. `-1`: none. |
| `max-clipboard` | `50000000` | Volume of a clipboard or a loaded schematic. Unit: blocks. `-1`: none. |
| `max-clipboards` | `100` | Clipboards that /schem loadall fills at once. `-1`: none. |
| `max-entities` | `1000` | Entities an edit creates. `-1`: none. |
| `max-block-entities` | `50000` | Block entities an edit creates. `-1`: none. |
| `max-points` | `20` | Points of polygon, convex and curve selections. `-1`: none. |
| `max-delete-chunks` | `1000` | Chunks that /delchunks deletes at once. Unit: chunks. `-1`: none. |
| `max-regen-chunks` | `4096` | Chunks that //regen generates at once. Unit: chunks. `-1`: none. |
| `max-history-days` | `7` | Days of history kept per player. Unit: days. `-1`: none. |
| `max-history-mb` | `1024` | Megabytes of history kept per player. Unit: MB. `-1`: none. |
| `max-schematics` | `200` | Number of schematics stored per player. `-1`: none. |
| `max-schematic-mb` | `200` | Megabytes of schematics stored per player. Unit: MB. `-1`: none. |

---

Written with `UPDATE_REFERENCE=1 cargo test --package=souledit-commands reference`.
