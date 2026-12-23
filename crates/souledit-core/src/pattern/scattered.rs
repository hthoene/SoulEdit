//! What a pattern puts at another place nearby, a different one for each block.

use super::Pattern;
use super::gather::copy_pattern;
use crate::common::buffers::Buffers;
use crate::common::pos::{BlockIndex, BlockPos, SECTION_BLOCKS, SectionPos};
use crate::common::section::{BlockSet, SectionContent};
use crate::op::Reach;
use crate::world::OldWorld;

/// The sections blocks can come from along one axis.
#[derive(Clone, Copy, Debug)]
pub struct Grid {
    /// How far away they are at most.
    pub distance: i32,
    /// The first of them, counted from the section of the target.
    first: i32,
    /// How many there are.
    pub sections: usize,
}

impl Grid {
    /// The sections up to so many blocks away.
    pub fn new(distance: i32) -> Self {
        let (first, last) = (-distance >> 4, (15 + distance) >> 4);
        Self {
            distance,
            first,
            sections: usize::try_from(last - first + 1).unwrap_or(1),
        }
    }

    /// A random distance from the lowest 21 bits.
    pub fn step(&self, random: u64) -> i32 {
        let choices = u64::from(self.distance.unsigned_abs()) * 2 + 1;
        let step = i32::try_from(((random & 0x1f_ffff) * choices) >> 21).unwrap_or(0);
        step - self.distance
    }

    /// The number of the section and the place in it for a coordinate counted from the target's
    /// section on.
    fn source(&self, from: i32) -> (usize, i32) {
        (
            usize::try_from((from >> 4) - self.first).unwrap_or(0),
            from & 15,
        )
    }
}

/// The number and the block in it of what lies at `x`, `y` and `z`, counted from the target's
/// section on.
pub fn source([gx, gy, gz]: &[Grid; 3], [x, y, z]: [i32; 3]) -> (usize, BlockIndex) {
    let ((sx, x), (sy, y), (sz, z)) = (gx.source(x), gy.source(y), gz.source(z));
    let section = (sy * gz.sections + sz) * gx.sections + sx;
    (section, BlockIndex::at(x, y, z))
}

/// The sections of a grid in the order of their numbers, counted from the target's.
pub fn sections([gx, gy, gz]: &[Grid; 3]) -> impl Iterator<Item = [i32; 3]> + use<> {
    let along = |grid: &Grid| (grid.first..).take(grid.sections);
    let (xs, ys, zs) = (along(gx), along(gy), along(gz));
    ys.flat_map(move |y| {
        let xs = xs.clone();
        let rows = zs.clone();
        rows.flat_map(move |z| xs.clone().map(move |x| [x, y, z]))
    })
}

/// A pattern whose blocks come from other places.
#[derive(Debug)]
pub struct Scattered {
    pattern: Box<dyn Pattern>,
    /// For x, y and z.
    pub grid: [Grid; 3],
    buffers: Buffers<Buffer>,
}

#[derive(Debug)]
struct Buffer {
    /// Where each block comes from in its source's section.
    from: Box<[BlockIndex; SECTION_BLOCKS]>,
    /// The number of the source's section and the block.
    blocks: Vec<(u32, BlockIndex)>,
    /// The blocks ordered by section, those of section `n` ending at `ends[n]`.
    ordered: Vec<BlockIndex>,
    ends: Vec<u32>,
    content: SectionContent,
}

impl Buffer {
    fn new() -> Self {
        Self {
            from: Box::new([BlockIndex::at(0, 0, 0); SECTION_BLOCKS]),
            blocks: Vec::with_capacity(SECTION_BLOCKS),
            ordered: Vec::with_capacity(SECTION_BLOCKS),
            ends: Vec::new(),
            content: SectionContent::keep(0),
        }
    }

    /// Orders `blocks` by section.
    fn order(&mut self, sections: usize) {
        self.ends.clear();
        self.ends.resize(sections + 1, 0);
        for &(section, _) in &self.blocks {
            self.ends[section as usize + 1] += 1;
        }
        let mut sum = 0;
        for end in &mut self.ends {
            sum += *end;
            *end = sum;
        }
        // Until here `ends[n]` is where section `n` starts; filling it in moves it to its end.
        self.ordered.clear();
        self.ordered
            .resize(self.blocks.len(), BlockIndex::at(0, 0, 0));
        for &(section, block) in &self.blocks {
            let next = &mut self.ends[section as usize];
            self.ordered[*next as usize] = block;
            *next += 1;
        }
    }
}

impl Scattered {
    /// The pattern, asked up to the distances of the grid away.
    pub fn new(pattern: Box<dyn Pattern>, grid: [Grid; 3]) -> Self {
        Self {
            pattern,
            grid,
            buffers: Buffers::default(),
        }
    }

    /// What it reads.
    pub fn reach(&self) -> Reach {
        let distance = self.grid.iter().map(|axis| axis.distance.unsigned_abs());
        self.pattern.reach().moved(distance.max().unwrap_or(0))
    }

    /// Gives each block of `set` what the pattern puts so many blocks away as `step` answers.
    pub fn fill(
        &self,
        (at, old): (SectionPos, &dyn OldWorld),
        set: &BlockSet,
        mut step: impl FnMut(BlockPos) -> [i32; 3],
        new: &mut SectionContent,
    ) {
        self.buffers.lend(Buffer::new, |buffer| {
            buffer.blocks.clear();
            for block in set.iter() {
                let pos = at.block(block);
                let [dx, dy, dz] = step(pos);
                let from = [(pos.x & 15) + dx, (pos.y & 15) + dy, (pos.z & 15) + dz];
                let (section, from) = source(&self.grid, from);
                buffer.from[block.get()] = from;
                let section = u32::try_from(section).unwrap_or(0);
                buffer.blocks.push((section, block));
            }
            buffer.order(self.grid.iter().map(|axis| axis.sections).product());
            let Buffer {
                from,
                ordered,
                ends,
                content,
                ..
            } = buffer;
            let mut start = 0;
            for (step, &end) in sections(&self.grid).zip(&*ends) {
                let blocks = &ordered[start..end as usize];
                start = end as usize;
                if blocks.is_empty() {
                    continue;
                }
                let part: BlockSet = blocks.iter().copied().collect();
                let from = |block: BlockIndex| from[block.get()];
                let asked: BlockSet = blocks.iter().map(|&b| from(b)).collect();
                let source = (at.offset(step), old);
                copy_pattern(&*self.pattern, source, &asked, &part, from, content, new);
            }
        });
    }
}
