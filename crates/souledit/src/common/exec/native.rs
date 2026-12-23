//! The native build: a library inside the server's process.

/// The build's format, as shown to players.
pub const FORMAT: &str = "native";

/// Whether players get suggestions from the event, which runs off the tick and knows where a text
/// belongs.
pub const SUGGEST_BY_EVENT: bool = true;
