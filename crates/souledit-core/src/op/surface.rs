//! Columns seen from above: what the operations on a surface have in common.

use crate::common::pos::{BlockIndex, BlockPos, ChunkPos};
use crate::common::section::{BlockSet, SectionContent};
use crate::common::shape::Shape;
use crate::world::OldWorld;

/// A block of each column of a chunk, by the places of a layer.
pub(super) type Tops = [Option<BlockPos>; 256];

/// The highest blocks of a shape in the columns of a chunk, among those that `keep` leaves in the
/// set.
pub(super) fn highest(
    shape: &dyn Shape,
    at: ChunkPos,
    old: &dyn OldWorld,
    keep: impl Fn(&SectionContent, &mut BlockSet),
) -> Tops {
    let mut tops = [None; 256];
    // The columns of which nothing is found yet, as rows along x.
    let mut open = [u16::MAX; 16];
    for y in shape.bounds().section_heights().rev() {
        let at = at.section(y);
        let Some(content) = old.section(at) else {
            continue;
        };
        let mut found = shape.blocks_in(at);
        for (row, z) in rows() {
            found.set_row(row, found.row(row) & open[z]);
        }
        keep(content, &mut found);
        // From the bottom up, so the highest one of a column stays.
        for block in found.iter() {
            tops[block.get() & 255] = Some(at.block(block));
        }
        for (row, z) in rows() {
            open[z] &= !found.row(row);
        }
        if open == [0; 16] {
            break;
        }
    }
    tops
}

/// The first block of each row along x, with its z.
fn rows() -> impl Iterator<Item = (BlockIndex, usize)> {
    BlockIndex::all().step_by(16).zip((0..16).cycle())
}

/// The number that the upper half of a random one has to stay below to happen in `percent` of 100
/// cases.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "from 0 to 2^32"
)]
pub(super) fn chance(percent: f64) -> u64 {
    (percent / 100.0 * f64::from(u32::MAX)).ceil() as u64
}
