//! `//pyramid`: a pyramid where you are.

use std::sync::Arc;

use souledit_core::common::shape::{Pyramid, Shape, Shell};
use souledit_core::pattern::Pattern;
use soulkit::arguments;
use soulkit::command::kind::Whole;
use soulkit::command::{Required, Switch};

use super::building::build;
use crate::blocks::BlockPattern;
use crate::{Answer, Call, Command, SoulEdit};

/// The number of layers.
pub const SIZE: Whole<u32> = Whole(1, 10_000);

arguments! {
    /// The arguments; also what `//hpyramid` stands for.
    pub struct Input for SoulEdit {
        pattern: Box<dyn Pattern> = Required(BlockPattern),
        size: u32 = Required(SIZE),
        hollow: bool = Switch('h'),
    }
}

/// Builds the pyramid.
pub fn pyramid(call: &Call<'_>, input: Input) -> Answer {
    build(call, &[input.size.into()], input.pattern, |at| {
        let pyramid: Arc<dyn Shape> = Arc::new(Pyramid::new(at, input.size));
        if input.hollow {
            // The outline of each layer: together the slopes, without a floor.
            Arc::new(Shell::open(pyramid))
        } else {
            pyramid
        }
    })
}

pub const COMMAND: Command =
    Command::with(&["/pyramid"], "souledit.generation.pyramid", |given, call| {
        pyramid(call, Input::read(given)?)
    })
    .text("generation.pyramid")
    .takes(Input::PARAMS);
