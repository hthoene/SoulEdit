//! The names of saved brushes.

use soulkit::command::caller::Caller;
use soulkit::command::suggest::Offers;
use soulkit::command::{Fault, Kind};
use soulkit::message::Message;

use crate::SoulEdit;

/// The permission for all commands around saved brushes.
pub const PERMISSION: &str = "souledit.brush.preset";
/// The most characters of a name.
const LONGEST: usize = 64;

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
