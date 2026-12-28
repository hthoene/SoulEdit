//! `//structure`: generates a structure of the game.

use soulkit::arguments;
use soulkit::command::Required;

use crate::terrain::OneThing;
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        structure: String = Required(OneThing::Structure),
    }
}

pub const COMMAND: Command = Command::with(
    &["/structure"],
    "souledit.generation.structure",
    |given, call| OneThing::Structure.place(call, Input::read(given)?.structure),
)
.text("generation.structure")
.takes(Input::PARAMS);
