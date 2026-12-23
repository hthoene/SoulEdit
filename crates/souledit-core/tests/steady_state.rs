//! After the first sections, patterns and masks allocate nothing: every buffer is reused.

use souledit_core::common::pos::{BlockBox, BlockPos, SectionPos};
use souledit_core::common::section::{BlockSet, SectionContent};
use souledit_core::sim::landscape;
use souledit_core::{mask, pattern};
use std::sync::Arc;

#[global_allocator]
static ALLOC: alloc_counter::Counting = alloc_counter::Counting;

#[test]
fn sections_need_no_memory_once_the_buffers_exist() {
    let (world, mut context) = landscape(1);
    let all = BlockBox::new(BlockPos::new(0, 0, 0), BlockPos::new(20, 20, 20));
    context.captured.selection = Some(Arc::new(all));
    let mut new = SectionContent::keep(0);
    let at = SectionPos::new(0, 1, 0);
    for (pattern, mask) in [
        ("stone", "stone,dirt"),
        ("70%stone,20%dirt,10%#existing", "!stone >#air"),
        ("##*stairs,chest{a:1},$desert", "#surface"),
        ("^##stairs[half=top]", "~[stone,dirt][2][4]"),
        (
            "#offset[1][-20][3][#existing]",
            "#offset[1][-20][3][#solid]",
        ),
        ("#spread[9][2][9][#existing]", "%50 $plains"),
        (
            "=data=y%2;x>3?1:35",
            "=a=x*z;a+sin(y)<9&&query(x,y-1,z,1,0)",
        ),
        (
            "#mask[~stone][#linear[stone,dirt]][#l3d[stone,sand]]",
            "#region,|water",
        ),
    ] {
        let parsed = pattern::parse(pattern, &context).unwrap();
        let condition = mask::parse(mask, &context).unwrap();
        let mut section = || {
            new.reset(1);
            let mut set = BlockSet::FULL;
            condition.retain(at, &world, &mut set);
            parsed.fill(at, &world, &set, &mut new);
        };
        section();
        section();
        let ((), usage) = alloc_counter::measure(section);
        assert_eq!(usage.allocations, 0, "{pattern} where {mask}");
    }
}
