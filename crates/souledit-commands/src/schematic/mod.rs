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
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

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
use crate::{Command, Failure, Group, Host, SoulEdit, settings};

pub use list::quoted;
pub(crate) use name::with_extension;
pub use name::{FileOrFolder, SchematicName};
pub(crate) use reading::{Asker, Order, Reading, Source, Unread, order, remarks};
pub(crate) use save::{Save, Saved};
pub(crate) use several::Several;
pub use shelf::Shelf;

use name::{FolderName, is_format, writable};
use owners::Owners;
use reading::InMemory;

area! { Command: clear, delete, formats, list, load, loadall, r#move, save, unload }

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
    is_cancelled: Arc<AtomicBool>,
}

/// Somebody loads or saves a file as long as this exists.
#[derive(Debug)]
pub(crate) struct Running {
    all: Arc<Schematics>,
    who: Sender,
    is_cancelled: Arc<AtomicBool>,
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
        let is_cancelled = Arc::clone(&work.is_cancelled);
        running.insert(who, work);
        drop(running);
        Ok(Running {
            all: Arc::clone(self),
            who,
            is_cancelled,
        })
    }

    /// Ends the loading or saving of somebody, who is told that by the task. `false` if there is
    /// none.
    pub(crate) fn cancel(&self, whose: Sender) -> bool {
        let running = self.running();
        let work = running.get(&whose);
        work.inspect(|work| work.is_cancelled.store(true, Relaxed))
            .is_some()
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
        if self.is_cancelled.load(Relaxed) {
            return Err(Message::new("schematic.cancelled").tone(Tone::Error));
        }
        Ok(())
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

/// The two arguments of loading and saving, which may also be typed the other way round.
fn sorted(
    name: SchematicName,
    format: Option<String>,
) -> Result<(SchematicName, Option<&'static Format>), Failure> {
    let Some(format) = format else {
        return Ok((name, None));
    };
    if let Some(format) = Format::named(&format) {
        return Ok((name, Some(format)));
    }
    let first = Format::named(&name.text()).ok_or_else(|| no_format(&format))?;
    let name = SchematicName::parse(&format)?;
    Ok((name, Some(first)))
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
