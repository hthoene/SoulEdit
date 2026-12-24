//! Copies of a region in the same edit: `//move`, `//stack` and `//revolve`.

use std::ops::RangeInclusive;
use std::sync::Arc;

use super::carry::Ways;
use super::paste::put;
use super::{Clipboard, Filter, HeldClipboard};
use crate::common::context::Tile;
use crate::common::pos::{BlockBox, ChunkPos, SectionPos};
use crate::common::section::{BlockSet, SectionContent};
use crate::common::shared::{Failure, Shared};
use crate::common::slant::Pose;
use crate::common::state::{StateId, StateSet, StateTable};
use crate::entity::Way;
use crate::op::{BlockOperation, Fill, Reach, empty_replaced, is_sparse};
use crate::world::OldWorld;

/// Puts what a clipboard holds into the world several times. Where two of them overlap, the later
/// one wins.
#[derive(Debug)]
pub struct Copies {
    clipboard: Arc<Clipboard>,
    places: Places,
    /// States that are not put anywhere.
    skipped: StateSet,
    /// The part of a box around all copies that lies in the world.
    bounds: BlockBox,
    /// What takes the place of the blocks that were copied.
    left: Option<Fill>,
    /// Whether biomes come along.
    biomes: bool,
    /// The ids of copied entities are made of it.
    seed: u64,
    shared: Arc<Shared>,
}

/// Where the copies are.
#[derive(Debug)]
enum Places {
    /// Each one is a step farther from the original place.
    Steps {
        tile: Box<dyn Tile>,
        step: [i32; 3],
        count: u32,
    },
    /// Turned around the origin of the clipboard, each with the box it covers.
    Turned(Vec<(Box<dyn Tile>, BlockBox, Pose)>),
}

impl Copies {
    /// `count` copies, the first one a step away. `bounds` is the part of the world they may
    /// change; `skipped` are states that change nothing.
    pub fn new(
        clipboard: Arc<Clipboard>,
        (step, count): ([i32; 3], u32),
        bounds: BlockBox,
        (skipped, biomes): (StateSet, bool),
        (states, shared, seed): (&Arc<StateTable>, Arc<Shared>, u64),
    ) -> Self {
        let held = HeldClipboard::new(Arc::clone(&clipboard));
        let tile = held.tile(states, only(&skipped, biomes));
        Self {
            clipboard,
            places: Places::Steps { tile, step, count },
            skipped,
            bounds,
            left: None,
            biomes,
            seed,
            shared,
        }
    }

    /// One copy for each pose, all around the origin of the clipboard.
    pub fn turned(
        clipboard: Arc<Clipboard>,
        poses: &[Pose],
        bounds: BlockBox,
        (skipped, biomes): (StateSet, bool),
        (states, shared, seed): (&Arc<StateTable>, Arc<Shared>, u64),
    ) -> Self {
        let held = HeldClipboard::new(Arc::clone(&clipboard));
        let lent = Arc::default();
        let copies = poses.iter().map(|&pose| {
            let held = held.turned(pose);
            let tile = held.tile_with(states, only(&skipped, biomes), Arc::clone(&lent));
            (tile, held.bounds_at(clipboard.origin()), pose)
        });
        Self {
            places: Places::Turned(copies.collect()),
            clipboard,
            skipped,
            bounds,
            left: None,
            biomes,
            seed,
            shared,
        }
    }

    /// Also fills the places of the copied blocks where no copy comes to lie.
    pub(super) fn leaving(self, left: Option<Fill>) -> Self {
        Self { left, ..self }
    }

    /// How many there are.
    pub(super) fn count(&self) -> u32 {
        match &self.places {
            Places::Steps { count, .. } => *count,
            Places::Turned(copies) => u32::try_from(copies.len()).unwrap_or(u32::MAX),
        }
    }

    /// Where the entities of the source go. Those that leave it stay the same.
    pub(super) fn ways(&self, is_cut: bool) -> Ways {
        let from = self.clipboard.origin();
        let area = self.clipboard.bounds();
        let way = |number: u32| {
            let (pose, by) = match &self.places {
                Places::Steps { step, .. } => (Pose::IDENTITY, step_of(*step, number)),
                Places::Turned(copies) => {
                    let place = usize::try_from(number).ok()?.checked_sub(1)?;
                    (copies.get(place)?.2, [0; 3])
                }
            };
            Some(Way {
                pose,
                from,
                to: from.offset(by),
                area,
                ids: (!is_cut).then(|| self.seed.wrapping_add(number.into())),
            })
        };
        Ways {
            all: (1..=self.count()).filter_map(way).collect(),
            bounds: Some(self.bounds),
        }
    }

    /// A copy, the first one having the number 1: its blocks and its box.
    fn copy(&self, number: u32) -> Option<(&dyn Tile, BlockBox)> {
        let (tile, step) = match &self.places {
            Places::Steps { tile, step, .. } => (tile, step),
            Places::Turned(copies) => {
                let (tile, area, _) = copies.get(usize::try_from(number).ok()?.checked_sub(1)?)?;
                return Some((&**tile, *area));
            }
        };
        let from = self.clipboard.bounds();
        let by = step_of(*step, number);
        let area = BlockBox::new(from.min().offset(by), from.max().offset(by));
        Some((&**tile, area))
    }

    /// The numbers of the copies that touch a box, and perhaps of some between them that do not.
    fn touching(&self, area: &BlockBox) -> RangeInclusive<u32> {
        let Places::Steps { step, count, .. } = &self.places else {
            return 1..=self.count();
        };
        let from = self.clipboard.bounds();
        let axes = [
            (
                step[0],
                [from.min().x, from.max().x],
                [area.min().x, area.max().x],
            ),
            (
                step[1],
                [from.min().y, from.max().y],
                [area.min().y, area.max().y],
            ),
            (
                step[2],
                [from.min().z, from.max().z],
                [area.min().z, area.max().z],
            ),
        ];
        let (mut first, mut last) = (1, i64::from(*count));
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
        let most = match &self.places {
            Places::Steps { .. } => {
                let each = count(self.clipboard.bounds().grown(16));
                copies.clone().count().saturating_mul(each)
            }
            Places::Turned(copies) => copies.iter().map(|&(_, area, _)| count(area)).sum(),
        };
        if !is_sparse(&all, most.saturating_add(other.map_or(0, count))) {
            return None;
        }
        let mut chunks: Vec<_> = other.into_iter().flat_map(|other| other.chunks()).collect();
        for number in copies {
            let copy = self.copy(number);
            if let Some(part) = copy.and_then(|(_, area)| area.intersection(&self.bounds)) {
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
        let left = self.left.as_ref().map_or(Reach::NONE, Fill::reach);
        Reach {
            biomes: left.biomes || self.biomes,
            ..left
        }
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
            let Some((tile, copy)) = self.copy(number) else {
                continue;
            };
            if at.bounds().intersection(&copy).is_none() {
                continue;
            }
            let mut set = BlockSet::from_box(at, &copy);
            set.intersect(&open);
            if set.is_empty() {
                continue;
            }
            if let Err(error) = put(tile, copy.min(), (at, &set), new) {
                self.shared.fail(Failure::Clipboard(error.to_string()));
                return;
            }
            open.subtract(&written(new));
            if open.is_empty() {
                break;
            }
        }
        let Some(before) = old.section(at) else {
            return;
        };
        if let Some(left) = &self.left
            && content.has(at)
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

/// The way to a copy. Whoever orders copies makes sure that they lie in the world, but for the
/// height.
fn step_of(step: [i32; 3], number: u32) -> [i32; 3] {
    step.map(|step| {
        let by = i64::from(step) * i64::from(number);
        i32::try_from(by).unwrap_or(if by < 0 { i32::MIN } else { i32::MAX })
    })
}

/// Lets all blocks through but these states.
fn only(skipped: &StateSet, biomes: bool) -> Filter {
    Filter {
        skipped: skipped.clone(),
        biomes,
        mask: None,
    }
}
