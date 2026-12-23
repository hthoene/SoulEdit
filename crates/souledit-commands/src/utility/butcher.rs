//! `/butcher`: removes mobs.

use soulkit::arguments;
use soulkit::command::{Ignored, Optional, Switch};
use soulkit::message::Message;

use super::removing::{RADIUS, remove};
use crate::mobs::Mobs;
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        radius: Option<f64> = Optional(RADIUS),
        pets: bool = Switch('p'),
        traders: bool = Switch('n'),
        golems: bool = Switch('g'),
        animals: bool = Switch('a'),
        ambient: bool = Switch('b'),
        water: bool = Switch('w'),
        named: bool = Switch('t'),
        friendly: bool = Switch('f'),
        armor_stands: bool = Switch('r'),
        _lightning: () = Ignored('l'),
    }
}

pub const COMMAND: Command = Command::with(&["butcher"], "souledit.utility.butcher", |given, call| {
        let input = Input::read(given)?;
        let kinds = call.host.mob_kinds();
        let mobs = Mobs {
            kinds: kinds.ok_or_else(|| Message::new("common.starting"))?,
            pets: input.pets,
            traders: input.traders,
            golems: input.golems,
            animals: input.animals,
            ambient: input.ambient,
            water: input.water,
            named: input.named,
            armor_stands: input.armor_stands,
        };
        let default = call.settings.butcher.default_radius;
        let radius = input.radius.unwrap_or(default.into());
        remove(call, radius, mobs.with_friendly(input.friendly), "utility.butcher.done")
    })
.text("utility.butcher")
.takes(Input::PARAMS);
