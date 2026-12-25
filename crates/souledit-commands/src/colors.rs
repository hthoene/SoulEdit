//! The colours of all messages: those every plugin has, and what the file had before them.

use soulkit::color_settings;
use soulkit::config::Former;

color_settings! {
    /// The colours of messages.
    pub struct Colors {}
}

/// The colours that `config.toml` had until 0.1.0, with their defaults.
pub const FORMER: &[Former] = &[
    ("result", "\"light_purple\"", "text"),
    ("error", "\"red\"", "error"),
    ("hint", "\"gray\"", "hint"),
    ("heading", "\"light_purple\"", "heading"),
    ("heading-line", "\"yellow\"", ""),
    ("description", "\"white\"", ""),
    ("label", "\"yellow\"", ""),
    ("value", "\"gold\"", "value"),
    ("name", "\"gold\"", "name"),
    ("command", "\"aqua\"", "command"),
    ("place", "\"blue\"", ""),
    ("schematic", "\"dark_green\"", ""),
];
