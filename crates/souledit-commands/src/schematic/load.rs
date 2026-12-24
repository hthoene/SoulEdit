//! `/schem load`: makes a file the clipboard.

use std::fs::File;
use std::sync::Arc;

use souledit_core::clipboard::HeldClipboard;
use souledit_core::format::{Format, LoadOrder, Loaded, Loading};
use soulkit::arguments;
use soulkit::command::{Optional, Required};
use soulkit::message::{Click, Message, Tone};

use super::name::FileName;
use super::reading::{Opened, order, remarks};
use super::{FormatName, GROUP, Running, failed, sorted, told, upgraded};
use crate::edit::grouped;
use crate::limits::Limit;
use crate::session::{Clipboards, Slot};
use crate::web::{Incoming, OrWeb, Origin};
use crate::{Answer, Call, Command, Outcome, SoulEdit, Task};

arguments! {
    struct Input for SoulEdit {
        name: Origin = Required(OrWeb(FileName)),
        format: Option<String> = Optional(FormatName),
    }
}

/// A file on its way into the clipboard.
struct Load {
    slot: Arc<Slot>,
    running: Running,
    /// Whether each paste turns by a random quarter turn.
    at_random: bool,
    stage: Stage,
}

enum Stage {
    Find {
        from: Incoming,
        format: Option<&'static Format>,
        /// All but the file.
        open: Box<dyn FnOnce(Opened) -> LoadOrder + Send>,
    },
    Read(Box<Loading>, Named),
    Over,
}

/// The key of a file here, and what it is called.
struct Named {
    key: Option<String>,
    shown: String,
}

pub const COMMAND: Command = Command::with(&["load"], "souledit.schematic.load", |given, call| {
        let input = Input::read(given)?;
        let (from, format) = sorted(input.name, input.format, Origin::text, Origin::parse)?;
        load(call, from, format, false)
    })
.within(&GROUP)
.text("schematic.load")
.takes(Input::PARAMS);

/// Loads a file as the only clipboard, which each paste turns if `at_random`.
pub(super) fn load(
    call: &Call<'_>,
    from: Origin,
    format: Option<&'static Format>,
    at_random: bool,
) -> Answer {
    let context = call.context()?;
    let limits = call.limits();
    let running = call.state.schematics.begin(call.sender)?;
    let from = Incoming::new(call, from, call.shelf(), &running)?;
    let room = call.state.room_for_clipboard(&call.session);
    let tables = (&context.states, &context.biomes);
    let order = order(call.into(), tables, room, limits.get(Limit::Entities));
    let max_volume = limits.get(Limit::Clipboard);
    let open = move |file| LoadOrder {
        format,
        ..order(file, max_volume)
    };
    Ok(Outcome::now(Load {
        slot: Arc::clone(&call.session),
        running,
        at_random,
        stage: Stage::Find {
            from,
            format,
            open: Box::new(open),
        },
    }))
}

impl Load {
    fn go_on(&mut self) -> Result<Option<Vec<Message>>, Message> {
        self.running.check()?;
        match std::mem::replace(&mut self.stage, Stage::Over) {
            Stage::Find { from, format, open } => {
                let (file, name) = match from {
                    Incoming::Here(shelf, name) => {
                        let (key, path) = shelf.find(&name, format)?;
                        let file = File::open(path).map_err(|error| failed(&error))?;
                        let shown = shelf.shown(&key).to_owned();
                        let key = Some(key);
                        (file.into(), Named { key, shown })
                    }
                    Incoming::Web(mut download) => {
                        let shown = download.name().to_owned();
                        (download.take()?, Named { key: None, shown })
                    }
                };
                let loading = Loading::new(open(file)).map_err(|error| told(&error))?;
                self.stage = Stage::Read(Box::new(loading), name);
                Ok(None)
            }
            Stage::Read(mut loading, name) => {
                let Some(loaded) = loading.step().map_err(|error| told(&error))? else {
                    self.stage = Stage::Read(loading, name);
                    return Ok(None);
                };
                Ok(Some(self.keep(loaded, name)))
            }
            Stage::Over => Ok(Some(Vec::new())),
        }
    }

    /// Makes the file the clipboard and tells about it.
    fn keep(&self, loaded: Loaded, name: Named) -> Vec<Message> {
        let remarks = remarks(&loaded);
        let content = loaded.clipboard.content();
        let (blocks, entities) = content.map_or((0, 0), |c| (c.blocks(), c.entity_count()));
        let held = HeldClipboard::new(Arc::new(loaded.clipboard));
        let one = Clipboards::one(held, name.key).with(Vec::new(), self.at_random);
        self.slot
            .change(|session| session.set_clipboards(Some(one)));
        let paste = |command: &str| {
            Message::text(command)
                .tone(Tone::Command)
                .click(Click::Suggest(command.to_owned()))
        };
        let mut lines = vec![
            Message::new("schematic.load.done")
                .arg(name.shown)
                .arg(grouped(blocks))
                .arg(loaded.format.name())
                .arg(paste("//paste")),
        ];
        if entities > 0 {
            let line = Message::new("schematic.load.with-entities").arg(grouped(entities));
            lines.push(line.arg(paste("//paste -e")));
        }
        lines.extend(remarks);
        lines
    }
}

impl Task for Load {
    fn waits(&self) -> bool {
        matches!(&self.stage, Stage::Find { from, .. } if from.is_away())
    }

    fn wait(&mut self, show: &mut dyn FnMut(Message)) {
        if let Stage::Find { from, .. } = &mut self.stage {
            from.wait(show);
        }
    }

    fn step(&mut self) -> Option<Vec<Message>> {
        self.go_on().unwrap_or_else(|what| Some(vec![what]))
    }

    fn progress(&self) -> Option<Message> {
        match &self.stage {
            Stage::Read(loading, _) => upgraded(loading),
            _ => None,
        }
    }
}
