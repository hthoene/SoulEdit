//! What an edit knows besides the text of a pattern or mask.

use std::cell::{Cell, OnceCell};
use std::fmt::Debug;
use std::io;
use std::sync::Arc;

use crate::common::biome::BiomeTable;
use crate::common::nbt::EncodedCompound;
use crate::common::pos::BlockBox;
use crate::common::random::PositionRandom;
use crate::common::section::{BlockSet, SectionContent};
use crate::common::shape::Shape;
use crate::common::shared::Shared;
use crate::common::state::{OldNumbers, StateId, StateSet, StateTable};

/// What the texts of one edit refer to. All patterns and masks of an edit are read with the same
/// one, so that their random choices are independent of each other.
#[derive(Clone, Debug)]
pub struct Context {
    /// The block states.
    pub states: Arc<StateTable>,
    /// The biomes.
    pub biomes: Arc<BiomeTable>,
    /// The ids of all kinds of entities, for spawners.
    pub entity_types: Arc<[Box<str>]>,
    /// A box around the blocks the edit may change: where `#linear` and `#clipboard` begin.
    pub area: BlockBox,
    /// The selection at the time of the edit.
    pub selection: Option<Arc<dyn Shape>>,
    /// The state of the block that was clicked with a tool or brush. To check a text that is only
    /// set, any state will do.
    pub clicked: Option<StateId>,
    /// What was there when the text was set.
    pub captured: Captured,
    /// Whether block entity data may be given.
    pub allows_data: bool,
    /// The states a pattern may not name.
    pub forbidden: StateSet,
    /// What the expressions of the edit have in common. Tells whether one of them has failed.
    pub shared: Arc<Shared>,
    old_numbers: OnceCell<Arc<OldNumbers>>,
    random: PositionRandom,
    branches: Cell<u64>,
}

/// What a text refers to at the moment it is set. For a command that is the moment it runs, for a
/// global mask or the settings of a brush the moment they are given.
#[derive(Clone, Debug, Default)]
pub struct Captured {
    /// The block of the item in the main hand.
    pub hand: Option<BlockContent>,
    /// The block of the item in the off hand.
    pub off_hand: Option<BlockContent>,
    /// The blocks of the items in the hotbar.
    pub slots: [Option<BlockContent>; 9],
    /// The block at the first position of the selection.
    pub first_position: Option<BlockContent>,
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

/// A box of blocks that is not in the world, such as a clipboard: to be pasted or repeated.
pub trait Tile: Debug + Send + Sync {
    /// Blocks along x, y and z, each at least 1.
    fn size(&self) -> [u32; 3];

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
            biomes,
            entity_types: Arc::new([]),
            area,
            selection: None,
            clicked: None,
            captured: Captured::default(),
            allows_data: true,
            forbidden: StateSet::new(),
            shared: Arc::default(),
            old_numbers: OnceCell::new(),
            random: PositionRandom::new(seed),
            branches: Cell::new(0),
        }
    }

    /// Random numbers for one place in the texts of the edit, independent of all others.
    pub fn random(&self) -> PositionRandom {
        let branch = self.branches.get();
        self.branches.set(branch.wrapping_add(1));
        self.random.branch(branch)
    }

    /// The numbers the blocks had before Minecraft 1.13.
    pub fn old_numbers(&self) -> Arc<OldNumbers> {
        let numbers = self
            .old_numbers
            .get_or_init(|| Arc::new(OldNumbers::new(&self.states)));
        Arc::clone(numbers)
    }

    /// The block at a named place.
    pub fn held(&self, held: Held) -> Option<&BlockContent> {
        let captured = &self.captured;
        match held {
            Held::Hand => captured.hand.as_ref(),
            Held::OffHand => captured.off_hand.as_ref(),
            Held::Slot(number) => {
                let slot = usize::from(number).checked_sub(1)?;
                captured.slots.get(slot)?.as_ref()
            }
            Held::FirstPosition => captured.first_position.as_ref(),
        }
    }
}
