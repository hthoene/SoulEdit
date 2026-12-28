//! `//feature`: places a feature of the game.

use soulkit::arguments;
use soulkit::command::Required;

use crate::terrain::OneThing;
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        feature: String = Required(OneThing::Feature),
    }
}

pub const COMMAND: Command = Command::with(
    &["/feature"],
    "souledit.generation.feature",
    |given, call| OneThing::Feature.place(call, Input::read(given)?.feature),
)
.text("generation.feature")
.takes(Input::PARAMS);
