//! `//center`: puts a pattern on the middle of the region.

use std::sync::Arc;

use souledit_core::common::pos::BlockBox;
use souledit_core::op::{Fill, Operation};
use souledit_core::pattern::Pattern;
use soulkit::arguments;
use soulkit::command::Required;

use crate::blocks::BlockPattern;
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        pattern: Box<dyn Pattern> = Required(BlockPattern),
    }
}

/// The blocks in the middle of a box: one along an axis of odd length, two along others.
fn middle(area: &BlockBox) -> BlockBox {
    let half = area.size().map(|size| i32::try_from((size - 1) / 2).unwrap_or(0));
    BlockBox::new(area.min().offset(half), area.max().offset(half.map(|n| -n)))
}

pub const COMMAND: Command = Command::with(
    &["/center", "/middle"],
    "souledit.region.center",
    |given, call| {
        let region = call.region_from(|selected| Arc::new(middle(&selected.bounds())))?;
        let fill = Fill {
            shape: region.shape.clone(),
            mask: None,
            pattern: Input::read(given)?.pattern,
            shared: Arc::clone(&call.context()?.shared),
        };
        call.edit(region, Operation::Block(Box::new(fill)))
    },
)
.text("region.center")
.takes(Input::PARAMS);
