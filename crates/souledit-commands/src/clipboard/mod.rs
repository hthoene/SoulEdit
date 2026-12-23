//! Commands around the clipboard.

mod copying;
pub mod pasting;

use souledit_core::clipboard::HeldClipboard;

use crate::common::message::{Message, Tone};
use crate::common::spec::area;
use crate::{Call, Failure};

area! { clearclipboard, copy, cut, flip, paste, rotate }

/// What the sender has copied last, or an error that says how to copy.
pub fn held(call: &Call<'_>) -> Result<HeldClipboard, Failure> {
    let held = call.session.with(|session| session.clipboard().cloned());
    held.ok_or_else(|| Message::new("clipboard.empty").into())
}

/// Says of the flags for entities and biomes, if they were typed, that they do nothing yet.
pub fn not_yet(entities: bool, biomes: bool) -> impl Iterator<Item = Message> {
    let flags = [("-e", entities), ("-b", biomes)];
    let typed = flags.into_iter().filter(|&(_, typed)| typed);
    typed.map(|(flag, _)| {
        Message::new("clipboard.not-yet")
            .arg(flag)
            .tone(Tone::Error)
    })
}

#[cfg(test)]
mod tests;
