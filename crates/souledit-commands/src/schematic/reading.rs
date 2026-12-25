//! Reads the blocks of schematics that are among the clipboards of somebody. Place and size are known
//! from the outline of the file; the blocks come when they are needed.

use std::collections::VecDeque;
use std::fs::File;
use std::io::ErrorKind;
use std::sync::{Arc, Mutex, PoisonError, Weak};

use souledit_core::clipboard::{Clipboard, Missing, Room};
use souledit_core::common::biome::BiomeTable;
use souledit_core::common::state::StateTable;
use souledit_core::engine::Memory;
use souledit_core::format::{
    FormatError, LoadOrder, Loaded, Loading, MOST_UNPACKED, SchematicFile,
};
use soulkit::message::{Message, Tone};

use super::{Schematics, Shelf, failed, told, upgraded};
use crate::edit::grouped;
use crate::limits::{Limit, Limits};
use crate::session::{FromFile, Stamp};
use crate::settings::Settings;
use crate::{Call, Host, State};

/// A file to read.
#[derive(Debug)]
pub(crate) struct Opened {
    pub file: Box<dyn SchematicFile>,
    /// The most bytes of it once it is unpacked.
    pub max_unpacked: u64,
    /// Whether everything in it that could run commands stays out.
    pub without_commands: bool,
}

impl<F: SchematicFile + 'static> From<F> for Opened {
    /// One that does not come from the web.
    fn from(file: F) -> Self {
        Self {
            file: Box::new(file),
            max_unpacked: MOST_UNPACKED,
            without_commands: false,
        }
    }
}

/// Makes the order to read a file that may have so many blocks.
pub(crate) type Order = Box<dyn Fn(Opened, u64) -> LoadOrder + Send>;

/// For whom a file is read.
#[derive(Clone, Copy)]
pub(crate) struct Asker<'a> {
    pub host: &'a dyn Host,
    pub state: &'a State,
    pub settings: &'a Settings,
    pub limits: Limits,
}

impl<'a> From<&'a Call<'_>> for Asker<'a> {
    fn from(call: &'a Call<'_>) -> Self {
        Self {
            host: call.host,
            state: call.state,
            settings: &call.settings,
            limits: call.limits(),
        }
    }
}

/// Orders with the limits of somebody, for clipboards that lie in `room` and may have so many
/// entities.
pub(crate) fn order(
    asker: Asker<'_>,
    (states, biomes): (&Arc<StateTable>, &Arc<BiomeTable>),
    room: Room,
    max_entities: u64,
) -> Order {
    let (states, biomes) = (Arc::clone(states), Arc::clone(biomes));
    let max_block_entities = asker.limits.get(Limit::BlockEntities);
    let settings = &asker.settings.schematics;
    let upgraders = (asker.state.schematics).upgraders(asker.host, settings, settings.load_older);
    Box::new(move |opened, max_volume| LoadOrder {
        file: opened.file,
        max_unpacked: opened.max_unpacked,
        without_commands: opened.without_commands,
        format: None,
        states: Arc::clone(&states),
        biomes: Arc::clone(&biomes),
        room: room.clone(),
        max_volume,
        max_block_entities,
        max_entities,
        upgraders: upgraders.clone(),
    })
}

/// What it takes to read any of them.
pub(crate) struct Source {
    pub shelf: Shelf,
    pub all: Arc<Schematics>,
    pub order: Order,
    /// The largest volume.
    pub max_volume: u64,
}

impl Source {
    /// For a sender, with their limits.
    pub fn new(call: &Call<'_>, room: Room) -> Result<Self, Message> {
        let (limits, context) = (call.limits(), call.context()?);
        Ok(Self {
            shelf: call.shelf(),
            all: Arc::clone(&call.state.schematics),
            order: order(
                call.into(),
                (&context.states, &context.biomes),
                room,
                limits.get(Limit::Entities),
            ),
            max_volume: limits.get(Limit::Clipboard),
        })
    }
}

/// The blocks of a schematic on their way into its clipboard.
pub(crate) struct Reading {
    file: Arc<FromFile>,
    clipboard: Arc<Clipboard>,
    loading: Option<Box<Loading>>,
}

/// Why there are no blocks.
pub(crate) enum Unread {
    /// The file is not what it was, or cannot be read. It is of no use from now on.
    Lost,
    /// Something else that may be over the next time.
    Now(Message),
}

impl From<FormatError> for Unread {
    fn from(error: FormatError) -> Self {
        match error {
            FormatError::Io(error) if error.kind() == ErrorKind::NotFound => Self::Lost,
            FormatError::Io(_) | FormatError::MemoryFull | FormatError::DiskFull => {
                Self::Now(told(&error))
            }
            _ => Self::Lost,
        }
    }
}

impl Reading {
    /// For whoever pastes it next.
    pub fn new(file: Arc<FromFile>) -> Self {
        let clipboard = file.clipboard();
        Self {
            file,
            clipboard,
            loading: None,
        }
    }

    /// Into a clipboard of its own, which nobody lets go of.
    fn apart(file: Arc<FromFile>) -> Self {
        let (bounds, origin) = file.place;
        Self {
            file,
            clipboard: Arc::new(Clipboard::new(bounds, origin)),
            loading: None,
        }
    }

    /// Goes on for a millisecond or two; the clipboard has its blocks once this answers what there
    /// is to tell about them. Touches files.
    pub fn step(&mut self, source: &Source) -> Result<Option<Vec<Message>>, Unread> {
        let result = self.go_on(source);
        if let Err(unread) = &result {
            self.clipboard.fill(Err(Missing::Cancelled));
            if matches!(unread, Unread::Lost) {
                self.file.lose();
            }
        }
        result
    }

    fn go_on(&mut self, source: &Source) -> Result<Option<Vec<Message>>, Unread> {
        let Some(loading) = &mut self.loading else {
            let path = source.shelf.path(&self.file.key).map_err(Unread::Now)?;
            let stamp = Stamp::of(&path).map_err(FormatError::Io)?;
            if stamp != self.file.stamp {
                return Err(Unread::Lost);
            }
            let file = File::open(path).map_err(FormatError::Io)?;
            let order = (source.order)(file.into(), source.max_volume);
            source.all.make_room(&order.room.memory);
            self.loading = Some(Box::new(Loading::new(order)?));
            return Ok(None);
        };
        let Some(loaded) = loading.step()? else {
            return Ok(None);
        };
        let place = (loaded.clipboard.bounds(), loaded.clipboard.origin());
        if place != self.file.place {
            return Err(Unread::Lost);
        }
        let remarks = remarks(&loaded);
        self.clipboard.fill(loaded.clipboard.into_content());
        source.all.is_read(&self.file);
        Ok(Some(remarks))
    }

    fn progress(&self) -> Option<Message> {
        upgraded(self.loading.as_ref()?)
    }
}

/// Reads the first of several schematics, or the next one if it cannot be read: that one has to be
/// there at once.
pub(crate) struct First {
    source: Source,
    left: VecDeque<Arc<FromFile>>,
    now: Option<Reading>,
    /// The keys of those that cannot be read.
    pub lost: Vec<String>,
}

/// The first one, its blocks, and what there is to tell about them.
pub(crate) type FirstRead = (Arc<FromFile>, Arc<Clipboard>, Vec<Message>);

/// How far [`First`] is.
pub(crate) enum Progress {
    /// There is more to do.
    Again,
    /// It is read.
    Read(FirstRead),
    /// None of them can be read.
    None,
}

impl First {
    pub const fn new(source: Source, all: VecDeque<Arc<FromFile>>) -> Self {
        Self {
            source,
            left: all,
            now: None,
            lost: Vec::new(),
        }
    }

    /// Goes on for a millisecond or two.
    pub fn step(&mut self) -> Result<Progress, Message> {
        let Some(reading) = &mut self.now else {
            let Some(next) = self.left.pop_front() else {
                return Ok(Progress::None);
            };
            self.now = Some(Reading::apart(next));
            return Ok(Progress::Again);
        };
        match reading.step(&self.source) {
            Ok(None) => {}
            Ok(Some(remarks)) => {
                let (file, blocks) = (&reading.file, &reading.clipboard);
                let read = (Arc::clone(file), Arc::clone(blocks), remarks);
                return Ok(Progress::Read(read));
            }
            Err(Unread::Now(what)) => return Err(what),
            Err(Unread::Lost) => {
                self.lost.push(reading.file.key.clone());
                self.now = None;
            }
        }
        Ok(Progress::Again)
    }

    /// How far the upgrade of an old file is.
    pub fn progress(&self) -> Option<Message> {
        self.now.as_ref()?.progress()
    }
}

/// That something stayed out since it could run commands, if anything did.
pub(crate) fn lost_commands(loaded: &Loaded) -> Option<Message> {
    let [blocks, entities] = loaded.left_out.with_commands;
    (blocks + entities > 0).then(|| {
        let what = Message::new("schematic.load.lost-commands").tone(Tone::Error);
        what.arg(grouped(blocks)).arg(grouped(entities))
    })
}

/// What of a file did not come along.
pub(crate) fn remarks(loaded: &Loaded) -> Vec<Message> {
    let mut lines = Vec::new();
    let mut tell = |what: Message| lines.push(what.tone(Tone::Error));
    if loaded.unknown_count > 0 {
        let more = u32::try_from(loaded.unknown.len()).unwrap_or(u32::MAX);
        let names = loaded.unknown.join(", ");
        let more = loaded.unknown_count.saturating_sub(more);
        tell(if more == 0 {
            Message::new("schematic.load.unknown").arg(names)
        } else {
            Message::new("schematic.load.unknown-more")
                .arg(names)
                .arg(more)
        });
    }
    let left_out = loaded.left_out;
    if let Some([count, most]) = left_out.too_many {
        let what = Message::new("schematic.load.many-entities");
        tell(what.arg(grouped(count)).arg(grouped(most)));
    }
    if left_out.block_entities > 0 {
        let what = Message::new("schematic.load.lost-data");
        tell(what.arg(grouped(left_out.block_entities)));
    }
    if left_out.entities > 0 {
        let what = Message::new("schematic.load.lost-entities");
        tell(what.arg(grouped(left_out.entities)));
    }
    if let Some(what) = lost_commands(loaded) {
        tell(what);
    }
    if loaded.is_newer {
        tell(Message::new("schematic.load.newer"));
    }
    if loaded.is_unjoined {
        lines.push(Message::new("schematic.load.unjoined").tone(Tone::Quiet));
    }
    lines
}

/// The schematics among the clipboards whose blocks are in memory, those that were not used for the
/// longest time first.
#[derive(Debug, Default)]
pub(super) struct InMemory(Mutex<Vec<Weak<FromFile>>>);

impl Schematics {
    /// The blocks of a schematic were read, or are used again.
    pub(crate) fn is_read(&self, file: &Arc<FromFile>) {
        let mut all = self
            .in_memory
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        all.retain(|other| {
            other.strong_count() > 0 && !std::ptr::eq(other.as_ptr(), Arc::as_ptr(file))
        });
        all.push(Arc::downgrade(file));
    }

    /// Lets go of blocks that nobody uses and that can be read again, until half of the memory for
    /// clipboards is free.
    pub(crate) fn make_room(&self, memory: &Memory) {
        let mut all = self
            .in_memory
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        all.retain(|file| {
            let Some(file) = file.upgrade() else {
                return false;
            };
            memory.used() <= memory.limit() / 2 || !file.put_back()
        });
    }
}

/// The outline of a file on its way.
pub(super) struct Outlining {
    /// The key of the file.
    pub key: String,
    stamp: Stamp,
    loading: Loading,
}

impl Outlining {
    /// Begins with a file. Touches files.
    pub fn new(source: &Source, key: String) -> Result<Self, Message> {
        let path = source.shelf.path(&key)?;
        let stamp = Stamp::of(&path).map_err(|error| failed(&error))?;
        let file = File::open(path).map_err(|error| failed(&error))?;
        let loading = Loading::new((source.order)(file.into(), source.max_volume));
        Ok(Self {
            key,
            stamp,
            loading: loading.map_err(|error| told(&error))?,
        })
    }

    /// Goes on for a millisecond or less; answers once place and size are known.
    pub fn step(&mut self) -> Result<Option<FromFile>, Message> {
        self.loading.step().map_err(|error| told(&error))?;
        let place = self.loading.place();
        Ok(place.map(|place| FromFile::new(self.key.clone(), self.stamp, place)))
    }
}
