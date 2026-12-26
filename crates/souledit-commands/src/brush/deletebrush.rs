//! `/deletebrush`: forgets a saved brush.

use soulkit::arguments;
use soulkit::command::{Required, Switch};
use soulkit::message::Message;

use super::preset::{PERMISSION, PresetName, change_global};
use crate::{Command, Outcome, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        name: String = Required(PresetName),
        global: bool = Switch('g'),
    }
}

pub const COMMAND: Command = Command::with(&["deletebrush"], PERMISSION, |given, call| {
    let Input { name, global } = Input::read(given)?;
    if global {
        return change_global(call, move |all| {
            let is_known = all.remove(&name).is_some();
            let what = |text| Message::new(text).arg(name.as_str());
            if is_known {
                Ok(what("brush.deletebrush.done-global"))
            } else {
                Err(what("brush.preset.unknown"))
            }
        });
    }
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
