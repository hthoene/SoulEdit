//! `/scroll clipboard`: the mouse wheel chooses which schematic a brush pastes.

use std::sync::Arc;

use souledit_core::common::state::Direction;
use soulkit::message::Message;

use super::loading::{Goal, Loading, Needs, Wanted};
use super::scrolling::next;
use super::{Target, held, named};
use crate::session::{Binding, Grip, Loaded, Scroll};
use crate::web::Origin;
use crate::{Answer, Call, Hand, Outcome, tool};

/// Lets the wheel go through a schematic, or those of a folder, for the brush in a hand.
pub fn begin(call: &Call<'_>, hand: Hand, name: Origin) -> Answer {
    let item = held::item(call, hand)?;
    let (is_secondary, brush) = call
        .session
        .with(|session| {
            let whole = session.bindings.get(&item)?;
            let is_secondary = whole.is_secondary_set && whole.secondary.is_some();
            Some((is_secondary, whole.side(is_secondary).clone()))
        })
        .filter(|(_, brush)| !brush.brush.is_empty() && tool::named(&brush.brush).is_none())
        .ok_or_else(|| Message::new("brush.none-held"))?;
    if named(&brush.brush).is_none_or(|brush| brush.chooses.is_none()) {
        return Err(Message::new("brush.scroll.no-schematic")
            .arg(brush.brush)
            .into());
    }
    let scroll = Scroll::Clipboard {
        from: name.text(),
        now: None,
    };
    let grip = Grip { item, is_secondary };
    read(
        call,
        (name, &grip),
        (brush.scroll, scroll),
        Message::new("brush.scroll.clipboard"),
    )
}

/// Begins to read the schematics.
fn read(
    call: &Call<'_>,
    (name, grip): (Origin, &Grip),
    (before, scroll): (Scroll, Scroll),
    done: Message,
) -> Answer {
    let mark = Arc::new(());
    let own = (grip.clone(), Arc::clone(&mark));
    let goal = Goal::Choices {
        before,
        facing: Target::facing(call),
    };
    let needs = Needs {
        own: Some(Wanted::Schematics(name)),
        ..Needs::default()
    };
    let task = Loading::new(call, needs, own, (goal, done))?;
    call.session.change(|session| {
        if let Some(brush) = session.brush_mut(grip) {
            brush.scroll = scroll;
            brush.choices = Some(Loaded::Pending(mark));
        }
    });
    Ok(Outcome::now(task))
}

/// Whether the schematic that was chosen last is not there, such as after a restart of the server.
pub fn is_missing(binding: &Binding) -> bool {
    matches!(binding.scroll, Scroll::Clipboard { now: Some(_), .. })
        && !matches!(binding.choices, Some(Loaded::Schematics(_)))
}

/// Reads the schematics again.
pub fn again(call: &Call<'_>, binding: &Binding, grip: &Grip) -> Answer {
    let Scroll::Clipboard { from, .. } = &binding.scroll else {
        return Ok(Outcome::nothing());
    };
    if binding.choices.is_some() {
        return Ok(Outcome::Hint(Message::new("brush.loading")));
    }
    let scroll = binding.scroll.clone();
    let name = Origin::parse(from)?;
    let done = Message::new("brush.loaded");
    read(call, (name, grip), (scroll.clone(), scroll), done)
}

/// Lets the brush paste one of its schematics and answers its name.
fn choose(binding: &mut Binding, index: usize, facing: Direction) -> Option<String> {
    let Some(Loaded::Schematics(all)) = &binding.choices else {
        return None;
    };
    let (name, held) = all.get(index)?.clone();
    named(&binding.brush)?.chooses?(binding, held, facing);
    if let Scroll::Clipboard { now, .. } = &mut binding.scroll {
        *now = Some(name.clone());
    }
    Some(name)
}

/// The place of the schematic that was chosen last.
fn chosen(binding: &Binding) -> Option<usize> {
    let (Scroll::Clipboard { now, .. }, Some(Loaded::Schematics(all))) =
        (&binding.scroll, &binding.choices)
    else {
        return None;
    };
    let now = now.as_ref()?;
    all.iter().position(|(name, _)| name == now)
}

/// The schematics were read: the brush pastes the one that was chosen last. If its file is gone, it
/// pastes the first one, and the answer says so.
pub fn take_up(binding: &mut Binding, facing: Direction) -> Option<Message> {
    let Scroll::Clipboard { now: Some(now), .. } = &binding.scroll else {
        return None;
    };
    let gone = Message::new("brush.scroll.gone").arg(now.clone());
    let place = chosen(binding);
    let name = choose(binding, place.unwrap_or(0), facing)?;
    place.is_none().then(|| gone.arg(name))
}

/// Turns the wheel by one step.
pub fn turn(call: &Call<'_>, binding: &Binding, grip: &Grip, forward: bool) -> Answer {
    let Some(Loaded::Schematics(all)) = &binding.choices else {
        return again(call, binding, grip);
    };
    let Some(index) = next(all.len(), chosen(binding), forward) else {
        return Ok(Outcome::nothing());
    };
    let facing = Target::facing(call);
    let name = call.session.change(|session| {
        let brush = session.brush_mut(grip)?;
        choose(brush, index, facing)
    });
    Ok(name.map_or_else(Outcome::nothing, |name| {
        Outcome::reply(Message::new("brush.scroll.schematic").arg(name))
    }))
}
