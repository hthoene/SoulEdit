//! What an edit knows besides the text of a pattern or mask.

use std::cell::{Cell, OnceCell};
use std::fmt::Debug;
use std::io;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::common::biome::BiomeTable;
use crate::common::coordinates::Coordinates;
use crate::common::marks::{Layer, Marks};
use crate::common::nbt::EncodedCompound;
use crate::common::pos::{BlockBox, BlockPos};
use crate::common::random::PositionRandom;
use crate::common::section::{BlockSet, SectionContent};
use crate::common::shape::Shape;
use crate::common::shared::Shared;
use crate::common::state::{BlockColors, Matching, OldNumbers, StateId, StateSet, StateTable};
use crate::common::tables::Placeable;
use crate::foreign::Others;
use crate::op::{Builds, Stamp};

/// What the texts of one edit refer to. All patterns and masks of an edit are read with the same
/// one, so that their random choices are independent of each other.
#[derive(Clone, Debug)]
pub struct Context {
    /// The block states.
    pub states: Arc<StateTable>,
    /// The colours of the blocks.
    pub colors: Arc<BlockColors>,
    /// The biomes.
    pub biomes: Arc<BiomeTable>,
    /// The ids of all kinds of entities, for spawners.
    pub entity_types: Arc<[Box<str>]>,
    /// What the generator can place, by its ids.
    pub placeable: Arc<Placeable>,
    /// A box around the blocks the edit may change: where `#linear` and `#clipboard` begin.
    pub area: BlockBox,
    /// The selection at the time of the edit.
    pub selection: Option<Arc<dyn Shape>>,
    /// The state of the block that was clicked with a tool or brush. To check a text that is only
    /// set, any state will do.
    pub clicked: Option<StateId>,
    /// Where distances and `#relative` count from: the clicked block or, for a command, the place
    /// where the sender builds. To check a text that is only set, any block will do.
    pub origin: Option<BlockPos>,
    /// What was there when the text was set.
    pub captured: Captured,
    /// What the brush or tool has done so far, for `#buffer`.
    pub marks: Option<Arc<Marks>>,
    /// Whether the edit is only rehearsed and leaves no marks.
    pub is_rehearsal: bool,
    /// Whether block entity data may be given.
    pub allows_data: bool,
    /// The builds the patterns of the edit place as a whole; `None` where nobody puts them there.
    pub stamps: Option<Arc<Mutex<Vec<Stamp>>>>,
    /// The builds from files that were read already.
    pub builds: Builds,
    /// What other plugins have added to patterns and masks.
    pub foreign: Option<Others>,
    /// The states a pattern may not name.
    pub forbidden: StateSet,
    /// What the expressions of the edit have in common. Tells whether one of them has failed.
    pub shared: Arc<Shared>,
    /// Whether noise has the same patches in every edit, so that neighbouring edits fit together.
    pub has_fixed_noise: bool,
    coordinates: Cell<Coordinates>,
    is_elsewhere: Cell<bool>,
    old_numbers: OnceCell<Arc<OldNumbers>>,
    random: PositionRandom,
    branches: Cell<u64>,
    layers: Cell<u32>,
}

/// What a text refers to at the moment it is set. For a command that is the moment it runs, for a
/// global mask or the settings of a brush the moment they are given.
#[derive(Clone, Debug, Default)]
pub struct Captured {
    /// The blocks the player holds and the one at the first position.
    pub blocks: HeldBlocks,
    /// The selection.
    pub selection: Option<Arc<dyn Shape>>,
    /// The clipboard.
    pub clipboard: Option<Arc<dyn Tile>>,
}

/// A block with its data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockContent {
    /// Its state.
    pub state: StateId,
    /// The data of its block entity.
    pub data: Option<EncodedCompound>,
}

/// Where a block comes from that is named by its place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held {
    /// The main hand.
    Hand,
    /// The off hand.
    OffHand,
    /// A slot of the hotbar, 1 to 9.
    Slot(u8),
    /// The first position of the selection.
    FirstPosition,
}

impl Held {
    /// The place with this name.
    pub fn named(name: &str) -> Option<Self> {
        let places = [
            ("hand", Self::Hand),
            ("offhand", Self::OffHand),
            ("pos1", Self::FirstPosition),
        ];
        let is_named = |(place, _): &&(&str, Self)| name.eq_ignore_ascii_case(place);
        if let Some(&(_, held)) = places.iter().find(is_named) {
            return Some(held);
        }
        let (word, slot) = name.split_at_checked(4)?;
        let slot = word.eq_ignore_ascii_case("slot").then(|| slot.parse())?;
        let slot = slot.ok().filter(|slot| (1..=9).contains(slot))?;
        Some(Self::Slot(slot))
    }

    /// All places a pattern or mask may name. The text can also mean something else by the word.
    pub fn named_in(text: &str) -> impl Iterator<Item = Self> + '_ {
        let words = text.split(|c: char| !c.is_ascii_alphanumeric() && c != '_');
        words.filter_map(Self::named)
    }
}

/// Why there is no block at a named place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoBlock {
    /// Nothing is there, or an item that places no block.
    Empty,
    /// Who gives the text has no hands.
    NoPlayer,
    /// The world there cannot be read now.
    OutOfReach,
}

/// The blocks at the places a text names. Whoever reads a text looks them up before, so that
/// nothing is asked for that no text names. The lock lets saved brushes be shared between threads;
/// it is taken once for a name in a text, never for a block of an edit.
#[derive(Debug, Default)]
pub struct HeldBlocks(Mutex<Vec<FoundBlock>>);

type FoundBlock = (Held, Result<BlockContent, NoBlock>);

impl HeldBlocks {
    fn all(&self) -> MutexGuard<'_, Vec<FoundBlock>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The block at a place.
    pub fn get(&self, held: Held) -> Result<BlockContent, NoBlock> {
        let blocks = self.all();
        let found = blocks.iter().find(|(place, _)| *place == held);
        found.map_or(Err(NoBlock::Empty), |(_, block)| block.clone())
    }

    /// Notes the block at a place, unless it is known already.
    pub fn look_up(&self, held: Held, find: impl FnOnce() -> Result<BlockContent, NoBlock>) {
        let is_known = self.all().iter().any(|(place, _)| *place == held);
        if !is_known {
            let found = find();
            self.all().push((held, found));
        }
    }

    /// Takes the blocks `text` names from `now` and drops those that `all` does not name.
    pub fn renew(&mut self, text: &str, now: &Self, all: &str) {
        let blocks = self.0.get_mut().unwrap_or_else(PoisonError::into_inner);
        blocks.retain(|(held, _)| {
            Held::named_in(all).any(|named| named == *held)
                && Held::named_in(text).all(|named| named != *held)
        });
        for held in Held::named_in(text) {
            self.look_up(held, || now.get(held));
        }
    }
}

impl Clone for HeldBlocks {
    fn clone(&self) -> Self {
        Self(Mutex::new(self.all().clone()))
    }
}

/// A box of blocks that is not in the world, such as a clipboard: to be pasted or repeated.
pub trait Tile: Debug + Send + Sync {
    /// Blocks along x, y and z, each at least 1.
    fn size(&self) -> [u32; 3];

    /// Where its lowest corner lay in the world it comes from.
    fn place(&self) -> BlockPos;

    /// Puts blocks and block entities into `new` for the blocks of `set`. `from` tells for each
    /// axis which coordinate in the box, counted from its lowest corner, the 16 coordinates of the
    /// section stand for; those of blocks in `set` lie inside. What is not part of the tile
    /// stays as it is, and so do biomes that are there already. Fails if a part of the tile that
    /// lies on disk cannot be read.
    fn fill(
        &self,
        from: &[[i32; 16]; 3],
        set: &BlockSet,
        new: &mut SectionContent,
    ) -> io::Result<()>;
}

impl Context {
    /// A context without a player: no selection, nothing held or clicked, everything allowed.
    /// The same seed gives the same random choices.
    pub fn new(
        states: Arc<StateTable>,
        biomes: Arc<BiomeTable>,
        area: BlockBox,
        seed: u64,
    ) -> Self {
        Self {
            states,
            colors: Arc::default(),
            biomes,
            entity_types: Arc::new([]),
            placeable: Arc::default(),
            area,
            selection: None,
            clicked: None,
            origin: None,
            captured: Captured::default(),
            marks: None,
            is_rehearsal: false,
            stamps: None,
            builds: Builds::default(),
            allows_data: true,
            foreign: None,
            forbidden: StateSet::new(),
            shared: Arc::default(),
            has_fixed_noise: true,
            coordinates: Cell::new(Coordinates::WORLD),
            is_elsewhere: Cell::new(false),
            old_numbers: OnceCell::new(),
            random: PositionRandom::new(seed),
            branches: Cell::new(0),
            layers: Cell::new(0),
        }
    }

    /// The same for texts that are read apart from the others of the edit, whose random choices they
    /// do not repeat.
    #[must_use]
    pub fn apart(&self) -> Self {
        let apart = self.clone();
        apart.branches.set(1 << 32);
        apart
    }

    /// Random numbers for one place in the texts of the edit, independent of all others.
    pub fn random(&self) -> PositionRandom {
        let branch = self.branches.get();
        self.branches.set(branch.wrapping_add(1));
        let random = self.random.branch(branch);
        random.hiding(self.coordinates.get().hidden)
    }

    /// Where the noise of the edit comes from.
    pub fn noise(&self) -> PositionRandom {
        if self.has_fixed_noise {
            PositionRandom::new(0)
        } else {
            self.random()
        }
    }

    /// The coordinates that count at the place of the text that is read now.
    pub fn coordinates(&self) -> Coordinates {
        self.coordinates.get()
    }

    /// Changes the coordinates for what `read` reads.
    pub(crate) fn with_coordinates<T>(
        &self,
        coordinates: Coordinates,
        read: impl FnOnce() -> T,
    ) -> T {
        let before = self.coordinates.replace(coordinates);
        let result = read();
        self.coordinates.set(before);
        result
    }

    /// Whether what is read now is asked for other places than those it fills.
    pub(crate) fn is_elsewhere(&self) -> bool {
        self.is_elsewhere.get()
    }

    /// Notes that for what `read` reads.
    pub(crate) fn elsewhere<T>(&self, read: impl FnOnce() -> T) -> T {
        let before = self.is_elsewhere.replace(true);
        let result = read();
        self.is_elsewhere.set(before);
        result
    }

    /// The builds that the patterns read so far place, in the order of their numbers.
    pub fn take_stamps(&self) -> Vec<Stamp> {
        let stamps = self.stamps.as_ref();
        stamps.map_or_else(Vec::new, |stamps| {
            std::mem::take(&mut *stamps.lock().unwrap_or_else(PoisonError::into_inner))
        })
    }

    /// What the next `#buffer` of the text has done so far, if somebody keeps that.
    pub(crate) fn layer(&self) -> Option<Layer> {
        let marks = self.marks.as_ref()?;
        let number = self.layers.get();
        self.layers.set(number.wrapping_add(1));
        Some(if self.is_rehearsal {
            Marks::look(marks, number)
        } else {
            Marks::layer(marks, number)
        })
    }

    /// What the edit may put for a colour, blocks that look at most so uneven.
    pub fn matching(&self, max_unevenness: u8) -> Matching {
        Matching {
            table: Arc::clone(&self.states),
            colors: Arc::clone(&self.colors),
            max_unevenness,
            forbidden: self.forbidden.clone(),
        }
    }

    /// The numbers the blocks had before Minecraft 1.13.
    pub fn old_numbers(&self) -> Arc<OldNumbers> {
        let numbers = self
            .old_numbers
            .get_or_init(|| Arc::new(OldNumbers::new(&self.states)));
        Arc::clone(numbers)
    }

    /// The block at a named place.
    pub fn held(&self, held: Held) -> Result<BlockContent, NoBlock> {
        self.captured.blocks.get(held)
    }
}
