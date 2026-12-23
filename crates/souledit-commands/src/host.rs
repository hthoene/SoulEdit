//! What commands ask of the server and what they answer.

use crate::Command;
use crate::common::caller::Caller;
use crate::common::config::Problem;
use crate::common::fault::Fault;
use crate::common::message::Message;

/// The server as the sender of a command sees it. No answer may wait for a file or a world.
pub trait Host: Caller {
    /// Which build runs where.
    fn about(&self) -> About;

    /// Whether the sender has a permission.
    fn may(&self, node: &str) -> bool;

    /// The id of the world the sender is in; `None` for the console.
    fn world(&self) -> Option<String>;

    /// Milliseconds on a clock that never goes back.
    fn now_ms(&self) -> u64;

    /// How long a tick takes on average, in milliseconds.
    fn tick_ms(&self) -> Option<f64>;

    /// The ids in a registry of the game.
    fn ids(&self, registry: Registry) -> Vec<String>;

    /// Reads the texts an admin has changed. Touches files, so only for [`Outcome::Later`].
    fn reload_texts(&self) -> Vec<Problem>;
}

/// Something the game has a list of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Registry {
    /// Blocks.
    Blocks,
    /// Items.
    Items,
}

/// Which build of the plugin runs on which server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct About {
    /// The plugin's version.
    pub version: &'static str,
    /// The build's format: native or WASM.
    pub format: &'static str,
    /// Name and version of the server.
    pub server: String,
}

/// What a command wants to happen.
pub enum Outcome {
    /// Answer the sender, one message per line.
    Reply(Vec<Message>),
    /// Work off the tick and answer the sender then.
    Later(Job),
}

/// Work in the background: files, long computing.
pub type Job = Box<dyn FnOnce(&dyn Host) -> Vec<Message> + Send>;

impl Outcome {
    /// Answers with one line.
    pub fn reply(message: Message) -> Self {
        Self::Reply(vec![message])
    }
}

impl std::fmt::Debug for Outcome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Reply(lines) => f.debug_tuple("Reply").field(lines).finish(),
            Self::Later(_) => f.write_str("Later"),
        }
    }
}

/// How a command ends.
pub type Answer = Result<Outcome, Failure>;

/// Why a command does nothing.
#[derive(Clone, Debug)]
pub enum Failure {
    /// Something is wrong with the typed line.
    Typed(Fault),
    /// Something else is wrong; the message says what to do.
    Refused(Message),
    /// The player has to confirm it first; the message says why.
    Confirm(Message),
    /// Another command shall run instead, which the player has confirmed.
    Confirmed(&'static Command, String),
}

impl From<Fault> for Failure {
    fn from(fault: Fault) -> Self {
        Self::Typed(fault)
    }
}

impl From<Message> for Failure {
    fn from(message: Message) -> Self {
        Self::Refused(message)
    }
}
