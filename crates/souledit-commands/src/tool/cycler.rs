//! `/tool cycler`: goes through the states of a block.

use std::sync::Arc;

use souledit_core::common::pos::BlockBox;
use souledit_core::common::state::{Block, Property};
use souledit_core::op::{Fill, Operation};
use souledit_core::pattern;
use soulkit::message::{Message, Tone};

use super::{Clicked, Tool, Use, binds, edit, remember};
use crate::{Call, Outcome, Tell};

/// Lets a player work on blocks that the settings leave out.
const ANY: &str = "souledit.tool.cycler.any";

/// The clicked block and the number of its chosen property.
fn chosen<'a>(
    call: &Call<'_>,
    clicked: &Clicked<'a>,
) -> Result<(&'a Block, Option<usize>), Message> {
    let block = clicked.context.states.block_of(clicked.state);
    let block = block.ok_or_else(|| Message::new("common.starting"))?;
    let allowed = &call.settings.tools.cycler_blocks;
    let is_allowed = allowed.is_empty() || allowed.iter().any(|name| name == block.name());
    if !is_allowed && !call.host.may(ANY) {
        return Err(Message::new("tool.cycler.not-this").arg(block.name()));
    }
    if block.properties().is_empty() {
        return Err(Message::new("tool.cycler.no-states").arg(block.name()));
    }
    let name = clicked.binding.property.as_deref();
    let mut properties = block.properties().iter();
    let chosen = properties.position(|property| Some(property.name()) == name);
    Ok((block, chosen))
}

fn shown(property: &Property, value: &str) -> Message {
    Message::new("tool.cycler.state")
        .arg(property.name())
        .arg(value)
}

pub const TOOL: Tool = Tool::new(
    binds(
        &["cycler"],
        "souledit.tool.cycler",
        "tool.cycler",
        &[],
    )
    .familiar(&["cycler"]),
    |_, _| Ok(()),
)
.right(Use::Near(|_, call, clicked| {
    let (block, chosen) = chosen(call, clicked)?;
    let Some(property) = block.properties().get(chosen.unwrap_or(0)) else {
        return Ok(Outcome::nothing());
    };
    let now = block.value(clicked.state, property);
    let mut later = property.values().skip_while(|&value| Some(value) != now);
    let next = later.nth(1).or_else(|| property.values().next());
    let next = next.unwrap_or_default();
    // This pattern keeps the other states and what is in a chest.
    let change = format!("^[{}={next}]", property.name());
    let change = pattern::parse(&change, clicked.context).map_err(|e| Message::from(e.kind.text()))?;
    let at = Arc::new(BlockBox::new(clicked.at, clicked.at));
    let region = call.region_of(clicked.world.clone(), at)?;
    let fill = Fill {
        shape: Arc::clone(&region.shape),
        mask: None,
        pattern: change,
        shared: Arc::clone(&clicked.context.shared),
    };
    let told = shown(property, next);
    let mut outcome = edit(call, region, Operation::Block(Box::new(fill)));
    if let Outcome::Edit(edit) = &mut outcome {
        edit.tell = Some(Tell::new(|_| vec![told]));
    }
    Ok(outcome)
}))
.left(Use::Near(|_, call, clicked| {
    let (block, chosen) = chosen(call, clicked)?;
    let next = chosen.map_or(0, |chosen| (chosen + 1) % block.properties().len());
    let Some(property) = block.properties().get(next) else {
        return Ok(Outcome::nothing());
    };
    remember(call, clicked, |binding| {
        binding.property = Some(property.name().to_owned());
    });
    let value = block.value(clicked.state, property).unwrap_or_default();
    Ok(Outcome::Hint(shown(property, value).tone(Tone::Accent)))
}));
