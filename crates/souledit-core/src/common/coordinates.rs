//! The coordinates patterns and masks compute with: those of the world, unless a pattern around
//! them counts from another block or hides an axis.

use super::pos::{BlockPos, SectionPos};

/// What `x`, `y` and `z` are in a part of a text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Coordinates {
    /// The block that is 0, 0, 0, if it is not that of the world.
    pub origin: Option<BlockPos>,
    /// For x, y and z: whether it is 0 everywhere.
    pub hidden: [bool; 3],
}

impl Coordinates {
    /// Those of the world.
    pub const WORLD: Self = Self {
        origin: None,
        hidden: [false; 3],
    };

    /// The block that is 0, 0, 0.
    pub fn zero(&self) -> BlockPos {
        self.origin.unwrap_or(BlockPos::new(0, 0, 0))
    }

    /// The coordinates of the 16 blocks of a section along each axis.
    pub fn of(&self, at: SectionPos) -> [[i32; 16]; 3] {
        let corner = at.bounds().min();
        let origin = self.zero();
        let axes = [
            (corner.x, origin.x),
            (corner.y, origin.y),
            (corner.z, origin.z),
        ];
        std::array::from_fn(|axis| {
            let (corner, origin) = axes[axis];
            let mut all = [0; 16];
            if !self.hidden[axis] {
                for (one, own) in all.iter_mut().zip(0..) {
                    *one = corner.saturating_add(own).saturating_sub(origin);
                }
            }
            all
        })
    }
}
