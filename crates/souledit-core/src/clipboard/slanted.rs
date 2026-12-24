//! A clipboard after a turn by any angle. It goes from each block of the turned box to its source,
//! so that no place inside stays without one.

use std::io;

use super::held::Blocks;
use crate::common::context::Tile;
use crate::common::pos::{BlockBox, BlockIndex, BlockPos};
use crate::common::section::{BlockSet, SectionContent};
use crate::common::slant::{Lattice, Slant, Sources};
use crate::common::state::{Fact, StateId};
use crate::op::keep_data_once;

/// The blocks of a clipboard that stands at an angle.
#[derive(Debug)]
pub(super) struct Slanted {
    blocks: Blocks,
    lattice: Lattice,
    /// The box before and after the turn, both counted from the origin.
    from: BlockBox,
    to: BlockBox,
    /// What stands for a block that cannot be there twice.
    nothing: StateId,
}

impl Slanted {
    pub fn new(blocks: Blocks, slant: &Slant) -> Self {
        let from = blocks.held.around_origin();
        let air = blocks.states.with_fact(Fact::Air);
        let nothing = air.iter().next();
        let nothing = nothing.filter(|&air| !blocks.filter.skipped.contains(air));
        Self {
            lattice: slant.lattice(),
            to: blocks.held.pose.bounds(&from),
            from,
            nothing: nothing.unwrap_or(StateId::KEEP),
            blocks,
        }
    }

    /// Coordinates in the box as those from the origin. Only those of the box count; the others may be
    /// anything.
    fn to_origin(&self, from: &[[i32; 16]; 3]) -> [[i32; 16]; 3] {
        let low = self.to.min();
        let low = [low.x, low.y, low.z];
        std::array::from_fn(|axis| from[axis].map(|own| own.wrapping_add(low[axis])))
    }
}

impl Tile for Slanted {
    fn size(&self) -> [u32; 3] {
        self.to.size()
    }

    fn place(&self) -> BlockPos {
        self.blocks.held.place()
    }

    fn fill(
        &self,
        from: &[[i32; 16]; 3],
        set: &BlockSet,
        new: &mut SectionContent,
    ) -> io::Result<()> {
        let Ok(content) = self.blocks.held.clipboard.content() else {
            return Ok(());
        };
        let old = new.block_entities.len();
        let own = self.to_origin(from);
        let inside = (self.blocks.held.clipboard.origin(), &self.from);
        self.blocks.lent.sources.lend(Sources::default, |sources| {
            self.lattice.look_up(own, set, inside, sources);
            let places = &sources.places;
            sources.parts.iter().try_for_each(|(there, part)| {
                let place = |block: BlockIndex| places[block.get()];
                self.blocks.copy(content, (*there, part), place, new)
            })
        })?;
        // Only the block nearest to where the source really comes to lie keeps the data.
        keep_data_once(old, new, self.nothing, |block| {
            let at = block.get();
            let own = [own[0][at & 15], own[1][at >> 8], own[2][at >> 4 & 15]];
            self.lattice.home(self.lattice.source(own)) == Some(own)
        });
        Ok(())
    }
}
