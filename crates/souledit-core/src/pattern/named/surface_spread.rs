//! `#surfacespread`: what a pattern puts at a random block of the surface nearby. Blocks that do not
//! touch air stay.

use crate::common::pos::{BlockPos, SectionPos};
use crate::common::random::PositionRandom;
use crate::common::section::{BlockSet, SectionContent};
use crate::common::state::Direction;
use crate::mask::Mask;
use crate::mask::named::near_air;
use crate::op::Reach;
use crate::parse::{MAX_DISTANCE, Named};
use crate::pattern::scattered::{Grid, Scattered, sections, source};
use crate::pattern::{Pattern, PatternPlan, elsewhere};
use crate::world::OldWorld;

pub const NAMED: Named<PatternPlan> = Named {
    names: &["#surfacespread"],
    usage: "[distance][pattern]",
    example: "#surfacespread[3][#existing]",
    text: "pattern-mask.pattern.surface-spread",
    parse: |reader| {
        let distance = reader.bracket(|r| r.integer(0..=MAX_DISTANCE))?;
        let start = reader.at();
        let plan = reader.bracket(elsewhere)?;
        let context = reader.context();
        let grid = [Grid::new(distance); 3];
        let sections = (grid[0].sections as u64).pow(3);
        // One more for the surface.
        let looks = plan.looks().saturating_add(1).saturating_mul(sections);
        reader.check_looks(start, looks)?;
        let spread = Spread {
            blocks: Scattered::new(plan.into_pattern(context), grid),
            surface: near_air(&context.states, &Direction::ALL).into_mask(&context.states),
            random: context.random(),
        };
        Ok(PatternPlan::looking(Box::new(spread), looks))
    },
};

#[derive(Debug)]
struct Spread {
    blocks: Scattered,
    surface: Box<dyn Mask>,
    random: PositionRandom,
}

/// The surface of the sections of a grid, each found when it is first needed.
struct Surface<'a> {
    mask: &'a dyn Mask,
    place: (SectionPos, &'a dyn OldWorld),
    grid: &'a [Grid; 3],
    steps: Vec<[i32; 3]>,
    found: Vec<Option<Box<BlockSet>>>,
}

impl Surface<'_> {
    /// Whether the block there touches air; coordinates count from the section on.
    fn contains(&mut self, at: [i32; 3]) -> bool {
        let (number, block) = source(self.grid, at);
        let ((section, old), step) = (self.place, self.steps[number]);
        let set = self.found[number].get_or_insert_with(|| {
            let there = section.offset(step);
            // Further away nothing may be read.
            let near = section.bounds().grown(self.grid[0].distance.unsigned_abs());
            let mut set = Box::new(BlockSet::from_box(there, &near));
            self.mask.retain(there, old, &mut set);
            set
        });
        set.contains(block)
    }

    /// Steps from a block of the surface to another one: a random line along one of the axes, and
    /// on it the block of the surface that is nearest to the own height.
    fn step(&mut self, from: [i32; 3], random: u64) -> [i32; 3] {
        let grid = self.grid[0];
        let first = usize::from(random >> 63 == 1);
        // Along y first in most cases, as most surfaces lie flat.
        let axes = [1, first * 2, 2 - first * 2];
        for axis in axes {
            let mut step = [0; 3];
            step[(axis + 1) % 3] = grid.step(random);
            step[(axis + 2) % 3] = grid.step(random >> 21);
            for away in 0..=grid.distance {
                for away in [away, -away] {
                    step[axis] = away;
                    let there = std::array::from_fn(|axis| from[axis] + step[axis]);
                    if self.contains(there) {
                        return step;
                    }
                }
            }
        }
        [0; 3]
    }
}

impl Pattern for Spread {
    fn reach(&self) -> Reach {
        let distance = self.blocks.grid[0].distance.unsigned_abs();
        self.blocks.reach().and(self.surface.reach().moved(distance))
    }

    fn fill(&self, at: SectionPos, old: &dyn OldWorld, set: &BlockSet, new: &mut SectionContent) {
        let mut own = set.clone();
        self.surface.retain(at, old, &mut own);
        if own.is_empty() {
            return;
        }
        let grid = &self.blocks.grid;
        let steps: Vec<_> = sections(grid).collect();
        let mut surface = Surface {
            mask: &*self.surface,
            place: (at, old),
            grid,
            found: vec![None; steps.len()],
            steps,
        };
        let step = |pos: BlockPos| {
            let own = [pos.x & 15, pos.y & 15, pos.z & 15];
            surface.step(own, self.random.at(pos))
        };
        self.blocks.fill((at, old), &own, step, new);
    }
}
