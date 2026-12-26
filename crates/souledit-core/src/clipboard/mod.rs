//! The clipboard: copied blocks that are pasted elsewhere, turned and mirrored on the way.
//!
//! A [`Clipboard`] never changes once it is filled, so a paste shares it while its player copies
//! something else. [`HeldClipboard`] adds how the player has turned it. What reads its blocks goes
//! through [`Tile`](crate::common::context::Tile), so a paste can also take them from elsewhere.

mod carry;
mod content;
mod copies;
mod copy;
mod file;
mod grab;
mod held;
mod late;
mod making;
mod paste;
mod pieces;
mod regenerate;
mod slanted;
mod store;
mod straight;
mod survey;
#[cfg(test)]
mod tests;

pub use carry::PastedEntities;
pub use content::{Clipboard, Content, ContentBuilder, Missing, Room};
pub(crate) use content::{Grid, Packed};
pub use copies::Copies;
pub use copy::Copy;
pub(crate) use file::Swap;
pub use file::{ClipFile, Vault};
pub use grab::{Grab, Grabbed};
pub use held::{Filter, HeldClipboard};
pub use late::once_filled;
pub use making::{Making, Read};
pub use paste::Paste;
pub(crate) use paste::put;
pub use pieces::{Pieces, Strew};
pub use regenerate::Regenerate;
pub use store::{Opening, Storing};
pub(crate) use straight::Straightening;
pub use survey::ClipboardSurvey;
