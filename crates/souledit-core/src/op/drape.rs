//! Lines that follow the ground: `/brush surfacespline`.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use super::{ColumnOperation, Reach};
use crate::common::pos::{BlockBox, BlockPos, ChunkPos};
use crate::common::section::{BlockSet, SectionContent};
use crate::common::shared::{Failure, Shared};
use crate::common::state::StateSet;
use crate::pattern::Pattern;
use crate::world::OldWorld;

/// So far above or below a line the ground may lie.
const DISTANCE: i32 = 64;

/// Puts a pattern on the ground above or below a line.
#[derive(Debug)]
pub struct Drape {
    /// The height of the line in each column, by chunks.
    columns: HashMap<ChunkPos, Vec<BlockPos>>,
    bounds: BlockBox,
    ground: StateSet,
    pattern: Box<dyn Pattern>,
    shared: Arc<Shared>,
}

impl Drape {
    /// Lays the blocks of a line, and all columns up to `radius` beside them, on what is `ground`
    /// in a world of these heights. `shared` is that of the context the pattern was read with.
    /// `None` without a block.
    pub fn new(
        line: &[BlockPos],
        radius: f64,
        (lowest, highest): (i32, i32),
        ground: StateSet,
        (pattern, shared): (Box<dyn Pattern>, Arc<Shared>),
    ) -> Option<Self> {
        #[allow(
            clippy::cast_possible_truncation,
            reason = "a cast to a smaller number stops at its limits"
        )]
        let by = (radius + 0.5) as i32;
        let square = (radius + 0.5).powi(2);
        let beside = (-by..=by).flat_map(|x| (-by..=by).map(move |z| (x, z)));
        let beside: Vec<_> = beside
            .map(|(x, z)| (x, z, x * x + z * z))
            .filter(|&(.., away)| f64::from(away) <= square)
            .collect();
        // Each column takes the height of the nearest block, of several the first one.
        let mut columns: BTreeMap<(i32, i32), (i32, i32)> = BTreeMap::new();
        for at in line {
            for &(x, z, away) in &beside {
                let nearest = columns.entry((at.x + x, at.z + z)).or_insert((away, at.y));
                if away < nearest.0 {
                    *nearest = (away, at.y);
                }
            }
        }
        let mut bounds: Option<BlockBox> = None;
        let mut chunks: HashMap<ChunkPos, Vec<BlockPos>> = HashMap::new();
        for ((x, z), (_, y)) in columns {
            let at = BlockPos::new(x, y.clamp(lowest, highest), z);
            let near = BlockBox::new(
                BlockPos::new(x, (at.y - DISTANCE).max(lowest), z),
                BlockPos::new(x, (at.y + DISTANCE).min(highest), z),
            );
            bounds = Some(bounds.map_or(near, |all| all.union(&near)));
            chunks.entry(at.section().chunk()).or_default().push(at);
        }
        Some(Self {
            columns: chunks,
            bounds: bounds?,
            ground,
            pattern,
            shared,
        })
    }

    /// How many columns there are, each of which gets at most one block.
    pub fn count(&self) -> usize {
        self.columns.values().map(Vec::len).sum()
    }
}

impl ColumnOperation for Drape {
    fn bounds(&self) -> BlockBox {
        self.bounds
    }

    fn chunks(&self) -> Option<Vec<ChunkPos>> {
        let mut chunks: Vec<_> = self.columns.keys().copied().collect();
        chunks.sort_unstable_by_key(|at| (at.x, at.z));
        Some(chunks)
    }

    fn reach(&self) -> Reach {
        self.pattern.reach()
    }

    fn failure(&self) -> Option<&Failure> {
        self.shared.failure()
    }

    fn compute(&self, chunk: ChunkPos, old: &dyn OldWorld, new: &mut [SectionContent]) {
        let (low, high) = (self.bounds.min().y, self.bounds.max().y);
        let is_ground = |at: BlockPos| {
            (low..=high).contains(&at.y)
                && old
                    .state(at)
                    .is_some_and(|state| self.ground.contains(state))
        };
        let mut sets = vec![BlockSet::EMPTY; new.len()];
        for &at in self.columns.get(&chunk).into_iter().flatten() {
            let mut heights = (at.y - DISTANCE..at.y).rev().map(|y| BlockPos { y, ..at });
            let ground = if is_ground(at) {
                // The last one before something else.
                let above = (at.y + 1..=at.y + DISTANCE).map(|y| BlockPos { y, ..at });
                let last = above.take_while(|&at| is_ground(at)).last();
                Some(last.unwrap_or(at)).filter(|last| last.y < at.y + DISTANCE)
            } else {
                heights.find(|&at| is_ground(at))
            };
            let place = ground.and_then(|ground| {
                let set = new.iter().position(|section| section.y == ground.y >> 4)?;
                Some((set, ground.index()))
            });
            if let Some((set, block)) = place {
                sets[set].insert(block);
            }
        }
        for (set, section) in sets.iter().zip(new) {
            if !set.is_empty() {
                self.pattern
                    .fill(chunk.section(section.y), old, set, section);
            }
        }
    }
}
