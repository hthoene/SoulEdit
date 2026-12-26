//! The edit engine: brings operations into the world without holding up ticks.
//!
//! There is one [`Engine`] per world. Its owner calls [`Engine::slice`] every tick while there is
//! work: the slice reads old sections and writes finished ones within a time budget, and
//! everything else runs as jobs on the [`Executor`]. Nothing here asks for the time or starts a
//! thread by itself, so tests decide about both.

mod allowed;
mod budget;
mod compute;
mod edit;
mod entities;
mod executor;
mod loading;
mod memory;
mod paying;
mod plan;
mod recorder;
mod rehearsal;
mod running;
mod searching;
mod sessions;
mod slice;
#[cfg(test)]
mod tests;
mod updating;
mod view;
mod waiting;

pub use allowed::{Allowed, Forbidden};
pub use budget::Settings;
pub use edit::{Edit, EditId, End, Failure, Finished, Progress, SessionId, Summary};
pub use executor::{Executor, Piece, Urgency};
pub use memory::Memory;
pub(crate) use memory::Permit;
pub use paying::{Answer, Charge, Items, Lack, Missing, Payment, Purse, Terms, Unpaid, merge};
pub use plan::retain_unused;
pub use recorder::{Change, EntityChange, EntityTruth, RecordError, Recorder};
pub use rehearsal::{Rehearsal, Rehearsed};
pub use sessions::Sessions;
pub use slice::Engine;
pub use updating::Updates;
