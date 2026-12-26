//! Commands around the clipboard.

mod copying;
pub mod first;
pub mod pasting;
pub mod picking;

pub use clearclipboard::clear;
use souledit_core::clipboard::{HeldClipboard, Missing};
use souledit_core::common::slant::Pose;
use souledit_core::common::state::{Fact, StateId, StateTable};
use soulkit::area;
use soulkit::message::Message;

use crate::edit::grouped;
use crate::limits::{Limit, Limits};
use crate::{Call, Command, Failure};

pub use copying::{into_clipboard, next_clipboard};

area! { Command: clearclipboard, copy, cut, flip, lazycopy, lazycut, paste, place, rotate }

/// Turns or mirrors all clipboards of the sender.
fn turn(call: &Call<'_>, further: impl Into<Pose>) -> Result<(), Failure> {
    let further = further.into();
    let is_there = call
        .session
        .change(|session| session.turn_clipboards(further));
    is_there
        .then_some(())
        .ok_or_else(|| Message::new("clipboard.empty").into())
}

/// What the sender has copied last, or an error that says how to copy. The first of several
/// clipboards, which the sender is told.
pub fn held(call: &Call<'_>) -> Result<HeldClipboard, Failure> {
    call.takes_first();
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
