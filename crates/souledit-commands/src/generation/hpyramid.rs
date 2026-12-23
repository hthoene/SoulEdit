//! `//hpyramid`: the slopes of a pyramid where you are.

use souledit_core::pattern::Pattern;
use soulkit::arguments;
use soulkit::command::Required;

use super::pyramid::{self, SIZE, pyramid};
use crate::blocks::BlockPattern;
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        pattern: Box<dyn Pattern> = Required(BlockPattern),
        size: u32 = Required(SIZE),
    }
}

pub const COMMAND: Command =
    Command::with(&["/hpyramid"], "souledit.generation.pyramid", |given, call| {
        let Input { pattern, size } = Input::read(given)?;
        let slopes = pyramid::Input {
            pattern,
            size,
            hollow: true,
        };
        pyramid(call, slopes)
    })
    .text("generation.hpyramid")
    .takes(Input::PARAMS);
