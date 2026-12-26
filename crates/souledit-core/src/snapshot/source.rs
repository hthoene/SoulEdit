//! The files of a snapshot that matter for a part of a world, and reading chunks out of them.

use std::collections::{HashMap, HashSet, VecDeque};
use std::io;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::archive::{Packing, Piece};
use super::chunk::{ChunkError, NAMED, OldChunk};
use super::numbered::{self, Blocks, Needs};
use super::opening::Unpacked;
use super::own::StateNames;
use super::places::{Place, Places};
use super::region::{Form, OLD_EXTENSION, Region, Stored};
use super::server::{BackupError, OpenBackup};
use super::{MOST_RECORD, anvil, own};
use crate::common::nbt::{Compound, Tag};
use crate::common::pos::{BlockBox, ChunkPos};
use crate::common::state::DataVersion;
use crate::common::tables::Tables;
use crate::upgrade::Upgraders;

/// As many region files are open at a time.
const MOST_OPEN: usize = 64;
/// As many chunks from before Minecraft 1.13 are kept for those beside them, 128 KiB each at most.
const MOST_BESIDE: usize = 48;

/// What a region file is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum About {
    Blocks,
    Entities,
}

/// The place of a region file: 32 × 32 chunks.
pub type RegionPos = [i32; 2];

pub fn region_of(chunk: ChunkPos) -> RegionPos {
    [chunk.x >> 5, chunk.z >> 5]
}

/// What a file in a snapshot is, by its path.
#[derive(Debug, PartialEq, Eq)]
pub enum Item<'a> {
    /// A region file in a folder with chunks.
    Region(&'a str, About, RegionPos, Form),
    /// A chunk that has no room in its region file.
    Chunk(&'a str, About, ChunkPos),
    /// What the numbers of a version mean, in the folder of a world.
    Names(&'a str, DataVersion),
}

impl<'a> Item<'a> {
    pub fn of(path: &'a str) -> Option<Self> {
        let (folder, name) = path.rsplit_once('/')?;
        let (outer, folder) = folder.rsplit_once('/').unwrap_or(("", folder));
        if folder == "soulshale" {
            let version = name.strip_prefix("ids-")?.strip_suffix(".txt.zst")?;
            return Some(Self::Names(outer, DataVersion(version.parse().ok()?)));
        }
        let about = match folder {
            "region" => About::Blocks,
            "entities" => About::Entities,
            _ => return None,
        };
        let mut parts = name.split('.');
        let kind = parts.next()?;
        let place = [parts.next()?.parse().ok()?, parts.next()?.parse().ok()?];
        let extension = parts.next()?;
        if parts.next().is_some() {
            return None;
        }
        match (kind, extension) {
            ("c", "mcc") => Some(Self::Chunk(outer, about, ChunkPos::new(place[0], place[1]))),
            ("r", _) => Some(Self::Region(outer, about, place, Form::of(extension)?)),
            _ => None,
        }
    }

    /// The folder with chunks that a region file with blocks lies in.
    pub fn folder_of_region(path: &'a str) -> Option<&'a str> {
        match Self::of(path)? {
            Self::Region(folder, About::Blocks, ..) => Some(folder),
            _ => None,
        }
    }
}

/// The region files that a part of a world needs.
#[derive(Clone, Debug)]
pub struct Wanted {
    from: RegionPos,
    to: RegionPos,
    /// These only, if they are few in the box.
    these: Option<HashSet<RegionPos>>,
    entities: bool,
}

impl Wanted {
    pub fn new(bounds: &BlockBox, chunks: Option<&[ChunkPos]>, entities: bool) -> Self {
        let [from, to] = [bounds.min(), bounds.max()].map(|at| region_of(at.section().chunk()));
        let these = chunks.map(|chunks| chunks.iter().copied().map(region_of).collect());
        Self {
            from,
            to,
            these,
            entities,
        }
    }

    fn has(&self, about: About, at: RegionPos) -> bool {
        (self.entities || about == About::Blocks)
            && (0..2).all(|axis| (self.from[axis]..=self.to[axis]).contains(&at[axis]))
            && self.these.as_ref().is_none_or(|these| these.contains(&at))
    }
}

/// The files of one folder with chunks.
#[derive(Debug, Default)]
pub struct Files {
    /// The dimension they are of.
    dimension: &'static str,
    /// Without the piece if it is damaged.
    pub regions: HashMap<(About, RegionPos), (Form, Option<Piece>)>,
    /// Whether there is a file of Soulshale with the new and with the old ending.
    endings: HashMap<(About, RegionPos), [bool; 2]>,
    chunks: HashMap<(About, ChunkPos), Piece>,
    names: HashMap<DataVersion, Piece>,
}

/// Picks out the files that matter while those of a snapshot go by. Which folder is the right one
/// shows only at the end.
#[derive(Debug)]
pub struct Collecting {
    places: Places,
    own: Option<usize>,
    wanted: Wanted,
    folders: HashMap<String, (Place, Files)>,
    names: Vec<(String, DataVersion, Piece)>,
}

impl Collecting {
    pub fn new(places: Places, own: Option<usize>, wanted: Wanted) -> Self {
        Self {
            places,
            own,
            wanted,
            folders: HashMap::new(),
            names: Vec::new(),
        }
    }

    /// Whether a file matters. Has to be asked about each one.
    pub fn is_wanted(&mut self, path: &str) -> bool {
        let (folder, about, region) = match Item::of(path) {
            Some(Item::Region(folder, about, at, _)) => (folder, about, at),
            Some(Item::Chunk(folder, about, at)) => (folder, about, region_of(at)),
            Some(Item::Names(..)) => return true,
            None => return false,
        };
        if !self.folders.contains_key(folder) {
            let Some(place) = self.places.find(folder, self.own) else {
                return false;
            };
            if about == About::Blocks {
                self.folders
                    .insert(folder.to_owned(), (place, Files::default()));
            }
        }
        self.wanted.has(about, region)
    }

    /// Takes a file that matters.
    pub fn take(&mut self, path: &str, piece: Piece) {
        let (folder, about) = match Item::of(path) {
            Some(Item::Region(folder, about, ..) | Item::Chunk(folder, about, _)) => {
                (folder, about)
            }
            Some(Item::Names(world, version)) => {
                return self.names.push((world.to_owned(), version, piece));
            }
            None => return,
        };
        // The entities can come before the blocks.
        if !self.folders.contains_key(folder)
            && let Some(place) = self.places.find(folder, self.own)
        {
            self.folders
                .insert(folder.to_owned(), (place, Files::default()));
        }
        let Some((_, files)) = self.folders.get_mut(folder) else {
            return;
        };
        match Item::of(path) {
            Some(Item::Region(_, _, at, form)) => {
                if form == Form::Own {
                    let is_old = path.ends_with(OLD_EXTENSION);
                    files.endings.entry((about, at)).or_default()[usize::from(is_old)] = true;
                }
                let known = files.regions.get(&(about, at));
                // Soulshale leaves the old file behind when it has made its own of it.
                if known.is_none_or(|(known, _)| *known != Form::Own) {
                    files.regions.insert((about, at), (form, Some(piece)));
                }
            }
            Some(Item::Chunk(_, _, at)) => {
                files.chunks.insert((about, at), piece);
            }
            _ => {}
        }
    }

    /// The files of the best folder; `None` if no folder holds the world.
    pub fn finish(self) -> Option<Files> {
        let all = self.folders.into_values();
        let (place, mut files) = all.min_by(|(a, _), (b, _)| a.cmp(b))?;
        files.dimension = place.dimension();
        let names = self
            .names
            .into_iter()
            .filter(|(world, ..)| *world == place.world);
        files.names = names.map(|(_, version, piece)| (version, piece)).collect();
        // Neither of two is read, so neither has to be unpacked.
        files.endings.retain(|_, endings| *endings == [true; 2]);
        for doubled in files.endings.keys() {
            if let Some((_, piece)) = files.regions.get_mut(doubled) {
                *piece = None;
            }
        }
        Some(files)
    }
}

/// Chunks whose blocks are numbers, the one read last at the end; without them if there is none.
type Beside = VecDeque<(ChunkPos, Option<Arc<Blocks>>)>;

type OpenRegions = VecDeque<((About, RegionPos), Option<Arc<Region>>)>;

/// Where the chunks come from.
#[derive(Debug)]
pub enum Content {
    /// Our own look into region files.
    Files(Files),
    /// The server.
    OfServer(Box<dyn OpenBackup>),
}

/// Reads chunks. Many can do that at once.
#[derive(Debug)]
pub struct Source {
    content: Content,
    tables: Tables,
    /// The open region files, the one last used at the end; none for one that is damaged.
    open: Mutex<OpenRegions>,
    names: Mutex<HashMap<DataVersion, Arc<StateNames>>>,
    beside: Mutex<Beside>,
    /// What the server has said last when it did not read or upgrade a chunk.
    said: Mutex<Option<String>>,
    /// Goes when nobody reads any more.
    _unpacked: Option<Unpacked>,
}

impl Source {
    pub fn new(content: Content, tables: Tables, unpacked: Option<Unpacked>) -> Self {
        Self {
            content,
            tables,
            open: Mutex::default(),
            names: Mutex::default(),
            beside: Mutex::default(),
            said: Mutex::default(),
            _unpacked: unpacked,
        }
    }

    pub const fn tables(&self) -> &Tables {
        &self.tables
    }

    /// The chunk, unless there is a reason why it cannot be had. Biomes that nobody wants may be
    /// missing.
    pub fn chunk(
        &self,
        at: ChunkPos,
        upgraders: Option<&Upgraders>,
        biomes: bool,
    ) -> Result<OldChunk, ChunkError> {
        let (form, bytes) = self.stored(About::Blocks, at)?.ok_or(ChunkError::Missing)?;
        match form {
            Form::Anvil => {
                let (mut root, version) = anvil::root(&bytes)?;
                drop(bytes);
                if version >= NAMED {
                    return anvil::read(at, (root, version), &self.tables, upgraders);
                }
                let mut level = anvil::level(&mut root, at)?;
                let needs = Needs {
                    tables: &self.tables,
                    upgraders,
                    dimension: match &self.content {
                        Content::Files(files) => files.dimension,
                        Content::OfServer(_) => "minecraft:overworld",
                    },
                    biomes,
                    beside: &|at| self.beside(at),
                };
                let read = numbered::read(at, version, &mut level, &needs);
                read.map_err(|(error, why)| {
                    if why.is_some() {
                        *self.lock_said() = why;
                    }
                    error
                })
            }
            Form::Own => {
                let version = own::version_of(&bytes)?;
                let names = if version == self.tables.states.data_version() {
                    None
                } else {
                    Some(self.state_names(version)?)
                };
                own::read(at, &bytes, names.as_deref(), &self.tables, upgraders)
            }
        }
    }

    /// The entities of a chunk as they are stored, and the version that has written them.
    pub fn entities(&self, at: ChunkPos) -> Result<(DataVersion, Vec<Compound>), ChunkError> {
        if let Some((_, bytes)) = self.stored(About::Entities, at)? {
            let (mut root, version) = anvil::root(&bytes)?;
            let entities = anvil::compounds(&mut root, "Entities")?;
            // The server upgrades entities also where it does not upgrade the blocks.
            if matches!(self.content, Content::OfServer(_)) && !entities.is_empty() {
                self.stored(About::Blocks, at)?;
            }
            return Ok((version, entities));
        }
        let version = self.tables.states.data_version();
        if matches!(self.content, Content::OfServer(_)) {
            return Ok((version, Vec::new()));
        }
        // Before 1.17 they were kept with the blocks.
        let stored = self.stored(About::Blocks, at)?;
        let Some((Form::Anvil, bytes)) = stored else {
            return Ok((DataVersion(0), Vec::new()));
        };
        let (mut root, version) = anvil::root(&bytes)?;
        let entities = match root.remove("Level") {
            Some(Tag::Compound(mut level)) => anvil::compounds(&mut level, "Entities")?,
            _ => Vec::new(),
        };
        Ok((version, entities))
    }

    /// The blocks of a chunk beside another one from before Minecraft 1.13. Why it cannot be read
    /// is told when it is its turn.
    fn beside(&self, at: ChunkPos) -> Option<Arc<Blocks>> {
        let lock = || self.beside.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, known)) = lock().iter().find(|(known, _)| *known == at) {
            return known.clone();
        }
        let read = || {
            let (_, bytes) = self.stored(About::Blocks, at).ok()??;
            let (mut root, version) = anvil::root(&bytes).ok()?;
            let level = anvil::level(&mut root, at).ok();
            Blocks::of(&mut level.filter(|_| version < NAMED)?).ok()
        };
        let blocks = read().map(Arc::new);
        let mut known = lock();
        if known.len() >= MOST_BESIDE {
            known.pop_front();
        }
        known.push_back((at, blocks.clone()));
        blocks
    }

    fn lock_said(&self) -> MutexGuard<'_, Option<String>> {
        self.said.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What the server has said when it did not read or upgrade a chunk.
    pub fn said(&self) -> Option<String> {
        self.lock_said().clone()
    }

    fn stored(&self, about: About, at: ChunkPos) -> Result<Option<(Form, Vec<u8>)>, ChunkError> {
        let files = match &self.content {
            Content::Files(files) => files,
            Content::OfServer(opened) => {
                let read = match about {
                    About::Blocks => opened.chunk(at),
                    About::Entities => opened.entities(at),
                };
                let bytes = read.map_err(|error| {
                    let why = error.of_chunk();
                    if let BackupError::Failed(said) = error {
                        *self.lock_said() = Some(said);
                    }
                    why
                })?;
                return Ok(bytes.map(|bytes| (Form::Anvil, bytes)));
            }
        };
        let Some(region) = self.region(files, about, region_of(at))? else {
            return Ok(None);
        };
        let stored = region.read(at).map_err(|_| ChunkError::Damaged)?;
        let bytes = match stored {
            None => return Ok(None),
            Some(Stored::Here(bytes)) => bytes,
            Some(Stored::Outside(packed)) => {
                let piece = files.chunks.get(&(about, at));
                let piece = piece.ok_or(ChunkError::Damaged)?;
                let bytes = whole(piece).map_err(|_| ChunkError::Damaged)?;
                packed.unpack(&bytes).map_err(|_| ChunkError::Damaged)?
            }
        };
        Ok(Some((region.form, bytes)))
    }

    fn region(
        &self,
        files: &Files,
        about: About,
        at: RegionPos,
    ) -> Result<Option<Arc<Region>>, ChunkError> {
        let key = (about, at);
        if files.endings.get(&key) == Some(&[true; 2]) {
            return Err(ChunkError::Doubled);
        }
        let Some((form, piece)) = files.regions.get(&key) else {
            return Ok(None);
        };
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        let known = open.iter().position(|(known, _)| *known == key);
        let region = known.and_then(|at| open.remove(at));
        let region = region.map_or_else(
            || {
                let piece = piece.as_ref()?;
                Region::open(piece, *form).ok().map(Arc::new)
            },
            |(_, region)| region,
        );
        if open.len() >= MOST_OPEN {
            open.pop_front();
        }
        open.push_back((key, region.clone()));
        region.map(Some).ok_or(ChunkError::Damaged)
    }

    fn state_names(&self, version: DataVersion) -> Result<Arc<StateNames>, ChunkError> {
        let mut known = self.names.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(names) = known.get(&version) {
            return Ok(Arc::clone(names));
        }
        let Content::Files(files) = &self.content else {
            return Err(ChunkError::Unnamed);
        };
        let piece = files.names.get(&version).ok_or(ChunkError::Unnamed)?;
        let names = whole(piece).and_then(|bytes| super::region::unzstd(&bytes));
        let names = names.map_err(|_| ChunkError::Unnamed)?;
        let names = StateNames::parse(&String::from_utf8_lossy(&names));
        if names.is_empty() {
            return Err(ChunkError::Unnamed);
        }
        let names = Arc::new(names);
        known.insert(version, Arc::clone(&names));
        Ok(names)
    }
}

/// All of a small file.
fn whole(piece: &Piece) -> io::Result<Vec<u8>> {
    use std::io::Read;

    let mut bytes = Vec::new();
    let source = super::archive::settled(piece.clone())?.read()?;
    source
        .take(MOST_RECORD as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MOST_RECORD {
        return Err(super::damaged());
    }
    Ok(bytes)
}

/// Whether region files can be read where they are.
pub fn is_plain(piece: &Piece) -> bool {
    piece.packing == Packing::Plain
}
