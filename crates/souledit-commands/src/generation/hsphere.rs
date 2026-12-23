//! `//hsphere`: the outer layer of a ball or ellipsoid around you.

use souledit_core::pattern::Pattern;
use soulkit::arguments;
use soulkit::command::kind::Radii;
use soulkit::command::{Required, Switch};

use super::sphere::{self, sphere};
use crate::blocks::BlockPattern;
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        pattern: Box<dyn Pattern> = Required(BlockPattern),
        radii: [f64; 3] = Required(Radii::<3>),
        raised: bool = Switch('r'),
    }
}

pub const COMMAND: Command =
    Command::with(&["/hsphere"], "souledit.generation.sphere", |given, call| {
        let Input {
            pattern,
            radii,
            raised,
        } = Input::read(given)?;
        let ball = sphere::Input {
            pattern,
            radii,
            hollow: true,
            raised,
        };
        sphere(call, ball)
    })
    .text("generation.hsphere")
    .takes(Input::PARAMS);
