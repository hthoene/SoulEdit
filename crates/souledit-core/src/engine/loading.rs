//! Chunks that have to be loaded before an edit can read or write them.
//!
//! An edit tries to read first and asks only for what is not there, so loaded chunks cost
//! nothing. The world keeps a requested chunk until it is let go of. Those that are gone before
//! their turn all the same, such as chunks that somebody else had loaded, are asked for once more,
//! all together.

use std::collections::{HashMap, HashSet, VecDeque};

use super::{Executor, Piece};
use crate::common::pos::ChunkPos;
use crate::world::WorldAccess;

/// Chunks that an edit asks for ahead of its place, those that came and wait among them.
pub(super) const AHEAD: usize = 64;
/// So often a chunk is asked for that cannot be loaded.
const TRIES: u8 = 3;
/// Loaded chunks the world keeps at most, beyond that the oldest has to go. With those under way
/// they are 512, as many as the server keeps for a plugin.
const MOST_KEPT: usize = 448;

/// The requests of all edits of a world.
#[derive(Debug)]
pub(super) struct Loading {
    /// Requests at the same time.
    most: usize,
    under_way: HashMap<ChunkPos, Request>,
    /// The chunks that were loaded for edits, the oldest one first. Some are gone already.
    kept: VecDeque<ChunkPos>,
    /// Those of them that nobody has let go of.
    keeping: HashSet<ChunkPos>,
}

#[derive(Clone, Copy, Debug)]
struct Request {
    generate: bool,
    tries: u8,
}

/// A chunk that will not come.
#[derive(Clone, Copy, Debug)]
pub(super) struct Missing {
    pub chunk: ChunkPos,
    /// Whether it would have been generated.
    pub generate: bool,
}

impl Loading {
    pub fn new<E: Executor>() -> Self {
        Self {
            most: match E::PIECE {
                Piece::Column => 64,
                Piece::Section => 16,
            },
            under_way: HashMap::new(),
            kept: VecDeque::new(),
            keeping: HashSet::new(),
        }
    }

    /// Takes the requests that have ended and answers which chunks will not come.
    pub fn collect(&mut self, world: &mut impl WorldAccess) -> Vec<Missing> {
        let mut missing = Vec::new();
        for (chunk, is_there) in world.arrived() {
            let Some(mut request) = self.under_way.remove(&chunk) else {
                continue;
            };
            if is_there {
                if self.keeping.insert(chunk) {
                    self.kept.push_back(chunk);
                }
                continue;
            }
            // One that is not to be generated is not there, however often one asks.
            request.tries += 1;
            if request.generate && request.tries < TRIES {
                world.request(chunk, true);
                self.under_way.insert(chunk, request);
            } else {
                missing.push(Missing {
                    chunk,
                    generate: request.generate,
                });
            }
        }
        while self.keeping.len() > MOST_KEPT
            && let Some(oldest) = self.kept.pop_front()
        {
            if self.keeping.remove(&oldest) {
                world.release(oldest);
            }
        }
        missing
    }

    /// Asks for those of the chunks that are not there, as far as there is room.
    pub fn request(
        &mut self,
        world: &mut impl WorldAccess,
        chunks: impl IntoIterator<Item = ChunkPos>,
        generate: bool,
    ) {
        for chunk in chunks {
            if self.under_way.len() >= self.most {
                return;
            }
            if self.under_way.contains_key(&chunk) || world.is_loaded(chunk) {
                continue;
            }
            world.request(chunk, generate);
            self.under_way.insert(chunk, Request { generate, tries: 0 });
        }
    }

    /// An edit is done with a chunk. If it was loaded for an edit, it may go.
    pub fn release(&mut self, world: &mut impl WorldAccess, chunk: ChunkPos) {
        if self.keeping.remove(&chunk) {
            world.release(chunk);
            // Released ones stay in the queue; it must not grow with the edit.
            if self.kept.len() > 2 * MOST_KEPT {
                let keeping = &self.keeping;
                self.kept.retain(|chunk| keeping.contains(chunk));
            }
        }
    }

    /// No edit needs a chunk, whether it is there or under way.
    pub fn give_up(&mut self, world: &mut impl WorldAccess, chunk: ChunkPos) {
        if self.under_way.remove(&chunk).is_some() {
            world.release(chunk);
        }
        self.release(world, chunk);
    }

    /// No edit is left: everything may go, also what is still under way.
    pub fn release_all(&mut self, world: &mut impl WorldAccess) {
        let under_way = self.under_way.drain().map(|(chunk, _)| chunk);
        for chunk in self.keeping.drain().chain(under_way) {
            world.release(chunk);
        }
        self.kept = VecDeque::new();
    }
}
