//! What `/primary` and `/secondary` have in common: a brush of its own for each button.

use soulkit::command::caller::Caller;
use soulkit::command::kind::Rest;
use soulkit::command::run::suggest;
use soulkit::command::suggest::Offers;
use soulkit::command::{self, Fault, Kind};
use soulkit::message::Message;

use super::{BRUSHES, Brush, bind_to, held, plugin};
use crate::{Answer, Call, Failure, Hand, Outcome, SoulEdit, tool};

/// A brush with its arguments, as behind `/brush`.
#[derive(Clone, Copy, Debug)]
pub struct BrushLine {
    /// Whether ours are suggested, and not only those of other plugins.
    pub with_ours: bool,
}

/// A brush, and what was typed behind its name.
#[derive(Clone)]
pub struct Typed {
    brush: &'static Brush,
    /// The name that stays with the item.
    name: String,
    line: String,
}

impl std::fmt::Debug for Typed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self { name, line, .. } = self;
        f.debug_tuple("Typed").field(name).field(line).finish()
    }
}

/// The brush with a name, if the caller may use it, and its first name.
fn find(name: &str, caller: &dyn Caller<SoulEdit>) -> Result<(&'static Brush, String), Message> {
    let mut brushes = BRUSHES.iter().copied();
    let ours = brushes.find(|brush| {
        let command = &brush.command;
        command.is_called(name) && caller.may(command.permission)
    });
    if let Some(brush) = ours {
        let name = brush.command.names.first().copied();
        return Ok((brush, name.unwrap_or_default().to_owned()));
    }
    let unknown = || Err(Message::new("brush.side.unknown").arg(name));
    plugin::typed(name, caller).unwrap_or_else(unknown)
}

impl Kind<SoulEdit> for BrushLine {
    type Value = Typed;

    fn parse(&self, text: &str, caller: &dyn Caller<SoulEdit>) -> Result<Typed, Fault> {
        let (name, line) = text.split_once(' ').unwrap_or((text, ""));
        let found = find(name, caller).map_err(|what| Fault::new(0..name.len(), what));
        let (brush, name) = found?;
        Ok(Typed {
            brush,
            name,
            line: line.to_owned(),
        })
    }

    fn suggest(&self, caller: &dyn Caller<SoulEdit>, offers: &mut Offers<'_>) {
        let Some((name, line)) = offers.typed.split_once(' ') else {
            for brush in BRUSHES.iter().filter(|_| self.with_ours) {
                if let Some(name) = brush.command.names.first()
                    && caller.may(brush.command.permission)
                {
                    offers.add(name);
                }
            }
            for (name, _) in plugin::all(caller) {
                offers.add(&name);
            }
            return;
        };
        if let Ok((brush, _)) = find(name, caller) {
            let found = suggest(&brush.command, line, caller);
            offers.from(name.len() + 1 + found.start);
            found.texts.iter().for_each(|text| offers.add(text));
        }
    }

    fn explain(&self) -> Message {
        Message::new("brush.side.kind")
    }

    fn rest(&self) -> Rest {
        Rest::All
    }
}

/// Binds what was typed at the end of a command to the item in a hand, as [`bind_to`] does.
pub fn bind_typed(call: &Call<'_>, hand: Hand, typed: Typed, side: Option<bool>) -> Answer {
    let Typed { brush, name, line } = typed;
    // Where the line begins in what was typed, for the place of a fault.
    let start = call.line.len() - line.len();
    let call = call.running(&brush.command, &line);
    bind_to(&call, (brush, &name), hand, side).map_err(|failure| match failure {
        Failure::Wrong(command::Failure::Typed(mut fault)) => {
            fault.at.start = fault.at.start.saturating_add(start);
            fault.at.end = fault.at.end.saturating_add(start);
            fault.into()
        }
        failure => failure,
    })
}

/// Binds a brush to one button of the item in a hand; without one, the settings of the held brush are about that button
/// from now on.
pub fn bind(call: &Call<'_>, hand: Hand, typed: Option<Typed>, is_secondary: bool) -> Answer {
    if let Some(typed) = typed {
        return bind_typed(call, hand, typed, Some(is_secondary));
    }
    let item = held::item(call, hand)?;
    let text = call.session.change(|session| {
        let binding = session.bindings.get_mut(&item);
        let binding = binding.filter(|bound| tool::named(&bound.brush).is_none());
        let Some(binding) = binding else {
            return "brush.none-held";
        };
        let is_there = if is_secondary {
            binding.secondary.is_some()
        } else {
            !binding.brush.is_empty()
        };
        if !is_there {
            return "brush.side.empty";
        }
        binding.is_secondary_set = is_secondary;
        if is_secondary {
            "brush.secondary.chosen"
        } else {
            "brush.primary.chosen"
        }
    });
    Ok(Outcome::reply(Message::new(text)))
}
