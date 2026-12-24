//! Edits, how far they are, and taking them back.

use soulkit_api::orders::new_id;
use soulkit_api::sdk::{BlockPos, Ctx, Result as SdkResult, Uuid};
use soulkit_api::{Event, Fault, Function, Orders, Outcome, Shape, Taken, record, words};

use crate::SOULEDIT;
use crate::clipboard::{About, Placed};

words! {
    /// What an edit does.
    pub enum Step {
        /// Puts `pattern` on the blocks of `area`, or only on those that `mask` matches.
        Set = "set",
        /// Puts `clipboard` into `world`, its origin at `at`.
        Paste = "paste",
        /// Puts `sections` into `world`.
        Blocks = "blocks",
    }
}

words! {
    /// An axis of the world.
    pub enum Axis {
        /// From west to east.
        X = "x",
        /// From below to above.
        Y = "y",
        /// From north to south.
        Z = "z",
    }
}

words! {
    /// Whose history an edit goes into, and so who can take it back.
    pub enum Whose {
        /// That of the calling plugin: `edit.undo` takes it back.
        Plugin = "plugin",
        /// That of the player: `//undo` takes it back.
        Player = "player",
        /// Nobody's. The fastest, and there is no way back.
        Nobody = "none",
    }
}

record! {
    /// An edit. [`Edit::set`], [`Edit::paste`] and [`Edit::blocks`] make one.
    ///
    /// A plugin has no hands, no place and no selection, also when there is a player: in patterns and
    /// masks its area stands for the selection, distances count from the lowest corner of it, and
    /// `hand` or `pos1` cannot be read. Permissions of players are not asked.
    #[non_exhaustive]
    pub struct Edit {
        /// The id of the order: a random UUID the caller makes up. The same one again does nothing.
        id: Uuid,
        /// What to do.
        r#do: Step,
        /// Where. Only with `set`, which needs it.
        area: Option<Shape>,
        /// The new blocks, as players type them: `stone`, `50%stone,dirt`, `#simplex[5][…]`. Only with
        /// `set`, which needs it.
        pattern: Option<String>,
        /// With `set`: which blocks to replace, as players type it: `air`, `!#solid`, `=y<64`. With
        /// `paste`: which blocks of the clipboard to paste, as with `//paste -m`. Missing: all.
        mask: Option<String>,
        /// The name of a clipboard of the calling plugin. `paste` needs it; with `set` it is what
        /// `#clipboard` means in the texts.
        clipboard: Option<String>,
        /// The id of the world, for `paste` and `blocks`.
        world: Option<String>,
        /// Where the origin of the clipboard comes to lie, for `paste`.
        at: Option<BlockPos>,
        /// For `paste`: mirrors the clipboard along this axis, before it is turned.
        flip: Option<Axis>,
        /// For `paste`: turns the clipboard about its origin and the vertical axis, by any number of
        /// degrees, clockwise seen from above, as `//rotate`. Missing: not at all.
        turn: Option<f64>,
        /// For `paste`: whether the air in the clipboard is pasted. Missing: `true`.
        air: Option<bool>,
        /// For `paste`: whether its entities are. Missing: `false`.
        entities: Option<bool>,
        /// For `paste`: whether its biomes are. Missing: `false`.
        biomes: Option<bool>,
        /// The blocks, for `blocks`: 1 to 100 sections, each place once. A block that takes data, such
        /// as a chest, is empty afterwards. For more, fill a clipboard and paste it.
        sections: Option<Vec<Placed>>,
        /// For whom the edit is. They have to be in the game. Their limits hold, and the next fields
        /// have other defaults.
        player: Option<Uuid>,
        /// Whether to leave out what the player may not change, such as the region of somebody else.
        /// Missing: `true` with a player. Without one it cannot be `true`.
        protect: Option<bool>,
        /// Whether the player pays for the blocks with items, as for their own edits. Missing: `true`
        /// with a player. Without one it cannot be `true`. Nobody pays unless the settings of
        /// `SoulEdit` have players pay.
        pay: Option<bool>,
        /// The most blocks it may change; then it ends with `limit`. It only lowers the limit of the
        /// player, or without one that of the settings, and never lifts it.
        limit: Option<u64>,
        /// Who can take it back. Missing: `player` with a player, otherwise `plugin`.
        history: Option<Whose>,
        /// Whether the player reads how it went, as after a command. Needs a player.
        tell: bool = false,
    }
}

impl Edit {
    fn new(step: Step) -> Self {
        Self {
            id: new_id(),
            r#do: step,
            area: None,
            pattern: None,
            mask: None,
            clipboard: None,
            world: None,
            at: None,
            flip: None,
            turn: None,
            air: None,
            entities: None,
            biomes: None,
            sections: None,
            player: None,
            protect: None,
            pay: None,
            limit: None,
            history: None,
            tell: false,
        }
    }

    /// Puts a pattern on an area, with a new id.
    pub fn set(area: Shape, pattern: impl Into<String>) -> Self {
        Self {
            area: Some(area),
            pattern: Some(pattern.into()),
            ..Self::new(Step::Set)
        }
    }

    /// Pastes a clipboard of this plugin with its origin at a block, with a new id. Without its
    /// entities and biomes.
    pub fn paste(clipboard: impl Into<String>, world: impl Into<String>, at: BlockPos) -> Self {
        Self {
            clipboard: Some(clipboard.into()),
            world: Some(world.into()),
            at: Some(at),
            ..Self::new(Step::Paste)
        }
    }

    /// Puts sections into a world, with a new id: 1 to [`MOST_SECTIONS`](crate::clipboard::MOST_SECTIONS), together below 1 MiB.
    pub fn blocks(world: impl Into<String>, sections: Vec<Placed>) -> Self {
        Self {
            world: Some(world.into()),
            sections: Some(sections),
            ..Self::new(Step::Blocks)
        }
    }

    /// Pastes the clipboard turned by so many degrees about the vertical axis, clockwise seen from
    /// above.
    #[must_use]
    pub fn turned(self, degrees: f64) -> Self {
        let turn = Some(degrees);
        Self { turn, ..self }
    }

    /// Pastes the clipboard mirrored along an axis, before it is turned.
    #[must_use]
    pub fn flipped(self, axis: Axis) -> Self {
        let flip = Some(axis);
        Self { flip, ..self }
    }

    /// Leaves the world as it is where the clipboard has air.
    #[must_use]
    pub fn without_air(self) -> Self {
        let air = Some(false);
        Self { air, ..self }
    }

    /// Pastes the entities of the clipboard too.
    #[must_use]
    pub fn with_entities(self) -> Self {
        let entities = Some(true);
        Self { entities, ..self }
    }

    /// Pastes the biomes of the clipboard too.
    #[must_use]
    pub fn with_biomes(self) -> Self {
        let biomes = Some(true);
        Self { biomes, ..self }
    }

    /// What `#clipboard` means in the pattern and the mask of [`set`](Self::set).
    #[must_use]
    pub fn clipboard(self, name: impl Into<String>) -> Self {
        let clipboard = Some(name.into());
        Self { clipboard, ..self }
    }

    /// Only blocks that this mask matches: of the world with [`set`](Self::set), of the clipboard with
    /// [`paste`](Self::paste).
    #[must_use]
    pub fn replacing(self, mask: impl Into<String>) -> Self {
        let mask = Some(mask.into());
        Self { mask, ..self }
    }

    /// For this player: it leaves out what they may not change, their limits hold, and their `//undo`
    /// takes it back. What follows can change each of these.
    #[must_use]
    pub fn player(self, player: Uuid) -> Self {
        let player = Some(player);
        Self { player, ..self }
    }

    /// Whether to leave out what the player may not change.
    #[must_use]
    pub fn protect(self, protect: bool) -> Self {
        let protect = Some(protect);
        Self { protect, ..self }
    }

    /// Whether the player pays for the blocks where players pay for their own edits.
    #[must_use]
    pub fn pay(self, pay: bool) -> Self {
        let pay = Some(pay);
        Self { pay, ..self }
    }

    /// Ends after so many changed blocks.
    #[must_use]
    pub fn limit(self, blocks: u64) -> Self {
        let limit = Some(blocks);
        Self { limit, ..self }
    }

    /// Who can take it back.
    #[must_use]
    pub fn history(self, whose: Whose) -> Self {
        let history = Some(whose);
        Self { history, ..self }
    }

    /// The player reads how it went.
    #[must_use]
    pub fn tell(self) -> Self {
        Self { tell: true, ..self }
    }

    /// Orders it and answers its id. `end` runs once, when it is over; for that
    /// [`EDITS`] has to listen. After an error it does not run.
    ///
    /// If the error [is unclear](Fault::is_unclear), start the same edit again: it is not carried out
    /// twice.
    pub fn start(
        &self,
        ctx: &Ctx<'_>,
        end: impl FnOnce(&Ctx<'_>, Outcome<Done>) -> SdkResult<()> + Send + 'static,
    ) -> Result<Uuid, Fault> {
        EDITS.start(ctx, &START, self.id, self.clone(), end)?;
        Ok(self.id)
    }
}

record! {
    /// Takes an edit back, or repeats it.
    pub struct Again {
        /// The id of this order, a new one.
        id: Uuid,
        /// The id of the edit. It has to be in the history of the calling plugin, where edits of
        /// earlier runs of the server are too.
        edit: Uuid,
    }
}

/// Takes an edit of this plugin back, whichever it is, and answers the id of this order. `end` runs
/// once, as with [`Edit::start`]. If the edit is taken back already, that is done with 0 blocks.
pub fn undo(
    ctx: &Ctx<'_>,
    edit: Uuid,
    end: impl FnOnce(&Ctx<'_>, Outcome<Done>) -> SdkResult<()> + Send + 'static,
) -> Result<Uuid, Fault> {
    again(ctx, &UNDO, edit, end)
}

/// Repeats an edit that was taken back, as long as the plugin has made no new one since.
pub fn redo(
    ctx: &Ctx<'_>,
    edit: Uuid,
    end: impl FnOnce(&Ctx<'_>, Outcome<Done>) -> SdkResult<()> + Send + 'static,
) -> Result<Uuid, Fault> {
    again(ctx, &REDO, edit, end)
}

fn again(
    ctx: &Ctx<'_>,
    function: &Function<Again, Taken<Done>>,
    edit: Uuid,
    end: impl FnOnce(&Ctx<'_>, Outcome<Done>) -> SdkResult<()> + Send + 'static,
) -> Result<Uuid, Fault> {
    let id = new_id();
    EDITS.start(ctx, function, id, Again { id, edit }, end)?;
    Ok(id)
}

record! {
    /// Which order is meant.
    pub struct Which {
        /// Its id.
        id: Uuid,
    }
}

words! {
    /// How far an order is.
    pub enum State {
        /// It has not begun. Others are before it.
        Waiting = "waiting",
        /// It has.
        Running = "running",
        /// It is over.
        Ended = "ended",
    }
}

record! {
    /// How far an order is.
    #[non_exhaustive]
    pub struct Progress {
        /// Whether it waits, runs or is over.
        state: State,
        /// Blocks changed so far, counted once a second.
        changed: u64,
        /// Chunks that are done.
        done: u64,
        /// Chunks there are; 0 as long as that is not known.
        chunks: u64,
        /// Once it is over: how it ended, as the event says it.
        end: Option<Done>,
    }
}

impl Progress {
    /// An order that has changed so many blocks, and done so many of its chunks.
    pub const fn new(state: State, changed: u64, [done, chunks]: [u64; 2]) -> Self {
        Self {
            state,
            changed,
            done,
            chunks,
            end: None,
        }
    }

    /// An order that is over.
    pub const fn ended(end: Done) -> Self {
        Self {
            state: State::Ended,
            changed: end.changed,
            done: 0,
            chunks: 0,
            end: Some(end),
        }
    }
}

words! {
    /// What an order was about.
    pub enum Kind {
        /// An edit that sets blocks.
        Set = "set",
        /// An edit that pastes a clipboard.
        Paste = "paste",
        /// An edit that puts sections into a world.
        Blocks = "blocks",
        /// Copying an area into a clipboard.
        Copy = "copy",
        /// Loading a clipboard.
        Load = "load",
        /// Saving one.
        Save = "save",
        /// Taking an edit back.
        Undo = "undo",
        /// Repeating one.
        Redo = "redo",
    }
}

words! {
    /// How an order has ended. What was changed before stays, and the history has it.
    pub enum End {
        /// Complete, or there was nothing to do.
        Done = "done",
        /// Somebody has cancelled it: the calling plugin, or the player whose `//undo` it is for.
        Cancelled = "cancelled",
        /// It has changed as many blocks as it may.
        Limit = "limit",
        /// The server or `SoulEdit` has stopped.
        Stopped = "stopped",
        /// Something went wrong, as `text` says.
        Failed = "failed",
    }
}

record! {
    /// An order is over.
    #[non_exhaustive]
    pub struct Done {
        /// Its id.
        id: Uuid,
        /// The plugin that gave it.
        plugin: String,
        /// The player it was for.
        player: Option<Uuid>,
        /// What it was about.
        kind: Kind,
        /// How it has ended.
        end: End,
        /// What went wrong, in English for a log. With `done`: what of a file did not come along.
        text: Option<String>,
        /// Blocks it has changed.
        changed: u64,
        /// Blocks it has left out because the player may not change them.
        left_out: u64,
        /// Items the player lacked, for blocks it has left out therefore.
        unpaid: u64 = 0,
        /// Chunks it has left out because they were never generated and the settings forbid that, or
        /// could not be loaded.
        not_loaded: u64,
        /// The time from its beginning, in milliseconds.
        took_ms: u64,
        /// The clipboard, after `clipboard.load` and `clipboard.copy`.
        clipboard: Option<About>,
        /// The file with its extension, after `clipboard.load` and `clipboard.save`.
        file: Option<String>,
    }
}

impl Done {
    /// The end of the order `id` of `plugin`, without what else there is to say of it.
    pub const fn new(id: Uuid, plugin: String, kind: Kind, end: End) -> Self {
        Self {
            id,
            plugin,
            player: None,
            kind,
            end,
            text: None,
            changed: 0,
            left_out: 0,
            unpaid: 0,
            not_loaded: 0,
            took_ms: 0,
            clipboard: None,
            file: None,
        }
    }
}

words! {
    /// What a text is.
    pub enum TextKind {
        /// New blocks.
        Pattern = "pattern",
        /// Which blocks are meant.
        Mask = "mask",
    }
}

record! {
    /// A text to be looked at.
    pub struct Text {
        /// What it is.
        kind: TextKind,
        /// The text.
        text: String,
    }
}

/// Whether a pattern or mask can be read. For texts of an operator or a player, before an edit needs
/// them; without a selection and a place, as in [`Edit`].
pub const CHECK: Function<Text, ()> = Function::open(
    "text.check",
    "Whether a pattern or mask can be read; refused with `unreadable` if not.",
);

/// Orders an edit; [`Edit::start`] calls it.
pub const START: Function<Edit, Taken<Done>> = Function::change(
    "edit.start",
    "Orders an edit. The event `souledit:done` tells the end.",
);

/// How far an order is, also an undo or redo.
pub const GET: Function<Which, Progress> = Function::restricted(
    "edit.get",
    "How far an order of the calling plugin is, or how it ended. Also for undo and redo.",
);

/// Ends an order early. What it has changed stays, and can be taken back. The answer says how far it
/// is; the end comes a moment later, as that of any order.
pub const CANCEL: Function<Which, Progress> = Function::change(
    "edit.cancel",
    "Ends an order early, and no other one. What it has changed stays and can be taken back. The \
     answer is that of `edit.get`; the event tells the end.",
);

/// Takes an edit back; [`undo`] calls it.
pub const UNDO: Function<Again, Taken<Done>> = Function::change(
    "edit.undo",
    "Takes an edit back, whichever one of the calling plugin it is. What later edits have put on the \
     same blocks is replaced as well. The event tells the end: `done` with 0 blocks if the edit is \
     taken back already, `failed` if the history does not have it.",
);

/// Repeats an edit; [`redo`] calls it.
pub const REDO: Function<Again, Taken<Done>> = Function::change(
    "edit.redo",
    "Repeats an edit that was taken back. A new edit in the history ends this possibility.",
);

/// An order is over.
pub const DONE: Event<Done> = Event::new(
    "souledit:done",
    "An order of a plugin is over. Edits of players do not appear here.",
);

/// The orders of this plugin. `EDITS.listen(load)?` in `load` hears their ends.
pub static EDITS: Orders<Done> = Orders::new(&SOULEDIT, DONE, |done| done.id);
