//! SoulEdit's commands and sessions. Commands answer with what should happen instead of calling
//! the server, so everything here is tested without one.
//!
//! A new command is one file in the folder of its area plus its name in the `area!` list there.
//! Its texts go into `lang/<area>/`.

#![forbid(unsafe_code)]

pub mod common;
mod host;
#[cfg(test)]
mod testing;

mod general;

pub use common::spec::{CommandSpec, Group};
pub use host::{About, Host, Outcome};

/// What a command runs.
pub type Handler = fn(&dyn Host) -> Outcome;

/// A command of `SoulEdit`.
pub type Command = CommandSpec<Handler>;

/// The commands of each area, by the name of its folder here and in `lang/`.
pub const AREAS: &[(&str, &[&Command])] = &[("general", general::COMMANDS)];

/// Every command.
pub fn commands() -> impl Iterator<Item = &'static Command> {
    AREAS
        .iter()
        .flat_map(|(_, commands)| commands.iter().copied())
}
