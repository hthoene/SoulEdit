//! `//wand`: gives the wand.

use crate::common::args::{Switch, arguments};
use crate::common::message::{Message, Tone};
use crate::{Command, Outcome, SenderKind};

arguments! {
    struct Input {
        navigation: bool = Switch('n'),
    }
}

pub const COMMAND: Command = Command {
    group: None,
    names: &["/wand"],
    familiar: &[],
    permission: "souledit.selection.wand",
    sender: SenderKind::Player,
    text: "selection.wand",
    params: Input::PARAMS,
    run: |given, call| {
        let settings = &call.settings.selection;
        let (item, done) = if Input::read(given)?.navigation {
            (&settings.navigation_wand, "selection.wand.navigation")
        } else {
            (&settings.wand, "selection.wand.done")
        };
        Ok(Outcome::Give {
            item: item.clone(),
            done: Message::new(done),
            full: Message::new("selection.wand.full").tone(Tone::Error),
        })
    },
};
