//! Edits that other plugins order, without the server: from a request to the edit a command would
//! give, whose turn it is, and what has become of it. Section 13 of the architecture plan says
//! what the fields mean.
//!
//! [`Around::edit`] makes an edit of a request, [`Orders`] starts it when nothing before it stands
//! in its way, and [`Replaying`] finds the edit that a plugin wants to take back or repeat.
//! A [`Step::Build`] puts several parts together, as agents build.
//! [`Clipboards`] keeps what plugins copy, load and put together, and [`FileWork`] loads and saves.

mod building;
mod clipboards;
mod files;
mod orders;
mod plugin;
mod replaying;
mod request;
#[cfg(test)]
mod tests;

pub use building::{BuildPart, Counted, Making};
pub use clipboards::{About, Clipboards, Part, Placed};
pub use files::{FileWork, Filed, Found, MOST_BYTES, SaveRequest, Source, home_of};
pub use orders::{Cancelled, Ended, Ending, Entered, Kind, Order, Orders, Status, Touched};
pub use plugin::Plugin;
pub use replaying::{Build, Replaying, builds, is_next, latest};
pub use request::{
    Around, Bound, CopyRequest, Copying, EditRequest, ForeignEdit, Keeper, Keeping, Pasting,
    Refused, Step, TextKind,
};
pub use request::{present, shape_of};
pub(crate) use request::{read_sections, turned};
