//! Shapes answer for a section without allocating.

use souledit_core::common::pos::{BlockBox, BlockPos, SectionPos};
use souledit_core::common::section::BlockSet;
use souledit_core::common::shape::{Cylinder, Ellipsoid, FoundBlocks, Hull, Polygon, Shape};

#[global_allocator]
static ALLOC: alloc_counter::Counting = alloc_counter::Counting;

#[test]
fn sections_of_shapes_need_no_memory() {
    let area = BlockBox::new(BlockPos::new(-20, -20, -20), BlockPos::new(20, 20, 20));
    let corners = [[-20, -20], [20, -9], [3, 20]];
    let points = [(-20, -20, -20), (20, -3, 4), (3, 20, 7), (-9, 4, 20)]
        .map(|(x, y, z)| BlockPos::new(x, y, z));
    let some = BlockSet::from_box(SectionPos::new(0, 0, 0), &area.grown(0));
    let shapes: [Box<dyn Shape>; 6] = [
        Box::new(area),
        Box::new(Ellipsoid::inside(&area)),
        Box::new(Cylinder::inside(&area)),
        Box::new(Polygon::new(&corners, [-20, 20]).unwrap()),
        Box::new(Hull::new(&points).unwrap()),
        Box::new(FoundBlocks::new([(SectionPos::new(0, 0, 0), some)]).unwrap()),
    ];
    for shape in shapes {
        let (blocks, usage) = alloc_counter::measure(|| {
            let blocks = |x| shape.blocks_in(SectionPos::new(x, 0, 0)).count();
            (-2..3).map(blocks).sum::<u32>()
        });
        assert!(blocks > 0);
        assert_eq!(usage.allocations, 0, "{shape:?}");
    }
}
