//! Finds the edits in a part of a world, for whoever asks about more than one session.

use std::collections::{HashMap, HashSet};
use std::io;
use std::sync::Arc;

use super::file::Contents;
use super::ledger::{Backwards, Ledger, Line, digest, known_edits};
use super::list::{Entry, file_name};
use super::{HistoryError, Tables};
use crate::common::pos::BlockBox;
use crate::common::storage::Storage;

/// Which edits are meant.
#[derive(Clone, Debug)]
pub(super) struct Area {
    /// The id of the world.
    pub world: String,
    pub bounds: BlockBox,
    /// The earliest they were ordered, in milliseconds since 1970.
    pub since_ms: u64,
}

/// The way through the ledger to the edits of an area that are not undone, the newest first.
#[derive(Debug)]
pub(super) struct Question<S: Storage> {
    pub ledger: Arc<Ledger<S>>,
    pub area: Area,
    world: u64,
    stage: Stage<S>,
}

#[derive(Debug)]
enum Stage<S: Storage> {
    /// The ledger may have to be read anew first.
    Begin,
    Read(Box<Reading<S>>),
}

#[derive(Debug)]
struct Reading<S: Storage> {
    lines: Backwards<S::File>,
    names: HashMap<u64, String>,
    sessions: HashMap<u64, Option<Session<S>>>,
    /// Files that a later line was about.
    seen: HashSet<(u64, u32)>,
    /// Lines that match, the newest one last.
    open: Vec<(u64, Line)>,
}

/// A session with what its index says.
#[derive(Debug)]
struct Session<S> {
    place: Arc<Place<S>>,
    entries: Vec<Entry>,
}

/// Where the files of a session are.
#[derive(Debug)]
pub(super) struct Place<S> {
    /// The name of the session.
    pub name: String,
    pub folder: S,
}

/// An edit that may have changed something in the area.
#[derive(Debug)]
pub(super) struct Match<S> {
    /// The number of its line.
    pub at: u64,
    pub line: Line,
    pub session: Arc<Place<S>>,
    /// Whether an undo or redo of it ended early.
    pub is_mixed: bool,
}

/// What comes next.
#[derive(Debug)]
pub(super) enum Answer<S> {
    /// Not known yet; ask again.
    Later,
    Edit(Match<S>),
    /// There are no more.
    End,
}

impl<S: Storage> Question<S> {
    pub fn new(ledger: Arc<Ledger<S>>, area: Area) -> Self {
        Self {
            world: digest(&area.world),
            ledger,
            area,
            stage: Stage::Begin,
        }
    }

    /// Goes on for some milliseconds at most. Touches files.
    pub fn step(&mut self) -> io::Result<Answer<S>> {
        let reading = match &mut self.stage {
            Stage::Read(reading) => reading,
            Stage::Begin => {
                if self.ledger.is_partial()? && !self.ledger.import()? {
                    return Ok(Answer::Later);
                }
                self.stage = Stage::Read(Box::new(Reading {
                    lines: self.ledger.backwards()?,
                    names: self.ledger.sessions()?,
                    sessions: HashMap::new(),
                    seen: HashSet::new(),
                    open: Vec::new(),
                }));
                return Ok(Answer::Later);
            }
        };
        while let Some(&(at, line)) = reading.open.last() {
            let Some(session) = reading.sessions.get(&line.session) else {
                let name = reading.names.remove(&line.session);
                let session = name.map(|name| {
                    let folder = self.ledger.folder(&name);
                    let entries = known_edits(&folder)?;
                    let place = Arc::new(Place { name, folder });
                    Ok::<_, io::Error>(Session { place, entries })
                });
                reading.sessions.insert(line.session, session.transpose()?);
                return Ok(Answer::Later);
            };
            reading.open.pop();
            let Some(session) = session else {
                continue;
            };
            let entries = &session.entries;
            let known = entries.binary_search_by_key(&line.number, |entry| entry.number);
            // One that the index does not know yet has just ended, or the server stopped.
            let entry = known.ok().map(|known| entries[known]);
            if entry.is_some_and(|entry| entry.is_undone || entry.is_damaged) {
                continue;
            }
            return Ok(Answer::Edit(Match {
                at,
                line,
                session: Arc::clone(&session.place),
                is_mixed: entry.is_some_and(|entry| entry.is_mixed),
            }));
        }
        let Some(lines) = reading.lines.next()? else {
            return Ok(Answer::End);
        };
        let Area {
            bounds, since_ms, ..
        } = &self.area;
        for (at, line) in lines {
            let is_meant = line.world == self.world
                && line.time_ms >= *since_ms
                && line.bounds.intersection(bounds).is_some();
            // The last line of a file counts.
            if is_meant && reading.seen.insert((line.session, line.number)) {
                reading.open.push((at, line));
            }
        }
        reading.open.reverse();
        Ok(Answer::Later)
    }
}

impl<S: Storage> Match<S> {
    /// The file of the edit and where its records of the area are; `None` if it is gone. Touches
    /// files.
    pub fn open(
        &self,
        area: &Area,
        tables: &Tables,
    ) -> Result<Option<(S::File, Contents)>, HistoryError> {
        let mut file = match self.session.folder.open(&file_name(self.line.number)) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            file => file?,
        };
        let contents = Contents::read_heads(&mut file, &area.bounds, tables)?;
        let is_it = contents.info.id == self.line.id && contents.info.world == area.world;
        Ok(is_it.then_some((file, contents)))
    }
}
