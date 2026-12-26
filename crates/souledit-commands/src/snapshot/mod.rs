//! Commands for snapshots: backups of the worlds, out of which a selection can be brought back.

mod date;
mod looking;
#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use jiff::Timestamp;
use souledit_core::snapshot::{Search, ServerBackups, SnapshotError, Zone};
use soulkit::area;
use soulkit::command::caller::Caller;
use soulkit::command::suggest::Offers;
use soulkit::command::{Fault, Kind, kind};
use soulkit::message::{Message, Tone};

use crate::edit::grouped;
use crate::{Call, Command, Group, SoulEdit};

area! { Command: after, before, list, restore, sel, r#use }

/// `/snapshot …`
static GROUP: Group = Group::new(&["snapshot", "snap"]);

/// The permission to bring something back, and to choose out of what.
const RESTORE: &str = "souledit.snapshot.restore";

/// The word that stands for the newest snapshot.
const LATEST: &str = "latest";

/// The folders for what is unpacked. What is left there from an earlier run is gone.
#[derive(Debug)]
pub struct Unpacking {
    folder: PathBuf,
    count: AtomicU64,
}

impl Unpacking {
    /// Folders inside of this one. Touches files.
    pub fn new(folder: PathBuf) -> Self {
        // What stays does no harm: files are written anew.
        let _ = std::fs::remove_dir_all(&folder);
        Self {
            folder,
            count: AtomicU64::new(0),
        }
    }

    /// The path of the next one.
    fn next(&self) -> PathBuf {
        let number = self.count.fetch_add(1, Relaxed);
        self.folder.join(number.to_string())
    }
}

impl Call<'_> {
    /// Where the snapshots of the world are that the command works in.
    fn snapshots(&self) -> Result<Search, Message> {
        if self.settings.snapshots.folder.is_empty() {
            return Err(Message::new("snapshot.off"));
        }
        self.world()?;
        let search = self.host.own().snapshots.clone();
        search.ok_or_else(|| Message::new("common.starting"))
    }

    /// The time zone of the times in names.
    fn zone_of_names(&self) -> Zone {
        let set = &self.settings.snapshots.time_zone;
        if set.is_empty() {
            self.host.own().zone.clone()
        } else {
            Zone::Named(set.clone())
        }
    }

    /// The time zone of what the sender types and reads.
    fn zone(&self) -> Zone {
        let own = self.session.with(|session| session.time_zone.clone());
        own.map_or_else(|| self.zone_of_names(), Zone::Named)
    }
}

/// A time as the sender reads it.
fn shown(time: Timestamp, zone: &Zone) -> String {
    let time = time.to_zoned_datetime(zone.find());
    time.strftime("%Y-%m-%d %H:%M:%S").to_string()
}

/// Why a snapshot cannot be used.
fn told(error: &SnapshotError) -> Message {
    let what = match error {
        SnapshotError::Io(error) => Message::new("snapshot.failed").arg(error.to_string()),
        SnapshotError::NoFolder => Message::new("snapshot.no-folder"),
        SnapshotError::NoneOfWorld => Message::new("snapshot.none"),
        SnapshotError::Unknown(name) => Message::new("snapshot.unknown").arg(name.as_str()),
        SnapshotError::WithoutWorld(name) => {
            Message::new("snapshot.without-world").arg(name.as_str())
        }
        SnapshotError::Damaged(name) => Message::new("snapshot.damaged").arg(name.as_str()),
        SnapshotError::Unread(name) => Message::new("snapshot.unread").arg(name.as_str()),
        SnapshotError::Busy => Message::new("snapshot.busy"),
        SnapshotError::Unloaded => Message::new("snapshot.unloaded"),
        SnapshotError::TooLarge { most } => {
            Message::new("snapshot.too-large").arg(grouped(most >> 20))
        }
    };
    what.tone(Tone::Error)
}

/// What an operator has to allow before the backups of the server count, if that is missing.
fn not_granted(search: &Search) -> Option<Message> {
    let is_missing = matches!(search.server, ServerBackups::NotGranted);
    is_missing.then(|| Message::new("snapshot.not-granted").tone(Tone::Error))
}

/// Whether an error says that there is no such snapshot, not that one cannot be used.
const fn is_absence(error: &SnapshotError) -> bool {
    matches!(
        error,
        SnapshotError::NoFolder | SnapshotError::NoneOfWorld | SnapshotError::Unknown(_)
    )
}

/// The archives that were passed over; `None` if there are none.
fn passed_over(names: &[String]) -> Option<Message> {
    let what = Message::new("snapshot.passed-over").arg(names.join(", "));
    (!names.is_empty()).then(|| what.tone(Tone::Error))
}

/// The name of a snapshot.
#[derive(Debug)]
struct SnapshotName;

impl Kind<SoulEdit> for SnapshotName {
    type Value = String;

    /// Whether it is there is found out later, because that takes a look into files.
    fn parse(&self, text: &str, _: &dyn Caller<SoulEdit>) -> Result<String, Fault> {
        Ok(text.to_owned())
    }

    fn suggest(&self, caller: &dyn Caller<SoulEdit>, offers: &mut Offers<'_>) {
        offers.add(LATEST);
        if let Some(search) = &caller.own().snapshots {
            search.names().iter().for_each(|name| offers.add(name));
        }
    }

    fn explain(&self) -> Message {
        Message::new("snapshot.kind.name")
    }

    fn rest(&self) -> kind::Rest {
        kind::Rest::ButFlags
    }
}

/// A date.
#[derive(Debug)]
struct Moment;

impl Kind<SoulEdit> for Moment {
    /// The text. What it means depends on the time zone, which is read from a file.
    type Value = String;

    fn parse(&self, text: &str, _: &dyn Caller<SoulEdit>) -> Result<String, Fault> {
        let known = date::moment(
            text,
            &jiff::Timestamp::now().to_zoned_datetime(jiff::tz::TimeZone::UTC),
        );
        let unknown = || Fault::all(text, Message::new("snapshot.no-date"));
        known.map(|_| text.to_owned()).ok_or_else(unknown)
    }

    fn suggest(&self, _: &dyn Caller<SoulEdit>, offers: &mut Offers<'_>) {
        for example in ["yesterday", "last monday", "last week", "3 days ago"] {
            offers.add(example);
        }
    }

    fn explain(&self) -> Message {
        Message::new("snapshot.kind.date")
    }

    fn rest(&self) -> kind::Rest {
        kind::Rest::ButFlags
    }
}
