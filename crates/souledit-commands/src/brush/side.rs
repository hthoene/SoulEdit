//! What `/primary` and `/secondary` have in common: a brush of its own for each button.

use soulkit::command::caller::Caller;
use soulkit::command::kind::Rest;
use soulkit::command::run::suggest;
use soulkit::command::suggest::Offers;
use soulkit::command::{self, Fault, Kind};
use soulkit::message::Message;

use super::{BRUSHES, bind_to, held};
use crate::{Answer, Call, Command, Failure, Hand, Outcome, SoulEdit, tool};

/// A brush with its arguments, as behind `/brush`.
#[derive(Clone, Copy, Debug)]
pub struct BrushLine;

/// The command of a brush, and what was typed behind its name.
#[derive(Clone, Debug)]
pub struct Typed {
    command: &'static Command,
    line: String,
}

/// The command of the brush with a name, if the caller may use it.
fn find(name: &str, caller: &dyn Caller<SoulEdit>) -> Option<&'static Command> {
    let mut commands = BRUSHES.iter().map(|brush| &brush.command);
    commands.find(|command| command.is_called(name) && caller.may(command.permission))
}

impl Kind<SoulEdit> for BrushLine {
    type Value = Typed;

    fn parse(&self, text: &str, caller: &dyn Caller<SoulEdit>) -> Result<Typed, Fault> {
        let (name, line) = text.split_once(' ').unwrap_or((text, ""));
        let command = find(name, caller).ok_or_else(|| {
            let what = Message::new("brush.side.unknown").arg(name);
            Fault::new(0..name.len(), what)
        })?;
        Ok(Typed {
            command,
            line: line.to_owned(),
        })
    }

    fn suggest(&self, caller: &dyn Caller<SoulEdit>, offers: &mut Offers<'_>) {
        let Some((name, line)) = offers.typed.split_once(' ') else {
            for brush in BRUSHES {
                if let Some(name) = brush.command.names.first()
                    && caller.may(brush.command.permission)
                {
                    offers.add(name);
                }
            }
            return;
        };
        if let Some(command) = find(name, caller) {
            let found = suggest(command, line, caller);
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

/// Binds a brush to one button of the item in a hand; without one, the settings of the held brush are about that button
/// from now on.
pub fn bind(call: &Call<'_>, hand: Hand, typed: Option<Typed>, is_secondary: bool) -> Answer {
    if let Some(Typed { command, line }) = typed {
        // Where the line begins in what was typed, for the place of a fault.
        let start = call.line.len() - line.len();
        let call = call.running(command, &line);
        return bind_to(&call, hand, Some(is_secondary)).map_err(|failure| match failure {
            Failure::Wrong(command::Failure::Typed(mut fault)) => {
                fault.at.start = fault.at.start.saturating_add(start);
                fault.at.end = fault.at.end.saturating_add(start);
                fault.into()
            }
            failure => failure,
        });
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
