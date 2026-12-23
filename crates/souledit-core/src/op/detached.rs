//! Changing connected blocks only if nothing holds them.

use std::fmt::{self, Debug};
use std::sync::Arc;

use super::{CHUNKS_AT_ONCE, Operation, Reach, SearchOperation, SearchStep, Walk};
use crate::common::pos::{BlockBox, ChunkPos, SectionPos};
use crate::common::shape::Shape;
use crate::common::state::{Direction, StateSet};
use crate::world::OldWorld;

/// Looks at everything beside some blocks. If nothing there holds them, another operation
/// follows.
pub struct Detached {
    blocks: Arc<dyn Shape>,
    holds: StateSet,
    then: Option<Operation>,
    held: Option<Box<dyn FnOnce() + Send + Sync>>,
    /// Chunks still to look at; `None` before the first step.
    left: Option<Vec<ChunkPos>>,
    walk: Walk,
}

impl Detached {
    /// The search. `holds` are the states that hold a block beside, above or below them; if one
    /// does, `held` is told and nothing changes. `then` changes nothing but `blocks`.
    pub fn then(
        blocks: Arc<dyn Shape>,
        holds: StateSet,
        then: Operation,
        held: impl FnOnce() + Send + Sync + 'static,
    ) -> Operation {
        Operation::Search(Box::new(Self {
            blocks,
            holds,
            then: Some(then),
            held: Some(Box::new(held)),
            left: None,
            walk: Walk::default(),
        }))
    }

    /// Whether something in or beside a section holds one of its blocks.
    fn is_held(&self, at: SectionPos, old: &dyn OldWorld) -> bool {
        let blocks = self.blocks.blocks_in(at);
        !blocks.is_empty()
            && Direction::ALL.into_iter().any(|side| {
                let beside = [
                    (at, blocks.stepped(side)),
                    (at.offset(side.offset()), blocks.leaving(side)),
                ];
                beside.into_iter().any(|(at, mut beside)| {
                    if let Some(content) = old.section(at) {
                        content.blocks.retain_matching(&mut beside, &self.holds);
                        return !beside.is_empty();
                    }
                    false
                })
            })
    }
}

impl SearchOperation for Detached {
    fn bounds(&self) -> BlockBox {
        self.blocks.bounds()
    }

    fn chunks(&self) -> Option<Vec<ChunkPos>> {
        self.blocks.chunks()
    }

    fn reach(&self) -> Reach {
        Reach::blocks(1)
    }

    fn step(&mut self, chunks: &[ChunkPos], old: &dyn OldWorld) -> SearchStep {
        let heights = self.blocks.bounds().section_heights();
        if let Some(at) = self.walk.next(chunks, &heights) {
            if !self.is_held(at, old) {
                return SearchStep::Again;
            }
            if let Some(held) = self.held.take() {
                held();
            }
            return SearchStep::Done;
        }
        let all = || self.blocks.chunks();
        let left = self.left.get_or_insert_with(|| {
            all().unwrap_or_else(|| self.blocks.bounds().chunks().collect())
        });
        if left.is_empty() {
            return self.then.take().map_or(SearchStep::Done, SearchStep::Go);
        }
        let rest = left.len().saturating_sub(CHUNKS_AT_ONCE);
        SearchStep::Read(left.split_off(rest))
    }
}

impl Debug for Detached {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Detached")
            .field("blocks", &self.blocks)
            .field("then", &self.then)
            .finish_non_exhaustive()
    }
}
