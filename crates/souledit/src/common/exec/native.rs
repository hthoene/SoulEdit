//! The native build: a library inside the server's process.

use std::thread::available_parallelism;

/// The memory for all clipboards together, in bytes, unless configured.
pub const DEFAULT_CLIPBOARDS: usize = 64 << 20;

/// The memory for all running edits together, in bytes, unless configured.
pub const DEFAULT_MEMORY: usize = 256 << 20;

/// The build's format, as shown to players.
pub const FORMAT: &str = "native";

/// A worker goes on as long as there are jobs.
pub(super) const JOBS_PER_CALL: usize = usize::MAX;

/// As many as an admin wants.
pub const fn workers(wanted: usize) -> usize {
    wanted
}

/// Half of the cores, at most eight; the server needs the others.
pub fn default_workers() -> usize {
    available_parallelism().map_or(1, |cores| (cores.get() / 2).clamp(1, 8))
}

/// Whether players get suggestions from the event, which runs off the tick and knows where a text
/// belongs.
pub const SUGGEST_BY_EVENT: bool = true;
