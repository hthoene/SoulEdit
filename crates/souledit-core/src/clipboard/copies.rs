//! Copies at regular steps: `//move` and `//stack`.

use std::ops::RangeInclusive;
use std::sync::Arc;

use super::paste::put;
use super::{Clipboard, Filter, HeldClipboard};
use crate::common::context::Tile;
use crate::common::nbt::{Compound, EncodedCompound};
use crate::common::pos::{BlockBox, ChunkPos, SectionPos};
use crate::common::section::{BlockEntity, BlockSet, SectionContent};
use crate::common::shared::{Failure, Shared};
use crate::common::state::{StateId, StateSet, StateTable};
use crate::op::{BlockOperation, Fill, Reach, is_sparse};
use crate::world::OldWorld;

/// Puts what a clipboard holds into the world several times, each one a step farther from its
/// original place. Where two of them overlap, the later one wins.
#[derive(Debug)]
pub struct Copies {
    clipboard: Arc<Clipboard>,
    tile: Box<dyn Tile>,
    /// States that are not put anywhere.
    skipped: StateSet,
    step: [i32; 3],
    count: u32,
    /// The part of a box around all copies that lies in the world.
    bounds: BlockBox,
    /// What takes the place of the blocks that were copied.
    left: Option<Fill>,
    shared: Arc<Shared>,
}

impl Copies {
    /// `count` copies, the first one a step away. `bounds` is the part of the world they may
    /// change; `skipped` are states that change nothing.
    pub fn new(
        clipboard: Arc<Clipboard>,
        (step, count): ([i32; 3], u32),
        bounds: BlockBox,
        skipped: StateSet,
        (states, shared): (&Arc<StateTable>, Arc<Shared>),
    ) -> Self {
        let filter = Filter {
            skipped: skipped.clone(),
            mask: None,
        };
        Self {
            tile: HeldClipboard::new(Arc::clone(&clipboard)).tile(states, filter),
            clipboard,
            skipped,
            step,
            count,
            bounds,
            left: None,
            shared,
        }
    }

    /// Also fills the places of the copied blocks where no copy comes to lie.
    pub(super) fn leaving(self, left: Option<Fill>) -> Self {
        Self { left, ..self }
    }

    /// The box of a copy.
    fn copy(&self, number: u32) -> BlockBox {
        let from = self.clipboard.bounds();
        // Whoever orders copies makes sure that they lie in the world, but for the height.
        let by = self.step.map(|step| {
            let by = i64::from(step) * i64::from(number);
            i32::try_from(by).unwrap_or(if by < 0 { i32::MIN } else { i32::MAX })
        });
        BlockBox::new(from.min().offset(by), from.max().offset(by))
    }

    /// The numbers of the copies that touch a box, and perhaps of some between them that do not.
    fn touching(&self, area: &BlockBox) -> RangeInclusive<u32> {
        let from = self.clipboard.bounds();
        let axes = [
            (
                self.step[0],
                [from.min().x, from.max().x],
                [area.min().x, area.max().x],
            ),
            (
                self.step[1],
                [from.min().y, from.max().y],
                [area.min().y, area.max().y],
            ),
            (
                self.step[2],
                [from.min().z, from.max().z],
                [area.min().z, area.max().z],
            ),
        ];
        let (mut first, mut last) = (1, i64::from(self.count));
        for (step, from, area) in axes {
            let step = i64::from(step);
            // `number * step` has to lie between these two.
            let mut low = i64::from(area[0]) - i64::from(from[1]);
            let mut high = i64::from(area[1]) - i64::from(from[0]);
            if step < 0 {
                (low, high) = (-high, -low);
            }
            if step != 0 {
                let size = step.abs();
                first = first.max(-(-low).div_euclid(size));
                last = last.min(high.div_euclid(size));
            } else if low > 0 || high < 0 {
                last = 0;
            }
        }
        if first > last {
            (first, last) = (1, 0);
        }
        // Both are now between 0 and `count`.
        u32::try_from(first).unwrap_or(1)..=u32::try_from(last).unwrap_or(0)
    }

    /// The chunks of all copies and of another box, if they are few among those in between.
    pub(super) fn chunks_with(&self, other: Option<BlockBox>) -> Option<Vec<ChunkPos>> {
        let all = other.map_or(self.bounds, |other| other.union(&self.bounds));
        let copies = self.touching(&self.bounds);
        let count = |area: BlockBox| area.chunks().count();
        // Copies next to each other share chunks, so this is rather too much.
        let most = copies.clone().count();
        let most = most.saturating_mul(count(self.clipboard.bounds().grown(16)));
        if !is_sparse(&all, most.saturating_add(other.map_or(0, count))) {
            return None;
        }
        let mut chunks: Vec<_> = other.into_iter().flat_map(|other| other.chunks()).collect();
        for number in copies {
            if let Some(part) = self.copy(number).intersection(&self.bounds) {
                chunks.extend(part.chunks());
            }
        }
        Some(chunks)
    }
}

impl BlockOperation for Copies {
    fn bounds(&self) -> BlockBox {
        let left = self.left.as_ref().map(|left| left.shape.bounds());
        left.map_or(self.bounds, |left| left.union(&self.bounds))
    }

    fn chunks(&self) -> Option<Vec<ChunkPos>> {
        self.chunks_with(self.left.as_ref().map(|left| left.shape.bounds()))
    }

    fn reach(&self) -> Reach {
        self.left.as_ref().map_or(Reach::NONE, Fill::reach)
    }

    fn failure(&self) -> Option<&Failure> {
        self.shared.failure()
    }

    fn compute(&self, at: SectionPos, old: &dyn OldWorld, new: &mut SectionContent) {
        // Nothing may leave its place without a copy.
        let Ok(content) = self.clipboard.content() else {
            return;
        };
        let mut open = BlockSet::from_box(at, &self.bounds);
        let numbers = self.touching(&at.bounds());
        for number in numbers.rev() {
            let copy = self.copy(number);
            let mut set = BlockSet::from_box(at, &copy);
            set.intersect(&open);
            if set.is_empty() {
                continue;
            }
            put(&*self.tile, copy.min(), (at, &set), new);
            open.subtract(&written(new));
            if open.is_empty() {
                break;
            }
        }
        let Some(before) = old.section(at) else {
            return;
        };
        if let Some(left) = &self.left
            && content.section(at).is_some()
        {
            let mut set = left.shape.blocks_in(at);
            set.subtract(&written(new));
            set.subtract(&before.blocks.matching(&self.skipped));
            left.fill(at, old, set, new);
        }
        empty_replaced(before, new);
    }
}

/// The blocks that get a state.
fn written(new: &SectionContent) -> BlockSet {
    new.blocks.blocks_where(|state| state != StateId::KEEP)
}

/// Gives fresh data to blocks that are replaced by one of the same state without data. Writing the
/// state alone would change nothing, and what lay in a chest would be there twice.
fn empty_replaced(old: &SectionContent, new: &mut SectionContent) {
    if old.block_entities.is_empty() {
        return;
    }
    let with_data: BlockSet = new.block_entities.iter().map(|e| e.block).collect();
    for &BlockEntity { block, .. } in &old.block_entities {
        let state = new.blocks.get(block);
        if state == old.blocks.get(block)
            && !with_data.contains(block)
            && let Ok(data) = EncodedCompound::new(&Compound::new())
        {
            new.block_entities.push(BlockEntity { block, data });
        }
    }
}
