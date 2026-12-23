//! Which chunks an edit covers, in which order, and from when to when it needs each of them.

use std::ops::RangeInclusive;

use crate::common::pos::{BlockBox, ChunkPos};
use crate::op::{Operation, Reach};

/// A rectangle of chunks, both corners included.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ChunkArea {
    min: ChunkPos,
    max: ChunkPos,
}

/// The way of an edit through its chunks. They are numbered in rows along the shorter side, so
/// that few chunks lie between a chunk and its neighbours in the next row.
#[derive(Debug)]
pub(super) struct Plan {
    /// The chunks it may change.
    chunks: ChunkArea,
    /// The heights of the sections it may change, empty if they lie outside the world.
    pub heights: RangeInclusive<i32>,
    /// The heights of the sections it reads.
    pub read_heights: RangeInclusive<i32>,
    /// How many chunks around a chunk it reads to compute that chunk.
    near: i32,
    /// What it reads as a whole before it computes anything.
    pub area: Option<ChunkArea>,
    pub biomes: bool,
}

/// The most blocks around a chunk that are read for it alone. Who looks farther reads everything
/// first.
const MOST_AROUND: u32 = crate::parse::MAX_DISTANCE.unsigned_abs();

/// How far an edit is on its way, by the numbers of the chunks.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Position {
    /// Chunks of the area that are read.
    pub area: u64,
    /// The next chunk to compute; what it needs of all before it is read.
    pub next: u64,
    /// Chunks that are written.
    pub written: u64,
}

impl ChunkArea {
    pub fn of(bounds: &BlockBox) -> Self {
        Self {
            min: bounds.min().section().chunk(),
            max: bounds.max().section().chunk(),
        }
    }

    pub const fn around(chunk: ChunkPos, by: i32) -> Self {
        let min = ChunkPos::new(chunk.x.saturating_sub(by), chunk.z.saturating_sub(by));
        let max = ChunkPos::new(chunk.x.saturating_add(by), chunk.z.saturating_add(by));
        Self { min, max }
    }

    const fn grown(&self, by: i32) -> Self {
        Self {
            min: Self::around(self.min, by).min,
            max: Self::around(self.max, by).max,
        }
    }

    pub const fn contains(&self, at: ChunkPos) -> bool {
        self.min.x <= at.x && at.x <= self.max.x && self.min.z <= at.z && at.z <= self.max.z
    }

    /// The number of chunks along x and z.
    fn size(&self) -> [u64; 2] {
        [(self.min.x, self.max.x), (self.min.z, self.max.z)]
            .map(|(min, max)| u64::from(max.abs_diff(min)) + 1)
    }

    pub fn len(&self) -> u64 {
        let [x, z] = self.size();
        x * z
    }

    /// The number of a chunk inside.
    pub fn number(&self, at: ChunkPos) -> u64 {
        let [size_x, size_z] = self.size();
        let x = u64::from(at.x.abs_diff(self.min.x));
        let z = u64::from(at.z.abs_diff(self.min.z));
        if size_x <= size_z {
            z * size_x + x
        } else {
            x * size_z + z
        }
    }

    /// The chunk with a number below [`len`](Self::len).
    pub fn chunk(&self, number: u64) -> ChunkPos {
        let [size_x, size_z] = self.size();
        let (x, z) = if size_x <= size_z {
            (number % size_x, number / size_x)
        } else {
            (number / size_z, number % size_z)
        };
        let from = |start: i32, by: u64| {
            start.saturating_add_unsigned(u32::try_from(by).unwrap_or(u32::MAX))
        };
        ChunkPos::new(from(self.min.x, x), from(self.min.z, z))
    }

    pub fn iter(self) -> impl Iterator<Item = ChunkPos> {
        (0..self.len()).map(move |number| self.chunk(number))
    }
}

impl Plan {
    pub fn new(operation: &Operation, world: &RangeInclusive<i32>) -> Self {
        let bounds = operation.bounds();
        let reach = operation.reach();
        // So far around a chunk there is mostly the whole edit.
        let far = reach.blocks > MOST_AROUND;
        let area = match (reach.area, far.then(|| bounds.grown(reach.blocks))) {
            (Some(one), Some(two)) => Some(one.union(&two)),
            (one, two) => one.or(two),
        };
        let clamped = |heights: RangeInclusive<i32>| {
            *heights.start().max(world.start())..=*heights.end().min(world.end())
        };
        let heights = clamped(bounds.section_heights());
        let read = bounds.grown(if far { 0 } else { reach.blocks });
        let read = area.map_or(read, |area| read.union(&area));
        Self {
            chunks: ChunkArea::of(&bounds),
            read_heights: match reach {
                Reach { columns: true, .. } => world.clone(),
                _ => clamped(read.section_heights()),
            },
            heights,
            near: if far {
                0
            } else {
                i32::try_from(reach.blocks.div_ceil(16)).unwrap_or(0)
            },
            area: area.as_ref().map(ChunkArea::of),
            biomes: reach.biomes,
        }
    }

    /// The sections of the old world that lie there at the same time, at most.
    pub fn waiting_sections(&self) -> u64 {
        let area = self.area.map_or(0, |area| area.len());
        // A chunk stays until all rows that look at it are done.
        let [x, z] = self.chunks.grown(self.near).size();
        let near = match self.near {
            0 => 0,
            near => x.min(z) * (2 * u64::from(near.unsigned_abs()) + 1).min(x.max(z)),
        };
        (area + near) * self.read_heights.clone().count() as u64
    }

    /// The number of chunks to go through.
    pub fn len(&self) -> u64 {
        if self.heights.is_empty() {
            0
        } else {
            self.chunks.len()
        }
    }

    pub fn chunk(&self, number: u64) -> ChunkPos {
        self.chunks.chunk(number)
    }

    /// The chunks that computing a chunk reads, itself among them.
    pub const fn needed(&self, chunk: ChunkPos) -> ChunkArea {
        ChunkArea::around(chunk, self.near)
    }

    /// The numbers of the first and the last chunk whose computing reads `chunk`.
    fn readers(&self, chunk: ChunkPos) -> Option<(u64, u64)> {
        let ChunkArea { min, max } = self.chunks;
        let around = ChunkArea::around(chunk, self.near);
        self.chunks.grown(self.near).contains(chunk).then(|| {
            let first = ChunkPos::new(around.min.x.max(min.x), around.min.z.max(min.z));
            let last = ChunkPos::new(around.max.x.min(max.x), around.max.z.min(max.z));
            (self.chunks.number(first), self.chunks.number(last))
        })
    }

    /// Whether no chunk from `next` on reads `chunk`.
    pub fn is_read_before(&self, chunk: ChunkPos, next: u64) -> bool {
        self.readers(chunk).is_none_or(|(_, last)| last < next)
    }

    fn in_area(&self, chunk: ChunkPos) -> bool {
        self.area.is_some_and(|area| area.contains(chunk))
    }

    /// Whether an edit at `position` still needs the chunk as it is, or will change it.
    pub fn holds(&self, chunk: ChunkPos, position: Position) -> bool {
        let area_open = self.area.is_some_and(|area| position.area < area.len());
        area_open && self.in_area(chunk) || !self.is_read_before(chunk, position.written)
    }

    /// Whether an edit at `position` has not looked at the chunk yet.
    pub fn is_untouched(&self, chunk: ChunkPos, position: Position) -> bool {
        let area = position.area == 0 || !self.in_area(chunk);
        area && self
            .readers(chunk)
            .is_none_or(|(first, _)| first >= position.next)
    }

    /// Every chunk the edit reads or changes; some may come twice.
    pub fn all(&self) -> impl Iterator<Item = ChunkPos> {
        let chunks = (self.len() > 0).then(|| self.chunks.grown(self.near));
        chunks
            .into_iter()
            .chain(self.area)
            .flat_map(ChunkArea::iter)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::pos::{BlockPos, SectionPos};
    use crate::common::section::SectionContent;
    use crate::op::BlockOperation;
    use crate::world::OldWorld;

    #[derive(Debug)]
    struct Nothing(BlockBox, Reach);

    impl BlockOperation for Nothing {
        fn bounds(&self) -> BlockBox {
            self.0
        }
        fn reach(&self) -> Reach {
            self.1
        }
        fn compute(&self, _: SectionPos, _: &dyn OldWorld, _: &mut SectionContent) {}
    }

    fn plan(min: [i32; 3], max: [i32; 3], reach: Reach) -> Plan {
        let [a, b] = [min, max].map(|[x, y, z]| BlockPos::new(x, y, z));
        let operation = Operation::Block(Box::new(Nothing(BlockBox::new(a, b), reach)));
        Plan::new(&operation, &(-4..=19))
    }

    #[test]
    fn rows_run_along_the_shorter_side_and_cover_every_chunk_once() {
        for max in [[40, 9, 100], [100, 9, 40]] {
            let plan = plan([-20, 0, -20], max, Reach::NONE);
            let mut chunks: Vec<_> = (0..plan.len()).map(|n| plan.chunk(n)).collect();
            let beside = chunks[0].x.abs_diff(chunks[1].x) == 1;
            assert_eq!(beside, max[0] < max[2]);
            assert!(
                chunks
                    .iter()
                    .enumerate()
                    .all(|(n, &c)| plan.chunks.number(c) == n as u64)
            );
            chunks.dedup();
            assert_eq!(chunks.len(), 5 * 9);
        }
    }

    #[test]
    fn a_chunk_is_held_until_its_last_reader_is_written() {
        // Three chunks per row, three rows.
        let plan = plan([0, 0, 0], [47, 9, 47], Reach::blocks(1));
        let at = |next, written| Position {
            next,
            written,
            ..Position::default()
        };
        let (corner, outside) = (ChunkPos::new(0, 0), ChunkPos::new(3, 1));
        assert!(plan.is_untouched(corner, at(0, 0)) && !plan.is_untouched(corner, at(1, 0)));
        assert!(plan.holds(corner, at(9, 4)) && !plan.holds(corner, at(9, 5)));
        assert!(plan.is_untouched(outside, at(2, 0)) && !plan.is_untouched(outside, at(3, 0)));
        assert!(plan.holds(outside, at(9, 8)) && !plan.holds(outside, at(9, 9)));
        assert!(!plan.holds(ChunkPos::new(4, 1), at(0, 0)));
    }

    #[test]
    fn heights_end_at_the_world_and_follow_the_reach() {
        let heights = |min, max, reach| {
            let plan = plan([0, min, 0], [0, max, 0], reach);
            (plan.heights, plan.read_heights)
        };
        assert_eq!(heights(-500, 17, Reach::blocks(15)), (-4..=1, -4..=2));
        assert_eq!(heights(0, 0, Reach::columns(0)), (0..=0, -4..=19));
        assert_eq!(plan([0, 320, 0], [9, 400, 9], Reach::NONE).len(), 0);
        let far = plan([0, 0, 0], [0, 0, 0], Reach::blocks(140));
        assert_eq!((far.area.map(|a| a.len()), far.near), (Some(18 * 18), 0));
    }
}
