//! The working form of a section: a palette and one index per block.

use super::BlockSet;
use crate::common::pos::{BlockIndex, SECTION_BLOCKS};
use crate::common::state::{StateId, StateSet};

/// The most choices [`Section::fill_with`] takes: with the 4096 values a section can hold they
/// still have a 16-bit index each.
pub const MAX_CHOICES: usize = u16::MAX as usize - SECTION_BLOCKS;

/// Marks a palette entry that no block has.
const UNUSED: u16 = u16::MAX;

/// One value per block of a section, block states unless named otherwise: one value everywhere, or
/// a palette with 4096 indices in the form the server reads and writes.
///
/// A buffer: filling it again reuses its memory. The palette may hold values twice and values that
/// no block has; equality compares the blocks.
#[derive(Clone, Debug)]
pub struct Section<T = StateId> {
    /// Never empty. With a single entry every block has it and `indices` is out of date.
    palette: Vec<T>,
    /// All below the palette's length while that is above 1. Absent until first needed.
    indices: Option<Box<[u16; SECTION_BLOCKS]>>,
}

/// Why given content is not a section.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SectionError {
    /// The palette has this many entries instead of 1 to 4096.
    PaletteLength(usize),
    /// There are this many indices instead of 4096.
    IndexCount(usize),
    /// An index points behind the palette.
    IndexOutOfRange(u16),
}

impl<T: Copy + Eq> Section<T> {
    /// A section with one value everywhere. Reserves no indices.
    pub fn uniform(value: T) -> Self {
        Self {
            palette: vec![value],
            indices: None,
        }
    }

    /// Gives every block the same value.
    pub fn fill(&mut self, value: T) {
        self.palette.clear();
        self.palette.push(value);
    }

    /// Takes over content from outside, after checking it. A palette of one entry needs no
    /// indices. On an error the section keeps its content.
    pub fn load(&mut self, palette: &[T], indices: &[u16]) -> Result<(), SectionError> {
        if palette.is_empty() || palette.len() > SECTION_BLOCKS {
            return Err(SectionError::PaletteLength(palette.len()));
        }
        if palette.len() > 1 {
            let indices: &[u16; SECTION_BLOCKS] = indices
                .try_into()
                .map_err(|_| SectionError::IndexCount(indices.len()))?;
            let highest = indices.iter().fold(0, |high, &i| high.max(i));
            if usize::from(highest) >= palette.len() {
                return Err(SectionError::IndexOutOfRange(highest));
            }
            self.buffer().copy_from_slice(indices);
        }
        self.palette.clear();
        self.palette.extend_from_slice(palette);
        Ok(())
    }

    /// Takes over another section's content.
    pub fn copy_from(&mut self, other: &Self) {
        self.palette.clone_from(&other.palette);
        if let Some(indices) = other.indices() {
            self.buffer().copy_from_slice(indices);
        }
    }

    /// Replaces the content by the values that `index` finds in a palette of 1 to 4096 entries.
    /// A place behind the palette counts as its first.
    pub(crate) fn replace(&mut self, palette: &[T], index: impl Fn(usize) -> u8) {
        let Some(&first) = palette.first() else {
            return;
        };
        if palette.len() == 1 {
            return self.fill(first);
        }
        let count = palette.len();
        for (at, place) in self.replace_content(palette).iter_mut().enumerate() {
            let index = u16::from(index(at));
            *place = if usize::from(index) < count { index } else { 0 };
        }
    }

    /// Takes over the values of another section as `value` changes them; asked once for each that
    /// occurs. Afterwards the palette holds each value once.
    pub(crate) fn map_from<U: Copy + Eq>(
        &mut self,
        source: &mut Section<U>,
        mut value: impl FnMut(U) -> T,
    ) {
        source.compact();
        let mut palette = Vec::with_capacity(source.palette.len());
        let mut place = |&old: &U| {
            let value = value(old);
            let known = palette.iter().position(|&known| known == value);
            index_of(known.unwrap_or_else(|| {
                palette.push(value);
                palette.len() - 1
            }))
        };
        let places: Vec<u16> = source.palette.iter().map(&mut place).collect();
        if let ([only], _) | ([only, ..], None) = (&palette[..], source.indices()) {
            return self.fill(*only);
        }
        let Some(indices) = source.indices() else {
            return;
        };
        let new = self.replace_content(&palette);
        for (new, &old) in new.iter_mut().zip(indices) {
            *new = places[usize::from(old)];
        }
    }

    /// The value everywhere, if the palette has only one. `None` does not prove that values differ.
    pub fn as_uniform(&self) -> Option<T> {
        match self.palette[..] {
            [value] => Some(value),
            _ => None,
        }
    }

    /// The values that occur. Some may occur twice or belong to no block.
    pub fn palette(&self) -> &[T] {
        &self.palette
    }

    /// The place of each block's value in the palette, `None` with one value everywhere.
    pub fn indices(&self) -> Option<&[u16; SECTION_BLOCKS]> {
        self.indices.as_deref().filter(|_| self.palette.len() > 1)
    }

    /// The value of one block.
    pub fn get(&self, block: BlockIndex) -> T {
        self.palette[self.indices().map_or(0, |i| usize::from(i[block.get()]))]
    }

    /// Gives one block a value. For many blocks use [`fill_set`](Self::fill_set) or
    /// [`fill_with`](Self::fill_with).
    pub fn set(&mut self, block: BlockIndex, value: T) {
        if self.as_uniform() != Some(value) {
            let entry = self.entry(value);
            self.buffer()[block.get()] = entry;
        }
    }

    /// Gives the blocks of `set` the same value.
    #[allow(clippy::cast_possible_truncation, reason = "takes 16 of the 64 bits")]
    pub fn fill_set(&mut self, set: &BlockSet, value: T) {
        if set.is_full() {
            return self.fill(value);
        }
        if set.is_empty() || self.as_uniform() == Some(value) {
            return;
        }
        let entry = self.entry(value);
        for (blocks, &word) in self
            .buffer()
            .as_chunks_mut::<64>()
            .0
            .iter_mut()
            .zip(set.words())
        {
            if word == !0 {
                *blocks = [entry; 64];
                continue;
            }
            if word == 0 {
                continue;
            }
            for (at, row) in blocks.as_chunks_mut::<16>().0.iter_mut().enumerate() {
                // One comparison per block instead of a loop over the bits becomes vector code.
                let bits = (word >> (at * 16)) as u16;
                for (x, index) in row.iter_mut().enumerate() {
                    *index = if bits & 1 << x == 0 { *index } else { entry };
                }
            }
        }
    }

    /// Gives each block of `set` the choice whose place in `choices` `pick` answers. A place
    /// behind the list, or behind [`MAX_CHOICES`], leaves the block as it is.
    pub fn fill_with(
        &mut self,
        set: &BlockSet,
        choices: &[T],
        mut pick: impl FnMut(BlockIndex) -> usize,
    ) {
        if set.is_empty() {
            return;
        }
        let choices = &choices[..choices.len().min(MAX_CHOICES)];
        // Adding the choices without looking for them costs a few palette entries and saves a
        // search per choice.
        let base = self.reserve_entries(choices.len());
        self.palette.extend_from_slice(choices);
        let count = choices.len();
        let buffer = self.buffer();
        for block in set.iter() {
            let choice = pick(block);
            if choice < count {
                buffer[block.get()] = index_of(base + choice);
            }
        }
    }

    /// As [`fill_with`](Self::fill_with), with the place of each block's choice in a list.
    #[allow(clippy::cast_possible_truncation, reason = "takes 16 of the 64 bits")]
    pub fn fill_picked(&mut self, set: &BlockSet, choices: &[T], picks: &[u16; SECTION_BLOCKS]) {
        if set.is_empty() || choices.is_empty() {
            return;
        }
        let choices = &choices[..choices.len().min(MAX_CHOICES)];
        let base = index_of(self.reserve_entries(choices.len()));
        self.palette.extend_from_slice(choices);
        let count = index_of(choices.len());
        let rows = self.buffer().as_chunks_mut::<16>().0.iter_mut();
        for (at, (row, picks)) in rows.zip(picks.as_chunks::<16>().0).enumerate() {
            let bits = (set.words()[at / 4] >> (at % 4 * 16)) as u16;
            if bits == 0 {
                continue;
            }
            for (x, (index, &pick)) in row.iter_mut().zip(picks).enumerate() {
                let taken = bits & 1 << x != 0 && pick < count;
                *index = if taken {
                    base.wrapping_add(pick)
                } else {
                    *index
                };
            }
        }
    }

    /// Gives each block of `set` the value that `source` has at the block `from` answers, as
    /// changed by `value`; for `None` the block stays as it is. `value` is asked once per palette
    /// entry, or per block if there are very many.
    pub fn fill_from(
        &mut self,
        set: &BlockSet,
        source: &Self,
        from: impl Fn(BlockIndex) -> BlockIndex,
        mut value: impl FnMut(T) -> Option<T>,
    ) {
        const UNSEEN: u32 = u32::MAX;
        const LEAVE: u32 = u32::MAX - 1;
        if set.is_empty() {
            return;
        }
        let Some(indices) = source.indices() else {
            if let Some(value) = value(source.palette[0]) {
                self.fill_set(set, value);
            }
            return;
        };
        let mut entries = [UNSEEN; 256];
        if source.palette.len() > entries.len() {
            for block in set.iter() {
                if let Some(value) = value(source.get(from(block))) {
                    self.set(block, value);
                }
            }
            return;
        }
        // Dropping entries later would make the places known so far wrong.
        self.reserve_entries(entries.len());
        for block in set.iter() {
            let place = usize::from(indices[from(block).get()]);
            let mut entry = entries[place];
            if entry == UNSEEN {
                entry = value(source.palette[place]).map_or(LEAVE, |v| self.entry(v).into());
                entries[place] = entry;
            }
            if entry != LEAVE {
                self.buffer()[block.get()] = index_of(entry as usize);
            }
        }
    }

    /// The blocks that have a value.
    pub fn blocks_of(&self, value: T) -> BlockSet {
        self.blocks_where(|other| other == value)
    }

    /// Drops palette entries that no block has.
    pub fn compact(&mut self) {
        let Some(indices) = self
            .indices
            .as_deref_mut()
            .filter(|_| self.palette.len() > 1)
        else {
            return;
        };
        let mut places = vec![UNUSED; self.palette.len()];
        for &i in &*indices {
            places[usize::from(i)] = 0;
        }
        let mut kept = 0;
        for (from, place) in places.iter_mut().enumerate() {
            if *place != UNUSED {
                *place = index_of(kept);
                self.palette[kept] = self.palette[from];
                kept += 1;
            }
        }
        self.palette.truncate(kept);
        for i in indices {
            *i = places[usize::from(*i)];
        }
    }

    /// The blocks whose value `matches`, see [`retain_where`](Self::retain_where).
    pub fn blocks_where(&self, matches: impl Fn(T) -> bool) -> BlockSet {
        let mut set = BlockSet::FULL;
        self.retain_where(&mut set, matches);
        set
    }

    /// Keeps the blocks of `set` whose value `matches`; asked once per palette entry, or per block
    /// if there are very many.
    fn retain_where(&self, set: &mut BlockSet, matches: impl Fn(T) -> bool) {
        /// Comparing with so few entries one after the other is vector code and faster than
        /// looking up each block.
        const FEW: usize = 4;
        let length = self.palette.len();
        let mut hits = [0; FEW];
        let mut misses = [0; FEW];
        let (mut hit_count, mut miss_count) = (0, 0);
        for (place, &value) in self.palette.iter().enumerate() {
            let (places, count) = if matches(value) {
                (&mut hits, &mut hit_count)
            } else {
                (&mut misses, &mut miss_count)
            };
            if let Some(free) = places.get_mut(*count) {
                *free = index_of(place);
            }
            *count += 1;
            if hit_count > FEW && miss_count > FEW {
                break;
            }
        }
        if miss_count == 0 {
            return;
        }
        let Some(indices) = self.indices().filter(|_| hit_count > 0) else {
            *set = BlockSet::EMPTY;
            return;
        };
        match (hit_count, miss_count) {
            (1, _) => set.retain(indices, |i| i == hits[0]),
            (_, 1) => set.retain(indices, |i| i != misses[0]),
            (2..=FEW, _) => {
                let first = hits[0];
                hits[hit_count..].fill(first);
                let [a, b, c, d] = hits;
                set.retain(indices, |i| i == a || i == b || i == c || i == d);
            }
            (_, 2..=FEW) => {
                let first = misses[0];
                misses[miss_count..].fill(first);
                let [a, b, c, d] = misses;
                set.retain(indices, |i| i != a && i != b && i != c && i != d);
            }
            _ if length <= 256 => {
                let mut table = [false; 256];
                for (entry, &value) in table.iter_mut().zip(&self.palette) {
                    *entry = matches(value);
                }
                set.retain(indices, |i| table[usize::from(i & 255)]);
            }
            _ => set.retain(indices, |i| matches(self.palette[usize::from(i)])),
        }
    }

    /// The blocks that have the palette entry at `place`.
    fn blocks_of_entry(&self, place: usize) -> BlockSet {
        let place = index_of(place);
        self.indices().map_or(BlockSet::FULL, |indices| {
            BlockSet::from_indices(indices, |i| i == place)
        })
    }

    /// The index for a value, new in the palette if needed. Afterwards the indices are valid.
    fn entry(&mut self, value: T) -> u16 {
        if self.palette.len() > 1
            && let Some(known) = self.palette.iter().position(|&v| v == value)
        {
            return index_of(known);
        }
        let place = self.reserve_entries(1);
        self.palette.push(value);
        index_of(place)
    }

    /// Makes room for `count` more palette entries, at most [`MAX_CHOICES`], and answers the place
    /// of the first. Afterwards the indices are valid.
    fn reserve_entries(&mut self, count: usize) -> usize {
        if self.palette.len() == 1 {
            self.buffer().fill(0);
        } else if self.palette.len() + count > usize::from(u16::MAX) {
            self.compact();
        }
        self.palette.len()
    }

    /// Puts in a palette of more than one entry and answers the indices, which the caller writes
    /// in full, all below the palette's length.
    pub(super) fn replace_content(&mut self, palette: &[T]) -> &mut [u16; SECTION_BLOCKS] {
        self.palette.clear();
        self.palette.extend_from_slice(palette);
        self.buffer()
    }

    fn buffer(&mut self) -> &mut [u16; SECTION_BLOCKS] {
        self.indices
            .get_or_insert_with(|| Box::new([0; SECTION_BLOCKS]))
    }
}

/// Palettes stay below 65536 entries, see [`Section::reserve_entries`].
#[allow(
    clippy::cast_possible_truncation,
    reason = "palettes are shorter than that"
)]
const fn index_of(place: usize) -> u16 {
    place as u16
}

impl Section {
    /// The blocks whose state is in `states`.
    pub fn matching(&self, states: &StateSet) -> BlockSet {
        self.blocks_where(|state| states.contains(state))
    }

    /// Keeps the blocks of `set` whose state is in `states`.
    pub fn retain_matching(&self, set: &mut BlockSet, states: &StateSet) {
        self.retain_where(set, |state| states.contains(state));
    }

    /// Turns every block that has the state of `old` into [`StateId::KEEP`] and answers the
    /// others that are not "keep": those that a write would change.
    pub fn keep_unchanged(&mut self, old: &Self) -> BlockSet {
        let (changed, same) = self.compare(old);
        self.fill_set(&same, StateId::KEEP);
        changed
    }

    /// The blocks that change when it is written over `old`.
    pub fn changing(&self, old: &Self) -> BlockSet {
        self.compare(old).0
    }

    /// The blocks that change `old` and those that it has already.
    fn compare(&self, old: &Self) -> (BlockSet, BlockSet) {
        let mut changed = self.blocks_where(|state| state != StateId::KEEP);
        let same = if self.palette.len() <= 8 {
            // Two comparisons per entry are vector code and faster than looking up each block.
            let mut same = BlockSet::EMPTY;
            for (place, &state) in self.palette.iter().enumerate() {
                if state != StateId::KEEP {
                    let mut blocks = self.blocks_of_entry(place);
                    blocks.intersect(&old.blocks_where(|other| other == state));
                    same.unite(&blocks);
                }
            }
            same
        } else {
            let equal = |&block: &BlockIndex| self.get(block) == old.get(block);
            changed.iter().filter(equal).collect()
        };
        changed.subtract(&same);
        (changed, same)
    }
}

impl<T: Copy + Eq> PartialEq for Section<T> {
    fn eq(&self, other: &Self) -> bool {
        BlockIndex::all().all(|i| self.get(i) == other.get(i))
    }
}

impl<T: Copy + Eq> Eq for Section<T> {}

impl std::fmt::Display for SectionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::PaletteLength(n) => write!(f, "a palette of {n} entries instead of 1 to 4096"),
            Self::IndexCount(n) => write!(f, "{n} indices instead of 4096"),
            Self::IndexOutOfRange(i) => write!(f, "index {i} points behind the palette"),
        }
    }
}

impl std::error::Error for SectionError {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::testing::Rng;

    fn id(n: u32) -> StateId {
        StateId::new(n).unwrap()
    }

    /// A section and the same content as a plain list.
    fn random(rng: &mut Rng, kinds: u32) -> (Section, Vec<StateId>) {
        let palette: Vec<_> = (0..kinds).map(|_| id(rng.below(40))).collect();
        let indices: Vec<_> = (0..SECTION_BLOCKS)
            .map(|_| u16::try_from(rng.below(kinds)).unwrap())
            .collect();
        let mut section = Section::uniform(StateId::KEEP);
        section.load(&palette, &indices).unwrap();
        let blocks = indices.iter().map(|&i| palette[usize::from(i)]).collect();
        (section, blocks)
    }

    fn assert_blocks(section: &Section, blocks: &[StateId], case: &str) {
        for i in BlockIndex::all() {
            assert_eq!(section.get(i), blocks[i.get()], "{case}, {i:?}");
        }
    }

    #[test]
    fn section_operations_equal_those_on_single_blocks() {
        for seed in 0..60 {
            let mut rng = Rng::new(seed);
            let kinds = [1, 2, 17, 300, 4096][usize::try_from(seed % 5).unwrap()];
            let (mut section, mut blocks) = random(&mut rng, kinds);
            for step in 0..6 {
                let case = format!("seed {seed}, step {step}");
                let set: BlockSet = match rng.below(4) {
                    0 => BlockSet::FULL,
                    1 => BlockSet::EMPTY,
                    _ => BlockIndex::all().filter(|_| rng.below(2) == 0).collect(),
                };
                match rng.below(6) {
                    0 => {
                        let to = id(rng.below(40));
                        section.fill_set(&set, to);
                        set.iter().for_each(|i| blocks[i.get()] = to);
                    }
                    1 => {
                        let choices: Vec<_> = (0..5).map(|_| id(rng.below(40))).collect();
                        section.fill_with(&set, &choices, |i| i.get() % 7);
                        for i in set.iter() {
                            if let Some(&to) = choices.get(i.get() % 7) {
                                blocks[i.get()] = to;
                            }
                        }
                    }
                    2 => {
                        let at = BlockIndex::new(rng.below(4096) as usize).unwrap();
                        let to = id(rng.below(40));
                        section.set(at, to);
                        blocks[at.get()] = to;
                    }
                    3 => {
                        let choices: Vec<_> = (0..5).map(|_| id(rng.below(40))).collect();
                        let pick = |i: usize| u16::try_from(i % 7).unwrap();
                        section.fill_picked(&set, &choices, &std::array::from_fn(pick));
                        for i in set.iter() {
                            if let Some(&to) = choices.get(i.get() % 7) {
                                blocks[i.get()] = to;
                            }
                        }
                    }
                    4 => {
                        let (source, there) = random(&mut rng, kinds);
                        let from = |i: BlockIndex| BlockIndex::new(4095 - i.get()).unwrap();
                        let value = |s: StateId| id(s.get().into()).ne(&id(3)).then_some(s);
                        section.fill_from(&set, &source, from, value);
                        for i in set.iter() {
                            if let Some(to) = value(there[from(i).get()]) {
                                blocks[i.get()] = to;
                            }
                        }
                    }
                    _ => section.compact(),
                }
                assert_blocks(&section, &blocks, &case);
            }
        }
    }

    #[test]
    fn matching_and_unchanged_blocks_equal_those_found_one_by_one() {
        for seed in 0..40 {
            let mut rng = Rng::new(seed);
            let kinds = [1, 3, 20, 300][usize::try_from(seed % 4).unwrap()];
            let (old, old_blocks) = random(&mut rng, kinds);
            let states: StateSet = (0..rng.below(20)).map(|_| id(rng.below(40))).collect();
            let found = old.matching(&states);
            let mut kept = BlockIndex::all().filter(|i| i.get() > 700).collect();
            old.retain_matching(&mut kept, &states);
            for i in BlockIndex::all() {
                let expected = states.contains(old_blocks[i.get()]);
                assert_eq!(found.contains(i), expected, "seed {seed}");
                assert_eq!(kept.contains(i), expected && i.get() > 700, "seed {seed}");
            }

            let (mut new, mut blocks) =
                random(&mut rng, [1, 5, 300][usize::try_from(seed % 3).unwrap()]);
            new.fill_set(&found, StateId::KEEP);
            found.iter().for_each(|i| blocks[i.get()] = StateId::KEEP);
            let changed = new.keep_unchanged(&old);
            for i in BlockIndex::all() {
                let same = [StateId::KEEP, old_blocks[i.get()]].contains(&blocks[i.get()]);
                assert_eq!(changed.contains(i), !same, "seed {seed}");
                let expected = if same { StateId::KEEP } else { blocks[i.get()] };
                assert_eq!(new.get(i), expected, "seed {seed}");
            }
        }
    }

    #[test]
    fn content_that_is_no_section_is_refused_and_changes_nothing() {
        let mut section = Section::uniform(id(7));
        let two = [id(1), id(2)];
        assert_eq!(section.load(&[], &[]), Err(SectionError::PaletteLength(0)));
        assert_eq!(
            section.load(&[id(1); 4097], &[0; 4096]),
            Err(SectionError::PaletteLength(4097))
        );
        assert_eq!(
            section.load(&two, &[0; 9]),
            Err(SectionError::IndexCount(9))
        );
        assert_eq!(
            section.load(&two, &[2; 4096]),
            Err(SectionError::IndexOutOfRange(2))
        );
        assert_eq!(section.as_uniform(), Some(id(7)));
    }

    #[test]
    fn many_fills_with_many_choices_stay_within_the_index_range() {
        let choices: Vec<_> = (0..40_000).map(id).collect();
        let mut section = Section::uniform(id(0));
        for round in 0..4 {
            section.fill_with(&BlockSet::FULL, &choices, |i| i.get() * 9 + round);
        }
        for i in BlockIndex::all() {
            assert_eq!(section.get(i), choices[i.get() * 9 + 3]);
        }
    }
}
