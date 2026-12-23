//! `/tool floodfill`: replaces connected blocks of the same kind.

use std::sync::Arc;

use souledit_core::common::pos::BlockBox;
use souledit_core::common::shape::Ellipsoid;
use souledit_core::common::state::Direction;
use souledit_core::op::{Fill, Flood, Operation, Steps, Through};
use souledit_core::pattern::Pattern;
use soulkit::arguments;
use soulkit::command::Required;
use soulkit::command::kind::SIZE;

use super::{Tool, Use, binds, check_range, edit};
use crate::SoulEdit;
use crate::blocks::BlockPattern;

arguments! {
    struct Input for SoulEdit {
        pattern: Box<dyn Pattern> = Required(BlockPattern),
        range: f64 = Required(SIZE),
    }
}

pub const TOOL: Tool = Tool::new(
    binds(
        &["floodfill", "flood"],
        "souledit.tool.floodfill",
        "tool.floodfill",
        Input::PARAMS,
    )
    .familiar(&["floodfill", "flood"]),
    |given, call| check_range(call, Input::read(given)?.range),
)
.right(Use::Near(|given, call, clicked| {
    let input = Input::read(given)?;
    check_range(call, input.range)?;
    let within = Arc::new(Ellipsoid::new(clicked.at, [input.range; 3]));
    let region = call.region_of(clicked.world.clone(), within)?;
    let shared = Arc::clone(&clicked.context.shared);
    let flood = Flood {
        start: Arc::new(BlockBox::new(clicked.at, clicked.at)),
        within: Arc::clone(&region.shape),
        through: Through::SameKind(Arc::clone(&clicked.context.states)),
        steps: Steps::Sides(&Direction::ALL),
        limit: u64::MAX,
        holds_others: true,
        shared: Arc::clone(&shared),
    };
    let operation = flood.then(move |reached| {
        let fill = Fill {
            shape: Arc::new(reached.blocks?),
            mask: None,
            pattern: input.pattern,
            shared,
        };
        Some(Operation::Block(Box::new(fill)))
    });
    Ok(edit(call, region, operation))
}));
