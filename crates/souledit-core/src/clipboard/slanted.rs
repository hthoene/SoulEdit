//! A clipboard after a turn by any angle. It goes from each block of the turned box to its source,
//! so that no place inside stays without one.

use std::io;

use super::held::Blocks;
use crate::common::context::Tile;
use crate::common::pos::{BlockBox, BlockIndex, BlockPos, SECTION_BLOCKS, SectionPos};
use crate::common::section::{BlockEntity, BlockSet, SectionContent};
use crate::common::slant::{Lattice, Slant};
use crate::common::state::{Fact, StateId};
use crate::entity::LIMITS;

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

/// Where the blocks of a section come from.
pub(super) struct Sources {
    /// The place of each block in the section it comes from.
    places: [BlockIndex; SECTION_BLOCKS],
    /// The sections, and what comes from there.
    parts: Vec<(SectionPos, BlockSet)>,
}

/// Where the data of a block has the items in it.
const ITEMS: [&str; 4] = ["Items", "item", "RecordItem", "Book"];

impl Default for Sources {
    fn default() -> Self {
        Self {
            places: [BlockIndex::at(0, 0, 0); SECTION_BLOCKS],
            parts: Vec::new(),
        }
    }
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

    /// Looks up where the blocks of `set` come from. Those outside of the clipboard come from
    /// nowhere.
    fn look_up(&self, from: &[[i32; 16]; 3], set: &BlockSet, sources: &mut Sources) {
        let Sources { places, parts } = sources;
        parts.clear();
        let mut last = 0;
        let origin = self.blocks.held.clipboard.origin();
        let low = self.to.min();
        let low = [low.x, low.y, low.z];
        let [xs, ys, zs]: [[[i64; 3]; 16]; 3] = std::array::from_fn(|axis| {
            // Only coordinates of the box count; the others may be anything.
            from[axis].map(|own| self.lattice.part(axis, own.wrapping_add(low[axis])))
        });
        let add = |a: [i64; 3], b: [i64; 3]| -> [i64; 3] {
            std::array::from_fn(|axis| a[axis].wrapping_add(b[axis]))
        };
        for row in (0..SECTION_BLOCKS).step_by(16) {
            let Some(first) = BlockIndex::new(row) else {
                continue;
            };
            let mut left = set.row(first);
            let start = add(ys[row >> 8], zs[row >> 4 & 15]);
            while left != 0 {
                let x = left.trailing_zeros() as usize;
                left &= left - 1;
                let [east, up, south] = Lattice::block(add(start, xs[x]));
                if !self.from.contains(BlockPos::new(east, up, south)) {
                    continue;
                }
                let there = origin.offset([east, up, south]);
                places[row + x] = there.index();
                let section = there.section();
                if parts.get(last).is_none_or(|(known, _)| *known != section) {
                    let known = parts.iter().position(|(known, _)| *known == section);
                    last = known.unwrap_or_else(|| {
                        parts.push((section, BlockSet::EMPTY));
                        parts.len() - 1
                    });
                }
                if let Some(block) = BlockIndex::new(row + x) {
                    parts[last].1.insert(block);
                }
            }
        }
    }

    /// Several blocks can have the same source. Only the one nearest to where it really comes to
    /// lie keeps the data; what holds items is not there a second time.
    fn keep_one(&self, from: &[[i32; 16]; 3], old: usize, new: &mut SectionContent) {
        let blocks = &mut new.blocks;
        let low = self.to.min();
        let is_only = |entity: &BlockEntity| {
            let at = entity.block.get();
            let own = [from[0][at & 15], from[1][at >> 8], from[2][at >> 4 & 15]];
            let own = [own[0] + low.x, own[1] + low.y, own[2] + low.z];
            if self.lattice.home(self.lattice.source(own)) == Some(own) {
                return true;
            }
            if holds_items(entity) {
                blocks.set(entity.block, self.nothing);
            }
            false
        };
        let kept: Vec<_> = new.block_entities.drain(old..).filter(is_only).collect();
        new.block_entities.extend(kept);
    }
}

/// Whether there is something in it. What cannot be read could have something.
fn holds_items(entity: &BlockEntity) -> bool {
    let data = entity.data.decode(LIMITS);
    data.map_or(true, |data| {
        ITEMS.iter().any(|name| data.get(name).is_some())
    })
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
        self.blocks.lent.sources.lend(Sources::default, |sources| {
            self.look_up(from, set, sources);
            let places = &sources.places;
            sources.parts.iter().try_for_each(|(there, part)| {
                let place = |block: BlockIndex| places[block.get()];
                self.blocks.copy(content, (*there, part), place, new)
            })
        })?;
        if new.block_entities.len() > old {
            self.keep_one(from, old, new);
        }
        Ok(())
    }
}
