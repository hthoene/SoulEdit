//! `#spread`: what a pattern puts at a random position nearby.

use crate::common::buffers::Buffers;
use crate::common::pos::{BlockIndex, BlockPos, SECTION_BLOCKS, SectionPos};
use crate::common::random::PositionRandom;
use crate::common::section::{BlockSet, SectionContent};
use crate::op::Reach;
use crate::parse::{MAX_DISTANCE, Named};
use crate::pattern::gather::copy_pattern;
use crate::pattern::{Pattern, PatternPlan, pattern};
use crate::world::OldWorld;

pub const NAMED: Named<PatternPlan> = Named {
    names: &["#spread"],
    usage: "[dx][dy][dz][pattern]",
    example: "#spread[2][1][2][#existing]",
    text: "pattern-mask.pattern.spread",
    parse: |reader| {
        let mut distances = [0; 3];
        for distance in &mut distances {
            *distance = reader.bracket(|r| r.integer(0..=MAX_DISTANCE))?;
        }
        let start = reader.at();
        let plan = reader.bracket(pattern)?;
        if plan.is_same_everywhere() {
            return Ok(plan);
        }
        let grid = distances.map(Grid::new);
        let sections: u64 = grid.iter().map(|axis| axis.sections as u64).product();
        let looks = plan.looks().saturating_mul(sections);
        reader.check_looks(start, looks)?;
        let context = reader.context();
        let spread = Spread {
            pattern: plan.into_pattern(context),
            grid,
            random: context.random(),
            buffers: Buffers::default(),
        };
        Ok(PatternPlan::looking(Box::new(spread), looks))
    },
};

/// The sections blocks can come from along one axis.
#[derive(Clone, Copy, Debug)]
struct Grid {
    distance: i32,
    /// The first of them, counted from the section of the target.
    first: i32,
    sections: usize,
}

impl Grid {
    fn new(distance: i32) -> Self {
        let (first, last) = (-distance >> 4, (15 + distance) >> 4);
        Self {
            distance,
            first,
            sections: usize::try_from(last - first + 1).unwrap_or(1),
        }
    }

    /// The number of a section and the place in it for a block at `own` in the target's section
    /// and 21 random bits.
    fn source(&self, own: i32, random: u64) -> (usize, i32) {
        let choices = u64::from(self.distance.unsigned_abs()) * 2 + 1;
        let step = i32::try_from(((random & 0x1f_ffff) * choices) >> 21).unwrap_or(0);
        let from = own + step - self.distance;
        (usize::try_from((from >> 4) - self.first).unwrap_or(0), from & 15)
    }
}

#[derive(Debug)]
struct Spread {
    pattern: Box<dyn Pattern>,
    /// For x, y and z.
    grid: [Grid; 3],
    random: PositionRandom,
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
        self.ordered.resize(self.blocks.len(), BlockIndex::at(0, 0, 0));
        for &(section, block) in &self.blocks {
            let next = &mut self.ends[section as usize];
            self.ordered[*next as usize] = block;
            *next += 1;
        }
    }
}

impl Pattern for Spread {
    fn reach(&self) -> Reach {
        let distance = self.grid.iter().map(|axis| axis.distance.unsigned_abs());
        self.pattern.reach().moved(distance.max().unwrap_or(0))
    }

    fn fill(&self, at: SectionPos, old: &dyn OldWorld, set: &BlockSet, new: &mut SectionContent) {
        let [gx, gy, gz] = &self.grid;
        self.buffers.lend(Buffer::new, |buffer| {
            buffer.blocks.clear();
            for block in set.iter() {
                let BlockPos { x, y, z } = at.block(block);
                let random = self.random.at(BlockPos { x, y, z });
                let (sx, x) = gx.source(x & 15, random);
                let (sy, y) = gy.source(y & 15, random >> 21);
                let (sz, z) = gz.source(z & 15, random >> 42);
                buffer.from[block.get()] = BlockIndex::at(x, y, z);
                let section = (sy * gz.sections + sz) * gx.sections + sx;
                let section = u32::try_from(section).unwrap_or(0);
                buffer.blocks.push((section, block));
            }
            buffer.order(gx.sections * gy.sections * gz.sections);
            let Buffer {
                from,
                ordered,
                ends,
                content,
                ..
            } = buffer;
            let mut start = 0;
            let mut ends = ends.iter();
            for sy in (gy.first..).take(gy.sections) {
                for sz in (gz.first..).take(gz.sections) {
                    for (sx, &end) in (gx.first..).take(gx.sections).zip(&mut ends) {
                        let blocks = &ordered[start..end as usize];
                        start = end as usize;
                        if blocks.is_empty() {
                            continue;
                        }
                        let part: BlockSet = blocks.iter().copied().collect();
                        let from = |block: BlockIndex| from[block.get()];
                        let asked: BlockSet = blocks.iter().map(|&b| from(b)).collect();
                        let source = (at.offset([sx, sy, sz]), old);
                        copy_pattern(&*self.pattern, source, &asked, &part, from, content, new);
                    }
                }
            }
        });
    }
}
