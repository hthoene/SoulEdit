//! `//set`: puts a pattern on the whole region.

use std::sync::Arc;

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

pub const COMMAND: Command = Command::with(&["/set"], "souledit.region.set", |given, call| {
        let region = call.region()?;
        let fill = Fill {
            shape: region.shape.clone(),
            mask: None,
            pattern: Input::read(given)?.pattern,
            shared: Arc::clone(&call.context()?.shared),
        };
        call.edit(region, Operation::Block(Box::new(fill)))
    })
.text("region.set")
.takes(Input::PARAMS);
