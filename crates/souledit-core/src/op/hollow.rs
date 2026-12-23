//! Taking out the inside of objects: `//hollow`.

use std::collections::HashMap;
use std::sync::Arc;

use super::{Fill, Flood, Operation, Steps, Through};
use crate::common::pos::{BlockBox, SectionPos};
use crate::common::section::BlockSet;
use crate::common::shape::{FoundBlocks, Shape, Shell};
use crate::common::shared::Shared;
use crate::common::state::Direction;
use crate::mask::Mask;
use crate::pattern::Pattern;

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
            let fill = Fill {
                shape: Arc::new(inside(shape, outside.blocks, thickness)?),
                mask: None,
                pattern,
                shared,
            };
            Some(Operation::Block(Box::new(fill)))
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

/// The blocks of a shape that lie more than `thickness` steps away from `outside` and from all
/// that is not part of the shape. Costs as much as the layers that are taken off.
fn inside(
    shape: Arc<dyn Shape>,
    outside: Option<FoundBlocks>,
    thickness: u32,
) -> Option<FoundBlocks> {
    let bounds = shape.bounds();
    let objects: Arc<dyn Shape> = Arc::new(Without {
        shape,
        blocks: outside,
    });
    let shell = Shell::closed(Arc::clone(&objects));
    let mut layer: HashMap<SectionPos, BlockSet> = HashMap::new();
    let sections = bounds
        .chunks()
        .flat_map(|chunk| bounds.section_heights().map(move |y| chunk.section(y)));
    let mut left = FoundBlocks::new(sections.filter_map(|at| {
        let mut blocks = objects.blocks_in(at);
        if blocks.is_empty() {
            return None;
        }
        let outer = shell.blocks_in(at);
        if !outer.is_empty() {
            blocks.subtract(&outer);
            layer.insert(at, outer);
        }
        Some((at, blocks))
    }))?;
    for _ in 1..thickness {
        let mut next: HashMap<SectionPos, BlockSet> = HashMap::new();
        for (at, blocks) in &layer {
            for (step, mut beside) in Steps::Sides(&Direction::ALL).from(blocks) {
                let at = at.offset(step);
                left.take(at, &mut beside);
                if !beside.is_empty() {
                    let known = next.entry(at).or_insert(BlockSet::EMPTY);
                    known.unite(&beside);
                }
            }
        }
        if next.is_empty() {
            break;
        }
        layer = next;
    }
    (!left.is_empty()).then_some(left)
}

#[cfg(test)]
mod tests {
    use std::collections::{HashSet, VecDeque};

    use super::*;
    use crate::common::pos::BlockPos;
    use crate::common::shape::Ellipsoid;
    use crate::common::testing::Rng;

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
                if let Some(inside) = inside(Arc::clone(shape), open, thickness) {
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
