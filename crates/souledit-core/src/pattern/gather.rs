//! Fills blocks with what stands, or what another pattern puts, at other places.

use std::fmt::{self, Debug};
use std::sync::{Mutex, PoisonError};

use super::Pattern;
use crate::common::biome::BiomeId;
use crate::common::pos::{BlockIndex, SECTION_BLOCKS, SectionPos};
use crate::common::section::{BlockSet, SectionContent};
use crate::common::state::StateId;
use crate::world::OldWorld;

/// Buffers between two calls of a pattern: one for each worker that computes at the same time.
pub struct Buffers<T>(Mutex<Vec<T>>);

impl<T> Buffers<T> {
    /// No buffer yet.
    pub const fn new() -> Self {
        Self(Mutex::new(Vec::new()))
    }

    /// Lends a buffer, a new one from `make` if none is free. The lock is only held to fetch it
    /// and to bring it back.
    pub fn lend<R>(&self, make: impl FnOnce() -> T, use_it: impl FnOnce(&mut T) -> R) -> R {
        let free = || self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let kept = free().pop();
        let mut buffer = kept.unwrap_or_else(make);
        let result = use_it(&mut buffer);
        free().push(buffer);
        result
    }
}

impl<T> Debug for Buffers<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Buffers")
    }
}

/// Gives each block of `set` what `source` has at the place `from` answers.
pub fn copy(
    source: &SectionContent,
    set: &BlockSet,
    from: impl Fn(BlockIndex) -> BlockIndex,
    new: &mut SectionContent,
) {
    let known = |state| (state != StateId::KEEP).then_some(state);
    new.blocks.fill_from(set, &source.blocks, &from, known);
    if let Some(biomes) = &source.biomes
        && biomes.as_uniform() != Some(BiomeId::KEEP)
    {
        let known = |biome| (biome != BiomeId::KEEP).then_some(biome);
        new.biomes_mut().fill_from(set, biomes, &from, known);
    }
    copy_entities(source, set, from, new);
}

fn copy_entities(
    source: &SectionContent,
    set: &BlockSet,
    from: impl Fn(BlockIndex) -> BlockIndex,
    new: &mut SectionContent,
) {
    if source.block_entities.is_empty() {
        return;
    }
    // One more than the place of each block's entity.
    let mut places = [0_u16; SECTION_BLOCKS];
    for (number, entity) in (1..).zip(&source.block_entities) {
        places[entity.block.get()] = number;
    }
    for block in set.iter() {
        let place = usize::from(places[from(block).get()]);
        if let Some(entity) = place
            .checked_sub(1)
            .and_then(|p| source.block_entities.get(p))
        {
            let mut entity = entity.clone();
            entity.block = block;
            new.block_entities.push(entity);
        }
    }
}

/// Gives each block of `set` what `pattern` puts at the place `from` answers in the section
/// `there`. Where the pattern keeps a block, it is the old one at that place. `asked` are all of
/// these places.
pub fn copy_pattern(
    pattern: &dyn Pattern,
    (there, old): (SectionPos, &dyn OldWorld),
    asked: &BlockSet,
    set: &BlockSet,
    from: impl Fn(BlockIndex) -> BlockIndex,
    buffer: &mut SectionContent,
    new: &mut SectionContent,
) {
    buffer.reset(there.y);
    pattern.fill(there, old, asked, buffer);
    copy(buffer, set, &from, new);
    if !buffer.blocks.palette().contains(&StateId::KEEP) {
        return;
    }
    let content = old.section(there);
    if let (Some(content), Some(_), None) = (content, buffer.blocks.as_uniform(), &buffer.biomes) {
        new.blocks.fill_from(set, &content.blocks, &from, Some);
        copy_entities(content, set, from, new);
        return;
    }
    let mut kept = buffer.blocks.blocks_of(StateId::KEEP);
    // A pattern of biomes has no opinion on blocks.
    if let Some(biomes) = &buffer.biomes {
        kept.intersect(&biomes.blocks_of(BiomeId::KEEP));
    }
    kept.intersect(asked);
    let Some(content) = content.filter(|_| !kept.is_empty()) else {
        return;
    };
    let kept: BlockSet = set.iter().filter(|&b| kept.contains(from(b))).collect();
    let states = &content.blocks;
    new.blocks.fill_from(&kept, states, &from, Some);
    copy_entities(content, &kept, from, new);
}

/// Where the 16 coordinates of a section along one axis come from.
#[derive(Clone, Copy, Debug)]
pub struct Source {
    sections: [i32; 16],
    blocks: [u16; 16],
}

impl Source {
    /// The source for a rule from the coordinate in the target's section to a coordinate in the
    /// world the blocks come from.
    pub fn new(rule: impl Fn(i32) -> i32) -> Self {
        let mut source = Self {
            sections: [0; 16],
            blocks: [0; 16],
        };
        for (at, own) in (0..16).zip(0..) {
            let from: i32 = rule(own);
            source.sections[at] = from >> 4;
            source.blocks[at] = u16::try_from(from & 15).unwrap_or(0);
        }
        source
    }

    /// The sections the coordinates come from, each once with the bits of its coordinates.
    fn sections(&self) -> impl Iterator<Item = (i32, u16)> + '_ {
        let bits = move |section| {
            let own = (0..16).filter(move |&at| self.sections[at] == section);
            own.fold(0, |bits, at| bits | 1 << at)
        };
        let new = |&at: &usize| !self.sections[..at].contains(&self.sections[at]);
        let firsts = (0..16).filter(new).map(|at| self.sections[at]);
        firsts.map(move |section| (section, bits(section)))
    }
}

/// The place a block comes from in its section.
pub fn place(sources: &[Source; 3], block: BlockIndex) -> BlockIndex {
    let at = block.get();
    let [x, y, z] = sources;
    let index = y.blocks[at >> 8] << 8 | z.blocks[at >> 4 & 15] << 4 | x.blocks[at & 15];
    BlockIndex::at(
        i32::from(index & 15),
        i32::from(index >> 8),
        i32::from(index >> 4 & 15),
    )
}

/// Calls `each` with every section that blocks of `set` come from, and these blocks.
pub fn for_sources(
    sources: &[Source; 3],
    set: &BlockSet,
    mut each: impl FnMut(SectionPos, &BlockSet),
) {
    let [xs, ys, zs] = sources;
    for (y, y_bits) in ys.sections() {
        for (z, z_bits) in zs.sections() {
            for (x, x_bits) in xs.sections() {
                let mut part = BlockSet::EMPTY;
                for own_y in (0..16).filter(|own| y_bits >> own & 1 == 1) {
                    for own_z in (0..16).filter(|own| z_bits >> own & 1 == 1) {
                        let row = BlockIndex::at(0, own_y, own_z);
                        part.set_row(row, set.row(row) & x_bits);
                    }
                }
                if !part.is_empty() {
                    each(SectionPos::new(x, y, z), &part);
                }
            }
        }
    }
}
