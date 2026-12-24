//! Pasting: `//paste` and every command that puts a box of blocks from elsewhere into the world.

use std::io;
use std::sync::Arc;

use crate::common::context::Tile;
use crate::common::pos::{BlockBox, BlockPos, SectionPos};
use crate::common::section::{BlockSet, SectionContent};
use crate::common::shared::{Failure, Shared};
use crate::op::{BlockOperation, Reach, empty_replaced};
use crate::pattern::gather::coordinates;
use crate::world::OldWorld;

/// Puts a tile into the world once.
#[derive(Debug)]
pub struct Paste {
    /// The blocks.
    pub tile: Box<dyn Tile>,
    /// Where its lowest corner comes to lie, perhaps below the world.
    pub corner: BlockPos,
    /// The part of its box that lies in the world.
    pub bounds: BlockBox,
    /// Whether the tile has biomes.
    pub biomes: bool,
    /// That of the context the masks of the tile were read with.
    pub shared: Arc<Shared>,
}

impl BlockOperation for Paste {
    fn bounds(&self) -> BlockBox {
        self.bounds
    }

    fn reach(&self) -> Reach {
        Reach {
            biomes: self.biomes,
            ..Reach::NONE
        }
    }

    fn failure(&self) -> Option<&Failure> {
        self.shared.failure()
    }

    fn compute(&self, at: SectionPos, old: &dyn OldWorld, new: &mut SectionContent) {
        let set = BlockSet::from_box(at, &self.bounds);
        if let Err(error) = put(&*self.tile, self.corner, (at, &set), new) {
            self.shared.fail(Failure::Clipboard(error.to_string()));
        }
        // Chests of a clipboard that came without their data.
        if let Some(old) = old.section(at) {
            empty_replaced(old, new);
        }
    }
}

/// Puts the part of a tile into a section that comes to lie on the blocks of `set`, all of which
/// are inside the tile when its lowest corner is at `corner`.
pub(crate) fn put(
    tile: &dyn Tile,
    corner: BlockPos,
    (at, set): (SectionPos, &BlockSet),
    new: &mut SectionContent,
) -> io::Result<()> {
    if set.is_empty() {
        return Ok(());
    }
    let start = at.bounds().min();
    // The set is within the world, so what lies in it is near enough to the corner.
    let axis = |own: i32, corner: i32| coordinates(|step| (own + step).wrapping_sub(corner));
    let from = [
        axis(start.x, corner.x),
        axis(start.y, corner.y),
        axis(start.z, corner.z),
    ];
    tile.fill(&from, set, new)
}
