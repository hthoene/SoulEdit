//! `//cyl`: an upright cylinder where you are.

use std::sync::Arc;

use souledit_core::common::shape::{Cylinder, Shape, Shell};
use souledit_core::pattern::Pattern;
use soulkit::arguments;
use soulkit::command::kind::{Radii, Whole};
use soulkit::command::{Or, Required, Switch};
use soulkit::message::Message;

use super::building::build;
use crate::blocks::BlockPattern;
use crate::{Answer, Call, Command, SoulEdit};

/// Layers upwards or, below 0, downwards.
pub const HEIGHT: Whole<i32> = Whole(-10_000, 10_000);

arguments! {
    /// The arguments; also what `//hcyl` stands for.
    pub struct Input for SoulEdit {
        pattern: Box<dyn Pattern> = Required(BlockPattern),
        radii: [f64; 2] = Required(Radii::<2>),
        height: i32 = Or(HEIGHT, "1"),
        hollow: bool = Switch('h'),
    }
}

/// How far the last layer of a shape so high is from its first, which counts in both directions.
pub fn last_layer(height: i32) -> Result<i32, Message> {
    if height == 0 {
        return Err(Message::new("generation.no-height"));
    }
    Ok(height - height.signum())
}

/// Builds the cylinder.
pub fn cylinder(call: &Call<'_>, input: Input) -> Answer {
    let last = last_layer(input.height)?;
    let [z, x] = input.radii;
    build(call, &input.radii, input.pattern, |at| {
        let cylinder: Arc<dyn Shape> =
            Arc::new(Cylinder::new(at, [x, z], at.y.saturating_add(last)));
        if input.hollow {
            Arc::new(Shell::open(cylinder))
        } else {
            cylinder
        }
    })
}

pub const COMMAND: Command =
    Command::with(&["/cyl"], "souledit.generation.cylinder", |given, call| {
        cylinder(call, Input::read(given)?)
    })
    .text("generation.cyl")
    .takes(Input::PARAMS);
