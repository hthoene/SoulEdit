//! NBT, the game's tree of named values: in memory, in binary form and as text (SNBT). Everything
//! read is checked against [`Limits`] before memory is reserved.

mod binary;
mod snbt;
mod stream;
mod tag;

pub use binary::{EncodedCompound, NbtError, read_named, write_named};
pub use snbt::{SnbtError, SnbtErrorKind, parse, parse_prefix};
pub use stream::{Event, Numbers, Stream, StreamWriter};
pub use tag::{Compound, Tag};

/// Bounds for data from outside.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// The most compounds and lists inside each other. Reading calls itself once per level.
    pub depth: u16,
    /// The most bytes the tree may take in memory.
    pub bytes: usize,
}

impl Limits {
    /// The game's own depth of 512, with a bound for the memory.
    pub const fn of_bytes(bytes: usize) -> Self {
        Self { depth: 512, bytes }
    }
}

/// What is left of [`Limits`] while reading.
#[derive(Debug)]
struct Budget {
    depth: u16,
    bytes: usize,
}

impl Budget {
    const fn new(limits: Limits) -> Self {
        Self {
            depth: limits.depth,
            bytes: limits.bytes,
        }
    }

    /// Takes the memory of `count` values of `size` bytes, `None` if that is too much.
    fn take(&mut self, count: usize, size: usize) -> Option<()> {
        self.bytes = self.bytes.checked_sub(count.checked_mul(size)?)?;
        Some(())
    }

    /// Goes one level down, `None` if that is too deep. Going up again is `depth += 1`.
    const fn enter(&mut self) -> Option<()> {
        match self.depth.checked_sub(1) {
            Some(depth) => {
                self.depth = depth;
                Some(())
            }
            None => None,
        }
    }
}
