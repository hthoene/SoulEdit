//! What can be wrong with a file.

use std::fmt;
use std::io::{self, ErrorKind};

use super::Format;
use crate::clipboard::Missing;
use crate::common::nbt::NbtError;
use crate::common::state::DataVersion;
use crate::upgrade::Refused;

/// Why a file is not loaded or a clipboard not saved.
#[derive(Debug)]
pub enum FormatError {
    /// The disk or the system.
    Io(io::Error),
    /// The file is cut off, or its parts contradict each other.
    Damaged,
    /// The file is of no format that anybody here knows.
    Unknown,
    /// The file is of a format, named here, that cannot be read.
    Unread(&'static str),
    /// The file is of this format, not of the one asked for.
    Other(&'static Format),
    /// The file has no blocks.
    NoBlocks,
    /// More blocks than allowed.
    TooLarge {
        /// The volume of the box.
        volume: u64,
        /// The limit.
        most: u64,
    },
    /// The parts of the file name more block states together than a file can have here.
    TooManyStates {
        /// The limit.
        most: u32,
    },
    /// More block entities than allowed.
    TooManyBlockEntities {
        /// The limit.
        most: u64,
    },
    /// The clipboards of all players take as much memory as they may.
    MemoryFull,
    /// The clipboard would take more of the disk than one may.
    DiskFull,
    /// The file is of a version of the game whose blocks had numbers, or that nobody knows.
    TooOld(DataVersion),
    /// The file is of an older version of the game, and nobody is there to upgrade it.
    NotUpgraded,
    /// To upgrade a part of the file would take more memory than the server allows.
    UpgradeTooLarge,
    /// The operator has not allowed the plugin to have it upgraded.
    UpgradeDenied,
    /// The server does not upgrade the blocks of the file, and says why.
    UpgradeRefused(String),
    /// The format has no room for so large a clipboard.
    NoRoom,
    /// The clipboard has no blocks to save.
    NoContent(Missing),
}

impl From<NbtError> for FormatError {
    fn from(error: NbtError) -> Self {
        match error {
            NbtError::Io(error) => error.into(),
            NbtError::TooLong => Self::NoRoom,
            _ => Self::Damaged,
        }
    }
}

impl From<Refused> for FormatError {
    fn from(why: Refused) -> Self {
        match why {
            Refused::TooLarge => Self::UpgradeTooLarge,
            Refused::Denied => Self::UpgradeDenied,
            Refused::Other(why) => Self::UpgradeRefused(why),
        }
    }
}

impl From<io::Error> for FormatError {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            ErrorKind::FileTooLarge => Self::DiskFull,
            // What unpacking says of data that is not packed like that.
            ErrorKind::InvalidData | ErrorKind::InvalidInput | ErrorKind::UnexpectedEof => {
                Self::Damaged
            }
            _ => Self::Io(error),
        }
    }
}

impl fmt::Display for FormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "{error}"),
            Self::Damaged => f.write_str("the file is damaged"),
            Self::Unknown => f.write_str("the file is no schematic"),
            Self::Unread(name) => write!(f, "files of the format {name} cannot be read"),
            Self::Other(format) => write!(f, "the file is of the format {}", format.name()),
            Self::NoBlocks => f.write_str("the file has no blocks"),
            Self::TooLarge { volume, most } => write!(f, "{volume} blocks, at most {most}"),
            Self::TooManyStates { most } => write!(f, "more than {most} names of blocks"),
            Self::TooManyBlockEntities { most } => {
                write!(f, "more than {most} blocks with data")
            }
            Self::MemoryFull => f.write_str("the memory for clipboards is full"),
            Self::DiskFull => f.write_str("too large for a clipboard on disk"),
            Self::TooOld(version) => write!(f, "the file has the old data version {}", version.0),
            Self::NotUpgraded => f.write_str("files of older versions are not loaded"),
            Self::UpgradeTooLarge => f.write_str("upgrading it takes too much memory"),
            Self::UpgradeDenied => f.write_str("upgrading it is not allowed"),
            Self::UpgradeRefused(why) => write!(f, "its blocks are not upgraded: {why}"),
            Self::NoRoom => f.write_str("too large for this format"),
            Self::NoContent(missing) => write!(f, "the clipboard is empty: {missing:?}"),
        }
    }
}

impl std::error::Error for FormatError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}
