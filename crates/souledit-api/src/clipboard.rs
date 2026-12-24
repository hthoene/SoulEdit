//! Clipboards of the calling plugin: loaded, copied, or put together by the section.
//!
//! A clipboard has a name. Only the plugin that has made it can use it, and it is there from the end
//! of the order that loads or copies it, or from [`make`] on. One with the same name gives way. It
//! goes when nobody has used it for a while (`api.clipboard-minutes`, 10 minutes as the settings
//! come) or the plugin goes, so whoever needs it for longer loads it again, or saves it first.
//!
//! ```no_run
//! use souledit_api::sdk::{BlockPos, error, prelude::*};
//! use souledit_api::{Edit, Outcome, clipboard};
//!
//! /// Loads a house and pastes it, turned by a quarter.
//! fn build(ctx: &Ctx<'_>, at: BlockPos) -> Result<()> {
//!     clipboard::Load::file("house", "own:house").start(ctx, move |ctx, outcome| {
//!         let Outcome::Ended(done) = outcome else {
//!             return Ok(());
//!         };
//!         if done.end != souledit_api::End::Done {
//!             error!("no house: {}", done.text.unwrap_or_default());
//!             return Ok(());
//!         }
//!         let house = Edit::paste("house", "minecraft:overworld", at).turned(90.0);
//!         house.start(ctx, |_, _| Ok(()))?;
//!         Ok(())
//!     })?;
//!     Ok(())
//! }
//! # fn main() {}
//! ```

use std::ops::ControlFlow;

use soulkit_api::orders::new_id;
use soulkit_api::sdk::{BlockPos, Ctx, Result as SdkResult, Uuid};
use soulkit_api::{Bytes, Fault, Function, Outcome, Section, Shape, Taken, Value as _, record};

use crate::SOULEDIT;
use crate::edit::{Done, EDITS};

/// The most sections in one call.
pub const MOST_SECTIONS: usize = 100;
/// The most bytes of a schematic in a call. Larger ones come from a file.
pub const MOST_BYTES: usize = 1_000_000;

/// So many bytes of sections go into a call. The server lets 1 MiB through.
const AT_ONCE: usize = 900_000;

record! {
    /// Loads a schematic into a clipboard. [`Load::file`] and [`Load::bytes`] make one.
    #[non_exhaustive]
    pub struct Load {
        /// The id of the order, a new one.
        id: Uuid,
        /// The name the clipboard gets: 1 to 100 characters.
        name: String,
        /// The file, with or without its extension, in the folder for schematics of SoulEdit. With
        /// `own:` before it, in the folder of the calling plugin, `plugins/<plugin>`, which SoulEdit
        /// cannot reach as a WASM plugin. No name leads out of the two. Either this or `bytes`.
        file: Option<String>,
        /// The content of a schematic, at most 1000000 bytes.
        bytes: Option<Bytes>,
    }
}

record! {
    /// Saves a clipboard into a file. [`Save::new`] makes one.
    #[non_exhaustive]
    pub struct Save {
        /// The id of the order, a new one.
        id: Uuid,
        /// The name of the clipboard. Nothing more can be put into it afterwards.
        name: String,
        /// The file, as with `clipboard.load`. Its extension is added if it has none.
        file: String,
        /// The format, as with `//schem save`. Missing: `sponge.3`.
        format: Option<String>,
        /// Whether a file that is there already is replaced. Otherwise the order ends with `failed`.
        overwrite: bool = false,
    }
}

record! {
    /// Copies an area into a clipboard. [`Copy::new`] makes one.
    #[non_exhaustive]
    pub struct Copy {
        /// The id of the order, a new one.
        id: Uuid,
        /// The name the clipboard gets: 1 to 100 characters.
        name: String,
        /// What to copy. What lies above or below the world is left out.
        area: Shape,
        /// The block that comes to lie where it is pasted. Missing: the lowest corner.
        origin: Option<BlockPos>,
        /// Which blocks, as players type it; the others become air.
        mask: Option<String>,
        /// Whether entities are copied too.
        entities: bool = false,
        /// Whether biomes are.
        biomes: bool = false,
    }
}

record! {
    /// Begins a clipboard that is filled by the section.
    pub struct Make {
        /// Its name: 1 to 100 characters.
        name: String,
        /// Blocks along x, y and z, each at least 1.
        size: BlockPos,
        /// The block that comes to lie where it is pasted, counted from the lowest corner; it may lie
        /// outside. Missing: the lowest corner.
        origin: Option<BlockPos>,
    }
}

record! {
    /// A section of 16 x 16 x 16 blocks and its place.
    pub struct Placed {
        /// Its place, counted in sections: the lowest block is at 16 times these numbers.
        at: BlockPos,
        /// Its blocks.
        section: Section,
    }
}

record! {
    /// Fills sections of a clipboard.
    pub struct Put {
        /// Its name.
        name: String,
        /// At most 100, in any order. The lowest corner of the clipboard is at 0 0 0. A section that
        /// was there already is replaced, and blocks outside the clipboard do not count.
        sections: Vec<Placed>,
    }
}

record! {
    /// Asks for sections of a clipboard.
    pub struct Read {
        /// Its name.
        name: String,
        /// Where to go on: `next` of the last answer.
        after: u64 = 0,
    }
}

record! {
    /// A part of a clipboard.
    #[non_exhaustive]
    pub struct Part {
        /// Its sections that have a block, at most 100, with their places as in `clipboard.put`. A
        /// block that stays as it is belongs to no part of the clipboard.
        sections: Vec<Placed>,
        /// With what to go on as `after`. Missing in the last part.
        next: Option<u64>,
    }
}

impl Part {
    /// These sections, and where the next ones begin.
    pub const fn new(sections: Vec<Placed>, next: Option<u64>) -> Self {
        Self { sections, next }
    }
}

record! {
    /// Which clipboard is meant.
    pub struct Named {
        /// Its name.
        name: String,
    }
}

record! {
    /// A clipboard of the plugin and one of a player.
    pub struct Handed {
        /// The name of the plugin's.
        name: String,
        /// The player, who has to be in the game.
        player: Uuid,
    }
}

record! {
    /// What is known of a clipboard.
    #[non_exhaustive]
    pub struct About {
        /// Its name.
        name: String,
        /// Blocks along x, y and z, as it is turned.
        size: BlockPos,
        /// The block that comes to lie where it is pasted, counted from the lowest corner.
        origin: BlockPos,
        /// Its blocks, air included; what is no part of it does not count. 0 while it is open.
        blocks: u64,
        /// Its entities.
        entities: u64,
        /// Whether sections can still be put in.
        open: bool = false,
    }
}

impl About {
    /// A clipboard of this name and size, without what else there is to say of it.
    pub const fn new(name: String, size: BlockPos, origin: BlockPos) -> Self {
        Self {
            name,
            size,
            origin,
            blocks: 0,
            entities: 0,
            open: false,
        }
    }
}

record! {
    /// What was taken over from a player.
    #[non_exhaustive]
    pub struct TakenOver {
        /// It.
        clipboard: About,
        /// How many clipboards the player holds. Only the first one was taken.
        count: u64,
    }
}

impl TakenOver {
    /// This one of so many.
    pub const fn new(clipboard: About, count: u64) -> Self {
        Self { clipboard, count }
    }
}

record! {
    /// The clipboards of the plugin.
    #[non_exhaustive]
    pub struct All {
        /// By their names.
        clipboards: Vec<About>,
    }
}

impl All {
    /// These.
    pub const fn new(clipboards: Vec<About>) -> Self {
        Self { clipboards }
    }
}

impl Load {
    /// Loads a file.
    pub fn file(name: impl Into<String>, file: impl Into<String>) -> Self {
        Self {
            id: new_id(),
            name: name.into(),
            file: Some(file.into()),
            bytes: None,
        }
    }

    /// Loads a schematic that the plugin has, at most [`MOST_BYTES`].
    pub fn bytes(name: impl Into<String>, bytes: Vec<u8>) -> Self {
        Self {
            id: new_id(),
            name: name.into(),
            file: None,
            bytes: Some(Bytes(bytes)),
        }
    }

    /// Orders it and answers its id. `end` runs once, as with [`Edit::start`](crate::Edit::start).
    /// Its `text` can say what of the file did not come along, also if it ends with `done`.
    pub fn start(
        self,
        ctx: &Ctx<'_>,
        end: impl FnOnce(&Ctx<'_>, Outcome<Done>) -> SdkResult<()> + Send + 'static,
    ) -> Result<Uuid, Fault> {
        let id = self.id;
        EDITS.start(ctx, &LOAD, id, self, end)?;
        Ok(id)
    }
}

impl Save {
    /// Saves a clipboard into a new file.
    pub fn new(name: impl Into<String>, file: impl Into<String>) -> Self {
        Self {
            id: new_id(),
            name: name.into(),
            file: file.into(),
            format: None,
            overwrite: false,
        }
    }

    /// In this format.
    #[must_use]
    pub fn format(self, format: impl Into<String>) -> Self {
        let format = Some(format.into());
        Self { format, ..self }
    }

    /// Replaces the file if it is there.
    #[must_use]
    pub fn overwriting(self) -> Self {
        Self {
            overwrite: true,
            ..self
        }
    }

    /// Orders it and answers its id. `end` runs once, as with [`Edit::start`](crate::Edit::start).
    pub fn start(
        self,
        ctx: &Ctx<'_>,
        end: impl FnOnce(&Ctx<'_>, Outcome<Done>) -> SdkResult<()> + Send + 'static,
    ) -> Result<Uuid, Fault> {
        let id = self.id;
        EDITS.start(ctx, &SAVE, id, self, end)?;
        Ok(id)
    }
}

impl Copy {
    /// Copies the blocks of an area with their data.
    pub fn new(name: impl Into<String>, area: Shape) -> Self {
        Self {
            id: new_id(),
            name: name.into(),
            area,
            origin: None,
            mask: None,
            entities: false,
            biomes: false,
        }
    }

    /// The block that comes to lie where it is pasted.
    #[must_use]
    pub fn origin(self, origin: BlockPos) -> Self {
        let origin = Some(origin);
        Self { origin, ..self }
    }

    /// Only blocks that this mask matches; the others become air.
    #[must_use]
    pub fn only(self, mask: impl Into<String>) -> Self {
        let mask = Some(mask.into());
        Self { mask, ..self }
    }

    /// Entities too.
    #[must_use]
    pub fn with_entities(self) -> Self {
        Self {
            entities: true,
            ..self
        }
    }

    /// Biomes too.
    #[must_use]
    pub fn with_biomes(self) -> Self {
        Self {
            biomes: true,
            ..self
        }
    }

    /// Orders it and answers its id. `end` runs once, as with [`Edit::start`](crate::Edit::start).
    /// The copy shows the area as the orders before this one leave it; those that follow need not
    /// wait for it.
    pub fn start(
        self,
        ctx: &Ctx<'_>,
        end: impl FnOnce(&Ctx<'_>, Outcome<Done>) -> SdkResult<()> + Send + 'static,
    ) -> Result<Uuid, Fault> {
        let id = self.id;
        EDITS.start(ctx, &COPY, id, self, end)?;
        Ok(id)
    }
}

/// Begins a clipboard of this size that [`put`] fills. What nobody fills is no part of it: a paste
/// leaves the world as it is there. The first use of any other kind closes it.
pub fn make(
    ctx: &Ctx<'_>,
    name: impl Into<String>,
    size: BlockPos,
    origin: Option<BlockPos>,
) -> Result<About, Fault> {
    let name = name.into();
    SOULEDIT.call(ctx, &MAKE, Make { name, size, origin })
}

/// Fills any number of sections, with as many calls as that takes. After an error some of them can be
/// in; to put them in again does no harm.
pub fn put(
    ctx: &Ctx<'_>,
    name: &str,
    sections: impl IntoIterator<Item = Placed>,
) -> Result<(), Fault> {
    let mut sections = sections.into_iter().peekable();
    while sections.peek().is_some() {
        let (mut part, mut bytes) = (Vec::new(), 0);
        while let Some(next) = sections.next_if(|next| {
            bytes += next.size();
            part.is_empty() || part.len() < MOST_SECTIONS && bytes <= AT_ONCE
        }) {
            part.push(next);
        }
        let name = name.to_owned();
        let sections = part;
        SOULEDIT.call(ctx, &PUT, Put { name, sections })?;
    }
    Ok(())
}

/// Hands over each section that has a block, until one is enough. As the clipboard would be pasted,
/// with its lowest corner at 0 0 0. Data of blocks and entities are not in there.
pub fn read(
    ctx: &Ctx<'_>,
    name: &str,
    mut take: impl FnMut(Placed) -> ControlFlow<()>,
) -> Result<(), Fault> {
    let mut after = 0;
    loop {
        let name = name.to_owned();
        let part = SOULEDIT.call(ctx, &READ, Read { name, after })?;
        for section in part.sections {
            if take(section).is_break() {
                return Ok(());
            }
        }
        match part.next.filter(|&next| next > after) {
            Some(next) => after = next,
            None => return Ok(()),
        }
    }
}

/// Makes a clipboard that of a player, in place of all the player has. The plugin keeps it as well.
pub fn give(ctx: &Ctx<'_>, name: impl Into<String>, player: Uuid) -> Result<(), Fault> {
    let name = name.into();
    SOULEDIT.call(ctx, &GIVE, Handed { name, player })
}

/// Takes over the first clipboard of a player, as the player has turned it. The player keeps it.
/// Refused with `not-found` if there is none, or its copy is not over yet.
pub fn take(ctx: &Ctx<'_>, name: impl Into<String>, player: Uuid) -> Result<TakenOver, Fault> {
    let name = name.into();
    SOULEDIT.call(ctx, &TAKE, Handed { name, player })
}

/// All clipboards of this plugin.
pub fn list(ctx: &Ctx<'_>) -> Result<Vec<About>, Fault> {
    let all = SOULEDIT.call(ctx, &LIST, ())?;
    Ok(all.clipboards)
}

/// Lets go of a clipboard. Orders that use it go on, and one that is not there is no error.
pub fn forget(ctx: &Ctx<'_>, name: impl Into<String>) -> Result<(), Fault> {
    let name = name.into();
    SOULEDIT.call(ctx, &DROP, Named { name })
}

/// Loads a schematic; [`Load::start`] calls it.
pub const LOAD: Function<Load, Taken<Done>> = Function::change(
    "clipboard.load",
    "Loads a schematic into a clipboard. An order as `edit.start`: the event tells the end and what \
     the clipboard is like, and only then it is there. Files of one plugin come one after the other.",
);

/// Saves a clipboard; [`Save::start`] calls it.
pub const SAVE: Function<Save, Taken<Done>> = Function::change(
    "clipboard.save",
    "Saves a clipboard into a file. An order as `edit.start`.",
);

/// Copies an area; [`Copy::start`] calls it.
pub const COPY: Function<Copy, Taken<Done>> = Function::change(
    "clipboard.copy",
    "Copies an area of a world into a clipboard, with the data of blocks. An order as `edit.start`; \
     the clipboard is there when it has ended.",
);

/// Begins a clipboard; [`make()`] calls it.
pub const MAKE: Function<Make, About> = Function::change(
    "clipboard.make",
    "Begins a clipboard that `clipboard.put` fills. What nobody fills is no part of it: a paste leaves \
     the world as it is there.",
);

/// Fills a clipboard; [`put`] calls it.
pub const PUT: Function<Put, ()> = Function::change(
    "clipboard.put",
    "Fills sections of a clipboard from `clipboard.make`. Refused with `closed` once it was used \
     otherwise, and with `limit` if the memory for clipboards is full.",
);

/// Reads a clipboard; [`read`] calls it.
pub const READ: Function<Read, Part> = Function::restricted(
    "clipboard.read",
    "The blocks of a clipboard as it would be pasted, one part after another. Without data of blocks \
     and entities.",
);

/// Gives a clipboard to a player; [`give`] calls it.
pub const GIVE: Function<Handed, ()> = Function::change(
    "clipboard.give",
    "Makes a clipboard that of a player, in place of all the player has.",
);

/// Takes one over; [`take`] calls it.
pub const TAKE: Function<Handed, TakenOver> = Function::change(
    "clipboard.take",
    "Takes over the first clipboard of a player, as the player has turned it. The player keeps it.",
);

/// Tells of all clipboards; [`list`] calls it.
pub const LIST: Function<(), All> =
    Function::restricted("clipboard.list", "The clipboards of the calling plugin.");

/// Lets go of a clipboard; [`forget`] calls it.
pub const DROP: Function<Named, ()> = Function::change(
    "clipboard.drop",
    "Lets go of a clipboard. One that is not there is no mistake.",
);
