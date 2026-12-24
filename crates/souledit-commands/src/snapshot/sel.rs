//! `/snapshot sel`: chooses the snapshot for `/restore` by its number in the list.

use std::sync::Arc;

use souledit_core::snapshot::Choice;
use soulkit::arguments;
use soulkit::command::Required;
use soulkit::command::kind::Whole;
use soulkit::message::{Message, Tone};

use super::looking::{look, set};
use super::{GROUP, RESTORE};
use crate::{Command, Outcome, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        index: usize = Required(Whole(1, 100_000)),
    }
}

/// A number that no snapshot has.
fn missing(count: usize) -> Message {
    let what = if count == 0 {
        Message::new("snapshot.none")
    } else {
        Message::new("snapshot.sel.missing").arg(count)
    };
    what.tone(Tone::Error)
}

pub const COMMAND: Command = Command::with(&["sel"], RESTORE, |given, call| {
        let index = Input::read(given)?.index - 1;
        let (slot, world) = (Arc::clone(&call.session), call.world()?);
        // The numbers are those the sender has seen, whatever was backed up since.
        let listed = slot.with(|session| session.listed_snapshots.clone());
        let Some(listed) = listed.filter(|listed| listed.world == world) else {
            return look(call, |_| Ok(Choice::All), move |found, zone| {
                let chosen = found.snapshots.get(index);
                let count = found.snapshots.len();
                vec![chosen.map_or_else(|| missing(count), |one| set(&slot, one, zone))]
            });
        };
        let zone = call.zone();
        Ok(Outcome::Later(Box::new(move |_| {
            let chosen = listed.all.get(index);
            vec![chosen.map_or_else(|| missing(listed.all.len()), |one| set(&slot, one, &zone))]
        })))
    })
.within(&GROUP)
.text("snapshot.sel")
.takes(Input::PARAMS);
