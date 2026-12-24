//! Rehearsals: finding out what an edit would change, without changing or keeping anything.

use std::fmt::{self, Debug};

use super::End;
use super::compute::Column;
use crate::common::pos::{BlockBox, BlockPos};
use crate::op::Operation;

/// What a rehearsal has found out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rehearsed {
    /// These positions would change, each once.
    Blocks(Vec<BlockPos>),
    /// More would change than somebody wanted to know, all of it in this box.
    TooMany(BlockBox),
    /// The edit would fail, or the world is gone.
    Failed,
}

/// Who wants to know what an edit would change. If the rehearsal is called off, nobody hears of it.
pub struct Rehearsal {
    /// The most positions.
    most: usize,
    blocks: Vec<BlockPos>,
    /// Where the edit works, once it has changed too many.
    too_many: Option<BlockBox>,
    tell: Box<dyn FnOnce(Rehearsed) + Send>,
}

impl Rehearsal {
    /// `tell` gets the positions, unless there are more than `most`. Called from any thread.
    pub fn new(most: usize, tell: impl FnOnce(Rehearsed) + Send + 'static) -> Self {
        Self {
            most,
            blocks: Vec::new(),
            too_many: None,
            tell: Box::new(tell),
        }
    }

    /// Notes what an operation changes in a chunk; `false` if that is too much.
    pub(super) fn note(&mut self, column: &Column, operation: Option<&Operation>) -> bool {
        let count: usize = column.changed.iter().map(|&n| n as usize).sum();
        if self.blocks.len() + count > self.most {
            self.too_many = operation.map(Operation::bounds);
            return false;
        }
        for section in &column.sections {
            let at = column.chunk.section(section.y);
            let changes = section.changes();
            self.blocks.extend(changes.iter().map(|i| at.block(i)));
        }
        true
    }

    /// It is over.
    pub(super) fn close(self, end: &End) {
        (self.tell)(match (end, self.too_many) {
            (End::LimitReached, Some(area)) => Rehearsed::TooMany(area),
            (End::Done | End::LimitReached, _) => Rehearsed::Blocks(self.blocks),
            (End::Cancelled | End::Stopped, _) => return,
            (End::Failed(_), _) => Rehearsed::Failed,
        });
    }
}

impl Debug for Rehearsal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Rehearsal")
            .field("most", &self.most)
            .field("blocks", &self.blocks.len())
            .finish_non_exhaustive()
    }
}
