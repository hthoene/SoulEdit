//! `/tool stacker`: repeats a block away from the clicked side.

use std::sync::Arc;

use souledit_core::common::pos::BlockBox;
use souledit_core::common::state::Direction;
use souledit_core::mask::MaskPlan;
use souledit_core::op::{Fill, Flood, Operation, Steps, Through};
use souledit_core::pattern::Single;
use soulkit::arguments;
use soulkit::command::{Or, Preset};
use soulkit::command::kind::Whole;

use super::{Tool, Use, binds, check_range, edit};
use crate::SoulEdit;
use crate::blocks::BlockMask;
use crate::sizes::within_radius;

arguments! {
    struct Input for SoulEdit {
        range: i32 = Preset(within_radius(Whole(1, 1_000_000)), "10", "tool-stacker-range", "How many blocks /tool stacker sets in a row."),
        mask: MaskPlan = Or(BlockMask, "#air"),
    }
}

const fn only(side: Direction) -> &'static [Direction] {
    match side {
        Direction::Down => &[Direction::Down],
        Direction::Up => &[Direction::Up],
        Direction::North => &[Direction::North],
        Direction::South => &[Direction::South],
        Direction::West => &[Direction::West],
        Direction::East => &[Direction::East],
    }
}

pub const TOOL: Tool = Tool::new(
    binds(
        &["stacker"],
        "souledit.tool.stacker",
        "tool.stacker",
        Input::PARAMS,
    ),
    |given, call| check_range(call, Input::read(given)?.range.into()),
)
.right(Use::Near(|given, call, clicked| {
    let input = Input::read(given)?;
    check_range(call, input.range.into())?;
    let step = clicked.side.offset();
    let first = clicked.at.offset(step);
    let last = first.offset(step.map(|n| n * (input.range - 1)));
    let row = Arc::new(BlockBox::new(first, last));
    let region = call.region_of(clicked.world.clone(), row)?;
    let shared = Arc::clone(&clicked.context.shared);
    let flood = Flood {
        start: Arc::new(BlockBox::new(first, first)),
        within: Arc::clone(&region.shape),
        through: Through::Matching(input.mask.into_mask(&clicked.context.states)),
        steps: Steps::Sides(only(clicked.side)),
        limit: u64::MAX,
        holds_others: true,
        shared: Arc::clone(&shared),
    };
    let pattern = Single(clicked.state);
    let operation = flood.then(move |reached| {
        let fill = Fill {
            shape: Arc::new(reached.blocks?),
            mask: None,
            pattern: Box::new(pattern),
            shared,
        };
        Some(Operation::Block(Box::new(fill)))
    });
    Ok(edit(call, region, operation))
}));
