//! `//set`: puts a pattern on the whole region.

use std::sync::Arc;

use souledit_core::op::{Fill, Operation};
use souledit_core::pattern::Pattern;

use crate::common::args::{Required, arguments};
use crate::blocks::BlockPattern;
use crate::{Command, SenderKind};

arguments! {
    struct Input {
        pattern: Box<dyn Pattern> = Required(BlockPattern),
    }
}

pub const COMMAND: Command = Command {
    group: None,
    names: &["/set"],
    familiar: &[],
    permission: "souledit.region.set",
    sender: SenderKind::Any,
    text: "region.set",
    params: Input::PARAMS,
    run: |given, call| {
        let region = call.region()?;
        let fill = Fill {
            shape: region.shape.clone(),
            mask: None,
            pattern: Input::read(given)?.pattern,
            shared: Arc::clone(&call.context()?.shared),
        };
        call.edit(region, Operation::Block(Box::new(fill)))
    },
};
