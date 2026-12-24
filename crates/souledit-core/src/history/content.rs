//! How sections and entities look inside a record.
//!
//! A section is its height, then blocks, block entities (old, new) and biomes. Blocks and biomes
//! are the set of changed positions with the old and the new values there. States and biomes are
//! numbers whose names the file holds.

use std::borrow::Cow;

use super::frame::Place;
use crate::common::biome::BiomeId;
use crate::common::bytes::{Bytes, put_block};
use crate::common::nbt::{EncodedCompound, Limits};
use crate::common::pos::{BlockIndex, SECTION_BLOCKS};
use crate::common::section::{BlockEntity, BlockSet, Section, SectionContent};
use crate::common::state::StateId;
use crate::engine::Change;
use crate::engine::EntityChange;
use crate::entity;
use crate::upgrade::{Origin, RecordKind};
use crate::world::Entity;

/// More than the data of one block entity ever takes in memory.
const NBT_LIMITS: Limits = Limits::of_bytes(256 << 20);

/// How a set of positions is stored.
mod set {
    pub const NONE: u8 = 0;
    pub const ALL: u8 = 1;
    pub const SOME: u8 = 2;
}

/// Marks a palette entry or a value that is not used.
const UNUSED: u16 = u16::MAX;

/// Block states and biomes: numbers of the server in this run.
pub(super) trait Value: Copy + Eq {
    const KEEP: Self;
    fn number(self) -> u16;
}

impl Value for StateId {
    const KEEP: Self = Self::KEEP;
    fn number(self) -> u16 {
        self.get()
    }
}

impl Value for BiomeId {
    const KEEP: Self = Self::KEEP;
    fn number(self) -> u16 {
        self.get()
    }
}

/// The numbers under which a file knows values. The server's own numbers would not do: a file can
/// grow after a restart that has changed them.
#[derive(Debug)]
pub(super) struct Names<T> {
    /// By the server's number; `UNUSED` for values the file does not know.
    numbers: Vec<u16>,
    count: u16,
    /// Values to be named before what was written last, in the order of their numbers.
    pub new: Vec<T>,
}

impl<T: Value> Names<T> {
    const fn new() -> Self {
        Self {
            numbers: Vec::new(),
            count: 0,
            new: Vec::new(),
        }
    }

    fn know(&mut self, value: T) -> u16 {
        let at = usize::from(value.number());
        if at >= self.numbers.len() {
            self.numbers.resize(at + 1, UNUSED);
        }
        self.numbers[at] = self.count;
        self.count = self.count.saturating_add(1);
        self.numbers[at]
    }

    fn number(&mut self, value: T) -> u16 {
        let known = self.numbers.get(usize::from(value.number()));
        known.copied().filter(|&n| n != UNUSED).unwrap_or_else(|| {
            self.new.push(value);
            self.know(value)
        })
    }
}

/// What the numbers of a file mean in this run of the server.
#[derive(Debug, Default)]
pub(super) struct Meaning {
    pub states: Vec<StateId>,
    pub biomes: Vec<BiomeId>,
    /// Which version has written the records from a place on. There are several if the game was
    /// updated between an edit and its undo.
    pub origins: Vec<(u64, Origin)>,
}

/// Writes contents, with buffers for reuse.
#[derive(Debug)]
pub(super) struct Writer {
    pub states: Names<StateId>,
    pub biomes: Names<BiomeId>,
    values: Values,
}

#[derive(Debug)]
struct Values {
    picked: Box<[u16; SECTION_BLOCKS]>,
    /// The place of each palette entry among those that are written.
    places: Vec<u16>,
}

/// The positions a change of blocks is about: other states, or other data at the same state.
pub(super) fn changed_blocks(new: &SectionContent) -> BlockSet {
    let mut set = set_values(&new.blocks);
    for entity in &new.block_entities {
        set.insert(entity.block);
    }
    set
}

/// The positions that are not "keep".
pub(super) fn set_values<T: Value>(section: &Section<T>) -> BlockSet {
    section.blocks_where(|value| value != T::KEEP)
}

impl Writer {
    pub fn new() -> Self {
        Self {
            states: Names::new(),
            biomes: Names::new(),
            values: Values {
                picked: Box::new([0; SECTION_BLOCKS]),
                places: Vec::new(),
            },
        }
    }

    /// Goes on with a file that has names already.
    pub fn know(&mut self, meaning: &Meaning) {
        for &state in &meaning.states {
            self.states.know(state);
        }
        for &biome in &meaning.biomes {
            self.biomes.know(biome);
        }
    }

    /// Appends the change of a section and answers how many blocks change.
    pub fn put_change(&mut self, change: &Change<'_>, out: &mut Vec<u8>) -> u32 {
        let Change { old, new } = change;
        out.extend_from_slice(&new.y.to_le_bytes());
        let changed = changed_blocks(new);
        let mut states = Cow::Borrowed(&new.blocks);
        if !new.block_entities.is_empty() {
            // Where only the data changes, the state is "keep"; the record names it.
            for entity in &new.block_entities {
                if states.get(entity.block) == StateId::KEEP {
                    states
                        .to_mut()
                        .set(entity.block, old.blocks.get(entity.block));
                }
            }
        }
        if put_set(&changed, out) {
            for section in [&old.blocks, &*states] {
                self.values.put(&mut self.states, section, &changed, out);
            }
        }
        for content in [old, new] {
            put_block_entities(&content.block_entities, &changed, out);
        }
        let biomes = new.biomes.as_ref().zip(old.biomes.as_ref());
        let changed_biomes = biomes.map_or(BlockSet::EMPTY, |(new, _)| set_values(new));
        if put_set(&changed_biomes, out)
            && let Some((new, old)) = biomes
        {
            for section in [old, new] {
                self.values
                    .put(&mut self.biomes, section, &changed_biomes, out);
            }
        }
        changed.count()
    }

    /// Appends what a section holds, where it is not "keep".
    pub fn put_content(&mut self, content: &SectionContent, out: &mut Vec<u8>) {
        out.extend_from_slice(&content.y.to_le_bytes());
        let set = set_values(&content.blocks);
        if put_set(&set, out) {
            self.values
                .put(&mut self.states, &content.blocks, &set, out);
        }
        put_block_entities(&content.block_entities, &set, out);
        let set = content.biomes.as_ref().map_or(BlockSet::EMPTY, set_values);
        if put_set(&set, out)
            && let Some(biomes) = &content.biomes
        {
            self.values.put(&mut self.biomes, biomes, &set, out);
        }
    }

    /// Appends entities that an edit adds or removes. One without data stands for one that is not
    /// there: the edit did not add it, or there was none to remove.
    pub fn put_entities(change: EntityChange, entities: &[Entity], out: &mut Vec<u8>) {
        let (added, removed) = match change {
            EntityChange::Added => (entities, &[][..]),
            EntityChange::Removed => (&[][..], entities),
        };
        for entities in [added, removed] {
            entity::write(entities, out);
        }
    }
}

impl Values {
    /// Appends the values at `set`: the palette, then for each position its place in it, in as
    /// few bits as fit.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "places are below the palette's length, which is checked for each form"
    )]
    fn put<T: Value>(
        &mut self,
        names: &mut Names<T>,
        section: &Section<T>,
        set: &BlockSet,
        out: &mut Vec<u8>,
    ) {
        let palette = section.palette();
        let Some(indices) = section.indices() else {
            out.extend_from_slice(&1_u16.to_le_bytes());
            out.extend_from_slice(&names.number(palette[0]).to_le_bytes());
            return;
        };
        let picked = if set.is_full() {
            &indices[..]
        } else {
            let count = pick(indices, set, &mut self.picked);
            &self.picked[..count]
        };
        self.places.clear();
        self.places.resize(palette.len(), UNUSED);
        for &index in picked {
            self.places[usize::from(index)] = 0;
        }
        let start = out.len();
        out.extend_from_slice(&[0; 2]);
        let mut count = 0;
        for (place, value) in self.places.iter_mut().zip(palette) {
            if *place != UNUSED {
                *place = count;
                count += 1;
                out.extend_from_slice(&names.number(*value).to_le_bytes());
            }
        }
        out[start..start + 2].copy_from_slice(&count.to_le_bytes());
        let places = &self.places[..];
        let place = |index: u16| places[usize::from(index)];
        match count {
            0..=1 => {}
            2..=16 => {
                let (pairs, last) = picked.as_chunks();
                out.extend(pairs.iter().map(|&[a, b]| (place(a) | place(b) << 4) as u8));
                out.extend(last.iter().map(|&a| place(a) as u8));
            }
            17..=256 => out.extend(picked.iter().map(|&index| place(index) as u8)),
            _ => out.extend(picked.iter().flat_map(|&index| place(index).to_le_bytes())),
        }
    }
}

/// Moves the indices at `set` to the front of `picked` and answers how many they are.
fn pick(
    indices: &[u16; SECTION_BLOCKS],
    set: &BlockSet,
    picked: &mut [u16; SECTION_BLOCKS],
) -> usize {
    let mut count = 0;
    for (blocks, &word) in indices.as_chunks::<64>().0.iter().zip(set.words()) {
        if word == !0 {
            picked[count..count + 64].copy_from_slice(blocks);
            count += 64;
            continue;
        }
        let mut left = word;
        while left != 0 {
            picked[count] = blocks[left.trailing_zeros() as usize & 63];
            count += 1;
            left &= left - 1;
        }
    }
    count
}

/// Appends a set and answers whether anything is in it.
fn put_set(set: &BlockSet, out: &mut Vec<u8>) -> bool {
    if set.is_empty() {
        out.push(set::NONE);
        return false;
    }
    if set.is_full() {
        out.push(set::ALL);
    } else {
        out.push(set::SOME);
        out.extend(set.words().iter().flat_map(|word| word.to_le_bytes()));
    }
    true
}

fn put_block_entities(entities: &[BlockEntity], within: &BlockSet, out: &mut Vec<u8>) {
    let entities = entities.iter().filter(|e| within.contains(e.block));
    let count = u16::try_from(entities.clone().count()).unwrap_or(u16::MAX);
    out.extend_from_slice(&count.to_le_bytes());
    for entity in entities {
        let block = u16::try_from(entity.block.get()).unwrap_or(u16::MAX);
        out.extend_from_slice(&block.to_le_bytes());
        put_block(out, entity.data.as_bytes());
    }
}

impl Meaning {
    /// Which version has written the record at a place.
    pub fn origin(&self, at: u64) -> Option<&Origin> {
        let known = self.origins.partition_point(|&(from, _)| from <= at);
        self.origins[..known].last().map(|(_, origin)| origin)
    }

    /// Reads what [`Writer::put_change`] wrote into the record at `place`. `None` if it makes no
    /// sense.
    pub fn read_change(
        &self,
        place: Place,
        bytes: &mut Bytes<'_>,
        old: &mut SectionContent,
        new: &mut SectionContent,
    ) -> Option<()> {
        let origin = self.origin(place.start)?;
        let y = bytes.i32()?;
        old.reset(y);
        new.reset(y);
        if let Some(set) = read_set(bytes)? {
            read_values(bytes, &set, &self.states, &mut old.blocks)?;
            read_values(bytes, &set, &self.states, &mut new.blocks)?;
        }
        for content in [&mut *old, &mut *new] {
            read_block_entities(bytes, origin, &mut content.block_entities)?;
        }
        if let Some(set) = read_set(bytes)? {
            for content in [old, new] {
                let biomes = content.biomes.insert(Section::uniform(BiomeId::KEEP));
                read_values(bytes, &set, &self.biomes, biomes)?;
            }
        }
        Some(())
    }

    /// Reads what [`Writer::put_content`] wrote.
    pub fn read_content(
        &self,
        place: Place,
        bytes: &mut Bytes<'_>,
        into: &mut SectionContent,
    ) -> Option<()> {
        into.reset(bytes.i32()?);
        if let Some(set) = read_set(bytes)? {
            read_values(bytes, &set, &self.states, &mut into.blocks)?;
        }
        read_block_entities(bytes, self.origin(place.start)?, &mut into.block_entities)?;
        if let Some(set) = read_set(bytes)? {
            let biomes = into.biomes.insert(Section::uniform(BiomeId::KEEP));
            read_values(bytes, &set, &self.biomes, biomes)?;
        }
        Some(())
    }
}

/// Reads the entities added and removed.
pub(super) fn read_entities(mut bytes: Bytes<'_>, origin: &Origin) -> Option<[Vec<Entity>; 2]> {
    let mut lists = [entity::read(&mut bytes)?, entity::read(&mut bytes)?];
    for entity in lists.iter_mut().flatten() {
        // One without data stands for one that is gone.
        if !entity.data.is_empty() {
            let data = std::mem::replace(&mut entity.data, EncodedCompound::empty());
            entity.data = origin.now(RecordKind::Entity, data);
        }
    }
    bytes.is_empty().then_some(lists)
}

/// Reads a set, `Some(None)` for an empty one.
#[allow(
    clippy::option_option,
    reason = "no set and damage are different things"
)]
fn read_set(bytes: &mut Bytes<'_>) -> Option<Option<BlockSet>> {
    match bytes.u8()? {
        set::NONE => Some(None),
        set::ALL => Some(Some(BlockSet::FULL)),
        set::SOME => {
            let mut words = [0; 64];
            for word in &mut words {
                *word = bytes.u64()?;
            }
            Some(Some(BlockSet::from_words(words)))
        }
        _ => None,
    }
}

/// Reads values for the positions of a set into a section that is "keep".
fn read_values<T: Value>(
    bytes: &mut Bytes<'_>,
    set: &BlockSet,
    meaning: &[T],
    into: &mut Section<T>,
) -> Option<()> {
    let count = usize::from(bytes.u16()?);
    let positions = set.count() as usize;
    if count == 0 || count > positions {
        return None;
    }
    let mut palette = Vec::with_capacity(count + 1);
    for _ in 0..count {
        palette.push(*meaning.get(usize::from(bytes.u16()?))?);
    }
    if count == 1 {
        into.fill_set(set, palette[0]);
        return Some(());
    }
    let mut picked = [0_u16; SECTION_BLOCKS];
    let picked = &mut picked[..positions];
    if count <= 16 {
        let packed = bytes.take(positions.div_ceil(2))?;
        for (pair, byte) in picked.chunks_mut(2).zip(packed) {
            pair[0] = u16::from(byte & 15);
            if let Some(second) = pair.get_mut(1) {
                *second = u16::from(byte >> 4);
            }
        }
    } else if count <= 256 {
        for (place, byte) in picked.iter_mut().zip(bytes.take(positions)?) {
            *place = u16::from(*byte);
        }
    } else {
        for (place, pair) in picked
            .iter_mut()
            .zip(bytes.take(positions * 2)?.as_chunks().0)
        {
            *place = u16::from_le_bytes(*pair);
        }
    }
    if set.is_full() {
        return into.load(&palette, picked).ok();
    }
    // There is a position outside the set, so with "keep" the palette still fits. It comes last:
    // the places stay as they are.
    let keep = u16::try_from(count).ok()?;
    if picked.iter().any(|&place| place >= keep) {
        return None;
    }
    palette.push(T::KEEP);
    let mut indices = [keep; SECTION_BLOCKS];
    for (block, place) in set.iter().zip(picked) {
        indices[block.get()] = *place;
    }
    into.load(&palette, &indices).ok()
}

fn read_block_entities(
    bytes: &mut Bytes<'_>,
    origin: &Origin,
    into: &mut Vec<BlockEntity>,
) -> Option<()> {
    for _ in 0..bytes.u16()? {
        let block = BlockIndex::new(usize::from(bytes.u16()?))?;
        let data = EncodedCompound::from_bytes(bytes.block()?, NBT_LIMITS).ok()?;
        let data = origin.now(RecordKind::BlockEntity, data);
        into.push(BlockEntity { block, data });
    }
    Some(())
}
