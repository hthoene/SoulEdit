//! Trees on the ground.

use std::fmt::Debug;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use super::surface::{chance, highest};
use super::{Placed, PlacementOperation, Reach};
use crate::common::pos::{BlockBox, BlockPos, ChunkPos};
use crate::common::random::PositionRandom;
use crate::common::shape::Shape;
use crate::common::state::{StateId, StateSet};
use crate::world::OldWorld;

/// So many blocks along x and z a tree is planned in: its chunk and those around.
pub const TREE_AREA: usize = 48;
/// The blocks of a layer of that area.
const LAYER: usize = TREE_AREA * TREE_AREA;
/// The highest trees reach so far above the ground, together with the chunk around their start
/// that [`Forest::spread`] adds.
const CROWN: i32 = 24;
/// Sections above that of its start a tree is planned in.
const SECTIONS_ABOVE: i32 = 3;

/// Somebody who knows how trees grow. Called in the background, by several workers at once.
pub trait TreePlanner: Debug + Send + Sync {
    /// The blocks of a tree; none if it has no room there. `None` if there is no such kind.
    fn plan(&self, site: &TreeSite<'_>) -> Option<Vec<(BlockPos, StateId)>>;
}

/// Where a tree shall grow.
#[derive(Clone, Copy, Debug)]
pub struct TreeSite<'a> {
    /// The kind of tree by its id.
    pub kind: &'a str,
    /// The block above the ground.
    pub at: BlockPos,
    /// Decides about its shape.
    pub seed: u64,
    /// The lowest corner of `states`, that of a section.
    pub min: BlockPos,
    /// The states around, in the numbers of the server: by x, then z, then y, [`TREE_AREA`] along
    /// x and z and a multiple of 16 along y.
    pub states: &'a [u32],
}

/// Lets trees grow on the columns of a shape by chance, each on the highest block that is ground
/// for it.
#[derive(Debug)]
pub struct Forest {
    /// Where the ground is looked for.
    pub shape: Arc<dyn Shape>,
    /// How many of 100 columns get a tree, if there is ground and room.
    pub density: f64,
    /// The kinds of trees; one of them is chosen for each.
    pub kinds: Vec<Box<str>>,
    /// What they grow on.
    pub ground: StateSet,
    /// What must not be right above the ground.
    pub blocked: StateSet,
    /// What gives way where two trees meet, such as leaves.
    pub loose: StateSet,
    /// Who knows how they grow.
    pub planner: Arc<dyn TreePlanner>,
    /// Decides about places, kinds and shapes.
    pub random: PositionRandom,
    /// Counts the trees that had room.
    pub grown: Arc<AtomicU64>,
}

/// The trees of a chunk that are not planned yet.
#[derive(Debug)]
pub struct Trees {
    around: Surroundings,
    /// The ground they stand on.
    tops: std::vec::IntoIter<BlockPos>,
}

/// The states of a chunk and those around it, with the trees that are planned so far.
#[derive(Debug)]
struct Surroundings {
    /// The lowest corner.
    min: BlockPos,
    states: Vec<u32>,
}

impl Surroundings {
    /// `None` if one of the chunks is not there: nobody knows what stands in it. Sections outside
    /// the world are left out.
    fn read(
        chunk: ChunkPos,
        heights: std::ops::RangeInclusive<i32>,
        old: &dyn OldWorld,
    ) -> Option<Self> {
        let mut heights = heights.filter(|&y| old.section(chunk.section(y)).is_some());
        let first = heights.next()?;
        let last = heights.last().unwrap_or(first);
        let corner = ChunkPos::new(chunk.x - 1, chunk.z - 1);
        let mut states = vec![0; (first..=last).count() * 16 * LAYER];
        for (layers, y) in states.chunks_mut(16 * LAYER).zip(first..) {
            for (at_x, at_z) in (0..9).map(|n| (n % 3, n / 3)) {
                let x = corner.x + i32::try_from(at_x).unwrap_or(0);
                let z = corner.z + i32::try_from(at_z).unwrap_or(0);
                let content = old.section(ChunkPos::new(x, z).section(y))?;
                let palette = content.blocks.palette();
                let start = at_z * 16 * TREE_AREA + at_x * 16;
                let rows = (0..256).map(|row| (row / 16) * LAYER + start + (row % 16) * TREE_AREA);
                match content.blocks.indices() {
                    Some(indices) => {
                        for (row, indices) in rows.zip(indices.as_chunks::<16>().0) {
                            for (to, &index) in layers[row..row + 16].iter_mut().zip(indices) {
                                *to = palette[usize::from(index)].get().into();
                            }
                        }
                    }
                    None => rows.for_each(|row| {
                        layers[row..row + 16].fill(palette[0].get().into());
                    }),
                }
            }
        }
        Some(Self {
            min: corner.section(first).bounds().min(),
            states,
        })
    }

    fn place(&self, at: BlockPos) -> Option<usize> {
        let [x, y, z] = [at.x - self.min.x, at.y - self.min.y, at.z - self.min.z]
            .map(|n| usize::try_from(n).unwrap_or(usize::MAX));
        let place = y.checked_mul(LAYER)?.checked_add(z * TREE_AREA + x)?;
        (x < TREE_AREA && z < TREE_AREA && place < self.states.len()).then_some(place)
    }

    fn state(&self, at: BlockPos) -> Option<StateId> {
        StateId::new(*self.states.get(self.place(at)?)?)
    }

    /// The layers a tree at a height can reach, and the lowest corner of them. Fewer layers make
    /// planning faster.
    fn around(&self, at: BlockPos) -> (BlockPos, &[u32]) {
        let sections = 16 * LAYER;
        let own = usize::try_from((at.y - self.min.y) >> 4).unwrap_or(0);
        let above = SECTIONS_ABOVE.unsigned_abs() as usize;
        let first = own.saturating_sub(1);
        let end = ((own + above + 1) * sections).min(self.states.len());
        let y = i32::try_from(first * 16).unwrap_or(0);
        (
            self.min.offset([0, y, 0]),
            self.states.get(first * sections..end).unwrap_or_default(),
        )
    }
}

impl Forest {
    /// Decides whether a column gets a tree and which kind.
    fn number(&self, top: BlockPos) -> u64 {
        self.random.at(BlockPos { y: 0, ..top })
    }
}

impl PlacementOperation for Forest {
    /// `None` if there are none.
    type Things = Option<Trees>;

    fn bounds(&self) -> BlockBox {
        let area = self.shape.bounds();
        BlockBox::new(area.min(), area.max().offset([0, CROWN, 0]))
    }

    fn spread(&self) -> u32 {
        16
    }

    fn reach(&self) -> Reach {
        Reach::blocks(16)
    }

    fn find(&self, at: ChunkPos, old: &dyn OldWorld) -> Self::Things {
        if self.kinds.is_empty() {
            return None;
        }
        let tops = highest(&*self.shape, at, old, |content, found| {
            content.blocks.retain_matching(found, &self.ground);
        });
        let chance = chance(self.density);
        let is_chosen = |top: &BlockPos| self.number(*top) >> 32 < chance;
        let tops: Vec<_> = tops.into_iter().flatten().filter(is_chosen).collect();
        if tops.is_empty() {
            return None;
        }
        let bounds = PlacementOperation::bounds(self);
        let heights = (bounds.min().y >> 4) - 1..=(bounds.max().y >> 4) + 1;
        Some(Trees {
            around: Surroundings::read(at, heights, old)?,
            tops: tops.into_iter(),
        })
    }

    fn place(&self, things: &mut Self::Things, _: &dyn OldWorld, out: &mut Placed) -> bool {
        let Some(Trees { around, tops }) = things else {
            return false;
        };
        let Some(top) = tops.next() else {
            return false;
        };
        let start = top.offset([0, 1, 0]);
        let above = around.state(start);
        if above.is_none_or(|state| self.blocked.contains(state)) {
            return true;
        }
        let choice = self.number(top) % self.kinds.len().max(1) as u64;
        let Some(kind) = usize::try_from(choice).ok().and_then(|i| self.kinds.get(i)) else {
            return false;
        };
        let (min, states) = around.around(start);
        let blocks = self.planner.plan(&TreeSite {
            kind,
            at: start,
            seed: self.random.branch(1).at(start),
            min,
            states,
        });
        if blocks.as_ref().is_some_and(|blocks| !blocks.is_empty()) {
            self.grown.fetch_add(1, Ordering::Relaxed);
        }
        // The next tree of the chunk makes room for this one.
        for (block, state) in blocks.into_iter().flatten() {
            if let Some(place) = around.place(block) {
                around.states[place] = state.get().into();
            }
            if self.loose.contains(state) {
                out.put_loosely(block, state);
            } else {
                out.put(block, state);
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::section::SectionContent;
    use crate::common::state::{Fact, StateTable};
    use crate::op::{ColumnOperation, Operation};
    use crate::sim::{SimClock, SimWorld, states};
    use crate::world::WorldAccess;

    /// Trunks of five logs with wool as leaves around the highest one, where there is air.
    #[derive(Debug)]
    struct Simple(StateTable);

    impl TreePlanner for Simple {
        fn plan(&self, site: &TreeSite<'_>) -> Option<Vec<(BlockPos, StateId)>> {
            let id = |name: &str| self.0.parse(name).unwrap();
            assert_eq!(site.states.len() % (16 * LAYER), 0);
            let state = |at: BlockPos| {
                let by = |a: i32, b: i32| usize::try_from(a - b).unwrap();
                let (x, y, z) = (
                    by(at.x, site.min.x),
                    by(at.y, site.min.y),
                    by(at.z, site.min.z),
                );
                site.states[(y * TREE_AREA + z) * TREE_AREA + x]
            };
            let trunk = (0..5).map(|y| site.at.offset([0, y, 0]));
            assert_ne!(state(site.at.offset([0, -1, 0])), 0);
            if site.kind != "oak" {
                return None;
            }
            let log = u32::from(id("oak_log").get());
            if trunk.clone().any(|at| state(at) == log) {
                return Some(Vec::new());
            }
            let leaves = (0..25)
                .map(|n| site.at.offset([n % 5 - 2, 4, n / 5 - 2]))
                .filter(|&at| state(at) != log)
                .map(|at| (at, id("red_wool")));
            let logs = trunk.map(|at| (at, id("oak_log")));
            Some(leaves.chain(logs).collect())
        }
    }

    fn forest(density: f64, kind: &str) -> (SimWorld, Vec<BlockPos>) {
        let table = states();
        let id = |name: &str| table.parse(name).unwrap();
        let mut world = SimWorld::new(0..=5, id("air"), SimClock::default());
        for (x, z) in (-40..40).flat_map(|x| (-40..40).map(move |z| (x, z))) {
            let name = if x < 0 { "dirt" } else { "sand" };
            world.set_state(BlockPos::new(x, 20, z), id(name));
            // A roof over a part of the ground.
            if z < -8 {
                world.set_state(BlockPos::new(x, 21, z), id("stone"));
            }
        }
        let area = BlockBox::new(BlockPos::new(-20, 18, -12), BlockPos::new(10, 25, 9));
        let grown = Arc::default();
        let forest = Forest {
            shape: Arc::new(area),
            density,
            kinds: vec![kind.into()],
            ground: [id("dirt")].into_iter().collect(),
            blocked: table.with_fact(Fact::Solid).clone(),
            loose: [id("red_wool")].into_iter().collect(),
            planner: Arc::new(Simple(states())),
            random: PositionRandom::new(3),
            grown: Arc::clone(&grown),
        };
        let Operation::Column(operation) = Operation::placement(forest) else {
            unreachable!()
        };
        let old = world.clone();
        let bounds = ColumnOperation::bounds(&*operation);
        for chunk in bounds.chunks() {
            let heights = bounds.section_heights().filter(|y| (0..=5).contains(y));
            let mut new: Vec<_> = heights.map(SectionContent::keep).collect();
            operation.compute(chunk, &old, &mut new);
            world.write(chunk, &new).unwrap();
        }
        let trees = (0..80 * 80)
            .map(|n| BlockPos::new(n % 80 - 40, 21, n / 80 - 40))
            .filter(|&at| world.state(at) == Some(id("oak_log")));
        let trees = trees.collect();
        (world, trees)
    }

    #[test]
    fn trees_stand_on_ground_with_room_and_no_leaves_cut_a_trunk() {
        let (world, trees) = forest(100.0, "oak");
        // Every column of dirt without a roof.
        assert_eq!(trees.len(), 20 * 18);
        let log = states().parse("oak_log").unwrap();
        for at in &trees {
            assert!(at.x < 0 && at.z >= -8, "{at:?}");
            for y in 0..5 {
                assert_eq!(world.state(at.offset([0, y, 0])), Some(log), "{at:?} {y}");
            }
        }
    }

    #[test]
    fn density_is_a_share_of_the_columns() {
        let some = forest(25.0, "oak").1.len();
        assert!((60..=120).contains(&some), "{some}");
        assert_eq!(forest(0.0, "oak").1, []);
        assert_eq!(forest(100.0, "elm").1, []);
        assert_eq!(forest(25.0, "oak").1, forest(25.0, "oak").1);
    }
}
