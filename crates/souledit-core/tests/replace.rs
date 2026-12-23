//! The seams together: an operation made of shape, mask and pattern goes through a simulated
//! world. In the steady state this allocates nothing per section.

use souledit_core::common::pos::{BlockBox, BlockPos, SectionPos};
use souledit_core::common::section::{BlockSet, SectionContent, SectionPool};
use souledit_core::common::shape::Shape;
use souledit_core::common::state::{StateId, StateSet};
use souledit_core::mask::Mask;
use souledit_core::op::{BlockOperation, Reach};
use souledit_core::pattern::Pattern;
use souledit_core::sim::{SimClock, SimWorld, states};
use souledit_core::world::{OldWorld, WorldAccess};

#[global_allocator]
static ALLOC: alloc_counter::Counting = alloc_counter::Counting;

#[derive(Debug)]
struct Below(StateSet);

/// Blocks with one of the states directly above them.
impl Mask for Below {
    fn reach(&self) -> Reach {
        Reach::blocks(1)
    }

    fn retain(&self, at: SectionPos, old: &dyn OldWorld, set: &mut BlockSet) {
        let mut found = BlockSet::EMPTY;
        for up in 0..=1 {
            if let Some(content) = old.section(SectionPos { y: at.y + up, ..at }) {
                found.unite_moved(&content.blocks.matching(&self.0), [0, up * 16 - 1, 0]);
            }
        }
        set.intersect(&found);
    }
}

#[derive(Debug)]
struct Single(StateId);

impl Pattern for Single {
    fn reach(&self) -> Reach {
        Reach::NONE
    }

    fn fill(&self, _: SectionPos, _: &dyn OldWorld, set: &BlockSet, new: &mut SectionContent) {
        new.blocks.fill_set(set, self.0);
    }
}

#[derive(Debug)]
struct Set {
    shape: Box<dyn Shape>,
    mask: Box<dyn Mask>,
    pattern: Box<dyn Pattern>,
}

impl BlockOperation for Set {
    fn bounds(&self) -> BlockBox {
        self.shape.bounds()
    }

    fn reach(&self) -> Reach {
        self.mask.reach().and(self.pattern.reach())
    }

    fn compute(&self, at: SectionPos, old: &dyn OldWorld, new: &mut SectionContent) {
        let mut set = self.shape.blocks_in(at);
        self.mask.retain(at, old, &mut set);
        self.pattern.fill(at, old, &set, new);
    }
}

/// Runs the operation over its bounds and answers the number of changed blocks.
#[allow(clippy::unwrap_used, reason = "a failure fails the test")]
fn run(
    op: &dyn BlockOperation,
    world: &mut SimWorld,
    old: &SimWorld,
    pool: &mut SectionPool,
) -> u32 {
    let mut changed = 0;
    for chunk in op.bounds().chunks() {
        for y in op.bounds().section_heights() {
            let at = chunk.section(y);
            let mut new = pool.take(y);
            op.compute(at, old, &mut new);
            if let Some(content) = old.section(at) {
                changed += new.blocks.keep_unchanged(&content.blocks).count();
            }
            world.write(chunk, std::slice::from_ref(&new)).unwrap();
            pool.give(new);
        }
    }
    changed
}

#[test]
fn an_operation_reads_across_borders_and_allocates_nothing_after_the_first_run() {
    let table = states();
    let [air, stone, dirt, sand] =
        ["air", "stone", "dirt", "sand"].map(|name| table.parse(name).unwrap());
    let mut world = SimWorld::new(-1..=2, air, SimClock::default());
    let area = BlockBox::new(BlockPos::new(-5, -4, 3), BlockPos::new(20, 30, 18));
    // Stone up to height 15, so that the surface lies on a section border.
    for x in -5..=20 {
        for z in 3..=18 {
            for y in -4..=15 {
                world.set_state(BlockPos::new(x, y, z), if y == 7 { sand } else { stone });
            }
        }
    }
    let op = |shape, above, to| Set {
        shape: Box::new(shape),
        mask: Box::new(Below([above].into_iter().collect())),
        pattern: Box::new(Single(to)),
    };
    let mut pool = SectionPool::new(4);
    let mut old = world.clone();
    let surface = BlockBox::new(area.min(), BlockPos::new(20, 15, 18));
    let columns = 26 * 16;
    assert_eq!(
        run(&op(surface, air, dirt), &mut world, &old, &mut pool),
        columns
    );
    for y in [-4, 6, 14, 15, 16] {
        let expected = match y {
            15 => dirt,
            16 => air,
            _ => stone,
        };
        assert_eq!(
            world.state(BlockPos::new(20, y, 3)),
            Some(expected),
            "height {y}"
        );
    }

    old.clone_from(&world);
    run(&op(surface, sand, dirt), &mut world, &old, &mut pool);
    old.clone_from(&world);
    let again = op(surface, sand, stone);
    let (changed, usage) = alloc_counter::measure(|| run(&again, &mut world, &old, &mut pool));
    assert_eq!((changed, usage.allocations), (columns, 0));
}
