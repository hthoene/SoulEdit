//! Runs edits: one engine per world, called every tick while there is work, and the order of
//! each session's edits over all worlds.

mod board;
mod edits;
mod order;
mod world;

pub use board::{Rates, WorldActivity};
pub use edits::{Config, Edits, Reservation};
pub use order::{Handle, Listener, Order, Prepare, Start, Work};
