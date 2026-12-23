//! The item in the hand and its brush.

use std::sync::Arc;

use soulkit::command;
use soulkit::message::Message;

use crate::session::{Binding, Session};
use crate::{Answer, Call, Failure, Outcome, Registry, tool};

use super::{capture, names_buffer, names_clipboard, try_out};

/// The item in the hand.
pub fn item(call: &Call<'_>) -> Result<String, Message> {
    let held = call.host.held();
    held.ok_or_else(|| Message::new("brush.empty-hand"))
}

/// Whether an item is one of the wands and works as one.
fn is_wand(call: &Call<'_>, item: &str) -> bool {
    let wands = &call.settings.wand;
    let off = |session: &Session| (session.selections.wand_off, session.navigation_off);
    let (wand_off, navigation_off) = call.session.with(off);
    (item == wands.item && !wand_off) || (item == wands.navigation_item && !navigation_off)
}

/// The item in the hand if a brush or tool can be bound to it.
pub fn free(call: &Call<'_>) -> Result<String, Message> {
    let item = item(call)?;
    if is_wand(call, &item) {
        return Err(Message::new("brush.wand").arg(item));
    }
    if !call.settings.brush.allow_blocks && call.host.ids(Registry::Blocks).contains(&item) {
        return Err(Message::new("brush.is-block"));
    }
    Ok(item)
}

/// Changes the brush in the hand if it still works then, and says so.
pub fn change(
    call: &Call<'_>,
    done: Message,
    change: impl FnOnce(&mut Binding) -> Result<(), Message>,
) -> Answer {
    let item = item(call)?;
    let bound = call
        .session
        .with(|session| session.bindings.get(&item).cloned());
    // A tool has none of these settings.
    let bound = bound.filter(|bound| tool::named(&bound.brush).is_none());
    let mut binding = bound.ok_or_else(|| Message::new("brush.none-held"))?;
    change(&mut binding)?;
    // The fault is at a place in the line of the brush, not in what was typed now.
    try_out(call, &binding).map_err(|failure| match failure {
        Failure::Wrong(command::Failure::Typed(fault)) => fault.what.into(),
        failure => failure,
    })?;
    call.session
        .change(|session| session.bindings.insert(item, binding));
    Ok(Outcome::reply(done))
}

/// Changes an argument of the brush in the hand. `missing` is told if it has none like that.
pub fn change_argument(
    call: &Call<'_>,
    (name, value): (&str, &str),
    done: Message,
    missing: &'static str,
) -> Answer {
    change(call, done, |binding| {
        let missing = || Message::new(missing).arg(binding.brush.clone());
        let brush = super::named(&binding.brush).ok_or_else(missing)?;
        let params = brush.command.params;
        let changed = command::args::with_value(params, &binding.line, (name, value), call.host);
        binding.line = changed.ok_or_else(missing)?;
        // What a text refers to counts from the moment the text is given.
        let now = capture(call, value)?;
        let mut captured = call.captured(binding.captured.as_ref(), &binding.line)?;
        captured.blocks.renew(value, &now.blocks, &binding.line);
        if names_clipboard(value) {
            captured.clipboard = now.clipboard;
        } else if !names_clipboard(&binding.line) {
            captured.clipboard = None;
        }
        binding.captured = Some(captured);
        if names_buffer(value) {
            binding.marks = Arc::default();
        }
        Ok(())
    })
}
