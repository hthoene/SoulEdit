//! Shapes: which blocks lie inside.

use std::fmt::Debug;

use super::pos::{BlockBox, SectionPos};
use super::section::BlockSet;

/// A set of blocks described by a rule instead of a list, asked section by section.
pub trait Shape: Debug + Send + Sync {
    /// A box around all its blocks, as small as is easy to tell.
    fn bounds(&self) -> BlockBox;

    /// The blocks of `section` inside the shape. Sections all inside or all outside are the most
    /// frequent ones and should be recognised first.
    fn blocks_in(&self, section: SectionPos) -> BlockSet;
}

/// A cuboid is the simplest shape.
impl Shape for BlockBox {
    fn bounds(&self) -> BlockBox {
        *self
    }

    fn blocks_in(&self, section: SectionPos) -> BlockSet {
        BlockSet::from_box(section, self)
    }
}
