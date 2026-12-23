//! Texts for players. The server has the language files and shows each player their language.

use souledit_commands::common::message::Message;
use soulshale_plugin::{Component, Text};

/// The message as the server takes it.
pub fn text(message: Message) -> Text {
    Component::translatable(message.key)
        .args(message.args)
        .into()
}
