//! What an edit does to entities, besides its blocks.

use std::fmt::Debug;

use crate::common::pos::BlockBox;
use crate::engine::RecordError;
use crate::world::Entity;

/// Entities that an edit reads, removes or adds. Called in the background, one call at a time and
/// in this order. Players are never among them, and those that ride others belong to them.
///
/// Those to be removed go before the blocks change, so that no painting falls off its wall; those
/// to be added come once all blocks are there. If the edit begins with a search, it comes after
/// the entities are removed, or between finding and removing them if
/// [`waits_for_search`](Self::waits_for_search).
pub trait EntityOperation: Debug + Send {
    /// Where it looks for entities before anything changes.
    fn within(&self) -> Within {
        Within::Nowhere
    }

    /// Takes the entities that stand there, all of them at once.
    fn found(&mut self, entities: Vec<Entity>) {
        drop(entities);
    }

    /// Whether the search decides if entities are removed. It gets those that were
    /// [found](Self::found) then, because these are called before it.
    fn waits_for_search(&self) -> bool {
        false
    }

    /// The entities to be removed. They are found by their ids; those that are gone by now are
    /// left out.
    fn removed(&mut self) -> Result<Vec<Entity>, RecordError>;

    /// Whether it wants to know which ones [went](Self::went).
    fn asks_who_went(&self) -> bool {
        self.waits_for_search()
    }

    /// Takes those that were removed, as they were at that moment. Not called if there are none or
    /// it does not [ask](Self::asks_who_went).
    fn went(&mut self, entities: Vec<Entity>) {
        drop(entities);
    }

    /// Whether it adds others than those it has [removed](Self::went). An edit that pays for its
    /// blocks leaves them out.
    fn creates(&self) -> bool {
        false
    }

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
