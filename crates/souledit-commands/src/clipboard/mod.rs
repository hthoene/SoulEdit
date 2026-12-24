//! Commands around the clipboard.

mod copying;
pub mod pasting;

use souledit_core::clipboard::{HeldClipboard, Missing};
use souledit_core::common::state::{Fact, StateId, StateTable};
use soulkit::area;
use soulkit::message::Message;

use crate::edit::grouped;
use crate::limits::{Limit, Limits};
use crate::{Call, Command, Failure};

pub use copying::{into_clipboard, next_clipboard};

area! { Command: clearclipboard, copy, cut, flip, paste, rotate }

/// What the sender has copied last, or an error that says how to copy.
pub fn held(call: &Call<'_>) -> Result<HeldClipboard, Failure> {
    let held = call.session.with(|session| session.clipboard().cloned());
    held.ok_or_else(|| Message::new("clipboard.empty").into())
}

/// The state of plain air.
pub fn air(states: &StateTable) -> Result<StateId, Message> {
    let plain = states.find("air");
    let plain = plain.map(|id| states.block(id).default_state());
    let any = || states.with_fact(Fact::Air).iter().next();
    let air = plain.or_else(any);
    air.ok_or_else(|| Message::new("common.starting"))
}

/// Why blocks and entities could not be copied; `None` if something else has ended it. The limits
/// are those of the player.
pub fn refused(missing: Missing, limits: &Limits) -> Option<Message> {
    let most = |text, limit| Message::new(text).arg(grouped(limits.get(limit)));
    Some(match missing {
        Missing::Pending | Missing::Cancelled => return None,
        Missing::MemoryFull => Message::new("clipboard.why.memory-full"),
        Missing::FileFull => Message::new("clipboard.why.file-full"),
        Missing::Disk(kind) => Message::new("clipboard.why.disk").arg(kind.to_string()),
        Missing::TooManyBlockEntities => {
            most("clipboard.why.many-block-entities", Limit::BlockEntities)
        }
        Missing::TooManyEntities => most("clipboard.why.many-entities", Limit::Entities),
    })
}

#[cfg(test)]
mod tests;
