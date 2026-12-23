//! `//wand`: gives the wand.

use soulkit::arguments;
use soulkit::command::Switch;
use soulkit::message::{Message, Tone};

use crate::{Command, Outcome, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        navigation: bool = Switch('n'),
    }
}

pub const COMMAND: Command = Command::with(&["/wand"], "souledit.selection.wand", |given, call| {
        let settings = &call.settings.wand;
        let (item, done) = if Input::read(given)?.navigation {
            (&settings.navigation_item, "selection.wand.navigation")
        } else {
            (&settings.item, "selection.wand.done")
        };
        Ok(Outcome::Give {
            item: item.clone(),
            done: Message::new(done),
            full: Message::new("selection.wand.full").tone(Tone::Error),
        })
    })
.text("selection.wand")
.takes(Input::PARAMS)
.player();
