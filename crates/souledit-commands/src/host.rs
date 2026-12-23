//! What commands ask of the server and what they answer.

use crate::common::message::Message;

/// The server as a command sees it.
pub trait Host {
    /// Which build runs where.
    fn about(&self) -> About;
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
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Answer the sender.
    Reply(Message),
}
