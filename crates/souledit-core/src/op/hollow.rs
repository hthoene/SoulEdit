//! Taking out the inside of objects: `//hollow`.

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use super::{Fill, Flood, Operation, Reach, SearchOperation, SearchStep, Steps, Through};
use crate::common::pos::{BlockBox, ChunkPos, SectionPos};
use crate::common::section::BlockSet;
use crate::common::shape::{FoundBlocks, Shape, Shell};
use crate::common::shared::Shared;
use crate::common::state::Direction;
use crate::mask::Mask;
use crate::pattern::Pattern;
use crate::world::OldWorld;

/// So many sections are peeled in a step.
const SECTIONS_AT_ONCE: usize = 32;

/// Puts a pattern on everything in a shape that is farther away from the outside than a number of
/// steps along the axes. Outside is what can be reached from the edge of the shape.
#[derive(Debug)]
pub struct Hollow {
    /// Where the objects are.
    pub shape: Arc<dyn Shape>,
    /// What leads from the edge to the objects.
    pub open: Box<dyn Mask>,
    /// The number of layers that stay, at least 1.
    pub thickness: u32,
    /// What fills the inside.
    pub pattern: Box<dyn Pattern>,
    /// That of the context the pattern was read with.
    pub shared: Arc<Shared>,
}

impl Hollow {
    /// The edit: a search for the outside, then a filling.
    pub fn into_operation(self) -> Operation {
        let flood = Flood {
            start: Arc::new(Shell::closed(Arc::clone(&self.shape))),
            within: Arc::clone(&self.shape),
            through: Through::Matching(self.open),
            steps: Steps::Sides(&Direction::ALL),
            limit: u64::MAX,
            holds_others: true,
            shared: Arc::clone(&self.shared),
        };
        let (shape, thickness) = (self.shape, self.thickness);
        let (pattern, shared) = (self.pattern, self.shared);
        flood.then(move |outside| {
            let objects = Arc::new(Without {
                shape,
                blocks: outside.blocks,
            });
            let peeling = Peeling::new(objects, thickness, Some((pattern, shared)));
            Some(Operation::Search(Box::new(peeling)))
        })
    }
}

/// A shape without some of its blocks.
#[derive(Debug)]
struct Without {
    shape: Arc<dyn Shape>,
    blocks: Option<FoundBlocks>,
}

impl Shape for Without {
    fn bounds(&self) -> BlockBox {
        self.shape.bounds()
    }

    fn blocks_in(&self, section: SectionPos) -> BlockSet {
        let mut left = self.shape.blocks_in(section);
        if let Some(blocks) = &self.blocks
            && !left.is_empty()
        {
            left.subtract(&blocks.blocks_in(section));
        }
        left
    }
}

/// Finds the blocks of a shape that lie more than `thickness` steps away from all that is not part
/// of it, in steps of some sections. Costs as much as the layers that are taken off. Reads nothing
/// of the world.
struct Peeling {
    bounds: BlockBox,
    objects: Arc<dyn Shape>,
    shell: Shell,
    /// Those whose first layer is still to be taken off.
    sections: Box<dyn Iterator<Item = SectionPos> + Send + Sync>,
    /// What is left of the others, until all are there.
    found: Vec<(SectionPos, BlockSet)>,
    left: Option<FoundBlocks>,
    /// Layers still to be taken off, with this one.
    thickness: u32,
    /// The last layer that was taken off, and the part of it that the next one is taken from.
    layer: HashMap<SectionPos, BlockSet>,
    peeled: Vec<(SectionPos, BlockSet)>,
    /// The next layer, as far as it is known.
    next: HashMap<SectionPos, BlockSet>,
    /// What comes into the blocks that are left.
    fill: Option<Filling>,
}

type Filling = (Box<dyn Pattern>, Arc<Shared>);

impl Peeling {
    fn new(objects: Arc<dyn Shape>, thickness: u32, fill: Option<Filling>) -> Self {
        let bounds = objects.bounds();
        let sections = bounds
            .chunks()
            .flat_map(move |chunk| bounds.section_heights().map(move |y| chunk.section(y)));
        Self {
            bounds,
            shell: Shell::closed(Arc::clone(&objects)),
            objects,
            sections: Box::new(sections),
            found: Vec::new(),
            left: None,
            thickness,
            layer: HashMap::new(),
            peeled: Vec::new(),
            next: HashMap::new(),
            fill,
        }
    }

    /// Goes on. Answers whether there is more to do.
    fn go_on(&mut self) -> bool {
        let Some(left) = &mut self.left else {
            let mut is_over = true;
            for at in self.sections.by_ref().take(SECTIONS_AT_ONCE) {
                is_over = false;
                let mut blocks = self.objects.blocks_in(at);
                if blocks.is_empty() {
                    continue;
                }
                let outer = self.shell.blocks_in(at);
                if !outer.is_empty() {
                    blocks.subtract(&outer);
                    self.layer.insert(at, outer);
                }
                self.found.push((at, blocks));
            }
            if is_over {
                self.left = FoundBlocks::new(std::mem::take(&mut self.found));
            }
            return !is_over || self.left.is_some();
        };
        if self.peeled.is_empty() {
            self.thickness -= 1;
            if self.thickness == 0 || self.layer.is_empty() {
                return false;
            }
            self.peeled = self.layer.drain().collect();
        }
        for _ in 0..SECTIONS_AT_ONCE {
            let Some((at, blocks)) = self.peeled.pop() else {
                break;
            };
            for (step, mut beside) in Steps::Sides(&Direction::ALL).from(&blocks) {
                let at = at.offset(step);
                left.take(at, &mut beside);
                if !beside.is_empty() {
                    let known = self.next.entry(at).or_insert(BlockSet::EMPTY);
                    known.unite(&beside);
                }
            }
        }
        if self.peeled.is_empty() {
            self.layer = std::mem::take(&mut self.next);
        }
        true
    }
}

impl SearchOperation for Peeling {
    fn bounds(&self) -> BlockBox {
        self.bounds
    }

    fn reach(&self) -> Reach {
        Reach::NONE
    }

    fn step(&mut self, _: &[ChunkPos], _: &dyn OldWorld) -> SearchStep {
        if self.go_on() {
            return SearchStep::Again;
        }
        let left = self.left.take().filter(|left| !left.is_empty());
        let (Some(left), Some((pattern, shared))) = (left, self.fill.take()) else {
            return SearchStep::Done;
        };
        SearchStep::Go(Operation::Block(Box::new(Fill {
            shape: Arc::new(left),
            mask: None,
            pattern,
            shared,
        })))
    }
}

impl fmt::Debug for Peeling {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Peeling")
            .field("objects", &self.objects)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{HashSet, VecDeque};

    use super::*;
    use crate::common::pos::BlockPos;
    use crate::common::shape::Ellipsoid;
    use crate::common::testing::Rng;

    /// What lies deep in a shape without `outside`.
    fn inside(
        shape: &Arc<dyn Shape>,
        outside: Option<FoundBlocks>,
        thickness: u32,
    ) -> Option<FoundBlocks> {
        let objects = Without {
            shape: Arc::clone(shape),
            blocks: outside,
        };
        let mut peeling = Peeling::new(Arc::new(objects), thickness, None);
        while peeling.go_on() {}
        peeling.left.filter(|left| !left.is_empty())
    }

    #[test]
    fn the_inside_is_that_of_a_slow_version() {
        let area = BlockBox::new(BlockPos::new(-9, 3, -20), BlockPos::new(25, 21, 14));
        let ball = Ellipsoid::new(BlockPos::new(8, 12, 0), [14.0, 9.0, 14.0]);
        let shapes: [Arc<dyn Shape>; 2] = [Arc::new(area), Arc::new(ball)];
        for (seed, thickness) in [(1, 1), (2, 2), (3, 3), (4, 6), (5, 40)] {
            for shape in &shapes {
                let mut rng = Rng::new(seed);
                let bounds = shape.bounds();
                let holds = |at: BlockPos| shape.blocks_in(at.section()).contains(at.index());
                let sections = || {
                    let chunks = bounds.chunks();
                    chunks.flat_map(|chunk| bounds.section_heights().map(move |y| chunk.section(y)))
                };
                // A few blocks count as outside.
                let mut outside = HashSet::new();
                let mut objects = HashSet::new();
                for at in sections().flat_map(|section| {
                    let blocks = shape.blocks_in(section);
                    blocks.iter().map(|b| section.block(b)).collect::<Vec<_>>()
                }) {
                    if rng.below(400) == 0 {
                        outside.insert((at.x, at.y, at.z));
                    } else {
                        objects.insert((at.x, at.y, at.z));
                    }
                }
                let sides = |(x, y, z): (i32, i32, i32)| {
                    Direction::ALL.map(|side| {
                        let [dx, dy, dz] = side.offset();
                        (x + dx, y + dy, z + dz)
                    })
                };
                let mut depth = std::collections::HashMap::new();
                let mut queue = VecDeque::new();
                for &at in &objects {
                    let beyond = |&(x, y, z): &(i32, i32, i32)| !holds(BlockPos::new(x, y, z));
                    let beside = sides(at);
                    if beside.iter().any(|at| beyond(at) || outside.contains(at)) {
                        depth.insert(at, 1);
                        queue.push_back(at);
                    }
                }
                while let Some(at) = queue.pop_front() {
                    for next in sides(at) {
                        if objects.contains(&next) && !depth.contains_key(&next) {
                            depth.insert(next, depth[&at] + 1);
                            queue.push_back(next);
                        }
                    }
                }
                let mut expected: Vec<_> = depth.into_iter().collect();
                expected.retain(|&(_, depth)| depth > thickness);
                let mut expected: Vec<_> = expected.into_iter().map(|(at, _)| at).collect();
                expected.sort_unstable();
                let open = FoundBlocks::new(outside.iter().map(|&(x, y, z)| {
                    let at = BlockPos::new(x, y, z);
                    (at.section(), [at.index()].into_iter().collect())
                }));
                let mut found = Vec::new();
                if let Some(inside) = inside(shape, open, thickness) {
                    for section in sections() {
                        let blocks = inside.blocks_in(section);
                        found.extend(blocks.iter().map(|b| {
                            let at = section.block(b);
                            (at.x, at.y, at.z)
                        }));
                    }
                }
                found.sort_unstable();
                assert_eq!(found.len(), expected.len(), "seed {seed}");
                assert!(found == expected, "seed {seed}, thickness {thickness}");
            }
        }
    }
}
