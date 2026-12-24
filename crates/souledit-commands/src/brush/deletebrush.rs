//! `/deletebrush`: forgets a saved brush.

use soulkit::arguments;
use soulkit::command::Required;
use soulkit::message::Message;

use super::preset::{PERMISSION, PresetName};
use crate::{Command, Outcome, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        name: String = Required(PresetName),
    }
}

pub const COMMAND: Command = Command::with(&["deletebrush"], PERMISSION, |given, call| {
    let name = Input::read(given)?.name;
    let known = call
        .session
        .change(|session| session.presets.remove(&name).is_some());
    let text = if known {
        "brush.deletebrush.done"
    } else {
        "brush.preset.unknown"
    };
    Ok(Outcome::reply(Message::new(text).arg(name)))
})
.text("brush.deletebrush")
.takes(Input::PARAMS)
.player();
