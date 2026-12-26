//! What the commands that read the blocks of the world have in common.

use std::sync::{Arc, OnceLock};

use souledit_core::engine::End;
use souledit_core::mask::MaskPlan;
use souledit_core::op::{Operation, Survey};
use soulkit::message::{Message, Tone};

use crate::clipboard::air;
use crate::edit::{Region, finished, grouped};
use crate::{Answer, Call, Failure, NewEdit, Outcome, Tell};

/// Takes what a command has found out, in the background.
pub type Put<T> = Box<dyn FnOnce(T) + Send + Sync>;

/// Has somebody look at all blocks of a region that match a mask.
pub fn survey<L>(
    call: &Call<'_>,
    region: &Region,
    mask: Option<MaskPlan>,
    look: L,
) -> Result<Survey<L>, Failure> {
    let context = call.context()?;
    Ok(Survey {
        shape: Arc::clone(&region.shape),
        mask: mask.map(|mask| mask.into_mask(&context.states)),
        air: air(&context.states)?,
        look,
        shared: Arc::clone(&context.shared),
    })
}

/// Orders an edit that only reads. `operation` puts its result where `tell` finds it.
pub fn order<T: Send + Sync + 'static>(
    call: &Call<'_>,
    region: Region,
    operation: impl FnOnce(Put<T>) -> Operation,
    tell: impl FnOnce(&T) -> Vec<Message> + Send + 'static,
) -> Answer {
    call.may_wait(call.sender)?;
    let found = Arc::new(OnceLock::new());
    let slot = Arc::clone(&found);
    let operation = operation(Box::new(move |result| {
        // Nobody else fills it.
        let _ = slot.set(result);
    }));
    let outside = region.outside;
    let tell = Tell::new(move |summary| match (&summary.end, found.get()) {
        (End::Done, Some(result)) => {
            let mut lines = tell(result);
            if summary.not_loaded > 0 {
                let empty = Message::new("selection.reading.empty");
                lines.push(empty.arg(grouped(summary.not_loaded)).tone(Tone::Error));
            }
            if outside {
                lines.push(Message::new("common.edit.outside"));
            }
            lines
        }
        (End::Cancelled, _) if summary.took_ns > 0 => {
            vec![Message::new("selection.reading.cancelled")]
        }
        _ => finished(summary, false, true),
    });
    Ok(Outcome::Edit(NewEdit {
        limit: None,
        generate: false,
        recording: None,
        tell: Some(tell),
        ..call.unmasked_edit(region, operation)
    }))
}

/// A share in percent with three digits behind the point.
pub fn percent(part: u64, all: u64) -> Message {
    let thousandths = u128::from(part) * 100_000 / u128::from(all.max(1));
    let thousandths = u32::try_from(thousandths).unwrap_or(u32::MAX);
    Message::decimal(f64::from(thousandths) / 1000.0, 3)
}
