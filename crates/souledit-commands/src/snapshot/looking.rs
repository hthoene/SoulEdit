//! Finding snapshots off the tick, and choosing one.

use std::sync::Arc;

use jiff::Timestamp;
use souledit_core::snapshot::{Choice, Finder, Found, Search, Snapshot, SnapshotError, Zone};
use soulkit::message::{Click, Message, Tone};

use super::{date, passed_over, shown, told};
use crate::session::Slot;
use crate::{Answer, Call, Outcome, Task};

type Chosen = Box<dyn FnOnce(&Zone) -> Result<Choice, Message> + Send>;
type Told = Box<dyn FnOnce(Found, &Zone) -> Vec<Message> + Send>;

/// A look into the folder with the snapshots.
struct Looking {
    /// The time zone of the names, and that of the sender.
    zones: [Zone; 2],
    stage: Stage,
    done: Option<Told>,
}

enum Stage {
    Start(Search, Chosen),
    Going(Box<Finder>),
    Over,
}

/// Looks for the snapshots that `choice` answers off the tick, and lets `done` tell what was found.
pub fn look(
    call: &Call<'_>,
    choice: impl FnOnce(&Zone) -> Result<Choice, Message> + Send + 'static,
    done: impl FnOnce(Found, &Zone) -> Vec<Message> + Send + 'static,
) -> Answer {
    Ok(Outcome::now(Looking {
        stage: Stage::Start(call.snapshots()?, Box::new(choice)),
        zones: [call.zone_of_names(), call.zone()],
        done: Some(Box::new(done)),
    }))
}

/// Looks for one snapshot, which `/restore` takes from then on. `none` is told if there is none.
pub fn choose(
    call: &Call<'_>,
    choice: impl FnOnce(&Zone) -> Result<Choice, Message> + Send + 'static,
    none: Message,
) -> Answer {
    let slot = Arc::clone(&call.session);
    look(call, choice, move |found, zone| {
        let mut lines: Vec<_> = passed_over(&found.damaged).into_iter().collect();
        lines.push(match found.snapshots.first() {
            Some(snapshot) => set(&slot, snapshot, zone),
            None => none.tone(Tone::Error),
        });
        lines
    })
}

/// Lets `/restore` take a snapshot.
pub fn set(slot: &Slot, snapshot: &Snapshot, zone: &Zone) -> Message {
    slot.change(|session| session.snapshot = Some(snapshot.name.clone()));
    let restore = Message::text("/restore")
        .tone(Tone::Command)
        .click(Click::Suggest("/restore".to_owned()));
    Message::new("snapshot.chosen")
        .arg(snapshot.name.as_str())
        .arg(shown(snapshot.time, zone))
        .arg(restore)
}

/// The moment a text means in a time zone.
pub fn moment(text: &str, zone: &Zone) -> Result<Timestamp, Message> {
    let now = Timestamp::now().to_zoned_datetime(zone.find());
    let unknown = || Message::new("snapshot.no-date").tone(Tone::Error);
    date::moment(text, &now).ok_or_else(unknown)
}

impl Looking {
    fn go_on(&mut self) -> Result<Option<Found>, Message> {
        let told = |error: SnapshotError| told(&error);
        match std::mem::replace(&mut self.stage, Stage::Over) {
            Stage::Start(search, choice) => {
                let [of_names, own] = &self.zones;
                let choice = choice(own)?;
                let finder = Finder::new(&search, choice, &of_names.find()).map_err(told)?;
                self.stage = Stage::Going(Box::new(finder));
                Ok(None)
            }
            Stage::Going(mut finder) => {
                let found = finder.step().map_err(told)?;
                self.stage = Stage::Going(finder);
                Ok(found)
            }
            Stage::Over => Ok(Some(Found::default())),
        }
    }
}

impl Task for Looking {
    fn step(&mut self) -> Option<Vec<Message>> {
        match self.go_on() {
            Ok(None) => None,
            Ok(Some(found)) => {
                self.stage = Stage::Over;
                let done = self.done.take();
                Some(done.map_or_else(Vec::new, |done| done(found, &self.zones[1])))
            }
            Err(what) => Some(vec![what]),
        }
    }
}
