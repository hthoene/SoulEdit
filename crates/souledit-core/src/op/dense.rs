//! A box of states in one piece, for work that looks at many neighbours of each block.

use crate::common::pos::{BlockBox, BlockPos};
use crate::common::state::StateId;
use crate::world::OldWorld;

/// The states of a box. Those that nobody knows are [`StateId::KEEP`]: outside the world and in
/// chunks that are not loaded.
#[derive(Clone, Debug)]
pub(super) struct Dense {
    pub area: BlockBox,
    size: [usize; 3],
    /// By x, then z, then y.
    pub states: Vec<StateId>,
}

impl Dense {
    pub fn read(area: BlockBox, old: &dyn OldWorld) -> Self {
        let size = area.size().map(|n| n as usize);
        let mut dense = Self {
            area,
            size,
            states: vec![StateId::KEEP; size.iter().product()],
        };
        let heights = area.section_heights();
        let sections = area
            .chunks()
            .flat_map(|chunk| heights.clone().map(move |y| chunk.section(y)));
        for at in sections {
            let Some(content) = old.section(at) else {
                continue;
            };
            let Some(part) = at.bounds().intersection(&area) else {
                continue;
            };
            let (min, max) = (part.min(), part.max());
            for (y, z) in (min.y..=max.y).flat_map(|y| (min.z..=max.z).map(move |z| (y, z))) {
                let first = dense.place(BlockPos::new(min.x, y, z));
                for (place, x) in (first..).zip(min.x..=max.x) {
                    dense.states[place] = content.blocks.get(BlockPos::new(x, y, z).index());
                }
            }
        }
        dense
    }

    /// The place of a block of the box in `states`.
    pub fn place(&self, at: BlockPos) -> usize {
        let min = self.area.min();
        let [x, y, z] = [
            at.x.abs_diff(min.x),
            at.y.abs_diff(min.y),
            at.z.abs_diff(min.z),
        ]
        .map(|n| n as usize);
        (y * self.size[2] + z) * self.size[0] + x
    }

    /// The state of a block of the box.
    pub fn at(&self, at: BlockPos) -> StateId {
        self.states[self.place(at)]
    }

    /// How far the places of two blocks are apart that differ by `offset`.
    pub fn step(&self, offset: [isize; 3]) -> isize {
        let [width, _, depth] = self.size.map(usize::cast_signed);
        (offset[1] * depth + offset[2]) * width + offset[0]
    }
}

/// How often each state comes among a few blocks.
#[derive(Debug)]
pub(super) struct Counts {
    counts: [(StateId, u32); 26],
    len: usize,
}

impl Counts {
    pub fn of(states: impl Iterator<Item = StateId>) -> Self {
        let mut counts = Self {
            counts: [(StateId::KEEP, 0); 26],
            len: 0,
        };
        for state in states {
            let known = counts.counts[..counts.len].iter_mut();
            if let Some((_, count)) = known.into_iter().find(|(other, _)| *other == state) {
                *count += 1;
            } else if let Some(free) = counts.counts.get_mut(counts.len) {
                *free = (state, 1);
                counts.len += 1;
            }
        }
        counts
    }

    /// The most frequent one, of several the lowest number, and how often it and the next most
    /// frequent one come.
    pub fn most(&self) -> Option<(StateId, u32, u32)> {
        let counts = &self.counts[..self.len];
        let before = |&(state, count): &(StateId, u32)| (count, std::cmp::Reverse(state.get()));
        let &(state, count) = counts.iter().max_by_key(|entry| before(entry))?;
        let others = counts.iter().filter(|(other, _)| *other != state);
        let second = others.map(|&(_, count)| count).max().unwrap_or(0);
        Some((state, count, second))
    }
}
