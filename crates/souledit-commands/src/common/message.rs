//! Texts for players: a key of the language files and its arguments. The server fills in the
//! text in the language of each player.

/// A text for a player.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    /// Key in the language files.
    pub key: &'static str,
    /// What the placeholders of the text stand for, in order.
    pub args: Vec<String>,
}

impl Message {
    /// A text without arguments.
    pub const fn new(key: &'static str) -> Message {
        Message {
            key,
            args: Vec::new(),
        }
    }

    /// Adds the next argument.
    #[must_use]
    pub fn arg(mut self, arg: impl Into<String>) -> Message {
        self.args.push(arg.into());
        self
    }
}
