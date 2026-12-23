//! Fills blocks with what stands, or what another pattern puts, at other places.

use super::Pattern;
use crate::common::biome::BiomeId;
use crate::common::pos::{BlockIndex, SECTION_BLOCKS, SectionPos};
use crate::common::section::{BlockEntity, BlockSet, Section, SectionContent};
use crate::common::state::{Axis, StateId};
use crate::world::OldWorld;

/// Gives each block of `set` what `source` has at the place `from` answers.
pub fn copy(
    source: &SectionContent,
    set: &BlockSet,
    from: impl Fn(BlockIndex) -> BlockIndex,
    new: &mut SectionContent,
) {
    let known = |state| (state != StateId::KEEP).then_some(state);
    let blocks = (&source.blocks, &source.block_entities[..]);
    copy_blocks(blocks, set, &from, known, new);
    if let Some(biomes) = &source.biomes
        && biomes.as_uniform() != Some(BiomeId::KEEP)
    {
        let known = |biome| (biome != BiomeId::KEEP).then_some(biome);
        new.biomes_mut().fill_from(set, biomes, &from, known);
    }
}

/// Gives each block of `set` the block at the place `from` answers, as changed by `state`, and
/// its block entity. Blocks for which `state` answers `None` have none.
pub fn copy_blocks(
    (blocks, entities): (&Section, &[BlockEntity]),
    set: &BlockSet,
    from: impl Fn(BlockIndex) -> BlockIndex,
    state: impl FnMut(StateId) -> Option<StateId>,
    new: &mut SectionContent,
) {
    new.blocks.fill_from(set, blocks, &from, state);
    copy_entities(entities, set, from, new);
}

fn copy_entities(
    entities: &[BlockEntity],
    set: &BlockSet,
    from: impl Fn(BlockIndex) -> BlockIndex,
    new: &mut SectionContent,
) {
    if entities.is_empty() {
        return;
    }
    // One more than the place of each block's entity.
    let mut places = [0_u16; SECTION_BLOCKS];
    for (number, entity) in (1..).zip(entities) {
        places[entity.block.get()] = number;
    }
    for block in set.iter() {
        let place = usize::from(places[from(block).get()]);
        if let Some(entity) = place.checked_sub(1).and_then(|p| entities.get(p)) {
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
        copy_entities(&content.block_entities, set, from, new);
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
    copy_entities(&content.block_entities, &kept, from, new);
}

/// Asks a rule for each of the 16 coordinates along one side of a section.
pub fn coordinates(rule: impl Fn(i32) -> i32) -> [i32; 16] {
    let mut from = [0; 16];
    for (from, own) in from.iter_mut().zip(0..) {
        *from = rule(own);
    }
    from
}

/// Where the 16 coordinates of a section along one axis come from.
#[derive(Clone, Copy, Debug)]
pub struct Source {
    /// The axis they lie on there.
    axis: Axis,
    sections: [i32; 16],
    /// Their share of the index in the section.
    blocks: [u16; 16],
}

impl Source {
    /// The source for coordinates along an axis of the world the blocks come from.
    pub fn new(axis: Axis, from: [i32; 16]) -> Self {
        let shift = match axis {
            Axis::X => 0,
            Axis::Y => 8,
            Axis::Z => 4,
        };
        Self {
            axis,
            sections: from.map(|from| from >> 4),
            blocks: from.map(|from| u16::try_from(from & 15).unwrap_or(0) << shift),
        }
    }

    /// The sources for coordinates along x, y and z.
    pub fn straight(from: [[i32; 16]; 3]) -> [Self; 3] {
        let [x, y, z] = from;
        [
            Self::new(Axis::X, x),
            Self::new(Axis::Y, y),
            Self::new(Axis::Z, z),
        ]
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
    let index = y.blocks[at >> 8] | z.blocks[at >> 4 & 15] | x.blocks[at & 15];
    // The three shares together are always below 4096.
    BlockIndex::new(usize::from(index)).unwrap_or(block)
}

/// Calls `each` with every section that blocks of `set` come from, and these blocks. The sources
/// lie on three different axes.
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
                if part.is_empty() {
                    continue;
                }
                let mut there = SectionPos::new(0, 0, 0);
                for (source, section) in [(xs, x), (ys, y), (zs, z)] {
                    match source.axis {
                        Axis::X => there.x = section,
                        Axis::Y => there.y = section,
                        Axis::Z => there.z = section,
                    }
                }
                each(there, &part);
            }
        }
    }
}
