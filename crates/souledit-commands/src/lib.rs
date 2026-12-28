//! SoulEdit's commands and sessions. Commands answer with what should happen instead of calling
//! the server, so everything here is tested without one.
//!
//! A new command is one file in the folder of its area plus its name in the `area!` list there.
//! It is described with [`Command::with`](soulkit::command::Command::with), its texts go into
//! `lang/<area>/`.

#![forbid(unsafe_code)]

mod block_colors;
pub mod blocks;
mod click;
mod colors;
pub mod deletion;
pub mod edit;
pub mod exchange;
pub mod foreign;
mod full_copy;
pub mod global_mask;
pub mod global_transform;
mod host;
pub mod identities;
pub mod limits;
pub mod log;
pub mod mobs;
mod ores;
pub mod outline;
mod paths;
pub mod permissions;
#[cfg(test)]
mod reference;
mod run;
pub mod session;
pub mod settings;
mod sizes;
mod state;
mod terrain;
#[cfg(test)]
mod testing;
mod trees;

mod biome;
mod brush;
mod chunk;
mod clipboard;
mod expression;
mod general;
mod generation;
pub mod history;
mod navigation;
mod pickaxe;
pub mod placeholder;
pub mod preview;
mod region;
mod schematic;
mod selection;
mod snapshot;
mod tool;
mod utility;
pub mod web;

pub use brush::{Drawn, Question, Reply, Then, Used, list_group};
pub use click::{Click, Taker, click, is_off_hand_brush, scroll, taker};
pub use host::{
    Activity, Answer, ChunkFacts, ChunkState, CommandsAt, Failure, Hand, Host, Job, Look, Move,
    NewDeletion, NewEdit, NewReplay, NewRestoring, Next, Outcome, PlayerNames, Recording, Registry,
    RunningEdit, Task, Tell,
};
pub use run::{Call, run};
pub use schematic::Shelf;
pub use state::{ClipboardRoom, State};

use std::sync::Arc;

use session::Clipboards;
use settings::Settings;
use souledit_core::common::context::Context;
use souledit_core::snapshot::{Search, Zone};
use soulkit::command::line::Brackets;
use soulkit::command::preset::{HasPresets, Params, Presets, params_of};
use soulkit::command::{self, App, args};

/// The plugin, as its argument types see it.
#[derive(Clone, Copy, Debug)]
pub struct SoulEdit;

impl App for SoulEdit {
    type Own = Own;
    /// Our own [`Outcome`] says what a command wants.
    type Effect = ();

    /// `stone[a=b, c=d]` is one piece.
    const BRACKETS: Brackets = Brackets::Together;
}

/// What argument types know besides the server.
#[derive(Clone, Debug, Default)]
pub struct Own {
    /// What patterns and masks refer to. `None` until the server has told us its blocks.
    pub context: Option<Context>,
    /// The schematics of the sender.
    pub shelf: Option<Shelf>,
    /// The images for brushes.
    pub images: Option<Shelf>,
    /// The clipboards of the sender.
    pub clipboards: Option<Clipboards>,
    /// Where the snapshots of the world are. `None` without a world.
    pub snapshots: Option<Search>,
    /// The time zone of the server.
    pub zone: Zone,
    /// The names of the brushes that the sender has saved.
    pub presets: Vec<String>,
    /// The settings, for the defaults and limits of arguments.
    pub settings: Arc<Settings>,
}

impl Own {
    /// The same for texts that refer to something else, such as the block a tool has hit.
    fn within(&self, context: Context) -> Self {
        Self {
            context: Some(context),
            shelf: None,
            images: None,
            clipboards: None,
            snapshots: None,
            zone: self.zone.clone(),
            presets: Vec::new(),
            settings: Arc::clone(&self.settings),
        }
    }
}

impl HasPresets for SoulEdit {
    fn params() -> Params<Self> {
        params_of(COMMANDS)
    }

    fn presets(own: &Own) -> Presets<Self> {
        own.settings.defaults.clone()
    }
}

/// What a command runs: it reads its arguments and answers.
pub type Handler = fn(&mut Reader<'_>, &Call<'_>) -> Answer;

/// A command of `SoulEdit`.
pub type Command = command::Command<SoulEdit, Handler>;

/// Commands that share a first word.
pub type Group = command::Group<SoulEdit>;

/// Gives a command its arguments.
pub type Reader<'a> = args::Reader<'a, SoulEdit>;

/// An argument in the description of a command.
pub type Param = args::Param<SoulEdit>;

/// The commands of each area, which has a folder here and in `lang/`.
pub const COMMANDS: command::Commands<SoulEdit, Handler> = &[
    biome::COMMANDS,
    brush::COMMANDS,
    chunk::COMMANDS,
    clipboard::COMMANDS,
    general::COMMANDS,
    generation::COMMANDS,
    history::COMMANDS,
    navigation::COMMANDS,
    pickaxe::COMMANDS,
    region::COMMANDS,
    schematic::COMMANDS,
    selection::COMMANDS,
    snapshot::COMMANDS,
    tool::COMMANDS,
    utility::COMMANDS,
];

/// Texts that had another key before the library or several commands had them.
pub const RENAMED_TEXTS: &[(&str, &str)] = &[
    ("chunk.delchunks.age", "common.kind.span"),
    ("chunk.delchunks.not-age", "common.not-span"),
    ("common.kind.age", "common.kind.span"),
    ("common.no-age", "common.not-span"),
    ("general.help.aliases", "common.help.aliases"),
    ("general.help.group", "common.help.group"),
    ("general.help.permission", "common.help.permission"),
    ("general.help.title", "common.help.title"),
    ("general.help.topic", "common.kind.topic"),
    ("general.reload.done", "common.reload.done"),
    ("general.reload.kept", "common.reload.kept"),
    ("general.reload.texts", "common.reload.texts"),
];
