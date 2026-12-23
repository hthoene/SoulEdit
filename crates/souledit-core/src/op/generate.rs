//! Shapes and biomes by a formula: `//generate`, `//generatebiome`.

use std::sync::Arc;

use super::{BlockOperation, Reach, is_sparse};
use crate::common::pos::{BlockBox, ChunkPos, SectionPos};
use crate::common::section::{BlockSet, SectionContent};
use crate::common::shape::Shape;
use crate::common::shared::{Failure, Shared};
use crate::common::state::{Direction, OldNumbers, StateId, StateSet};
use crate::expr::Formula;
use crate::pattern::Pattern;
use crate::world::OldWorld;

/// Puts a pattern on the blocks of a shape for which a formula is above 0.
#[derive(Debug)]
pub struct Generate {
    /// Where the formula is asked.
    pub shape: Arc<dyn Shape>,
    /// Decides about each block.
    pub formula: Formula,
    /// Whether only blocks next to one that the formula leaves out are kept. The edge of the shape
    /// does not count as left out.
    pub is_hollow: bool,
    /// What to put there.
    pub pattern: Box<dyn Pattern>,
    /// If the formula may choose the block itself: how.
    pub by_number: Option<ByNumber>,
    /// That of the context the formula and the pattern were read with.
    pub shared: Arc<Shared>,
}

/// Blocks by the old numbers in the first two variables a formula has behind `x`, `y` and `z`. As
/// long as they are what they were at first, and for numbers without a block, the pattern counts.
#[derive(Debug)]
pub struct ByNumber {
    /// The table.
    pub numbers: Arc<OldNumbers>,
    /// Kind and data value the variables start with.
    pub start: [f64; 2],
    /// What must not be put.
    pub forbidden: StateSet,
}

impl ByNumber {
    fn state(&self, wanted: [f64; 2]) -> Option<StateId> {
        if wanted.map(f64::to_bits) == self.start.map(f64::to_bits) {
            return None;
        }
        let [kind, data] = wanted.map(f64::floor);
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "checked to fit, or a cast that stops at its limits"
        )]
        let state = (0.0..256.0)
            .contains(&kind)
            .then(|| self.numbers.state(kind as u8, data as u8))??;
        (!self.forbidden.contains(state)).then_some(state)
    }
}

impl Generate {
    /// Those blocks of `found` next to one of the shape that the formula leaves out. `found` is
    /// what it leaves of `asked` in a section.
    fn edge(
        &self,
        at: SectionPos,
        old: &dyn OldWorld,
        asked: &BlockSet,
        found: &BlockSet,
    ) -> BlockSet {
        let mut left_out = asked.clone();
        left_out.subtract(found);
        let mut edge = BlockSet::EMPTY;
        for side in Direction::ALL {
            let back = side.opposite();
            edge.unite(&left_out.stepped(back));
            let mut beyond = found.leaving(side);
            if beyond.is_empty() {
                continue;
            }
            let next = at.offset(side.offset());
            beyond.intersect(&self.shape.blocks_in(next));
            let mut left_out = beyond.clone();
            self.formula.retain(next, old, &mut beyond);
            left_out.subtract(&beyond);
            edge.unite(&left_out.leaving(back));
        }
        edge.intersect(found);
        edge
    }
}

impl BlockOperation for Generate {
    fn bounds(&self) -> BlockBox {
        self.shape.bounds()
    }

    fn chunks(&self) -> Option<Vec<ChunkPos>> {
        let chunks = self.shape.chunks()?;
        is_sparse(&self.shape.bounds(), chunks.len()).then_some(chunks)
    }

    fn reach(&self) -> Reach {
        let formula = self.formula.reach();
        // A hollow shape also asks for the neighbours of a block.
        let is_moved = self.is_hollow && self.formula.expression().looks_around();
        let formula = formula.moved(u32::from(is_moved));
        formula.and(self.pattern.reach())
    }

    fn failure(&self) -> Option<&Failure> {
        self.shared.failure()
    }

    fn compute(&self, at: SectionPos, old: &dyn OldWorld, new: &mut SectionContent) {
        self.generate(at, old, &BlockSet::FULL, new);
    }

    fn has_parts(&self) -> bool {
        !self.reach().in_order
    }

    fn compute_part(
        &self,
        at: SectionPos,
        old: &dyn OldWorld,
        part: &BlockSet,
        new: &mut SectionContent,
    ) {
        self.generate(at, old, part, new);
    }
}

impl Generate {
    /// Computes the blocks of `part`. A hollow shape also asks the formula for those beside them.
    fn generate(
        &self,
        at: SectionPos,
        old: &dyn OldWorld,
        part: &BlockSet,
        new: &mut SectionContent,
    ) {
        let mut asked = part.clone();
        if self.is_hollow && !part.is_full() {
            for side in Direction::ALL {
                asked.unite(&part.stepped(side));
            }
        }
        asked.intersect(&self.shape.blocks_in(at));
        if asked.is_empty() {
            return;
        }
        let mut found = asked.clone();
        // Those that have their block already.
        let mut numbered = BlockSet::EMPTY;
        if let Some(by_number) = &self.by_number {
            found = BlockSet::EMPTY;
            // Most formulas choose the same few blocks over and over.
            let mut last = ([f64::NAN.to_bits(); 2], None);
            self.formula
                .each(at, old, &asked, |block, value, variables| {
                    if value > 0.0 {
                        found.insert(block);
                        if !part.contains(block) {
                            return;
                        }
                        let wanted = [variables[3], variables[4]];
                        let bits = wanted.map(f64::to_bits);
                        if bits != last.0 {
                            last = (bits, by_number.state(wanted));
                        }
                        if let Some(state) = last.1 {
                            numbered.insert(block);
                            new.blocks.set(block, state);
                        }
                    }
                });
        } else {
            self.formula.retain(at, old, &mut found);
        }
        if self.is_hollow && !found.is_empty() {
            let mut edge = self.edge(at, old, &asked, &found);
            edge.intersect(part);
            let mut inside = numbered.clone();
            inside.subtract(&edge);
            new.blocks.fill_set(&inside, StateId::KEEP);
            numbered.intersect(&edge);
            found = edge;
        }
        found.subtract(&numbered);
        if !found.is_empty() {
            self.pattern.fill(at, old, &found, new);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::pos::{BlockIndex, BlockPos};
    use crate::common::shape::Ellipsoid;
    use crate::expr::Space;
    use crate::sim::landscape;

    fn at(x: i32, y: i32, z: i32) -> BlockPos {
        BlockPos::new(x, y, z)
    }

    /// Compares a hollow shape with the formula asked for each block and its neighbours.
    #[test]
    fn a_hollow_shape_is_what_touches_blocks_left_out() {
        let (world, context) = landscape(7);
        let area = BlockBox::new(at(-6, 3, -7), at(20, 25, 18));
        let round = Ellipsoid::inside(&area);
        let shapes: [Arc<dyn Shape>; 2] = [Arc::new(area), Arc::new(round)];
        for (text, shape) in ["x^2+y^2+z^2<0.8", "x<0.3", "queryRel(0,0,0,1,-1)"]
            .into_iter()
            .flat_map(|text| shapes.iter().map(move |shape| (text, shape)))
        {
            let formula = || Formula::parse(text, Space::filling(&area), &[], &context).unwrap();
            let one = formula();
            let holds = |pos: BlockPos| {
                let mut set: BlockSet = [pos.index()].into_iter().collect();
                one.retain(pos.section(), &world, &mut set);
                !set.is_empty()
            };
            let selected = |pos: BlockPos| shape.blocks_in(pos.section()).contains(pos.index());
            let stone = context.states.parse("spawner").unwrap();
            let generate = Generate {
                shape: Arc::clone(shape),
                formula: formula(),
                is_hollow: true,
                pattern: Box::new(crate::pattern::Single(stone)),
                by_number: None,
                shared: Arc::clone(&context.shared),
            };
            let looks = u32::from(text.starts_with("query"));
            assert_eq!(BlockOperation::reach(&generate), Reach::blocks(looks));
            let mut count = 0;
            for chunk in area.chunks() {
                for y in area.section_heights() {
                    let section = chunk.section(y);
                    let mut new = SectionContent::keep(y);
                    generate.compute(section, &world, &mut new);
                    for index in BlockIndex::all() {
                        let pos = section.block(index);
                        let expected = selected(pos)
                            && holds(pos)
                            && Direction::ALL.iter().any(|side| {
                                let next = pos.offset(side.offset());
                                selected(next) && !holds(next)
                            });
                        assert_eq!(new.blocks.get(index) == stone, expected, "{text} {pos:?}");
                        count += u32::from(expected);
                    }
                }
            }
            assert!(count > 100, "{text}: {count}");
            assert_eq!(generate.failure(), None);
        }
    }
}
