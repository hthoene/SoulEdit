//! `/snapshot use`: chooses the snapshot for `/restore` by its name.

use std::sync::Arc;

use souledit_core::snapshot::Choice;
use soulkit::arguments;
use soulkit::command::Required;
use soulkit::message::{Message, Tone};

use super::looking::{choose, look};
use super::{GROUP, LATEST, RESTORE, SnapshotName, passed_over, shown};
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        name: String = Required(SnapshotName),
    }
}

pub const COMMAND: Command = Command::with(&["use"], RESTORE, |given, call| {
        let name = Input::read(given)?.name;
        if !name.eq_ignore_ascii_case(LATEST) {
            return choose(call, |_| Ok(Choice::Named(name)), Message::new("snapshot.none"));
        }
        let slot = Arc::clone(&call.session);
        look(call, |_| Ok(Choice::Latest), move |found, zone| {
            slot.change(|session| session.snapshot = None);
            let mut lines: Vec<_> = passed_over(&found.damaged).into_iter().collect();
            lines.push(match found.snapshots.first() {
                Some(newest) => Message::new("snapshot.use.latest")
                    .arg(newest.name.as_str())
                    .arg(shown(newest.time, zone)),
                None => Message::new("snapshot.none").tone(Tone::Error),
            });
            lines
        })
    })
.within(&GROUP)
.text("snapshot.use")
.takes(Input::PARAMS);
