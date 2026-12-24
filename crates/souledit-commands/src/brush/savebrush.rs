//! `/savebrush`: saves the brush in the hand under a name.

use soulkit::arguments;
use soulkit::command::{Required, Switch};
use soulkit::message::Message;

use super::held;
use super::preset::{PERMISSION, PresetName};
use crate::session::Binding;
use crate::{Command, Outcome, SoulEdit, tool};

arguments! {
    struct Input for SoulEdit {
        name: String = Required(PresetName),
        force: bool = Switch('f'),
    }
}

pub const COMMAND: Command = Command::with(&["savebrush"], PERMISSION, |given, call| {
    let Input { name, force } = Input::read(given)?;
    let item = held::item(call)?;
    let bound = call.session.with(|session| {
        let bound = session.bindings.get(&item);
        bound.map(Binding::to_save)
    });
    let bound = bound.filter(|bound| tool::named(&bound.brush).is_none());
    let bound = bound.ok_or_else(|| Message::new("brush.none-held"))?;
    let most = call.settings.brush.max_saved;
    let (is_known, count) = call
        .session
        .with(|session| (session.presets.contains_key(&name), session.presets.len()));
    if is_known && !force {
        return Err(Message::new("brush.savebrush.exists").arg(name).into());
    }
    if !is_known && count >= most as usize {
        return Err(Message::new("brush.savebrush.too-many").arg(most).into());
    }
    let done = Message::new("brush.savebrush.done").arg(name.clone());
    call.session
        .change(|session| session.presets.insert(name, bound));
    Ok(Outcome::reply(done))
})
.text("brush.savebrush")
.takes(Input::PARAMS)
.player();
