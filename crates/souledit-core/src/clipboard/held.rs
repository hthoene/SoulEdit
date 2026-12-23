//! A clipboard as somebody holds it: turned and mirrored, without a change to its blocks.

use std::cell::OnceCell;
use std::sync::{Arc, OnceLock};

use super::Clipboard;
use super::content::{Content, Grid};
use crate::common::buffers::Buffers;
use crate::common::context::Tile;
use crate::common::pos::{BlockBox, BlockPos, SectionPos};
use crate::common::section::{BlockSet, Section, SectionContent};
use crate::common::state::{Axis, Direction, StateId, StateSet, StateTable, Turn};
use crate::mask::Mask;
use crate::pattern::gather::{Source, copy_blocks, for_sources, place};
use crate::world::OldWorld;

/// A clipboard and how it is turned around its origin. Turning it again costs nothing and loses
/// nothing.
#[derive(Clone, Debug)]
pub struct HeldClipboard {
    /// The blocks.
    pub clipboard: Arc<Clipboard>,
    /// All turns and mirrors so far.
    pub turn: Turn,
}

/// Which blocks of a clipboard count.
#[derive(Debug, Default)]
pub struct Filter {
    /// Not blocks with these states.
    pub skipped: StateSet,
    /// Only those that match, asked where they were copied. The world around them is that of the
    /// clipboard.
    pub mask: Option<Box<dyn Mask>>,
}

/// The blocks of a turned clipboard.
#[derive(Debug)]
struct Turned {
    held: HeldClipboard,
    /// For x, y and z: the axis it comes from, where it starts there and which way it goes.
    axes: [(Axis, i32, i32); 3],
    states: Arc<StateTable>,
    filter: Filter,
    /// The blocks that match the mask of the filter, for each section that was needed so far.
    matching: OnceLock<Vec<OnceLock<Box<BlockSet>>>>,
    buffers: Buffers<Section>,
}

impl HeldClipboard {
    /// A clipboard as it was copied.
    pub const fn new(clipboard: Arc<Clipboard>) -> Self {
        Self {
            clipboard,
            turn: Turn::IDENTITY,
        }
    }

    /// The same, turned or mirrored further.
    #[must_use]
    pub fn turned(&self, turn: Turn) -> Self {
        Self {
            clipboard: Arc::clone(&self.clipboard),
            turn: self.turn.then(turn),
        }
    }

    /// The box it covers with its origin at a block.
    pub fn bounds_at(&self, at: BlockPos) -> BlockBox {
        let (bounds, origin) = (self.clipboard.bounds(), self.clipboard.origin());
        let [one, two] = [bounds.min(), bounds.max()].map(|corner| {
            let from = [
                corner.x.saturating_sub(origin.x),
                corner.y.saturating_sub(origin.y),
                corner.z.saturating_sub(origin.z),
            ];
            at.offset(self.turn.offset(from))
        });
        BlockBox::new(one, two)
    }

    /// Its blocks as they are pasted, those that `filter` lets through.
    pub fn tile(&self, states: &Arc<StateTable>, filter: Filter) -> Box<dyn Tile> {
        Box::new(Turned {
            held: self.clone(),
            axes: self.axes(),
            states: Arc::clone(states),
            filter,
            matching: OnceLock::new(),
            buffers: Buffers::default(),
        })
    }

    /// For x, y and z of the turned box: the axis of the clipboard it comes from, where it starts
    /// there and which way it goes.
    pub(crate) fn axes(&self) -> [(Axis, i32, i32); 3] {
        let bounds = self.clipboard.bounds();
        let (min, max) = (bounds.min(), bounds.max());
        let back = self.turn.inverse();
        [Direction::East, Direction::Up, Direction::South].map(|to| {
            let from = back.direction(to);
            let axis = from.axis();
            let (low, high) = match axis {
                Axis::X => (min.x, max.x),
                Axis::Y => (min.y, max.y),
                Axis::Z => (min.z, max.z),
            };
            match from {
                Direction::East | Direction::Up | Direction::South => (axis, low, 1),
                Direction::West | Direction::Down | Direction::North => (axis, high, -1),
            }
        })
    }
}

impl Turned {
    /// The blocks of a section that match the mask, at their original place.
    fn matching(&self, mask: &dyn Mask, content: &Content, at: SectionPos) -> Option<&BlockSet> {
        let all = self.matching.get_or_init(|| {
            let mut all = Vec::new();
            all.resize_with(content.grid().count().unwrap_or(0), OnceLock::new);
            all
        });
        let matching = all.get(content.grid().number(at)?)?;
        Some(matching.get_or_init(|| {
            let mut set = Box::new(BlockSet::FULL);
            mask.retain(at, &Copied::around(content, at, mask), &mut set);
            set
        }))
    }
}

impl Tile for Turned {
    fn size(&self) -> [u32; 3] {
        let size = self.held.clipboard.bounds().size();
        self.axes.map(|(axis, ..)| match axis {
            Axis::X => size[0],
            Axis::Y => size[1],
            Axis::Z => size[2],
        })
    }

    fn fill(&self, from: &[[i32; 16]; 3], set: &BlockSet, new: &mut SectionContent) {
        let Ok(content) = self.held.clipboard.content() else {
            return;
        };
        let sources = std::array::from_fn(|to| {
            let (axis, start, step) = self.axes[to];
            // Only coordinates of the box count; the others may be anything.
            let from = from[to].map(|from| start.wrapping_add(from.wrapping_mul(step)));
            Source::new(axis, from)
        });
        let from = |block| place(&sources, block);
        let state = |state| {
            let is_part = state != StateId::KEEP && !self.filter.skipped.contains(state);
            is_part.then(|| self.states.turned(state, self.held.turn))
        };
        for_sources(&sources, set, |there, part| {
            let Some(packed) = content.section(there) else {
                return;
            };
            let mut chosen = part.clone();
            if let Some(mask) = &self.filter.mask {
                let Some(matching) = self.matching(&**mask, content, there) else {
                    return;
                };
                let left_out = part.iter().filter(|&block| !matching.contains(from(block)));
                chosen.subtract(&left_out.collect());
            }
            let make = || Section::uniform(StateId::KEEP);
            self.buffers.lend(make, |buffer| {
                packed.blocks.unpack(buffer);
                let blocks = (&*buffer, &*packed.entities);
                copy_blocks(blocks, &chosen, from, state, new);
            });
        });
    }
}

/// The sections of a clipboard around one of them, as a world for masks.
pub(super) struct Copied<'a> {
    content: &'a Content,
    /// Those that can be asked for.
    near: Grid,
    unpacked: Vec<OnceCell<Option<SectionContent>>>,
}

impl<'a> Copied<'a> {
    /// All that a mask reads for one section.
    pub fn around(content: &'a Content, at: SectionPos, mask: &dyn Mask) -> Self {
        let reach = mask.reach();
        let all = content.grid();
        let steps = i32::try_from(reach.blocks.div_ceil(16)).unwrap_or(i32::MAX);
        let mut low = at.offset([-steps; 3]);
        let mut high = at.offset([steps; 3]);
        if reach.columns {
            (low.y, high.y) = (all.low.y, all.high.y);
        }
        if reach.area.is_some() {
            (low, high) = (all.low, all.high);
        }
        let near = Grid {
            low: SectionPos::new(
                low.x.max(all.low.x),
                low.y.max(all.low.y),
                low.z.max(all.low.z),
            ),
            high: SectionPos::new(
                high.x.min(all.high.x),
                high.y.min(all.high.y),
                high.z.min(all.high.z),
            ),
        };
        let mut unpacked = Vec::new();
        unpacked.resize_with(near.count().unwrap_or(0), OnceCell::new);
        Self {
            content,
            near,
            unpacked,
        }
    }
}

impl OldWorld for Copied<'_> {
    fn section(&self, at: SectionPos) -> Option<&SectionContent> {
        let section = self.unpacked.get(self.near.number(at)?)?;
        let unpack = || {
            let packed = self.content.section(at)?;
            let mut content = SectionContent::keep(at.y);
            packed.blocks.unpack(&mut content.blocks);
            content.block_entities = packed.entities.to_vec();
            Some(content)
        };
        section.get_or_init(unpack).as_ref()
    }
}
