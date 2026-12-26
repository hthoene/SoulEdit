//! The way from a choice to a snapshot whose chunks can be read.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use super::SnapshotError;
use super::archive::{Listing, PackedTar, Passed, Piece, Unpacking, settled};
use super::find::{FILES_AT_ONCE, Finder, Found, Kind, Search, Snapshot};
use super::source::{About, Collecting, Content, Files, RegionPos, Source, Wanted, is_plain};
use crate::common::tables::Tables;

/// A folder for what is unpacked. It goes with everything in it when nobody needs it any more.
#[derive(Debug)]
pub struct Unpacked {
    folder: PathBuf,
    /// How many bytes may still be written.
    left: u64,
    most: u64,
    is_there: bool,
}

impl Unpacked {
    /// One at a path where nothing is yet, for at most so many bytes. It is made when it is needed.
    pub const fn new(folder: PathBuf, most: u64) -> Self {
        Self {
            folder,
            left: most,
            most,
            is_there: false,
        }
    }

    fn folder(&mut self) -> io::Result<&Path> {
        if !self.is_there {
            fs::create_dir_all(&self.folder)?;
            self.is_there = true;
        }
        Ok(&self.folder)
    }
}

impl Drop for Unpacked {
    fn drop(&mut self) {
        if self.is_there {
            // What stays goes at the next start.
            let _ = fs::remove_dir_all(&self.folder);
        }
    }
}

/// Finds a snapshot and brings the files that are needed within reach.
#[derive(Debug)]
pub struct Opening {
    search: Search,
    wanted: Wanted,
    unpacked: Unpacked,
    snapshot: Option<Snapshot>,
    stage: Stage,
}

#[derive(Debug)]
enum Stage {
    Finding(Finder),
    Listing(Listing, Collecting),
    /// Everything that is needed comes out of the archive on the way.
    PackedTar(PackedTar, Collecting),
    /// The region files that are packed one by one.
    Unpacking {
        files: Files,
        waiting: Vec<(About, RegionPos)>,
        current: Option<((About, RegionPos), Unpacking)>,
        count: usize,
    },
    /// The server reads it for us.
    OfServer(String),
    Over,
}

/// What a step has come to.
#[derive(Debug)]
pub enum Opened {
    Going,
    /// Archives that were passed over because they cannot be read.
    PassedOver(Vec<String>),
    Ready(Content),
}

impl Opening {
    pub const fn new(search: Search, finder: Finder, wanted: Wanted, unpacked: Unpacked) -> Self {
        Self {
            search,
            wanted,
            unpacked,
            snapshot: None,
            stage: Stage::Finding(finder),
        }
    }

    /// The snapshot, once it is found.
    pub const fn snapshot(&self) -> Option<&Snapshot> {
        self.snapshot.as_ref()
    }

    /// What reads the files.
    pub fn finish(self, content: Content, tables: Tables) -> Source {
        Source::new(content, tables, Some(self.unpacked))
    }

    fn error(&self, error: io::Error) -> SnapshotError {
        if error.kind() == ErrorKind::FileTooLarge {
            return SnapshotError::TooLarge {
                most: self.unpacked.most,
            };
        }
        let name = self.snapshot.as_ref().map_or("", |snapshot| &snapshot.name);
        SnapshotError::reading(name, error)
    }

    /// Goes on for a moment.
    pub fn step(&mut self) -> Result<Opened, SnapshotError> {
        match std::mem::replace(&mut self.stage, Stage::Over) {
            Stage::Finding(mut finder) => {
                let Some(found) = finder.step()? else {
                    self.stage = Stage::Finding(finder);
                    return Ok(Opened::Going);
                };
                self.found(found)
            }
            Stage::Listing(listing, collecting) => {
                let step = self.list(listing, collecting);
                step.map_err(|error| self.error(error))?
            }
            Stage::PackedTar(tar, collecting) => {
                let step = self.pass(tar, collecting);
                step.map_err(|error| self.error(error))?
            }
            Stage::Unpacking {
                files,
                waiting,
                current,
                count,
            } => {
                let step = self.unpack(files, waiting, current, count);
                step.map_err(|error| self.error(error))
            }
            Stage::OfServer(name) => {
                let opened = self.search.server.open(&name)?;
                let opened = opened.ok_or(SnapshotError::WithoutWorld(name))?;
                Ok(Opened::Ready(Content::OfServer(opened)))
            }
            Stage::Over => Ok(Opened::Going),
        }
    }

    fn found(&mut self, found: Found) -> Result<Opened, SnapshotError> {
        let snapshot = found.snapshots.into_iter().next();
        let snapshot = snapshot.ok_or(SnapshotError::NoneOfWorld)?;
        let places = self.search.places.clone();
        let collecting = Collecting::new(places, snapshot.own, self.wanted.clone());
        let path = snapshot.path.clone();
        let kind = snapshot.kind;
        let listing = snapshot.listing(&self.search.places);
        let name = snapshot.name.clone();
        self.snapshot = Some(snapshot);
        self.stage = if let Kind::PackedTar(packing) = kind {
            let folder = self.unpacked.folder().map(Path::to_owned);
            let tar = folder.and_then(|folder| PackedTar::open(&path, packing, folder));
            Stage::PackedTar(tar.map_err(|error| self.error(error))?, collecting)
        } else if kind == Kind::OfServer {
            Stage::OfServer(name)
        } else {
            let listing = listing.map_err(|error| self.error(error))?;
            let listing = listing.ok_or(SnapshotError::NoneOfWorld)?;
            Stage::Listing(listing, collecting)
        };
        Ok(Opened::PassedOver(found.damaged))
    }

    fn list(
        &mut self,
        mut listing: Listing,
        mut collecting: Collecting,
    ) -> io::Result<Result<Opened, SnapshotError>> {
        for _ in 0..FILES_AT_ONCE {
            let Some((path, piece)) = listing.next()? else {
                return Ok(self.collected(collecting));
            };
            if collecting.is_wanted(&path) {
                collecting.take(&path, piece);
            }
        }
        self.stage = Stage::Listing(listing, collecting);
        Ok(Ok(Opened::Going))
    }

    fn pass(
        &mut self,
        mut tar: PackedTar,
        mut collecting: Collecting,
    ) -> io::Result<Result<Opened, SnapshotError>> {
        match tar.step(|path| collecting.is_wanted(path), &mut self.unpacked.left)? {
            Passed::Going => {}
            Passed::File(path, piece) => collecting.take(&path, piece),
            Passed::End => return Ok(self.collected(collecting)),
        }
        self.stage = Stage::PackedTar(tar, collecting);
        Ok(Ok(Opened::Going))
    }

    /// All files are known now.
    fn collected(&mut self, collecting: Collecting) -> Result<Opened, SnapshotError> {
        let name = self.snapshot.as_ref().map(|snapshot| snapshot.name.clone());
        let missing = || SnapshotError::WithoutWorld(name.unwrap_or_default());
        let files = collecting.finish().ok_or_else(missing)?;
        self.stage = Stage::Unpacking {
            waiting: files.regions.keys().copied().collect(),
            files,
            current: None,
            count: 0,
        };
        Ok(Opened::Going)
    }

    /// Unpacks a piece of a region file, or looks how the next ones are packed.
    fn unpack(
        &mut self,
        mut files: Files,
        mut waiting: Vec<(About, RegionPos)>,
        mut current: Option<((About, RegionPos), Unpacking)>,
        mut count: usize,
    ) -> io::Result<Opened> {
        if let Some((key, mut unpacking)) = current.take() {
            match unpacking.step(&mut self.unpacked.left) {
                Ok(None) => current = Some((key, unpacking)),
                result => settle(&mut files, key, result)?,
            }
        } else {
            let Some(key) = waiting.pop() else {
                return Ok(Opened::Ready(Content::Files(files)));
            };
            let piece = files.regions.get(&key).and_then(|(_, piece)| piece.clone());
            let piece = piece.map(settled).transpose();
            match piece {
                Ok(Some(piece)) if !is_plain(&piece) => {
                    let path = self.unpacked.folder()?.join(count.to_string());
                    count += 1;
                    match Unpacking::begin(&piece, path) {
                        Ok(unpacking) => current = Some((key, unpacking)),
                        Err(error) => settle(&mut files, key, Err(error))?,
                    }
                }
                result => settle(&mut files, key, result)?,
            }
        }
        self.stage = Stage::Unpacking {
            files,
            waiting,
            current,
            count,
        };
        Ok(Opened::Going)
    }
}

/// Notes where a region file lies now. Of a damaged one only its own chunks are lost.
fn settle(
    files: &mut Files,
    key: (About, RegionPos),
    piece: io::Result<Option<Piece>>,
) -> io::Result<()> {
    let piece = match piece {
        Ok(piece) => piece,
        Err(error) if is_damage(&error) => None,
        Err(error) => return Err(error),
    };
    if let Some((_, known)) = files.regions.get_mut(&key) {
        *known = piece;
    }
    Ok(())
}

/// Whether an error says that a file cannot be used, not that the disk or the limit is the matter.
fn is_damage(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        ErrorKind::InvalidData
            | ErrorKind::InvalidInput
            | ErrorKind::UnexpectedEof
            | ErrorKind::Other
            | ErrorKind::NotFound
            | ErrorKind::Unsupported
    )
}
