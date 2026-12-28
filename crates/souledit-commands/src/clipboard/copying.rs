//! What `//copy` and `//cut` have in common.

use std::sync::Arc;

use souledit_core::clipboard::{Clipboard, Content, Copy, HeldClipboard, Missing};
use souledit_core::common::pos::BlockBox;
use souledit_core::engine::Summary;
use souledit_core::mask::MaskPlan;
use souledit_core::pattern::Pattern;
use soulkit::message::{Message, Tone};

use super::{air, refused};
use crate::edit::{self, Region, grouped};
use crate::limits::Limit;
use crate::session::{Clipboards, Slot};
use crate::{Answer, Call, Failure, NewEdit, Outcome, Tell};

/// What to copy and what to leave.
#[derive(Debug)]
pub struct Order {
    /// Blocks that do not match become air in the clipboard.
    pub mask: Option<MaskPlan>,
    /// What takes the place of the copied blocks, for a cut.
    pub cut: Option<Box<dyn Pattern>>,
    /// Whether entities go along.
    pub entities: bool,
    /// Whether biomes go along.
    pub biomes: bool,
}

/// The clipboards of a session while a copy fills the next one. Puts the old ones back when it is
/// dropped and the copy has not come to its end, however that happened.
#[derive(Debug)]
struct Replaced {
    slot: Arc<Slot>,
    new: Arc<Clipboard>,
    old: Option<Clipboards>,
}

impl Drop for Replaced {
    fn drop(&mut self) {
        self.new.fill(Err(Missing::Cancelled));
        if self.new.content().is_ok() {
            return;
        }
        let is_usable = |old: &Clipboards| {
            let content = old.first().clipboard.content();
            content.is_ok() || matches!(content, Err(Missing::Pending))
        };
        let old = self.old.take().filter(is_usable);
        self.slot.change(|session| {
            let now = session.clipboard();
            if now.is_some_and(|now| Arc::ptr_eq(&now.clipboard, &self.new)) {
                session.set_clipboards(old);
            }
        });
    }
}

/// Copies a region. The new clipboard is the one of the session at once, so that the next
/// commands mean it; its content is there before the next edit of the session begins.
pub fn copy(call: &Call<'_>, region: Region, order: Order) -> Answer {
    let limits = call.limits();
    let new = next_clipboard(call, region.shape.bounds())?;
    let context = call.context()?;
    let states = &context.states;
    let air = air(states)?;
    let is_cut = order.cut.is_some();

    call.may_wait(call.sender)?;
    let copy = Copy {
        clipboard: Arc::clone(&new),
        shape: Arc::clone(&region.shape),
        mask: order.mask.map(|mask| mask.into_mask(states)),
        air,
        cut: order.cut,
        copies: None,
        biomes: order.biomes,
        entities: order.entities.then(|| limits.get(Limit::Entities)),
        room: call.state.room_for_clipboard(&call.session),
        max_block_entities: limits.get(Limit::BlockEntities),
        shared: Arc::clone(&context.shared),
    };
    let (operation, entities) = copy.into_operation();
    let mut edit = if is_cut {
        call.new_edit(region, operation)?
    } else {
        NewEdit {
            recording: None,
            generate: false,
            ..call.unmasked_edit(region, operation)
        }
    };
    edit.entities = entities;
    Ok(into_clipboard(call, edit, (new, is_cut), || None))
}

/// An empty clipboard for the blocks of a box, if it may be that large.
pub fn next_clipboard(call: &Call<'_>, bounds: BlockBox) -> Result<Arc<Clipboard>, Failure> {
    let (volume, most) = (bounds.volume(), call.limits().get(Limit::Clipboard));
    if volume > most {
        let what = Message::new("clipboard.too-large");
        return Err(what.arg(grouped(volume)).arg(grouped(most)).into());
    }
    let origin = call.host.position().unwrap_or_else(|| bounds.min());
    Ok(Arc::new(Clipboard::new(bounds, origin)))
}

/// The edit that fills a new clipboard, which becomes the one of the session. It comes
/// with whether the edit also changes the world. `problem` tells what
/// else can have gone wrong with it.
pub fn into_clipboard(
    call: &Call<'_>,
    mut edit: NewEdit,
    (new, is_cut): (Arc<Clipboard>, bool),
    problem: impl FnOnce() -> Option<Message> + Send + 'static,
) -> Outcome {
    let limits = call.limits();
    let old = call.session.with(|session| session.clipboards().cloned());
    let replaced = Replaced {
        slot: Arc::clone(&call.session),
        new: Arc::clone(&new),
        old,
    };
    let (outside, is_recorded) = (edit.outside, !is_cut || edit.recording.is_some());
    edit.tell = Some(Tell::new(move |summary| {
        let mut lines = match replaced.new.content() {
            Ok(content) => {
                // From now on it can be saved.
                replaced.slot.change(|_| ());
                vec![copied(content)]
            }
            Err(missing) => {
                let kept = |why| Message::new("clipboard.refused").arg(why).tone(Tone::Error);
                problem()
                    .or_else(|| refused(missing, &limits))
                    .map(kept)
                    .into_iter()
                    .collect()
            }
        };
        let is_copied = replaced.new.content().is_ok();
        let all = lines.is_empty() || is_cut && is_copied;
        lines.extend(result(summary, all, outside, is_recorded));
        lines
    }));
    let held = HeldClipboard::new(new);
    call.session
        .change(|session| session.set_clipboard(Some(held)));
    Outcome::Edit(edit)
}

/// What there is in the clipboard now.
fn copied(content: &Content) -> Message {
    let blocks = grouped(content.blocks());
    match content.entity_count() {
        0 => Message::new("clipboard.copied").arg(blocks),
        count => Message::new("clipboard.copied-with-entities")
            .arg(blocks)
            .arg(grouped(count)),
    }
}

/// What the edit itself tells: all, or only what is missing.
fn result(summary: &Summary, all: bool, outside: bool, is_recorded: bool) -> Vec<Message> {
    let mut lines = edit::finished(summary, outside, is_recorded);
    if !all && !lines.is_empty() {
        lines.remove(0);
    }
    lines
}
