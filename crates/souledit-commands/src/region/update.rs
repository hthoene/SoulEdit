//! `//update`: lets the blocks of the region react to each other.

use std::sync::Arc;

use souledit_core::common::state::StateId;
use souledit_core::engine::{End, Summary, Updates};
use souledit_core::op::{Fill, Operation};
use souledit_core::pattern::Single;
use soulkit::arguments;
use soulkit::command::Or;
use soulkit::message::{Message, Tone};

use crate::edit::{grouped, missing, result, seconds};
use crate::general::{SIDE_EFFECTS, SideEffect};
use crate::{Command, NewEdit, Outcome, SoulEdit, Tell};

arguments! {
    struct Input for SoulEdit {
        effect: SideEffect = Or(SIDE_EFFECTS, "neighbors"),
    }
}

pub const COMMAND: Command = Command::with(&["/update"], "souledit.region.update", |given, call| {
    let region = call.region()?;
    let updates = match Input::read(given)?.effect {
        SideEffect::Neighbors => Updates::Within(Arc::clone(&region.shape)),
    };
    call.may_wait(call.sender)?;
    call.confirm_volume(region.shape.bounds().volume())?;
    let nothing = Fill {
        shape: Arc::clone(&region.shape),
        mask: None,
        pattern: Box::new(Single(StateId::KEEP)),
        shared: Arc::clone(&call.context()?.shared),
    };
    let outside = region.outside;
    Ok(Outcome::Edit(NewEdit {
        updates: Some(updates),
        // It changes no block by itself.
        recording: None,
        tell: Some(Tell::new(move |summary| told(summary, outside))),
        ..call.unmasked_edit(region, Operation::Block(Box::new(nothing)))
    }))
})
.text("region.update")
.takes(Input::PARAMS);

/// What is told when it is over.
fn told(summary: &Summary, outside: bool) -> Vec<Message> {
    let updated = grouped(summary.updated);
    let mut lines = match &summary.end {
        End::Done => {
            let done = Message::new("region.update.done").arg(updated);
            let not_undone = Message::new("region.update.not-undone").tone(Tone::Quiet);
            vec![done.arg(seconds(summary.took_ns)), not_undone]
        }
        End::LimitReached => {
            let line = Message::new("region.update.limit-reached").arg(updated);
            vec![line.tone(Tone::Error)]
        }
        End::Cancelled if summary.took_ns > 0 => vec![Message::new("region.update.cancelled")],
        _ => result(summary).into_iter().collect(),
    };
    lines.extend(missing(summary));
    if outside {
        lines.push(Message::new("common.edit.outside").tone(Tone::Quiet));
    }
    lines
}
