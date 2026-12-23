//! What patterns and masks share when they are read from a text: the reader, errors with their
//! place, what an edit knows besides the text, and what can be typed next.
//!
//! Texts are read once per edit. What depends on the moment a text was set (the block in the
//! hand, the selection) is kept next to it as [`Captured`].

mod block;
mod error;
mod named;
mod reader;

pub use crate::common::context::{
    BlockContent, Captured, Context, Held, HeldBlocks, NoBlock, Tile,
};
pub use crate::common::shared::Text;
pub use block::StateFilter;
pub use error::{ParseError, ParseErrorKind};
pub use named::Named;
pub(crate) use named::named;
pub use reader::{Reader, Suggestions, Word};
pub(crate) use reader::{check_reach, suggest, whole};

#[cfg(test)]
mod tests;

/// How far patterns and masks may look for other blocks in each direction. It bounds the old
/// blocks the engine has to keep.
pub const MAX_DISTANCE: i32 = 128;

/// How many sections a pattern or mask may look at for one section. Nested ones that look around
/// multiply.
pub const MAX_LOOKS: u64 = 1 << 16;
