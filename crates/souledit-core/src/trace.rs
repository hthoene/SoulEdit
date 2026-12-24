//! What somebody looks at: the first block along a line that matches a mask.

use crate::common::biome::BiomeId;
use crate::common::pos::{BlockPos, ChunkPos, SectionPos};
use crate::common::section::{BlockSet, Section, SectionContent};
use crate::common::state::StateId;
use crate::mask::Mask;
use crate::op::Reach;
use crate::world::{OldWorld, WorldAccess, WorldError};

/// The most blocks around a block that the mask of a view may look at.
const MAX_REACH: u32 = 16;

/// The eye and where it looks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ray {
    /// The eye (x, y, z).
    pub eye: [f64; 3],
    /// The direction, a vector of length 1.
    pub direction: [f64; 3],
    /// How far it reaches, in blocks.
    pub range: f64,
}

/// Where a view ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sight {
    /// The block.
    pub at: BlockPos,
    /// The one the view passes right before it, on the side that is looked at.
    pub before: BlockPos,
    /// Its state; `None` above and below the world.
    pub state: Option<StateId>,
    /// Whether it matches the mask. Otherwise it is only the end of the range.
    pub is_hit: bool,
}

/// Whether a mask that reads so far can decide where a view ends.
pub const fn can_stop_view(reach: Reach) -> bool {
    let is_near = reach.blocks <= MAX_REACH && !reach.columns && reach.area.is_none();
    is_near && !reach.in_order && !reach.light && !reach.foreign
}

/// Follows a view to the first block that matches, the one with the eye in it left out. `None`
/// if the view leaves the loaded chunks before that.
pub fn trace(
    ray: &Ray,
    mask: &dyn Mask,
    world: &mut impl WorldAccess,
) -> Result<Option<Sight>, WorldError> {
    let reach = mask.reach();
    let mut near = Near {
        steps: i32::from(reach.blocks > 0),
        biomes: reach.biomes,
        sections: Vec::new(),
    };
    let mut blocks = Walk::new(ray).peekable();
    let mut end = blocks.next();
    let mut before = end;
    while let Some(first) = blocks.peek().copied() {
        let at = first.section();
        let mut passed = Vec::with_capacity(48);
        while let Some(block) = blocks.next_if(|block| block.section() == at) {
            passed.push(block);
        }
        let entered = end;
        end = passed.last().copied();
        before = passed.iter().rev().nth(1).copied().or(entered);
        if !world.heights().contains(&at.y) {
            continue;
        }
        match near.go_to(at, world) {
            Err(WorldError::NotLoaded(_)) => return Ok(None),
            other => other?,
        }
        let mut set: BlockSet = passed.iter().map(|block| block.index()).collect();
        mask.retain(at, &near, &mut set);
        if let Some(place) = passed.iter().position(|block| set.contains(block.index())) {
            let at = passed[place];
            let last = place.checked_sub(1).map(|place| passed[place]);
            return Ok(Some(Sight {
                at,
                before: last.or(entered).unwrap_or(at),
                state: near.state(at),
                is_hit: true,
            }));
        }
    }
    let Some(at) = end else {
        return Ok(None);
    };
    if world.heights().contains(&(at.y >> 4)) {
        match near.go_to(at.section(), world) {
            Err(WorldError::NotLoaded(_)) => return Ok(None),
            other => other?,
        }
    }
    Ok(Some(Sight {
        at,
        before: before.unwrap_or(at),
        state: near.state(at),
        is_hit: false,
    }))
}

/// The blocks a line passes, one after another through their sides.
#[derive(Clone, Debug)]
struct Walk {
    next: Option<BlockPos>,
    steps: [i32; 3],
    /// Blocks along the line between two sides of an axis.
    between: [f64; 3],
    /// Where the line passes the next side of each axis.
    side: [f64; 3],
    range: f64,
}

impl Walk {
    #[allow(
        clippy::cast_possible_truncation,
        reason = "a cast to a smaller number stops at its limits"
    )]
    fn new(ray: &Ray) -> Self {
        let first = ray.eye.map(f64::floor);
        let axis = |axis: usize| {
            let (eye, along) = (ray.eye[axis] - first[axis], ray.direction[axis]);
            if along > 0.0 {
                (1, 1.0 / along, (1.0 - eye) / along)
            } else if along < 0.0 {
                (-1, -1.0 / along, -eye / along)
            } else {
                (0, f64::INFINITY, f64::INFINITY)
            }
        };
        let axes = [axis(0), axis(1), axis(2)];
        let [x, y, z] = first.map(|n| n as i32);
        let is_valid = ray.eye.iter().chain(&ray.direction).all(|n| n.is_finite());
        Self {
            next: is_valid.then(|| BlockPos::new(x, y, z)),
            steps: axes.map(|(step, ..)| step),
            between: axes.map(|(_, between, _)| between),
            side: axes.map(|(.., side)| side),
            range: ray.range,
        }
    }
}

impl Iterator for Walk {
    type Item = BlockPos;

    fn next(&mut self) -> Option<BlockPos> {
        let at = self.next?;
        let [x, y, z] = self.side;
        let axis = if x <= y && x <= z {
            0
        } else if y <= z {
            1
        } else {
            2
        };
        self.next = (self.side[axis] <= self.range).then(|| {
            let mut offset = [0; 3];
            offset[axis] = self.steps[axis];
            at.offset(offset)
        });
        self.side[axis] += self.between[axis];
        Some(at)
    }
}

/// The sections around the place the view has come to.
struct Near {
    /// Sections in each direction.
    steps: i32,
    biomes: bool,
    sections: Vec<(SectionPos, SectionContent)>,
}

impl Near {
    fn go_to(&mut self, at: SectionPos, world: &mut impl WorldAccess) -> Result<(), WorldError> {
        let steps = self.steps;
        let is_near = |other: SectionPos| {
            let distance = |a: i32, b: i32| a.abs_diff(b) <= steps.unsigned_abs();
            distance(at.x, other.x) && distance(at.y, other.y) && distance(at.z, other.z)
        };
        self.sections.retain(|(other, _)| is_near(*other));
        let heights = world.heights();
        let heights = (at.y - steps).max(*heights.start())..=(at.y + steps).min(*heights.end());
        for (dx, dz) in (-steps..=steps).flat_map(|x| (-steps..=steps).map(move |z| (x, z))) {
            let chunk = ChunkPos::new(at.x.saturating_add(dx), at.z.saturating_add(dz));
            let missing = heights.clone().filter(|&y| {
                let at = chunk.section(y);
                self.sections.iter().all(|(known, _)| *known != at)
            });
            let mut new: Vec<_> = missing.map(SectionContent::keep).collect();
            if new.is_empty() {
                continue;
            }
            if self.biomes {
                for section in &mut new {
                    section.biomes = Some(Section::uniform(BiomeId::KEEP));
                }
            }
            match world.read(chunk, &mut new) {
                // A mask that looks beyond the loaded chunks finds nothing there.
                Err(WorldError::NotLoaded(_)) if (dx, dz) != (0, 0) => continue,
                other => other?,
            }
            let new = new
                .into_iter()
                .map(|section| (chunk.section(section.y), section));
            self.sections.extend(new);
        }
        Ok(())
    }
}

impl OldWorld for Near {
    fn section(&self, at: SectionPos) -> Option<&SectionContent> {
        let (_, section) = self.sections.iter().find(|(known, _)| *known == at)?;
        Some(section)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::state::Fact;
    use crate::common::testing::Rng;
    use crate::sim::{SimClock, SimWorld, landscape, states};

    fn ray(eye: [f64; 3], to: [f64; 3], range: f64) -> Ray {
        let [x, y, z] = [0, 1, 2].map(|axis| to[axis] - eye[axis]);
        let length = (x * x + y * y + z * z).sqrt();
        let direction = [x / length, y / length, z / length];
        let eye = [eye[0], eye[1], eye[2]];
        Ray {
            eye,
            direction,
            range,
        }
    }

    #[test]
    fn a_view_ends_where_a_fine_walk_does() {
        let (mut world, context) = landscape(5);
        let table = &context.states;
        // Few blocks match, so that the views are long.
        let mask = crate::mask::parse("red_wool", &context).unwrap();
        let wool = table.parse("red_wool").unwrap();
        let mut rng = Rng::new(7);
        let mut hits = 0;
        for _ in 0..200 {
            let mut point = |low: f64| [0; 3].map(|_| low + f64::from(rng.below(30_000)) / 1000.0);
            let ray = ray(point(0.0), point(4.0), 40.0);
            let sight = trace(&ray, &*mask, &mut world).unwrap().unwrap();
            // Steps this small miss a block only where the view cuts off a corner of it.
            let block_at = |far: f64| {
                #[allow(clippy::cast_possible_truncation, reason = "small numbers")]
                let block =
                    |axis: usize| ray.direction[axis].mul_add(far, ray.eye[axis]).floor() as i32;
                BlockPos::new(block(0), block(1), block(2))
            };
            let own = block_at(0.0);
            let slow = (0..400_000).find_map(|step| {
                let at = block_at(f64::from(step) / 10_000.0);
                (at != own && world.state(at) == Some(wool)).then_some(at)
            });
            assert_eq!(sight.is_hit.then_some(sight.at), slow, "{ray:?}");
            let (at, before) = (sight.at, sight.before);
            let apart = [at.x - before.x, at.y - before.y, at.z - before.z].map(i32::abs);
            assert_eq!(apart.iter().sum::<i32>(), 1, "{sight:?}");
            hits += u32::from(sight.is_hit);
        }
        assert!(hits > 50);
    }

    #[test]
    fn masks_may_look_around_and_the_own_block_never_counts() {
        let table = states();
        let state = |name| table.parse(name).unwrap();
        let mut world = SimWorld::new(0..=1, state("air"), SimClock::default());
        for x in 0..40 {
            world.set_state(BlockPos::new(x, 5, 0), state("stone"));
        }
        world.set_state(BlockPos::new(31, 6, 0), state("dirt"));
        let context = crate::parse::Context::new(
            std::sync::Arc::new(states()),
            std::sync::Arc::new(crate::common::biome::BiomeTable::new(["minecraft:plains"])),
            crate::common::pos::BlockBox::new(BlockPos::new(0, 0, 0), BlockPos::new(0, 0, 0)),
            0,
        );
        let inside = ray([0.5, 5.5, 0.5], [9.5, 5.5, 0.5], 100.0);
        let mask = crate::mask::parse("stone", &context).unwrap();
        let sight = trace(&inside, &*mask, &mut world).unwrap().unwrap();
        assert_eq!((sight.at, sight.is_hit), (BlockPos::new(1, 5, 0), true));
        let below_dirt = crate::mask::parse("<dirt", &context).unwrap();
        let sight = trace(&inside, &*below_dirt, &mut world).unwrap().unwrap();
        assert_eq!(sight.at, BlockPos::new(31, 5, 0));
        assert!(can_stop_view(below_dirt.reach()));
    }

    #[test]
    fn a_view_without_a_block_ends_at_its_range_or_at_missing_chunks() {
        let table = states();
        let air = table.parse("air").unwrap();
        let existing = crate::mask::States::new(table.all_but(table.with_fact(Fact::Air)), &table);
        let mut world = SimWorld::new(0..=1, air, SimClock::default());
        let east = |y| ray([0.5, y, 0.5], [9.5, y, 0.5], 50.0);
        let end = |at, state| {
            Some(Sight {
                at,
                before: at.offset([-1, 0, 0]),
                state,
                is_hit: false,
            })
        };
        let found = trace(&east(5.5), &existing, &mut world).unwrap();
        assert_eq!(found, end(BlockPos::new(50, 5, 0), Some(air)));
        let found = trace(&east(99.5), &existing, &mut world).unwrap();
        assert_eq!(found, end(BlockPos::new(50, 99, 0), None));
        world.set_loaded(ChunkPos::new(2, 0), false);
        assert_eq!(trace(&east(5.5), &existing, &mut world), Ok(None));
    }
}
