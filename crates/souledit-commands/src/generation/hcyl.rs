//! `//hcyl`: the wall of an upright cylinder where you are.

use souledit_core::pattern::Pattern;
use soulkit::arguments;
use soulkit::command::kind::Radii;
use soulkit::command::{Or, Required};

use super::cyl::{self, HEIGHT, cylinder};
use crate::blocks::BlockPattern;
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        pattern: Box<dyn Pattern> = Required(BlockPattern),
        radii: [f64; 2] = Required(Radii::<2>),
        height: i32 = Or(HEIGHT, "1"),
    }
}

pub const COMMAND: Command =
    Command::with(&["/hcyl"], "souledit.generation.cylinder", |given, call| {
        let Input {
            pattern,
            radii,
            height,
        } = Input::read(given)?;
        let wall = cyl::Input {
            pattern,
            radii,
            height,
            hollow: true,
        };
        cylinder(call, wall)
    })
    .text("generation.hcyl")
    .takes(Input::PARAMS);
