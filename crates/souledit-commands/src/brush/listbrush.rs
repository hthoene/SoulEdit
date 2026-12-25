//! `//listbrush`: shows the saved brushes.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use soulkit::arguments;
use soulkit::command::caller::Caller;
use soulkit::command::kind::PAGE;
use soulkit::command::page::page;
use soulkit::command::suggest::Offers;
use soulkit::command::{Fault, Kind, Optional, Setting, Switch};
use soulkit::message::{Click, Message, Tone};

use super::preset::PERMISSION;
use crate::schematic::quoted;
use crate::session::{Binding, Preset};
use crate::{Command, Outcome, SoulEdit};

/// Which ones: the player's own, those of everybody, or a part of their names.
#[derive(Debug)]
struct WhoseOrPart;

const MINE: &str = "mine";
const GLOBAL: &str = "global";

impl Kind<SoulEdit> for WhoseOrPart {
    type Value = String;

    fn parse(&self, text: &str, _: &dyn Caller<SoulEdit>) -> Result<String, Fault> {
        Ok(text.to_owned())
    }

    fn suggest(&self, _: &dyn Caller<SoulEdit>, offers: &mut Offers<'_>) {
        offers.add(MINE);
        offers.add(GLOBAL);
    }

    fn explain(&self) -> Message {
        Message::new("brush.listbrush.kind")
    }
}

arguments! {
    struct Input for SoulEdit {
        which: Option<String> = Optional(WhoseOrPart),
        oldest: bool = Switch('d'),
        newest: bool = Switch('n'),
        page: Option<usize> = Setting('p', PAGE),
    }
}

/// A saved brush as it is listed.
struct Listed {
    name: String,
    line: String,
    is_global: bool,
    saved_ms: u64,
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
    let which = input.which.as_ref().map(|which| which.to_lowercase());
    let which = which.as_deref();
    let part = which.filter(|&which| which != MINE && which != GLOBAL);
    let mut found = Vec::new();
    let mut add = |all: &BTreeMap<String, Preset>, is_global| {
        for (name, preset) in all {
            if part.is_none_or(|part| name.to_lowercase().contains(part)) {
                found.push(Listed {
                    name: name.clone(),
                    line: typed(&preset.binding),
                    is_global,
                    saved_ms: preset.saved_ms,
                });
            }
        }
    };
    if which != Some(GLOBAL) {
        call.session.with(|session| add(&session.presets, false));
    }
    if which != Some(MINE) {
        call.state.presets.with(|all| add(all, true));
    }
    if found.is_empty() {
        return Ok(Outcome::reply(Message::new("brush.listbrush.nothing")));
    }
    // Those of the same time stay in the order of their names.
    if input.newest {
        found.sort_by_key(|one| Reverse(one.saved_ms));
    } else if input.oldest {
        found.sort_by_key(|one| one.saved_ms);
    } else {
        found.sort_by(|a, b| a.name.cmp(&b.name));
    }
    let mut again = COMMAND.typed();
    if let Some(which) = &input.which {
        again = format!("{again} {}", quoted(which));
    }
    for (is_given, flag) in [(input.oldest, " -d"), (input.newest, " -n")] {
        if is_given {
            again.push_str(flag);
        }
    }
    let title = Message::new("brush.listbrush.title");
    let lines = page(title, &found, input.page, &again, |one| {
        let load = format!("/loadbrush {}", quoted(&one.name));
        let text = if one.is_global {
            "brush.listbrush.global"
        } else {
            "brush.listbrush.line"
        };
        Message::new(text)
            .arg(Message::text(one.name.clone()).tone(Tone::Accent))
            .arg(one.line.clone())
            .click(Click::Suggest(load))
    })?;
    Ok(Outcome::Reply(lines))
})
.text("brush.listbrush")
.takes(Input::PARAMS);
