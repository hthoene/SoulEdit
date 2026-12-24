//! The entities of a clipboard and of copies in the same edit.

use std::sync::{Arc, OnceLock};

use super::{Clipboard, HeldClipboard};
use crate::common::nbt::NbtError;
use crate::common::pos::BlockBox;
use crate::common::shape::Shape;
use crate::engine::RecordError;
use crate::entity::{Way, can_be_copied};
use crate::op::{EntityOperation, Within};
use crate::world::Entity;

/// What a copy has found, for the search that fills the clipboard.
pub(super) type Found = Arc<OnceLock<Vec<Entity>>>;

/// Copies the entities that stand in a shape, before its blocks are copied.
#[derive(Debug)]
pub(super) struct Carry {
    pub shape: Arc<dyn Shape>,
    pub clipboard: Arc<Clipboard>,
    pub found: Found,
    /// Whether they leave their place.
    pub is_cut: bool,
    /// Where they come to stand in the same edit.
    pub ways: Ways,
    /// Those that have left, as they were then.
    pub went: Vec<Entity>,
}

/// Where entities go.
#[derive(Debug, Default)]
pub(super) struct Ways {
    /// The ways, and the part of the world in which they end.
    pub all: Vec<Way>,
    pub bounds: Option<BlockBox>,
}

impl Ways {
    fn take(&self, entities: &[Entity]) -> Result<Vec<Entity>, RecordError> {
        let mut taken = Vec::new();
        for way in &self.all {
            taken.extend(way.take(entities).map_err(|error| unreadable(&error))?);
        }
        if let Some(bounds) = &self.bounds {
            taken.retain(|entity| is_within(entity, bounds));
        }
        Ok(taken)
    }
}

/// Whether an entity stands as high as a box or on top of it.
fn is_within(entity: &Entity, bounds: &BlockBox) -> bool {
    (bounds.min().y..=bounds.max().y.saturating_add(1)).contains(&entity.block().y)
}

fn unreadable(error: &NbtError) -> RecordError {
    RecordError::Failed(format!("the data of an entity cannot be used: {error}"))
}

impl EntityOperation for Carry {
    fn within(&self) -> Within {
        Within::Blocks(self.shape.bounds())
    }

    fn waits_for_search(&self) -> bool {
        true
    }

    fn found(&mut self, mut entities: Vec<Entity>) {
        entities.retain(|entity| {
            let block = entity.block();
            let is_inside = self.shape.blocks_in(block.section());
            is_inside.contains(block.index()) && can_be_copied(entity)
        });
        let _ = self.found.set(entities);
    }

    fn removed(&mut self) -> Result<Vec<Entity>, RecordError> {
        // What was not copied does not leave its place.
        if !self.is_cut || self.clipboard.content().is_err() {
            return Ok(Vec::new());
        }
        let mut found = self.found.get().cloned().unwrap_or_default();
        if !self.ways.all.is_empty() {
            // Neither does what would end outside of the world.
            let arrives = |entity: &Entity| {
                let arrived = self.ways.take(std::slice::from_ref(entity));
                arrived.is_ok_and(|arrived| !arrived.is_empty())
            };
            found.retain(arrives);
        }
        Ok(found)
    }

    fn went(&mut self, entities: Vec<Entity>) {
        self.went = entities;
    }

    fn creates(&self) -> bool {
        !self.is_cut
    }

    fn added(&mut self) -> Result<Vec<Entity>, RecordError> {
        if self.clipboard.content().is_err() {
            return Ok(Vec::new());
        }
        if self.is_cut {
            return self.ways.take(&std::mem::take(&mut self.went));
        }
        self.ways.take(self.found.get().map_or(&[], Vec::as_slice))
    }
}

/// Puts the entities of a clipboard into the world.
#[derive(Debug)]
pub struct PastedEntities {
    /// Where they come from, and how they are turned.
    pub held: HeldClipboard,
    /// Where the origin of the clipboard comes to lie.
    pub at: crate::common::pos::BlockPos,
    /// The part of the box of the clipboard that lies in the world.
    pub bounds: BlockBox,
    /// The most entities to paste; if there are more, none is.
    pub most: u64,
    /// The new ids are made of it. The same number gives the same ids.
    pub seed: u64,
}

impl EntityOperation for PastedEntities {
    fn removed(&mut self) -> Result<Vec<Entity>, RecordError> {
        Ok(Vec::new())
    }

    fn creates(&self) -> bool {
        true
    }

    fn added(&mut self) -> Result<Vec<Entity>, RecordError> {
        let clipboard = &self.held.clipboard;
        let Ok(content) = clipboard.content() else {
            return Ok(Vec::new());
        };
        if content.entity_count() > self.most {
            return Ok(Vec::new());
        }
        let way = Way {
            turn: self.held.turn,
            from: clipboard.origin(),
            to: self.at,
            area: clipboard.bounds(),
            ids: Some(self.seed),
        };
        let mut pasted = way
            .take(&content.entities()?)
            .map_err(|error| unreadable(&error))?;
        pasted.retain(|entity| is_within(entity, &self.bounds));
        Ok(pasted)
    }
}
