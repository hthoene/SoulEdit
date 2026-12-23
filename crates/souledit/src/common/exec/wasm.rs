//! The WASM build: a component in the sandbox of Soulshale's WASM layer.

// Links the plugin interface into the component.
use soulshale_wasm_guest as _;

/// The build's format, as shown to players.
pub const FORMAT: &str = "WASM";
