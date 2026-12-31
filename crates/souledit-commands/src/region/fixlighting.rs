//! `//fixlighting`: has the light of the chunks of the region computed anew.

use std::sync::Arc;

use souledit_core::common::state::StateId;
use souledit_core::engine::{End, Summary, Updates};
use souledit_core::op::{Fill, Operation};
use souledit_core::pattern::Single;
use soulkit::message::Message;

use crate::edit::{grouped, missing, result};
use crate::{Command, NewEdit, Outcome, Tell};

pub const COMMAND: Command = Command::with(
    &["/fixlighting"],
    "souledit.region.fixlighting",
    |_, call| {
        let region = call.region()?;
        call.may_wait(call.sender)?;
        call.confirm_volume(region.shape.bounds().volume())?;
        // It only says which chunks they are.
        let nothing = Fill {
            shape: Arc::clone(&region.shape),
            mask: None,
            pattern: Box::new(Single(StateId::KEEP)),
            shared: Arc::clone(&call.context()?.shared),
        };
        Ok(Outcome::Edit(NewEdit {
            updates: Some(Updates::Light(Arc::clone(&region.shape))),
            // A chunk that never was has no light to repair.
            generate: false,
            recording: None,
            tell: Some(Tell::new(told)),
            ..call.unmasked_edit(region, Operation::Block(Box::new(nothing)))
        }))
    },
)
.text("region.fixlighting");

/// What is told once the server has been asked for all of it.
fn told(summary: &Summary) -> Vec<Message> {
    let chunks = grouped(summary.updated);
    let mut lines = match &summary.end {
        End::Done if summary.updated == 0 => Vec::new(),
        End::Done => vec![Message::new("region.fixlighting.done").arg(chunks)],
        End::Cancelled if summary.took_ns > 0 => {
            vec![Message::new("region.fixlighting.cancelled").arg(chunks)]
        }
        _ => result(summary).into_iter().collect(),
    };
    lines.extend(missing(summary));
    lines
}
