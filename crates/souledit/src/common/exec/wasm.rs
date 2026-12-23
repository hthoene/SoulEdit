//! The WASM build: a component in the sandbox of Soulshale's WASM layer.

// Links the plugin interface into the component.
use soulshale_wasm_guest as _;

/// The memory for all clipboards together, in bytes, unless configured.
pub const DEFAULT_CLIPBOARDS: usize = 16 << 20;

/// The memory for all running edits together, in bytes, unless configured.
pub const DEFAULT_MEMORY: usize = 32 << 20;

/// The build's format, as shown to players.
pub const FORMAT: &str = "WASM";

/// While a job runs, the worlds wait for this plugin, so they get a turn after each one.
pub(super) const JOBS_PER_CALL: usize = 1;

/// More than one would wait for each other.
pub const fn workers(_wanted: usize) -> usize {
    1
}

/// The sandbox runs one call at a time.
pub const fn default_workers() -> usize {
    1
}

/// Whether players get suggestions from the event, which runs off the tick and knows where a text
/// belongs. A WASM plugin gets the event only after an admin has allowed it.
pub const SUGGEST_BY_EVENT: bool = false;
