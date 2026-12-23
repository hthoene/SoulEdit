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
        let is_navigation = Input::read(given)?.navigation;
        let (item, done) = if is_navigation {
            (&settings.navigation_item, "selection.wand.navigation")
        } else {
            (&settings.item, "selection.wand.done")
        };
        call.session.change(|session| {
            if is_navigation {
                session.navigation_off = false;
            } else {
                session.selections.wand_off = false;
            }
            session.bindings.remove(item);
        });
        Ok(Outcome::Give {
            item: item.clone(),
            done: Message::new(done),
            full: Message::new("selection.wand.full").tone(Tone::Error),
        })
    })
.text("selection.wand")
.takes(Input::PARAMS)
.player();
