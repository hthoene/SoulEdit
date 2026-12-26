//! `/savebrush`: saves the brush in the hand under a name.

use std::collections::BTreeMap;
use std::time::SystemTime;

use soulkit::arguments;
use soulkit::command::{Required, Switch};
use soulkit::message::Message;

use super::held;
use super::preset::{PERMISSION, PresetName, change_global};
use crate::session::{Binding, Preset};
use crate::{Command, Hand, Outcome, SoulEdit, tool};

arguments! {
    struct Input for SoulEdit {
        name: String = Required(PresetName),
        force: bool = Switch('f'),
        global: bool = Switch('g'),
    }
}

/// Adds a brush to others, unless that needs `-f` or there are too many.
fn add(
    all: &mut BTreeMap<String, Preset>,
    (name, preset): (String, Preset),
    force: bool,
    (most, too_many): (u32, &'static str),
) -> Result<(), Message> {
    let is_known = all.contains_key(&name);
    if is_known && !force {
        return Err(Message::new("brush.savebrush.exists").arg(name));
    }
    if !is_known && all.len() >= most as usize {
        return Err(Message::new(too_many).arg(most));
    }
    all.insert(name, preset);
    Ok(())
}

pub const COMMAND: Command = Command::with(&["savebrush"], PERMISSION, |given, call| {
    let Input {
        name,
        force,
        global,
    } = Input::read(given)?;
    let item = held::item(call, Hand::Main)?;
    let bound = call.session.with(|session| {
        let bound = session.bindings.get(&item);
        let bound = bound.filter(|bound| tool::named(&bound.brush).is_none());
        bound.map(Binding::to_save)
    });
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    let saved = now.map_or(0, |now| now.as_millis());
    let preset = Preset {
        binding: bound.ok_or_else(|| Message::new("brush.none-held"))?,
        saved_ms: u64::try_from(saved).unwrap_or(u64::MAX),
    };
    let settings = &call.settings.brush;
    if global {
        let most = (settings.max_shared, "brush.savebrush.too-many-global");
        return change_global(call, move |all| {
            let done = Message::new("brush.savebrush.done-global").arg(name.clone());
            add(all, (name.clone(), preset.clone()), force, most).map(|()| done)
        });
    }
    let most = (settings.max_saved, "brush.savebrush.too-many");
    let done = Message::new("brush.savebrush.done").arg(name.clone());
    call.session
        .change(|session| add(&mut session.presets, (name, preset), force, most))?;
    Ok(Outcome::reply(done))
})
.text("brush.savebrush")
.takes(Input::PARAMS)
.player();
