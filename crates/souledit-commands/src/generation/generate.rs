//! `//generate`: a shape by a formula.

use souledit_core::common::state::OldNumbers;
use souledit_core::expr::Variables;
use souledit_core::pattern::Pattern;
use soulkit::arguments;
use soulkit::command::{Required, Switch};

use super::formula::{Given, generate};
use crate::blocks::BlockPattern;
use crate::expression::{Coordinates, Formula};
use crate::{Command, SoulEdit};

const VARIABLES: Variables<'static> = Variables {
    names: &["x", "y", "z", "type", "data"],
    world: true,
};

arguments! {
    #[allow(clippy::struct_excessive_bools, reason = "independent flags of a command")]
    struct Input for SoulEdit {
        hollow: bool = Switch('h'),
        world: bool = Switch('r'),
        placement: bool = Switch('o'),
        center: bool = Switch('c'),
        pattern: Box<dyn Pattern> = Required(BlockPattern),
        expression: String = Required(Formula(VARIABLES)),
    }
}

pub const COMMAND: Command =
    Command::with(&["/generate", "/gen", "/g"], "souledit.generation.shape", |given, call| {
        let input = Input::read(given)?;
        let numbers = call.context()?.old_numbers();
        let state = input.pattern.only_state();
        let [kind, data] = state
            .map_or([OldNumbers::NONE; 2], |state| numbers.of(state))
            .map(f64::from);
        let typed = Given {
            expression: input.expression,
            coordinates: Coordinates {
                world: input.world,
                placement: input.placement,
                center: input.center,
            },
            is_hollow: input.hollow,
        };
        let chosen = [("type", kind), ("data", data)];
        generate(call, &typed, input.pattern, Some(chosen))
    })
    .text("generation.generate")
    .takes(Input::PARAMS);
