//! What lives as long as the plugin: settings and sessions.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::{Duration, SystemTime};

use souledit_core::clipboard::{Content, Room, Vault};
use souledit_core::common::state::{BlockColors, StateTable};
use souledit_core::engine::Memory;
use souledit_core::foreign::{Names, Others};
use souledit_core::history::Folder;
use souledit_core::snapshot::{Places, Search, ServerBackups};
use soulkit::command::Sender;
use soulkit::command::spec::{Familiar, Roots, Slashes, all, roots};
use soulkit::config::Current;
use soulkit::files::Problem;
use soulkit::records::OneRecord;

use crate::deletion::Records;
use crate::identities::{self, Identities};
use crate::schematic::Schematics;
use crate::session::{Saving, Sessions, SharedPresets, Slot};
use crate::settings::{FILE, Settings};
use crate::snapshot::Unpacking;
use crate::web::Transfers;
use crate::{COMMANDS, Handler, Shelf, SoulEdit, block_colors, blocks};

/// What clipboards take, unless the settings say otherwise.
#[derive(Clone, Copy, Debug)]
pub struct ClipboardRoom {
    /// Bytes of memory for all of them.
    pub memory: usize,
    /// Bytes on disk for each one.
    pub file: u64,
}

/// The bytes that all images take together while they are read: two of 4,096 x 4,096 pixels.
const PICTURES: usize = 128 << 20;

/// Settings and sessions.
#[derive(Debug)]
pub struct State {
    folder: PathBuf,
    settings: Arc<Current<Settings>>,
    colors: RwLock<Arc<BlockColors>>,
    /// What other plugins have added to patterns and masks.
    foreign: RwLock<Arc<Names>>,
    /// The sessions of all senders.
    pub sessions: Sessions,
    /// The memory of all clipboards.
    pub clipboards: Arc<Memory>,
    /// What clipboards take unless the settings say otherwise.
    room: ClipboardRoom,
    /// The blocks of edits such as `//move` that do not fit into the memory.
    copies: Arc<Vault>,
    saving: Mutex<SaveAll>,
    /// Under what the edits and deleted chunks of each world are noted.
    pub worlds: Identities,
    /// The chunks that were deleted.
    pub deleted: Records,
    /// The brushes saved for everybody.
    pub presets: OneRecord<SharedPresets>,
    /// Where archives of snapshots are unpacked.
    pub(crate) unpacking: Unpacking,
    /// The folder from which that of the snapshots counts.
    server: PathBuf,
    /// What comes from the web and goes there.
    pub(crate) transfers: Arc<Transfers>,
    /// The memory of all images that are read.
    pub(crate) pictures: Arc<Memory>,
    /// Who is at work on which schematic.
    pub(crate) schematics: Arc<Schematics>,
}

/// Sessions on their way to their files.
#[derive(Debug, Default)]
struct SaveAll {
    now: Option<Saving>,
    next: Vec<Arc<Slot>>,
    is_begun: bool,
}

impl State {
    /// Reads the settings from the plugin's folder. Wrong values keep their defaults. Touches
    /// files. The clipboards take so much `room` unless the settings say otherwise. The folder of the
    /// snapshots counts from `server`.
    pub fn open(folder: PathBuf, server: PathBuf, room: ClipboardRoom) -> (Self, Vec<Problem>) {
        let (settings, mut problems) = Current::<Settings>::open(folder.join(FILE));
        let (presets, problem) = OneRecord::open(folder.join("brushes.json"));
        problems.extend(problem);
        let clipboard_bytes = match settings.get().clipboard.memory_mb {
            0 => room.memory,
            mb => (mb as usize).saturating_mul(1 << 20),
        };
        let clipboards = Arc::new(Memory::new(clipboard_bytes));
        let copies = Vault::new(Folder::new(folder.join("temp/copies")));
        // One that stays does no harm: nobody reads it.
        let _ = copies.clear_but(None);
        let (worlds, problem) = Identities::open(folder.join(identities::FILE));
        problems.extend(problem);
        let state = Self {
            room,
            worlds,
            copies,
            saving: Mutex::default(),
            deleted: Records::new(folder.join("deleted-chunks.json")),
            presets,
            pictures: Arc::new(Memory::new(PICTURES)),
            schematics: Arc::default(),
            transfers: Arc::new(Transfers::new(folder.join("temp/web"))),
            unpacking: Unpacking::new(folder.join("temp/backups")),
            server,
            settings: Arc::new(settings),
            colors: RwLock::default(),
            foreign: RwLock::default(),
            sessions: Sessions::new(folder.join("sessions"), Arc::clone(&clipboards)),
            clipboards,
            folder,
        };
        state.sessions.limit_clipboards(state.max_file());
        problems.extend(state.read_colors());
        (state, problems)
    }

    /// The settings as they are now. Whoever keeps them does not see later changes.
    pub fn settings(&self) -> Arc<Settings> {
        self.settings.get()
    }

    /// Reads the settings again. If anything is wrong, the old ones stay. Touches files.
    pub fn reload(&self) -> Vec<Problem> {
        self.settings.reload()
    }

    /// The settings with their file, for whoever changes them there.
    pub const fn current(&self) -> &Arc<Current<Settings>> {
        &self.settings
    }

    /// Does what has to follow a change of the settings.
    pub fn settings_changed(&self) {
        self.sessions.limit_clipboards(self.max_file());
    }

    /// The colours of the blocks as they are now.
    pub fn colors(&self) -> Arc<BlockColors> {
        let colors = self.colors.read().unwrap_or_else(PoisonError::into_inner);
        Arc::clone(&colors)
    }

    /// Reads the table of measured colours again. Whatever is wrong or missing there gets the
    /// colours of maps. Touches files.
    pub fn read_colors(&self) -> Vec<Problem> {
        let (colors, problems) = block_colors::read(&self.folder);
        let mut now = self.colors.write().unwrap_or_else(PoisonError::into_inner);
        *now = Arc::new(colors);
        problems
    }

    /// What other plugins have added, for an edit in `world`. `None` if there is nothing.
    pub fn others(&self, world: &str) -> Option<Others> {
        let names = self.plugins();
        (!names.is_empty()).then(|| Others {
            names,
            world: world.into(),
        })
    }

    /// What other plugins have added.
    pub fn plugins(&self) -> Arc<Names> {
        let names = self.foreign.read().unwrap_or_else(PoisonError::into_inner);
        Arc::clone(&names)
    }

    /// Changes what other plugins have added. Edits that run keep what they have.
    pub fn change_others<T>(&self, change: impl FnOnce(&mut Names) -> T) -> T {
        let mut names = self.foreign.write().unwrap_or_else(PoisonError::into_inner);
        change(Arc::make_mut(&mut names))
    }

    /// What the settings and the table of colours name that the server does not have.
    pub fn unknown(&self, table: &StateTable) -> Vec<Problem> {
        let mut problems = blocks::unknown(&self.settings(), table);
        problems.extend(block_colors::unfit(&self.colors(), table));
        problems
    }

    /// The most bytes of a clipboard on disk.
    fn max_file(&self) -> u64 {
        match self.settings.get().clipboard.max_file_mb {
            0 => self.room.file,
            mb => u64::from(mb) << 20,
        }
    }

    /// The room for the next clipboard of a session, which replaces the one it has.
    pub fn room_for_clipboard(&self, slot: &Slot) -> Room {
        let old = slot.with(|session| session.clipboard().cloned());
        let old = old.as_ref().and_then(|old| old.clipboard.content().ok());
        Room {
            spare: old.map_or(0, Content::bytes),
            vault: Some(Arc::clone(slot.vault())),
            ..self.room_for_copies()
        }
    }

    /// The room for blocks that an edit takes along.
    pub fn room_for_copies(&self) -> Room {
        self.schematics.make_room(&self.clipboards);
        Room {
            memory: Arc::clone(&self.clipboards),
            spare: 0,
            vault: Some(Arc::clone(&self.copies)),
            max_file: self.max_file(),
        }
    }

    /// Whether [`save`](Self::save) has something to do.
    pub fn is_unsaved(&self, slot: &Slot) -> bool {
        slot.is_unsaved() || slot.vault().is_untidy() || self.copies.is_untidy()
    }

    /// Saves the sessions that have changed and deletes files that nobody uses any more. Goes on for
    /// a millisecond or two; `true` once all is done. After an error it goes on with the next session.
    /// Whoever calls it next goes on where the last one stopped. Touches files.
    pub fn save(&self, now: SystemTime) -> io::Result<bool> {
        let mut saving = self.saving.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(one) = &mut saving.now {
            let saved = self.sessions.go_on(one);
            if !matches!(saved, Ok(false)) {
                saving.now = None;
            }
            return saved.map(|_| false);
        }
        if saving.next.is_empty() && !saving.is_begun {
            saving.next = self.sessions.unsaved();
        }
        let next = saving.next.pop();
        saving.is_begun = next.is_some();
        saving.now = next.map(|slot| Sessions::saving(&slot, now));
        if saving.is_begun {
            return Ok(false);
        }
        self.copies.tidy();
        Ok(true)
    }

    /// The schematics as a sender with these permissions sees them.
    pub fn shelf(&self, sender: Sender, may: impl Fn(&str) -> bool) -> Shelf {
        Shelf::new(&self.folder, &self.settings().schematics, sender, may)
    }

    /// The images for brushes.
    pub fn images(&self) -> Shelf {
        Shelf::of_images(&self.folder, &self.settings().brush)
    }

    /// The snapshots of a world whose chunks lie in a folder, seen from that of the server.
    /// `server` says how those of the server are reached.
    pub fn snapshots(&self, world: &str, server: ServerBackups) -> Search {
        Search {
            folder: self.server.join(&self.settings().snapshots.folder),
            places: Places::new(world),
            server,
        }
    }

    /// The folder of the plugin.
    pub(crate) fn folder(&self) -> &Path {
        &self.folder
    }

    /// Ends the work of everybody on files, also what waits for a server in the web.
    pub fn stop_files(&self) {
        self.schematics.cancel_all();
    }

    /// The file for the commands that are typed; `None` if there shall be none.
    pub fn command_log(&self) -> Option<PathBuf> {
        let file = &self.settings().log.file;
        (!file.is_empty()).then(|| self.folder.join(file))
    }

    /// Writes a file in the plugin's folder. Touches files.
    pub fn write(&self, file: &str, text: &str) -> io::Result<()> {
        soulkit::files::write(&self.folder.join(file), text.as_bytes())
    }

    /// The folder with the texts an admin has changed.
    pub fn texts(&self) -> PathBuf {
        self.folder.join("lang")
    }

    /// The first words to register, without the slash the player types.
    pub fn roots(&self) -> Roots<SoulEdit, Handler> {
        let familiar = if self.settings().commands.familiar_names {
            Familiar::With
        } else {
            Familiar::Without
        };
        roots(all(COMMANDS), familiar, Slashes::OneOrTwo)
    }

    fn keep(&self) -> Duration {
        Duration::from_hours(24 * u64::from(self.settings().session.keep_days))
    }

    /// Reads the file of a session. Touches files.
    pub fn load_session(&self, slot: &Slot, now: SystemTime) -> io::Result<()> {
        self.sessions.load(slot, now, self.keep())
    }

    /// Makes the session of the console usable, deletes those nobody
    /// uses any more and brings the list of all edits up to date. Touches files.
    pub fn start(&self, now: SystemTime) -> io::Result<()> {
        self.load_session(&self.sessions.join(Sender::Console), now)?;
        self.sessions.sweep(now, self.keep())?;
        self.sessions.ledger().tidy()
    }
}
