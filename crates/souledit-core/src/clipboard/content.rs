//! What a clipboard holds, packed, in memory or on disk.

use std::borrow::Cow;
use std::fmt;
use std::io::{self, ErrorKind};
use std::ops::Deref;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, OnceLock};

use crate::common::biome::BiomeId;
use crate::common::pos::{BlockBox, BlockIndex, BlockPos, SECTION_BLOCKS, SectionPos};
use crate::common::section::{BlockEntity, PackedContent, PackedSection, Section};
use crate::common::state::StateId;
use crate::engine::{Memory, Permit};
use crate::world::Entity;

use super::file::{ClipFile, ClipWriter, Place, Vault, damaged};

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
    /// The clipboards of all players take as much memory as they may, and there is no disk for
    /// the rest.
    MemoryFull,
    /// The part on disk would take more than a clipboard may.
    FileFull,
    /// The disk does not take it.
    Disk(ErrorKind),
    /// There are more block entities than allowed.
    TooManyBlockEntities,
    /// There are more entities than allowed.
    TooManyEntities,
}

/// Where the content of a clipboard goes: into the memory of all clipboards, and what does not fit
/// there on disk.
#[derive(Clone, Debug)]
pub struct Room {
    /// The memory of all clipboards.
    pub memory: Arc<Memory>,
    /// Bytes that may be used beyond its bound, since the clipboard that is replaced frees them.
    pub spare: usize,
    /// The folder for the rest. Without one, more than the memory holds is too much.
    pub vault: Option<Arc<Vault>>,
    /// The most bytes of a clipboard on disk.
    pub max_file: u64,
}

/// The sections of a clipboard, and the file its owner has of them.
#[derive(Debug)]
pub struct Content {
    all: Arc<Sections>,
    /// The file that holds all of it, once there is one.
    whole: OnceLock<Arc<ClipFile>>,
    /// Whether it could not be written, and would not be the next time.
    is_unstorable: AtomicBool,
}

/// The sections of a clipboard. They lie as they did in the world, so copying shifts nothing.
#[derive(Debug)]
struct Sections {
    grid: Grid,
    /// By the numbers of `grid`.
    slots: Vec<Slot>,
    entities: Entities,
    /// Where the parts are that lie on disk.
    file: Option<Arc<ClipFile>>,
    totals: Totals,
    permit: Permit,
}

/// What is known about the whole.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Totals {
    pub blocks: u64,
    pub block_entities: u64,
    pub entities: u64,
    pub has_biomes: bool,
}

/// The place of a section.
#[derive(Debug)]
pub(super) enum Slot {
    /// It has no block.
    Nothing,
    Here(Box<PackedContent>),
    /// In the file.
    There(Place),
}

#[derive(Debug)]
pub(super) enum Entities {
    Here(Box<[Entity]>),
    There(Place),
}

/// A section of a clipboard, wherever it lies.
#[derive(Clone, Debug)]
pub(crate) enum Packed<'a> {
    Here(&'a PackedContent),
    There(Arc<PackedContent>),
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
    all: Sections,
    room: Room,
    /// Made for the first section that does not fit into the memory.
    writer: Option<ClipWriter>,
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

    /// Its content, for another clipboard with the same place and origin.
    pub fn into_content(self) -> Result<Content, Missing> {
        self.content.into_inner().unwrap_or(Err(Missing::Pending))
    }

    /// Gives it its content, or the reason why there will be none. Only the first call counts.
    pub fn fill(&self, content: Result<Content, Missing>) {
        // A copy that is cancelled after it is over changes nothing.
        let _ = self.content.set(content);
    }

    /// The same blocks for somebody else, who keeps a file of their own. Nothing is copied.
    pub fn for_another(&self) -> Result<Self, Missing> {
        let all = Arc::clone(&self.content()?.all);
        let other = Self::new(self.bounds, self.origin);
        other.fill(Ok(Content::of(all)));
        Ok(other)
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

impl Room {
    /// Only memory.
    pub const fn of(memory: Arc<Memory>) -> Self {
        Self {
            memory,
            spare: 0,
            vault: None,
            max_file: 0,
        }
    }

    /// Takes memory for what cannot lie on disk; `false` if there is none.
    pub(crate) fn take_list(&self, permit: &mut Permit, bytes: usize) -> bool {
        if self.vault.is_some() {
            permit.insist(bytes, self.spare)
        } else {
            permit.grow(bytes, self.spare)
        }
    }
}

impl From<io::Error> for Missing {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            ErrorKind::FileTooLarge => Self::FileFull,
            kind => Self::Disk(kind),
        }
    }
}

impl Deref for Packed<'_> {
    type Target = PackedContent;

    fn deref(&self) -> &PackedContent {
        match self {
            Self::Here(packed) => packed,
            Self::There(packed) => packed,
        }
    }
}

impl Content {
    fn of(all: Arc<Sections>) -> Self {
        Self {
            all,
            whole: OnceLock::new(),
            is_unstorable: AtomicBool::new(false),
        }
    }

    /// The number of blocks, air included.
    pub fn blocks(&self) -> u64 {
        self.all.totals.blocks
    }

    /// The number of block entities.
    pub fn block_entities(&self) -> u64 {
        self.all.totals.block_entities
    }

    /// The number of entities; those that ride others belong to them.
    pub fn entity_count(&self) -> u64 {
        self.all.totals.entities
    }

    /// Whether it knows biomes.
    pub fn has_biomes(&self) -> bool {
        self.all.totals.has_biomes
    }

    /// The memory it takes.
    pub fn bytes(&self) -> usize {
        self.all.permit.bytes()
    }

    /// The file that holds all of it, if there is one.
    pub fn file(&self) -> Option<&Arc<ClipFile>> {
        self.whole.get()
    }

    /// Where its sections lie.
    pub(crate) fn grid(&self) -> Grid {
        self.all.grid
    }

    /// Whether a section has a block.
    pub(crate) fn has(&self, at: SectionPos) -> bool {
        let slot = self
            .all
            .grid
            .number(at)
            .and_then(|at| self.all.slots.get(at));
        slot.is_some_and(|slot| !matches!(slot, Slot::Nothing))
    }

    /// The section at its original place, `None` if it has no block. Touches files if it lies
    /// there.
    pub(crate) fn section(&self, at: SectionPos) -> io::Result<Option<Packed<'_>>> {
        let slot = self
            .all
            .grid
            .number(at)
            .and_then(|at| self.all.slots.get(at));
        Ok(match slot {
            None | Some(Slot::Nothing) => None,
            Some(Slot::Here(packed)) => Some(Packed::Here(packed)),
            Some(Slot::There(place)) => Some(Packed::There(self.on_disk()?.section(*place)?)),
        })
    }

    /// The entities at their original places. Touches files if they lie there.
    pub(crate) fn entities(&self) -> io::Result<Cow<'_, [Entity]>> {
        Ok(match &self.all.entities {
            Entities::Here(entities) => Cow::Borrowed(entities),
            Entities::There(place) => Cow::Owned(self.on_disk()?.entities(*place)?),
        })
    }

    fn on_disk(&self) -> io::Result<&ClipFile> {
        self.all.file.as_deref().ok_or_else(damaged)
    }

    /// The content that a file holds.
    pub(super) fn of_file(
        grid: Grid,
        slots: Vec<Slot>,
        (entities, totals): (Entities, Totals),
        file: ClipFile,
        permit: Permit,
    ) -> Self {
        let file = Arc::new(file);
        let all = Sections {
            grid,
            slots,
            entities,
            file: Some(Arc::clone(&file)),
            totals,
            permit,
        };
        Self {
            whole: OnceLock::from(file),
            ..Self::of(Arc::new(all))
        }
    }

    pub(super) fn totals(&self) -> &Totals {
        &self.all.totals
    }

    pub(super) fn slots(&self) -> &[Slot] {
        &self.all.slots
    }

    pub(super) fn all_entities(&self) -> &Entities {
        &self.all.entities
    }

    /// The file with the parts that lie on disk.
    pub(super) fn part_file(&self) -> Option<&Arc<ClipFile>> {
        self.all.file.as_ref()
    }

    /// Notes that no file can hold all of it.
    pub(super) fn is_refused(&self) {
        self.is_unstorable.store(true, Relaxed);
    }

    /// Whether it is not on disk as a whole, but may still get there.
    pub fn waits_for_disk(&self) -> bool {
        self.file().is_none() && !self.is_unstorable.load(Relaxed)
    }

    /// A file holds all of it from now on.
    pub(super) fn is_whole_in(&self, file: Arc<ClipFile>) {
        let _ = self.whole.set(file);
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
    /// Begins the content of a box.
    pub fn new(bounds: &BlockBox, room: Room) -> Result<Self, Missing> {
        let grid = Grid::of(bounds);
        let count = grid.count().ok_or(Missing::MemoryFull)?;
        let mut permit = room.memory.take(0);
        // The list itself is always in the memory.
        if !room.take_list(&mut permit, count.saturating_mul(size_of::<Slot>())) {
            return Err(Missing::MemoryFull);
        }
        let mut slots = Vec::new();
        slots.resize_with(count, || Slot::Nothing);
        Ok(Self {
            all: Sections {
                grid,
                slots,
                entities: Entities::Here(Box::default()),
                file: None,
                totals: Totals::default(),
                permit,
            },
            room,
            writer: None,
        })
    }

    /// Adds a section at its original place, once. Blocks that are [`StateId::KEEP`] are not part
    /// of the clipboard; block entities belong to blocks that are. Sections outside the box are
    /// left out. Touches files if the memory is full.
    pub fn put(
        &mut self,
        at: SectionPos,
        blocks: &mut Section,
        entities: Vec<BlockEntity>,
        biomes: Option<&mut Section<BiomeId>>,
    ) -> Result<(), Missing> {
        let Some(number) = self.all.grid.number(at) else {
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
        let totals = &mut self.all.totals;
        totals.blocks += (SECTION_BLOCKS - nothing) as u64;
        totals.block_entities += packed.entities.len() as u64;
        totals.has_biomes |= packed.biomes.is_some();
        let bytes = size_of::<PackedContent>() + packed.bytes();
        let slot = if self.all.permit.grow(bytes, self.room.spare) {
            Slot::Here(Box::new(packed))
        } else {
            Slot::There(self.writer()?.section(&packed)?)
        };
        self.all.slots[number] = slot;
        Ok(())
    }

    /// Takes a section out again, so that another one can take its place. One that lies on disk
    /// stays.
    pub(super) fn take_out(&mut self, at: SectionPos) {
        let slot = self.all.grid.number(at);
        let Some(slot) = slot.and_then(|number| self.all.slots.get_mut(number)) else {
            return;
        };
        if let Slot::Here(packed) = slot {
            let all = BlockIndex::all().map(|block| packed.blocks.get(block));
            let totals = &mut self.all.totals;
            totals.blocks -= all.filter(|&state| state != StateId::KEEP).count() as u64;
            totals.block_entities -= packed.entities.len() as u64;
            let bytes = size_of::<PackedContent>() + packed.bytes();
            self.all.permit.shrink(bytes);
            *slot = Slot::Nothing;
        }
    }

    fn writer(&mut self) -> Result<&mut ClipWriter, Missing> {
        if self.writer.is_none() {
            let vault = self.room.vault.as_ref().ok_or(Missing::MemoryFull)?;
            self.writer = Some(ClipWriter::new(vault, self.room.max_file)?);
        }
        self.writer.as_mut().ok_or(Missing::MemoryFull)
    }

    /// The number of block entities so far.
    pub const fn block_entities(&self) -> u64 {
        self.all.totals.block_entities
    }

    /// The content with the entities at their original places. Touches files if not all of it is
    /// in the memory.
    pub fn finish(mut self, entities: Vec<Entity>) -> Result<Content, Missing> {
        self.all.totals.entities = entities.len() as u64;
        let bytes = entities.iter().map(Entity::bytes).sum();
        self.all.entities = if self.all.permit.grow(bytes, self.room.spare) {
            Entities::Here(entities.into())
        } else {
            Entities::There(self.writer()?.entities(&entities)?)
        };
        if let Some(writer) = self.writer.take() {
            self.all.file = Some(writer.finish()?);
        }
        Ok(Content::of(Arc::new(self.all)))
    }
}
