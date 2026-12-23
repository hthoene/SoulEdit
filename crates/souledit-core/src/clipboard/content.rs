//! The blocks of a clipboard, packed.

use std::fmt;
use std::sync::{Arc, OnceLock};

use crate::common::biome::BiomeId;
use crate::common::pos::{BlockBox, BlockPos, SECTION_BLOCKS, SectionPos};
use crate::common::section::{BlockEntity, PackedSection, Section};
use crate::common::state::StateId;
use crate::engine::{Memory, Permit};

/// The blocks of a box in a world. Place and origin are known as soon as the copy is
/// ordered, so that the next commands can work with it; the content follows once, when the copy
/// is over.
pub struct Clipboard {
    bounds: BlockBox,
    origin: BlockPos,
    content: OnceLock<Result<Content, Missing>>,
}

/// Why a clipboard has no content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Missing {
    /// The copy is not over yet.
    Pending,
    /// The copy ended early.
    Cancelled,
    /// The clipboards of all players take as much memory as they may.
    MemoryFull,
    /// There are more block entities than allowed.
    TooManyBlockEntities,
}

/// The sections of a clipboard. They lie as they did in the world, so copying shifts nothing.
#[derive(Debug)]
pub struct Content {
    grid: Grid,
    /// By the numbers of `grid`; `None` for those without a block.
    sections: Vec<Option<PackedContent>>,
    blocks: u64,
    block_entities: u64,
    has_biomes: bool,
    permit: Permit,
}

/// A section of a clipboard.
#[derive(Debug)]
pub(crate) struct PackedContent {
    /// The states, [`StateId::KEEP`] for what is not part of the clipboard.
    pub blocks: PackedSection,
    pub entities: Box<[BlockEntity]>,
    /// Only a file brings them so far.
    pub biomes: Option<PackedSection<BiomeId>>,
}

/// A box of sections, numbered first along x, then z, then y.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Grid {
    pub low: SectionPos,
    pub high: SectionPos,
}

/// Puts the content of a clipboard together.
#[derive(Debug)]
pub struct ContentBuilder {
    content: Content,
    /// Bytes that may be used beyond the bound, since the clipboard that is replaced frees them.
    spare: usize,
}

impl Clipboard {
    /// A clipboard whose content follows: a box of a world, and the block that lies where it is
    /// pasted.
    pub const fn new(bounds: BlockBox, origin: BlockPos) -> Self {
        Self {
            bounds,
            origin,
            content: OnceLock::new(),
        }
    }

    /// Its original place.
    pub const fn bounds(&self) -> BlockBox {
        self.bounds
    }

    /// The block around which it turns and that comes to lie where it is pasted.
    pub const fn origin(&self) -> BlockPos {
        self.origin
    }

    /// The blocks, or why there are none.
    pub fn content(&self) -> Result<&Content, Missing> {
        match self.content.get() {
            Some(Ok(content)) => Ok(content),
            Some(Err(missing)) => Err(*missing),
            None => Err(Missing::Pending),
        }
    }

    /// Gives it its content, or the reason why there will be none. Only the first call counts.
    pub fn fill(&self, content: Result<Content, Missing>) {
        // A copy that is cancelled after it is over changes nothing.
        let _ = self.content.set(content);
    }
}

impl fmt::Debug for Clipboard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Clipboard")
            .field("bounds", &self.bounds)
            .field("origin", &self.origin)
            .finish_non_exhaustive()
    }
}

impl Content {
    /// The number of blocks, air included.
    pub const fn blocks(&self) -> u64 {
        self.blocks
    }

    /// The number of block entities.
    pub const fn block_entities(&self) -> u64 {
        self.block_entities
    }

    /// Whether it knows biomes.
    pub const fn has_biomes(&self) -> bool {
        self.has_biomes
    }

    /// The memory it takes.
    pub const fn bytes(&self) -> usize {
        self.permit.bytes()
    }

    /// Where its sections lie.
    pub(crate) const fn grid(&self) -> Grid {
        self.grid
    }

    /// The section at its original place, `None` if it has no block.
    pub(crate) fn section(&self, at: SectionPos) -> Option<&PackedContent> {
        self.sections.get(self.grid.number(at)?)?.as_ref()
    }
}

impl Grid {
    /// All sections of a box.
    pub const fn of(bounds: &BlockBox) -> Self {
        Self {
            low: bounds.min().section(),
            high: bounds.max().section(),
        }
    }

    /// Sections along x, y and z.
    fn size(&self) -> [usize; 3] {
        let (low, high) = (self.low, self.high);
        let ends = [(low.x, high.x), (low.y, high.y), (low.z, high.z)];
        ends.map(|(low, high)| high.abs_diff(low) as usize + 1)
    }

    /// How many sections it has, `None` if they cannot be counted.
    pub fn count(&self) -> Option<usize> {
        let mut size = self.size().into_iter();
        size.try_fold(1, usize::checked_mul)
    }

    /// The section with a number.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        reason = "numbers of the grid lie between its corners"
    )]
    pub fn section(&self, number: usize) -> SectionPos {
        let [width, _, length] = self.size();
        let (x, rest) = (number % width, number / width);
        self.low
            .offset([x as i32, (rest / length) as i32, (rest % length) as i32])
    }

    /// The number of a section, `None` outside.
    pub fn number(&self, at: SectionPos) -> Option<usize> {
        let [width, height, length] = self.size();
        let along = |at: i32, low: i32, size: usize| {
            let step = usize::try_from(i64::from(at) - i64::from(low)).ok()?;
            (step < size).then_some(step)
        };
        let x = along(at.x, self.low.x, width)?;
        let y = along(at.y, self.low.y, height)?;
        let z = along(at.z, self.low.z, length)?;
        Some((y * length + z) * width + x)
    }
}

impl ContentBuilder {
    /// Begins the content of a box. `spare` bytes may be used beyond the bound of the memory.
    pub fn new(bounds: &BlockBox, memory: &Arc<Memory>, spare: usize) -> Result<Self, Missing> {
        let grid = Grid::of(bounds);
        let count = grid.count().ok_or(Missing::MemoryFull)?;
        let mut permit = memory.take(0);
        let bytes = count.saturating_mul(size_of::<Option<PackedContent>>());
        if !permit.grow(bytes, spare) {
            return Err(Missing::MemoryFull);
        }
        let mut sections = Vec::new();
        sections.resize_with(count, || None);
        Ok(Self {
            content: Content {
                grid,
                sections,
                blocks: 0,
                block_entities: 0,
                has_biomes: false,
                permit,
            },
            spare,
        })
    }

    /// Adds a section at its original place, once. Blocks that are [`StateId::KEEP`] are not part
    /// of the clipboard; block entities belong to blocks that are. Sections outside the box are
    /// left out.
    pub fn put(
        &mut self,
        at: SectionPos,
        blocks: &mut Section,
        entities: Vec<BlockEntity>,
        biomes: Option<&mut Section<BiomeId>>,
    ) -> Result<(), Missing> {
        let Some(number) = self.content.grid.number(at) else {
            return Ok(());
        };
        let nothing = blocks.blocks_of(StateId::KEEP).count() as usize;
        if nothing == SECTION_BLOCKS {
            return Ok(());
        }
        let packed = PackedContent {
            blocks: PackedSection::pack(blocks),
            entities: entities.into(),
            biomes: biomes.map(PackedSection::pack),
        };
        let data = packed.entities.iter().map(|e| e.data.as_bytes().len());
        let bytes = packed.blocks.bytes() + size_of_val(&*packed.entities) + data.sum::<usize>();
        let bytes = bytes + packed.biomes.as_ref().map_or(0, PackedSection::bytes);
        if !self.content.permit.grow(bytes, self.spare) {
            return Err(Missing::MemoryFull);
        }
        self.content.blocks += (SECTION_BLOCKS - nothing) as u64;
        self.content.block_entities += packed.entities.len() as u64;
        self.content.has_biomes |= packed.biomes.is_some();
        self.content.sections[number] = Some(packed);
        Ok(())
    }

    /// The number of block entities so far.
    pub const fn block_entities(&self) -> u64 {
        self.content.block_entities
    }

    /// The content.
    pub fn finish(self) -> Content {
        self.content
    }
}
