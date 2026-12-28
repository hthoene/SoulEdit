//! Operations: what an edit computes. The engine decides when and where.

mod biomes;
mod blend;
mod blots;
mod caves;
mod clipped;
mod collapse;
mod connected;
mod cracks;
mod deform;
mod dense;
mod detached;
mod drape;
mod entities;
mod fall;
mod fill;
mod flood;
mod flora;
mod forest;
mod generate;
mod given;
mod gravity;
mod hollow;
mod image;
mod joined;
mod layers;
mod lift;
mod masked;
mod morph;
mod moving;
mod naturalize;
mod ore;
mod overlay;
mod placement;
mod planning;
mod pull;
mod pumpkins;
mod reach;
mod relocated;
mod removal;
mod scatter;
mod search;
mod sequence;
mod smooth;
mod stamped;
mod surface;
mod survey;
mod terrain;
mod weather;
mod whole;

pub use biomes::{BiomeCount, BiomeShares};
pub use blend::Blend;
pub use blots::Blots;
pub use caves::{CaveNetwork, Caves, MAX_CAVE_PARTS, MAX_CAVE_SIZE, MAX_CAVES};
pub use clipped::Clipped;
pub use collapse::Collapse;
pub use connected::Connected;
pub use cracks::Cracks;
pub use deform::Deform;
pub use detached::Detached;
pub use drape::Drape;
pub use entities::{EntityOperation, SeveralEntities, Within};
pub use fall::FallingFill;
pub use fill::Fill;
pub use flood::{Flood, Reached, Steps, Through};
pub use flora::{Bed, Flora};
pub use forest::{Forest, TREE_AREA, TreePlanner, TreeSite};
pub use generate::{ByNumber, Generate};
pub use given::Given;
pub use gravity::Gravity;
pub use hollow::Hollow;
pub use image::Image;
pub use joined::{FoundOutline, NoOutline, Trace};
pub use layers::Layers;
pub use lift::Lift;
pub use morph::{Morph, Pass};
pub(crate) use moving::{empty_replaced, keep_data_once};
pub use naturalize::Naturalize;
pub use ore::{Lode, MAX_ATTEMPTS, MAX_ORE_SIZE, Ores};
pub use overlay::{Cover, Overlay};
pub use placement::{Placed, PlacementOperation};
pub use planning::{Outcome, Places, Planning};
pub use pull::Pull;
pub use pumpkins::Pumpkins;
pub use reach::Reach;
pub use relocated::TooScattered;
pub use removal::{EntityFilter, Removal};
pub use scatter::Scatter;
pub(crate) use scatter::choose;
pub(crate) use search::Walk;
pub use search::{CHUNKS_AT_ONCE, SearchOperation, SearchStep};
pub use sequence::Sequence;
pub use smooth::{Smooth, natural_ground, snowy_ground};
pub use stamped::{Builds, Named as NamedBuilds, ReadBuilds, Stamp, StampError, Stamper};
pub(crate) use survey::SECTIONS_AT_ONCE;
pub use survey::{Count, Extent, Look, StateCounts, Survey};
pub use terrain::{Generated, MOST_COPIED, Planned, Planner, Terrain, Trouble, Unsettled};
pub use weather::Weather;
pub use whole::{BoxOperation, NewSections};

use std::fmt::Debug;

use crate::common::pos::{BlockBox, ChunkPos, SectionPos};
use crate::common::section::{BlockSet, SectionContent};
use crate::common::shared::Failure;
use crate::world::OldWorld;

/// What an edit does, by the way it goes through the world.
#[derive(Debug)]
pub enum Operation {
    /// Each section on its own, in any order.
    Block(Box<dyn BlockOperation>),
    /// Each chunk as a whole, for work from the top down.
    Column(Box<dyn ColumnOperation>),
    /// First a way through the world of its own, then perhaps another operation.
    Search(Box<dyn SearchOperation>),
}

/// An operation that computes section by section. Called in the background, several at once.
pub trait BlockOperation: Debug + Send + Sync {
    /// The blocks it may change; the engine asks for no section outside.
    fn bounds(&self) -> BlockBox;

    /// The chunks it may change, if they are only a small part of those in the bounds; the engine
    /// then leaves out the others.
    fn chunks(&self) -> Option<Vec<ChunkPos>> {
        None
    }

    /// What it reads besides the section it computes.
    fn reach(&self) -> Reach;

    /// What went wrong while it was computed. From then on nothing it computes counts, and the
    /// engine ends the edit.
    fn failure(&self) -> Option<&Failure> {
        None
    }

    /// Computes one section. `new` starts as [`SectionContent::keep`]; only what changes has to
    /// be put in. Writing the old state again is allowed and counts as no change.
    fn compute(&self, at: SectionPos, old: &dyn OldWorld, new: &mut SectionContent);

    /// Whether a section can be computed again from the beginning after it was
    /// [put off](OldWorld::later). Not if something is kept from one section for others.
    fn can_repeat(&self) -> bool {
        true
    }

    /// Whether a section can take so long that the WASM build has to compute it in parts. Then
    /// [`compute_part`](Self::compute_part) for all blocks in turn, in any parts, has to give the
    /// same as `compute`.
    fn has_parts(&self) -> bool {
        false
    }

    /// Computes only the blocks of `part`. `new` holds what came of the parts before.
    fn compute_part(
        &self,
        at: SectionPos,
        old: &dyn OldWorld,
        _part: &BlockSet,
        new: &mut SectionContent,
    ) {
        self.compute(at, old, new);
    }
}

/// An operation that computes chunk by chunk. Called in the background, several at once.
pub trait ColumnOperation: Debug + Send + Sync {
    /// The blocks it may change; the engine asks for no chunk outside.
    fn bounds(&self) -> BlockBox;

    /// The chunks it may change, if they are only a small part of those in the bounds; the engine
    /// then leaves out the others.
    fn chunks(&self) -> Option<Vec<ChunkPos>> {
        None
    }

    /// What it reads besides the sections it computes.
    fn reach(&self) -> Reach;

    /// What went wrong while it was computed. From then on nothing it computes counts, and the
    /// engine ends the edit.
    fn failure(&self) -> Option<&Failure> {
        None
    }

    /// Whether a chunk can be computed again from the beginning, as with
    /// [`BlockOperation::can_repeat`].
    fn can_repeat(&self) -> bool {
        true
    }

    /// Does a part of what [`compute`](Self::compute) would do for a chunk and keeps it for that.
    /// Called before it, until the answer is `false`, where jobs have to be short.
    fn prepare(&self, _at: ChunkPos, _old: &dyn OldWorld) -> bool {
        false
    }

    /// Where the blocks it replaces in a section are not those of the edit it takes back, asked once
    /// after [`compute`](Self::compute) if the edit pays. `None` for nowhere.
    fn others(&self, _: SectionPos) -> Option<BlockSet> {
        None
    }

    /// Computes the sections of a chunk that touch the bounds, the lowest one first. They start
    /// as [`SectionContent::keep`], as with [`BlockOperation::compute`].
    fn compute(&self, at: ChunkPos, old: &dyn OldWorld, new: &mut [SectionContent]);
}

/// Whether listing `count` chunks is worth it instead of going through all in a box.
pub(crate) fn is_sparse(bounds: &BlockBox, count: usize) -> bool {
    let (low, high) = (bounds.min().section(), bounds.max().section());
    let [x, z] =
        [(low.x, high.x), (low.z, high.z)].map(|(low, high)| u64::from(high.abs_diff(low)));
    let all = (x + 1).saturating_mul(z + 1);
    all / 2 > count as u64
}

impl Operation {
    /// Changes no blocks, for an edit of entities alone.
    pub fn nothing() -> Self {
        Self::Search(Box::new(search::Nothing))
    }

    /// The blocks it may look at as such or change.
    pub fn bounds(&self) -> BlockBox {
        match self {
            Self::Block(op) => op.bounds(),
            Self::Column(op) => op.bounds(),
            Self::Search(op) => op.bounds(),
        }
    }

    /// The chunks it may look at as such or change, if they are only a small part of those in the
    /// bounds.
    pub fn chunks(&self) -> Option<Vec<ChunkPos>> {
        match self {
            Self::Block(op) => op.chunks(),
            Self::Column(op) => op.chunks(),
            Self::Search(op) => op.chunks(),
        }
    }

    /// What it reads besides the sections it computes.
    pub fn reach(&self) -> Reach {
        match self {
            Self::Block(op) => op.reach(),
            Self::Column(op) => op.reach(),
            Self::Search(op) => op.reach(),
        }
    }

    /// Whether its work can be put off because another plugin is busy.
    pub(crate) fn can_put_off(&self) -> bool {
        let reach = self.reach();
        let can_repeat = match self {
            Self::Block(op) => op.can_repeat(),
            Self::Column(op) => op.can_repeat(),
            Self::Search(_) => false,
        };
        reach.foreign && !reach.in_order && can_repeat
    }

    /// Where the blocks it replaces are not those of the edit it takes back.
    pub(crate) fn others(&self, at: SectionPos) -> Option<BlockSet> {
        match self {
            Self::Column(op) => op.others(at),
            Self::Block(_) | Self::Search(_) => None,
        }
    }

    /// What went wrong while it was computed.
    pub fn failure(&self) -> Option<&Failure> {
        match self {
            Self::Block(op) => op.failure(),
            Self::Column(op) => op.failure(),
            Self::Search(op) => op.failure(),
        }
    }
}
