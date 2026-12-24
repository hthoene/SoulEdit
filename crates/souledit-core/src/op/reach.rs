//! How far an operation, a mask or a pattern reads.

use crate::common::pos::BlockBox;

/// What computing a block reads of the old world besides the section it lies in. The engine keeps
/// old sections as long as somebody's reach needs them, so a small reach saves memory.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent needs, each named where it is set"
)]
pub struct Reach {
    /// So many blocks away in every direction.
    pub blocks: u32,
    /// At that distance not only the blocks but whole columns.
    pub columns: bool,
    /// Also anything in this box.
    pub area: Option<BlockBox>,
    /// Biomes, not only blocks.
    pub biomes: bool,
    /// The light, not only the blocks.
    pub light: bool,
    /// What earlier sections left in the memory of the edit. The engine then computes the sections
    /// one after another, always in the same order.
    pub in_order: bool,
    /// What another plugin answers. That may take long, so nobody asks for it on a tick.
    pub foreign: bool,
}

impl Reach {
    /// Only the section itself.
    pub const NONE: Self = Self {
        blocks: 0,
        columns: false,
        area: None,
        biomes: false,
        light: false,
        in_order: false,
        foreign: false,
    };

    /// So many blocks in every direction.
    pub const fn blocks(blocks: u32) -> Self {
        Self {
            blocks,
            ..Self::NONE
        }
    }

    /// Whole columns up to so many blocks away.
    pub const fn columns(blocks: u32) -> Self {
        Self {
            blocks,
            columns: true,
            ..Self::NONE
        }
    }

    /// Anything in a box.
    pub const fn area(area: BlockBox) -> Self {
        Self {
            area: Some(area),
            ..Self::NONE
        }
    }

    /// What two readers of the same block need together.
    #[must_use]
    pub fn and(self, other: Self) -> Self {
        Self {
            blocks: self.blocks.max(other.blocks),
            columns: self.columns || other.columns,
            area: match (self.area, other.area) {
                (Some(one), Some(two)) => Some(one.union(&two)),
                (one, two) => one.or(two),
            },
            biomes: self.biomes || other.biomes,
            light: self.light || other.light,
            in_order: self.in_order || other.in_order,
            foreign: self.foreign || other.foreign,
        }
    }

    /// What a reader needs that is asked for a place up to `blocks` away.
    #[must_use]
    pub const fn moved(self, blocks: u32) -> Self {
        Self {
            blocks: self.blocks.saturating_add(blocks),
            ..self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::pos::BlockPos;

    #[test]
    fn the_reach_of_two_covers_each_of_them() {
        let block = |x| BlockBox::new(BlockPos::new(x, 0, 0), BlockPos::new(x, 0, 0));
        let one = Reach::blocks(3).and(Reach::area(block(0)));
        let two = Reach::columns(1).and(Reach::area(block(9)));
        let both = one.and(two);
        assert_eq!((both.blocks, both.columns), (3, true));
        assert_eq!(both.area, Some(block(0).union(&block(9))));
        assert_eq!(Reach::blocks(1).moved(2), Reach::blocks(3));
    }
}
