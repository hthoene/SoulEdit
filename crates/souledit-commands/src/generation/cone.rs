//! `//cone`: a cone where you are.

use std::sync::Arc;

use souledit_core::common::shape::Cone;
use souledit_core::pattern::Pattern;
use soulkit::arguments;
use soulkit::command::kind::{Radii, Whole};
use soulkit::command::{Or, Required, Switch};

use super::building::build;
use super::cyl::{HEIGHT, last_layer};
use crate::blocks::BlockPattern;
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        pattern: Box<dyn Pattern> = Required(BlockPattern),
        radii: [f64; 2] = Required(Radii::<2>),
        height: i32 = Or(HEIGHT, "1"),
        hollow: bool = Switch('h'),
        thickness: u32 = Or(Whole(1_u32, 10_000), "1"),
    }
}

pub const COMMAND: Command = Command::with(&["/cone"], "souledit.generation.cone", |given, call| {
        let input = Input::read(given)?;
        let last = last_layer(input.height)?;
        let [z, x] = input.radii;
        build(call, &input.radii, input.pattern, |at| {
            let cone = Cone::new(at, [x, z], at.y.saturating_add(last));
            Arc::new(if input.hollow {
                cone.hollow(input.thickness)
            } else {
                cone
            })
        })
    })
    .text("generation.cone")
    .takes(Input::PARAMS);
