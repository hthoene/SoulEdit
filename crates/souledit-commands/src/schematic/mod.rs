//! Commands for schematics: buildings as files.

mod name;
mod owners;
mod reading;
mod several;
mod shelf;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};

use souledit_core::common::harmless;
use souledit_core::format::{Format, FormatError, Loading};
use souledit_core::upgrade::{UpgradeRoom, Upgraders};
use soulkit::area;
use soulkit::command::caller::Caller;
use soulkit::command::suggest::Offers;
use soulkit::command::{Fault, Kind};
use soulkit::config::{Rule, Text, Value};
use soulkit::message::{Message, Tone};

use crate::edit::grouped;
use crate::session::Sender;
use crate::web::{Stop, Turn};
use crate::{Command, Failure, Group, Host, SoulEdit, settings};

pub use list::quoted;
pub use name::{FileOrFolder, SchematicName};
pub(crate) use name::{format_of, with_extension};
pub(crate) use reading::{
    Asker, Opened, Order, Reading, Source, Unread, lost_commands, order, remarks,
};
pub(crate) use save::{Save, Saved};
pub(crate) use several::Several;
pub use shelf::Shelf;

use name::{FolderName, is_format, writable};
use owners::Owners;
use reading::InMemory;

area! { Command: clear, delete, download, formats, list, load, loadall, r#move, save, share, unload }

/// `/schem …`
static GROUP: Group = Group::new(&["schem", "schematic"]);

/// The permission to change files of others.
const CHANGE_OTHERS: &str = "souledit.schematic.overwrite";
/// The permission to use the folders of others.
const SEE_OTHERS: &str = "souledit.schematic.others";

/// What all commands of this area share while the plugin runs.
#[derive(Debug, Default)]
pub struct Schematics {
    owners: Owners,
    /// Who loads or saves a file.
    running: Mutex<HashMap<Sender, Work>>,
    upgrades: Arc<UpgradeRoom>,
    in_memory: InMemory,
}

/// What somebody does with a file.
#[derive(Debug, Default)]
struct Work {
    /// The file that is written.
    written: Option<PathBuf>,
    stop: Arc<Stop>,
}

/// Somebody loads or saves a file as long as this exists.
#[derive(Debug)]
pub(crate) struct Running {
    all: Arc<Schematics>,
    who: Sender,
    stop: Arc<Stop>,
    /// The place among the transfers of all players, once it needs one.
    turn: OnceLock<Weak<Turn>>,
}

impl Schematics {
    fn running(&self) -> MutexGuard<'_, HashMap<Sender, Work>> {
        self.running.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Everybody works on one file at a time, so that nobody fills memory and disk with many.
    pub(crate) fn begin(self: &Arc<Self>, who: Sender) -> Result<Running, Message> {
        let mut running = self.running();
        if running.contains_key(&who) {
            return Err(Message::new("schematic.busy"));
        }
        let work = Work::default();
        let stop = Arc::clone(&work.stop);
        running.insert(who, work);
        drop(running);
        Ok(Running {
            all: Arc::clone(self),
            who,
            stop,
            turn: OnceLock::new(),
        })
    }

    /// Ends the loading or saving of somebody, who is told that by the task. `false` if there is
    /// none.
    pub(crate) fn cancel(&self, whose: Sender) -> bool {
        let stop = self
            .running()
            .get(&whose)
            .map(|work| Arc::clone(&work.stop));
        stop.inspect(|stop| stop.stop()).is_some()
    }

    /// Ends all of them.
    pub(crate) fn cancel_all(&self) {
        let all: Vec<_> = self.running().keys().copied().collect();
        for whose in all {
            self.cancel(whose);
        }
    }

    /// Who upgrades files of older versions; `None` if they are not wanted.
    pub(crate) fn upgraders(
        &self,
        host: &dyn Host,
        settings: &settings::Schematics,
        is_wanted: bool,
    ) -> Option<Upgraders> {
        let by = host.upgrade().filter(|_| is_wanted)?;
        self.upgrades
            .limit((settings.upgrade_memory_mb as usize) << 20);
        Some(Upgraders {
            by,
            workers: match settings.upgrade_workers {
                0 => usize::MAX,
                count => count as usize,
            },
            room: Arc::clone(&self.upgrades),
        })
    }
}

impl Running {
    /// Fails once the work is cancelled.
    pub(crate) fn check(&self) -> Result<(), Message> {
        if self.stop.is_stopped() {
            return Err(Message::new("schematic.cancelled").tone(Tone::Error));
        }
        Ok(())
    }

    /// Says that the work is to end.
    pub(crate) fn stop(&self) -> Arc<Stop> {
        Arc::clone(&self.stop)
    }

    /// The place among the transfers of all players: one for all files of the work, which come one
    /// after the other. It is free again when nobody has it any more.
    pub(crate) fn turn(
        &self,
        begin: impl FnOnce() -> Result<Turn, Message>,
    ) -> Result<Arc<Turn>, Message> {
        if let Some(turn) = self.turn.get().and_then(Weak::upgrade) {
            return Ok(turn);
        }
        let turn = Arc::new(begin()?);
        let _ = self.turn.set(Arc::downgrade(&turn));
        Ok(turn)
    }

    /// Keeps others from writing the same file. `false` if somebody does.
    fn write(&self, path: &std::path::Path) -> bool {
        let mut running = self.all.running();
        let is_free = running
            .values()
            .all(|work| work.written.as_deref() != Some(path));
        if is_free {
            running.entry(self.who).or_default().written = Some(path.to_owned());
        }
        is_free
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.all.running().remove(&self.who);
    }
}

/// The name of a format.
#[derive(Debug)]
struct FormatName;

impl Kind<SoulEdit> for FormatName {
    type Value = String;

    /// Whether there is such a format is only known with the argument beside it.
    fn parse(&self, text: &str, _: &dyn Caller<SoulEdit>) -> Result<String, Fault> {
        Ok(text.to_owned())
    }

    fn suggest(&self, caller: &dyn Caller<SoulEdit>, offers: &mut Offers<'_>) {
        if offers.earlier("name").is_some_and(is_format) {
            name::offer(caller, offers, false);
        } else {
            name::formats().for_each(|format| offers.add(format));
        }
    }

    fn explain(&self) -> Message {
        Message::new("schematic.kind.format").arg(name::formats().collect::<Vec<_>>().join(", "))
    }
}

/// As the format of new files.
impl Rule for FormatName {
    type Value = String;

    fn read(&self, value: &Value<'_>) -> Result<String, Message> {
        let named = value.as_str().and_then(Format::named);
        let written = named.filter(|format| format.is_written());
        let name = written.map(|format| format.name().to_owned());
        name.ok_or_else(|| Message::new("common.not-in-list").arg(writable()))
    }

    fn write(&self, text: &String) -> String {
        Text.write(text)
    }
}

/// The two arguments of loading and saving, which may also be typed the other way round. `text`
/// and `parse` tell how a name is typed.
fn sorted<N>(
    name: N,
    format: Option<String>,
    text: fn(&N) -> String,
    parse: fn(&str) -> Result<N, Message>,
) -> Result<(N, Option<&'static Format>), Failure> {
    let Some(format) = format else {
        return Ok((name, None));
    };
    if let Some(format) = Format::named(&format) {
        return Ok((name, Some(format)));
    }
    let first = Format::named(&text(&name)).ok_or_else(|| no_format(&format))?;
    Ok((parse(&format)?, Some(first)))
}

/// There is no format with this name.
fn no_format(text: &str) -> Message {
    let known = name::formats().collect::<Vec<_>>().join(", ");
    Message::new("schematic.no-format").arg(text).arg(known)
}

/// What went wrong with a file.
pub(crate) fn told(error: &FormatError) -> Message {
    let what = match error {
        FormatError::Io(error) => return failed(error),
        FormatError::Damaged => Message::new("schematic.damaged"),
        FormatError::Unknown => Message::new("schematic.unknown"),
        FormatError::Unread(format) => Message::new("schematic.unread").arg(*format),
        FormatError::Other(format) => Message::new("schematic.other-format").arg(format.name()),
        FormatError::NoBlocks => Message::new("schematic.no-blocks"),
        FormatError::TooLarge { volume, most } => Message::new("schematic.too-large")
            .arg(grouped(*volume))
            .arg(grouped(*most)),
        FormatError::TooManyStates { most } => {
            Message::new("schematic.many-states").arg(grouped((*most).into()))
        }
        FormatError::TooManyBlockEntities { most } => {
            Message::new("schematic.many-block-entities").arg(grouped(*most))
        }
        FormatError::MemoryFull => Message::new("schematic.memory-full"),
        FormatError::DiskFull => Message::new("schematic.disk-full"),
        FormatError::TooOld(version) => Message::new("schematic.too-old").arg(version.0),
        FormatError::NotUpgraded => Message::new("schematic.not-upgraded"),
        FormatError::UpgradeDenied => Message::new("schematic.upgrade-denied"),
        FormatError::UpgradeTooLarge => Message::new("schematic.upgrade-too-large"),
        FormatError::UpgradeRefused(why) => {
            Message::new("schematic.upgrade-refused").arg(harmless(why))
        }
        FormatError::NoRoom => Message::new("schematic.no-room"),
        FormatError::NoContent(_) => Message::new("schematic.no-content"),
    };
    what.tone(Tone::Error)
}

/// How far the upgrade of a file is.
pub(crate) fn upgraded(loading: &Loading) -> Option<Message> {
    let [done, all] = loading.upgraded()?;
    let percent = done * 100 / all.max(1);
    Some(Message::new("schematic.load.upgrading").arg(percent))
}

/// What the system says about a file.
pub(crate) fn failed(error: &io::Error) -> Message {
    Message::new("schematic.failed")
        .arg(error.to_string())
        .tone(Tone::Error)
}
