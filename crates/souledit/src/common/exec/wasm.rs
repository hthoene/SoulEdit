//! The WASM build: a component in the sandbox of Soulshale's WASM layer.

// Links the plugin interface into the component.
use soulshale_wasm_guest as _;

/// The build's format, as shown to players.
pub const FORMAT: &str = "WASM";

/// Whether players get suggestions from the event, which runs off the tick and knows where a text
/// belongs. A WASM plugin gets the event only after an admin has allowed it.
pub const SUGGEST_BY_EVENT: bool = false;
