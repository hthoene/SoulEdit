//! `/butcher`: removes mobs.

use std::borrow::Cow;

use soulkit::arguments;
use soulkit::command::{Caller, Fault, Ignored, Kind, Offers, Or, Switch};
use soulkit::message::Message;

use super::removing::{RADIUS, remove};
use crate::mobs::Mobs;
use crate::sizes::{Butchering, butcher_reach, within_radius};
use crate::{Command, SoulEdit};

/// A radius that is `butcher.default-radius` when nobody types one, cut to what the sender may.
#[derive(Debug)]
struct Reach;

impl Kind<SoulEdit> for Reach {
    type Value = f64;

    fn parse(&self, text: &str, caller: &dyn Caller<SoulEdit>) -> Result<f64, Fault> {
        RADIUS.parse(text, caller)
    }

    fn suggest(&self, caller: &dyn Caller<SoulEdit>, offers: &mut Offers<'_>) {
        Kind::suggest(&RADIUS, caller, offers);
    }

    fn explain(&self) -> Message {
        Kind::<SoulEdit>::explain(&RADIUS)
    }

    fn left_out(&self, _: Cow<'static, str>, caller: &dyn Caller<SoulEdit>) -> Cow<'static, str> {
        let radius = caller.own().settings.butcher.default_radius;
        Butchering(within_radius(RADIUS)).left_out(radius.to_string().into(), caller)
    }
}

arguments! {
    struct Input for SoulEdit {
        radius: f64 = Or(Reach, "-1"),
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
        let reach = (input.radius, butcher_reach(&call.settings));
        remove(call, reach, mobs.with_friendly(input.friendly), "utility.butcher.done")
    })
.text("utility.butcher")
.takes(Input::PARAMS);
