//! `/tool repl`: replaces single blocks.

use std::sync::Arc;

use souledit_core::common::pos::BlockBox;
use souledit_core::op::{Fill, Operation};
use souledit_core::pattern::Pattern;
use soulkit::arguments;
use soulkit::command::Required;
use soulkit::message::Message;

use super::{Tool, Use, binds, edit, remember};
use crate::blocks::BlockPattern;
use crate::{Outcome, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        pattern: Box<dyn Pattern> = Required(BlockPattern),
    }
}

pub const TOOL: Tool = Tool::new(
    binds(
        &["repl"],
        "souledit.tool.repl",
        "tool.repl",
        Input::PARAMS,
    )
    .familiar(&["repl"]),
    |given, _| {
        Input::read(given)?;
        Ok(())
    },
)
.right(Use::Near(|given, call, clicked| {
    let pattern = Input::read(given)?.pattern;
    let block = Arc::new(BlockBox::new(clicked.at, clicked.at));
    let region = call.region_of(clicked.world.clone(), block)?;
    let fill = Fill {
        shape: Arc::clone(&region.shape),
        mask: None,
        pattern,
        shared: Arc::clone(&clicked.context.shared),
    };
    Ok(edit(call, region, Operation::Block(Box::new(fill))))
}))
.left(Use::Near(|_, call, clicked| {
    let block = clicked.context.states.text(clicked.state).to_string();
    let told = Message::new("tool.repl.takes").arg(block.clone());
    remember(call, clicked, |binding| {
        binding.line = block;
        // A single block refers to nothing.
        binding.captured = None;
    });
    Ok(Outcome::Hint(told))
}));
