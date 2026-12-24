//! Edits that other plugins order, without the server: from a request to the edit a command would
//! give, whose turn it is, and what has become of it. Section 13 of the architecture plan says
//! what the fields mean.
//!
//! [`Around::edit`] makes an edit of a request, [`Orders`] starts it when nothing before it stands
//! in its way, and [`Replaying`] finds the edit that a plugin wants to take back or repeat.

mod orders;
mod plugin;
mod replaying;
mod request;
#[cfg(test)]
mod tests;

pub use orders::{Cancelled, Ended, Ending, Entered, Kind, Order, Orders, Status, Touched};
pub use plugin::Plugin;
pub use replaying::Replaying;
pub use request::{Around, EditRequest, ForeignEdit, Keeper, Keeping, Refused, Step, TextKind};
