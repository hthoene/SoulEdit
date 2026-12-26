//! The names of saved brushes.

use std::collections::BTreeMap;
use std::sync::Arc;

use soulkit::command::caller::Caller;
use soulkit::command::suggest::Offers;
use soulkit::command::{Fault, Kind};
use soulkit::message::{Message, Tone};

use crate::schematic::failed;
use crate::session::Preset;
use crate::{Answer, Call, Outcome, SoulEdit};

/// The permission for all commands around saved brushes.
pub const PERMISSION: &str = "souledit.brush.preset";
/// The permission to change those of everybody.
pub const GLOBAL: &str = "souledit.brush.preset.global";
/// The most characters of a name.
const LONGEST: usize = 64;

/// Changes the brushes of everybody off the tick, if the sender may. The answer of `change` is told;
/// one that refuses changes nothing before.
pub fn change_global(
    call: &Call<'_>,
    change: impl Fn(&mut BTreeMap<String, Preset>) -> Result<Message, Message> + Send + 'static,
) -> Answer {
    if !call.host.may(GLOBAL) {
        return Err(Message::new("brush.preset.not-global").into());
    }
    let state = Arc::clone(call.state);
    Ok(Outcome::Later(Box::new(move |_| {
        let told = match state.presets.change_now(|all| change(&mut all.0)) {
            Ok(Ok(done)) => done,
            Ok(Err(why)) => why.tone(Tone::Error),
            Err(error) => failed(&error),
        };
        vec![told]
    })))
}

/// The name of a saved brush.
#[derive(Clone, Copy, Debug)]
pub struct PresetName;

impl Kind<SoulEdit> for PresetName {
    type Value = String;

    fn parse(&self, text: &str, _: &dyn Caller<SoulEdit>) -> Result<String, Fault> {
        let count = text.chars().count();
        if count == 0 || count > LONGEST || text.chars().any(char::is_control) {
            return Err(Fault::all(
                text,
                Message::new("brush.preset.name").arg(LONGEST),
            ));
        }
        Ok(text.to_owned())
    }

    fn suggest(&self, caller: &dyn Caller<SoulEdit>, offers: &mut Offers<'_>) {
        for name in &caller.own().presets {
            offers.add(name);
        }
    }

    fn explain(&self) -> Message {
        Message::new("brush.preset.kind")
    }
}
