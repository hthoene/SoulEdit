//! What an edit does to entities, besides its blocks.

use std::fmt::Debug;

use crate::common::pos::BlockBox;
use crate::engine::RecordError;
use crate::world::Entity;

/// Entities that an edit reads, removes or adds. Called in the background, one call at a time and
/// in this order. Players are never among them, and those that ride others belong to them.
///
/// Those to be removed go before the blocks change, so that no painting falls off its wall; those
/// to be added come once all blocks are there.
pub trait EntityOperation: Debug + Send {
    /// Where it looks for entities before anything changes.
    fn within(&self) -> Within {
        Within::Nowhere
    }

    /// Takes the entities that stand there, all of them at once.
    fn found(&mut self, entities: Vec<Entity>) {
        drop(entities);
    }

    /// The entities to be removed. They are found by their ids; those that are gone by now are
    /// left out.
    fn removed(&mut self) -> Result<Vec<Entity>, RecordError>;

    /// The entities to be added. One whose id is in the world already is left out.
    fn added(&mut self) -> Result<Vec<Entity>, RecordError>;
}

/// Where an operation looks for entities.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Within {
    /// Nowhere: it knows them already.
    Nowhere,
    /// In these blocks. Their chunks are loaded.
    Blocks(BlockBox),
    /// In those of the blocks whose chunks are loaded anyway.
    Loaded(BlockBox),
}
