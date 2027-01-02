# SoulEdit: behaviour specification

The scope of the first version follows the recommendations in section 22. How it is built says the [architecture plan](architecture.md).

This document says **what** SoulEdit does, not how. Command names, arguments and effects follow what Minecraft builders already know; every description, algorithm and text here is our own. SoulEdit deviates from WorldEdit and FastAsyncWorldEdit (FAWE, together "the originals") only for a compelling reason: licence, Soulshale, clearly better speed, or loss of data. Section 20 lists every such difference with its reason.

## Contents

1. How to read the entries
2. Common rules (sender, arguments, coordinates, edits, limits, messages)
3. Patterns
4. Masks
5. Expressions
6. Selection
7. Region commands
8. Clipboard
9. Schematics
10. Generation
11. Brushes
12. Tools and super pickaxe
13. Utility
14. Biomes
15. Chunks
16. Navigation
17. History
18. General and session
19. What the engine has to provide
20. Differences from the originals
21. After the first version
22. Decisions on the scope
23. Permissions and limits at a glance
24. Snapshots
25. Transforms

---

## 1. How to read the entries

Each command starts with a line like this:

> **`//set <pattern>`** (alias) · `souledit.region.set` · core · world · undo

- `<x>` is required, `[x=5]` optional with its default, `[-a]` a flag, `[-m <mask>]` a flag with a value.
- **Priority:** `core` (without it the plugin is not usable), `common` (builders miss it soon), `rare` (specialists, can come last).
- **Sender:** `any` (also the console), `world` (the console too, once it has chosen a world with `//world` and, where needed, a selection), `player` (needs a body: a position, a view direction or a held item).
- **Undo:** `undo` (one history entry, `//undo` restores everything), `no undo` (does not change the world), `not undoable` (changes something `//undo` cannot restore; the command says so).

"The common edge cases apply" means section 2.8.

## 2. Common rules

### 2.1 Names and slashes

- A command shown as `//name` is typed with two slashes: its registered name is `/name`. A command shown as `/name` also answers to `//name`. Commands shown with `//` do not answer to one slash, so they do not collide with Vanilla (`/fill`) or other plugins.
- Short names made of symbols (`//`, `/;`, `/,`, `/!`) are ordinary aliases. The foundation has to confirm that Soulshale and the client accept them as root names; if not, that is a Soulshale report and only the alias waits.
- `/souledit` has the alias `/se`. There is no `/worldedit`, `/we` or `/fawe` (section 20). The tools also answer to their bare names (section 12.1); `commands.familiar-names = false` switches these off, with `/souledit reload` at once.
- If another plugin already owns a single-slash name, it keeps it; the `//` form, for tools `/tool …`, still works.

### 2.2 Arguments

- Arguments are separated by spaces. A space inside `"…"`, `'…'`, `[…]`, `{…}` or `(…)` does not separate. `\` takes the next character literally. The `{` of the mask `{[min][max]` opens nothing.
- Flags are one letter, may be combined (`-ae`) and may stand anywhere, before, between and behind the arguments. A token counts as flags only if it consists of `-` and letters; `-5` is a number, `-(x^2)` an expression. `--` ends the flags (needed for an expression such as `-x`).
- An unknown flag, a surplus argument or a missing argument is an error that names the token and shows the usage. Nothing is edited then.
- The **last** argument of type expression, search text or command line takes the rest of the line, so it needs no quotes. Flags of the command at the very end of the line still count as flags (`//g stone x^2+z^2<1 -h`), unless the expression assigns a variable of that name. Command lines keep everything behind them.
- An optional argument is skipped when what is typed fits only a later one: `//perf on` switches all side effects, `/placement max up` leaves out the count.
- Flags of older versions that no longer change anything are accepted and ignored: `-f` of `//replace` and `/replacenear`, `-d` of `//count` and `/brush recursive`, `-l` of `/butcher`.
- Every argument has suggestions: blocks, states and their values, tags, biomes, named patterns and masks, schematic names, directions, tree types. Suggestions are found off the tick and only offer what the player may use.

### 2.3 Types

| Type | Form | Notes |
|---|---|---|
| integer, number | `5`, `-3`, `2.5` | A number outside the allowed range is an error, never clamped silently. |
| radius | `5`, `4.5` | At least 0. A radius r covers blocks whose centre lies within r + 0.5 of the centre block's centre, so 0 is one block and decimals fine-tune the edge. |
| radii | `5` or `5,3` or `5,3,7` | Cylinder and cone: north-south, east-west. Sphere: north-south, up-down, east-west. One value counts for all. |
| direction | `north n`, `south s`, `east e`, `west w`, `up u`, `down d`, `northeast ne` …, `forward f me`, `back b`, `left l`, `right r` | Not case-sensitive. Relative ones follow the player's view: looking more than 67.5° up or down gives up or down, otherwise the nearest of the four compass directions. Diagonals only where the entry says so. |
| directions | `n,e,up` | List; the command runs for each. |
| offset | a direction (diagonals allowed) or `x,y,z` | `^l,u,f` counts left, up and forward from the player's view. |
| coordinates | `x,y,z` | `~` and `~5` are relative to the sender's block position. |
| block position | the block the player's feet are in | |
| target block | first block in the view direction that matches the trace rule | Default rule: not air; the outline counts, so grass is hit. Default range 300 (`trace.max-range`). |
| pattern, mask, expression | sections 3 to 5 | |
| biome | `plains`, `minecraft:plains`, `mypack:hills` | Only biomes of the server's registry. |
| tree type | section 10.3 | |
| world | dimension id or world name | |
| page | `-p 2` | Lists show 8 lines per page with clickable arrows; the console gets plain text. A page beyond the end is an error that names the last page. |

### 2.4 Placement position

Commands that build "where you are" (spheres, cylinders, pyramids, forests, holes, `//paste`) use the **placement position**: by default the player's block position. `/toggleplace` and `/placement` change it (section 18). The console has none until `/placement` names one that works without a body (`pos1`, `min`, `max`, `world`).

### 2.5 Sessions

Every player and the console has a session: selection per world, wand settings, clipboard, history, global mask and transform, bound tools, limits set by themselves, placement, side effects, world override.

- Sessions survive a relog and a server restart (history and clipboard on disk, the rest as a small file).
- A session unused for `session.keep-days` (default 14) is deleted, with its history and clipboard.
- The selection belongs to a world. Changing worlds shows the selection of the new world; the old one stays.
- A command takes its inputs (region, pattern, mask, clipboard) as copies when it starts. Later changes to the selection or clipboard do not affect a running edit.

### 2.6 What an edit is

Every command, tool click or brush stroke that changes the world is one **edit** with one history entry.

1. **Reads see the world as it was before the edit.** An edit never sees its own changes, unless its entry describes several passes (`//smooth 5`). `//replace ~spawner glowstone` therefore adds exactly one layer, whatever the order of chunks.
2. **Random choices depend only on the edit's seed and the position**, not on the order in which blocks are computed. Undo followed by redo gives the same blocks.
3. **Blocks are set silently:** no neighbour updates, no drops, no block-placed effects. Sand floats, water does not flow and fences keep their connections until something updates them. FAWE works this way, WorldEdit runs the updates. `side-effects.neighbors = true` in the configuration makes that the default for everybody, `//perf neighbors on` switches it for one session, `//update` catches up on a selection. Section 18 says at `//perf` what then happens.
4. **Light, heightmaps and points of interest** always follow the new blocks.
5. **Block entities:** a new block gets fresh data, or the data of the pattern or clipboard. The data of the replaced block goes to history; containers do not drop their contents. If only the state changes and the block stays the same kind (`^[facing=east]`), its data is kept.
6. A position whose new block equals the old one (state and block entity data) and whose biome stays the same is **not a change**: it does not count for limits, history or the result message. A position where only the biome changes is one.
7. Players inside newly placed blocks are not moved; `/unstuck` helps.
8. The global masks, the tool's mask, the allowed area of protection plugins and the world height apply to every edit, on top of the command's own mask. If a global mask is the reason why an edit has changed nothing, the result names it.
9. **Protected areas:** positions the player may not edit stay as they are: where they may not break and place blocks, and where a plugin refuses that only to editing tools. That holds in every edit including brushes, tools, undo and redo. The message gives their number; they do not count for limits, and only positions that would really change are asked about, at once for the smallest box around those of a section. For an entity the question is whether the player may damage one of its type, besides the block it stands in. `protection.region-restrictions = false` switches this off for everybody, `souledit.bypass.regions` skips it for a player. Without a protection plugin nothing is asked. The console and command blocks may edit everywhere.

### 2.7 Running, waiting, cancelling

- An edit is computed off the tick and applied in slices within a time budget per tick. The command returns at once; the result message comes when the edit is done.
- Edits of one session run one after another in the order given. `//undo` directly after a large `//set` waits its turn and then takes that edit back.
- Edits of different sessions run at the same time, unless their areas overlap; then the later one waits, but only for the chunk columns the earlier one is working on. A brush does not wait for a larger edit: in each chunk column it counts as made before or after it, depending on how far that edit is there.
- From two seconds on (`progress.after-seconds`; `progress.show = false` switches it off), the player sees the progress in the action bar (percentage, blocks per second, waiting edits).
- `//cancel` stops the running edit and drops the waiting ones. What was already written stays and is one normal history entry, so `//undo` cleans it up.
- Log out: running edits finish. Server stop: the edit stops at a slice boundary, its history entry is completed first. Crash: the history on disk is written before the world changes, so the part already applied can be undone after the start.

### 2.8 Common edge cases

These apply to every edit; entries only name what differs.

| Situation | Behaviour |
|---|---|
| No or incomplete selection | Error that says which point is missing and how to set it. No edit. |
| Selection in another world than the session's | Treated as no selection. |
| Empty clipboard | Error that names `//copy` and `/schem load`. |
| Below or above the world | Those positions are skipped. If any were skipped, the result message says so. If the whole area lies outside, error. |
| Beyond ±30,000,000 blocks | Error before the edit starts. |
| Unloaded chunks | Loaded without holding up the tick, kept only while needed. Never generated ones are generated first; `chunks.generate-missing = false` skips them and the message gives their number. |
| World unloaded during the edit | The edit ends with an error; its history entry is kept and fails with a clear message while the world is missing. |
| Selection larger than the limit | Error before the edit, with size and limit. |
| Change limit reached during the edit | The edit stops there. What was written stays, can be undone, and the message says that it is incomplete. |
| Nothing matches | Success message with 0 blocks, no history entry. |
| Forbidden block (`blocks.disallowed`) | Named in a pattern: error before the edit. From anywhere else, such as a clipboard, a schematic, `//stack`, `//move`, an image, `/restore`, `//redo` or the pattern of another plugin: that block is left out and the message names it, falling blocks included. Without water also a waterlogged block comes dry and water plants such as kelp stay out, where there was no water before. `//undo` brings it back where it was. `souledit.anyblock` allows it. |
| Console without `//world` | Error that names `//world <world>`. |
| Console and a `player` command | Error: needs a player in the game. |
| Command blocks and other senders | Refused unless `senders.command-blocks = true`; then they share one session per block position, without permission checks beyond that setting. Their history has the limits of `limits.default` and ends with the next start of the server. |
| Permission missing | The command does not appear in suggestions and answers as unknown to that player. |
| Permission named in `permissions.off` | Nobody has it, neither operators nor the console nor command blocks. `souledit.<area>.*` takes all below. |

### 2.9 Limits

Limits come from named groups in the configuration (`limits.default`, `limits.<name>`). A player with `souledit.limit.<name>` has the limits of that group instead of `limits.default`, which is for players without a group, so that a group can also be stricter; that is how FAWE documents it. What a group does not name comes from `limits.default`. FAWE's documentation does not say what several groups mean; here the most generous value of them counts. `//limits` shows the result (18). `souledit.limit.unrestricted` lifts all of them but `max-history-days` and `max-history-mb`: these hold for operators and the console too, because otherwise their history would fill the disk. -1 means unlimited.

| Limit | Default | Counts |
|---|---|---|
| `max-changes` | 10,000,000 | changed positions per edit |
| `max-volume` | 50,000,000 | positions an edit may look at (volume of the selection or shape) |
| `max-waiting` | 10 | edits of a session that wait behind the running one; more are refused |
| `max-radius` | 256 | radii of generation and utility commands |
| `max-brush-radius` | 6 | brush size; larger where a brush's own default is larger |
| `max-iterations` | 20 | smoothing and morph passes |
| `max-clipboard` | 50,000,000 | volume of a clipboard or a loaded schematic |
| `max-clipboards` | 100 | clipboards that `/schem loadall` fills at once; at most 10,000 without a limit |
| `max-entities` | 1,000 | entities an edit creates |
| `max-block-entities` | 50,000 | block entities an edit creates |
| `max-points` | 20 | points of polygon, convex and curve selections |
| `max-delete-chunks` | 1,000 | chunks that `/delchunks` deletes at once |
| `max-regen-chunks` | 4,096 | chunks that `//regen` generates at once |
| `max-history-days`, `max-history-mb` | 7, 1024 | history kept per player; the oldest entries go first |
| `max-schematics`, `max-schematic-mb` | 200, 200 | stored files per player and their total size |

Operators have `souledit.limit.unrestricted` by default; everybody else gets `limits.default`.

### 2.10 Messages

All texts are our own, live in a language file in English. An admin can change single texts or add a language; each player then gets the language of their client. Every edit ends with one line: what happened, how many blocks changed, how long it took. Errors say what is wrong and what to type instead. Messages of parsers show the input with the faulty place marked. Texts changed by an admin may contain placeholders of other plugins in braces, `{luckperms_prefix}`; they are filled in for the player who gets the message, and never looked for in what the message puts in. SoulEdit's own values, `%souledit_...%`, are in the [reference](reference.md#placeholders).

**Look:** all messages follow the [chat design](https://github.com/hthoene/SoulKit/blob/main/docs/chat-design.md) of our plugins, not the colours of WorldEdit. Players read `SoulEdit » ` in front of each message, in lists only before the title; above the hotbar the name is left out. Text is grey, the values in it are white, and what can be clicked or typed is gold. A refusal is red up to its first full stop, with the faulty place underlined, and the way out behind it is grey. Lists have a white title with the page behind it, lines indented by two spaces with ` · ` between their parts, and a last line with the pages before and after.

Each colour is a setting of `[colors]` in `config.toml`: one of the game's sixteen names, `#rrggbb`, or `none` for the colour of the text around it. With ` bold` behind it, as in `gold bold`, the text is bold. `messages.prefix` is the name in front; empty leaves it out. The console gets neither colours nor the name.

| Setting | Default | What has it |
|---|---|---|
| `text` | gray | texts |
| `hint` | gray | hints, explanations, and the way out behind a refusal |
| `value` | white | numbers, names and places in texts |
| `heading` | white | titles of lists |
| `name` | #e6b04a | the name in front, and entries of lists that can be clicked |
| `command` | #e6b04a | commands and words to type or click |
| `separator` | dark_gray | the sign behind the name, the dots between parts, the arrows beside pages |
| `error` | red | refusals and mistakes |

A file from before 0.2.0 gets these once: former defaults give way, what an admin has set stays, and the file as it was is kept as `config.before-2.toml`. The log names set colours that no longer exist.

**Clicks explain themselves:** whoever points at something clickable reads what a click does, such as "Click to copy minecraft:oak_log" or "Click to list the folder castles", and for `//perf` what the side effect does. That holds for names in lists, the pages before and after, the results of `//calc` and all commands a message offers. A click that changes something only writes the command into the chat field; one that shows something or turns a page runs it. These texts are in the language files too.

## 3. Patterns

A pattern answers, for each position, which block goes there.

### 3.1 Grammar

```ebnf
pattern   = choice , { "," , choice } ;
choice    = [ number , "%" ] , element ;
element   = block | random-state | tag | apply | clipboard | named | biome | group
          | "=" , expression ;

block     = ( block-id | "hand" | "offhand" | "pos1" | "slot" , digits ) ,
            [ states ] , [ snbt-compound ] , { "|" , text } ;
states    = "[" , state , { "," , state } , "]" ;
state     = name , "=" , value ;
random-state = "*" , block-id , [ states ] ;
tag       = "##" , [ "*" ] , tag-id ;
apply     = "^" , ( block-id | "##" , tag-id ) , [ states ]
          | "^" , states ;
clipboard = ( "#clipboard" | "#copy" ) , [ "@" , "[" , int , "," , int , "," , int , "]" ] ;
named     = "#" , name , { "[" , argument , "]" } ;
biome     = "$" , biome-id ;
group     = "[" , pattern , "]" ;
block-id  = [ namespace , ":" ] , path ;
```

Ids without a namespace mean `minecraft:`. Input is not case-sensitive, except in text and SNBT. Spaces around commas are allowed inside quotes or brackets.

### 3.2 Meaning

| Form | Meaning |
|---|---|
| `stone` | That block; states not named get the block's default. |
| `spruce_stairs[facing=west,half=top]` | With these states. An unknown state or value is an error that lists the valid ones. |
| `chest{…}` | With this block entity data (SNBT), merged over the fresh data. Needs `souledit.nbt`. Blocks without a block entity refuse it. |
| `oak_sign\|Line 1\|\|Line 3` | Sign text, front side, up to four lines. `player_head\|Name` sets the skin, `spawner\|squid` the mob. No `souledit.nbt` needed: only plain text, never click actions. A line ends at `\|`, `,` or `]`; a backslash before one of them makes it part of the text. |
| `hand`, `offhand`, `slot5` | The block of the held item or of hotbar slot 1 to 9, in its default state with the values the item itself names (`minecraft:block_state`). States and data in the pattern go on top. No block in the hand, or no player: error. |
| `pos1` | The block at the first position of the selection in the world of the edit, with states and data. No first position, or a block that cannot be read now, because its chunk is not loaded or belongs to a world out of reach: error. |
| `stone,dirt,andesite` | Random with equal shares. |
| `70%stone,30%dirt` | Weighted; weights are shares of their sum, whatever it is. Without a weight, a choice counts 1. A single weighted choice (`5%dirt`) is not valid, as in WorldEdit; the error points to the mask `%5`. |
| `*oak_log` | A random state of the block for each position. Fixed states are kept: `*oak_stairs[half=top]`. |
| `##wool`, `##*slabs` | A random block of the tag in its default state, or in a random state. An empty tag is an error. |
| `^acacia_stairs` | Changes the kind of the existing block and keeps every state the new kind also has. |
| `^[waterlogged=false]` | Changes only these states, where the existing block has them; other blocks stay. |
| `^##stairs` | As `^kind`, with a random kind of the tag per position. |
| `#clipboard`, `#clipboard@[2,0,1]` | The clipboard repeated endlessly in all directions, aligned to the lowest corner of the edit (inside `#relative` to its origin), optionally shifted. Includes block entities. |
| `$desert`, `#biome[desert]` | Sets only the biome of the position (section 14 on its resolution). |
| `=y%2<1?1:3` | The block with the old number (before 1.13) that an expression over world coordinates `x`, `y`, `z` gives, here stone and dirt. The expression may assign the data value to `data`: `=data=14;35` is red wool. The block stays where the number is below 0 or belongs to no block, and where `blocks.disallowed` forbids the block. The expression ends as in masks (4.1). |

Two choices side by side can combine block and biome: `#all[stone][$desert]` applies all of its arguments at every position.

### 3.3 Named patterns

| Name | Arguments | Meaning | Priority |
|---|---|---|---|
| `#existing` | | Keeps the block that is there. Useful in lists: `90%#existing,10%moss_block`. Inside `#offset` and `#spread` it is the block at the other position, with its data. | common |
| `#all` | `[p1][p2]…` | Applies every pattern in order; later ones win where they set the same thing. | rare |
| `#mask` | `[mask][yes][no]` | One of two patterns, depending on the mask. | common |
| `#offset` | `[dx][dy][dz][p]` | Asks `p` at the shifted position, up to 128 blocks away. | common |
| `#spread` | `[dx][dy][dz][p]` | Asks `p` at a random position within these distances, at most 128 each. | common |
| `#surfacespread` | `[distance][p]` | As `#spread`, but only among exposed blocks: from one with air on a side to another. Blocks that are not exposed stay. | rare |
| `#solidspread` | `[dx][dy][dz][p]` | As `#spread`, but only results that are solid; otherwise the block stays. | rare |
| `#fullcopy` | `[schematic\|folder\|address\|#copy=#copy][rotate=false][flip=false]` | Puts a whole build at each block: the clipboard, a schematic, one from a web address, or for each block a random one of a folder. `rotate` and `flip` turn and mirror each one at random. See below. | rare |
| `#linear` | `[p1,p2,…]` | Takes the choices in turn, counted by the position in the edit's box (x, then z, then y). Weights count as repetitions and are whole numbers, together at most 10,000. | common |
| `#linear2d`, `#l2d` | `[p…][sx=1][sz=1]` | Choice from floor(x/sx) + floor(z/sz). | rare |
| `#linear3d`, `#l3d` | `[p…][sx=1][sy=1][sz=1]` | The same with y: diagonal stripes. | common |
| `#simplex`, `#perlin`, `#voronoi`, `#rmf` | `[scale=10][p…]` | Picks from the list by a smooth noise; neighbours tend to get the same block, and each choice gets its share of the blocks. Larger scale, larger patches. `patterns.fixed-noise = false` gives each edit patches of its own. | common |
| `#relative`, `#~` | `[p]` | Coordinates count from the clicked block (brushes, tools) or the placement position. Holds for `=`, `#linear`, `#linear2d`, `#linear3d`, `#clipboard` and noise. | rare |
| `#!x`, `#!y`, `#!z` | `[p]` | Hides one coordinate from `p`: the same result along that axis. `#!y[…]` gives columns. | rare |
| `#buffer`, `#buffer2d` | `[p]` | Per tool binding, changes each position (each column) at most once until the tool is bound again or gets another `#buffer` with `/material`. A position that the mask of the brush kept out counts as changed. In commands the same as `p`. | rare |
| `#color` | `[r][g][b]` or `[#hex]` | The full, opaque block whose colour is nearest. | rare |
| `#lighten`, `#darken` | `[randomize=true][max-complexity=100]` | Swaps the existing block for a slightly lighter (darker) one of similar colour: one of the three nearest at random, or always the nearest. | rare |
| `#saturate`, `#averagecolor` | `[r][g][b][a=255]` or `[#hex][a=255]` | Swaps the existing block for one of this colour and its own lightness, or for one halfway to this colour. `a`, 0 to 255, is how strongly the colour counts: with 128 the block goes half as far, with 0 it stays. | rare |
| `#desaturate` | `[percent]` | Swaps the existing block for one with so much less colour. | rare |
| `#anglecolor` | `[distance=1]` | Swaps the ground for darker blocks of similar colour the steeper its surface is there, as if the light came from straight above. The slope is that of the steepest of the eight directions, measured over so many blocks, 1 to 16. All blocks below a surface follow it, as with the mask `/` (4.2). Level ground stays, as does what is no ground. | rare |

An argument that has only one meaning may stand without inner brackets: `#simplex[20][stone,dirt]`. Nested patterns and masks together look at most 128 blocks away, and brackets and prefixes go at most 32 levels deep (section 20).

**Whole builds with `#fullcopy`:**

- **Where they stand:** at each block that changes, one build, its origin on that block as with `//paste`. Air is left out, and so are biomes and entities **[A]**. `rotate` turns around the vertical axis, `flip` mirrors along x and along z.
- **Overlaps:** of several on one block the later one in the order x, z, y wins. Single blocks of the same pattern (`90%#fullcopy,10%stone`) count in the same order **[A]**.
- **Which one:** several clipboards at once (section 8) give one of them for each edit or click, a folder another one for each block. A brush keeps the clipboard and the files of its first click until it is bound again. A file that is missing or damaged is reported when the edit runs, with a brush at the click; one from the web before that.
- **Data:** each build comes with its chests and signs complete and once, as if the player had typed `//paste` there. So `#fullcopy` gives a player nothing that repeated pasting would not. A transform that makes several blocks of one keeps the data once, as always (section 25).
- **Size:** at most 128 blocks a side, and none of it further than 128 blocks from its block. With brushes it is as large as `/brush clipboard` may paste. All builds of an edit together have at most `max-volume` blocks, air included; an edit that comes to more stops with a message.
- **What the edit does with them:** the pattern and the mask of the command decide where builds stand. `/transform` and `//gtransform` move what was built. `/mask`, `/smask`, the global masks, protection, the change limit and the history see each single block, so `//undo` takes back all of it.
- **Files** need `souledit.schematic.load`; a folder has at most `brush.max-schematics`.
- **Web addresses**, `#fullcopy[https://example.com/tree.schem][true]`, follow the rules of 9.1 and need `souledit.web` too.
    - **How they are read:** a name with `://` is an address. It goes up to the next `]`; `/`, `:`, `?`, `=`, `%` and commas belong to it, so it needs no quotes in lists either: `70%#fullcopy[https://example.com/a,b.schem],30%stone`. Only `[`, `]` and `'` have to be written as `%5B`, `%5D` and `%27`, and a parenthesis without its counterpart as `%28` or `%29`.
    - **When they are fetched:** before the edit, which begins once all files are there. It works where it was ordered, whatever the player selects meanwhile. If a file does not come or `//cancel` ends it, nothing changes.
    - **With a brush** they are fetched when it is bound or `/material` changes its pattern; if that fails, the item keeps the brush it had. After a restart the first click fetches them and the next one works, as with other brushes with files. A tool fetches them with its first click, which then works. `/visualize` shows only the target until they are there.
    - **How many:** at most eight addresses in the patterns of an edit, one after the other; the same one is fetched once. Together they are one file for `web.max-transfers`.
- **Not possible** inside patterns that ask another position (`#offset`, `#spread`, `#surfacespread`, `#solidspread`), in the transform `#pattern`, with a formula with `gmegabuf`, which works in a fixed order, and in orders of other plugins. Each is an error with its reason.

**Block colours** come from two places:

- **The table of the operator,** `block-colors.txt` in the plugin's folder: the mean colour of each full, opaque block and how uneven it looks, from 0 for the plainest to 100. `scripts/block-colors.py` makes it from a client the operator has; it is not delivered (section 20). `/souledit reload` reads it again. Faulty lines, a table that is cut off and one from another version of the game are named, at the start and at each reload, and what is right in the table counts.
- **The colours of maps** for all blocks the table does not have, or for all without a table: the server tells it for each block.

`max-complexity` leaves out blocks that look more uneven than this number. A block that is not in the table counts as 100. Without a table it changes nothing.

A block that is as near to the wanted colour as the best one stays. Blocks that fall, melt, wither or weather, that are see-through, or that hold data are never put; full blocks that hold data, and blocks that are no full cube, stay as they are.

## 4. Masks

A mask answers, for a position, whether an edit may touch it (or whether a block belongs to a set).

### 4.1 Grammar

```ebnf
mask    = term , { and , term } ;
and     = " " , { " " } | "&" ;
term    = prefix , ( args , [ "," , term ] | term ) | atom , [ "," , term ] ;
prefix  = "!" | ">" | "<" | "~" | "|" ;
args    = group , { "[" , number , "]" } ;
atom    = ( block-id | "hand" | "offhand" | "pos1" | "slot" , digits ) , [ states ] | "##" , tag-id | "^" , [ "=" ] , states
        | "%" , number | "$" , biome-id | "=" , expression
        | "#" , name , { "[" , argument , "]" }
        | "/" , "[" , bound , "]" , "[" , bound , "]"
        | "{" , "[" , number , "]" , "[" , number , "]"
        | "true" | "false" | group ;
group   = "[" , mask , "]" ;
```

- A **comma** means "or", a **space** or `&` means "and". "Or" binds tighter: `stone,dirt >air` is (stone or dirt) and above air.
- A **prefix** applies to everything after it up to the end of its term: `!dirt,stone` is neither dirt nor stone, `stone,!dirt` is stone or not dirt. A bracket directly behind it limits it: `![dirt],stone` is anything but dirt, or stone.
- Mask strings of both originals keep their meaning. In WorldEdit a comma lists blocks and a space means "and"; in FAWE a comma means "or" and `&` means "and"; both hold here side by side, for example `!dirt,stone,grass_block` and `>[stone,dirt],#light[0][5],$jungle`.
- An **expression** runs to the next space, comma, `]` or single `&` outside its brackets. An expression with spaces goes in brackets: `=(y < 64)`.
- As a command argument a mask with spaces needs quotes: `//replace "stone <air" dirt`.

### 4.2 Meaning

| Form | Matches | Priority |
|---|---|---|
| `oak_fence` | The block in any state. | core |
| `oak_fence[east=true]` | Only with these states; others may be anything. | core |
| `hand`, `offhand`, `slot5` | The kind of block of the item (3.2), in any state unless states are named. | common |
| `pos1` | The block at the first position in exactly its state; states named here go on top. | common |
| `##planks` | Any block of the tag. | core |
| `!m` | What `m` does not match. | core |
| `>m`, `<m` | The block directly above (below) a block that matches `m`. | core |
| `~m`, `~[m][min=1][max=8]` | At least one, or min to max, of the six direct neighbours match `m`. | common |
| `\|m`, `\|[m][min][max]` | The same with the four horizontal neighbours. | rare |
| `^[open=false]` | Blocks with this state value, and blocks that do not have the state at all. | common |
| `^=[open=false]` | Only blocks that have the state with this value. | common |
| `%50` | A random half (0 to 100, decimals allowed), decided per position and edit. | common |
| `$plains` | Blocks in this biome. | common |
| `=y<64` | Expression over world coordinates `x`, `y`, `z`; result above 0 matches. | common |
| `/[0d][45d]`, `/[3][20]` | Ground whose surface is this steep, or that has a place so many blocks lower within two columns. Ground is what stops movement. Degrees are those of the steepest of the eight directions, measured over two blocks. All blocks below the surface match with it; with `[-o]` at the end only the surface. The surface is searched up to 128 blocks up and down. | rare |
| `true`, `false` | Always, never. | rare |

### 4.3 Named masks

| Name | Matches | Priority |
|---|---|---|
| `#existing` | Every block but the kinds of air (`air`, `cave_air`, `void_air`). | core |
| `#air` | The kinds of air. | core |
| `#solid` | Blocks that stop movement. | common |
| `#fullcube` | Blocks whose collision shape fills the whole cube. | common |
| `#liquid` | Water and lava, source or flowing. | common |
| `#surface`, `#exposed` | Non-air blocks with air on at least one of six sides. | common |
| `#wall` | Non-air blocks with air on at least one horizontal side. | rare |
| `#region`, `#sel`, `#selection` | The selection as it is when the mask is set. | common |
| `#dregion`, `#dsel`, `#dselection` | The current selection at the time of each edit. | common |
| `#clipboard` | Positions whose block equals the clipboard's (state, not data), the clipboard lying where it was copied. | rare |
| `#offset[dx][dy][dz][m]` | `m` at the shifted position, up to 128 blocks away. | common |
| `#simplex[scale=10][min=0][max=100]` | Noise value in the range: connected patches instead of single blocks. | common |
| `#light`, `#skylight`, `#blocklight` `[min][max]` | Light level in the range, 0 to 15: the higher of the two, that from the sky (whatever the time of day), or that from blocks. The server computes light a moment after an edit; until then the old levels count. Blocks of a clipboard have none. | rare |
| `#haslight`, `#nolight` | Light level above 0, or 0. | rare |
| `#brightness[min][max]` | The light the block itself gives, 0 to 15, whatever the light around it. | rare |
| `#opacity[min][max]` | How much light the block takes, 0 to 15: 15 lets none through, such as stone, 1 is water and leaves, 0 air and glass. For blocks whose light depends on their shape, such as slabs, stairs and layers of snow, it is what light loses through their open sides: a single slab has 0, a double one 15. | rare |
| `#surfaceangle[min][max][depth=1]` | The top `depth` blocks of the ground, 1 to 128, where its surface is this steep in degrees: with 1 the same as `/[min d][max d][-o]` (4.2). | rare |
| `#id`, `#data`, `#iddata` | Same kind, same state values, or both, as the clicked block (tools and brushes). | common |
| `{[min][max]` | Distance from the clicked block or the placement position. | rare |
| `#xaxis`, `#yaxis`, `#zaxis` | The line along x, y or z through the clicked block or the placement position. | rare |

### 4.4 Where masks apply

- **Target** masks (`//gmask`, `/mask`, `//replace`) look at the world before the edit.
- **Source** masks (`-m` of `//copy`, `//paste`, `//stack` …, `//gsmask`, `/smask`) look at the block that is about to be moved or placed. Neighbour masks then look at the neighbours inside the source, coordinates are those of the source for copying and those of the target for pasting.
- All masks that apply are joined with "and".
- With a transform (25) the command's own masks look at where a block comes from, `/mask`, `/smask` and the global masks at where it lands.
- The global masks do not limit undo and redo, commands that only read (`//copy`, `//count`), entities, and the glass that `/up` and `/ceil` put below the player, who would fall without it.
- A source mask that applies to a whole edit (`//gsmask`, `/smask`) sees each section of 16 × 16 × 16 blocks with its new blocks and the sections around it as they were. For a position whose biome alone changes it looks at the block there.
- `#dregion` without a selection matches nothing; `#region` without a selection is an error when the mask is set.
- Masks that need a clicked block are errors in commands without one.
- A mask that reads neighbours may look into chunks outside the selection. The engine loads them; beyond the world's height counts as `void_air`.

## 5. Expressions

A small calculating language on 64-bit floating point numbers, used by `//generate`, `//generatebiome`, `//deform`, `//calc`, the `=` mask and the deform brush.

### 5.1 Grammar

```ebnf
program    = statement , { [ ";" ] , statement } , [ ";" ] ;
statement  = block | if | while | do | for | "break" | "continue"
           | "return" , [ expr ] | expr ;
block      = "{" , { statement , [ ";" ] } , "}" ;
if         = "if" , "(" , expr , ")" , statement , [ [ ";" ] , "else" , statement ] ;
while      = "while" , "(" , expr , ")" , statement ;
do         = "do" , statement , [ ";" ] , "while" , "(" , expr , ")" ;
for        = "for" , "(" , expr , ";" , expr , ";" , expr , ")" , statement
           | "for" , "(" , name , "=" , expr , "," , expr , ")" , statement ;
expr       = operators of 5.2 over number | name | call | "(" , expr , ")" ;
call       = name , "(" , [ expr , { "," , expr } ] , ")" ;
```

Two statements need the `;` between them unless the first ends with `}`. The value of a program is that of `return`, otherwise of the last statement executed. Numbers: `1`, `.5`, `2.5e-3`. Names are case-sensitive. An `if` whose branch is missing and a loop that never runs keep the value of the statement before. A `return` without a value gives 0. In `for (i = 1, 5)` both ends are computed once, and changing `i` in the body does not change the number of repeats.

### 5.2 Operators, tightest first

| Level | Operators | Associates |
|---|---|---|
| 1 | postfix `x!` (factorial), `x++`, `x--` | left |
| 2 | prefix `-x`, `+x`, `!x`, `~x`, `++x`, `--x` | right |
| 3 | `^` (power) | right |
| 4 | `*` `/` `%` | left |
| 5 | `+` `-` | left |
| 6 | `<<` `>>` | left |
| 7 | `<` `>` `<=` `>=` | left |
| 8 | `==` `!=` `~=` (nearly equal) | left |
| 9 | `&&` | left |
| 10 | `\|\|` | left |
| 11 | `a ? b : c` | right |
| 12 | `=` `+=` `-=` `*=` `/=` `%=` `^=` | right |

- A sign binds tighter than the power: `-x^2` is `(-x)^2`. Formulas builders share rely on this; `0-x^2` or `-(x^2)` gives the other reading.
- Above 0 is true, everything else (also NaN) is false; comparisons give 1 or 0. `&&`, `||` and `?:` evaluate only what they need.
- `~=` holds when the difference is at most 0.000001 times the larger magnitude (at least 1).
- `~`, `<<` and `>>` work on 32-bit integers. `!` directly before `=` is always read as `!=`.
- `!` behind a value is the factorial of its whole part; a number below 0 has none (NaN).
- Assigning creates a variable; reading an unknown one is an error. A variable that a branch or loop skipped is 0. Constants `pi`, `e`, `true`, `false` cannot be assigned.
- Division by zero gives infinity or NaN and counts as "not part of the shape", never as an error.

### 5.3 Functions

- **Numbers:** `abs acos asin atan atan2(y,x) cbrt ceil cos cosh exp floor ln log log10 max min rint round sin sinh sqrt tan tanh`; `max` and `min` take two or more values; `log` is the natural logarithm; angles in radians.
- **Variables:** `rotate(x,y,angle)` turns the pair in place, `swap(x,y)` exchanges it. Arguments must be variables; the value of both is 0.
- **Random:** `random()` in [0, 1), `randint(n)` whole number in [0, n). Both follow rule 2 of section 2.6.
- **Noise:** `perlin(seed,x,y,z,frequency,octaves,persistence)`, `voronoi(seed,x,y,z,frequency)`, `ridgedmulti(seed,x,y,z,frequency,octaves)`. Our own implementations: values lie in the usual range but are not number for number those of other programs.
- **World:** `query(x,y,z,type,data)`, `queryRel(dx,dy,dz,type,data)`, `queryAbs(x,y,z,type,data)` return whether the block has this pre-1.13 number and data value; -1 matches everything; a variable given for `type` or `data` receives the value, and one that was not assigned before matches everything. The coordinates of `query` are those of the expression, `queryAbs` always takes those of the world. Blocks without an old number report -1 for both. So does `data` for blocks whose data value only told how they stood (stairs, doors, torches …). Air is 0, also above and below the world. Blocks can be at most 128 blocks away.
- **Memory:** `megabuf(i)`, `megabuf(i,v)` and `closest(x,y,z,index,count,stride)` on a buffer of 65,536 numbers per evaluation; another index is an error. `closest` gives the index of the nearest point, -1 if `count` is 0. The variants with `g` in front (`gmegabuf`, `gclosest`) share a buffer for the whole edit; an edit with such an expression is computed section by section in a fixed order, so it gives the same result on every run.

### 5.4 Limits

- Each loop runs at most 256 times per entry and one evaluation at most 100,000 steps: a pass of a loop counts as many as it has operations, `perlin` and `ridgedmulti` one per octave, `closest` one per point. Exceeding it stops the edit with an error before anything is written, or ends it as incomplete if writing has begun.
- Brackets, signs and statements go at most 100 levels deep (some constructs count twice), and an expression has at most 255 variables, 512 different numbers and about 16,000 operations.
- An expression is checked completely before the edit starts; errors name the character position.

### 5.5 Coordinates in shapes

`//generate`, `//generatebiome` and `//deform` offer four coordinate systems:

| Flag | Origin | Unit |
|---|---|---|
| none | centre of the selection | half its size per axis: the lowest block is -1, the highest +1; on an axis of one block the value is 0 |
| `-r` | world origin | one block |
| `-o` | placement position | one block |
| `-c` | centre of the selection | one block |

More than one of `-r`, `-o`, `-c` is an error.

## 6. Selection

### 6.1 Shapes

`//sel <shape>` chooses how clicks and positions form a region. "First" is left click, `//pos1`, `//hpos1`; "second" is right click, `//pos2`, `//hpos2`.

| Shape | First | Second | A block belongs to it when | Priority |
|---|---|---|---|---|
| `cuboid` | corner 1 | corner 2 | it lies between both corners, inclusive | core |
| `extend` | starts over with one block | grows the box to include the point | as cuboid | common |
| `poly` | starts over with the first point | adds a point; the height grows to include it | its column's centre lies in the polygon or on its edge, and its y in the height range | common |
| `ellipsoid` | centre | sets the radius of each axis to the distance from the centre, never smaller than before | (dx/(rx+0.5))² + (dy/(ry+0.5))² + (dz/(rz+0.5))² ≤ 1 | common |
| `sphere` | centre | radius = distance to the point, rounded up | as ellipsoid with equal radii | common |
| `cyl` | centre, height of one block | x and z radii as for the ellipsoid; the height grows to include the point | the ellipse test on x and z, and y in the height range | common |
| `convex` (`hull`, `polyhedron`) | starts over with the first point | adds a point | it lies in the convex hull of all points or on its surface; points that span no body count as the point, line or area they span, one block thick without gaps | common |
| `fuzzy[=<mask>]` | selects all connected blocks of the clicked kind (or matching the mask), up to `max-volume` | adds the connected blocks of another click | it was reached | rare |

- The order of points is kept, because `//curve` and `//line` use it for `convex`.
- Where the edges of a `poly` cross, parts inside an even number of loops are outside.
- An incomplete selection (one corner, fewer than three points of a `poly`) is an error for region commands. For `ellipsoid`, `sphere` and `cyl` a centre alone is a complete region of radius 0.
- Points may lie above or below the world; edits skip those parts.

### 6.2 Commands

> **`//wand [-n]`** · `souledit.selection.wand` · core · player · no undo

Gives the selection wand (`wand.item`, default `wooden_axe`), with `-n` the navigation wand (`wand.navigation-item`, default `compass`). It goes to a free slot, first the hotbar, and is selected there; an inventory without space is an error. It also removes a tool or brush from that item and switches the wand on again. Any item of this kind works as a wand while the player holds `souledit.selection.wand` and has not bound another tool to it. Left click sets the first, right click the second position; the click itself does nothing else (no block breaks, no strip of logs). Both hands sending the same right click count once.

> **`//pos1 [coordinates]`**, **`//pos2 [coordinates]`** · `souledit.selection.pos` · core · any (console with coordinates) · no undo

Sets the first or second point to the coordinates or the player's block position. The answer shows the point and, once the region is complete, its volume. Setting the same point again says so and changes nothing.

> **`/toggleeditwand`** · `souledit.selection.wand.toggle` · rare · player · no undo

Switches the selection wand off for this player, so that the item works as usual, and on again. The message also names `/tool none`, which does the same for the held item.

> **`//pos [pos1] [pos2…] [-s <shape>]`** · `souledit.selection.pos` · rare · any (console with coordinates) · no undo

Sets several points at once, the first as first point, the others in order as second points. A point that is not given is the player's block position. `-s` switches the shape before.

> **`//hpos1`**, **`//hpos2`** · `souledit.selection.hpos` · core · player · no undo

As `//pos1` and `//pos2` with the target block. No block in range: error.

> **`//chunk [coordinates] [-s] [-c]`** · `souledit.selection.chunk` · common · any (console with coordinates) · no undo

Selects the chunk the player is in, as a cuboid 256 blocks high: the section from a multiple of 256 (…, -256, 0, 256, …) that contains the player's y. Coordinates `x,z` or `x,y,z` choose another chunk and section; with `-c` they count chunks and sections, so `-c x,1,z` selects y 256 to 511. `-s` grows the current selection to all chunks and sections it touches. `//expand vert` then gives the full height; `selection.chunk-full-height = true` (default off) lets `//chunk` select it at once.

> **`//sel [shape] [-d]`** (`/;`, `//desel`, `//deselect`) · `souledit.selection.sel` · core · any · no undo

Without a shape: clears the selection, keeps the shape. With one: switches and converts what can be converted (from any complete shape to its bounding box for `cuboid` and `extend`; from `cuboid` to the ellipsoid, cylinder or polygon that fills the box, its centre between two blocks where the box has an even size; otherwise empty). `-d` also makes it the player's default shape. An unknown shape lists all with one line each.

> **`//expand <amount> [reverse] [directions=me]`**, **`//expand vert`** · `souledit.selection.expand` · core · any (console with a direction) · no undo

Moves the side in that direction outwards by `amount`, and with `reverse` the opposite side by that much. `vert` selects the full height of the world. A second value that is not a number is read as direction. Negative amounts are errors that name `//contract`. By shape: `cuboid` and `extend` accept every direction (diagonals move two sides); `poly` only up and down; `cyl` up and down freely, sideways only when both opposite sides grow equally; `ellipsoid` and `sphere` only when opposite sides grow equally; `convex` and `fuzzy` not at all. What a shape cannot do is an error that says so. In `extend`, clicks go on from the new box.

> **`//contract <amount> [reverse] [directions=me]`** · `souledit.selection.contract` · core · any (console with a direction) · no undo

Shrinks: the side **opposite** to the direction moves in that direction, so `//contract 10 down` takes ten layers off the top. `reverse` moves the other side against it. A region never gets smaller than one block; shrinking further is an error and changes nothing. Shapes as for `//expand`.

> **`//shift <amount> [directions=me]`** · `souledit.selection.shift` · core · any (console with a direction) · no undo

Moves the selection without its blocks. Works for every shape but `fuzzy`; diagonals allowed.

> **`//outset <amount> [-h] [-v]`**, **`//inset <amount> [-h] [-v]`** · `souledit.selection.outset`, `souledit.selection.inset` · common · any · no undo

Grows or shrinks on all six sides, with `-h` only the four horizontal ones, with `-v` only up and down. Both flags together equal none. Rules of `//expand` and `//contract`.

> **`//trim [mask=#existing]`** · `souledit.selection.trim` · rare · world · no undo

Shrinks a box (`cuboid` or `extend`) to the smallest one that contains every matching block of it. No match: error, selection unchanged. Other shapes: error. If the selection has changed before the result is there, it stays as it is, and an error says so.

> **`//wer`** · `souledit.selection.allowed` · common · player · no undo

Selects the region at the player that a protection plugin lets them edit, as its box or polygon. SoulEdit asks each plugin that answers Soulshale's protection contract, the one that decides first before the others, for its placeholder `edit_region`; the first with a region counts. None: error, the selection stays.

> **`//size [-c]`** · `souledit.selection.size` · core · any · no undo

Shows the shape, its points, the size on each axis, the distance between the first two points and the number of blocks (counted exactly, not as a bounding box; estimated closely for an ellipsoid more than 1,000 blocks and a polygon more than 16,000 blocks wide, and for a `convex` whose bounding box touches more than 16,384 sections). `-c` shows size, origin offset, blocks, block entities and entities of the clipboard.

> **`//count <mask>`** · `souledit.selection.count` · common · world · no undo

Number and share of blocks in the selection that match, the share in percent with three digits.

> **`//distr [-c] [-d] [-m <mask>] [-p <page>]`** · `souledit.selection.distr` · common · world · no undo

Table of block kinds with number and percentage (three digits), most frequent first, then by name. `-d` separates states, `-c` counts the clipboard as it was copied, whatever way it is turned, `-m` only matching blocks; the percentages then refer to these. `-p` shows a page of the last result without counting again, other flags beside it change nothing; without a last result it is an error. The last result is kept until the next one or a restart.

> **`//drawsel [on|off]`** · `souledit.selection.draw` · common · player · no undo

Shows the outline of the selection to this player only, for every shape and size: cuboids as a frame, others as a grid of lines, `fuzzy` as the box around it, points marked. The outline is purely visual on that client, follows changes at once and is hidden beyond the view distance. Without argument it switches. Off until the player turns it on, unless `selection.draw-default = true`. Off also hides points. `[outline]` names the blocks it is made of and the width of its lines.

**With the client mod WorldEdit CUI** players see their selection drawn by it, in every shape and without `//drawsel`, unless `outline.client-mod = false`. The mod is told each change at once, also what `//trim` and `fuzzy` find later, and the selection of the other world after a change of world. `fuzzy` goes out as the box around it, and so does a `poly` or `convex` with more than 256 points, or a shape that an older version of the mod does not know. The mod takes whole numbers only, so an ellipsoid or a cylinder an even number of blocks wide shows one block too wide on one side. Clients without the mod are sent nothing.

Reading commands (`//count`, `//distr`, `//trim`) run off the tick, respect `max-volume`, and load chunks but never generate them; chunks that were never generated or cannot be loaded count as air and are named in the message. Edits that run at the same time are not waited for, except those of the same player. `//cancel` ends them.

### 6.3 For other plugins

Another plugin on the same server can read and set the selection of a player, without waiting. A selection is one line of text, its parts separated by one space:

| Text | Means |
|---|---|
| `cuboid <world> x,y,z x,y,z` | a box between two corners: those of `cuboid` in the order of the clicks, of `extend` the lowest and the highest |
| `poly2d <world> min-y max-y x,z x,z x,z ...` | a polygon with 3 to 4096 corners |
| `other <kind>` | a selection of another shape, by the name `//sel` has for it; it can only be read |
| nothing | nothing is selected, or something is still missing |

Worlds are named by their ids. Spaces, control characters and `%` in a name stand as in URLs (`%20`).

- **Reading:** the placeholder `souledit_selection` for the player answers with the selection in the world their commands work in, `souledit_world` with the id of the world chosen with `//world`, or with nothing. Both always answer while SoulEdit runs.
- **Setting:** the plugin event `souledit:select`. Its data is the UUID of the player, a space and the text of the selection; without a text the selection is cleared. SoulEdit sets it at once and marks the event as cancelled, which here means "done". It stays unmarked, and nothing changes, if the player is not in the game, the world is not loaded or the text is not one of those above. `max-points` does not count here. The player gets no message from SoulEdit; the outline follows.

**All kinds:** `selection.get` and `selection.set` of the interface read and set selections of every kind, and the event `souledit:selection` tells that one has changed. A `fuzzy` selection can only be read, without its blocks. The [reference](api.md#the-selection-of-a-player) says how.

**Patterns and masks of their own:** plugins can add them, and they work wherever ours do, except as `/tracemask`. They are typed as `#name[argument]`, or `#plugin:name[argument]` if one of ours or an earlier plugin has the short name.

**Brushes of their own:** `/brush <name> …`, see 11.1.

**Edits:** other plugins have SoulEdit fill, replace, paste, undo and redo, and load, copy and save clipboards, with the functions of the interface `souledit`. The [reference for authors](api.md) describes them, section 13 of the [architecture plan](architecture.md#13-the-interface-for-other-plugins) the reasons.

**The engine provides:** exact, fast "is this block inside" and "rows inside this chunk section" for each shape; reading any number of chunks off the tick; a client-only outline.

## 7. Region commands

All need a complete selection. Undo covers every one of them. The common edge cases apply.

> **`//set <pattern>`** · `souledit.region.set` · core · world · undo

Sets every block of the region.

> **`//replace [mask=#existing] <pattern>`** (`//re`, `//rep`) · `souledit.region.replace` · core · world · undo

Sets every block of the region that matches the mask. With one argument it is the pattern.

> **`//walls <pattern>`** · `souledit.region.walls` · core · world · undo

Sets every block of the region that has at least one horizontal neighbour outside it: the four sides of a cuboid, the mantle of a cylinder, without floor and ceiling.

> **`//faces <pattern>`** (`//outline`) · `souledit.region.faces` · core · world · undo

Sets the six sides of the selection's bounding box, also for other shapes.

> **`//overlay <pattern>`** · `souledit.region.overlay` · core · world · undo

In each column: finds the highest non-air block of the region and puts the pattern on top of it, if that place is air. The place may be one above the selection. A column whose block directly above the selection is not air, with the region full to the top, stays unchanged.

> **`//lay <pattern>`** · `souledit.region.lay` · rare · world · undo

As `//overlay`, but replaces that highest block instead of covering it.

> **`//center <pattern>`** (`//middle`) · `souledit.region.center` · common · world · undo

Sets the middle of the bounding box: one block per axis of odd length, two per axis of even length, so one to eight blocks.

> **`//naturalize`** · `souledit.region.naturalize` · common · world · undo

In each column, counted from the uppermost block of natural ground (by default the tags `#dirt`, `#grass_blocks` and `#base_stone_overworld`; `naturalize.ground` takes blocks and `#tags`): the first becomes `grass_block`, the next three `dirt`, all deeper ones `stone`. Other blocks (ores, planks, plants) stay and count as depth, without starting anew. `naturalize.top`, `soil`, `soil-depth` and `stone` choose other blocks and more or fewer layers. Water or solid blocks directly on top give `dirt` instead of `grass_block`.

> **`//smooth [iterations=1] [mask]`** · `souledit.region.smooth` · core · world · undo

Smooths terrain by height. For each column of the bounding box the height is that of the highest block matching the mask (default: solid blocks that are not logs or leaves). Each pass averages the heights with a 5×5 Gaussian kernel; at the edge the nearest column counts again. Afterwards each column is brought to its new height, rounded: its top layer (the surface block and up to three blocks below) moves along; a gap below is filled with the block that lay under it, a surplus is removed from below it. Blocks directly on top of the old surface (plants, snow) move along. Where ground gives way, the block that was above it (air or fluid) fills in. Columns without a match stay; for the average their height is the bottom of the selection. Next to chunks that are not loaded the ground counts as going on level. Heights never leave the selection.

> **`//snowsmooth [iterations=1] [-l <blocks=1>] [-m <mask>]`** · `souledit.region.snowsmooth` · rare · world · undo

As `//smooth`, but keeps the fraction of the height and shows it as snow layers (1 to 8) on top. `-l` full snow blocks lie below the layers, in place of the ground there. The default mask matches solid ground as `//smooth` does, and snow layers on such ground. Every column with ground gets at least one layer, except under water. Plants in the way of the snow go.

> **`//hollow [thickness=1] [pattern=air]`** · `souledit.region.hollow` · common · world · undo

Hollows out objects. Outside is everything reachable from the edge of the selection through blocks that do not stop movement. A solid block stays when its distance to the outside, in steps along the axes, is at most `thickness`; everything deeper becomes the pattern. So `thickness` is the number of layers of the shell that stays. Existing cavities inside are filled with the pattern too. 0 counts as 1.

> **`//line <pattern> [thickness=0] [-h]`** · `souledit.region.line` · common · world · undo

Straight line from the first to the second point of a cuboid, or through all points of a `convex` selection in order. Every block the line passes most closely is set, without gaps on the longest axis. Thickness is a radius around the line (0: one block). `-h` leaves only the shell of the tube, with closed ends. Other shapes: error.

> **`//curve <pattern> [thickness=0] [-h]`** · `souledit.region.curve` · common · world · undo

As `//line`, but as a smooth curve through all points in order (centripetal Catmull-Rom, starting and ending at the first and last point). Needs a `convex` selection with at least two points; two give a line.

> **`//move [count=1] [offset=me] [pattern=air] [-s] [-a] [-e] [-b] [-m <mask>]`** · `souledit.region.move` · core · world · undo

Moves the content of the region by `count` × `offset`. Source and target may overlap. Positions left behind get the pattern. `-s` moves the selection along, `-a` does not move air (the target keeps its blocks there), `-m` moves only matching blocks: the others stay where they are and count as air at the target, so with `-a` they change nothing there, `-e` takes entities along (not players), `-b` copies the biomes, those of the source stay. Block entities keep their data. The pattern after a direction: `//move 5 up stone`. `count` below 1 is an error. Protected positions stay as they are on both sides, so a protected chest is copied but not taken away. Entities keep their ids and what they carry. One that would end above or below the world stays, and a move without room for its blocks (section 8) changes nothing.

> **`//stack [count=1] [offset=me] [-s] [-a] [-e] [-b] [-r] [-m <mask>]`** · `souledit.region.stack` · core · world · undo

Repeats the region `count` times. One step is the size of the bounding box in that direction, so copies touch; with `-r` offsets are single blocks. With `x,y,z` each component multiplies its axis. Copies come from the original; where they overlap, the later wins. `-s` selects the last copy; other flags as for `//move`. `count` below 1 is an error.

> **`//regen [seed] [-b] [-c]`** · `souledit.region.regen` · common · world · undo

Restores the region as the world's generator makes it, with trees, ores and structures, using the world's seed or the given one (number or text). `-b` also restores biomes, `-c` puts the result into the clipboard and leaves the world alone. A text as seed stands for the same number as in the game. The chunks are generated apart from the world; the entities of the world stay as they are. With `-c` the entities that belong to structures come into the clipboard.

The generator works in squares of 16×16 chunks, one after another: 1.4 to 13 seconds each on a busy machine, for a small selection too, since single chunks cost ten times as much time per chunk. The squares lie on a fixed grid, so a chunk gives the same result whatever the selection. Another seed takes about a second longer to start. `chunks.regen-side` changes the size (1 to 32), `max-regen-chunks` limits the chunks of the selection. The server lets all plugins together generate only so much at once; while others are in the way the command waits, for about half a minute, and then says so.

The result is not always block for block the original chunk. Trees, ores and other features of neighbouring chunks reach into each other, and what the world has depends on the order in which its chunks were generated. Measured with Soulshale's default settings against untouched ground: none to 2 blocks in 1,000 in most places, up to 30 in 1,000 in a dark forest, nearly all of them trees, ores and patches of stone. In the Nether and the End next to none. If the generator has changed since, the terrain differs too. The help of the command says so.

Once the blocks are in the world, those react that the server lets react in a new chunk: springs flow, water and lava at openings too, and fences, walls and vines join. A plant that cannot stay breaks without leaving its item. Only blocks inside the region, and only where the edit changes them or a block beside them. What stands around the region keeps its shape, unless `//perf neighbors` is on. `//undo` takes back the edit, but not what has flowed or fallen since, and `//redo` lets nothing flow. Chests get new loot. In a world whose generator cannot work apart from it, or not with another seed, the command says so and changes nothing. Needs a Soulshale after 0.1.0-beta.39 (19.5).

> **`//deform [-r|-o|-c] [-l] <expression>`** · `souledit.region.deform` · common · world · undo

For every position the expression gets `x`, `y`, `z` and changes them to the place its block is fetched from: `y-=1` lifts everything by one block (with `-r`, `-o` or `-c`), `swap(x,y)` tips it over. Results are rounded to the nearest block. Sources outside the region are read from the world, those outside the world are air. `-l` fetches from the clipboard, mapped onto the region. Block entities come along; states are not rotated. Without a flag the coordinates run from -1 to 1 across the selection. Only one of `-r`, `-o` and `-c` can be given. With `-l` the same coordinates hold in the box of the clipboard: `-o` counts from where it was copied, `-r` in the world. A block for which the formula gives no number stays, as does one whose source is not loaded. Sources may lie far away, but in at most 65,536 chunks; otherwise an error, and nothing changes.

> **`//forest [type=oak] [density=5]`** · `souledit.region.forest` · common · world · undo

In each column of the region, with a chance of `density` percent (0 to 100, decimals allowed), a tree grows on the highest block that is ground for it. The ground lies inside the selection, trunk and crown may reach beyond it, and the same edit undoes them. Where a tree has no room or soil, nothing happens; the message gives the number of trees. Types in section 10.3.

> **`//flora [density=10]`** · `souledit.region.flora` · common · world · undo

As `//overlay` with a chance: short grass, ferns and the flowers of the tag `#small_flowers` on grass; cactus and dead bushes on sand; fungi, roots and nether sprouts on nylium. No wither roses (`plants.left-out`). A cactus only grows where it could stand.

> **`//fall [pattern=air] [-m]`** · `souledit.region.fall` · rare · world · undo

Lets every non-air block of the region drop in its column until it lies on something, keeping the order. Everything but air falls and carries what is above it, water and plants too; block entities keep their data. Places left empty get the pattern. With `-m` nothing falls out of the selection, otherwise blocks fall to the first ground below.

> **`//update [side effects=neighbors]`** · `souledit.region.update` · common · world · not undoable

Runs shape and neighbour updates for every block of the region: water flows, sand falls, fences and stairs connect, unsupported torches break and drop, redstone reacts. The region may be as large as for any edit, `max-changes` counts the updated blocks, and protected blocks and those right beside them get no updates. Global masks and the transform do not count: the command sets nothing by itself. `//undo` does not take back what the updates change, as for all indirect changes in the original, and the message says so.

> **`//fixlighting`** · `souledit.region.fixlighting` · rare · world · not undoable

Computes the light of every chunk in which the region has blocks anew from the blocks, over its whole height and whatever light it has: worlds from other programs can have wrong light, and it stays until a block changes nearby. The region may be as large as for any edit (`max-volume`). Chunks that are not loaded are loaded for it; those that were never generated are left out and counted. The chunks around keep their light, so select them too when it is wrong there. No block changes, so protection, masks, the transform and `max-changes` do not count, and there is nothing to undo. The server computes in the background and does not tell the end. So the message says only for how many chunks it was asked, and `//cancel` stops asking for more. As in FAWE there are no arguments.

> **`//revolve <count> [-r] [-e] [-b] [-m <mask>]`** · `souledit.region.revolve` · rare · world · undo

Repeats the region around the vertical axis through the placement position, `count` copies (1 to 360) at 360/(count+1) degrees, clockwise, with `-r` counter-clockwise. Copies turn as with `//rotate`: those at quarter turns are exact, the others take the nearest blocks. Air is not copied, so that copies which meet at the axis do not cut into each other; where they overlap, the later wins. `-m` copies only matching blocks; `-e` and `-b` as for `//move`.

**The engine provides:** the state of the world before the edit for neighbours and overlapping sources across chunk borders; column access from top to bottom over the full height (smooth, overlay, naturalize, fall); a flood fill over any number of sections (hollow); several passes on an intermediate result (smooth); block entities, entities and biomes in the same history entry; planned trees as a list of blocks; neighbour updates as a separate pass (`//update`); generation apart from the world (`//regen`).

## 8. Clipboard

A clipboard holds a cuboid of blocks with states, block entity data, optionally entities and biomes, its **origin** (the player's block position at the time of copying; for the console the lowest corner) and its place in the world. Positions of the box outside the copied shape hold "nothing" and are never pasted. Rotating and flipping is remembered and applied when pasting; it can be repeated without loss.

> **`//copy [-e] [-b] [-m <mask>]`** · `souledit.clipboard.copy` · core · world · no undo

Copies the region. `-e` also copies entities (never players), `-b` biomes. Blocks the mask does not match become air in the clipboard. The world is not changed.

> **`//cut [pattern=air] [-e] [-b] [-m <mask>]`** · `souledit.clipboard.cut` · core · world · undo

As `//copy`, then sets the copied positions to the pattern. With `-m` only matching blocks are removed. `-e` removes the copied entities, `-b` copies biomes and leaves the source's unchanged. `//undo` brings back the world; the clipboard stays.

> **`//paste [-a] [-e] [-b] [-n] [-o] [-s] [-v] [-m <mask>]`** · `souledit.clipboard.paste` · core · world · undo

Pastes so that the placement position takes the role of the origin. `-o` pastes at the original place instead (in the current world). `-a` leaves out air, `-m` pastes only matching blocks of the clipboard. `-e` and `-b` add entities and biomes, if the clipboard has them; if not, the message says so. `structure_void` is left out unless `-v` is given. `-s` selects the pasted box, `-n` only selects it and pastes nothing. Pasted entities get new ids; hanging ones (item frames, paintings) keep their block, rotated along.

> **`//place [-a] [-o] [-s]`** · `souledit.clipboard.place` · rare · world · undo

As `//paste`, but as the blocks were copied, without what `//rotate` and `//flip` have done.

> **`//lazycopy [-e] [-b] [-m <mask>]`**, **`//lazycut [-e] [-b] [-m <mask>]`** · `souledit.clipboard.copy`, `souledit.clipboard.cut` · rare · world · no undo, undo

As `//copy` and `//cut`, except that `-e` leaves the entities **out**. In FAWE they read the blocks only when they are pasted, which saves time there. Here the copy is taken at once, so a later change of the world does not change it.

> **`//rotate <y> [x=0] [z=0]`** · `souledit.clipboard.rotate` · core · any · no undo

Turns the clipboard around its origin, clockwise seen from above, from east, from south. First around the vertical axis, then around x, then around z. Any number of degrees, also with a point; several turns add up, so four times 45 is exactly 180. Block states turn along (facing, axis, sign rotation, rails, connections, shape of stairs); for turns around x or z, states that have no such direction keep their value. Entities and biomes turn too.

Multiples of 90 are exact. At any other angle every block of the turned box takes the block that lies nearest to it, so there are no gaps. Edges get steps, thin walls become uneven, and here and there a single block comes twice or not at all. Blocks face the nearest quarter turn, signs, banners and heads the nearest sixteenth; entities turn exactly, item frames and paintings go to the nearest block and quarter. The data of a chest or sign goes to one block only: where it would come twice, the second has none, and a block with items in it becomes air there. The clipboard itself keeps all blocks, so turning on or back loses nothing. `max-volume` counts the box around the turned box, and `/schem save` writes the blocks as they would be pasted.

> **`//flip [direction=me]`** (`//mirror`) · `souledit.clipboard.flip` · core · any (console with a direction) · no undo

Mirrors through the origin across the plane at right angles to the direction; states mirror too (hinges, stair shapes, chest halves). Diagonals: error.

> **`/clearclipboard`** · `souledit.clipboard.clear` · common · any · no undo

Empties the clipboard and frees its memory and file.

Without a clipboard, `//paste`, `//rotate` and `//flip` are errors. The clipboard has the limits `max-clipboard`, `max-entities` and `max-block-entities`; too large a volume is refused before the copy starts, too many entities or block entities end it. Copies made while an earlier edit runs wait for it. `//paste`, `//rotate` and `//flip` can be typed at once after a copy; if the copy does not come to its end, the old clipboard is back and nothing is pasted.

**Several clipboards:** `/schem loadall` (9) fills up to `max-clipboards` at once. Each `//paste`, each `//place` and each click of `/brush clipboard` then takes one of them at random and says which. `//rotate` and `//flip` turn all of them. What needs one certain clipboard (`#clipboard` as pattern, mask or image, `//deform -l`, `/schem save`, `/schem move`, `//size -c`, `//distr -c`, `/brush sweep`) takes the first in the order of their names and says so. `//copy`, `//cut` and `/schem load` replace them all.

**Memory and disk:** the clipboards of all players share `clipboard.memory-mb` (64 MB, WASM 16). What does not fit there lies on disk, up to `clipboard.max-file-mb` for each clipboard (1024, WASM 256); beyond that the copy stops and the old one stays. The same holds for the blocks of `//move`, `//stack` and `//revolve`; then nothing changes. A few seconds after a copy the clipboard of a player or the console is on disk as a whole, so it is there again after a relog or restart, turned as it was. A clipboard too large for that lasts until its player leaves, and the server's log says so.

**Entities** come with everything they carry and with those that ride them. Their positions, views, motion, the walls that paintings and item frames hang on and the posts of leashes turn and move along. Pasted ones get new ids. If a clipboard has more than `max-entities`, a paste leaves all of them out and says so. **Biomes** are pasted for every position of the copied shape, also where `-a` or `-m` leave out the block.

**The engine provides:** block states with a rotation and mirror rule for each property; block entity data that carries no position; entities relative to the origin; a clipboard larger than memory (in sections, on disk).

## 9. Schematics

Files lie in `plugins/souledit/schematics/` (`schematics.folder`), with `schematics.per-player = true` in a folder per player, named by the UUID. Whoever has `souledit.schematic.others` reaches the folders of others with their UUID before the name; the console sees the whole folder. Names may contain up to seven subfolders and every character but control characters and `< > : " \ | ? *`; names with spaces stand in quotes. `..`, absolute paths, spaces at the ends, a dot at the end and names reserved by an operating system are errors, and so are links on the way to a file unless `schematics.allow-symlinks = true`. Without the format's extension it is added, so that only schematics can be reached. Reading and writing runs off the tick, one file per player at a time. `/schem` is also called `/schematic`.

A file belongs to the player who has saved it; `owners.json` in the same folder keeps that. Replacing, moving or deleting files of others, also those an admin has put there, needs `souledit.schematic.overwrite`. In their own folder everything belongs to the player. `max-schematics` and `max-schematic-mb` count the files a player has saved.

| Format | Read | Write | Extension |
|---|---|---|---|
| `sponge.3` | yes | default | `.schem` |
| `sponge.2` | yes | yes, for older programs | `.schem` |
| `sponge.1` | yes | no | `.schem` |
| `structure` (structure blocks) | yes | yes | `.nbt` |
| `litematic` (client mod Litematica) | yes | no | `.litematic` |
| `legacy`, also `mcedit`, `mce` and `schematic` (numbers, before 1.13) | yes | no | `.schematic` |

> **`/schem load <name> [format]`** · `souledit.schematic.load` · core · any · no undo

Loads a file as the clipboard. The format is recognised from the content, not the extension. For `load` and `save` the format may also stand in front of the name, as FAWE documents it. Unknown blocks become air, and the message lists up to ten of them. Data that does not match the file's own sizes, is damaged or exceeds the limits (also after unpacking) is an error and the old clipboard stays. The origin and the original place come from the file if it names them, otherwise the lowest corner. The clipboard is replaced once the whole file is read; until then commands mean the old one. Entities come along; more than `max-entities` are left out, which the message says.

**Files of older versions of the game** are upgraded while they are read: block states, block entities, entities and biomes. A file of Sponge version 1 does not name its version and counts as 1.13.2; one of an older version of the game, or a structure without a version, is refused; `.schematic` files are described below. A chest, sign or entity the server cannot upgrade, because it is damaged or too large (2 MiB), is left out, and the message says how many: the block stays, without its data. A block or biome nobody knows is treated as in a new file. The upgrade runs beside the tick on the threads that compute edits, behind the edits. Many full chests take a while (50,000 about 25 s on one thread): the progress is shown like that of an edit, and `//cancel` ends loading and saving. Settings: `schematics.load-older` (true), `schematics.upgrade-workers` (0: as many as there are) and `schematics.upgrade-memory-mb` (200), the memory all upgrades may take at the same time.

**Files from before Minecraft 1.13** (`.schematic`) have numbers for blocks and do not name their version. They are only read, after the [public description](https://minecraft.wiki/w/Schematic_file_format) of the format:

- NBT packed with gzip. `Width`, `Height` and `Length` are the size, `Blocks` has the lower 8 bits of each number and `Data` the data value, first along x, then z, then y. `AddBlocks` (two blocks per byte, the first in the high half) or `Add` (one per byte) have the higher bits. `WEOrigin` and `WEOffset` with `X`, `Y` and `Z` are the original place and the place it is pasted at, `TileEntities` and `Entities` the data of blocks and the entities. Everything else is left out, also the `Biomes` of MCEdit-Unified, whose form is described nowhere. `Materials` other than `Alpha` (Classic, Pocket) have other numbers and are refused.
- All numbers are read as those of 1.12.2, the last version that wrote such files; it knows all older ones. A number no version had, which only mods used, is an unknown block: it becomes air, and the message lists the number.
- What a number means can depend on the data of the block and on the block above or below: the colour of beds and banners, skulls, flower pots, note blocks, doors, tall plants, snow on grass. So the server upgrades the blocks as whole chunks: the box is cut along the borders of chunks into stacks of 16 × 16 blocks, up to 256 high. A door or a plant that such a cut divides, at a height that is a multiple of 256, or that the box itself divides, stays as its half alone tells: closed or open and so on may be wrong. In a file from a world of that time no cut lies within the box, since it was 256 high.
- **Joined blocks:** these versions did not store how blocks join those beside them, and the server cannot know it from a chunk. Fences, gates in walls, panes, walls, stairs around a corner, redstone, tripwire, vines, stems and chorus plants come as if they stood alone, inside of a chunk as well as at its borders. The updates of the game join them: with `//perf neighbors on` while pasting, or by `//update` afterwards. The message says so. SoulEdit works out itself, also across the borders of chunks, what these updates do not repair: how far leaves are from a log, since those too far away decay, and the two halves of large chests. Leaves whose log is not in the file decay, as they do when their log is cut down, unless they were placed by hand.
- **Contents and entities** of files from 1.9 on are upgraded, each block and entity by the version its type tells: up to 1.10 types were names like `EnderChest`, which count as 1.9, since 1.11 they are ids like `minecraft:ender_chest`, which count as 1.12.2. Two items of 1.11 suffer from that, since nothing in the file tells 1.11 from 1.12: a red bed in a chest becomes white, and the totem of 1.11.0, which had another id, is missing.
- **Signs and flower pots from before 1.8** need no server: SoulEdit makes the plain text of signs that of 1.8, unless every line already is, and tells the server what a pot holds by the number of the item, or up to 1.6 by the data value of the block.
- **What is older than 1.9 is left out,** since Soulshale does not upgrade it: data with items that are numbers, potions and spawn eggs told apart by their damage, equipment, health, riders, spawners or paintings as they were stored before 1.9. Such a chest, sign or entity is left out as a whole, and the message counts it, as it does what is broken or has a type nobody knows. The rest of such a file looks the same as in 1.9 and comes along, and so do its blocks, also colours, skulls, flowers in pots and notes. A server without `soulshale.data` 1.12 takes data from 1.12 on only; there everything with the old names is left out and counted.
- The blocks need as much of `upgrade-memory-mb` as they have, 10 MB for a stack that is full. With less memory they are upgraded one after the other, never left out. If the server refuses a stack because it would take too much memory, or for another reason, nothing is loaded, and the message says why.

**Files of Litematica** are only read. Neither original loads or writes them; FAWE only says in its error what such a file is. The format has no specification, so SoulEdit relies on what the author of the mod [answers in public](https://github.com/maruohon/litematica/issues/53) and on the documentation of two other readers, [Litemapy](https://litemapy.readthedocs.io/en/latest/litematics.html) and [mc-structure](https://github.com/Redstone-Circuit-Communication/mc-structure), not on anybody's source:

- NBT packed with gzip. `MinecraftDataVersion` is the version of the game; `Regions` holds the regions by name, each with `Position`, `Size`, `BlockStatePalette`, `BlockStates` and, if there are any, `TileEntities` and `Entities`. Everything else (`Metadata`, the lists of pending ticks) is left out.
- A region reaches from `Position` over `Size` blocks, towards smaller coordinates where the size is below zero; -1 is the same as 1. The positions are counted from the origin of the whole, which is where SoulEdit pastes the file. The place in the world is not in the file.
- Blocks are numbers of the palette, from the lowest corner of the region on, first along x, then z, then y, each with as many bits as the palette needs, at least 2. The lowest bits of a long come first, and a number may begin in one long and end in the next. More longs than needed are ignored, too few are an error.
- Data of blocks is counted from the lowest corner of its region. Entities are counted from `Position`. If one would stand outside its region then and inside counted from the lowest corner, that is meant, since the descriptions leave room for both.
- Where regions overlap, the later one in the file counts, but its number 0, which is always air, removes nothing. What lies between regions is left alone when pasting, as in a structure.
- A file may have 1,024 regions, whose palettes name fewer than 65,536 blocks together. The box around all regions counts for `max-clipboard`, and so do the blocks of all regions together.

> **`/schem loadall <file|folder> [-r]`** · `souledit.schematic.load` · rare · any · no undo

Makes all schematics of the folder, without its subfolders, the clipboards of the player (8); `-r` turns each paste by a random quarter turn. More than `max-clipboards` are an error. Files that cannot be loaded are left out and named; if none can, the old clipboard stays. The blocks of the first one are read at once, those of the others when a paste takes them. If a file has changed or is gone by then, nothing is pasted, the message says so, and that clipboard is gone.

Instead of a file `load` and `loadall` take a web address, section 9.1. There is one schematic behind an address, so `loadall` makes that the only clipboard, and `-r` turns each paste.

> **`/schem unload [name] [-p <page>]`** · `souledit.clipboard.clear` · rare · any · no undo

Takes one of several clipboards out. Without a name it lists them, and a click takes one out; a single clipboard is cleared.

> **`/schem clear`** · `souledit.clipboard.clear` · rare · any · no undo

The same as `/clearclipboard`.

> **`/schem save <name> [format=sponge.3] [-f]`** · `souledit.schematic.save` · core · any · no undo

Saves the clipboard with its rotation applied. An existing file is an error unless `-f` is given, which needs `souledit.schematic.overwrite` for files of others. Written to a temporary file first, so that no half file remains. A `//copy` that still waits or runs is saved once it is over. Blocks outside the copied shape are `structure_void` in the Sponge formats and missing in structures; a structure keeps no origin, so it is pasted from its lowest corner, and no biomes, which the message says. Entities go into the file if the clipboard has them.

> **`/schem list [folder|filter|mine|global] [-d] [-n] [-p <page>] [-f <format>]`** (`all`, `ls`, `show`) · `souledit.schematic.list` · core · any · no undo

Names, sizes and formats, folders first, by name; `-d` oldest first, `-n` newest first. A text that is no folder lists all files, also in subfolders, with it in their name. The format is that of the extension. `mine` lists what the player has saved, wherever it lies now, `global` all files with those in subfolders; a folder with such a name is meant with a slash behind it. `-f` leaves only files with the extension of a format. FAWE's documentation describes `show` like `list`, so it is another name of it. A click on a line fills in the load command.

> **`/schem delete <name|*>`** (`d`) · `souledit.schematic.delete` · common · any · not undoable

Deletes the file and names it. `*` deletes all files the player has saved, wherever they lie, after `//confirm` with their number; `confirm.delete-schematics = false` switches that off. Files of others stay, whatever permission the player has.

> **`/schem formats`** (`listformats`, `f`) · `souledit.schematic.formats` · common · any · no undo

Lists the formats of the table above with their names and what each keeps (entities, biomes).

> **`/schem move <folder>`** · `souledit.schematic.move` · rare · any · not undoable

Moves the file the clipboard was loaded from to another subfolder, `.` being the outermost one. Never overwrites. A clipboard that does not come from a file: error.

> **`/schem share [name] [destination] [format=sponge.3]`** · `souledit.schematic.share` · rare · any · no undo

Sends the clipboard with its rotation applied as a file to one of the places of `web.destinations` and shows the link that place answers with. Without a name the file is called after the player, with the milliseconds since 1970; of a name with folders only the last part counts. Without a destination the first one by name counts. A `//copy` that still waits or runs is sent once it is over. Nothing goes to a place the operator has not named, and none is there by default.

> **`/download [format=sponge.3]`** · `souledit.clipboard.download` · rare · any · no undo

The same as `/schem share` without a name, for whoever knows it from FAWE.

**The engine provides:** upgrading block states, block entities, entities and biomes of older data versions; states as text, since numeric ids are only valid for one run of the server.

### 9.1 Files from the web

Decided on 2026-12-24: yes, but only from servers the operator names, off by default, and only in the native build. The WASM build says that it cannot, and has none of the code.

**Where an address stands for a file:** `/schem load`, `/schem loadall`, `/brush populateschematic`, the pattern `#fullcopy` (3.3), `//image` and the image of `/brush heightmap`, `height`, `flatten`, `cliff` and `stencil`. It needs `souledit.web` besides the permission of the command. What comes is read like a file a player has put on the server, with the same limits, and is not kept. Without `souledit.nbt` everything that could run commands stays out: blocks lose their data, entities do not come along, and the player is told how many. The whole data is searched for commands, clicks that are not known to be harmless, and signs with `allow_op_features`, however deep they are, instead of a list of kinds; only the blocks that work without a command in their data (structure, jigsaw and test blocks) are listed. WorldEdit loads such files as they are; the difference is there because strangers write them.

**Which addresses:**
- Only `https`, with a certificate that is valid for the name. `web.certificates` names more authorities than the system knows.
- The full name of a server, which `web.allowed-hosts` has to contain. A name means only itself. `*.example.com` means all names below `example.com`, at any depth, but not `example.com` itself; there is no `*.com`. Numbers in place of a name, user names, and characters that programs read in different ways are errors.
- Port 443, unless the operator names another: `example.com:8443` means that port and no other.
- The name has to lead to public addresses only. If any is private, local, link-local, shared, multicast or reserved, as IPv4, IPv6 or IPv4 written as IPv6, the server is not asked. The connection goes to one of the addresses that were looked at; the name is not resolved again.
- Up to five redirects are followed, to the same server and port only, each checked like the first address.

**How far:**
- `web.max-file-mb` (50) on the way and `web.max-unpacked-mb` (1,024) once unpacked, whatever the server says of the size. Images have `brush.max-image-size` instead of the second one.
- `web.timeout-seconds` (60) for everything together.
- One command or brush per player at a time, as with files on the disk, and `web.max-transfers` (4) for all players. More are refused, not queued. A file that is loaded counts until it is read, one that is shared from when it is sent. All images together take at most 128 MB while they are read; a larger one is read alone.
- `//cancel` ends it. While a name is being resolved that can take up to 10 seconds.
- The file loses its name on the disk before the first byte arrives, so that nothing stays, whatever happens. `temp/web` is emptied with each start all the same.

**What players are told:** that a server cannot be reached, but not why; the address its name leads to and the error stand in the log. Errors of the certificate, numbers of HTTP, a file that is too large and too slow are told.

**Sharing** goes through the same checks, without redirects, and to any name in `web.destinations`, which does not have to be in `web.allowed-hosts`. The [protocol](for-operators.md#sharing-builds) is our own and small: one request with the file, one answer with the link. The answer has to be an `https` address, since players click on it; anything else is an error.

## 10. Generation

Shapes stand at the placement position and need no selection, except `//generate` and `//generatebiome`. Undo covers all. The common edge cases apply.

### 10.1 Shapes

> **`//sphere <pattern> <radii> [-h] [-r]`**, **`//hsphere <pattern> <radii> [-r]`** · `souledit.generation.sphere` · core · world · undo

Filled or hollow (`//hsphere`, `-h`) sphere or ellipsoid around the placement position; test as for the ellipsoid selection. Hollow: the blocks of the shape with at least one of six neighbours outside it. `-r` lifts it by the vertical radius, so that its lowest block is at the placement position.

> **`//cyl <pattern> <radii> [height=1] [-h]`**, **`//hcyl <pattern> <radii> [height=1]`** · `souledit.generation.cylinder` · core · world · undo

Cylinder from the placement position upwards, a negative height goes downwards; 0 is an error. Height 1 gives a disc. Hollow means only the mantle, open above and below.

> **`//cone <pattern> <radii> [height=1] [-h] [thickness=1]`** · `souledit.generation.cone` · rare · world · undo

Cone with its base at the placement position and its radius shrinking evenly to a tip: it would be 0 one layer above the last one. Hollow keeps the blocks up to `thickness` steps away from the outside, open below. A negative height points down.

> **`//pyramid <pattern> <size> [-h]`**, **`//hpyramid <pattern> <size>`** · `souledit.generation.pyramid` · common · world · undo

Pyramid of `size` layers; the lowest has a side of 2 × size - 1, each further one is two shorter. Hollow keeps the four slopes, without a floor.

> **`//generate [-h] [-r|-o|-c] <pattern> <expression>`** (`//gen`, `//g`) · `souledit.generation.shape` · common · world · undo

Tests every block of the selection with the expression (`x`, `y`, `z` after section 5.5) and sets the pattern where the result is above 0. `-h` keeps only blocks with a neighbour outside the shape (the edge of the selection does not count as outside). The variables `type` and `data` start with the old number of the pattern's block or -1; where the expression changes them (also through `query`) they choose the block by its old number, elsewhere, and for numbers without a block, the pattern counts.

> **`//generatebiome [-h] [-r|-o|-c] <biome> <expression>`** (`//genbiome`, `//gb`) · `souledit.generation.biome` · rare · world · undo

As `//generate`, but sets the biome; evaluated once per block, at its centre.

### 10.2 Nature

> **`/forestgen [size=10] [type=oak] [density=5]`** · `souledit.generation.forest` · common · world · undo

As `//forest` in a square of `size` blocks to each side of the placement position, looking for ground up to ten blocks above and below it.

> **`/pumpkins [size=10]`** · `souledit.generation.pumpkins` · rare · world · undo

Pumpkin patches in such a square: at about 2 % of the columns with grass, a patch of a few pumpkins with random faces, some of them carved, with leaves around. They replace air, short grass and ferns. `plants.pumpkin-density` is that share, `plants.height` how far above and below the position it looks for ground, also for `/forestgen`.

> **`//ore <mask> <pattern> <size> <frequency> <rarity> <minY> <maxY>`** · `souledit.generation.ore` · rare · world · undo

Veins in the selection: per chunk `frequency` attempts, each with a chance of `rarity` percent, of about `size` blocks between the heights, only in blocks that match the mask. `size` and `frequency` go up to 1,000.

> **`//ores`** · `souledit.generation.ore` · rare · world · undo

`//ore` for the usual ores in stone and deepslate with a table from the configuration (`ores`): a name and the arguments of `//ore` for each kind of vein.

> **`//image <image> [randomize=true] [complexity=100] [size]`** · `souledit.generation.image` · rare · world · undo

Lays a PNG file from the folder of the brush images (section 11) flat on the ground, one block a pixel, its middle at the placement position and its upper edge to the north. Each pixel gets a block by the block colours of section 3.3: with `randomize` one of the three nearest at random, otherwise always the nearest, and none more uneven than `complexity`, as with `#lighten`. `size` is `width,height` in blocks: where the image has more pixels a block gets their mean, where it has fewer they repeat. Pixels that cover less than half leave the block. The file is read in the background, and the edit takes its place among the others when that is done. The volume counts for the limits as with any edit and is checked before memory is taken for the image. Without the operator's table the answer says that the image would look much better with one. Images from the web: section 9.1.

> **`//caves [size=8] [frequency=40] [rarity=7] [minY=8] [maxY=127] [systems=1] [system rarity=25] [pocket rarity=0] [pocket min=0] [pocket max=3]`** · `souledit.generation.caves` · rare · world · undo

Digs caves into the selection: they become air.

- **How many:** they start in one of `rarity` chunks, there up to `frequency`, mostly far fewer, and more of them deep down than high up.
- **What they are:** `system rarity` percent are `systems` rooms with two to four tunnels each. Of the others `pocket rarity` percent are pockets, groups of `pocket min` to `pocket max` short tunnels, and the rest a single winding tunnel. Long tunnels can have a side branch.
- **How large:** nothing of a cave lies more than `size` chunks from the chunk it starts in. `size` goes up to 16, `frequency` up to 200, `systems` and the pockets up to 16, and after 256 tunnels no further cave starts in a chunk.
- **Where:** all caves keep to the heights and end at the selection. Those that start outside lead into it.
- **What stays:** water, lava, waterlogged blocks and all blocks next to one of them, so that nothing runs out, and what `caves.keep` lists, by default bedrock. `//gmask` leaves out more.

The numbers are those of the documentation, the shapes our own. All ten are settings of `[defaults]`.

> **`//feature <feature>`** · `souledit.generation.feature` · rare · world · undo

Places a feature of the game or a data pack (e.g. `amethyst_geode`) at the placement position, with its block entities and entities. The server plans it on a copy of the chunks around, and what it leaves to flow or join does so as after `//regen`. The name is that of the configured feature, as in the original, so the placement rules of the game (how many, how high, in which biome) do not count: it stands where you are. No room: error, nothing changed.

> **`//structure <structure>`** · `souledit.generation.structure` · rare · world · undo

Generates a structure (e.g. a village) at the placement position. It snaps to the chunk grid: a structure starts in the chunk of the placement position, so x and z are exact to 16 blocks only. Its height follows the terrain of the generator, not the blocks that are there; on terrain changed by hand it can float or lie buried. Vanilla's `/place structure` does the same. A structure that cannot start in this chunk, or that reaches further than 9 chunks around it or over more than 400 chunks: error, nothing changed. Its entities count for `max-entities`, its chests for `max-block-entities`; the server refuses hostile ones on peaceful. `/locate` does not find it. In a world with a plugin's generator only if that one allows it; otherwise the command says so.

### 10.3 Tree types

`oak`, `bigoak`, `swamp`, `birch`, `tallbirch`, `spruce` (`redwood`), `pine`, `tallspruce` (`tallredwood`), `megaspruce` (`megaredwood`), `jungle`, `smalljungle`, `junglebush`, `acacia`, `darkoak`, `paleoak`, `cherry`, `mangrove`, `tallmangrove`, `azalea`, `redmushroom`, `brownmushroom`, `crimson`, `warped`, `chorus`; `randspruce`, `randbirch` and `random` choose per tree. Besides these, every tree-like feature of the server or its data packs by its id.

**The engine provides:** the shape tests of the selections, without a selection; planned trees as block lists computed before writing, so that masks, limits and undo cover them; soil checks against the state before the edit; three by three chunks around each tree.

## 11. Brushes

### 11.1 How brushes work

- `/brush <type> …` (`/br`) binds a brush to the kind of item in the main hand (any state, any name). The empty hand and blocks used for building with `brush.allow-blocks = false` are errors. A new binding replaces the old one. Bindings belong to the player, not to the item: others holding the same item have none. They outlast a restart; what a brush took over from the player when it was bound (the selection, the clipboard, the blocks of `hand`, `offhand`, `slot5` and `pos1`) does not: after a restart, what is there at the click counts. `/material`, `/size`, `/mask` and `/tracemask` take over only what their own text names. The wands cannot become brushes.
- **Right click** (block or air) finds the target and applies the brush. **Left click** runs the brush's second action, where the entry names one, otherwise nothing; with a separate brush on left click (`/secondary`) it applies that one. The click itself never breaks, places or uses anything.
- The **target** is the first block in the view direction that the trace mask matches, up to `range`. No hit within `range`: if the player has set a range themselves, the point at that distance, otherwise the message that no block is in sight.
- One click is one edit and one history entry. While a click is still computed, further clicks wait (up to 10, then they are dropped).
- The permission is checked again at every click. Losing it makes the brush do nothing, with a message.
- Clicks within one tick count once (some clients send both the click on the block and in the air).
- Brush edits have no result message; errors appear in the action bar.
- **Preview:** with `/visualize 2` the player alone sees which blocks the next right click would change, as glass, with the same random choices, limits and protection; blocks at their own body are left out. After every click, change of the brush, selection or target it is made out anew, and nothing is left when the item is put away. It shows only the target block for brushes that run commands or change entities, for a click with which `/brush copypaste` copies, and while the trial would fail; the frame around the change if that has more than `brush.preview-blocks` blocks. With `#fullcopy` it shows all blocks of the builds the click would place, or the frame around them. How often it looks and which block it shows is set by `brush.preview-ticks` and `brush.preview-block`.
- **Brushes of other plugins:** `/brush <name> <pattern> [radius] <arguments>`, without the pattern if the brush takes none, or `/brush <plugin>:<name> …` if one of ours or an earlier plugin has the short name. One permission, `souledit.brush.plugin`, holds for all. They behave as ours in everything on this page, `/primary`, `/savebrush` and `/visualize` included; the brush's own radius is always allowed. The plugin says what a click does, in the background, so the change comes a tick or two later. Until it has answered, another click with such a brush is dropped with a message. What the plugin answers wrongly changes nothing and is told. If the plugin is gone, the brush stays bound, says so at a click and works again when it is back.
- **Off hand:** `-h` binds and changes the brush on the item there (11.2). It works with right clicks, since the game knows no left click of that hand, and only while the main hand holds nothing that has a click of its own: no bound brush or tool, no wand, no block to place. Sneaking, limits and the history are the same as with the main hand. The game asks for both hands at a click; one click stays one edit.

### 11.2 Settings of the held brush

All need a held item with a brush, otherwise error. `player`, `no undo`. Each also works behind `/brush` (`/br target`, `/br scroll`, `/br primary` …). With **`-h`** each of them, up to `/scroll` in the table, and `/brush none` mean the item in the off hand; with `/primary` and `/secondary` the flag stands before the brush (`/primary -h sphere stone`), because behind it belongs to the brush.

| Command | Default | Permission | Meaning | Priority |
|---|---|---|---|---|
| `/mask [mask]` | none | `souledit.brush.options.mask` | Only changes matching blocks. Without argument: removes it. | core |
| `/material <pattern>` (`/mat`) | from the brush | `souledit.brush.options.material` | Pattern of the brush; error for brushes without one. | core |
| `/size <radius>` | from the brush | `souledit.brush.options.size` | 0 to `max-brush-radius`. | core |
| `/range [blocks]` | 300 | `souledit.brush.options.range` | 1 to `trace.max-range`. Without argument: default. | common |
| `/tracemask [mask]` (`/targetmask`) | `#existing` | `souledit.brush.options.tracemask` | What the view stops at; `#solid` looks through water and grass. | common |
| `/smask [mask]` | none | `souledit.brush.options.mask` | Source mask: which blocks the brush may place. | rare |
| `/transform [transform]` | none | `souledit.brush.options.transform` | Where and how the brush places its blocks (25). Without argument: removes it. | rare |
| `/target [0-3]` | 0 | `souledit.brush.options.target` | 0: the target block. 1: a point straight ahead whose distance follows the pitch of the view, up to `range`. 2: the same, the distance follows the player's height above the ground. 3: the free place at the hit side. Without argument: the next one. | rare |
| `/targetoffset [blocks]` | 0 | `souledit.brush.options.targetoffset` | Moves the target up by so many blocks, with a negative number down. Without argument: 0. | rare |
| `/primary [brush …]`, `/secondary [brush …]` | | `souledit.brush.options.primary`, `souledit.brush.options.secondary` and that of the brush | Brush for right click, for left click, each with settings of its own. `/size`, `/mask` and the like are about the one bound or chosen last; without a brush these commands only choose. | rare |
| `/scroll <size\|range\|target\|visual\|pattern …\|mask …\|clipboard <file\|folder>\|none>` | `none` | `souledit.brush.options.scroll` | Turning the mouse wheel by one slot changes the value instead of the slot, or goes to the next of the named patterns or masks. With `clipboard` it goes through the schematics of a folder (at most `brush.max-schematics`), which `/brush clipboard` and `/brush copypaste` then paste; the name stands above the hotbar. A brush in the off hand gets the wheel under the same rule as clicks (11.1). | rare |
| `/visualize [0-2]` (`/vis`) | the next one | `souledit.brush.visualize` | 0: nothing. 1: shows a block at the target. 2: shows which blocks the next click would change (11.1). Without argument: the next one. | rare |
| `/savebrush <name> [-f] [-g]`, `/loadbrush <name>`, `/deletebrush <name> [-g]`, `//listbrush [mine\|global\|part] [-d] [-n] [-p <page>]` | | `souledit.brush.preset` | Stores the brushes of both buttons with their settings, binds them again, forgets them, lists them. `savebrush` never overwrites without `-f`. A player has at most `brush.max-saved` (50) of them, kept as long as the bindings. `-g` with `souledit.brush.preset.global` saves and forgets them for everybody, at most `brush.max-shared` (200), kept for good; `/loadbrush` takes the player's own first. The list goes by name, with `-d` oldest first, with `-n` newest first. | rare |

`/brush none` (`/brush unbind`) · `souledit.brush.none` removes the brush of the held item; without one, a message.

### 11.3 Shapes

Where a brush takes a `<shape>`: `sphere`, `cylinder` (`cyl`, height 1 + 2 × radius) or `cuboid` (`cube`), centred on the target, with `radius`. Density is a percentage, 0 to 100.

### 11.4 Types

All are `player` and `undo`. The permission is `souledit.brush.<name>`, with the first name in the table.

| Brush | Arguments | Effect | Priority |
|---|---|---|---|
| `sphere` (`s`) | `<pattern> [radius=2] [-h] [-f]` | Sphere as `//sphere` around the target. `-h` hollow, `-f` lets its blocks fall onto the ground: each comes to rest on the highest solid block below it or on the one that fell before. | core |
| `cylinder` (`cyl`, `c`) | `<pattern> [radius=2] [height=1] [-h]` | As `//cyl`, from the target upwards, with a negative height downwards. `-h` only the wall. The height counts as brush size too. | core |
| `set` | `<shape> [radius=5] <pattern>` | Fills the shape. | common |
| `clipboard` (`copy`) | `[-a] [-e] [-b] [-o] [-v] [-r] [-m <mask>]` | Pastes the clipboard as it was when binding, of several one at random (8), centred on the target and standing on it; `-o` relative to its origin instead; `-r` random quarter turn per click. Other flags as `//paste`. No size setting; half of the longest side counts as its radius for `max-brush-radius`. After a restart it pastes what is in the clipboard at the click. | core |
| `smooth` | `[radius=2] [iterations=4] [mask] [-n]` | `//smooth` in a cube around the target. `-n` takes only blocks of natural ground into account, `brush.natural-blocks`, so that buildings stay. | core |
| `snowsmooth` | `[radius=2] [iterations=4] [-l <blocks=1>] [-m <mask>]` | `//snowsmooth` in a cube. | rare |
| `gravity` (`grav`) | `[radius=5] [-h <height>]` | Lets blocks fall as `//fall`, from target + radius down to target - radius; `-h` takes that height above and below instead. | common |
| `extinguish` (`ex`) | `[radius=5]` | Removes fire in the sphere. | common |
| `butcher` (`kill`) | `[radius=5]`, flags of `/butcher` | `/butcher` in a cylinder over the full height. | common |
| `forest` | `<shape> [radius=5] [density=20] <type>` | Trees on the ground in the shape. | common |
| `biome` | `<shape> [radius=5] <biome> [-c]` | Sets the biome, `-c` over the full height. | common |
| `raise`, `lower` | `<shape> [radius=5]` | Moves all blocks of the shape up or down by one. The lowest or highest layer takes the blocks from right outside; chests and the like come from there without their contents, because they also stay where they were. | common |
| `deform` | `[-r] [-o] <shape> [radius=5] [expression=y-=1]` | `//deform` in the shape; by default the origin is the target, one unit per block. | rare |
| `erode`, `dilate` | `[radius=5]` | Wears terrain away, or lets it grow: `morph` with (2, 1, 5, 1), or (5, 1, 2, 1). | common |
| `morph` | `[radius=5] [minErode=3] [erodePasses=1] [minDilate=3] [dilatePasses=1]` | Erosion: a solid block with at least `minErode` of six non-solid neighbours becomes the most frequent of them. Dilation: a non-solid block with at least `minDilate` solid neighbours becomes the most frequent of them. Ties go to the lower state id. Each pass reads the result of the one before. | common |
| `snow` | `<shape> [radius=5] [-s]` | `/snow` in the shape, `-s` stacks layers. | rare |
| `splatter` (`splat`) | `<pattern> [radius=5] [decay=1]` | Blots on surface blocks around the target, thinner towards the edge; a higher `decay` (0 to 10) thins faster. With four or more arguments the form of FAWE, `<pattern> <radius> <seeds> <recursion> [solid=true]`: `seeds` blots (1 to 1,000) at random places, each grown `recursion` steps (0 to 100) along the surface; `solid` gives each blot one choice of the pattern. | common |
| `scatter` | `<pattern> [radius=5] [points=5] [distance=1] [-o]` | Sets single surface blocks at random, at least `distance` apart; `-o` puts them on top. | common |
| `paint`, `apply` | `<shape> [radius=5] [density=100] <set <pattern>\|forest <type>>`, `density` only with `paint` | `paint` applies the action to exposed blocks only, `apply` to every block. | rare |
| `heightmap` | `<image\|#clipboard> [radius=5] [intensity=5] [-e] [-f] [-r]` | Raises terrain by the brightness of a grey image, scaled to the brush. `-e` lowers, `-f` counts from the clicked block, so that only what is lower is raised, `-r` varies the height a little at random. | rare |
| `height` | `[radius=5] [yscale=1] [image\|#clipboard] [rotation=0] [-l] [-r] [-s]` | Raises a hill, without an image a round one; a negative `yscale` lowers. `-l` shows fractions of the height with layers of snow, `-r` turns the image at random per click, `-s` leaves out the smoothing that follows. | rare |
| `flatten`, `cliff` | `[radius=5] [image\|#clipboard] [rotation=0] [yscale=1] [-r] [-l] [-s]` | Pulls the surface to the target's height, with soft (`flatten`) or steep (`cliff`) edges. An image says how strongly at each place; the flags are those of `height`. | rare |
| `stencil` | `<pattern> [radius=5] [image\|#clipboard] [rotation=360] [yscale=1] [-w] [-r]` | Paints the surface where the image is bright; brightness times `yscale` is the chance, `-w` only full white, `-r` turns it at random per click. Without an image a round spot that fades out. | rare |
| `surface` | `<pattern> [radius=5]` | Replaces the exposed blocks in the sphere. | common |
| `layer` | `<radius> <pattern,pattern,…>` | Replaces the surface by layers: first choice on top, then downwards. | rare |
| `blendball` | `[radius=5] [difference=1] [-a] [-m <mask>]` | Each block becomes the most frequent among its 26 neighbours, if that leads by `difference`; `-a` only compares air with non-air. | common |
| `recursive` | `<pattern> [radius=5]` | Replaces blocks connected to the target within the radius: those of its kind, or those the brush's mask names. | rare |
| `line` | `<pattern> [radius=0] [-h] [-s] [-f]` | First click sets the start, second draws `//line`. `-s` goes on from there, `-f` keeps the height of the start. | common |
| `spline` | `<pattern> [radius=0] [-h] [-o]` | Each click adds a point; clicking the last again draws the curve of `//curve`. A click while sneaking forgets the points, here and with `line`. `-o` joins outlines instead of points, see below. | common |
| `surfacespline` (`sspl`) | `<pattern> [radius=0] [tension=0] [bias=0] [continuity=0] [quality=10]` | As `spline`, each point of the curve moved to the ground below or above it. The three numbers shape the curve, `quality` says how finely it is drawn. | rare |
| `catenary` | `<pattern> [slack=1.2] [radius=0] [-h] [-s]` | Hanging rope between two clicks, `slack` times as long as the distance. At least 1. | rare |
| `sweep` | `[copies=-1]` | Points as `spline`; pastes the clipboard along the curve, turned to its direction in quarter turns; -1 without gaps, otherwise evenly spaced copies. | rare |
| `copypaste` | `[depth=5] [-r] [-a]` | Left click copies the connected object at the target (up to `depth` steps through other blocks), right click pastes it. `-r` random quarter turn, `-a` turns it with the player. Looks at most `brush.copy-reach` (32) blocks from the click. | rare |
| `populateschematic` (`populateschem`, `popschem`) | `<mask> <schematic\|folder> [radius=30] [points=5] [-r]` | Pastes random schematics of the folder at random points of the surface that match the mask. At most `brush.max-schematics` (100) of a folder are read. | rare |
| `circle` | `<pattern> [radius=5]` | Disc at right angles to the view. | rare |
| `rock` | `<pattern> [radius=10] [roundness=100] [frequency=30] [amplitude=50] [-h]` | Sphere dented by noise, `-h` hollow. | rare |
| `shatter` | `<pattern> [radius=10] [count=10]` | Cracks along the borders between `count` random points on the surface. | rare |
| `pull` | `[radius=5]` | Moves the surface towards the player, strongest in the middle. | rare |
| `command` (`cmd`) | `<radius> <command;command…>` | Runs the commands as the player at the target. `{x}`, `{y}` and `{z}` are its place, `{world}` its world, `{size}` the radius. Before that the selection becomes the cube of that radius around the target, and stays so. | rare |
| `scattercommand` (`scattercmd`, `scmd`) | `<radius> <points> [command radius=1] <command;command…>` | The same at random points of the surface within the radius, at least the command radius apart. | rare |
| `feature` | `<shape> [radius=5] [density=5] <feature>` | `//feature` on the ground in the shape: `density` percent of the columns get one, each on what the ones before left. | rare |

**Images** are PNG files in `plugins/souledit/heightmaps/`; the settings `brush.image-folder` and `brush.max-image-size` (4096 pixels a side) change that. `#clipboard` takes the heights of what the player has copied. Images and schematics are read when the brush is bound, away from the tick; a click before that is refused with a message. An image or a schematic may also be a web address (9.1); a brush asks for it when it is bound, also through `/loadbrush`, and once more with the first click after a restart, each time with the permission and the servers that hold then.

**Commands of a brush** run with the player's own rights, so everything the player may not type fails here too. One click runs at most `brush.max-commands` (100). Commands of SoulEdit are edits of their own, each with its history entry; what other commands do has no undo. In the WASM build other commands need the capability `commands.run`, which only an operator grants: `/wasm grant souledit commands.run`. Without it a click says so. There a command of SoulEdit inside one of the server, such as `execute run /set stone`, does nothing.

**`/brush spline -o`** takes whole outlines: each click takes the blocks of the same kind connected to the clicked one, also over edges and corners, and a click on any block of the last outline joins all of them in the order they were clicked with a smooth hull, whose middle follows the curve of `//curve`.

- An outline is a simple line or a loop, one block thick, or a single block. One that branches is an error that names the place, as is one that reaches farther than `brush.outline-reach` (128) blocks from the click or has more than 16,384 blocks. It does not count then, and the others stay.
- Loops give a tube without gaps, open where it begins and ends. Lines alone give a sheet, a line between loops a flat piece of the tube, a single block a tip. In which direction the outlines run and where they begin does not matter: each is turned so that the hull is not twisted.
- `radius` makes the wall thicker, `-h` leaves only the outer layer of a thick one. At most as many outlines as points; the size counts before anything is computed.

Sneaking and clicking resets a brush that remembers something: the points of `line`, `spline`, `surfacespline`, `catenary` and `sweep`, the object of `copypaste`.

**The engine provides:** small edits (up to about 30,000 blocks) that are computed and shown within one or two ticks, past the queue of large edits of others; view tracing over 300 blocks through loaded chunks only (an unloaded chunk ends the view); clicks on blocks and in the air, cancellable.

## 12. Tools and super pickaxe

### 12.1 Tools

Bound as brushes (11.1), to the kind of item in the hand. All `player`; those that change blocks `undo`.

| Command | Permission | Right click | Left click | Priority |
|---|---|---|---|---|
| `/tool selwand` | `souledit.tool.selwand` | second position | first position | common |
| `/tool navwand` | `souledit.tool.navwand` | `/thru` | `/jumpto` | common |
| `/tool farwand` | `souledit.tool.farwand` | second position at the target block | first position there | common |
| `/tool tree [type=oak]` | `souledit.tool.tree` | grows a tree on the block; no room or soil: message | nothing | common |
| `/tool repl <pattern>` | `souledit.tool.repl` | replaces the block with the pattern | takes the clicked block, with its states, as the pattern | common |
| `/tool cycler` | `souledit.tool.cycler` | next value of the chosen state | next state of the block; names it and its value | common |
| `/tool floodfill <pattern> <range>` (`flood`) | `souledit.tool.floodfill` | replaces connected blocks of the same kind within the range (six directions) | nothing | common |
| `/tool deltree` | `souledit.tool.deltree` | removes the connected logs, leaves and huge mushroom blocks (26 directions, at most 10,000), if none of them touches the ground; otherwise message | nothing | common |
| `/tool stacker [range=10] [mask=#air]` | `souledit.tool.stacker` | repeats the block away from the clicked side as far as the mask matches | nothing | rare |
| `/tool lrbuild <left> <right>` | `souledit.tool.lrbuild` | puts its pattern at the free side of the target, or removes the target if the pattern is air | the same with the left pattern | rare |
| `/tool info` | `souledit.tool.info` | block with states, position, light here and above, biome, block entity (with `souledit.nbt` its data) | nothing | common |
| `/tool inspect [-p <page>]` (`//inspect`) | `souledit.tool.inspect` | tells which edits have changed the block | the same for the free place at the clicked side | rare |
| `/tool none` (`unbind`) | none | removes the binding; for the wand items until the next `//wand` or `/tool selwand` | | core |

Two commands tell about the block one looks at without a tool, up to `trace.max-range` away:

> **`//nbtinfo`** · `souledit.tool.info` with `souledit.nbt` · rare · player · no undo

The data of its block entity in colours, as far as `tools.info-max-length` allows. A click copies all of it, unless it has more than 32,000 bytes, which the client would not take. Without `souledit.nbt` it shows nothing of the data and names the permission.

> **`//getlighting`** · `souledit.tool.info` · rare · player · no undo

The light where the player stands, in the target block and above it, from the sky and from blocks.

`tree`, `repl`, `cycler`, `floodfill`, `deltree`, `stacker`, `info` and `inspect` work within normal reach; `farwand`, `lrbuild` and brushes from afar. `tools.cycler-blocks` may name the blocks the cycler works on (default: empty, all); `souledit.tool.cycler.any` lifts that. The ranges of `floodfill` and `stacker` are radii for the limits (2.9). `deltree` looks at most 64 blocks away in each direction; a tree beyond that or beyond 10,000 blocks stays, with a message (`tools.deltree-range`, `tools.deltree-max-blocks`). The right to a tool is asked at every click.

`/tool inspect` lists the edits whose blocks are in a history and that are not undone, the newest first, `tools.inspect-lines` (10) a page: age, player, the block before and after, the command. Where only the biome was changed it names this. `/tool inspect -p 2` shows the next page about the same block, and so does a click on the last line. A click on an edit fills in the `//frb` (17) for its player and a time that reaches it, with the radius `tools.inspect-radius` (10). It only knows what SoulEdit has changed; what players change by hand is the job of a logging plugin.

One click does one thing, the first that applies: the bound tool or brush, the selection wand, the navigation wand, the super pickaxe.

**Bare names:** `/selwand`, `/navwand`, `/farwand`, `/tree`, `/repl`, `/cycler`, `/floodfill` (`/flood`), `/deltree`, `/lrbuild`, `/info` and `/none` do the same as `/tool …`, with the same arguments and permissions. On by default, `commands.familiar-names = false` switches them off (section 2.1). WorldEdit still documents them but advises `/tool`, because they collide easily; our help names `/tool` too.

### 12.2 Super pickaxe

> **`//`** `[on|off]` (`/,`) · `souledit.superpickaxe` · rare · player · no undo

Switches the super pickaxe: while on, a left click with any pickaxe breaks the block at once. Off after a relog.

> **`/superpickaxe single`**, **`area <range>`**, **`recursive <range>`** (`/sp`, `/pickaxe`, `recur`) · `souledit.superpickaxe`, `souledit.superpickaxe.area`, `souledit.superpickaxe.recursive` · rare · player · undo

Chooses what breaks: the block; all blocks of the same kind within the range; only the connected ones among them. Also switches it on. `range` up to `superpickaxe.max-range` (5). `superpickaxe.drops` (for `single`) and `superpickaxe.drops-many` (for the other two), both on by default, drop the items; undo brings the blocks back but does not take the items away. What drops depends on the pickaxe in the hand, the game rule `block_drops` counts, and containers drop their contents; a chest whose loot nobody has rolled yet drops without it. Many items of one kind lie in one place. `area` breaks within a cube, `recursive` within a ball. Bedrock only with `souledit.superpickaxe.bedrock`.

## 13. Utility

These work around the placement position and need no selection. The common edge cases apply; radii obey `max-radius`. For commands that follow connected blocks (`//fill`, `//fillr`, `//drain`, `/fixwater`, `/fixlava`), `max-volume` counts the blocks they reach; at the limit they stop, and the message says so.

> **`//fill <pattern> <radius> [depth=1] [direction=down]`** · `souledit.utility.fill` · common · world · undo

Fills a hole: starting at the placement position, spreads through air in its layer within the radius, and from each block reached goes straight in the direction until something other than air or `depth` layers. The start itself must be air, otherwise message. The first layer lies across the direction: level for `up` and `down`, upright for the others.

> **`//fillr <pattern> <radius> [depth]`** · `souledit.utility.fillr` · common · world · undo

As `//fill`, but also spreads sideways in deeper layers, so overhangs are filled too. Never above the start. The radius counts sideways, in every layer the same. Without `depth` as many layers as the radius.

> **`//drain <radius> [-w]`** · `souledit.utility.drain` · core · world · undo

Removes water and lava connected to the placement position (fluid at the position or up to one block around it), within a ball. Bubble columns count as water. Plants that only live in water (kelp, seagrass) stay and stop the spread; `/removenear` takes them away first. `-w` also takes the water out of waterlogged blocks and spreads through them. No fluid there: message.

> **`/fixwater <radius>`**, **`/fixlava <radius>`** · `souledit.utility.fixwater`, `souledit.utility.fixlava` · common · world · undo

Turns every flowing block of the connected fluid into a source, at the height of the placement position and below, within a ball. It starts as `//drain`; no such fluid there: message.

> **`/removeabove [size=1] [height]`**, **`/removebelow [size=1] [height]`** · `souledit.utility.removeabove`, `souledit.utility.removebelow` · common · world · undo

Removes blocks in a square column with `size - 1` blocks to each side of the placement position, from it upwards or downwards (including its layer for `removeabove`, from the layer below for `removebelow`), up to `height` layers, by default to the end of the world.

> **`/removenear <mask> [radius=50]`** · `souledit.utility.removenear` · common · world · undo

Sets matching blocks in the cube around the position to air. The cube has `radius - 1` blocks to each side, so its edge is 2 × `radius` - 1.

> **`/replacenear <radius> [mask=#existing] <pattern>`** · `souledit.utility.replacenear` · common · world · undo

`//replace` in that cube.

> **`/snow [radius=10] [height=radius] [-s]`** · `souledit.utility.snow` · common · world · undo

In a cylinder that reaches `height` blocks up and down, on the uppermost block of each column, if it can carry snow: one layer. Still water there becomes ice. Uppermost means that only air lies above it in the cylinder and right above that; a roof higher up does not count. Snow stays on blocks with a full upper face, not on ice. `-s` adds a layer where snow already lies, up to eight, then a snow block. Grass blocks below become snowy.

> **`/thaw [radius=10] [height=radius]`** · `souledit.utility.thaw` · common · world · undo

The reverse, in the same cylinder: removes snow layers on the surface, ice becomes water. Grass blocks below lose their snow.

> **`/green [radius=10] [height=radius] [-f]`** · `souledit.utility.green` · common · world · undo

In the same cylinder: dirt with air, a layer of snow or another non-solid block above it, seen from the top, becomes `grass_block`; `-f` also coarse dirt. Not below water or lava, where grass would die.

> **`/extinguish [radius=40]`** (`/ex`, `/ext`) · `souledit.utility.extinguish` · common · world · undo

Removes fire and soul fire in the cube of `/removenear`.

> **`/butcher [radius=-1] [-p] [-n] [-g] [-a] [-b] [-w] [-t] [-f] [-r]`** · `souledit.utility.butcher` · common · world · undo

Removes hostile mobs in a cylinder over the full height; with the radius -1 in all loaded chunks of the world. `butcher.default-radius` sets the default. More with flags: `-p` tamed animals, `-n` villagers and wandering traders, `-g` golems, `-a` animals, `-b` ambient mobs (bats), `-w` water creatures, `-t` also mobs with a name tag, `-r` armour stands; `-f` equals `-pngabt`. No drops, no death effects. Players stay, and so do NPCs that a plugin has spawned (nobody can take them away), and mobs a protection plugin does not let the player damage (2.6.9); the message gives the number of the latter. Something that carries a rider which is not meant stays as well. Undo restores the mobs with their data.

For a player whose `max-radius` is limited, no radius and -1 mean that radius instead of all loaded chunks. A larger one is an error. `butcher.max-radius` (default -1, none) does the same for everybody, operators included, and also holds for `/brush butcher`.

> **`/remove <type> <radius>`** (`/rem`, `/rement`) · `souledit.utility.remove` · common · world · undo

Removes entities other than mobs: `items`, `xp`, `arrows` (all projectiles), `boats`, `minecarts`, `tnt`, `fallingblocks`, `paintings`, `itemframes`, `armorstands`, `endcrystals`, `displays`, `all`. The singular works too, and `drops`, `orbs` and `projectiles`. Radius as `/butcher`, -1 for all loaded chunks. What stays there, stays here too: a boat with a cow in it is not removed. Item frames and chest minecarts go with their content, without drops.

> **`//calc <expression>`** (`//calculate`, `//eval`, `//evaluate`, `//solve`) · `souledit.utility.calc` · common · any · no undo

Shows the result of an expression, off the tick, with up to 12 significant digits, whole numbers in full; from 10^15 on and below 0.000001 with an exponent. World functions are errors here.

> **`//help [-s] [-p <page>] [command]`** · `souledit.help` · core · any · no undo

Lists the commands the sender may use, or shows usage, arguments and flags of one; `-s` lists its subcommands. Generated from the command definitions, so that it cannot be out of date.

**The engine provides:** flood fills limited by distance; the top block of a column under a mask; entities by type and area over loaded chunks, their removal with saved data and their restoring with the same data.

## 14. Biomes

Biomes are stored per block, as the server keeps them since Minecraft 26.4. An edit changes exactly the blocks of the region; the message gives their number.

> **`//setbiome <biome> [-p]`** · `souledit.biome.set` · common · world · undo

Sets the biome of the selection, with `-p` of the block the player is in. Players see it at once, without joining again. The mask, if one is set, is asked for each block.

> **`//replacebiome <from> <biome> [-p]`** · `souledit.biome.replace` · common · world · undo

The same, only where the mask `from` matches. Biomes may stand in it without `$`: `plains`, a tag `#is_forest`, or several with commas. Everything else is read as a mask.

> **`/biomeinfo [-t] [-p]`** · `souledit.biome.info` · common · any · no undo

The biomes in the selection with their shares, the largest first; `-t` the biome at the target block, `-p` at the player. It is counted off the tick, after the running edits of the session, and never generates chunks.

> **`/biomelist [filter] [-p <page>]`** (`/biomels`) · `souledit.biome.list` · common · any · no undo

All biomes of the server, those of data packs included.

**The engine provides:** biomes per block in the same pass and history entry as blocks; sending changed biomes to players.

## 15. Chunks

> **`/chunkinfo`** · `souledit.chunk.info` · rare · player · no undo

Chunk coordinates, region file without its ending (`r.0.-1`), load state, block entities, entities, and time players spent in it.

> **`/listchunks [-p <page>]`** · `souledit.chunk.list` · rare · any · no undo

The chunks the selection touches, each with its region file as in `/chunkinfo`; at most 1,048,576.

> **`/delchunks [-o <time>]`** · `souledit.chunk.delete` · rare · world · not undoable, but see `/restorechunks`

Deletes the chunks the selection touches, whatever is in them, so that the server generates them anew when somebody goes there. It happens at once, one region file after another, beside the ticks.

- **It asks for `//confirm`** with the number of chunks, and says what brings them back and what is not looked after. `confirm.delete-chunks = false` switches that off.
- **`-o 30d`** takes only chunks that were not saved for so long; `w`, `d`, `h`, `m` and `s` can be combined, such as `1w3d`. The time is the one the world has run since: what a server was switched off for does not count, so rather too few chunks go.
- **What stays** is told with its number for each reason: a player is there or near (the view distance and two chunks); something keeps the chunk loaded, such as `/forceload`, a portal or a plugin; an edit runs or waits there; whoever asks may not edit all of its blocks (2.6); it is near the spawn of the world, also one that a plugin has set (`chunks.keep-spawn`, 2 chunks; in the End the exit portal, which does not come back) or near beds and places where players have died or left the game (`chunks.keep-homes`, off); it was saved too recently for `-o`; it was saved meanwhile, also at a second try; it cannot be read; it was never generated.
- **Edits keep out:** while a region is being deleted, new edits of its chunks wait. They find the new chunks.
- **It ends early** if less than `chunks.min-free-mb` (1,024) are free on the disk, if the world goes, and with `//cancel` of whoever began it. The remaining chunks stay. Only one deletion runs at a time on the server.
- **Limits:** `max-delete-chunks` (2.9), and 1,048,576 chunks for everybody.
- **Not possible** in worlds whose chunks a plugin generates: the command says so and changes nothing. The same holds for the WASM build without the capabilities `trim.delete` and `trim.manage`, and with `chunks.keep-homes` switched on for both builds as long as the server cannot read the files of some players, whose homes nobody knows then.

> **`/restorechunks [number=1]`** · `souledit.chunk.restore` · rare · world · not undoable

Brings back the chunks of the last deletion in this world, or of an earlier one with its number counted backwards, whoever has made it. Our own addition. Soulshale keeps deleted chunks in an undo store; `chunks.restore-days` (14) and `chunks.restore-mb` (4,096) say for how long and how much of it.

- **Chunks that exist again stay as they are** and are told with their number: somebody has been there and may have built. `/delchunks` takes them away first, and then `/restorechunks 2` brings the old ones back.
- **Each chunk comes back once.** Whoever asks has to be allowed to edit all of the chunks, or nothing comes back.

## 16. Navigation

All `player`, `no undo` (except the block `/up` and `/ceil` place, which is an edit of its own). A free place is two blocks high, also for sneaking or small players, without blocks that stop movement, and never in lava or fire. The place right above the highest block of the world is one too. Teleports keep the view direction and end a ride. The search only looks into loaded chunks.

> **`/unstuck`** (`/!`) · `souledit.navigation.unstuck` · core

If the player is inside a block, lava or fire: moves to the next free place above. Not stuck: message, no move.

> **`/ascend [levels=1]`** (`/asc`), **`/descend [levels=1]`** (`/desc`) · `souledit.navigation.ascend`, `souledit.navigation.descend` · common

Goes up or down by floors: to the next free place with solid ground in the same column. What the feet are in, such as a slab, is no floor above. The message tells the number of floors; fewer than asked: as far as possible. None: message.

> **`/ceil [clearance=0] [-f] [-g]`** · `souledit.navigation.ceil` · common

Goes directly below the ceiling above, leaving `clearance` free blocks over the head. Holds the player with a glass block below the feet (`-g`), or by flight (`-f`), if they may fly, otherwise with glass too; without a flag as `navigation.hold` says (`glass`, or `flight`). With both flags it is glass. Where the player can stand anyway, neither is needed. No ceiling, or too little room below it: message.

> **`/up <distance> [-f] [-g]`** · `souledit.navigation.up` · common

Goes straight up, at most to right above the highest block of the world, then holds the player as `/ceil`. A block in the way before that: message, no move. The glass is only placed in air and is one history entry. The player goes once it is there; if it may not be placed (protection, limits), they stay where they are and are told why.

> **`/thru`** · `souledit.navigation.thru` · common

Goes through the wall in view to the first free place behind it, through at most `navigation.max-wall` (6) blocks; the wall may begin as far away. Keeps the height, or uses the nearest ground within two blocks below (`navigation.max-drop`). Nothing in the way or too thick: message.

> **`/jumpto [world,x,y,z]`** (`/j`) · `souledit.navigation.jumpto` · common

Goes on top of the target block, or of the wall it belongs to, at the first free place above. Nothing in sight: message. With coordinates it goes exactly there instead.

With the navigation wand, left click is `/jumpto` within `wand.navigation-range` (100) blocks and right click `/thru`, each with its own permission `souledit.navigation.jumpto.wand` and `souledit.navigation.thru.wand`.

## 17. History

History holds for each edit: time, command, world, box, the old and new content of every changed position (state, block entity, biome), and entities added and removed. It lies on disk, compressed, with block states as text, and outlives restarts.

History belongs to the identity of a world (its UUID), not to its name. A new world under an old name counts for the edits of the old one as a world that is not loaded: `//undo` and `//redo` say so and change nothing, `//frb`, `/tool inspect`, `/restorechunks` and the rule for deleted chunks do not know them. Once the old world is there again they do, also under another name. Two loaded worlds never share a history: if the identity is open under its old name, the second one begins empty. Edits from before this rule belong to the worlds that are there at the first start.

> **`/undo [times=1] [player]`** · `souledit.history.undo`, for others `souledit.history.undo.others` · core · any · no undo

Takes back the last edits, newest first. Each position gets its content from before the edit, also if something else changed it since. Entities the edit created disappear, removed ones return. Masks and limits do not apply; missing chunks are loaded. Protected areas apply as to every other edit: positions that whoever runs the command may not edit now are left out, together with entities there, and the message gives their number. The edit still counts as taken back (2.6). Fewer edits than asked: all there are, with the number. `times` is at most 10,000; all of them have one result message, and the first error ends them. Edits in other worlds are undone there; while that world is not loaded, the command says so and changes nothing. An undo can be cancelled and continued with a further `//undo`. Chunks that were deleted after the edit (15) are left out with their number, since the edit is no longer in them; so does `//redo`. Once `/restorechunks` has brought them back, they count again.

> **`/redo [times=1] [player]`** · `souledit.history.redo`, `souledit.history.redo.others` · core · any · no undo

Repeats edits taken back, with exactly the same content and the same rule for protected areas. Where something else had changed the edit's blocks before they were taken back, it brings back what the undo replaced, so that a chest filled in the meantime keeps its items. The next edit of the player ends the possibility.

> **`/clearhistory [player]`** · `souledit.history.clear`, `souledit.history.clear.others` · common · any · not undoable

Deletes the history, on disk too. Waits for running edits.

With a player's name, all three wait among the edits of that player, who has to be online.

> **`//history [player] [-p <page>]`** · `souledit.history.list`, `souledit.history.list.others` · rare · any · no undo

Lists the edits that can be undone, the newest first: number, command, age, blocks, size on disk. A click on one puts the `//undo` that goes back to before it into the chat field. Our own addition.

> **`//frb [history] <player|*|#console> <radius> <time>`** · `souledit.history.rollback` · rare · any · undo

Takes back what a player, who need not be online, or anybody with `*`, has changed with SoulEdit within the cube of `/removenear` around the placement position in the last `time` (`3d4h`; `s`, `m`, `h`, `d`, `w`, `y`). The player is a name the server knows, or a UUID. Only blocks that still are as those edits have left them; what somebody has changed since, by hand or with an edit, stays, and the message gives the number. Where edits of that player lie on top of each other, all of them are taken back. Edits that were undone do not count, and chunks that were deleted after an edit are left out as for `//undo`. Entities stay as they are.

It is an edit of whoever types it: protected areas and `max-radius` count, `//undo` takes it back, and it can be cancelled. As with `//undo`, masks and `max-changes` do not. It waits until all edits ordered before it are over that touch the area, and edits ordered after it wait for it. It reaches as far as the histories do (`max-history-days`, `max-history-mb`); nothing of `//fast` and `/clearhistory` is there. An edit whose history is damaged stays, with its number in the message. If the edits in the area need more than 64 MiB of memory, some million changed chunks, it does nothing and asks for a smaller radius or a shorter time.

**`//frb #import`** reads the list of all edits anew from the files, for an operator who has changed something in the folder by hand. Otherwise nobody needs it: a list that is lost or from before this command is read by the first question. Which of several edits came last that ran at the same time in the same place is then no longer known; the one ordered last counts.

If the disk is full or the entry would exceed `max-history-mb`, the edit is refused or stops, instead of going on without history; `//fast on` is the deliberate way to work without it.

> **`/souledit takeback <world>`** · `souledit.takeback` · rare · any · no undo

Gives a loaded world the history of the one that had its name before it, and that one the history of this world; typed again, it changes that back. For a world that has lost its identity in a move or a backup. The console names it when another world comes under a known name. Our own addition.

**The engine provides:** old content read directly before each chunk is written, on the owner of the world, so that nothing that happened since is lost; writing the entry before the world; replacing block entity data as a whole, not merging it.

## 18. General and session

> **`/gmask [mask]`** · `souledit.global-mask` · core · any · no undo

Mask for all edits of this session (not for undo and redo): commands, brushes, tools and the super pickaxe, on top of their own masks. An edit takes the mask that is set when it is ordered, a brush the one at the click. Without argument: removes it. Kept with the session; `//limits` shows it. The mask is read again for each edit: `%` chooses other blocks each time, distances count from the placement position. What it takes from the player when it is set (the selection for `#region`, the clipboard, the blocks of `hand`, `offhand`, `slot5` and `pos1`) does not outlast a restart, as with brushes (11.1): after that, what is there at the edit counts. If the mask cannot be used then, the edit is refused with the reason.

> **`/gsmask [mask]`** · `souledit.global-mask` · rare · any · no undo

The same as source mask: which blocks edits may place. Details in section 4.4.

> **`//gtransform [transform]`** · `souledit.global-transform` · rare · any · no undo

A transform (25) for all edits of this session, kept and read as the masks above. Without argument: removes it.

> **`/toggleplace`** · `souledit.placement` · common · player · no undo

Switches the placement position between the player and the first position.

> **`/placement <player|pos1|here|min|max|center|world> [count=1] [offset]`** · `souledit.placement` · rare · any · no undo

Chooses the placement position: the player, the first position, the place where the command is typed, a corner or the centre of the selection, or 0,0,0; optionally moved by `count` × `offset`.

> **`//fast [on|off]`** · `souledit.fast` · common · any · no undo

On: edits write no history. They are faster and cannot be undone; every result message says so. This is FAWE's meaning. With `fast.mode = "side-effects"` it has WorldEdit's instead: history stays, and all side effects of `//perf` are off while it is on. Without argument it switches. Off after a relog.

> **`//wea [on|off]`** · `souledit.bypass.regions.switch` · common · player · no undo

Switches whether protected areas hold up one's edits, with commands, brushes, tools, undo and redo. Without argument it switches. It begins as `souledit.bypass.regions` says, so whoever has that can also try how it is without. A protection plugin can still let the player pass by a permission of its own. After a relog it is as the permission says again.

> **`//perf [-h] [side effect] [on|off]`** · `souledit.perf` · common · any · no undo

Shows or switches side effects, `-h` shows them as a clickable box. `neighbors` (default from `side-effects.neighbors`, off) lets the blocks around the edits react, as `//update` does:

- Once all blocks and entities of an edit are there, every block it has changed and the six around each take their shape from their neighbours, in all chunks, and then the changed ones tell their neighbours. So no block reacts to one that the edit still has to replace.
- Blocks right beside a protected one are written but get no updates, since these could change the protected one. What the updates set off further on is not held back, as when somebody places a block by hand: a row of fences connects on into the protected area, and water flows there.
- An observer beside a changed block pulses even if it looks elsewhere: Soulshale updates a block from all sides at once.
- The history knows what the edit has replaced, not what the updates set off: water that has flowed, sand that has fallen, a torch that broke, a fence next to the edit that has connected. `//undo` leaves that, and `//perf` says so when it is on.
- `//undo`, `//redo` and `//frb` run no updates: they bring back exactly what was there, and an update could break it again.
- An edit that is cancelled or fails runs none, or no more. `//update` catches up on it.
- Edits of other plugins run none.

> **`//limit [blocks|-1]`** · `souledit.limit` · common · any · no undo

Own change limit, at most the one of the groups. Without argument: back to that.

> **`//limits [player]`** · `souledit.limits` · common · any · no undo

Shows the groups and all limits that hold, those of another player in the game with `souledit.limits.others`. An addition of ours: with several groups nobody could tell otherwise what counts.

> **`//cancel`** · `souledit.cancel` · core · any · no undo

Section 2.7. With `souledit.cancel.others`, `//cancel <player>`.

> **`//confirm`** · `souledit.confirm` · common · any · no undo

Runs the command that waits for confirmation, for 30 seconds (`confirm.seconds`). Waiting are `/delchunks` and, if `confirm.blocks` is set (default 0, off), edits that cover more blocks than that.

> **`//world [world]`** · `souledit.world` · common · any · no undo

World in which commands work, instead of the player's own. Commands that need the body (view, click) then are errors. Without argument: back.

> **`/searchitem [-b] [-i] [-p <page>] <text>`** (`//search`, `//l`) · `souledit.search` · common · any · no undo

Finds blocks and items whose id contains all words; `-b` only blocks, `-i` only items. A click copies the id.

> **`//registry <registry> [text] [-p <page>]`** · `souledit.registry` · rare · any · no undo

The ids of a registry of the server that contain all words, such as `//registry sound_event wood`; a click copies one. `_tag` behind the name lists the registry's tags: `block_tag`. The common names are suggested, all others of the server work too, those below `worldgen/` also without that.

> **`/patterns [name|search] [-p <page>]`**, **`/masks [name|search] [-p <page>]`** · `souledit.help` · common · any · no undo
>
> **`/transforms [name|search] [-p <page>]`** · `souledit.help` · rare · any · no undo

Lists the named patterns, masks or transforms with their arguments and what they do. A click on one, or a name that fits only one, shows an example as well, which a click copies.

> **`/souledit <help|version|reload|status|report>`** (`/se`) · `souledit.help`, `souledit.version`, `souledit.reload`, `souledit.status`, `souledit.report` · core · any · no undo

`version` shows version, format (native or WASM) and server; `reload` reads configuration, language files and the table of block colours (3.3) again, an invalid file leaves the old settings in force and names the line, and blocks or tags the server does not have are named; `status` lists running and waiting edits, blocks per second, time per tick, memory and disk of all sessions.

`report` writes a file into `reports/` for whoever helps with a problem: versions, format, system, plugins, the number of players, settings that differ from the default, running edits, and the last 20 kinds of errors with how often and when. It is not sent anywhere. It holds no names of players, worlds and groups, no addresses and no paths: of settings only switches, numbers and ids of the game are shown, all others as `"changed"`, and of errors only their kind.

**`config.toml`** explains each setting. A new version of SoulEdit adds its new settings with their defaults to the file at the start and names them in the log; everything else in the file stays as it is.

**Defaults of arguments** that depend on the server's taste are settings of `[defaults]`: radii, sizes, densities, the kind of tree, the format of new schematics. The usages in this document show the values of the originals, with which SoulEdit is delivered; the help in the game shows those in force. They change with `/souledit reload`, also for tools that are already bound. A default above the player's limit (2.9) is cut to it. Flags, counts such as the 1 of `//stack`, directions and masks have no setting.

> **`/souledit tz <timezone>`** · `souledit.timezone` · rare · any · no undo

The time zone of the dates one types and reads with `/snapshot` (24): a name such as `Europe/Berlin` or a distance such as `+02:00`. Kept with the session.

> **`/souledit cui`** · `souledit.cui` · rare · player · no undo

Greets the client mod for outlines (6.2) again and sends it the selection anew; says so if the client has never reported the mod. Only needed if the mod shows nothing.

With `log.commands = true` the server's log names every command with its sender. `log.file` names a file that gets the same lines with their time, counted from SoulEdit's folder; they are written in the background.

### Paying for blocks from the inventory

Off by default, as in WorldEdit. With `inventory.enable = true` an edit places only blocks whose items the player has, and takes them out of the inventory. The rest stays as it was, and the message lists what was missing.

- **Who pays:** players, with commands, brushes, tools, `//undo`, `//redo` and `//frb`. Not the console and command blocks, not other plugins unless they edit for a player, not whoever has `souledit.inventory.unrestricted`, which operators have by default, and with `free-in-creative = true` nobody in creative mode.
- **What pays:** items in the hotbar and the inventory, first the hotbar. Renamed, enchanted or filled items do not, nor what is worn or in the off hand.
- **Prices:** the item that places the block; two for double slabs, as many as there are for layers of snow, candles, pickles, eggs and petals, and for each side of lichen and veins; one for both halves of doors, beds and tall plants. Where the same item was there before, only the difference counts, so turning stairs costs nothing. `free` names blocks and tags that cost nothing, by default water, lava and fire, `never` those that nobody who pays can place. Blocks without an item cannot be placed, nor those that hold more than their item: grown crops, full composters and beehives, charged respawn anchors, portal frames with an eye.
- **Too few items:** they go to the first blocks in the order of the edit, and the lower half of a door may be paid without the upper one being placed or the other way round, as with any mask.
- **Nothing is doubled:** contents of chests, texts of signs and other data of blocks are not pasted by those who pay, nor are entities. `//move -e` still moves them. Where an edit only changes the state of a block, such as the side a chest faces, `//undo` and `//redo` leave in it what is there now; entities that were moved keep what they hold, too, and one that is gone does not come back.
- **`//undo`** gives the items back to whoever has paid, for each block that still stands there; a block of the same item that was changed since is left alone. `//redo` pays again. An edit that nobody has paid gives nothing back.
- **What an edit removes** gives nothing. With `give-back = true` its items go into the inventory as far as they fit, the rest is gone. `//undo` then takes the items of the blocks it puts back, and leaves out what is missing. So it does with blocks that the super pickaxe has dropped.
- **However an edit ends,** finished, cancelled, at a limit, by an error, what was paid and not placed comes back, once. What does not fit into the inventory drops at the player's feet. If the player is dead, it comes after the respawn. If they have left or the server stops, it waits in their session and comes when they join again, as long as the session is kept (`session.keep-days`). A crash of the server can cost the items of the edits that were running.

## 19. What the engine has to provide

The requirements that shape the architecture, collected from the areas above.

### 19.1 Reading and computing

1. **The world before the edit.** Neighbour masks, `//move` and `//stack` over themselves, `//deform`, `//smooth`, `//hollow` and trees need the unchanged state, also across chunk borders, while other chunks of the same edit are already written. The engine therefore keeps the old sections until no open chunk reads them. Each operation states its **reach**: none (`//set`), a fixed number of blocks (neighbour masks: 1, trees: one chunk), whole columns (`//smooth`, `//overlay`), or anywhere in a box (`//deform`). `//move` and `//stack` read their source as a whole first.
2. **Order does not matter.** Random numbers, noise and `#linear` are functions of seed and position. Only this allows chunks to be computed in parallel and results to be tested.
3. **Section-wise evaluation.** Regions, masks and patterns answer for rows or whole sections, not only for single blocks; "whole section inside", "one block everywhere" and "nothing matches" have short cuts. Block tests are tables over state ids, built once per edit.
4. **Four kinds of operation:** per block (set, replace, shapes, paste), per column (overlay, naturalize, smooth, snow), connected areas (hollow, drain, fill, deltree, fuzzy), and planned placement (trees, features, scatter). Each needs its own way through the chunks.
5. **Several passes** on an intermediate result without writing it to the world (`//smooth 5`, morph, blendball).
6. **Reading operations** (`//count`, `//distr`, `//trim`, `//copy`) use the same machinery without writing.

### 19.2 Writing

1. **Groups of sections per write**, with blocks, biomes and block entities together and a mask for "keep". A chunk can take more than one tick. No order of single blocks is needed, since nothing reacts: torches, doors and water arrive with their final state. Between two writes the game goes on, so an update from outside may still reach an unfinished edge.
2. **Updates are a separate pass** after all blocks are written, over the changed positions and their neighbours (`//perf neighbors on`, `//update`).
3. **Block entities:** read with the old block, replaced as a whole, removed without drops.
4. **Entities** are not part of chunk data: they are read, spawned and removed on the owner of the world, after the blocks (hanging ones need their wall), and undone before them.
5. **Unloaded chunks** are requested ahead, a limited number at once, held while needed and released afterwards.
6. **A time budget per tick** shared by all edits, with small edits (brushes) first, so that a brush reacts within two ticks while a huge edit runs.
7. **Overlapping edits** are serialised by area, edits of one session by time.

### 19.3 History

1. The old content is taken on the owner of the world directly before writing, in the same step; what a snapshot showed earlier may be out of date.
2. The entry reaches the disk before the chunk is changed. Entries are streamed; their size never depends on free memory.
3. States are stored as text in a palette, block entities and entities as binary data, with the data version of the game, so that a history and a saved clipboard survive an update of the server: they are upgraded when they are read.
4. Undo and redo are edits of their own through the same path, without masks and limits, but with the allowed area.

### 19.4 Around the engine

- **Tables of block facts:** solid, full cube, air, fluid, colour, tags, all states of a kind, rotation and mirror rules for each property. Of these only tags change while the server runs: `/reload` and `/datapack` give blocks and biomes other tags, and SoulEdit takes them over a moment later, without a restart. New blocks, biomes and kinds of trees need a restart, as in Minecraft. An edit that runs goes on with the tags it began with; new edits, suggestions, settings with tags and brushes and tools bound before use the new ones, since their texts are read again at every use. A brush whose tag is gone says so at the click. Clipboards and history hold blocks and biomes, not tags, and stay as they are. Settings that name a tag the server no longer has are named in the log.
- **A filter seam:** another plugin (SoulGuard) can narrow the allowed area of a player, as boxes or per position, asked per edit and not per block. Its answer acts as a further mask. It can also be told about finished edits (world, box, player).
- **An own command parser** behind each command name for flags, quotes and pattern suggestions; the server's command tree only knows the name and the rest of the line.
- **Client-only display** for outlines of any size and shape.
- **WASM:** no threads, short time slices, 64 to 256 MiB of memory. Everything above must be possible in slices with bounded memory, chosen at compile time. The behaviour is the same; only the speed and the default limits differ. History and schematics share 1 GiB there.

### 19.5 Functions of Soulshale we found missing

Seen in the interface documentation and definitions (not tried). They belong into the reports to Soulshale:

| Needed for | What is missing | What waits |
|---|---|---|
| `//regen`, `//feature`, `//structure`, `/brush feature` | Worldgen areas: chunks apart from the world, features and structures planned on a copy of it. There from `soulshale.worldgen` 1.3 on, since 0.1.0-beta.41 | nothing: the WebAssembly layer since 0.1.6 has them too |
| `//fixlighting` | Computing the light of chunks anew. There from `soulshale.chunks` 1.19 on, since 0.1.0-beta.42 | nothing: the WebAssembly layer since 0.1.7 has it too |

To be tried early: command names that begin with `/` or consist of symbols (`//`, `/;`, `/!`); a click in the air for both hands and all items; a biome change shown without joining again.

## 20. Differences from the originals

Where SoulEdit does not do what WorldEdit or FAWE do, and why. Everything else follows them. What is only missing so far is in section 21.

| Difference | Reason |
|---|---|
| **No `/worldedit`, `/we` or `/fawe`** (2.1): the plugin's own command is `/souledit` or `/se`. | The plugins go by their own names. |
| **`//redo` brings back what the undo replaced** (17), also where others had changed the blocks after the edit. | Loss of data: items put into a chest after the edit would be lost, or items taken out would come back a second time. |
| **No neighbour updates by default** (2.6). As in FAWE, unlike WorldEdit. `side-effects.neighbors = true` or `//perf neighbors on` gives WorldEdit's behaviour. | Speed: an update per block would undo the gain of writing whole sections. |
| **`//fast` works without history** (18). As in FAWE; in WorldEdit it switches side effects. `fast.mode = "side-effects"` gives WorldEdit's meaning. It ends with a relog. | Speed; the end with a relog prevents edits that cannot be undone by mistake. |
| **History, clipboard and settings outlive logout and restart** for 14 days (2.5), and undo also covers entities, biomes, trees and `/butcher` (17). WorldEdit keeps a session for 10 minutes and cannot take back everything. | Loss of data. |
| **A new world under the name of an old one has its own history** (17), and so has ground that SoulWorlds makes anew or brings back, and `/souledit takeback` changes that for a world that is the same after all. The originals do not document what they do there. | Loss of data: an undo would write blocks of a deleted world into the new one. |
| **Undo and redo leave out areas the player may not edit now** (17), as every edit does (2.6). The originals do not document what undo does there. Can be switched off. | Otherwise an old edit overwrites what somebody else has protected since. |
| **The limits of the history hold for operators and the console too** (2.9). All other limits stay lifted for them. | Disk of the server: nobody else would ever delete that history. |
| **Default limits for everybody but operators** (2.9), among them 10 million changes and radius 256. By default WorldEdit limits only brushes (6) and the points of a selection (20), both as here; a FAWE brush whose own default size is larger may be used up to that size. All are settings. | Tick time, memory and disk of the server. |
| **A default above the player's limit is cut to it** (18), such as the 50 of `/removenear` with `max-radius = 30`. WorldEdit refuses the command. | Defaults are settings here and limits differ by group; nobody has typed the number that would be refused. |
| **No gaps at angles between quarter turns** (7, 8). WorldEdit takes such angles for `//rotate` but advises against them, since blocks are missing in the result. | The gaps are a flaw nobody wants. It costs nothing at quarter turns. |
| **`/butcher` without a radius reaches as far as `max-radius` for players with that limit** (13), and so does -1 there and in `/remove`. Without the limit, as for operators, it is all loaded chunks, as in the originals. | The limit would mean nothing if leaving out the radius lifted it. |
| **`/butcher` and `/remove` leave out what the player may not damage** (13), and NPCs of plugins. | Loss of data: animals in protected areas, shopkeepers and the like. |
| **Expressions stop after a number of steps**, not after a time (5.4), so `//timeout` has no use. | The same formula gives the same result on a slow and a busy server. |
| **The old numbers** in `query` and in the pattern `=` leave out the data values that only told how a block stood (5.3). | They come with the table for old schematics. |
| **`perlin`, `voronoi` and `ridgedmulti` give other numbers**: similar shapes, not the same ones (5.3). The same holds for noise patterns and masks. | Licence: our own implementation. |
| **The shares of noise patterns, and `min` and `max` of the mask `#simplex`, are shares of the blocks** (3.3, 4.3): `#simplex[10][0][30]` matches 30 % of them. The originals do not say what the numbers of the noise stand for. | Clarity: otherwise a list with equal shares would hardly ever show its first and last block. |
| **Colour patterns know only the colours of maps until the operator makes a table** (3.3): 61 tones, so many blocks count as equal and results are coarser than in FAWE, and `max-complexity` of `#lighten` and `#darken` changes nothing. With the table of `scripts/block-colors.py` both are as fine as the textures. | Our rule not to commit data extracted from Minecraft: finer colours and how uneven a block looks can only come from its textures, so whoever has the game makes the table. |
| **`#buffer2d` takes the whole column at once** (3.3): the first click that changes a block of a column changes all blocks of the edit there. | Speed: sections are computed in any order and by several workers. |
| **`#buffer` remembers the last 4,096 sections of a binding** (3.3), and nothing over a restart. | Memory: at most 4 MiB for a brush, nothing without the pattern. |
| **Patterns and masks look at most 128 blocks away** and are limited in how deeply they are nested (3.3). The originals name no limit. | Memory and speed: all blocks within that distance have to be kept as they were before the edit. |
| **`pos1` needs a block that can be read at once** (3.2): in a loaded chunk that the player's surroundings reach. The originals load the chunk. | Tick time: loading a chunk for one word of a command would hold up the server. |
| **`//deform` fetches blocks from at most 65,536 chunks** (7), unless all of them lie within 128 blocks of their targets. The originals name no limit. | Memory: every chunk that blocks are fetched from has to be kept as it was before the edit. |
| **Veins of `//ore` have at most 1,000 blocks** and at most 1,000 start in a chunk (10.2). The originals name no limit. | Speed: every chunk computes the veins of its neighbours that reach into it. |
| **`//caves` has upper limits** for its numbers (10.2). The originals name none. | Speed: every chunk computes the caves of its neighbours that reach into it. |
| **Region files are named without `.mca`** (15), as `r.0.-1`. | Soulshale: its own format has files ending in `.swr`, up to 0.1.0-beta.39 in `.vwr`. |
| **`/delchunks` asks for `//confirm`** (15). Can be switched off. Of the others only `/schem delete *` asks. | Loss of data: `//undo` does not bring the chunks back, only `/restorechunks`, for some days and only where nobody has been since. |
| **`/delchunks` deletes at once, and leaves out chunks that are in use, protected or near the spawn** (15). In WorldEdit they go at the next start of the server. | Soulshale can do it while it runs, but not under the feet of a player; the exit portal of the End would not come back. |
| **Replacing, moving and deleting a schematic of somebody else needs a permission** (9), as does one that no player has saved. | Loss of data: a file that is gone has no undo. |
| **`//regen` and `//structure` follow Soulshale's generator** (7, 10.2): regenerated chunks can differ in single blocks from the original ones, structures snap to chunks and take their height from the generator. | Soulshale. |
| **`/delchunks` and `/restorechunks`** (15) need the capabilities `trim.delete` and `trim.manage` in the WASM build. | Soulshale: a sandboxed plugin gets them only from an operator, since they delete what players have built. |
| **`//regen` works in squares of 16×16 chunks** (7), so a small selection takes about as long as a large square. | Speed, and the same result whatever is selected: single chunks cost ten times as much each. |
| **After `//regen`, `//feature` and `//structure` springs flow and fences join** (7), without `//perf neighbors`. | The ground comes back as the game makes it; without this a spring would stand still. |
| **A structure that needs more than 400 chunks or more than 9 around its own is refused** (10.2). | Memory: that part of the world is copied to plan on. |
| **Mistakes show the typed line with the faulty place marked** (2.10). WorldEdit names the argument instead. | Our messages say what is wrong with the typed text itself, not which argument it is. |
| **Messages have the look of our plugins,** not the colours of WorldEdit (2.10): a name in front, grey text, white values, gold for what can be clicked or typed. | One look for all plugins. |
| **Results of clicks with tools and brushes, and the progress, stand above the hotbar** in the colours of 2.10, where WorldEdit writes to the chat. `messages.clicks = "chat"` puts those of clicks there too. | Many clicks would push everything else out of the chat. |
| **No blocks are forbidden by default** (`blocks.disallowed`). WorldEdit forbids blocks that physics break or drop. | Blocks are set silently (2.6), so they neither drop nor cause lag. |
| **Some bounds are no settings:** the size of veins, the steps of expressions, how far patterns look and how many chunks `//deform` reads. | They bound memory and computing time, and higher values are not safe. |
| **`.schematic` files and backups from before 1.13** (9, 24) need the capability `data.upgrade` in the WASM build. | Soulshale: a sandboxed plugin gets it only from an operator, since upgrading takes the server's time and memory. |
| **`//regen`, `//feature`, `//structure` and `/brush feature`** need the capability `worldgen.areas` in the WASM build. | Soulshale: a sandboxed plugin gets it only from an operator, since generating takes the server's time and memory. |
| **Commands of other plugins in `/brush command`** need the capability `commands.run` in the WASM build (11.4). | Soulshale: a sandboxed plugin gets it only from an operator. |
| **`/brush copypaste` looks at most 32 blocks around the click, a folder of `populateschematic` gives at most 100 schematics, a click runs at most 100 commands, a player saves at most 50 brushes, for everybody at most 200**, and `/deletebrush` forgets one. All are settings. The originals name no limit. | Memory: the object is searched in a copy of its surroundings, and the schematics stay in memory while the brush is bound. |
| **Who pays for blocks gets no contents and no entities** (18), and pays for candles, layers and double slabs by their number. The originals do not say what they do there. | Otherwise a copied chest would double what is in it. |
| **`blocks.disallowed` leaves blocks out of every edit** (2.8). WorldEdit documents the list for patterns only, FAWE for all edits with `universal-disallowed-blocks`, on by default, without saying what becomes of the blocks. | As FAWE by default. A list that one `//copy` gets around protects nothing, and leaving out keeps the rest of a build. |
| **The setting is `inventory.enable`,** and operators do not pay by default (18). In WorldEdit it is `use-inventory.enable`, with a permission for whoever may do without. | Operators have all permissions of SoulEdit unless they are taken from them. |
| **Files of Litematica are loaded** (9). Neither original does. | Builders on a server get many builds only in this format; it adds a format and changes nothing else. |
| **`/brush spline` joins outlines only with `-o`** (11.4). FAWE's documentation describes the brush that way without a flag. | Builders use the curve through points far more often; both are there. |
| **Web addresses are taken only from servers the operator names** (9.1), with `https`, and not in the WASM build. | Players could make the server fetch any address, also inside its own network. |
| **`/schem share` and `/download` send only to a place of the operator** (9), with a protocol of our own. | WorldEdit's service is there for WorldEdit, and what FAWE sends to its web interface is not documented. |
| **`/schem loadall <address>` loads one schematic** (9). | FAWE does not document what an address may lead to; an archive would be one more format to unpack. |
| **Own names for permissions and settings** (`souledit.*`, 23). A table in the documentation helps with changing over. | SoulEdit is a plugin of its own; decided in section 22. |
| **`snapshots.folder` is `backups` by default** (24), not empty. | Soulshale puts its own backups there, so `/restore` works without setting anything. |
| **More kinds of backups are read** (24): `.tar.gz`, `.tar.zst`, Soulshale's own and its `.swr` and `.vwr` files. | Soulshale makes them; packed archives need no program installed beside the server. |
| **A backup without a time in its name counts** (24), with the time of its file. | Otherwise it would be missing in the list without a word. |
| **`/snapshot sel` keeps to the list the player has seen** (24). | A backup made in between would otherwise move the numbers, and the wrong one would come back. |
| **The server's own backups** (24) need the capability `backups.read` in the WASM build. | Soulshale: a sandboxed plugin gets it only from an operator, since backups hold everything players have built and stored. |
| **Damaged chunks are left out and counted** (24); a damaged backup is passed over with its name if none was asked for. | Whatever can still be saved comes back. |
| **`/visualize 2` shows only the frame of a change above 4,096 blocks** (11.1), a setting. FAWE documents the command, but as not working at present. | Speed: each look would send all of them to the client. |

**Where the public documentation contradicts itself or says nothing,** we chose:

- `//image`: what happens to half see-through pixels and how it is scaled is not documented; a pixel counts if it covers at least half, and a smaller image has the mean of its pixels.
- `#lighten` and `#darken`: how far is not documented; we take the nearest colour that is lighter or darker at all, about a twentieth of the way from black to white.
- `[inventory]`: not documented are whether removed blocks give their items, so `give-back` is off; which slots pay; and what a double slab costs. The setting, the hotbar with the inventory, and what the block drops are our reading.
- `#anglecolor`: how dark a slope gets is not documented. We take the light that falls on it from straight above, so 45 degrees make a block about an eighth darker; very gentle slopes stay. A distance above 16 is refused, because all columns within it have to be kept as they were before the edit.
- `#averagecolor` with a fourth value: how much it does is not documented. With 255 the block goes halfway, as without it.
- `#fullcopy`: only its arguments are documented. We put the origin of the build on the block, as `//paste` does, leave out air, biomes and entities, and let the last place win where builds overlap.
- `/[min][max]`: the distance over which degrees are measured is not documented; we take two blocks, as for the difference in height.
- Two forms of a command: WorldEdit's current one. So `//sphere … -r` instead of the word for "raised", `-p <page>` for pages, `//regen [seed] -b` instead of a biome as first argument, `/brush splatter` with `decay` as third argument, FAWE's form only from four on.
- `//chunk`: WorldEdit documents sections of 256 blocks, FAWE no height at all. We follow WorldEdit, with a setting for the full height.
- Two radii: north-south first, as both command references say.
- `//move -m` and `//stack -m`: "only matching blocks" and "others become air" are both documented; section 7 joins them.
- `/targetoffset`: only the name is documented; we take it as height.
- `/brush splatter` with seeds: each step, a neighbour of the blot on the surface joins with a chance of one half, so that the edges are ragged.
- `/brush clipboard -m`: pastes what matches, as `//paste`, not the opposite.
- `/toggleeditwand`: switches the wand, as FAWE documents it; WorldEdit only shows a hint, which our message includes.
- `//pyramid`: a side of 2 × size - 1 at the bottom, so that the tip is one block.
- `//cone`: the last layer is no point but as wide as the slope has it there, so that all layers shrink alike.
- `//caves`: what the numbers mean in detail is not documented. `size` is the distance in chunks a cave can lead, the heights hold for whole caves and not only for their starts, and the shapes are our own.
- `//ores` and `/pumpkins`: the numbers of the default table and the look of the patches are our own.
- `//fill` with a horizontal direction: the first layer stands upright, across the direction, so that it fills a tunnel. `//fillr` with a `depth` beyond the radius goes that deep.
- `/snow`, `/thaw` and `/green`: `height` counts up and down from the position, and only the cylinder decides what is the surface, so they also work below a high roof. `/green` leaves out dirt below water.
- `//size` of very large round, polygonal and convex shapes: estimated, because counting would hold up the tick.
- `convex` with points in one line or plane: one block thick, because hardly any block centre lies exactly on it.
- `/unstuck`: the nearest free place above, not the highest of the column.
- `/up` and `/ceil` where the glass may not be placed: the player stays, instead of falling from up there.
- `//hollow 0`: the same as 1.
- `//revolve` leaves out air, and the later copy wins where two overlap. At most 360 copies.
- `//fall`: the pattern goes where a block left and none came to lie, not into all air.
- `//snowsmooth`: snow does not lie under water and takes the place of plants.
- `//forest`: the ground has to be inside the selection, not the trunk, so that a selection up to the surface gets trees, as with `//overlay`.
- `//deform`: results that are no numbers leave the block as it is.
- The pattern `=`: that its result is a number is documented, but not which one. We take the old block number, as `query` and `//generate` do.
- `/brush scattercommand`: the points lie within the first radius and at least the command radius apart; FAWE's text calls the first one the distance between them, which leaves no room for a second point.
- `/brush spline -o`: that the shapes are simple lines or loops is documented, but not what counts as connected. We take blocks of the same kind, so that an outline may lie on the ground. The tube has no lids.
- `/brush rock`, `shatter` and the hills of `height`: only what they are for is documented, their exact form is our own.
- `//frb`: the edits of others on top of those taken back, and what a history can no longer tell, are not documented; ours never touches what somebody has changed since. A click with `/tool inspect` lists ten edits, the originals leave the number open.
- Transforms: the documentation names them and their arguments, but not the center of `#rotate` and `#scale`, what wins where two blocks meet, what becomes of the data of a block that is there several times, or which masks look where. Section 25 has our choices.
- The names of the side effects (`neighbors`) are not in the documentation; we use the one players type.
- Whether `//undo` runs updates while they are on: documented is only that indirect changes, such as flowing water and attached blocks that pop off, are not recorded. Ours runs none (18).

## 21. After the first version

Compared on 2026-12-24 with the public documentation of WorldEdit ([commands](https://worldedit.enginehub.org/en/latest/commands/), [permissions](https://worldedit.enginehub.org/en/latest/permissions/), [configuration](https://worldedit.enginehub.org/en/latest/config/) and the usage pages) and of FastAsyncWorldEdit ([command overview](https://intellectualsites.gitbook.io/fastasyncworldedit/features/main-commands-and-permissions), [brushes](https://intellectualsites.gitbook.io/fastasyncworldedit/command-utilities/brushes), [masks](https://intellectualsites.gitbook.io/fastasyncworldedit/command-utilities/masks), [patterns](https://intellectualsites.gitbook.io/fastasyncworldedit/command-utilities/patterns), [transforms](https://intellectualsites.gitbook.io/fastasyncworldedit/command-utilities/transforms)): commands, aliases, arguments, flags, patterns, masks, brushes, settings and permissions. **What is not named here is there**, or differs as section 20 says.

How new parts fit in is in section 7.3 of the [architecture plan](architecture.md), the designs are in its section 14. Whoever builds an entry moves it from here to the section of its area.

### 21.1 To be built

**With plans of their own:** finer colours for the colour patterns, the interface for other plugins.

### 21.2 Waits for Soulshale

Nothing at the moment. Built already: `//wea`, `//wer`, `//fixlighting`, `/delchunks`, `/restorechunks`, `/restore`, `/snapshot` and schematics and backups of older versions of the game, also those from before 1.13.

### 21.3 Open: needs a decision

| Entry | Question |
|---|---|
| Scripts (`/cs`, `/.s`) | The scripts there are call classes of Java and WorldEdit by name, so none would run here even with JavaScript built in. *Recommendation: leave out for good; the interface for other plugins and functions of data packs do the job.* |

### 21.4 Left out for good

| Entry | Why it makes no sense here |
|---|---|
| action `item <item>` of `/brush paint` and `/brush apply` | It lets an item act on every block of the shape, as if a player used it there. Soulshale does not offer to tell beforehand what an item would change: that would be the game logic of many items a second time, without a world. Without it the item would change the world directly, and neither limits, masks and protection nor `//undo` could cover it. `set` and `forest` cover what can be planned |
| `//setblocklight`, `//setskylight`, `//removelight` | The server computes light from the blocks, so other values vanish with the next change nearby. The block `light` gives light without being seen: `//replace air light[level=12]` |
| `//reorder`, `//watchdog`, `/we trace`, `/we threads`, `/fawe debugpaste`, `/heightmapinterface` | Switches and diagnostics for the inner workings of these programs. `/souledit status` and `/souledit report` show ours |
| `//timeout` | Expressions end after a number of steps (section 20) |
| `/cfi` | FAWE's own documentation says that it does not work at present. `//image`, `/brush heightmap` and `/brush stencil` cover parts of it |
| `#angledata`, `/brush recursive -d`, `-f` of `//replace` | Data values are gone from the game; the order in which connected blocks are found changes nothing here |
| `/asset` | It sends files to a service of FAWE's own. `/schem share` sends a build to the place of the operator |
| `//tips` | There are no tips to switch off |
| Numbers for blocks (`1`, `35:14`) | Gone from the game since 1.13; the error says so |
| `/searchitem` by translated names | Only the player's client knows them; the ids are the English names |
| `traceUnflushedSessions`, `extendedYLimit`, `scriptsDir`, `scriptTimeout`, settings of FAWE's queue | They set what does not exist here |

## 22. Decisions on the scope

The recommendations hold for the first version.

1. **Restore from backups** (`/restore`, `/snapshot` or `/snap` with `list`, `use`, `before`, `after`, `sel`): takes the selection back to the state of a server backup. Useful after griefing, but needs its own reader for backed-up worlds. *Recommendation: not in the first version, as a ticket of its own later.* Built since, section 24.
2. **Old and foreign schematic files:** read `.schematic` (before 1.13) and `.litematic` (Litematica, no official description of the format)? *Recommendation: `.schematic` yes, since many old builds only exist in it; `.litematic` later.* Both are there since then (section 9). `query`, `type` and `data` in expressions have a table of the old numbers of their own.
3. **Outline of the selection:** besides our own display for every client, also support the client mod that builders use for selection outlines (WorldEdit CUI, over its message channel)? *Recommendation: first only our own display, the mod later if builders ask.* Built since, section 6.2.
4. **Existing permissions:** should servers that change over be able to keep their `worldedit.*` permissions through a setting? *Recommendation: no, only `souledit.*`; a table in the documentation helps with changing over.*
5. **Limits for everybody else:** operators may do everything; are 10 million changed blocks per edit for others who get the permission a sensible default? *Recommendation: yes, adjustable per group.*

## 23. Permissions and limits at a glance

- By default all permissions are for operators only.
- `souledit.<area>.*` and `souledit.*` give everything below them. Whether the server resolves `*` itself or SoulEdit registers these nodes has to be checked with the permission work.
- `souledit.preset.builder` bundles what is harmless on a creative server: selection, region, clipboard, generation, brushes, tools, utility, biomes, navigation, own history, loading, saving and deleting own schematics, and the general commands these need. Not included: `//fast`, `//regen`, `/delchunks`, `/restorechunks`, `/restore`, others' history, `/tool inspect`, `//frb`, `souledit.nbt`, `souledit.anyblock`, `souledit.web`, `souledit.limit.*`, `souledit.bypass.*`, deleting others' files, brushes for everybody. Generated [list](reference.md#for-builders).
- What is set for a player, denied or allowed, is left as it is; only what nobody has set is granted, in one list for each player. It is asked anew when they join or change the world, when the permission plugin announces a change, and after `/souledit reload`. Conditions narrower than a world do not count.

| Extra permission | Allows |
|---|---|
| `souledit.nbt` | block entity data in patterns, and seeing it |
| `souledit.anyblock` | placing blocks from `blocks.disallowed` |
| `souledit.limit.<group>`, `souledit.limit.unrestricted` | limits of a group, none at all |
| `souledit.history.undo.others`, `.redo.others`, `.clear.others`, `.list.others` | the history of others |
| `souledit.cancel.others` | cancelling edits of others |
| `souledit.limits.others` | seeing the limits of others |
| `souledit.schematic.overwrite`, `souledit.schematic.others` | overwriting, moving and deleting others' files; access to others' folders with `schematics.per-player` |
| `souledit.web` | loading schematics and images from web addresses, 9.1 |
| `souledit.brush.preset.global` | saving and deleting brushes for everybody |
| `souledit.tool.cycler.any`, `souledit.superpickaxe.bedrock` | exceptions of these tools |
| `souledit.inventory.unrestricted` | edits that cost no items although `inventory.enable` is on |
| `souledit.bypass.regions` | edits, undo and redo outside the area a protection plugin allows |

All commands, from the entries above; what is built already is in the [reference](reference.md), generated from the code:

| Area | Commands | Permission | Priority | Sender | Undo |
|---|---|---|---|---|---|
| Selection | `//wand` | `souledit.selection.wand` | core | player | no undo |
| Selection | `//pos1`, `//pos2` | `souledit.selection.pos` | core | any (console with coordinates) | no undo |
| Selection | `/toggleeditwand` | `souledit.selection.wand.toggle` | rare | player | no undo |
| Selection | `//pos` | `souledit.selection.pos` | rare | any (console with coordinates) | no undo |
| Selection | `//hpos1`, `//hpos2` | `souledit.selection.hpos` | core | player | no undo |
| Selection | `//chunk` | `souledit.selection.chunk` | common | any (console with coordinates) | no undo |
| Selection | `//sel` | `souledit.selection.sel` | core | any | no undo |
| Selection | `//expand` | `souledit.selection.expand` | core | any (console with a direction) | no undo |
| Selection | `//contract` | `souledit.selection.contract` | core | any (console with a direction) | no undo |
| Selection | `//shift` | `souledit.selection.shift` | core | any (console with a direction) | no undo |
| Selection | `//outset`, `//inset` | `souledit.selection.outset`, `souledit.selection.inset` | common | any | no undo |
| Selection | `//trim` | `souledit.selection.trim` | rare | world | no undo |
| Selection | `//size` | `souledit.selection.size` | core | any | no undo |
| Selection | `//count` | `souledit.selection.count` | common | world | no undo |
| Selection | `//distr` | `souledit.selection.distr` | common | world | no undo |
| Selection | `//wer` | `souledit.selection.allowed` | common | player | no undo |
| Selection | `//drawsel` | `souledit.selection.draw` | common | player | no undo |
| Region commands | `//set` | `souledit.region.set` | core | world | undo |
| Region commands | `//replace` | `souledit.region.replace` | core | world | undo |
| Region commands | `//walls` | `souledit.region.walls` | core | world | undo |
| Region commands | `//faces` | `souledit.region.faces` | core | world | undo |
| Region commands | `//overlay` | `souledit.region.overlay` | core | world | undo |
| Region commands | `//lay` | `souledit.region.lay` | rare | world | undo |
| Region commands | `//center` | `souledit.region.center` | common | world | undo |
| Region commands | `//naturalize` | `souledit.region.naturalize` | common | world | undo |
| Region commands | `//smooth` | `souledit.region.smooth` | core | world | undo |
| Region commands | `//snowsmooth` | `souledit.region.snowsmooth` | rare | world | undo |
| Region commands | `//hollow` | `souledit.region.hollow` | common | world | undo |
| Region commands | `//line` | `souledit.region.line` | common | world | undo |
| Region commands | `//curve` | `souledit.region.curve` | common | world | undo |
| Region commands | `//move` | `souledit.region.move` | core | world | undo |
| Region commands | `//stack` | `souledit.region.stack` | core | world | undo |
| Region commands | `//regen` | `souledit.region.regen` | common | world | undo |
| Region commands | `//deform` | `souledit.region.deform` | common | world | undo |
| Region commands | `//forest` | `souledit.region.forest` | common | world | undo |
| Region commands | `//flora` | `souledit.region.flora` | common | world | undo |
| Region commands | `//fall` | `souledit.region.fall` | rare | world | undo |
| Region commands | `//update` | `souledit.region.update` | common | world | undo |
| Region commands | `//fixlighting` | `souledit.region.fixlighting` | rare | world | no undo |
| Region commands | `//revolve` | `souledit.region.revolve` | rare | world | undo |
| Clipboard | `//copy` | `souledit.clipboard.copy` | core | world | no undo |
| Clipboard | `//cut` | `souledit.clipboard.cut` | core | world | undo |
| Clipboard | `//paste` | `souledit.clipboard.paste` | core | world | undo |
| Clipboard | `//place` | `souledit.clipboard.place` | rare | world | undo |
| Clipboard | `//lazycopy` | `souledit.clipboard.copy` | rare | world | no undo |
| Clipboard | `//lazycut` | `souledit.clipboard.cut` | rare | world | undo |
| Clipboard | `//rotate` | `souledit.clipboard.rotate` | core | any | no undo |
| Clipboard | `//flip` | `souledit.clipboard.flip` | core | any (console with a direction) | no undo |
| Clipboard | `/clearclipboard` | `souledit.clipboard.clear` | common | any | no undo |
| Schematics | `/schem load` | `souledit.schematic.load` | core | any | no undo |
| Schematics | `/schem loadall` | `souledit.schematic.load` | rare | any | no undo |
| Schematics | `/schem share` | `souledit.schematic.share` | rare | any | no undo |
| Schematics | `/download` | `souledit.clipboard.download` | rare | any | no undo |
| Schematics | `/schem unload` | `souledit.clipboard.clear` | rare | any | no undo |
| Schematics | `/schem clear` | `souledit.clipboard.clear` | rare | any | no undo |
| Schematics | `/schem save` | `souledit.schematic.save` | core | any | no undo |
| Schematics | `/schem list` | `souledit.schematic.list` | core | any | no undo |
| Schematics | `/schem delete` | `souledit.schematic.delete` | common | any | not undoable |
| Schematics | `/schem formats` | `souledit.schematic.formats` | common | any | no undo |
| Schematics | `/schem move` | `souledit.schematic.move` | rare | any | not undoable |
| Generation | `//sphere`, `//hsphere` | `souledit.generation.sphere` | core | world | undo |
| Generation | `//cyl`, `//hcyl` | `souledit.generation.cylinder` | core | world | undo |
| Generation | `//cone` | `souledit.generation.cone` | rare | world | undo |
| Generation | `//pyramid`, `//hpyramid` | `souledit.generation.pyramid` | common | world | undo |
| Generation | `//generate` | `souledit.generation.shape` | common | world | undo |
| Generation | `//generatebiome` | `souledit.generation.biome` | rare | world | undo |
| Generation | `/forestgen` | `souledit.generation.forest` | common | world | undo |
| Generation | `/pumpkins` | `souledit.generation.pumpkins` | rare | world | undo |
| Generation | `//ore` | `souledit.generation.ore` | rare | world | undo |
| Generation | `//ores` | `souledit.generation.ore` | rare | world | undo |
| Generation | `//image` | `souledit.generation.image` | rare | world | undo |
| Generation | `//caves` | `souledit.generation.caves` | rare | world | undo |
| Generation | `//feature` | `souledit.generation.feature` | rare | world | undo |
| Generation | `//structure` | `souledit.generation.structure` | rare | world | undo |
| Tools and super pickaxe | `//` | `souledit.superpickaxe` | rare | player | no undo |
| Tools and super pickaxe | `/superpickaxe single`, `/superpickaxe area`, `/superpickaxe recursive` | `souledit.superpickaxe`, `souledit.superpickaxe.area`, `souledit.superpickaxe.recursive` | rare | player | undo |
| Utility | `//fill` | `souledit.utility.fill` | common | world | undo |
| Utility | `//fillr` | `souledit.utility.fillr` | common | world | undo |
| Utility | `//drain` | `souledit.utility.drain` | core | world | undo |
| Utility | `/fixwater`, `/fixlava` | `souledit.utility.fixwater`, `souledit.utility.fixlava` | common | world | undo |
| Utility | `/removeabove`, `/removebelow` | `souledit.utility.removeabove`, `souledit.utility.removebelow` | common | world | undo |
| Utility | `/removenear` | `souledit.utility.removenear` | common | world | undo |
| Utility | `/replacenear` | `souledit.utility.replacenear` | common | world | undo |
| Utility | `/snow` | `souledit.utility.snow` | common | world | undo |
| Utility | `/thaw` | `souledit.utility.thaw` | common | world | undo |
| Utility | `/green` | `souledit.utility.green` | common | world | undo |
| Utility | `/extinguish` | `souledit.utility.extinguish` | common | world | undo |
| Utility | `/butcher` | `souledit.utility.butcher` | common | world | undo |
| Utility | `/remove` | `souledit.utility.remove` | common | world | undo |
| Utility | `//calc` | `souledit.utility.calc` | common | any | no undo |
| Utility | `//help` | `souledit.help` | core | any | no undo |
| Biomes | `//setbiome` | `souledit.biome.set` | common | world | undo |
| Biomes | `//replacebiome` | `souledit.biome.replace` | common | world | undo |
| Biomes | `/biomeinfo` | `souledit.biome.info` | common | any | no undo |
| Biomes | `/biomelist` | `souledit.biome.list` | common | any | no undo |
| Chunks | `/chunkinfo` | `souledit.chunk.info` | rare | player | no undo |
| Chunks | `/listchunks` | `souledit.chunk.list` | rare | any | no undo |
| Chunks | `/delchunks` | `souledit.chunk.delete` | rare | world | `/restorechunks` |
| Chunks | `/restorechunks` | `souledit.chunk.restore` | rare | world | not undoable |
| Snapshots | `/restore` | `souledit.snapshot.restore` | common | world | undo |
| Snapshots | `/snapshot use`, `sel`, `before`, `after` | `souledit.snapshot.restore` | common | world | no undo |
| Snapshots | `/snapshot list` | `souledit.snapshot.list` | common | world | no undo |
| Navigation | `/unstuck` | `souledit.navigation.unstuck` | core | player | no undo |
| Navigation | `/ascend`, `/descend` | `souledit.navigation.ascend`, `souledit.navigation.descend` | common | player | no undo |
| Navigation | `/ceil` | `souledit.navigation.ceil` | common | player | no undo |
| Navigation | `/up` | `souledit.navigation.up` | common | player | no undo |
| Navigation | `/thru` | `souledit.navigation.thru` | common | player | no undo |
| Navigation | `/jumpto` | `souledit.navigation.jumpto` | common | player | no undo |
| History | `/undo` | `souledit.history.undo`, for others `souledit.history.undo.others` | core | any | no undo |
| History | `/redo` | `souledit.history.redo`, `souledit.history.redo.others` | core | any | no undo |
| History | `/clearhistory` | `souledit.history.clear`, `souledit.history.clear.others` | common | any | not undoable |
| History | `//history` | `souledit.history.list`, `souledit.history.list.others` | rare | any | no undo |
| History | `//frb` | `souledit.history.rollback` | rare | any | undo |
| General and session | `/gmask` | `souledit.global-mask` | core | any | no undo |
| General and session | `/gsmask` | `souledit.global-mask` | rare | any | no undo |
| General and session | `//gtransform` | `souledit.global-transform` | rare | any | no undo |
| General and session | `/toggleplace` | `souledit.placement` | common | player | no undo |
| General and session | `/placement` | `souledit.placement` | rare | any | no undo |
| General and session | `//fast` | `souledit.fast` | common | any | no undo |
| General and session | `//wea` | `souledit.bypass.regions.switch` | common | player | no undo |
| General and session | `//perf` | `souledit.perf` | common | any | no undo |
| General and session | `//limit` | `souledit.limit` | common | any | no undo |
| General and session | `//limits` | `souledit.limits` | common | any | no undo |
| General and session | `//cancel` | `souledit.cancel` | core | any | no undo |
| General and session | `//confirm` | `souledit.confirm` | common | any | no undo |
| General and session | `//world` | `souledit.world` | common | any | no undo |
| General and session | `/searchitem` | `souledit.search` | common | any | no undo |
| General and session | `//registry` | `souledit.registry` | rare | any | no undo |
| General and session | `/patterns`, `/masks` | `souledit.help` | common | any | no undo |
| General and session | `/transforms` | `souledit.help` | rare | any | no undo |
| General and session | `/souledit cui` | `souledit.cui` | rare | player | no undo |
| General and session | `/souledit tz` | `souledit.timezone` | rare | any | no undo |
| General and session | `/souledit` | `souledit.help`, `souledit.version`, `souledit.reload`, `souledit.status`, `souledit.report` | core | any | no undo |
| Brushes | `/brush <type>` and settings | section 11 | section 11 | player | undo |
| Tools | `/tool <name>`, bare names | section 12 | section 12 | player | undo |
| Tools | `//nbtinfo` | `souledit.tool.info`, `souledit.nbt` | rare | player | no undo |
| Tools | `//getlighting` | `souledit.tool.info` | rare | player | no undo |

## 24. Snapshots

Snapshots are backups of worlds that somebody else makes: the server, a program of the host, or a person copying a folder. SoulEdit only reads them.

### 24.1 Which backups there are

| Backup | How we read it |
|---|---|
| Copy of a folder: the server, the worlds, or one world | file by file |
| `.zip`, stored, deflate or zstd, also above 4 GB | its list at the end names every file, so only the needed ones are unpacked |
| `.tar` | the same, after one pass over the headers |
| `.tar.gz`, `.tgz`, `.tar.zst`, `.tzst` | has no list and can only be read from the start: one pass that writes the needed files to `temp/` and drops the rest |
| Soulshale's own backups, `.zip` | as any other `.zip` |
| Soulshale's incremental backups: a `.manifest` and the folder `objects/` | the manifest names the objects a file consists of |

Inside lie the worlds, each with one file for 32 × 32 chunks:

| File | Content |
|---|---|
| `.mca` | the game's format: NBT for each chunk, packed with gzip, zlib, LZ4 or not at all; chunks above 1 MB beside it as `.mcc` |
| `.swr`, up to Soulshale 0.1.0-beta.39 `.vwr` | Soulshale's own: records of their own form with checksums, packed with zstd. Blocks are numbers there; the list `soulshale/ids-<version>.txt.zst` in the folder of the world names them |

- **Folders of worlds** differ between Soulshale, the game before and after 26.1 (`DIM-1`, `dimensions/…`) and Spigot (`world_nether`). All are found, also some folders deep in an archive. A backup of only what is in the folder of a world counts if its name begins with that of the world, or if it lies in a folder with that name; otherwise another world could come back.
- **Memory:** no file is held as a whole. A step reads at most 128 KiB, a chunk is at most 128 MiB unpacked, 64 region files are open at most, 10,000 backups are listed at most. What has to be unpacked goes to the disk, up to `snapshots.max-unpacked-mb` (4,096).
- **Off the tick:** all reading is done in the background. Only writing the blocks takes time in ticks, as with every edit.
- **Older versions of the game** from 1.13 on go through the same upgrade as schematics (9), for blocks, block entities, entities and biomes.
- **Chunks from before 1.13** have numbers for blocks, and go the way of `.schematic` files (9): the server upgrades the blocks of a chunk as a whole, SoulEdit works out leaves and double chests, also across the borders of chunks as far as the region files of the selection reach, and the rest joins with `//perf neighbors on` or `//update`, which the answer says. The chunk goes there with its dimension, but without what does not matter for its blocks and biomes, so none is expensive: up to about 100 KB, and it needs as much of `schematics.upgrade-memory-mb` as it has blocks, 10 MB at most. Chests, signs and entities follow one by one; a broken one costs only itself. The biomes, one for each column then, come back in cells of 4 × 4 × 4 blocks. Numbers no version had leave what is there. The oldest version is 1.2, the first with `.mca` files. The server upgrades chunks from 1.12 on (data version 1139), so the blocks and biomes of older ones go to it as those of 1.12.2, which knows all older numbers; only the locked chest of old versions (95), which vanished by itself, becomes white stained glass. The data of blocks and entities goes with its own version from 1.9 on (169). Chunks from before that name none; for them holds what holds for `.schematic` files: what is stored as in 1.9 comes back, the rest is left out, and the answer counts it and says why. Left out are what chests hold up to 1.7, chests of 1.8 with potions or spawn eggs, and nearly all mobs. Entities of the first versions had no id; they get one made of their data, so that they do not come back twice. Columns whose biome was not known yet leave the biomes of the chunk as they are. Without the permission to upgrade, neither blocks nor entities of such chunks come back. The WASM build needs `data.upgrade`.
- **WASM:** the sandbox shows the plugin only its own folder. Beside what lies there, the server hands out the chunks of the backups it has made itself (`soulshale.backups`), incremental ones and `.zip`, once an operator has granted `backups.read`. They come in the game's format and already upgraded, so `snapshots.load-older` does not hold for them, and the answer counts for each reason the chunks it could not read: too old while `storage.upgrade-old-worlds` is off, too little disk space, the world unloaded or the backup deleted meanwhile. For anything else, such as damage, it has the server's words. Where the server does not upgrade the blocks, their entities stay out too. Without the grant, `/snapshot list` and every command that finds nothing name it. A backup stays open during an edit, and all who read out of the same one share it, since the server allows four. Suggestions come from a list that is at most some seconds old when somebody types on.

### 24.2 Finding them

`snapshots.folder` is the folder, `backups` beside the worlds by default, where Soulshale puts its own. Everything in it that holds the world the player is in is a snapshot of that world. `""` switches the commands off.

- **The time** comes from the name: `2026-01-31`, `2026-01-31-18-30-00`, `world-2026-01-31_18-30` and the like, in the zone `snapshots.time-zone` (that of the server by default). Names Soulshale gives are in UTC. Without a time in the name, that of the file counts.
- **Damaged files** are passed over when no certain one was asked for, and the answer names them. Whoever names one gets an error. A `.tar.gz` shows only while it is read that it is damaged or does not hold the world, since looking into all of them for a list would take minutes.

### 24.3 Commands

> **`/restore [-b] [-e] [snapshot]`** (`//restore`) · `souledit.snapshot.restore` · common · world · undo

Brings the blocks of the selection back as they were in a snapshot: the named one, else the chosen one, else the newest that can be read. `-b` also brings biomes back, `-e` entities. The answer says which snapshot it was and of when.

- **An edit like every other:** limits, protected areas, `//gmask`, `//cancel` and `//undo` hold. Chests, signs and the like come back with their content.
- **Chunks that cannot be had stay as they are:** those that are not in the snapshot, are damaged, or are too old, and those whose region file is there both as `.swr` and as `.vwr`: Soulshale uses neither of the two either, since only a person can know which one is right. The answer counts them for each reason. A damaged chunk does not keep the others back.
- **Blocks this server does not know** leave what is there; the answer names them.
- **Entities** keep their identity: one that is still in the world is not made a second time, and those that came since stay.

> **`/snapshot list [-p <page>]`** (`/snap`) · `souledit.snapshot.list` · common · world · no undo

Lists the snapshots of the world, the newest first, with number, name, time and age. A click chooses one.

> **`/snapshot use <name|latest>`** · `souledit.snapshot.restore` · common · world · no undo

Chooses the snapshot for `/restore`, until the player leaves. `latest` is always the newest, which is also what holds without a choice.

> **`/snapshot sel <index>`** · `souledit.snapshot.restore` · common · world · no undo

The same by the number in the list the player has seen last. A backup made in between does not move the numbers.

> **`/snapshot before <date>`**, **`/snapshot after <date>`** · `souledit.snapshot.restore` · common · world · no undo

Chooses the last one before, or the first one after a date: `2026-01-31`, `"2026-01-31 18:30"`, `31.1.2026`, `1/31/2026`, `january 31`, `yesterday 2am`, `last friday`, `3 days ago`, `noon`. A day without a time begins at midnight. Dates are in the zone of `/souledit tz`, else in that of `snapshots.time-zone`.

## 25. Transforms

A transform changes where and how the blocks of an edit are placed. `//gtransform` (18) sets one for all edits of the session: commands, brushes, tools and the super pickaxe. `/transform` (11.2) sets one for the held brush, which goes first.

| Form | Meaning |
|---|---|
| `#offset[dx][dy][dz]` | Shifted, at most 128 blocks. |
| `#spread[dx][dy][dz]` | Each block shifted at random within these distances, at most 128 each. Where two land on one block, the one from further up wins, then from further south, then from further east. |
| `#rotate[x][y][z]` | Turned in degrees, as `//rotate`, which takes them in the order y, x, z. |
| `#scale[x][y][z]` | Larger or smaller, 0.1 to 16 times; a block becomes several. |
| `#pattern[p]` | This pattern in place of whatever block is placed. |
| `#linear[t1,t2,…]` | The transforms in turn, `#linear3d[t1,t2,…][sx=1][sy=1][sz=1]` (`#l3d`) in diagonal stripes, as the patterns of these names (3.3). |
| `t1,t2`, `30%t1,70%t2` | One of them at random for each block. |
| `t1&t2` | First the one, then the other. |

- Each named one takes a further transform as its last argument, which comes after it: `#offset[0][5][0][#rotate[0][90][0]]` is `#offset[0][5][0]&#rotate[0][90][0]`. A text has at most 16.
- **Center:** `#rotate` and `#scale` turn and stretch around the block that was clicked, for commands around the placement position (2.4). The middle of that block stays where it is. The console needs a place chosen with `/placement`.
- **What looks where:** the mask and the pattern of the command look at the place a block comes from. `/mask`, `/smask`, the global masks, protection, limits and history look at the place where it lands. So `//undo` restores exactly what has changed.
- **Everything an edit places is moved**, also blocks that are already there: a `//paste` onto itself gives a second copy at the other place. The place a block comes from stays as it is.
- **Several on one block:** of the transforms in a list the later one wins.
- **Data** of blocks goes along. Where one block becomes several, only one of them keeps it; other containers would double their items, so they become air. Biomes go along too.
- **Not transformed:** undo and redo, entities, commands that only read (`//copy`, `//count`), the glass below a player (4.4) and orders of other plugins.
- **Limits:** `max-volume` counts what `#scale` makes of the region, `max-brush-radius` what it makes of a brush, and so does the question before large edits. An edit that would have to read more than 65,536 chunks at once is refused, and so is a formula with `gmegabuf`, which works in a fixed order.
- A transform is read again for each edit, as the global masks (18); random choices are others each time.
