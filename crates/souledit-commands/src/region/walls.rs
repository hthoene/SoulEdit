//! `//walls`: puts a pattern on the sides of the region.

use std::sync::Arc;

use souledit_core::common::shape::Shell;
use souledit_core::op::{Fill, Operation};
use souledit_core::pattern::Pattern;

use crate::Command;
use crate::blocks::BlockPattern;
use crate::common::args::{Required, arguments};

arguments! {
    struct Input {
        pattern: Box<dyn Pattern> = Required(BlockPattern),
    }
}

pub const COMMAND: Command = Command::new(&["/walls"], "souledit.region.walls", |given, call| {
    let region = call.region_from(|selected| Arc::new(Shell::open(selected)))?;
    let fill = Fill {
        shape: region.shape.clone(),
        mask: None,
        pattern: Input::read(given)?.pattern,
        shared: Arc::clone(&call.context()?.shared),
    };
    call.edit(region, Operation::Block(Box::new(fill)))
})
.text("region.walls")
.takes(Input::PARAMS);
