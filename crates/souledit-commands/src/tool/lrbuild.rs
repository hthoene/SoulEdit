//! `/tool lrbuild`: builds and removes blocks from afar, one kind with each button.

use std::sync::Arc;

use souledit_core::common::pos::BlockBox;
use souledit_core::common::state::Fact;
use souledit_core::op::{Fill, Operation};
use souledit_core::pattern::Pattern;
use soulkit::arguments;
use soulkit::command::{Kind, Required};
use soulkit::command::caller::WithOwn;

use super::{Clicked, Tool, Use, binds, edit};
use crate::blocks::{BlockPattern, Later};
use crate::{Answer, Call, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        left: String = Required(Later(BlockPattern)),
        right: String = Required(Later(BlockPattern)),
    }
}

/// Puts a pattern on the clicked side, or removes the block if the pattern is air.
fn build(call: &Call<'_>, clicked: &Clicked<'_>, pattern: &str) -> Answer {
    let states = &clicked.context.states;
    let is_air = |state| states.with_fact(Fact::Air).contains(state);
    let removes = states.parse(pattern).is_ok_and(is_air);
    let at = if removes {
        clicked.at
    } else {
        clicked.at.offset(clicked.side.offset())
    };
    let mut context = clicked.context.clone();
    context.area = BlockBox::new(at, at);
    let shared = Arc::clone(&context.shared);
    let caller = WithOwn {
        caller: call.host,
        own: call.host.own().within(context),
    };
    let pattern: Box<dyn Pattern> = Kind::parse(&BlockPattern, pattern, &caller)?;
    let region = call.region_of(clicked.world.clone(), Arc::new(BlockBox::new(at, at)))?;
    let fill = Fill {
        shape: Arc::clone(&region.shape),
        mask: None,
        pattern,
        shared,
    };
    Ok(edit(call, region, Operation::Block(Box::new(fill))))
}

pub const TOOL: Tool = Tool::new(
    binds(
        &["lrbuild"],
        "souledit.tool.lrbuild",
        "tool.lrbuild",
        Input::PARAMS,
    )
    .familiar(&["lrbuild"]),
    |given, _| {
        Input::read(given)?;
        Ok(())
    },
)
.right(Use::Far(|given, call, clicked| {
    build(call, clicked, &Input::read(given)?.right)
}))
.left(Use::Far(|given, call, clicked| {
    build(call, clicked, &Input::read(given)?.left)
}));
