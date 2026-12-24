//! The item in a hand and its brush.

use std::sync::Arc;

use souledit_core::op::Builds;
use soulkit::command;
use soulkit::command::args::Role;
use soulkit::message::Message;

use crate::full_copy::names_builds;
use crate::session::{Binding, Grip, Loaded, Session};
use crate::{Answer, Call, Failure, Hand, Outcome, Registry, tool};

use super::loading::{Goal, Loading, Needs};
use super::{capture, names_buffer, names_clipboard, try_out};

/// The item in a hand.
pub fn item(call: &Call<'_>, hand: Hand) -> Result<String, Message> {
    call.host.held(hand).ok_or_else(|| {
        Message::new(match hand {
            Hand::Main => "brush.empty-hand",
            Hand::Off => "brush.empty-off-hand",
        })
    })
}

/// Whether an item is one of the wands and works as one.
fn is_wand(call: &Call<'_>, item: &str) -> bool {
    let wands = &call.settings.wand;
    let off = |session: &Session| (session.selections.wand_off, session.navigation_off);
    let (wand_off, navigation_off) = call.session.with(off);
    (item == wands.item && !wand_off) || (item == wands.navigation_item && !navigation_off)
}

/// The item in a hand if a brush or tool can be bound to it.
pub fn free(call: &Call<'_>, hand: Hand) -> Result<String, Message> {
    let item = item(call, hand)?;
    if is_wand(call, &item) {
        return Err(Message::new("brush.wand").arg(item));
    }
    if !call.settings.brush.allow_blocks && call.host.ids(Registry::Blocks).contains(&item) {
        return Err(Message::new("brush.is-block"));
    }
    Ok(item)
}

/// Changes the brush in a hand if it still works then, and says so.
pub fn change(
    call: &Call<'_>,
    hand: Hand,
    done: Message,
    change: impl FnOnce(&mut Binding) -> Result<(), Message>,
) -> Answer {
    change_with(call, hand, |binding| change(binding).map(|()| done))
}

/// The same for a change that knows only then what to say.
pub fn change_with(
    call: &Call<'_>,
    hand: Hand,
    change: impl FnOnce(&mut Binding) -> Result<Message, Message>,
) -> Answer {
    let item = item(call, hand)?;
    let bound = call
        .session
        .with(|session| session.bindings.get(&item).cloned());
    // A tool has none of these settings.
    let bound = bound.filter(|bound| tool::named(&bound.brush).is_none());
    let mut whole = bound.ok_or_else(|| Message::new("brush.none-held"))?;
    let before = whole.clone();
    let side = whole.is_secondary_set;
    let binding = whole.side_mut(side);
    if binding.brush.is_empty() {
        return Err(Message::new("brush.none-held").into());
    }
    let done = change(binding)?;
    // The fault is at a place in the line of the brush, not in what was typed now.
    try_out(call, binding).map_err(|failure| match failure {
        Failure::Wrong(command::Failure::Typed(fault)) => fault.what.into(),
        failure => failure,
    })?;
    let builds = call.take_missing();
    if builds.is_empty() {
        call.session
            .change(|session| session.bindings.insert(item, whole));
        return Ok(Outcome::reply(done));
    }
    let mark = Arc::new(());
    let needs = Needs {
        builds,
        kept: binding.loaded.replace(Loaded::Pending(Arc::clone(&mark))),
        own: None,
    };
    let grip = Grip {
        item: item.clone(),
        is_secondary: side && whole.secondary.is_some(),
    };
    let goal = Goal::Brush(Some(Box::new(before)));
    let task = Loading::new(call, needs, (grip, mark), (goal, done))?;
    call.session
        .change(|session| session.bindings.insert(item, whole));
    Ok(Outcome::now(task))
}

/// Changes an argument of the brush in a hand. `missing` is told if it has none like that.
pub fn change_argument(
    call: &Call<'_>,
    hand: Hand,
    (name, value): (&str, &str),
    done: Message,
    missing: &'static str,
) -> Answer {
    change(call, hand, done, |binding| {
        let missing = || Message::new(missing).arg(binding.brush.clone());
        let brush = super::find(&binding.brush, call.state).ok_or_else(missing)?;
        let params = brush.command.params;
        let changed = command::args::with_value(params, &binding.line, (name, value), call.host);
        binding.line = changed.ok_or_else(missing)?;
        // What a text refers to counts from the moment the text is given.
        let now = capture(call, value)?;
        let mut captured = call.captured(binding.captured.as_ref(), &binding.line)?;
        captured.blocks.renew(value, &now.blocks, &binding.line);
        let names_any = |text| names_clipboard(text) || names_builds(text);
        if names_any(value) {
            captured.clipboard = now.clipboard;
        } else if !names_any(&binding.line) {
            captured.clipboard = None;
        }
        if names_builds(value) {
            binding.clipboards = call.clipboards();
        }
        binding.builds = Builds::default();
        binding.captured = Some(captured);
        if names_buffer(value) {
            binding.marks = Arc::default();
        }
        Ok(())
    })
}

/// The value of an argument of a brush, as typed or as it is by itself. `None` if it has none like
/// that.
pub fn argument(call: &Call<'_>, binding: &Binding, name: &str) -> Option<String> {
    /// What no argument contains.
    const MARK: &str = "\u{1}";
    let params = super::find(&binding.brush, call.state)?.command.params;
    let line = binding.line.as_str();
    let marked = command::args::with_value(params, line, (name, MARK), call.host)?;
    let (before, behind) = marked.split_once(MARK)?;
    let typed = line.strip_prefix(before);
    let typed = typed.and_then(|line| line.strip_suffix(behind));
    if let Some(typed) = typed.filter(|typed| !typed.is_empty()) {
        return Some(typed.to_owned());
    }
    let mut params = params.iter().filter(|param| param.name == name);
    match params.next()?.shape.role() {
        Role::Default(value) => Some(value.to_owned()),
        _ => None,
    }
}
