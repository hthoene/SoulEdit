//! The clipboard: copied blocks that are pasted elsewhere, turned and mirrored on the way.
//!
//! A [`Clipboard`] never changes once it is filled, so a paste shares it while its player copies
//! something else. [`HeldClipboard`] adds how the player has turned it. What reads its blocks goes
//! through [`Tile`](crate::common::context::Tile), so a paste can also take them from elsewhere.

mod content;
mod copies;
mod copy;
mod held;
mod paste;
mod survey;
#[cfg(test)]
mod tests;

pub use content::{Clipboard, Content, ContentBuilder, Missing};
pub(crate) use content::{Grid, PackedContent};
pub use copies::Copies;
pub use copy::Copy;
pub use held::{Filter, HeldClipboard};
pub use paste::Paste;
pub use survey::ClipboardSurvey;
