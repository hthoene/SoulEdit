//! Finding the snapshots of a world in a folder, and telling by their names when they were made.

use std::collections::{HashSet, VecDeque};
use std::fs::DirEntry;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use jiff::Timestamp;
use jiff::civil::{Date, DateTime, Time};
use jiff::tz::TimeZone;

use super::SnapshotError;
use super::archive::{Folder, Listing, Manifest, Packing, Tar, Zip};
use super::places::{Place, Places};
use super::server::{Backup, ServerBackups};
use super::source::Item;

/// As many files in the folder are looked at.
const MOST_ENTRIES: usize = 10_000;
/// As many files of an archive are looked at in one step.
pub(super) const FILES_AT_ONCE: usize = 1000;

/// Where to look for which world.
#[derive(Clone, Debug)]
pub struct Search {
    /// The folder with the snapshots.
    pub folder: PathBuf,
    /// The world.
    pub places: Places,
    /// The backups of the server, if they do not lie in the folder.
    pub server: ServerBackups,
}

/// Which snapshots of the world are meant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    /// All.
    All,
    /// The newest one.
    Latest,
    /// That of a name, with or without the ending.
    Named(String),
    /// The last one before a moment.
    Before(Timestamp),
    /// The first one after a moment.
    After(Timestamp),
}

/// A copy of one or more worlds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    /// Its name in the folder. In a folder for one world the name of that comes before it.
    pub name: String,
    /// When it was made: what its name says, or when it was written.
    pub time: Timestamp,
    pub(super) path: PathBuf,
    pub(super) kind: Kind,
    /// The number of the name of the world, if it belongs to that alone.
    pub(super) own: Option<usize>,
}

/// How a snapshot is kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Folder,
    Zip,
    Tar,
    /// A tar file that is packed as a whole.
    PackedTar(Packing),
    Manifest,
    /// Whatever it is, the server reads it.
    OfServer,
}

/// The endings of archives. The longer ones come first.
const ENDINGS: [(&str, Kind); 7] = [
    (".tar.gz", Kind::PackedTar(Packing::Gzip)),
    (".tar.zst", Kind::PackedTar(Packing::Zstd)),
    (".tgz", Kind::PackedTar(Packing::Gzip)),
    (".tzst", Kind::PackedTar(Packing::Zstd)),
    (".tar", Kind::Tar),
    (".zip", Kind::Zip),
    (".manifest", Kind::Manifest),
];

/// What was found.
#[derive(Debug, Default)]
pub struct Found {
    /// The snapshots, the newest first.
    pub snapshots: Vec<Snapshot>,
    /// The names of those that cannot be read.
    pub damaged: Vec<String>,
}

/// Looks for snapshots step by step.
#[derive(Debug)]
pub struct Finder {
    places: Places,
    server: ServerBackups,
    /// Those to look into, in this order.
    waiting: VecDeque<Snapshot>,
    /// The one it is looking into.
    current: Option<(Snapshot, Listing)>,
    found: Found,
    choice: Choice,
}

/// The end of a name without its ending, and what the ending means.
fn ending(name: &str) -> Option<(&str, Kind)> {
    let is_ending = |ending: &str| {
        let at = name.len().checked_sub(ending.len())?;
        let (stem, own) = name.split_at_checked(at)?;
        own.eq_ignore_ascii_case(ending).then_some(stem)
    };
    let mut all = ENDINGS.iter();
    all.find_map(|&(ending, kind)| Some((is_ending(ending)?, kind)))
}

/// The time in a name such as `2026-01-31-18-30-00`, `backup_20260131_1830` or `2026-01-31`, and
/// where it begins.
pub fn stamp(name: &str) -> Option<(usize, DateTime)> {
    let bytes = name.as_bytes();
    let is_digit = |at: usize| bytes.get(at).is_some_and(u8::is_ascii_digit);
    let digits = |at: usize, count: usize| {
        let text = name.get(at..at + count)?;
        let is_number = text.bytes().all(|byte| byte.is_ascii_digit());
        is_number.then(|| text.parse::<i16>().ok())?
    };
    let starts = (0..bytes.len()).filter(|&at| is_digit(at) && (at == 0 || !is_digit(at - 1)));
    let mut all = starts.filter_map(|start| {
        let year = digits(start, 4)?;
        let mut at = start + 4;
        let mut parts = Vec::with_capacity(5);
        while parts.len() < 5 {
            // At most one sign stands between two of them.
            let from = if is_digit(at) { at } else { at + 1 };
            let Some(part) = digits(from, 2) else {
                break;
            };
            parts.push(i8::try_from(part).ok()?);
            at = from + 2;
        }
        let (&[month, day], time) = parts.split_first_chunk()?;
        let date = Date::new(year, month, day).ok()?;
        let time = match *time {
            [hour, minute, second] => Time::new(hour, minute, second, 0),
            [hour, minute] => Time::new(hour, minute, 0, 0),
            _ => Ok(Time::midnight()),
        };
        let time = time.unwrap_or(Time::midnight());
        Some((start, date.to_datetime(time)))
    });
    all.next()
}

/// Whether a name is one that Soulshale gives its backups.
fn is_of_soulshale(name: &str, kind: Kind) -> bool {
    let has_stamp = |(at, time): (usize, DateTime)| {
        let before = name[..at].strip_suffix('-');
        let form = time.strftime("%Y-%m-%d_%H-%M-%S").to_string();
        before.is_some_and(|world| !world.is_empty()) && name[at..].starts_with(&form)
    };
    kind == Kind::Manifest || kind == Kind::Zip && stamp(name).is_some_and(has_stamp)
}

impl Search {
    /// The names of all that can be snapshots, the newest first. Reads the folder.
    pub fn names(&self) -> Vec<String> {
        let mut all = self.in_folder(&TimeZone::UTC).unwrap_or_default();
        if let ServerBackups::Readable(server) = &self.server {
            add(&mut all, server.known());
        }
        all.into_iter().map(|snapshot| snapshot.name).collect()
    }

    /// All that can be snapshots by their names, the newest first.
    fn candidates(&self, zone: &TimeZone) -> Result<Vec<Snapshot>, SnapshotError> {
        let ServerBackups::Readable(server) = &self.server else {
            return self.in_folder(zone);
        };
        let mut all = match self.in_folder(zone) {
            Err(SnapshotError::NoFolder) => Vec::new(),
            all => all?,
        };
        add(&mut all, server.list().map_err(|error| error.of(""))?);
        Ok(all)
    }

    /// Those in the folder, the newest first.
    fn in_folder(&self, zone: &TimeZone) -> Result<Vec<Snapshot>, SnapshotError> {
        let entries = match self.folder.read_dir() {
            Ok(entries) => entries,
            Err(error) => {
                return Err(match error.kind() {
                    ErrorKind::NotFound | ErrorKind::NotADirectory => SnapshotError::NoFolder,
                    _ => SnapshotError::Io(error),
                });
            }
        };
        let mut all = Vec::new();
        for entry in entries.take(MOST_ENTRIES) {
            let entry = entry.map_err(SnapshotError::Io)?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let own = self.places.own_folder(&name);
            if own.is_some() && entry.path().is_dir() {
                let inner = entry.path().read_dir().map_err(SnapshotError::Io)?;
                for inner in inner.take(MOST_ENTRIES) {
                    let inner = inner.map_err(SnapshotError::Io)?;
                    let own_name = inner.file_name().to_string_lossy().into_owned();
                    let full = format!("{name}/{own_name}");
                    all.extend(Self::candidate(&inner, (&own_name, full), own, zone));
                }
            }
            let own = own.or_else(|| self.places.named_after(&name));
            all.extend(Self::candidate(&entry, (&name, name.clone()), own, zone));
        }
        sort(&mut all);
        Ok(all)
    }

    fn candidate(
        entry: &DirEntry,
        (name, full): (&str, String),
        own: Option<usize>,
        zone: &TimeZone,
    ) -> Option<Snapshot> {
        let path = entry.path();
        let (stem, kind) = if path.is_dir() {
            (name, Kind::Folder)
        } else {
            ending(name)?
        };
        let zone = if is_of_soulshale(stem, kind) {
            &TimeZone::UTC
        } else {
            zone
        };
        let said = stamp(stem).and_then(|(_, time)| zone.to_timestamp(time).ok());
        let written = || {
            let written = entry.metadata().and_then(|about| about.modified());
            Timestamp::try_from(written.unwrap_or(SystemTime::UNIX_EPOCH)).ok()
        };
        Some(Snapshot {
            name: full,
            time: said.or_else(written).unwrap_or(Timestamp::UNIX_EPOCH),
            path,
            kind,
            own,
        })
    }
}

/// The newest first.
fn sort(all: &mut [Snapshot]) {
    all.sort_by(|a, b| (b.time, &b.name).cmp(&(a.time, &a.name)));
}

/// Adds those of the server, except for the ones that lie in the folder too.
fn add(all: &mut Vec<Snapshot>, server: Vec<Backup>) {
    let names: HashSet<_> = all.iter().map(|snapshot| snapshot.name.clone()).collect();
    let server = server.into_iter().take(MOST_ENTRIES);
    let others = server.filter(|backup| !names.contains(&backup.name));
    all.extend(others.map(|backup| {
        let time = i64::try_from(backup.seconds).ok();
        let time = time.and_then(|seconds| Timestamp::from_second(seconds).ok());
        Snapshot {
            name: backup.name,
            time: time.unwrap_or(Timestamp::UNIX_EPOCH),
            path: PathBuf::new(),
            kind: Kind::OfServer,
            own: None,
        }
    }));
    sort(all);
}

impl Snapshot {
    /// Whether somebody means it with a text.
    fn is_called(&self, text: &str) -> bool {
        let text = text.replace('\\', "/");
        let short = self.name.rsplit('/').next().unwrap_or(&self.name);
        [self.name.as_str(), short].into_iter().any(|name| {
            let stem = match self.kind {
                Kind::Folder => name,
                _ => ending(name).map_or(name, |(stem, _)| stem),
            };
            name.eq_ignore_ascii_case(&text) || stem.eq_ignore_ascii_case(&text)
        })
    }

    /// The best of the folders with chunks in one that is not packed.
    pub(super) fn place(&self, places: &Places) -> Option<Place> {
        let has_chunks = |place: &&str| self.path.join(place).join("region").is_dir();
        let place = places.all(self.own).find(has_chunks)?;
        places.find(place, self.own)
    }

    /// The files in it, but only those that matter if it is not packed; `None` for an archive that
    /// tells them only while it is unpacked, or for a copy that does not hold the world.
    pub(super) fn listing(&self, places: &Places) -> io::Result<Option<Listing>> {
        let path: &Path = &self.path;
        Ok(Some(match self.kind {
            Kind::Folder => {
                let Some(place) = self.place(places) else {
                    return Ok(None);
                };
                let within = |folder: &str, name: &str| match folder {
                    "" => name.to_owned(),
                    _ => format!("{folder}/{name}"),
                };
                let folders = vec![
                    within(&place.world, "soulshale"),
                    within(&place.chunks, "entities"),
                    within(&place.chunks, "region"),
                ];
                Listing::Folder(Folder::new(path.to_owned(), folders))
            }
            Kind::Zip => Listing::Zip(Zip::open(path)?),
            Kind::Tar => Listing::Tar(Tar::open(path)?),
            Kind::Manifest => Listing::Manifest(Manifest::open(path)?),
            Kind::PackedTar(_) | Kind::OfServer => return Ok(None),
        }))
    }
}

impl Finder {
    /// Begins with a look at the names in the folder. The times in them are of `zone`, except for
    /// those of Soulshale, which writes them in UTC.
    pub fn new(search: &Search, choice: Choice, zone: &TimeZone) -> Result<Self, SnapshotError> {
        let mut waiting = search.candidates(zone)?;
        match &choice {
            Choice::All | Choice::Latest => {}
            Choice::Named(name) => {
                let is_whole = waiting.iter().any(|snapshot| snapshot.name == *name);
                waiting.retain(|snapshot| {
                    snapshot.name == *name || !is_whole && snapshot.is_called(name)
                });
                if waiting.is_empty() {
                    return Err(SnapshotError::Unknown(name.clone()));
                }
            }
            Choice::Before(time) => waiting.retain(|snapshot| snapshot.time < *time),
            Choice::After(time) => {
                waiting.retain(|snapshot| snapshot.time > *time);
                waiting.reverse();
            }
        }
        Ok(Self {
            places: search.places.clone(),
            server: search.server.clone(),
            waiting: waiting.into(),
            current: None,
            found: Found::default(),
            choice,
        })
    }

    /// Goes on for a moment; answers what was found at the end. Only for [`Choice::All`] that can be
    /// more than one, and none is no error.
    ///
    /// An archive that is packed as a whole counts as holding the world, as looking into it would
    /// take as long as unpacking it.
    pub fn step(&mut self) -> Result<Option<Found>, SnapshotError> {
        if let Some((snapshot, mut listing)) = self.current.take() {
            match self.look_into(&snapshot, &mut listing) {
                Ok(None) => self.current = Some((snapshot, listing)),
                Ok(Some(true)) => return Ok(self.take(snapshot)),
                Ok(Some(false)) => {}
                Err(error) => {
                    let error = SnapshotError::reading(&snapshot.name, error);
                    self.leave_out(snapshot, error)?;
                }
            }
            return Ok(None);
        }
        let Some(snapshot) = self.waiting.pop_front() else {
            let found = std::mem::take(&mut self.found);
            return match &self.choice {
                Choice::Named(name) if found.snapshots.is_empty() => {
                    Err(SnapshotError::WithoutWorld(name.clone()))
                }
                _ => Ok(Some(found)),
            };
        };
        match snapshot.kind {
            Kind::PackedTar(_) => return Ok(self.take(snapshot)),
            Kind::Folder => {
                if snapshot.place(&self.places).is_some() {
                    return Ok(self.take(snapshot));
                }
            }
            Kind::OfServer => match self.server.open(&snapshot.name) {
                // While others read, nobody can look into it. Whoever wants to use it hears that.
                Ok(_) | Err(SnapshotError::Busy) => return Ok(self.take(snapshot)),
                // The second one the server has deleted meanwhile.
                Err(SnapshotError::WithoutWorld(_) | SnapshotError::Unknown(_)) => {}
                // It is the same with all others.
                Err(SnapshotError::Unloaded) => return Err(SnapshotError::Unloaded),
                Err(error) => self.leave_out(snapshot, error)?,
            },
            _ => match snapshot.listing(&self.places) {
                Ok(listing) => self.current = listing.map(|listing| (snapshot, listing)),
                Err(error) => {
                    let error = SnapshotError::reading(&snapshot.name, error);
                    self.leave_out(snapshot, error)?;
                }
            },
        }
        Ok(None)
    }

    /// Whether an archive holds the world, if that is known by now.
    fn look_into(&self, snapshot: &Snapshot, listing: &mut Listing) -> io::Result<Option<bool>> {
        for _ in 0..FILES_AT_ONCE {
            let Some((path, _)) = listing.next()? else {
                return Ok(Some(false));
            };
            let folder = Item::folder_of_region(&path);
            if folder.is_some_and(|folder| self.places.find(folder, snapshot.own).is_some()) {
                return Ok(Some(true));
            }
        }
        Ok(None)
    }

    fn take(&mut self, snapshot: Snapshot) -> Option<Found> {
        self.found.snapshots.push(snapshot);
        (self.choice != Choice::All).then(|| std::mem::take(&mut self.found))
    }

    fn leave_out(&mut self, snapshot: Snapshot, error: SnapshotError) -> Result<(), SnapshotError> {
        if matches!(self.choice, Choice::Named(_)) {
            return Err(error);
        }
        self.found.damaged.push(snapshot.name);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_tell_the_time() {
        let time = |name: &str| stamp(name).map(|(_, time)| time.to_string());
        for (name, expected) in [
            ("2026-01-31-18-30-05", "2026-01-31T18:30:05"),
            ("world-2026-01-31_18-30-05-before", "2026-01-31T18:30:05"),
            ("backup_20260131_1830", "2026-01-31T18:30:00"),
            ("2026.01.31 18.30", "2026-01-31T18:30:00"),
            ("20260131183005", "2026-01-31T18:30:05"),
            ("world2 2026-01-31", "2026-01-31T00:00:00"),
            ("12345-2026-01-31", "2026-01-31T00:00:00"),
        ] {
            assert_eq!(time(name).as_deref(), Some(expected), "{name}");
        }
        for name in ["world", "2026", "2026-13-01", "1.2.3", "", "2026-01"] {
            assert_eq!(time(name), None, "{name}");
        }
    }

    #[test]
    fn only_the_names_of_soulshale_are_in_utc() {
        for (name, kind, expected) in [
            ("world-2026-01-31_18-30-05", Kind::Zip, true),
            ("world-2026-01-31_18-30-05-before", Kind::Zip, true),
            ("world-2026-01-31_18-30-05", Kind::Tar, false),
            ("2026-01-31_18-30-05", Kind::Zip, false),
            ("world-2026-01-31-18-30-05", Kind::Zip, false),
        ] {
            assert_eq!(is_of_soulshale(name, kind), expected, "{name}");
        }
    }
}
