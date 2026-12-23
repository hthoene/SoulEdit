# Changelog

## Unreleased

- `/souledit version` shows version, build and server, `/souledit status` what the plugin is doing, `/souledit reload` reads settings and texts again.
- `//help` lists the commands and explains each one; `/searchitem` finds blocks and items.
- `//wand` gives the selection wand; `//pos1`, `//pos2`, `//pos`, `//hpos1`, `//hpos2` and `//chunk` select without it. `/toggleeditwand` switches the wand off and on.
- `//sel` switches between cuboid, extend, poly, ellipsoid, sphere, cyl, convex and fuzzy; `//expand`, `//contract`, `//shift`, `//outset` and `//inset` change the selection, `//size` describes it. The shape `fuzzy` selects all connected blocks of the clicked kind or, as `fuzzy=<mask>`, all that match.
- `/undo` and `/redo` take edits back and repeat them, several at once with `/undo 5`, also after a restart of the server. The contents of chests are kept. `/clearhistory` deletes the history. With `//fast on` edits cannot be undone. `max-history-days` and `max-history-mb` hold for operators and the console too.
- Edits load the chunks they need by themselves, without holding up ticks, and generate those that never were; `chunks.generate-missing = false` leaves them out.
- Edits, undo and redo leave protected areas untouched when a protection plugin is installed, and tell you how many blocks were skipped. `region-restrictions` in `config.toml` switches this off, `souledit.bypass.regions` skips it for a player.
- `//copy`, `//cut` and `//paste` copy, move and repeat builds, with the contents of chests and the texts of signs. `//rotate` and `//flip` turn and mirror them in between, `/clearclipboard` empties the clipboard, `//size -c` describes it, and the pattern `#clipboard` repeats it. The clipboard outlasts a relog, but not yet a restart. `clipboard.memory-mb` limits the memory for all of them.
- `/schem save` and `/schem load` keep builds as files that other editors read, with the contents of chests and with biomes: Sponge versions 3 and 2 and Minecraft's structure files, version 1 for loading. `/schem list`, `/schem move` and `/schem delete` look after the files, `/schem formats` lists the formats. Entities are left out for now, and files of older versions of the game are loaded only if nothing in them has changed since. `[schematics]` in `config.toml` sets the folder, a folder for each player and links; `max-schematics` and `max-schematic-mb` limit what a player keeps.
- `/brush clipboard` pastes the clipboard at every click, with `-r` turned at random.
- `//drawsel` shows the outline of your selection. Only you see it, and no client mod is needed.
- Other plugins can read a player's selection with the placeholders `souledit_selection` and `souledit_world` and set it with the event `souledit:select`, also in the WASM build.
- `//fast`, `//limit`, `//perf`, `//world`, `/placement` and `/toggleplace` change how your edits work, `//confirm` runs a command that asked first.
- `/brush sphere`, `/brush cylinder` and `/brush smooth` bind a brush to the item in your hand; a right click works wherever you look, also while a huge edit runs. `/mask`, `/material`, `/size`, `/range` and `/tracemask` change the brush, `/brush none` removes it. Brushes are kept over a restart.
- More brushes: `set` fills a shape, `surface`, `splatter` and `scatter` paint the ground, `raise`, `lower`, `gravity`, `erode`, `dilate`, `morph` and `blendball` shape terrain, `line` and `spline` draw from click to click, `forest` lets trees grow, `biome` sets the biome, `extinguish` puts out fires and `butcher` removes hostile mobs, others too with its flags.
- `/tool` binds tools to the item in your hand: `tree`, `repl`, `cycler`, `floodfill`, `deltree`, `stacker`, `lrbuild`, `info`, `selwand`, `farwand` and `navwand`. `/tool none` removes them. The short names, such as `/tree`, work too unless `commands.familiar-names` is off.
- `//` switches the super pickaxe on, with which a left click breaks blocks at once; `/superpickaxe single`, `area` and `recursive` choose how many. Broken blocks drop their items unless the settings say otherwise.
- `/thru` goes through a wall and `/jumpto` to the block in view. `//wand -n` gives a wand that does both.
- `//setbiome` and `//replacebiome` change biomes block by block, `/biomeinfo` shows those of the selection, `/biomelist` all of the server. Changed biomes count for `max-changes` and in the messages.
- `/butcher` removes hostile mobs, others too with its flags, and `/remove` things such as items, arrows and boats; `/undo` brings them back with their data. NPCs of plugins stay, and so do mobs a protection plugin guards, also with the brush `butcher`. `butcher.default-radius` sets the radius when none is typed.
- `/chunkinfo` tells about the chunk you are in, `/listchunks` lists those of the selection.
- `/ascend` and `/descend` go up and down by floors, `/ceil` goes to the ceiling and `/up` straight up. Glass below your feet or flight keeps you there; `navigation.hold` in `config.toml` says which, `-g` and `-f` choose for once. `/unstuck` gets you out of a block.
- `/undo` also takes back biomes set with the pattern `$<biome>`.
- `//walls` and `//faces` set the sides of the selection, `//overlay` covers its surface. `//move` moves the selected blocks and `//stack` repeats them, with the contents of chests and the texts of signs.
- `//smooth` evens out the terrain in the selection, `//snowsmooth` also shows its heights with layers of snow, and `//naturalize` turns the ground into grass, dirt and stone; `naturalize.ground` in `config.toml` says what counts as ground.
- `//lay` replaces the surface of the selection, `//center` sets its middle, `//hollow` leaves a shell of what is in it, `//line` and `//curve` draw through its points.
- `//deform` moves blocks by a formula, from the world or with `-l` from the clipboard. `//fall` lets blocks fall, `//revolve` repeats the selection around you.
- `//forest` and `//flora` let trees and plants grow on the ground of the selection.
- `//sphere`, `//cyl`, `//cone` and `//pyramid` build shapes where you are, `//hsphere`, `//hcyl` and `//hpyramid` hollow ones. `//generate` (`//g`) builds any shape from a formula and can choose the blocks with it, `//generatebiome` sets the biome in one.
- `/forestgen` lets trees grow around you, `/pumpkins` puts pumpkin patches there. `//ore` puts veins into the selection, `//ores` those of all usual ores; the section `[ores]` of `config.toml` lists them.
- `//fill` and `//fillr` fill holes, `//drain` removes water and lava, `/fixwater` and `/fixlava` make still sources of flowing ones.
- `/removeabove`, `/removebelow` and `/removenear` remove blocks around you, `/replacenear` replaces them. `/snow`, `/thaw` and `/green` change the ground, `/extinguish` puts out fires.
- `//calc` calculates a formula with variables, loops and functions. Masks and patterns take formulas too: `=y<64`, `=(x+z)%2<1?1:3`.
- `/undo`, `/redo`, `/clearhistory` and `//cancel` suggest the players in the game and mark a name that is not among them.
- Messages have the colours builders know from WorldEdit: results, hints, mistakes and lists are told apart at a glance. `[colors]` in `config.toml` changes the colour of each kind.
- Settings are in `plugins/souledit/config.toml`. Texts can be changed and translated in `plugins/souledit/lang/`.
