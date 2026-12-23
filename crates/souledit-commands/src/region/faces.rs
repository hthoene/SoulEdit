//! `//faces`: puts a pattern on the six sides of the box around the region.

use std::sync::Arc;

use souledit_core::common::shape::Shell;
use souledit_core::op::{Fill, Operation};
use souledit_core::pattern::Pattern;
use soulkit::arguments;
use soulkit::command::Required;

use crate::{Command, SoulEdit};
use crate::blocks::BlockPattern;

arguments! {
    struct Input for SoulEdit {
        pattern: Box<dyn Pattern> = Required(BlockPattern),
    }
}

pub const COMMAND: Command = Command::with(
    &["/faces", "/outline"],
    "souledit.region.faces",
    |given, call| {
        let around = |bounds| Arc::new(Shell::closed(Arc::new(bounds)));
        let region = call.region_from(|selected| around(selected.bounds()))?;
        let fill = Fill {
            shape: region.shape.clone(),
            mask: None,
            pattern: Input::read(given)?.pattern,
            shared: Arc::clone(&call.context()?.shared),
        };
        call.edit(region, Operation::Block(Box::new(fill)))
    },
)
.text("region.faces")
.takes(Input::PARAMS);
