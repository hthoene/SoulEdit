//! A clipboard that is put together from sections, as other plugins do, and one that is read by the
//! section.

use std::io;
use std::sync::Arc;

use super::content::Grid;
use super::paste::put;
use super::{Clipboard, ContentBuilder, Filter, HeldClipboard, Missing, Room};
use crate::common::context::Tile;
use crate::common::pos::{BlockBox, BlockPos, SectionPos};
use crate::common::section::{BlockSet, Section, SectionContent};
use crate::common::state::{StateId, StateTable};
use crate::engine::Memory;

/// A clipboard that is still being filled. Its lowest corner lies at 0 0 0. What nobody fills is no
/// part of it.
#[derive(Debug)]
pub struct Making {
    bounds: BlockBox,
    origin: BlockPos,
    builder: ContentBuilder,
}

/// The sections of a clipboard as it would be pasted, with its lowest corner at 0 0 0.
#[derive(Debug)]
pub struct Read {
    tile: Box<dyn Tile>,
    bounds: BlockBox,
    grid: Grid,
}

/// The box of this size with its lowest corner at 0 0 0. Each side is at least 1.
fn box_of(size: [u32; 3]) -> BlockBox {
    let [x, y, z] = size.map(|side| i32::try_from(side.max(1) - 1).unwrap_or(i32::MAX));
    BlockBox::new(BlockPos::new(0, 0, 0), BlockPos::new(x, y, z))
}

impl Making {
    /// Begins one. All of it lies in the memory.
    pub fn new(size: [u32; 3], origin: BlockPos, memory: Arc<Memory>) -> Result<Self, Missing> {
        let bounds = box_of(size);
        Ok(Self {
            bounds,
            origin,
            builder: ContentBuilder::new(&bounds, Room::of(memory))?,
        })
    }

    /// Whether a section has a part in the box.
    pub fn has(&self, at: SectionPos) -> bool {
        Grid::of(&self.bounds).number(at).is_some()
    }

    /// The box.
    pub const fn bounds(&self) -> BlockBox {
        self.bounds
    }

    /// The block that lies where it is pasted.
    pub const fn origin(&self) -> BlockPos {
        self.origin
    }

    /// Fills a section, in place of what was put there before. Blocks outside the box do not count.
    pub fn put(&mut self, at: SectionPos, blocks: &mut Section) -> Result<(), Missing> {
        let mut outside = BlockSet::from_box(at, &self.bounds);
        outside.invert();
        blocks.fill_set(&outside, StateId::KEEP);
        self.builder.take_out(at);
        self.builder.put(at, blocks, Vec::new(), None)
    }

    /// The clipboard. Nothing more can be put in.
    pub fn finish(self) -> Result<Clipboard, Missing> {
        let clipboard = Clipboard::new(self.bounds, self.origin);
        clipboard.fill(Ok(self.builder.finish(Vec::new())?));
        Ok(clipboard)
    }
}

impl Read {
    /// Reads a clipboard with its turns and mirrors.
    pub fn new(held: &HeldClipboard, states: &Arc<StateTable>) -> Self {
        let tile = held.tile(states, Filter::default());
        let bounds = box_of(tile.size());
        Self {
            tile,
            bounds,
            grid: Grid::of(&bounds),
        }
    }

    /// How many sections its box touches.
    pub fn count(&self) -> usize {
        self.grid.count().unwrap_or(usize::MAX)
    }

    /// Reads the section with a number below [`count`](Self::count) and answers its place; `None` if
    /// it has no block. What is no part of the clipboard is [`StateId::KEEP`]. Touches files if it
    /// lies there.
    pub fn section(
        &self,
        number: usize,
        into: &mut SectionContent,
    ) -> io::Result<Option<SectionPos>> {
        let at = self.grid.section(number);
        into.reset(at.y);
        let set = BlockSet::from_box(at, &self.bounds);
        put(&*self.tile, self.bounds.min(), (at, &set), into)?;
        into.blocks.compact();
        let is_empty = into.blocks.as_uniform() == Some(StateId::KEEP);
        Ok((!is_empty).then_some(at))
    }
}
