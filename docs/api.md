<!-- Written from the code by a test, see its end for how. Do not edit. -->

# The interface of SoulEdit

What other plugins can do with SoulEdit, for authors in any language. Plugins in Rust use the crate `souledit-api`, whose documentation has an example; `examples/arena` is a whole plugin.

Version 1.0. A plugin calls the functions of the interface `souledit` as Soulshale's guide for calls between plugins describes it.

- **An edit is an order.** The call returns at once, and the event `souledit:done` tells the end. The plugin makes up the id, a random UUID, before the call; the same id again does nothing and answers what is known. Ids are remembered for an hour, but not over a restart.
- **Orders for the same chunks keep their order,** so nobody has to wait for one before giving the next. Up to eight edits without a history run side by side.
- **A refusal** is an answer with the fields `refused` (a word), `text` (one sentence for a log) and sometimes more. Nothing has changed then. `not-loaded`: the world is not loaded. `offline`: the player is not in the game. `limit`: the plugin has as many open orders as `limit` says. `unreadable`: `field` names the text that cannot be read, `at` the number of characters before the mistake and `length` how many are wrong. `not-found`: there is no order with this id. `off`: the operator does not want it. `stopping`: SoulEdit starts or stops.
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
| `area` | an area as text: `cuboid <world> x,y,z x,y,z` or `poly2d <world> min-y max-y x,z x,z x,z …` |  | Where. With `set` it has to be there. |
| `pattern` | a text |  | The new blocks, as players type them: `stone`, `50%stone,dirt`, `#simplex[5][…]`. With `set` it has to be there. |
| `mask` | a text |  | Which blocks to replace, as players type it: `air`, `!#solid`, `=y<64`. Missing: all. |
| `player` | a UUID as text |  | For whom the edit is. They have to be in the game. Their limits hold, and the next fields have other defaults. |
| `protect` | `true` or `false` |  | Whether to leave out what the player may not change, such as the region of somebody else. Missing: `true` with a player. Without one it cannot be `true`. |
| `limit` | a whole number |  | The most blocks it may change; then it ends with `limit`. It only lowers the limit of the player, or without one that of the settings, and never lifts it. |
| `history` | a word |  | Who can take it back. Missing: `player` with a player, otherwise `plugin`. |
| `tell` | `true` or `false` | `false` | Whether the player reads how it went, as after a command. Needs a player. |

Words of `do`; later versions may have more:

- `set`: Puts `pattern` on the blocks of `area`, or only on those that `mask` matches.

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
| `end.text` | a text |  | What went wrong, one English sentence for a log. |
| `end.changed` | a whole number | not allowed | Blocks it has changed. |
| `end.left-out` | a whole number | not allowed | Blocks it has left out because the player may not change them. |
| `end.not-loaded` | a whole number | not allowed | Chunks it has left out because they were never generated and the settings forbid that, or could not be loaded. |
| `end.took-ms` | a whole number | not allowed | The time from its beginning, in milliseconds. |

Words of `end.kind`; later versions may have more:

- `set`: An edit that sets blocks.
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
| `end.text` | a text |  | What went wrong, one English sentence for a log. |
| `end.changed` | a whole number | not allowed | Blocks it has changed. |
| `end.left-out` | a whole number | not allowed | Blocks it has left out because the player may not change them. |
| `end.not-loaded` | a whole number | not allowed | Chunks it has left out because they were never generated and the settings forbid that, or could not be loaded. |
| `end.took-ms` | a whole number | not allowed | The time from its beginning, in milliseconds. |

Words of `state`; later versions may have more:

- `waiting`: It has not begun. Others are before it.
- `running`: It has.
- `ended`: It is over.

Words of `end.kind`; later versions may have more:

- `set`: An edit that sets blocks.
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
| `end.text` | a text |  | What went wrong, one English sentence for a log. |
| `end.changed` | a whole number | not allowed | Blocks it has changed. |
| `end.left-out` | a whole number | not allowed | Blocks it has left out because the player may not change them. |
| `end.not-loaded` | a whole number | not allowed | Chunks it has left out because they were never generated and the settings forbid that, or could not be loaded. |
| `end.took-ms` | a whole number | not allowed | The time from its beginning, in milliseconds. |

Words of `state`; later versions may have more:

- `waiting`: It has not begun. Others are before it.
- `running`: It has.
- `ended`: It is over.

Words of `end.kind`; later versions may have more:

- `set`: An edit that sets blocks.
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
| `end.text` | a text |  | What went wrong, one English sentence for a log. |
| `end.changed` | a whole number | not allowed | Blocks it has changed. |
| `end.left-out` | a whole number | not allowed | Blocks it has left out because the player may not change them. |
| `end.not-loaded` | a whole number | not allowed | Chunks it has left out because they were never generated and the settings forbid that, or could not be loaded. |
| `end.took-ms` | a whole number | not allowed | The time from its beginning, in milliseconds. |

Words of `end.kind`; later versions may have more:

- `set`: An edit that sets blocks.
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
| `end.text` | a text |  | What went wrong, one English sentence for a log. |
| `end.changed` | a whole number | not allowed | Blocks it has changed. |
| `end.left-out` | a whole number | not allowed | Blocks it has left out because the player may not change them. |
| `end.not-loaded` | a whole number | not allowed | Chunks it has left out because they were never generated and the settings forbid that, or could not be loaded. |
| `end.took-ms` | a whole number | not allowed | The time from its beginning, in milliseconds. |

Words of `end.kind`; later versions may have more:

- `set`: An edit that sets blocks.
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
| `text` | a text |  | What went wrong, one English sentence for a log. |
| `changed` | a whole number | not allowed | Blocks it has changed. |
| `left-out` | a whole number | not allowed | Blocks it has left out because the player may not change them. |
| `not-loaded` | a whole number | not allowed | Chunks it has left out because they were never generated and the settings forbid that, or could not be loaded. |
| `took-ms` | a whole number | not allowed | The time from its beginning, in milliseconds. |

Words of `kind`; later versions may have more:

- `set`: An edit that sets blocks.
- `undo`: Taking an edit back.
- `redo`: Repeating one.

Words of `end`; later versions may have more:

- `done`: Complete, or there was nothing to do.
- `cancelled`: Somebody has cancelled it: the calling plugin, or the player whose `//undo` it is for.
- `limit`: It has changed as many blocks as it may.
- `stopped`: The server or `SoulEdit` has stopped.
- `failed`: Something went wrong, as `text` says.

## The selection of a player

The placeholder `%souledit_selection%` gives the area as text, in the same form as `area` above; `other <shape>` stands for one without a text, such as a sphere, and nothing for no selection.

To set it, fire the event `souledit:select` with the player's UUID, a space and the area as text; without an area the selection is removed. The event counts as cancelled if that was done.

---

Written with `UPDATE_REFERENCE=1 cargo test --package=souledit-api reference`.
