//! A clipboard as somebody holds it: turned and mirrored, without a change to its blocks.

use std::cell::OnceCell;
use std::io;
use std::sync::{Arc, OnceLock};

use super::Clipboard;
use super::content::{Content, Grid};
use super::slanted::{Slanted, Sources};
use crate::common::biome::BiomeId;
use crate::common::buffers::Buffers;
use crate::common::context::Tile;
use crate::common::pos::{BlockBox, BlockIndex, BlockPos, SectionPos};
use crate::common::section::{BlockSet, Section, SectionContent};
use crate::common::slant::Pose;
use crate::common::state::{Axis, Direction, StateId, StateSet, StateTable};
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
    pub pose: Pose,
}

/// Which blocks of a clipboard count.
#[derive(Debug, Default)]
pub struct Filter {
    /// Not blocks with these states.
    pub skipped: StateSet,
    /// Only those that match, asked where they were copied. The world around them is that of the
    /// clipboard.
    pub mask: Option<Box<dyn Mask>>,
    /// Whether biomes come along, also those of blocks that do not count.
    pub biomes: bool,
}

/// The blocks of a clipboard that count, and how they are turned.
#[derive(Debug)]
pub(super) struct Blocks {
    pub held: HeldClipboard,
    pub states: Arc<StateTable>,
    pub filter: Filter,
    /// The blocks that match the mask of the filter, for each section that was needed so far.
    matching: OnceLock<Vec<OnceLock<Box<BlockSet>>>>,
    pub lent: Arc<Lent>,
}

/// The buffers of a tile, or of several that take turns with them.
#[derive(Debug, Default)]
pub(super) struct Lent {
    blocks: Buffers<Section>,
    biomes: Buffers<Section<BiomeId>>,
    pub sources: Buffers<Sources>,
}

/// The blocks of a clipboard after quarter turns.
#[derive(Debug)]
struct Turned {
    blocks: Blocks,
    /// For x, y and z: the axis it comes from, where it starts there and which way it goes.
    axes: [(Axis, i32, i32); 3],
}

impl HeldClipboard {
    /// A clipboard as it was copied.
    pub const fn new(clipboard: Arc<Clipboard>) -> Self {
        Self {
            clipboard,
            pose: Pose::IDENTITY,
        }
    }

    /// The same, turned or mirrored further.
    #[must_use]
    pub fn turned(&self, further: impl Into<Pose>) -> Self {
        Self {
            clipboard: Arc::clone(&self.clipboard),
            pose: self.pose.then(further),
        }
    }

    /// The box it covers with its origin at a block.
    pub fn bounds_at(&self, at: BlockPos) -> BlockBox {
        let covered = self.pose.bounds(&self.around_origin());
        BlockBox::new(
            at.offset(numbers(covered.min())),
            at.offset(numbers(covered.max())),
        )
    }

    /// The lowest corner at the original place.
    pub(super) fn place(&self) -> BlockPos {
        self.bounds_at(self.clipboard.origin()).min()
    }

    /// The box before it is turned, counted from the origin.
    pub(super) fn around_origin(&self) -> BlockBox {
        let (bounds, origin) = (self.clipboard.bounds(), self.clipboard.origin());
        let [one, two] = [bounds.min(), bounds.max()].map(|corner| {
            BlockPos::new(
                corner.x.saturating_sub(origin.x),
                corner.y.saturating_sub(origin.y),
                corner.z.saturating_sub(origin.z),
            )
        });
        BlockBox::new(one, two)
    }

    /// Its blocks as they are pasted, those that `filter` lets through.
    pub fn tile(&self, states: &Arc<StateTable>, filter: Filter) -> Box<dyn Tile> {
        self.tile_with(states, filter, Arc::default())
    }

    /// The same with buffers that several tiles share.
    pub(super) fn tile_with(
        &self,
        states: &Arc<StateTable>,
        filter: Filter,
        lent: Arc<Lent>,
    ) -> Box<dyn Tile> {
        let blocks = Blocks {
            held: self.clone(),
            states: Arc::clone(states),
            filter,
            matching: OnceLock::new(),
            lent,
        };
        match self.pose.slant() {
            Some(slant) => Box::new(Slanted::new(blocks, slant)),
            None => Box::new(Turned {
                axes: self.axes(),
                blocks,
            }),
        }
    }

    /// For x, y and z of the turned box: the axis of the clipboard it comes from, where it starts
    /// there and which way it goes. Only for quarter turns.
    pub(crate) fn axes(&self) -> [(Axis, i32, i32); 3] {
        let bounds = self.clipboard.bounds();
        let (min, max) = (bounds.min(), bounds.max());
        let back = self.pose.turn().inverse();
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

impl Blocks {
    /// The blocks of a section that match the mask, at their original place.
    fn matching(
        &self,
        mask: &dyn Mask,
        content: &Content,
        at: SectionPos,
    ) -> io::Result<Option<&BlockSet>> {
        let all = self.matching.get_or_init(|| {
            let mut all = Vec::new();
            all.resize_with(content.grid().count().unwrap_or(0), OnceLock::new);
            all
        });
        let number = content.grid().number(at);
        let Some(matching) = number.and_then(|number| all.get(number)) else {
            return Ok(None);
        };
        if matching.get().is_none() {
            let mut set = Box::new(BlockSet::FULL);
            let around = Copied::around(content, at, mask);
            mask.retain(at, &around, &mut set);
            if let Some(error) = around.failure.into_inner() {
                return Err(error);
            }
            let _ = matching.set(set);
        }
        Ok(matching.get().map(|set| &**set))
    }

    /// Copies what counts of a section of the clipboard to the blocks of `part`, each from the
    /// place in it that `from` answers.
    pub fn copy(
        &self,
        content: &Content,
        (there, part): (SectionPos, &BlockSet),
        from: impl Fn(BlockIndex) -> BlockIndex,
        new: &mut SectionContent,
    ) -> io::Result<()> {
        let Some(packed) = content.section(there)? else {
            return Ok(());
        };
        if let Some(biomes) = packed.biomes.as_ref().filter(|_| self.filter.biomes) {
            let new = new.biomes_mut();
            let mut open = new.blocks_of(BiomeId::KEEP);
            open.intersect(part);
            let make = || Section::uniform(BiomeId::KEEP);
            self.lent.biomes.lend(make, |buffer| {
                biomes.unpack(buffer);
                new.fill_from(&open, buffer, &from, |biome| {
                    (biome != BiomeId::KEEP).then_some(biome)
                });
            });
        }
        let mut chosen = part.clone();
        if let Some(mask) = &self.filter.mask {
            let Some(matching) = self.matching(&**mask, content, there)? else {
                return Ok(());
            };
            let left_out = part.iter().filter(|&block| !matching.contains(from(block)));
            chosen.subtract(&left_out.collect());
        }
        let state = |state| {
            let is_part = state != StateId::KEEP && !self.filter.skipped.contains(state);
            is_part.then(|| self.states.posed(state, &self.held.pose))
        };
        let make = || Section::uniform(StateId::KEEP);
        self.lent.blocks.lend(make, |buffer| {
            packed.blocks.unpack(buffer);
            let blocks = (&*buffer, &*packed.entities);
            copy_blocks(blocks, &chosen, &from, state, new);
        });
        Ok(())
    }
}

impl Tile for Turned {
    fn size(&self) -> [u32; 3] {
        let size = self.blocks.held.clipboard.bounds().size();
        self.axes.map(|(axis, ..)| match axis {
            Axis::X => size[0],
            Axis::Y => size[1],
            Axis::Z => size[2],
        })
    }

    fn place(&self) -> BlockPos {
        self.blocks.held.place()
    }

    fn fill(
        &self,
        from: &[[i32; 16]; 3],
        set: &BlockSet,
        new: &mut SectionContent,
    ) -> io::Result<()> {
        let Ok(content) = self.blocks.held.clipboard.content() else {
            return Ok(());
        };
        let sources = std::array::from_fn(|to| {
            let (axis, start, step) = self.axes[to];
            // Only coordinates of the box count; the others may be anything.
            let from = from[to].map(|from| start.wrapping_add(from.wrapping_mul(step)));
            Source::new(axis, from)
        });
        let from = |block| place(&sources, block);
        let mut result = Ok(());
        for_sources(&sources, set, |there, part| {
            if result.is_ok() {
                result = self.blocks.copy(content, (there, part), from, new);
            }
        });
        result
    }
}

/// The sections of a clipboard around one of them, as a world for masks.
pub(super) struct Copied<'a> {
    content: &'a Content,
    /// Those that can be asked for.
    near: Grid,
    unpacked: Vec<OnceCell<Option<SectionContent>>>,
    /// Why one of them could not be read.
    pub failure: OnceCell<io::Error>,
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
            failure: OnceCell::new(),
        }
    }
}

impl OldWorld for Copied<'_> {
    fn section(&self, at: SectionPos) -> Option<&SectionContent> {
        let section = self.unpacked.get(self.near.number(at)?)?;
        let unpack = || {
            let packed = self.content.section(at).unwrap_or_else(|error| {
                let _ = self.failure.set(error);
                None
            })?;
            let mut content = SectionContent::keep(at.y);
            packed.blocks.unpack(&mut content.blocks);
            content.block_entities = packed.entities.to_vec();
            Some(content)
        };
        section.get_or_init(unpack).as_ref()
    }
}

const fn numbers(at: BlockPos) -> [i32; 3] {
    [at.x, at.y, at.z]
}
