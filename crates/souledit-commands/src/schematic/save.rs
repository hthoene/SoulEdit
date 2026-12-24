//! `/schem save`: writes the clipboard into a file.

use std::fs::{self, File};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use souledit_core::clipboard::{HeldClipboard, Missing, Room};
use souledit_core::common::biome::BiomeTable;
use souledit_core::common::state::StateTable;
use souledit_core::format::{Format, FormatError, SaveOrder, Saving};
use soulkit::arguments;
use soulkit::command::{Preset, Required, Switch};
use soulkit::message::{Message, Tone};

use super::name::{FileName, SchematicName, with_extension};
use super::{
    FormatName, GROUP, Running, Schematics, Shelf, failed, owners, sorted, told, writable,
};
use crate::edit::file_size;
use crate::clipboard::held;
use crate::edit::grouped;
use crate::limits::{Limit, UNLIMITED};
use crate::{Command, Outcome, SoulEdit, Task};

/// The format of new files.
const DEFAULT: &str = "sponge.3";

arguments! {
    struct Input for SoulEdit {
        name: SchematicName = Required(FileName),
        format: String = Preset(FormatName, DEFAULT, "schem-save-format", "The format of the files that //schem save writes."),
        force: bool = Switch('f'),
    }
}

/// A clipboard on its way into a file.
pub(crate) struct Save {
    what: Saved,
    all: Arc<Schematics>,
    running: Running,
    stage: Stage,
}

/// What is saved and where.
pub(crate) struct Saved {
    pub shelf: Shelf,
    pub key: String,
    pub held: HeldClipboard,
    /// For the blocks of a clipboard that stands at an angle.
    pub room: Room,
    pub format: &'static Format,
    pub states: Arc<StateTable>,
    pub biomes: Arc<BiomeTable>,
    /// Whether an old file is replaced.
    pub force: bool,
    /// Files and megabytes of the player.
    pub most: (u64, u64),
}

enum Stage {
    Begin,
    Write(Box<Saving>, Part),
    Over,
}

/// The new file until it gets its name. Deleted unless it does.
struct Part {
    file: Arc<File>,
    path: PathBuf,
    to: PathBuf,
}

impl Drop for Part {
    fn drop(&mut self) {
        // Gone already if it has got its name.
        let _ = fs::remove_file(&self.path);
    }
}

/// Writes no more than the player may.
pub(super) struct Limited {
    pub file: Arc<File>,
    pub left: u64,
}

/// The player's files would take too much of the disk.
#[derive(Debug)]
struct Full;

impl std::fmt::Display for Full {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("max-schematic-mb")
    }
}

impl std::error::Error for Full {}

pub(super) fn is_full(error: &(dyn std::error::Error + Send + Sync + 'static)) -> bool {
    error.is::<Full>()
}

impl Write for Limited {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let length = bytes.len() as u64;
        if length > self.left {
            return Err(io::Error::other(Full));
        }
        let written = (&*self.file).write(bytes)?;
        self.left -= written as u64;
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        (&*self.file).flush()
    }
}

pub const COMMAND: Command = Command::with(&["save"], "souledit.schematic.save", |given, call| {
        let input = Input::read(given)?;
        let (name, format) = sorted(
            input.name,
            Some(input.format),
            SchematicName::text,
            SchematicName::parse,
        )?;
        let format = format.filter(|format| format.is_written());
        let format = format.ok_or_else(|| Message::new("schematic.save.only-read").arg(writable()))?;
        let held = held(call)?;
        let context = call.context()?;
        let limits = call.limits();
        // A copy fills it that may still wait for its turn.
        let is_coming = matches!(held.clipboard.content(), Err(Missing::Pending));
        if is_coming {
            call.may_wait(call.sender)?;
        }
        let shelf = call.shelf();
        let key = with_extension(&shelf.key(&name)?, format);
        let running = call.state.schematics.begin(call.sender)?;
        let what = Saved {
                shelf,
                key,
                held,
                room: call.state.room_for_copies(),
                format,
                states: Arc::clone(&context.states),
                biomes: Arc::clone(&context.biomes),
                force: input.force,
                most: (limits.get(Limit::Schematics), limits.get(Limit::SchematicMb)),
        };
        let save = Save::new(what, &call.state.schematics, running);
        Ok(Outcome::Work {
            task: Box::new(save),
            after_edits: is_coming,
        })
    })
.within(&GROUP)
.text("schematic.save")
.takes(Input::PARAMS);

impl Saved {
    /// Checks that the file may be written and answers how many bytes it may have.
    fn check(&self, all: &Schematics, to: &Path) -> Result<u64, Message> {
        let wrong = |what: Message| what.tone(Tone::Error);
        let old = match fs::metadata(to) {
            Err(error) if error.kind() == ErrorKind::NotFound => None,
            old => Some(old.map_err(|error| failed(&error))?),
        };
        let shown = self.shelf.shown(&self.key);
        if old.as_ref().is_some_and(|old| !old.is_file()) {
            return Err(wrong(Message::new("schematic.save.folder").arg(shown)));
        }
        let (most_files, most_mb) = self.most;
        let work = |known: &mut owners::Known| {
            if old.is_some() && !self.shelf.may_change(&self.key, known) {
                return Err(wrong(Message::new("schematic.not-yours").arg(shown)));
            }
            if old.is_some() && !self.force {
                return Err(wrong(Message::new("schematic.save.exists").arg(shown)));
            }
            let is_limited = most_files != UNLIMITED || most_mb != UNLIMITED;
            let Some(owner) = self.shelf.owner.as_ref().filter(|_| is_limited) else {
                return Ok(UNLIMITED);
            };
            let (files, bytes) = owners::used(known, &self.shelf.folder, owner, &self.key);
            if files >= most_files {
                let what = Message::new("schematic.save.many-files");
                return Err(wrong(what.arg(grouped(most_files))));
            }
            Ok(most_mb.saturating_mul(1 << 20).saturating_sub(bytes))
        };
        let checked = all.owners.with(&self.shelf.folder, work);
        checked.map_err(|error| failed(&error))?
    }

    fn told(&self, error: &FormatError) -> Message {
        if let FormatError::Io(error) = error
            && error.get_ref().is_some_and(is_full)
        {
            let what = Message::new("schematic.save.many-bytes").arg(grouped(self.most.1));
            return what.tone(Tone::Error);
        }
        told(error)
    }
}

impl Save {
    pub(crate) fn new(what: Saved, all: &Arc<Schematics>, running: Running) -> Self {
        Self {
            what,
            all: Arc::clone(all),
            running,
            stage: Stage::Begin,
        }
    }

    /// Goes on for a millisecond or two. At the end the first line says that it is done.
    pub(crate) fn go_on(&mut self) -> Result<Option<Vec<Message>>, Message> {
        self.running.check()?;
        match std::mem::replace(&mut self.stage, Stage::Over) {
            Stage::Begin => {
                let (saving, part) = self.begin()?;
                self.stage = Stage::Write(Box::new(saving), part);
                Ok(None)
            }
            Stage::Write(mut saving, part) => {
                let Some(file) = saving.step().map_err(|error| self.what.told(&error))? else {
                    self.stage = Stage::Write(saving, part);
                    return Ok(None);
                };
                drop(file);
                self.finish(&part, saving.block_count()).map(Some)
            }
            Stage::Over => Ok(Some(Vec::new())),
        }
    }

    fn begin(&self) -> Result<(Saving, Part), Message> {
        let what = &self.what;
        let to = what.shelf.path(&what.key)?;
        if !self.running.write(&to) {
            return Err(Message::new("schematic.save.written").tone(Tone::Error));
        }
        let left = what.check(&self.all, &to)?;
        let part = create(to).map_err(|error| failed(&error))?;
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
        let saving = Saving::new(SaveOrder {
            file: Box::new(Limited {
                file: Arc::clone(&part.file),
                left,
            }),
            format: what.format,
            held: what.held.clone(),
            states: Arc::clone(&what.states),
            biomes: Arc::clone(&what.biomes),
            room: what.room.clone(),
            time_ms: now.map_or(0, |now| i64::try_from(now.as_millis()).unwrap_or(i64::MAX)),
        });
        Ok((saving.map_err(|error| what.told(&error))?, part))
    }

    /// Gives the file its name.
    fn finish(&self, part: &Part, blocks: u64) -> Result<Vec<Message>, Message> {
        let what = &self.what;
        let shown = what.shelf.shown(&what.key);
        if !what.force && part.to.exists() {
            let error = Message::new("schematic.save.exists").arg(shown);
            return Err(error.tone(Tone::Error));
        }
        // Otherwise the name could reach the disk before the content does.
        let bytes = part.file.sync_all().and_then(|()| part.file.metadata());
        let bytes = bytes.map_err(|error| failed(&error))?.len();
        fs::rename(&part.path, &part.to).map_err(|error| failed(&error))?;
        let mark = |known: &mut owners::Known| match &what.shelf.owner {
            Some(owner) => known.insert(what.key.clone(), owner.clone()),
            None => known.remove(&what.key),
        };
        let marked = self.all.owners.with(&what.shelf.folder, mark);
        let content = what.held.clipboard.content();
        let mut lines = vec![
            Message::new("schematic.save.done")
                .arg(shown)
                .arg(grouped(blocks))
                .arg(what.format.name())
                .arg(file_size(bytes)),
        ];
        let has = content.map_or((false, 0), |c| (c.has_biomes(), c.entity_count()));
        if has.0 && !what.format.keeps_biomes {
            lines.push(Message::new("schematic.save.no-biomes").tone(Tone::Error));
        }
        if has.1 > 0 && !what.format.keeps_entities {
            let left_out = Message::new("schematic.save.no-entities").arg(grouped(has.1));
            lines.push(left_out.tone(Tone::Error));
        }
        lines.extend(marked.err().map(|error| failed(&error)));
        Ok(lines)
    }
}

/// A new file beside the one that is meant. What a crash has left there is replaced.
fn create(to: PathBuf) -> io::Result<Part> {
    if let Some(folder) = to.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut path = to.clone().into_os_string();
    path.push(".part");
    let path = PathBuf::from(path);
    match fs::remove_file(&path) {
        Err(error) if error.kind() != ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let file = Arc::new(File::create_new(&path)?);
    Ok(Part { file, path, to })
}

impl Task for Save {
    fn step(&mut self) -> Option<Vec<Message>> {
        self.go_on().unwrap_or_else(|what| Some(vec![what]))
    }
}
