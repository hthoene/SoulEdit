//! `/loadbrush`: binds a saved brush to the item in the hand.

use soulkit::arguments;
use soulkit::command::Required;
use soulkit::message::Message;

use super::preset::{PERMISSION, PresetName};
use super::held;
use crate::{Command, Hand, Outcome, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        name: String = Required(PresetName),
    }
}

pub const COMMAND: Command = Command::with(&["loadbrush"], PERMISSION, |given, call| {
    let name = Input::read(given)?.name;
    let item = held::free(call, Hand::Main)?;
    let preset = call
        .session
        .with(|session| session.presets.get(&name).cloned());
    let preset = preset.or_else(|| call.state.presets.with(|all| all.get(&name).cloned()));
    let preset = preset.ok_or_else(|| Message::new("brush.preset.unknown").arg(name.clone()))?;
    let done = Message::new("brush.loadbrush.done").arg(name).arg(item.clone());
    // Whether the player may use it and it still works is found out at the click.
    call.session
        .change(|session| session.bindings.insert(item, preset.binding));
    Ok(Outcome::reply(done))
})
.text("brush.loadbrush")
.takes(Input::PARAMS)
.player();
