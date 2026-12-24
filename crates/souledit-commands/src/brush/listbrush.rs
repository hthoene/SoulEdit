//! `//listbrush`: shows the saved brushes.

use soulkit::arguments;
use soulkit::command::kind::{PAGE, Word};
use soulkit::command::page::page;
use soulkit::command::{Optional, Setting};
use soulkit::message::{Click, Message, Tone};

use super::preset::PERMISSION;
use crate::schematic::quoted;
use crate::session::Binding;
use crate::{Command, Outcome, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        part: Option<String> = Optional(Word),
        page: Option<usize> = Setting('p', PAGE),
    }
}

/// The brushes of a binding with their arguments, that of the right button first.
fn typed(binding: &Binding) -> String {
    let sides = [Some(binding), binding.secondary.as_deref()];
    let sides = sides.into_iter().flatten();
    let sides = sides.filter(|side| !side.brush.is_empty());
    let sides = sides.map(|side| format!("{} {}", side.brush, side.line).trim_end().to_owned());
    sides.collect::<Vec<_>>().join(" / ")
}

pub const COMMAND: Command = Command::with(&["/listbrush"], PERMISSION, |given, call| {
    let input = Input::read(given)?;
    let part = input.part.as_ref().map(|part| part.to_lowercase());
    let found: Vec<_> = call.session.with(|session| {
        let presets = session.presets.iter().filter(|(name, _)| {
            let part = part.as_deref();
            part.is_none_or(|part| name.to_lowercase().contains(part))
        });
        presets
            .map(|(name, binding)| (name.clone(), typed(binding)))
            .collect()
    });
    if found.is_empty() {
        return Ok(Outcome::reply(Message::new("brush.listbrush.nothing")));
    }
    let mut again = COMMAND.typed();
    if let Some(part) = &input.part {
        again = format!("{again} {}", quoted(part));
    }
    let title = Message::new("brush.listbrush.title");
    let lines = page(title, &found, input.page, &again, |(name, line)| {
        let load = format!("/loadbrush {}", quoted(name));
        Message::new("brush.listbrush.line")
            .arg(Message::text(name.clone()).tone(Tone::Saved))
            .arg(line.clone())
            .click(Click::Suggest(load))
    })?;
    Ok(Outcome::Reply(lines))
})
.text("brush.listbrush")
.takes(Input::PARAMS);
