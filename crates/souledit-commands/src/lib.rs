//! SoulEdit's commands and sessions. Commands answer with what should happen instead of calling
//! the server, so everything here is tested without one.
//!
//! A new command is one file in the folder of its area plus its name in the `area!` list there.
//! It is described with [`Command::new`](CommandSpec::new), its texts go into `lang/<area>/`.

#![forbid(unsafe_code)]

pub mod blocks;
pub mod common;
pub mod edit;
mod host;
pub mod limits;
pub mod mobs;
pub mod outline;
mod run;
pub mod session;
pub mod settings;
mod state;
#[cfg(test)]
mod testing;
mod trees;

mod brush;
mod clipboard;
mod expression;
mod general;
pub mod history;
mod region;
mod selection;
mod utility;

pub use common::spec::{CommandSpec, Group, Root, SenderKind};
pub use host::{
    About, Answer, Failure, Host, Job, NewEdit, NewReplay, Outcome, Recording, Registry, Tell,
};
pub use run::{Call, click, is_bound, is_wand_on, run, run_group, suggest, use_brush};
pub use state::State;

/// What a command runs: it reads its arguments and answers.
pub type Handler = fn(&mut common::args::Reader<'_>, &Call<'_>) -> Answer;

/// A command of `SoulEdit`.
pub type Command = CommandSpec<Handler>;

/// The commands of each area, by the name of its folder here and in `lang/`.
pub const AREAS: &[(&str, &[&Command])] = &[
    ("brush", brush::COMMANDS),
    ("clipboard", clipboard::COMMANDS),
    ("general", general::COMMANDS),
    ("history", history::COMMANDS),
    ("region", region::COMMANDS),
    ("selection", selection::COMMANDS),
    ("utility", utility::COMMANDS),
];

/// Every command.
pub fn commands() -> impl Iterator<Item = &'static Command> {
    AREAS
        .iter()
        .flat_map(|(_, commands)| commands.iter().copied())
}
