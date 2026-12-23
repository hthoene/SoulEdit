//! What `//copy` and `//cut` have in common.

use std::sync::Arc;

use souledit_core::clipboard::{Clipboard, Copy, HeldClipboard, Missing};
use souledit_core::common::state::Fact;
use souledit_core::engine::Summary;
use souledit_core::mask::MaskPlan;
use souledit_core::pattern::Pattern;

use super::not_yet;
use crate::common::message::{Message, Tone};
use crate::edit::{self, Region, grouped};
use crate::limits::Limit;
use crate::session::Slot;
use crate::{Answer, Call, Outcome, Tell};

/// What to copy and what to leave.
#[derive(Debug)]
pub struct Order {
    /// Blocks that do not match become air in the clipboard.
    pub mask: Option<MaskPlan>,
    /// What takes the place of the copied blocks, for a cut.
    pub cut: Option<Box<dyn Pattern>>,
    /// Whether `-e` was typed.
    pub entities: bool,
    /// Whether `-b` was typed.
    pub biomes: bool,
}

/// The clipboard of a session while a copy fills the next one. Puts the old one back when it is
/// dropped and the copy has not come to its end, however that happened.
#[derive(Debug)]
struct Replaced {
    slot: Arc<Slot>,
    new: Arc<Clipboard>,
    old: Option<HeldClipboard>,
}

impl Drop for Replaced {
    fn drop(&mut self) {
        self.new.fill(Err(Missing::Cancelled));
        if self.new.content().is_ok() {
            return;
        }
        let is_usable = |old: &HeldClipboard| {
            let content = old.clipboard.content();
            content.is_ok() || matches!(content, Err(Missing::Pending))
        };
        let old = self.old.take().filter(is_usable);
        self.slot.change(|session| {
            let now = session.clipboard();
            if now.is_some_and(|now| Arc::ptr_eq(&now.clipboard, &self.new)) {
                session.set_clipboard(old);
            }
        });
    }
}

/// Copies a region. The new clipboard is the one of the session at once, so that the next
/// commands mean it; its content is there before the next edit of the session begins.
pub fn copy(call: &Call<'_>, region: Region, order: Order) -> Answer {
    let limits = call.limits();
    let bounds = region.shape.bounds();
    let (volume, most) = (bounds.volume(), limits.get(Limit::Clipboard));
    if volume > most {
        let what = Message::new("clipboard.too-large");
        return Err(what.arg(grouped(volume)).arg(grouped(most)).into());
    }
    let context = call.context()?;
    let states = &context.states;
    let air = states
        .find("air")
        .map(|id| states.block(id).default_state());
    let air = air.or_else(|| states.with_fact(Fact::Air).iter().next());
    let air = air.ok_or_else(|| Message::new("common.starting"))?;
    let origin = call.host.position().unwrap_or_else(|| bounds.min());
    let old = call.session.with(|session| session.clipboard().cloned());
    let old_content = old.as_ref().and_then(|old| old.clipboard.content().ok());
    let spare = old_content.map_or(0, souledit_core::clipboard::Content::bytes);
    let max_block_entities = limits.get(Limit::BlockEntities);
    let is_cut = order.cut.is_some();

    call.may_wait(call.sender)?;
    call.state.make_room_for_clipboard();
    let new = Arc::new(Clipboard::new(bounds, origin));
    let copy = Copy {
        clipboard: Arc::clone(&new),
        shape: Arc::clone(&region.shape),
        mask: order.mask.map(|mask| mask.into_mask(states)),
        air,
        cut: order.cut,
        memory: Arc::clone(&call.state.clipboards),
        spare,
        max_block_entities,
        shared: Arc::clone(&context.shared),
    };
    let mut edit = call.new_edit(region, copy.into_operation());
    if !is_cut {
        edit.recording = None;
        edit.generate = false;
    }
    let replaced = Replaced {
        slot: Arc::clone(&call.session),
        new: Arc::clone(&new),
        old,
    };
    let (outside, is_recorded) = (edit.outside, !is_cut || edit.recording.is_some());
    edit.tell = Some(Tell::new(move |summary| {
        let mut lines = match replaced.new.content() {
            Ok(content) => vec![Message::new("clipboard.copied").arg(grouped(content.blocks()))],
            Err(missing) => refused(missing, max_block_entities).into_iter().collect(),
        };
        let is_copied = replaced.new.content().is_ok();
        let all = lines.is_empty() || is_cut && is_copied;
        lines.extend(result(summary, all, outside, is_recorded));
        lines.extend(not_yet(order.entities, order.biomes));
        lines
    }));
    let held = HeldClipboard::new(new);
    call.session
        .change(|session| session.set_clipboard(Some(held)));
    Ok(Outcome::Edit(edit))
}

/// What the edit itself tells: all, or only what is missing.
fn result(summary: &Summary, all: bool, outside: bool, is_recorded: bool) -> Vec<Message> {
    let mut lines = edit::finished(summary, outside, is_recorded);
    if !all && !lines.is_empty() {
        lines.remove(0);
    }
    lines
}

/// Why a copy was given up; `None` if something else has ended it.
fn refused(missing: Missing, max_block_entities: u64) -> Option<Message> {
    let why = match missing {
        Missing::Pending | Missing::Cancelled => return None,
        Missing::MemoryFull => Message::new("clipboard.memory-full"),
        Missing::TooManyBlockEntities => {
            Message::new("clipboard.many-block-entities").arg(grouped(max_block_entities))
        }
    };
    Some(why.tone(Tone::Error))
}
