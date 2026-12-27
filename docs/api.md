<!-- Written from the code by a test, see its end for how. Do not edit. -->

# The interface of SoulEdit

What other plugins can do with SoulEdit, for authors in any language. Plugins in Rust use the crate `souledit-api`, whose documentation has an example; `examples/arena` is a whole plugin.

Version 1.1. A plugin calls the functions of the interface `souledit` as Soulshale's guide for calls between plugins describes it.

- **An edit is an order.** The call returns at once, and the event `souledit:done` tells the end. The plugin makes up the id, a random UUID, before the call; the same id again does nothing and answers what is known. Ids are remembered for an hour, but not over a restart.
- **Orders for the same chunks keep their order,** so nobody has to wait for one before giving the next. Up to eight edits without a history run side by side.
- **A refusal** is an answer with the fields `refused` (a word), `text` (one sentence for a log) and sometimes more. Nothing has changed then. `not-loaded`: the world is not loaded. `offline`: the player is not in the game. `busy`: their session is still being loaded, so ask again in a moment. `limit`: something is more than allowed, such as the open orders of the plugin, with the most in `limit` if it is a number of the settings. `unreadable`: `field` names the text that cannot be read, `at` the number of characters before the mistake and `length` how many are wrong; for `file` only the text says what is wrong. `not-found`: there is no such order or clipboard, as `what` says. `closed`: nothing more goes into this clipboard. `off`: the operator does not want it. `stopping`: SoulEdit starts or stops.
- **Unknown fields and wrong values** are mistakes in the calling plugin: the call fails, and its text names the field.
- **A WASM plugin** needs the consent of the operator for the restricted functions: `/wasm grant <plugin> plugins.call.souledit`.

## Functions

### `edit.start`

Orders an edit. The event `souledit:done` tells the end. Restricted. It changes something.

Request:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `id` | a UUID as text | not allowed | The id of the order: a random UUID the caller makes up. The same one again does nothing. |
| `do` | a word | not allowed | What to do. |
| `area` | an area as text: `cuboid <world> x,y,z x,y,z` or `poly2d <world> min-y max-y x,z x,z x,z …` |  | Where. Only with `set`, which needs it. |
| `pattern` | a text |  | The new blocks, as players type them: `stone`, `50%stone,dirt`, `#simplex[5][…]`. Only with `set`, which needs it. |
| `mask` | a text |  | With `set`: which blocks to replace, as players type it: `air`, `!#solid`, `=y<64`. With `paste`: which blocks of the clipboard to paste, as with `//paste -m`. Missing: all. |
| `clipboard` | a text |  | The name of a clipboard of the calling plugin. `paste` needs it; with `set` it is what `#clipboard` means in the texts. |
| `world` | a text |  | The id of the world, for `paste` and `blocks`. |
| `at` | a block as `[x, y, z]` |  | Where the origin of the clipboard comes to lie, for `paste`. |
| `flip` | a word |  | For `paste`: mirrors the clipboard along this axis, before it is turned. |
| `turn` | a number |  | For `paste`: turns the clipboard about its origin and the vertical axis, by any number of degrees, clockwise seen from above, as `//rotate`. Missing: not at all. |
| `air` | `true` or `false` |  | For `paste`: whether the air in the clipboard is pasted. Missing: `true`. |
| `entities` | `true` or `false` |  | For `paste`: whether its entities are. Missing: `false`. |
| `biomes` | `true` or `false` |  | For `paste`: whether its biomes are. Missing: `false`. |
| `sections` | a list, each fields |  | The blocks, for `blocks`: 1 to 100 sections, each place once. A block that takes data, such as a chest, is empty afterwards. For more, fill a clipboard and paste it. |
| `sections[].at` | a block as `[x, y, z]` | not allowed | Its place, counted in sections: the lowest block is at 16 times these numbers. |
| `sections[].section` | blocks of a section | not allowed | Its blocks. |
| `sections[].section.palette` | a list, each a whole number | not allowed | Numbers of block states, at most 4096. None: all blocks stay as they are. |
| `sections[].section.blocks` | bytes |  | 8192 bytes: for each block, x first, then z, then y, its place in the palette as two bytes, the lower one first. 65535 leaves a block as it is. Missing if the palette has at most one entry, which then holds for all blocks. |
| `player` | a UUID as text |  | For whom the edit is. They have to be in the game. Their limits hold, and the next fields have other defaults. |
| `protect` | `true` or `false` |  | Whether to leave out what the player may not change, such as the region of somebody else. Missing: `true` with a player. Without one it cannot be `true`. |
| `pay` | `true` or `false` |  | Whether the player pays for the blocks with items, as for their own edits. Missing: `true` with a player. Without one it cannot be `true`. Nobody pays unless the settings of `SoulEdit` have players pay. |
| `limit` | a whole number |  | The most blocks it may change; then it ends with `limit`. It only lowers the limit of the player, or without one that of the settings, and never lifts it. |
| `history` | a word |  | Who can take it back. Missing: `player` with a player, otherwise `plugin`. |
| `tell` | `true` or `false` | `false` | Whether the player reads how it went, as after a command. Needs a player. |

Words of `do`; later versions may have more:

- `set`: Puts `pattern` on the blocks of `area`, or only on those that `mask` matches.
- `paste`: Puts `clipboard` into `world`, its origin at `at`.
- `blocks`: Puts `sections` into `world`.

Words of `flip`; later versions may have more:

- `x`: From west to east.
- `y`: From below to above.
- `z`: From north to south.

Words of `history`; later versions may have more:

- `plugin`: That of the calling plugin: `edit.undo` takes it back.
- `player`: That of the player: `//undo` takes it back.
- `none`: Nobody's. The fastest, and there is no way back.

Answer:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `end` | fields |  | How the order has ended, as the event says it. Missing: not yet. |
| `end.id` | a UUID as text | not allowed | Its id. |
| `end.plugin` | a text | not allowed | The plugin that gave it. |
| `end.player` | a UUID as text |  | The player it was for. |
| `end.kind` | a word | not allowed | What it was about. |
| `end.end` | a word | not allowed | How it has ended. |
| `end.text` | a text |  | What went wrong, in English for a log. With `done`: what of a file did not come along. |
| `end.changed` | a whole number | not allowed | Blocks it has changed. |
| `end.left-out` | a whole number | not allowed | Blocks it has left out because the player may not change them. |
| `end.unpaid` | a whole number | `0` | Items the player lacked, for blocks it has left out therefore. |
| `end.not-loaded` | a whole number | not allowed | Chunks it has left out because they were never generated and the settings forbid that, or could not be loaded. |
| `end.took-ms` | a whole number | not allowed | The time from its beginning, in milliseconds. |
| `end.clipboard` | fields |  | The clipboard, after `clipboard.load` and `clipboard.copy`. |
| `end.clipboard.name` | a text | not allowed | Its name. |
| `end.clipboard.size` | a block as `[x, y, z]` | not allowed | Blocks along x, y and z, as it is turned. |
| `end.clipboard.origin` | a block as `[x, y, z]` | not allowed | The block that comes to lie where it is pasted, counted from the lowest corner. |
| `end.clipboard.blocks` | a whole number | not allowed | Its blocks, air included; what is no part of it does not count. 0 while it is open. |
| `end.clipboard.entities` | a whole number | not allowed | Its entities. |
| `end.clipboard.open` | `true` or `false` | `false` | Whether sections can still be put in. |
| `end.file` | a text |  | The file with its extension, after `clipboard.load` and `clipboard.save`. |

Words of `end.kind`; later versions may have more:

- `set`: An edit that sets blocks.
- `paste`: An edit that pastes a clipboard.
- `blocks`: An edit that puts sections into a world.
- `copy`: Copying an area into a clipboard.
- `load`: Loading a clipboard.
- `save`: Saving one.
- `undo`: Taking an edit back.
- `redo`: Repeating one.

Words of `end.end`; later versions may have more:

- `done`: Complete, or there was nothing to do.
- `cancelled`: Somebody has cancelled it: the calling plugin, or the player whose `//undo` it is for.
- `limit`: It has changed as many blocks as it may.
- `stopped`: The server or `SoulEdit` has stopped.
- `failed`: Something went wrong, as `text` says.

### `edit.get`

How far an order of the calling plugin is, or how it ended. Also for undo and redo. Restricted.

Request:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `id` | a UUID as text | not allowed | Its id. |

Answer:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `state` | a word | not allowed | Whether it waits, runs or is over. |
| `changed` | a whole number | not allowed | Blocks changed so far, counted once a second. |
| `done` | a whole number | not allowed | Chunks that are done. |
| `chunks` | a whole number | not allowed | Chunks there are; 0 as long as that is not known. |
| `end` | fields |  | Once it is over: how it ended, as the event says it. |
| `end.id` | a UUID as text | not allowed | Its id. |
| `end.plugin` | a text | not allowed | The plugin that gave it. |
| `end.player` | a UUID as text |  | The player it was for. |
| `end.kind` | a word | not allowed | What it was about. |
| `end.end` | a word | not allowed | How it has ended. |
| `end.text` | a text |  | What went wrong, in English for a log. With `done`: what of a file did not come along. |
| `end.changed` | a whole number | not allowed | Blocks it has changed. |
| `end.left-out` | a whole number | not allowed | Blocks it has left out because the player may not change them. |
| `end.unpaid` | a whole number | `0` | Items the player lacked, for blocks it has left out therefore. |
| `end.not-loaded` | a whole number | not allowed | Chunks it has left out because they were never generated and the settings forbid that, or could not be loaded. |
| `end.took-ms` | a whole number | not allowed | The time from its beginning, in milliseconds. |
| `end.clipboard` | fields |  | The clipboard, after `clipboard.load` and `clipboard.copy`. |
| `end.clipboard.name` | a text | not allowed | Its name. |
| `end.clipboard.size` | a block as `[x, y, z]` | not allowed | Blocks along x, y and z, as it is turned. |
| `end.clipboard.origin` | a block as `[x, y, z]` | not allowed | The block that comes to lie where it is pasted, counted from the lowest corner. |
| `end.clipboard.blocks` | a whole number | not allowed | Its blocks, air included; what is no part of it does not count. 0 while it is open. |
| `end.clipboard.entities` | a whole number | not allowed | Its entities. |
| `end.clipboard.open` | `true` or `false` | `false` | Whether sections can still be put in. |
| `end.file` | a text |  | The file with its extension, after `clipboard.load` and `clipboard.save`. |

Words of `state`; later versions may have more:

- `waiting`: It has not begun. Others are before it.
- `running`: It has.
- `ended`: It is over.

Words of `end.kind`; later versions may have more:

- `set`: An edit that sets blocks.
- `paste`: An edit that pastes a clipboard.
- `blocks`: An edit that puts sections into a world.
- `copy`: Copying an area into a clipboard.
- `load`: Loading a clipboard.
- `save`: Saving one.
- `undo`: Taking an edit back.
- `redo`: Repeating one.

Words of `end.end`; later versions may have more:

- `done`: Complete, or there was nothing to do.
- `cancelled`: Somebody has cancelled it: the calling plugin, or the player whose `//undo` it is for.
- `limit`: It has changed as many blocks as it may.
- `stopped`: The server or `SoulEdit` has stopped.
- `failed`: Something went wrong, as `text` says.

### `edit.cancel`

Ends an order early, and no other one. What it has changed stays and can be taken back. The answer is that of `edit.get`; the event tells the end. Restricted. It changes something.

Request:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `id` | a UUID as text | not allowed | Its id. |

Answer:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `state` | a word | not allowed | Whether it waits, runs or is over. |
| `changed` | a whole number | not allowed | Blocks changed so far, counted once a second. |
| `done` | a whole number | not allowed | Chunks that are done. |
| `chunks` | a whole number | not allowed | Chunks there are; 0 as long as that is not known. |
| `end` | fields |  | Once it is over: how it ended, as the event says it. |
| `end.id` | a UUID as text | not allowed | Its id. |
| `end.plugin` | a text | not allowed | The plugin that gave it. |
| `end.player` | a UUID as text |  | The player it was for. |
| `end.kind` | a word | not allowed | What it was about. |
| `end.end` | a word | not allowed | How it has ended. |
| `end.text` | a text |  | What went wrong, in English for a log. With `done`: what of a file did not come along. |
| `end.changed` | a whole number | not allowed | Blocks it has changed. |
| `end.left-out` | a whole number | not allowed | Blocks it has left out because the player may not change them. |
| `end.unpaid` | a whole number | `0` | Items the player lacked, for blocks it has left out therefore. |
| `end.not-loaded` | a whole number | not allowed | Chunks it has left out because they were never generated and the settings forbid that, or could not be loaded. |
| `end.took-ms` | a whole number | not allowed | The time from its beginning, in milliseconds. |
| `end.clipboard` | fields |  | The clipboard, after `clipboard.load` and `clipboard.copy`. |
| `end.clipboard.name` | a text | not allowed | Its name. |
| `end.clipboard.size` | a block as `[x, y, z]` | not allowed | Blocks along x, y and z, as it is turned. |
| `end.clipboard.origin` | a block as `[x, y, z]` | not allowed | The block that comes to lie where it is pasted, counted from the lowest corner. |
| `end.clipboard.blocks` | a whole number | not allowed | Its blocks, air included; what is no part of it does not count. 0 while it is open. |
| `end.clipboard.entities` | a whole number | not allowed | Its entities. |
| `end.clipboard.open` | `true` or `false` | `false` | Whether sections can still be put in. |
| `end.file` | a text |  | The file with its extension, after `clipboard.load` and `clipboard.save`. |

Words of `state`; later versions may have more:

- `waiting`: It has not begun. Others are before it.
- `running`: It has.
- `ended`: It is over.

Words of `end.kind`; later versions may have more:

- `set`: An edit that sets blocks.
- `paste`: An edit that pastes a clipboard.
- `blocks`: An edit that puts sections into a world.
- `copy`: Copying an area into a clipboard.
- `load`: Loading a clipboard.
- `save`: Saving one.
- `undo`: Taking an edit back.
- `redo`: Repeating one.

Words of `end.end`; later versions may have more:

- `done`: Complete, or there was nothing to do.
- `cancelled`: Somebody has cancelled it: the calling plugin, or the player whose `//undo` it is for.
- `limit`: It has changed as many blocks as it may.
- `stopped`: The server or `SoulEdit` has stopped.
- `failed`: Something went wrong, as `text` says.

### `edit.undo`

Takes an edit back, whichever one of the calling plugin it is. What later edits have put on the same blocks is replaced as well. The event tells the end: `done` with 0 blocks if the edit is taken back already, `failed` if the history does not have it. Restricted. It changes something.

Request:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `id` | a UUID as text | not allowed | The id of this order, a new one. |
| `edit` | a UUID as text | not allowed | The id of the edit. It has to be in the history of the calling plugin, where edits of earlier runs of the server are too. |

Answer:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `end` | fields |  | How the order has ended, as the event says it. Missing: not yet. |
| `end.id` | a UUID as text | not allowed | Its id. |
| `end.plugin` | a text | not allowed | The plugin that gave it. |
| `end.player` | a UUID as text |  | The player it was for. |
| `end.kind` | a word | not allowed | What it was about. |
| `end.end` | a word | not allowed | How it has ended. |
| `end.text` | a text |  | What went wrong, in English for a log. With `done`: what of a file did not come along. |
| `end.changed` | a whole number | not allowed | Blocks it has changed. |
| `end.left-out` | a whole number | not allowed | Blocks it has left out because the player may not change them. |
| `end.unpaid` | a whole number | `0` | Items the player lacked, for blocks it has left out therefore. |
| `end.not-loaded` | a whole number | not allowed | Chunks it has left out because they were never generated and the settings forbid that, or could not be loaded. |
| `end.took-ms` | a whole number | not allowed | The time from its beginning, in milliseconds. |
| `end.clipboard` | fields |  | The clipboard, after `clipboard.load` and `clipboard.copy`. |
| `end.clipboard.name` | a text | not allowed | Its name. |
| `end.clipboard.size` | a block as `[x, y, z]` | not allowed | Blocks along x, y and z, as it is turned. |
| `end.clipboard.origin` | a block as `[x, y, z]` | not allowed | The block that comes to lie where it is pasted, counted from the lowest corner. |
| `end.clipboard.blocks` | a whole number | not allowed | Its blocks, air included; what is no part of it does not count. 0 while it is open. |
| `end.clipboard.entities` | a whole number | not allowed | Its entities. |
| `end.clipboard.open` | `true` or `false` | `false` | Whether sections can still be put in. |
| `end.file` | a text |  | The file with its extension, after `clipboard.load` and `clipboard.save`. |

Words of `end.kind`; later versions may have more:

- `set`: An edit that sets blocks.
- `paste`: An edit that pastes a clipboard.
- `blocks`: An edit that puts sections into a world.
- `copy`: Copying an area into a clipboard.
- `load`: Loading a clipboard.
- `save`: Saving one.
- `undo`: Taking an edit back.
- `redo`: Repeating one.

Words of `end.end`; later versions may have more:

- `done`: Complete, or there was nothing to do.
- `cancelled`: Somebody has cancelled it: the calling plugin, or the player whose `//undo` it is for.
- `limit`: It has changed as many blocks as it may.
- `stopped`: The server or `SoulEdit` has stopped.
- `failed`: Something went wrong, as `text` says.

### `edit.redo`

Repeats an edit that was taken back. A new edit in the history ends this possibility. Restricted. It changes something.

Request:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `id` | a UUID as text | not allowed | The id of this order, a new one. |
| `edit` | a UUID as text | not allowed | The id of the edit. It has to be in the history of the calling plugin, where edits of earlier runs of the server are too. |

Answer:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `end` | fields |  | How the order has ended, as the event says it. Missing: not yet. |
| `end.id` | a UUID as text | not allowed | Its id. |
| `end.plugin` | a text | not allowed | The plugin that gave it. |
| `end.player` | a UUID as text |  | The player it was for. |
| `end.kind` | a word | not allowed | What it was about. |
| `end.end` | a word | not allowed | How it has ended. |
| `end.text` | a text |  | What went wrong, in English for a log. With `done`: what of a file did not come along. |
| `end.changed` | a whole number | not allowed | Blocks it has changed. |
| `end.left-out` | a whole number | not allowed | Blocks it has left out because the player may not change them. |
| `end.unpaid` | a whole number | `0` | Items the player lacked, for blocks it has left out therefore. |
| `end.not-loaded` | a whole number | not allowed | Chunks it has left out because they were never generated and the settings forbid that, or could not be loaded. |
| `end.took-ms` | a whole number | not allowed | The time from its beginning, in milliseconds. |
| `end.clipboard` | fields |  | The clipboard, after `clipboard.load` and `clipboard.copy`. |
| `end.clipboard.name` | a text | not allowed | Its name. |
| `end.clipboard.size` | a block as `[x, y, z]` | not allowed | Blocks along x, y and z, as it is turned. |
| `end.clipboard.origin` | a block as `[x, y, z]` | not allowed | The block that comes to lie where it is pasted, counted from the lowest corner. |
| `end.clipboard.blocks` | a whole number | not allowed | Its blocks, air included; what is no part of it does not count. 0 while it is open. |
| `end.clipboard.entities` | a whole number | not allowed | Its entities. |
| `end.clipboard.open` | `true` or `false` | `false` | Whether sections can still be put in. |
| `end.file` | a text |  | The file with its extension, after `clipboard.load` and `clipboard.save`. |

Words of `end.kind`; later versions may have more:

- `set`: An edit that sets blocks.
- `paste`: An edit that pastes a clipboard.
- `blocks`: An edit that puts sections into a world.
- `copy`: Copying an area into a clipboard.
- `load`: Loading a clipboard.
- `save`: Saving one.
- `undo`: Taking an edit back.
- `redo`: Repeating one.

Words of `end.end`; later versions may have more:

- `done`: Complete, or there was nothing to do.
- `cancelled`: Somebody has cancelled it: the calling plugin, or the player whose `//undo` it is for.
- `limit`: It has changed as many blocks as it may.
- `stopped`: The server or `SoulEdit` has stopped.
- `failed`: Something went wrong, as `text` says.

### `text.check`

Whether a pattern or mask can be read; refused with `unreadable` if not. Open: every plugin may call it.

Request:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `kind` | a word | not allowed | What it is. |
| `text` | a text | not allowed | The text. |

Words of `kind`; later versions may have more:

- `pattern`: New blocks.
- `mask`: Which blocks are meant.

Answer: no fields.

## Clipboards

A clipboard has a name and belongs to the plugin that has made it, at most 256 for each. It is there from the end of the order that loads or copies it, or from `clipboard.make` on; one with the same name gives way. It goes when nobody has used it for as long as `api.clipboard-minutes` says, or when its plugin goes. An order that has begun with it goes on in any case.

- **Places** in a clipboard count from its lowest corner, as it would be pasted. However a player has turned a clipboard, by quarters or by any other angle, a plugin sees the result.
- **A player can hold several clipboards.** `clipboard.take` takes the first one and says how many there are; `clipboard.give` puts one in the place of all.
- **Sections** are 16 x 16 x 16 blocks. The numbers of block states are those of the server and hold until it stops.

### `clipboard.load`

Loads a schematic into a clipboard. An order as `edit.start`: the event tells the end and what the clipboard is like, and only then it is there. Files of one plugin come one after the other. Restricted. It changes something.

Request:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `id` | a UUID as text | not allowed | The id of the order, a new one. |
| `name` | a text | not allowed | The name the clipboard gets: 1 to 100 characters. |
| `file` | a text |  | The file, with or without its extension, in the folder for schematics of SoulEdit. With `own:` before it, in the folder of the calling plugin, `plugins/<plugin>`, which SoulEdit cannot reach as a WASM plugin. No name leads out of the two. Either this or `bytes`. |
| `bytes` | bytes |  | The content of a schematic, at most 1000000 bytes. |

Answer:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `end` | fields |  | How the order has ended, as the event says it. Missing: not yet. |
| `end.id` | a UUID as text | not allowed | Its id. |
| `end.plugin` | a text | not allowed | The plugin that gave it. |
| `end.player` | a UUID as text |  | The player it was for. |
| `end.kind` | a word | not allowed | What it was about. |
| `end.end` | a word | not allowed | How it has ended. |
| `end.text` | a text |  | What went wrong, in English for a log. With `done`: what of a file did not come along. |
| `end.changed` | a whole number | not allowed | Blocks it has changed. |
| `end.left-out` | a whole number | not allowed | Blocks it has left out because the player may not change them. |
| `end.unpaid` | a whole number | `0` | Items the player lacked, for blocks it has left out therefore. |
| `end.not-loaded` | a whole number | not allowed | Chunks it has left out because they were never generated and the settings forbid that, or could not be loaded. |
| `end.took-ms` | a whole number | not allowed | The time from its beginning, in milliseconds. |
| `end.clipboard` | fields |  | The clipboard, after `clipboard.load` and `clipboard.copy`. |
| `end.clipboard.name` | a text | not allowed | Its name. |
| `end.clipboard.size` | a block as `[x, y, z]` | not allowed | Blocks along x, y and z, as it is turned. |
| `end.clipboard.origin` | a block as `[x, y, z]` | not allowed | The block that comes to lie where it is pasted, counted from the lowest corner. |
| `end.clipboard.blocks` | a whole number | not allowed | Its blocks, air included; what is no part of it does not count. 0 while it is open. |
| `end.clipboard.entities` | a whole number | not allowed | Its entities. |
| `end.clipboard.open` | `true` or `false` | `false` | Whether sections can still be put in. |
| `end.file` | a text |  | The file with its extension, after `clipboard.load` and `clipboard.save`. |

Words of `end.kind`; later versions may have more:

- `set`: An edit that sets blocks.
- `paste`: An edit that pastes a clipboard.
- `blocks`: An edit that puts sections into a world.
- `copy`: Copying an area into a clipboard.
- `load`: Loading a clipboard.
- `save`: Saving one.
- `undo`: Taking an edit back.
- `redo`: Repeating one.

Words of `end.end`; later versions may have more:

- `done`: Complete, or there was nothing to do.
- `cancelled`: Somebody has cancelled it: the calling plugin, or the player whose `//undo` it is for.
- `limit`: It has changed as many blocks as it may.
- `stopped`: The server or `SoulEdit` has stopped.
- `failed`: Something went wrong, as `text` says.

### `clipboard.save`

Saves a clipboard into a file. An order as `edit.start`. Restricted. It changes something.

Request:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `id` | a UUID as text | not allowed | The id of the order, a new one. |
| `name` | a text | not allowed | The name of the clipboard. Nothing more can be put into it afterwards. |
| `file` | a text | not allowed | The file, as with `clipboard.load`. Its extension is added if it has none. |
| `format` | a text |  | The format, as with `//schem save`. Missing: `sponge.3`. |
| `overwrite` | `true` or `false` | `false` | Whether a file that is there already is replaced. Otherwise the order ends with `failed`. |

Answer:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `end` | fields |  | How the order has ended, as the event says it. Missing: not yet. |
| `end.id` | a UUID as text | not allowed | Its id. |
| `end.plugin` | a text | not allowed | The plugin that gave it. |
| `end.player` | a UUID as text |  | The player it was for. |
| `end.kind` | a word | not allowed | What it was about. |
| `end.end` | a word | not allowed | How it has ended. |
| `end.text` | a text |  | What went wrong, in English for a log. With `done`: what of a file did not come along. |
| `end.changed` | a whole number | not allowed | Blocks it has changed. |
| `end.left-out` | a whole number | not allowed | Blocks it has left out because the player may not change them. |
| `end.unpaid` | a whole number | `0` | Items the player lacked, for blocks it has left out therefore. |
| `end.not-loaded` | a whole number | not allowed | Chunks it has left out because they were never generated and the settings forbid that, or could not be loaded. |
| `end.took-ms` | a whole number | not allowed | The time from its beginning, in milliseconds. |
| `end.clipboard` | fields |  | The clipboard, after `clipboard.load` and `clipboard.copy`. |
| `end.clipboard.name` | a text | not allowed | Its name. |
| `end.clipboard.size` | a block as `[x, y, z]` | not allowed | Blocks along x, y and z, as it is turned. |
| `end.clipboard.origin` | a block as `[x, y, z]` | not allowed | The block that comes to lie where it is pasted, counted from the lowest corner. |
| `end.clipboard.blocks` | a whole number | not allowed | Its blocks, air included; what is no part of it does not count. 0 while it is open. |
| `end.clipboard.entities` | a whole number | not allowed | Its entities. |
| `end.clipboard.open` | `true` or `false` | `false` | Whether sections can still be put in. |
| `end.file` | a text |  | The file with its extension, after `clipboard.load` and `clipboard.save`. |

Words of `end.kind`; later versions may have more:

- `set`: An edit that sets blocks.
- `paste`: An edit that pastes a clipboard.
- `blocks`: An edit that puts sections into a world.
- `copy`: Copying an area into a clipboard.
- `load`: Loading a clipboard.
- `save`: Saving one.
- `undo`: Taking an edit back.
- `redo`: Repeating one.

Words of `end.end`; later versions may have more:

- `done`: Complete, or there was nothing to do.
- `cancelled`: Somebody has cancelled it: the calling plugin, or the player whose `//undo` it is for.
- `limit`: It has changed as many blocks as it may.
- `stopped`: The server or `SoulEdit` has stopped.
- `failed`: Something went wrong, as `text` says.

### `clipboard.copy`

Copies an area of a world into a clipboard, with the data of blocks. An order as `edit.start`; the clipboard is there when it has ended. Restricted. It changes something.

Request:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `id` | a UUID as text | not allowed | The id of the order, a new one. |
| `name` | a text | not allowed | The name the clipboard gets: 1 to 100 characters. |
| `area` | an area as text: `cuboid <world> x,y,z x,y,z` or `poly2d <world> min-y max-y x,z x,z x,z …` | not allowed | What to copy. What lies above or below the world is left out. |
| `origin` | a block as `[x, y, z]` |  | The block that comes to lie where it is pasted. Missing: the lowest corner. |
| `mask` | a text |  | Which blocks, as players type it; the others become air. |
| `entities` | `true` or `false` | `false` | Whether entities are copied too. |
| `biomes` | `true` or `false` | `false` | Whether biomes are. |

Answer:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `end` | fields |  | How the order has ended, as the event says it. Missing: not yet. |
| `end.id` | a UUID as text | not allowed | Its id. |
| `end.plugin` | a text | not allowed | The plugin that gave it. |
| `end.player` | a UUID as text |  | The player it was for. |
| `end.kind` | a word | not allowed | What it was about. |
| `end.end` | a word | not allowed | How it has ended. |
| `end.text` | a text |  | What went wrong, in English for a log. With `done`: what of a file did not come along. |
| `end.changed` | a whole number | not allowed | Blocks it has changed. |
| `end.left-out` | a whole number | not allowed | Blocks it has left out because the player may not change them. |
| `end.unpaid` | a whole number | `0` | Items the player lacked, for blocks it has left out therefore. |
| `end.not-loaded` | a whole number | not allowed | Chunks it has left out because they were never generated and the settings forbid that, or could not be loaded. |
| `end.took-ms` | a whole number | not allowed | The time from its beginning, in milliseconds. |
| `end.clipboard` | fields |  | The clipboard, after `clipboard.load` and `clipboard.copy`. |
| `end.clipboard.name` | a text | not allowed | Its name. |
| `end.clipboard.size` | a block as `[x, y, z]` | not allowed | Blocks along x, y and z, as it is turned. |
| `end.clipboard.origin` | a block as `[x, y, z]` | not allowed | The block that comes to lie where it is pasted, counted from the lowest corner. |
| `end.clipboard.blocks` | a whole number | not allowed | Its blocks, air included; what is no part of it does not count. 0 while it is open. |
| `end.clipboard.entities` | a whole number | not allowed | Its entities. |
| `end.clipboard.open` | `true` or `false` | `false` | Whether sections can still be put in. |
| `end.file` | a text |  | The file with its extension, after `clipboard.load` and `clipboard.save`. |

Words of `end.kind`; later versions may have more:

- `set`: An edit that sets blocks.
- `paste`: An edit that pastes a clipboard.
- `blocks`: An edit that puts sections into a world.
- `copy`: Copying an area into a clipboard.
- `load`: Loading a clipboard.
- `save`: Saving one.
- `undo`: Taking an edit back.
- `redo`: Repeating one.

Words of `end.end`; later versions may have more:

- `done`: Complete, or there was nothing to do.
- `cancelled`: Somebody has cancelled it: the calling plugin, or the player whose `//undo` it is for.
- `limit`: It has changed as many blocks as it may.
- `stopped`: The server or `SoulEdit` has stopped.
- `failed`: Something went wrong, as `text` says.

### `clipboard.make`

Begins a clipboard that `clipboard.put` fills. What nobody fills is no part of it: a paste leaves the world as it is there. Restricted. It changes something.

Request:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `name` | a text | not allowed | Its name: 1 to 100 characters. |
| `size` | a block as `[x, y, z]` | not allowed | Blocks along x, y and z, each at least 1. |
| `origin` | a block as `[x, y, z]` |  | The block that comes to lie where it is pasted, counted from the lowest corner; it may lie outside. Missing: the lowest corner. |

Answer:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `name` | a text | not allowed | Its name. |
| `size` | a block as `[x, y, z]` | not allowed | Blocks along x, y and z, as it is turned. |
| `origin` | a block as `[x, y, z]` | not allowed | The block that comes to lie where it is pasted, counted from the lowest corner. |
| `blocks` | a whole number | not allowed | Its blocks, air included; what is no part of it does not count. 0 while it is open. |
| `entities` | a whole number | not allowed | Its entities. |
| `open` | `true` or `false` | `false` | Whether sections can still be put in. |

### `clipboard.put`

Fills sections of a clipboard from `clipboard.make`. Refused with `closed` once it was used otherwise, and with `limit` if the memory for clipboards is full. Restricted. It changes something.

Request:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `name` | a text | not allowed | Its name. |
| `sections` | a list, each fields | not allowed | At most 100, in any order. The lowest corner of the clipboard is at 0 0 0. A section that was there already is replaced, and blocks outside the clipboard do not count. |
| `sections[].at` | a block as `[x, y, z]` | not allowed | Its place, counted in sections: the lowest block is at 16 times these numbers. |
| `sections[].section` | blocks of a section | not allowed | Its blocks. |
| `sections[].section.palette` | a list, each a whole number | not allowed | Numbers of block states, at most 4096. None: all blocks stay as they are. |
| `sections[].section.blocks` | bytes |  | 8192 bytes: for each block, x first, then z, then y, its place in the palette as two bytes, the lower one first. 65535 leaves a block as it is. Missing if the palette has at most one entry, which then holds for all blocks. |

Answer: no fields.

### `clipboard.read`

The blocks of a clipboard as it would be pasted, one part after another. Without data of blocks and entities. Restricted.

Request:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `name` | a text | not allowed | Its name. |
| `after` | a whole number | `0` | Where to go on: `next` of the last answer. |

Answer:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `sections` | a list, each fields | not allowed | Its sections that have a block, at most 100, with their places as in `clipboard.put`. A block that stays as it is belongs to no part of the clipboard. |
| `sections[].at` | a block as `[x, y, z]` | not allowed | Its place, counted in sections: the lowest block is at 16 times these numbers. |
| `sections[].section` | blocks of a section | not allowed | Its blocks. |
| `sections[].section.palette` | a list, each a whole number | not allowed | Numbers of block states, at most 4096. None: all blocks stay as they are. |
| `sections[].section.blocks` | bytes |  | 8192 bytes: for each block, x first, then z, then y, its place in the palette as two bytes, the lower one first. 65535 leaves a block as it is. Missing if the palette has at most one entry, which then holds for all blocks. |
| `next` | a whole number |  | With what to go on as `after`. Missing in the last part. |

### `clipboard.give`

Makes a clipboard that of a player, in place of all the player has. Restricted. It changes something.

Request:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `name` | a text | not allowed | The name of the plugin's. |
| `player` | a UUID as text | not allowed | The player, who has to be in the game. |

Answer: no fields.

### `clipboard.take`

Takes over the first clipboard of a player, as the player has turned it. The player keeps it. Restricted. It changes something.

Request:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `name` | a text | not allowed | The name of the plugin's. |
| `player` | a UUID as text | not allowed | The player, who has to be in the game. |

Answer:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `clipboard` | fields | not allowed | It. |
| `clipboard.name` | a text | not allowed | Its name. |
| `clipboard.size` | a block as `[x, y, z]` | not allowed | Blocks along x, y and z, as it is turned. |
| `clipboard.origin` | a block as `[x, y, z]` | not allowed | The block that comes to lie where it is pasted, counted from the lowest corner. |
| `clipboard.blocks` | a whole number | not allowed | Its blocks, air included; what is no part of it does not count. 0 while it is open. |
| `clipboard.entities` | a whole number | not allowed | Its entities. |
| `clipboard.open` | `true` or `false` | `false` | Whether sections can still be put in. |
| `count` | a whole number | not allowed | How many clipboards the player holds. Only the first one was taken. |

### `clipboard.list`

The clipboards of the calling plugin. Restricted.

Request: no fields.

Answer:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `clipboards` | a list, each fields | not allowed | By their names. |
| `clipboards[].name` | a text | not allowed | Its name. |
| `clipboards[].size` | a block as `[x, y, z]` | not allowed | Blocks along x, y and z, as it is turned. |
| `clipboards[].origin` | a block as `[x, y, z]` | not allowed | The block that comes to lie where it is pasted, counted from the lowest corner. |
| `clipboards[].blocks` | a whole number | not allowed | Its blocks, air included; what is no part of it does not count. 0 while it is open. |
| `clipboards[].entities` | a whole number | not allowed | Its entities. |
| `clipboards[].open` | `true` or `false` | `false` | Whether sections can still be put in. |

### `clipboard.drop`

Lets go of a clipboard. One that is not there is no mistake. Restricted. It changes something.

Request:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `name` | a text | not allowed | Its name. |

Answer: no fields.

## Patterns, masks and brushes of your own

A plugin can add patterns, masks and brushes of its own. Players and plugins use the patterns and masks wherever those of SoulEdit stand, as `#name[argument][…]`, or as `#my-plugin:name` if somebody else has the name already. Players bind the brushes with `/brush name <pattern> [radius] <arguments>` or `/brush my-plugin:name …`. For this the plugin offers the functions below itself, open ones, as the interface `<its id>:souledit`, version 1.0. SoulEdit finds it, whichever of the two starts first, and calls them.

- **Patterns and masks: section by section, in the background, in any order, several at once.** So an answer may depend on nothing but the request: no world, no counter, no clock.
- **Errors end the edit** with their text, and so do answers that cannot be right. What was changed until then can be taken back.
- **A plugin that is busy** is asked again with the next ticks. After 5 seconds without an answer the edit ends.
- **A plugin that is switched off or loaded anew** ends the edits that use it; the next ones find the new one.
- **A brush** is asked once for each click, in the background, and answers one edit or nothing. It is carried out for the player like that of a brush of SoulEdit: with the masks and the transform of the brush, limits, protection, payment and `//undo`. With `/visualize` the question comes before the click, each time the player looks at another block, so an answer changes nothing by itself. In Java an offer runs its functions on the main thread unless it says otherwise; `brush.use` had better not.
- **Blocks that the settings of SoulEdit forbid** stay as they are, and so do contents of chests and biomes.
- **A WASM plugin** that has the right to call SoulEdit is called by SoulEdit's own WASM build only with consent in return: `/wasm grant souledit plugins.call.<plugin>`.

### `describe`

What the plugin adds. Open: every plugin may call it.

Request: no fields.

Answer:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `patterns` | a list, each fields |  | Its patterns. |
| `patterns[].name` | a text | not allowed | Its name without `#`: small letters, digits, `_` and `-`, at most 64. |
| `patterns[].usage` | a text | `""` | The arguments as they are shown to players, `[distance][mask]`. |
| `patterns[].help` | a text | `""` | What it does, in one sentence. |
| `masks` | a list, each fields |  | Its masks. |
| `masks[].name` | a text | not allowed | Its name without `#`: small letters, digits, `_` and `-`, at most 64. |
| `masks[].usage` | a text | `""` | The arguments as they are shown to players, `[distance][mask]`. |
| `masks[].help` | a text | `""` | What it does, in one sentence. |
| `brushes` | a list, each fields |  | Its brushes. |
| `brushes[].name` | a text | not allowed | Its name: small letters, digits, `_` and `-`, at most 64. |
| `brushes[].usage` | a text | `""` | The arguments behind the radius as they are shown to players, `[height]`. |
| `brushes[].help` | a text | `""` | What it does, in one sentence. |
| `brushes[].pattern` | `true` or `false` | `false` | Whether it needs a pattern. |
| `brushes[].size` | a number |  | Its size when the player gives none; missing: 5. It is always allowed, others only up to the limit of the player. |

### `check`

Whether arguments can be read. If not, it is refused with `unreadable`, and players read the `text`. Asked once for the same arguments, while somebody types a command, so it must be quick. Open: every plugin may call it.

Request:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `kind` | a word | not allowed | Of what. |
| `name` | a text | not allowed | Its name. |
| `arguments` | a list, each a text | `[]` | What stood in the brackets behind it, one text for each. For a brush the words behind the radius. |

Words of `kind`; later versions may have more:

- `pattern`: A pattern.
- `mask`: A mask.
- `brush`: A brush.

Answer: no fields.

### `pattern.fill`

The new blocks of a section. An error ends the edit, and its text is told. Open: every plugin may call it.

Request:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `name` | a text | not allowed | The name of the pattern or mask. |
| `arguments` | a list, each a text | `[]` | What stood in the brackets behind it, one text for each. They have been checked, except if the plugin was busy then. |
| `edit` | a whole number | not allowed | The same number for all questions of an edit, and another one for each edit, so that a plugin can keep what it has made of the arguments. |
| `seed` | a whole number | not allowed | For random choices: the same for all sections of an edit, and another one if the name stands in a text twice. |
| `world` | a text | not allowed | The id of the world. |
| `at` | a block as `[x, y, z]` | not allowed | The place of the section, counted in sections: its lowest block is at 16 times these numbers. |
| `section` | blocks of a section | not allowed | What stands there. |
| `section.palette` | a list, each a whole number | not allowed | Numbers of block states, at most 4096. None: all blocks stay as they are. |
| `section.blocks` | bytes |  | 8192 bytes: for each block, x first, then z, then y, its place in the palette as two bytes, the lower one first. 65535 leaves a block as it is. Missing if the palette has at most one entry, which then holds for all blocks. |
| `wanted` | 512 bytes: one bit for each block of a section, the lowest of a byte first; x first, then z, then y | not allowed | The blocks that are meant. What is answered for others does not count. |

Answer:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `section` | blocks of a section | not allowed | They. A block that is left out stays as it is. |
| `section.palette` | a list, each a whole number | not allowed | Numbers of block states, at most 4096. None: all blocks stay as they are. |
| `section.blocks` | bytes |  | 8192 bytes: for each block, x first, then z, then y, its place in the palette as two bytes, the lower one first. 65535 leaves a block as it is. Missing if the palette has at most one entry, which then holds for all blocks. |

### `mask.match`

Which blocks of a section match. An error ends the edit, and its text is told. Open: every plugin may call it.

Request:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `name` | a text | not allowed | The name of the pattern or mask. |
| `arguments` | a list, each a text | `[]` | What stood in the brackets behind it, one text for each. They have been checked, except if the plugin was busy then. |
| `edit` | a whole number | not allowed | The same number for all questions of an edit, and another one for each edit, so that a plugin can keep what it has made of the arguments. |
| `seed` | a whole number | not allowed | For random choices: the same for all sections of an edit, and another one if the name stands in a text twice. |
| `world` | a text | not allowed | The id of the world. |
| `at` | a block as `[x, y, z]` | not allowed | The place of the section, counted in sections: its lowest block is at 16 times these numbers. |
| `section` | blocks of a section | not allowed | What stands there. |
| `section.palette` | a list, each a whole number | not allowed | Numbers of block states, at most 4096. None: all blocks stay as they are. |
| `section.blocks` | bytes |  | 8192 bytes: for each block, x first, then z, then y, its place in the palette as two bytes, the lower one first. 65535 leaves a block as it is. Missing if the palette has at most one entry, which then holds for all blocks. |
| `wanted` | 512 bytes: one bit for each block of a section, the lowest of a byte first; x first, then z, then y | not allowed | The blocks that are meant. What is answered for others does not count. |

Answer:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `places` | 512 bytes: one bit for each block of a section, the lowest of a byte first; x first, then z, then y | not allowed | They. |

### `brush.use`

What a click with a brush does, or would do for `/visualize`. It may take a moment, for no tick waits; until then the player cannot click again with a brush of another plugin. The text of an error is told. Open: every plugin may call it.

Request:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `name` | a text | not allowed | The name of the brush. |
| `arguments` | a list, each a text | `[]` | The words behind the radius. They have been checked, except if the plugin was busy then. |
| `seed` | a whole number | not allowed | For random choices: another one for each click, but the same for the click a player has seen before with `/visualize`. |
| `player` | a UUID as text | not allowed | Who holds the brush. |
| `world` | a text | not allowed | The id of the world. |
| `at` | a block as `[x, y, z]` | not allowed | The block it works at. |
| `size` | a number | not allowed | The size, 0 or more. The player may have a brush of that size. |
| `pattern` | a text |  | What the player has chosen, if the brush takes a pattern. For the answer; it can be read. |

Answer:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `edit` | fields |  | An edit as in `edit.start`, in the world of the click. Missing: nothing. It is carried out for the player as with a brush of `SoulEdit`, so `player`, `protect`, `pay`, `limit`, `history` and `tell` must not be there. The `id` is needed but means nothing. |
| `edit.id` | a UUID as text | not allowed | The id of the order: a random UUID the caller makes up. The same one again does nothing. |
| `edit.do` | a word | not allowed | What to do. |
| `edit.area` | an area as text: `cuboid <world> x,y,z x,y,z` or `poly2d <world> min-y max-y x,z x,z x,z …` |  | Where. Only with `set`, which needs it. |
| `edit.pattern` | a text |  | The new blocks, as players type them: `stone`, `50%stone,dirt`, `#simplex[5][…]`. Only with `set`, which needs it. |
| `edit.mask` | a text |  | With `set`: which blocks to replace, as players type it: `air`, `!#solid`, `=y<64`. With `paste`: which blocks of the clipboard to paste, as with `//paste -m`. Missing: all. |
| `edit.clipboard` | a text |  | The name of a clipboard of the calling plugin. `paste` needs it; with `set` it is what `#clipboard` means in the texts. |
| `edit.world` | a text |  | The id of the world, for `paste` and `blocks`. |
| `edit.at` | a block as `[x, y, z]` |  | Where the origin of the clipboard comes to lie, for `paste`. |
| `edit.flip` | a word |  | For `paste`: mirrors the clipboard along this axis, before it is turned. |
| `edit.turn` | a number |  | For `paste`: turns the clipboard about its origin and the vertical axis, by any number of degrees, clockwise seen from above, as `//rotate`. Missing: not at all. |
| `edit.air` | `true` or `false` |  | For `paste`: whether the air in the clipboard is pasted. Missing: `true`. |
| `edit.entities` | `true` or `false` |  | For `paste`: whether its entities are. Missing: `false`. |
| `edit.biomes` | `true` or `false` |  | For `paste`: whether its biomes are. Missing: `false`. |
| `edit.sections` | a list, each fields |  | The blocks, for `blocks`: 1 to 100 sections, each place once. A block that takes data, such as a chest, is empty afterwards. For more, fill a clipboard and paste it. |
| `edit.sections[].at` | a block as `[x, y, z]` | not allowed | Its place, counted in sections: the lowest block is at 16 times these numbers. |
| `edit.sections[].section` | blocks of a section | not allowed | Its blocks. |
| `edit.sections[].section.palette` | a list, each a whole number | not allowed | Numbers of block states, at most 4096. None: all blocks stay as they are. |
| `edit.sections[].section.blocks` | bytes |  | 8192 bytes: for each block, x first, then z, then y, its place in the palette as two bytes, the lower one first. 65535 leaves a block as it is. Missing if the palette has at most one entry, which then holds for all blocks. |
| `edit.player` | a UUID as text |  | For whom the edit is. They have to be in the game. Their limits hold, and the next fields have other defaults. |
| `edit.protect` | `true` or `false` |  | Whether to leave out what the player may not change, such as the region of somebody else. Missing: `true` with a player. Without one it cannot be `true`. |
| `edit.pay` | `true` or `false` |  | Whether the player pays for the blocks with items, as for their own edits. Missing: `true` with a player. Without one it cannot be `true`. Nobody pays unless the settings of `SoulEdit` have players pay. |
| `edit.limit` | a whole number |  | The most blocks it may change; then it ends with `limit`. It only lowers the limit of the player, or without one that of the settings, and never lifts it. |
| `edit.history` | a word |  | Who can take it back. Missing: `player` with a player, otherwise `plugin`. |
| `edit.tell` | `true` or `false` | `false` | Whether the player reads how it went, as after a command. Needs a player. |

Words of `edit.do`; later versions may have more:

- `set`: Puts `pattern` on the blocks of `area`, or only on those that `mask` matches.
- `paste`: Puts `clipboard` into `world`, its origin at `at`.
- `blocks`: Puts `sections` into `world`.

Words of `edit.flip`; later versions may have more:

- `x`: From west to east.
- `y`: From below to above.
- `z`: From north to south.

Words of `edit.history`; later versions may have more:

- `plugin`: That of the calling plugin: `edit.undo` takes it back.
- `player`: That of the player: `//undo` takes it back.
- `none`: Nobody's. The fastest, and there is no way back.

## Events

### `souledit:done`

An order of a plugin is over. Edits of players do not appear here.

Fields:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `id` | a UUID as text | not allowed | Its id. |
| `plugin` | a text | not allowed | The plugin that gave it. |
| `player` | a UUID as text |  | The player it was for. |
| `kind` | a word | not allowed | What it was about. |
| `end` | a word | not allowed | How it has ended. |
| `text` | a text |  | What went wrong, in English for a log. With `done`: what of a file did not come along. |
| `changed` | a whole number | not allowed | Blocks it has changed. |
| `left-out` | a whole number | not allowed | Blocks it has left out because the player may not change them. |
| `unpaid` | a whole number | `0` | Items the player lacked, for blocks it has left out therefore. |
| `not-loaded` | a whole number | not allowed | Chunks it has left out because they were never generated and the settings forbid that, or could not be loaded. |
| `took-ms` | a whole number | not allowed | The time from its beginning, in milliseconds. |
| `clipboard` | fields |  | The clipboard, after `clipboard.load` and `clipboard.copy`. |
| `clipboard.name` | a text | not allowed | Its name. |
| `clipboard.size` | a block as `[x, y, z]` | not allowed | Blocks along x, y and z, as it is turned. |
| `clipboard.origin` | a block as `[x, y, z]` | not allowed | The block that comes to lie where it is pasted, counted from the lowest corner. |
| `clipboard.blocks` | a whole number | not allowed | Its blocks, air included; what is no part of it does not count. 0 while it is open. |
| `clipboard.entities` | a whole number | not allowed | Its entities. |
| `clipboard.open` | `true` or `false` | `false` | Whether sections can still be put in. |
| `file` | a text |  | The file with its extension, after `clipboard.load` and `clipboard.save`. |

Words of `kind`; later versions may have more:

- `set`: An edit that sets blocks.
- `paste`: An edit that pastes a clipboard.
- `blocks`: An edit that puts sections into a world.
- `copy`: Copying an area into a clipboard.
- `load`: Loading a clipboard.
- `save`: Saving one.
- `undo`: Taking an edit back.
- `redo`: Repeating one.

Words of `end`; later versions may have more:

- `done`: Complete, or there was nothing to do.
- `cancelled`: Somebody has cancelled it: the calling plugin, or the player whose `//undo` it is for.
- `limit`: It has changed as many blocks as it may.
- `stopped`: The server or `SoulEdit` has stopped.
- `failed`: Something went wrong, as `text` says.

## The selection of a player

What `//sel`, `//pos1` and clicks with the wand select, one selection for each world.

- **`selection.get`** reads it, whatever kind it is, and says as well how far it reaches. For a plugin that only needs a box, `bounds` is enough.
- **`selection.set`** sets it as if the player had done it: they see the outline, and it is saved. What `selection.get` answers under `selection` can be sent as it is. All kinds can be set **but for `fuzzy`**: its blocks come from a search in the world, so they are neither told nor taken; `convex` stands for a body of your own.
- **`souledit:selection`** tells that a selection has changed, a moment later, whoever has changed it. Clicks that change nothing are not told, nor is the selection of a player who joins. A plugin hears of its own changes, too; `by` names it. SoulEdit prepares this event only while somebody listens.
- **All three are there since version 1.1** of the interface.

**Without the interface,** the placeholder `%souledit_selection%` gives the area as text, in the same form as `area` above; `other <shape>` stands for one without a text, such as a sphere, and nothing for no selection. To set it, fire the event `souledit:select` with the player's UUID, a space and the area as text; without an area the selection is removed. The event counts as cancelled if that was done.

### `selection.get`

What a player has selected. Refused with `offline` if they are not in the game, with `busy` while their session is still being loaded, and with `not-loaded` if there is no such world. Open: every plugin may call it.

Request:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `player` | a UUID as text | not allowed | The player, who has to be in the game. |
| `world` | a text |  | The id of the world. Missing: the one their commands work in, which is the one they are in or the one chosen with `//world`. |

Answer:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `world` | a text | not allowed | The id of the world. |
| `selection` | fields |  | The selection, also one that is not complete. Missing if nothing is selected. |
| `selection.kind` | a word | not allowed | Its kind. |
| `selection.pos1` | a block as `[x, y, z]` |  | With `cuboid`: the first corner, as soon as it is set. |
| `selection.pos2` | a block as `[x, y, z]` |  | With `cuboid`: the second corner, as soon as it is set. |
| `selection.within` | a list, each a block as `[x, y, z]` |  | With `extend`, `ellipsoid`, `sphere` and `cyl`: the lowest and the highest corner of the box it fills. It says where the middle is and how large the radii are. |
| `selection.corners` | a list, each a list, each a whole number |  | With `poly`: x and z of each corner in order. At most 4096, and complete with 3. |
| `selection.heights` | a list, each a whole number |  | With `poly`: the lowest and the highest layer. |
| `selection.points` | a list, each a block as `[x, y, z]` |  | With `convex`: the points it goes around. At most 1000 can be set. |
| `area` | an area as text: `cuboid <world> x,y,z x,y,z` or `poly2d <world> min-y max-y x,z x,z x,z …` |  | The same as text for functions that take an `area`, if it is a complete `cuboid`, `extend` or `poly`. There is no such text for the other kinds. |
| `bounds` | a list, each a block as `[x, y, z]` |  | The lowest and the highest corner of the box around it, as soon as it is complete, of whatever kind it is. |

Words of `selection.kind`; later versions may have more:

- `cuboid`: A box between two corners: `pos1`, `pos2`.
- `extend`: A box that grows with each click: `within`.
- `poly`: A polygon seen from above: `corners`, `heights`.
- `ellipsoid`: An ellipsoid: `within`.
- `sphere`: A sphere: `within`.
- `cyl`: An upright cylinder: `within`.
- `convex`: The convex hull of points: `points`.
- `fuzzy`: Connected blocks that were searched. It has no more fields and cannot be set.

### `selection.set`

Selects something for a player in place of what was selected there. Without `area` and `selection` nothing is selected any more, and the kind stays. `max-points` of the player does not count. Refused with `offline`, `busy` and `not-loaded` as `selection.get`, and with `limit` for more than 4096 corners or 1000 points. Restricted. It changes something.

Request:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `player` | a UUID as text | not allowed | The player, who has to be in the game. |
| `world` | a text |  | The id of the world. Missing: that of `area`, or the one their commands work in. |
| `area` | an area as text: `cuboid <world> x,y,z x,y,z` or `poly2d <world> min-y max-y x,z x,z x,z …` |  | An area as text, as other functions take it. |
| `selection` | fields |  | A selection of any kind but `fuzzy`. It may be incomplete: then the player goes on with it. |
| `selection.kind` | a word | not allowed | Its kind. |
| `selection.pos1` | a block as `[x, y, z]` |  | With `cuboid`: the first corner, as soon as it is set. |
| `selection.pos2` | a block as `[x, y, z]` |  | With `cuboid`: the second corner, as soon as it is set. |
| `selection.within` | a list, each a block as `[x, y, z]` |  | With `extend`, `ellipsoid`, `sphere` and `cyl`: the lowest and the highest corner of the box it fills. It says where the middle is and how large the radii are. |
| `selection.corners` | a list, each a list, each a whole number |  | With `poly`: x and z of each corner in order. At most 4096, and complete with 3. |
| `selection.heights` | a list, each a whole number |  | With `poly`: the lowest and the highest layer. |
| `selection.points` | a list, each a block as `[x, y, z]` |  | With `convex`: the points it goes around. At most 1000 can be set. |

Words of `selection.kind`; later versions may have more:

- `cuboid`: A box between two corners: `pos1`, `pos2`.
- `extend`: A box that grows with each click: `within`.
- `poly`: A polygon seen from above: `corners`, `heights`.
- `ellipsoid`: An ellipsoid: `within`.
- `sphere`: A sphere: `within`.
- `cyl`: An upright cylinder: `within`.
- `convex`: The convex hull of points: `points`.
- `fuzzy`: Connected blocks that were searched. It has no more fields and cannot be set.

Answer: no fields.

### `souledit:selection`

The selection of a player has changed.

Fields:

| Field | Form | If missing | What it says |
|---|---|---|---|
| `player` | a UUID as text | not allowed | The player. |
| `by` | a text |  | The id of the plugin that has set it. Missing if the player has. |
| `world` | a text | not allowed | The id of the world. |
| `selection` | fields |  | The selection now, also one that is not complete. Missing if nothing is selected any more. |
| `selection.kind` | a word | not allowed | Its kind. |
| `selection.pos1` | a block as `[x, y, z]` |  | With `cuboid`: the first corner, as soon as it is set. |
| `selection.pos2` | a block as `[x, y, z]` |  | With `cuboid`: the second corner, as soon as it is set. |
| `selection.within` | a list, each a block as `[x, y, z]` |  | With `extend`, `ellipsoid`, `sphere` and `cyl`: the lowest and the highest corner of the box it fills. It says where the middle is and how large the radii are. |
| `selection.corners` | a list, each a list, each a whole number |  | With `poly`: x and z of each corner in order. At most 4096, and complete with 3. |
| `selection.heights` | a list, each a whole number |  | With `poly`: the lowest and the highest layer. |
| `selection.points` | a list, each a block as `[x, y, z]` |  | With `convex`: the points it goes around. At most 1000 can be set. |
| `area` | an area as text: `cuboid <world> x,y,z x,y,z` or `poly2d <world> min-y max-y x,z x,z x,z …` |  | The same as text, if it is a complete `cuboid`, `extend` or `poly`. |
| `bounds` | a list, each a block as `[x, y, z]` |  | The lowest and the highest corner of the box around it, as soon as it is complete. |

Words of `selection.kind`; later versions may have more:

- `cuboid`: A box between two corners: `pos1`, `pos2`.
- `extend`: A box that grows with each click: `within`.
- `poly`: A polygon seen from above: `corners`, `heights`.
- `ellipsoid`: An ellipsoid: `within`.
- `sphere`: A sphere: `within`.
- `cyl`: An upright cylinder: `within`.
- `convex`: The convex hull of points: `points`.
- `fuzzy`: Connected blocks that were searched. It has no more fields and cannot be set.

---

Written with `UPDATE_REFERENCE=1 cargo test --package=souledit-api reference`.
