//! The seam to the history: who keeps what an edit replaces.

use std::fmt::{self, Debug};

use super::Summary;
use crate::common::pos::{ChunkPos, SectionPos};
use crate::common::section::SectionContent;

/// Keeps the content an edit replaces, before the world changes. Called in the background, one
/// call at a time and in the order in which the edit is written.
///
/// Directly before writing, the engine compares the world with the recorded old content. If
/// something else changed it meanwhile, the recorder gets the true content with
/// [`correct`](Self::correct).
pub trait Recorder: Debug + Send {
    /// Takes the sections of a chunk that will change, the lowest one first.
    fn record(&mut self, chunk: ChunkPos, sections: &[Change<'_>]) -> Result<(), RecordError>;

    /// Replaces the old content of sections recorded before.
    fn correct(&mut self, chunk: ChunkPos, old: &[SectionContent]) -> Result<(), RecordError>;

    /// Makes sure that everything so far survives a power failure. Bulk edits write to the world
    /// only after this; interactive ones do not wait for it.
    fn flush(&mut self) -> Result<(), RecordError>;

    /// The edit is over; nothing follows. `unwritten` are sections that were given to
    /// [`record`](Self::record), also in a call that failed, and did not change in the world.
    fn finish(&mut self, summary: &Summary, unwritten: &[SectionPos]) -> Result<(), RecordError>;
}

/// The old and the new content of a section.
#[derive(Clone, Copy, Debug)]
pub struct Change<'a> {
    /// What was there.
    pub old: &'a SectionContent,
    /// What will be written; "keep" where nothing changes.
    pub new: &'a SectionContent,
}

/// Why content could not be kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecordError {
    /// No room on the disk.
    DiskFull,
    /// The edit alone takes more than a session may keep.
    TooLarge,
    /// Anything else, for the log.
    Failed(String),
}

impl fmt::Display for RecordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DiskFull => f.write_str("the disk is full"),
            Self::TooLarge => f.write_str("the edit is larger than the history may be"),
            Self::Failed(reason) => f.write_str(reason),
        }
    }
}

impl std::error::Error for RecordError {}
