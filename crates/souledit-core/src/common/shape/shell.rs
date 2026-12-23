//! The outside of a shape.

use std::sync::Arc;

use super::Shape;
use crate::common::pos::{BlockBox, ChunkPos, SectionPos};
use crate::common::section::BlockSet;
use crate::common::state::Direction;

/// The blocks of a shape next to one that is not part of it.
#[derive(Clone, Debug)]
pub struct Shell {
    shape: Arc<dyn Shape>,
    sides: &'static [Direction],
}

impl Shell {
    /// All around: at least one of the six neighbours is outside.
    pub fn closed(shape: Arc<dyn Shape>) -> Self {
        const ALL: &[Direction] = &[
            Direction::Down,
            Direction::Up,
            Direction::North,
            Direction::South,
            Direction::West,
            Direction::East,
        ];
        Self { shape, sides: ALL }
    }

    /// Open above and below: only the four neighbours beside a block count.
    pub fn open(shape: Arc<dyn Shape>) -> Self {
        const BESIDE: &[Direction] = &[
            Direction::North,
            Direction::South,
            Direction::West,
            Direction::East,
        ];
        Self {
            shape,
            sides: BESIDE,
        }
    }
}

impl Shape for Shell {
    fn bounds(&self) -> BlockBox {
        self.shape.bounds()
    }

    fn chunks(&self) -> Option<Vec<ChunkPos>> {
        self.shape.chunks()
    }

    fn blocks_in(&self, section: SectionPos) -> BlockSet {
        let mut shell = self.shape.blocks_in(section);
        if shell.is_empty() {
            return shell;
        }
        let whole = shell.clone();
        let mut inside = shell.clone();
        for &side in self.sides {
            let back = side.opposite();
            let mut covered = whole.stepped(back);
            if !whole.leaving(side).is_empty() {
                let beyond = self.shape.blocks_in(section.offset(side.offset()));
                covered.unite(&beyond.leaving(back));
            }
            inside.intersect(&covered);
        }
        shell.subtract(&inside);
        shell
    }
}
