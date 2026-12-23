//! `//sphere`: a ball or ellipsoid around you.

use std::sync::Arc;

use souledit_core::common::shape::{Ellipsoid, Shape, Shell};
use souledit_core::pattern::Pattern;
use soulkit::arguments;
use soulkit::command::kind::Radii;
use soulkit::command::{Required, Switch};

use super::building::build;
use crate::blocks::BlockPattern;
use crate::{Answer, Call, Command, SoulEdit};

arguments! {
    /// The arguments; also what `//hsphere` stands for.
    pub struct Input for SoulEdit {
        pattern: Box<dyn Pattern> = Required(BlockPattern),
        radii: [f64; 3] = Required(Radii::<3>),
        hollow: bool = Switch('h'),
        raised: bool = Switch('r'),
    }
}

/// Builds the ball.
pub fn sphere(call: &Call<'_>, input: Input) -> Answer {
    let [z, y, x] = input.radii;
    build(call, &input.radii, input.pattern, |at| {
        #[allow(
            clippy::cast_possible_truncation,
            reason = "a cast to a smaller number stops at its limits"
        )]
        let up = if input.raised { y as i32 } else { 0 };
        let ball: Arc<dyn Shape> = Arc::new(Ellipsoid::new(at.offset([0, up, 0]), [x, y, z]));
        if input.hollow {
            Arc::new(Shell::closed(ball))
        } else {
            ball
        }
    })
}

pub const COMMAND: Command =
    Command::with(&["/sphere"], "souledit.generation.sphere", |given, call| {
        sphere(call, Input::read(given)?)
    })
    .text("generation.sphere")
    .takes(Input::PARAMS);
