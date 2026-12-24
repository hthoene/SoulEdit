//! A clipboard as it stands at an angle, block by block in a new one: for what only knows quarter
//! turns.

use std::sync::Arc;

use super::paste::put;
use super::{Clipboard, ContentBuilder, Filter, Grid, HeldClipboard, Missing, Room};
use crate::common::context::Tile;
use crate::common::pos::BlockBox;
use crate::common::section::{BlockSet, SectionContent};
use crate::common::state::StateTable;
use crate::entity::Way;

/// Puts a slanted clipboard into a new one that is not turned.
#[derive(Debug)]
pub(crate) struct Straightening {
    held: HeldClipboard,
    /// The box of the new one.
    bounds: BlockBox,
    tile: Box<dyn Tile>,
    /// `None` once it is over.
    builder: Option<ContentBuilder>,
    /// Sections that are done.
    done: usize,
    buffer: SectionContent,
}

impl Straightening {
    /// Begins. The old one has to be filled.
    pub fn new(held: HeldClipboard, states: &Arc<StateTable>, room: Room) -> Result<Self, Missing> {
        let has_biomes = held.clipboard.content()?.has_biomes();
        let bounds = held.bounds_at(held.clipboard.origin());
        let filter = Filter {
            biomes: has_biomes,
            ..Filter::default()
        };
        Ok(Self {
            tile: held.tile(states, filter),
            bounds,
            builder: Some(ContentBuilder::new(&bounds, room)?),
            done: 0,
            buffer: SectionContent::keep(0),
            held,
        })
    }

    /// Goes on with a few sections. Answers the new one when all are done; after that there is
    /// nothing more to do.
    pub fn step(&mut self, sections: usize) -> Result<Option<HeldClipboard>, Missing> {
        let Some(builder) = &mut self.builder else {
            return Ok(None);
        };
        let grid = Grid::of(&self.bounds);
        let count = grid.count().unwrap_or(0);
        for number in (self.done..count).take(sections) {
            self.done += 1;
            let at = grid.section(number);
            let new = &mut self.buffer;
            new.reset(at.y);
            let set = BlockSet::from_box(at, &self.bounds);
            put(&*self.tile, self.bounds.min(), (at, &set), new)?;
            let entities = std::mem::take(&mut new.block_entities);
            let biomes = new.biomes.as_mut();
            builder.put(at, &mut new.blocks, entities, biomes)?;
        }
        if self.done < count {
            return Ok(None);
        }
        let origin = self.held.clipboard.origin();
        let way = Way {
            pose: self.held.pose,
            from: origin,
            to: origin,
            area: self.held.clipboard.bounds(),
            ids: None,
        };
        let entities = way.take(&self.held.clipboard.content()?.entities()?);
        let entities = entities.map_err(|_| Missing::Disk(std::io::ErrorKind::InvalidData))?;
        let Some(builder) = self.builder.take() else {
            return Ok(None);
        };
        let new = Clipboard::new(self.bounds, origin);
        new.fill(Ok(builder.finish(entities)?));
        Ok(Some(HeldClipboard::new(Arc::new(new))))
    }
}
