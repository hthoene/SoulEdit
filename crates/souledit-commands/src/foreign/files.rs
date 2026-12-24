//! Schematics that other plugins load and save. One after the other for each plugin.

use std::fs::File;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use souledit_core::clipboard::HeldClipboard;
use souledit_core::format::{Format, LoadOrder, Loaded, Loading, MOST_UNPACKED, SchematicFile};
use soulkit::message::{Message, Tone};

use super::{About, Around, Plugin, Refused};
use crate::limits::{Limit, UNLIMITED};
use crate::schematic::{
    Asker, Opened, Running, Save, Saved, SchematicName, Schematics, Shelf, failed, order, remarks,
    told, with_extension,
};
use crate::session::Sender;

/// What stands before the name of a file in the folder of the plugin itself.
const OWN: &str = "own:";
/// The most bytes of a schematic that comes with the call. The server lets a call of 1 MiB through,
/// and it holds a little more than this.
pub const MOST_BYTES: usize = 1_000_000;
/// The format of new files.
const DEFAULT: &str = "sponge.3";

/// Where a schematic comes from.
#[derive(Clone, Debug)]
pub enum Source {
    /// A file, with or without its extension.
    File(String),
    /// Its content.
    Bytes(Vec<u8>),
}

/// How a clipboard is saved.
#[derive(Clone, Debug)]
pub struct SaveRequest {
    /// Its name.
    pub name: String,
    /// The file, with or without its extension.
    pub file: String,
    /// The name of the format.
    pub format: Option<String>,
    /// Whether an old file is replaced.
    pub overwrite: bool,
}

/// What an order has brought about besides changes of the world.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    /// The clipboard.
    pub clipboard: Option<About>,
    /// The file, as a call would name it.
    pub file: Option<String>,
    /// What did not come along.
    pub remarks: Vec<Message>,
}

/// How work on a file has ended.
#[derive(Debug)]
pub enum Filed {
    /// It is loaded or saved. A clipboard is there to be [kept](super::Clipboards::keep).
    Done(Found, Option<(String, HeldClipboard)>),
    /// Somebody has cancelled it.
    Cancelled,
    /// It cannot be done.
    Failed(Message),
}

/// A file on its way into a clipboard or out of one.
pub struct FileWork {
    who: Sender,
    all: Arc<Schematics>,
    /// Between the first step and the last one, unless a [`Save`] has it.
    running: Option<Running>,
    is_begun: bool,
    is_cancelled: Arc<AtomicBool>,
    stage: Stage,
}

type Open = Box<dyn FnOnce(Box<dyn SchematicFile>) -> LoadOrder + Send>;

enum Stage {
    Find(Shelf, SchematicName, Named, Open),
    Bytes(Vec<u8>, Named, Open),
    Load(Box<Loading>, Named),
    Prepare(Box<Saved>, Named),
    Save(Box<Save>, Named),
    Over,
}

/// The names of what is loaded or saved.
struct Named {
    clipboard: String,
    /// What stands before the name of the file.
    before: &'static str,
    file: Option<String>,
}

impl std::fmt::Debug for FileWork {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FileWork")
            .field("who", &self.who)
            .finish_non_exhaustive()
    }
}

impl Around<'_> {
    /// The schematics that a name counts from, and the name in there. `home` is the folder of the
    /// plugin itself, if it has one that can be reached.
    fn shelf(
        &self,
        file: &str,
        home: Option<&Path>,
    ) -> Result<(Shelf, SchematicName, &'static str), Refused> {
        let settings = self.state.settings();
        let (shelf, name, before) = match file.strip_prefix(OWN) {
            Some(name) => {
                let home = home.ok_or_else(|| {
                    let what =
                        "a plugin whose folder SoulEdit cannot reach has no files of its own";
                    Refused::Wrong("file", what.to_owned())
                })?;
                let shelf = Shelf::of_plugin(home.to_owned(), &settings.schematics);
                (shelf, name, OWN)
            }
            // As the console sees them: all.
            None => (self.state.shelf(Sender::Console, |_| true), file, ""),
        };
        let name = SchematicName::parse(name).map_err(Refused::BadFile)?;
        Ok((shelf, name, before))
    }

    /// Loads a schematic into a clipboard. Touches no file yet.
    pub fn load(
        &self,
        plugin: &Plugin,
        name: String,
        source: Source,
        home: Option<&Path>,
    ) -> Result<FileWork, Refused> {
        self.clipboards.check_room(plugin, &name)?;
        let limits = self.default_limits();
        let asker = Asker {
            host: self.host,
            state: self.state,
            settings: &self.state.settings(),
            limits,
        };
        let tables = (&self.tables.states, &self.tables.biomes);
        let room = self.state.room_for_copies();
        let order = order(asker, tables, room, limits.get(Limit::Entities));
        let open: Open = Box::new(move |file| {
            let opened = Opened {
                file,
                max_unpacked: MOST_UNPACKED,
                without_commands: false,
            };
            order(opened, limits.get(Limit::Clipboard))
        });
        let mut named = Named {
            clipboard: name,
            before: "",
            file: None,
        };
        let stage = match source {
            Source::Bytes(bytes) if bytes.len() > MOST_BYTES => {
                let what = format!("a schematic in a call has at most {MOST_BYTES} bytes");
                return Err(Refused::Limit(what, Some(MOST_BYTES as u64)));
            }
            Source::Bytes(bytes) => Stage::Bytes(bytes, named, open),
            Source::File(file) => {
                let (shelf, file, before) = self.shelf(&file, home)?;
                named.before = before;
                Stage::Find(shelf, file, named, open)
            }
        };
        Ok(self.work(plugin, stage))
    }

    /// Saves a clipboard into a file. Touches no file yet.
    pub fn save(
        &self,
        plugin: &Plugin,
        request: SaveRequest,
        home: Option<&Path>,
    ) -> Result<FileWork, Refused> {
        let format = request.format.as_deref().unwrap_or(DEFAULT);
        let format = Format::named(format).filter(|format| format.is_written());
        let format = format.ok_or_else(|| {
            let what = "nobody can write this format".to_owned();
            Refused::Wrong("format", what)
        })?;
        let (shelf, file, before) = self.shelf(&request.file, home)?;
        let held = (self.clipboards).held(plugin, &request.name, self.now_ms)?;
        let saved = Saved {
            key: with_extension(&file.text(), format),
            shelf,
            held,
            room: self.state.room_for_copies(),
            format,
            states: Arc::clone(&self.tables.states),
            biomes: Arc::clone(&self.tables.biomes),
            force: request.overwrite,
            most: (UNLIMITED, UNLIMITED),
        };
        let named = Named {
            clipboard: request.name,
            before,
            file: Some(saved.key.clone()),
        };
        Ok(self.work(plugin, Stage::Prepare(Box::new(saved), named)))
    }

    fn work(&self, plugin: &Plugin, stage: Stage) -> FileWork {
        FileWork {
            who: plugin.sender(),
            all: Arc::clone(&self.state.schematics),
            running: None,
            is_begun: false,
            is_cancelled: Arc::default(),
            stage,
        }
    }
}

/// Fails if the folder of a plugin is not there: nobody else makes it.
fn check_folder(shelf: &Shelf, named: &Named) -> Result<(), Message> {
    if named.before == OWN && !shelf.folder.is_dir() {
        let what = Message::new("schematic.no-folder-of-plugin");
        return Err(what.tone(Tone::Error));
    }
    Ok(())
}

impl FileWork {
    /// Ends the work with its next step once it is `true`.
    pub fn cancelling(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.is_cancelled)
    }

    /// Goes on for a millisecond or two; answers at the end. Touches files.
    pub fn step(&mut self) -> Option<Filed> {
        let ended = if self.is_cancelled.load(Relaxed) {
            Filed::Cancelled
        } else {
            match self.go_on().transpose()? {
                Ok(done) => done,
                Err(what) => Filed::Failed(what),
            }
        };
        // The next one of the plugin may begin, and nothing is left of a file that is not whole.
        self.stage = Stage::Over;
        self.running = None;
        Some(ended)
    }

    fn go_on(&mut self) -> Result<Option<Filed>, Message> {
        if !std::mem::replace(&mut self.is_begun, true) {
            self.running = Some(self.all.begin(self.who)?);
        }
        self.stage = match std::mem::replace(&mut self.stage, Stage::Over) {
            Stage::Find(shelf, name, named, open) => {
                check_folder(&shelf, &named)?;
                let (key, path) = shelf.find(&name, None)?;
                let file = File::open(path).map_err(|error| failed(&error))?;
                let named = Named {
                    file: Some(key),
                    ..named
                };
                begin(open(Box::new(file)), named)?
            }
            Stage::Bytes(bytes, named, open) => begin(open(Box::new(Cursor::new(bytes))), named)?,
            Stage::Load(mut loading, named) => {
                match loading.step().map_err(|error| told(&error))? {
                    Some(loaded) => return Ok(Some(named.loaded(loaded))),
                    None => Stage::Load(loading, named),
                }
            }
            Stage::Prepare(saved, named) => {
                check_folder(&saved.shelf, &named)?;
                let running = self.running.take();
                let running = running.ok_or_else(|| Message::new("schematic.busy"))?;
                Stage::Save(Box::new(Save::new(*saved, &self.all, running)), named)
            }
            Stage::Save(mut save, named) => match save.go_on()? {
                Some(lines) => return Ok(Some(named.saved(lines))),
                None => Stage::Save(save, named),
            },
            Stage::Over => return Ok(Some(Filed::Done(Found::default(), None))),
        };
        Ok(None)
    }
}

fn begin(order: LoadOrder, named: Named) -> Result<Stage, Message> {
    let loading = Loading::new(order).map_err(|error| told(&error))?;
    Ok(Stage::Load(Box::new(loading), named))
}

impl Named {
    fn file(&self) -> Option<String> {
        let file = self.file.as_ref();
        file.map(|file| format!("{}{file}", self.before))
    }

    fn loaded(self, loaded: Loaded) -> Filed {
        let remarks = remarks(&loaded);
        let held = HeldClipboard::new(Arc::new(loaded.clipboard));
        let found = Found {
            clipboard: Some(About::of(&self.clipboard, &held)),
            file: self.file(),
            remarks,
        };
        Filed::Done(found, Some((self.clipboard, held)))
    }

    /// The first line says that it is done.
    fn saved(self, lines: Vec<Message>) -> Filed {
        let found = Found {
            clipboard: None,
            file: self.file(),
            remarks: lines.into_iter().skip(1).collect(),
        };
        Filed::Done(found, None)
    }
}

/// The folder of a plugin beside that of `SoulEdit`, if its id can be the name of one.
pub fn home_of(plugins: &Path, plugin: &Plugin) -> Option<PathBuf> {
    let name = SchematicName::parse(plugin.id()).ok()?;
    let is_one = !plugin.id().contains('/');
    is_one.then(|| plugins.join(name.text()))
}
