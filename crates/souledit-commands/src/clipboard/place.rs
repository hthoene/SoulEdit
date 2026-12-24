//! `//place`: pastes the clipboard as it was copied.

use soulkit::arguments;
use soulkit::command::Switch;

use super::paste::{Order, run};
use super::pasting::Parts;
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        no_air: bool = Switch('a'),
        at_origin: bool = Switch('o'),
        select: bool = Switch('s'),
    }
}

pub const COMMAND: Command = Command::with(&["/place"], "souledit.clipboard.place", |given, call| {
        let input = Input::read(given)?;
        run(call, Order {
            parts: Parts {
                air: !input.no_air,
                void: false,
                biomes: false,
                entities: false,
                mask: None,
            },
            at_origin: input.at_origin,
            select: input.select,
            only_select: false,
            as_copied: true,
        })
    })
.text("clipboard.place")
.takes(Input::PARAMS);
