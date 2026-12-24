//! `/schem load`: makes a file the clipboard.

use std::fs::File;
use std::sync::Arc;

use souledit_core::clipboard::HeldClipboard;
use souledit_core::format::{Format, LoadOrder, Loaded, Loading};
use soulkit::arguments;
use soulkit::command::{Optional, Required};
use soulkit::message::{Click, Message, Tone};

use super::name::{FileName, SchematicName};
use super::reading::{order, remarks};
use super::{FormatName, GROUP, Running, Shelf, failed, sorted, told, upgraded};
use crate::edit::grouped;
use crate::limits::Limit;
use crate::session::{Clipboards, Slot};
use crate::{Command, Outcome, SoulEdit, Task};

arguments! {
    struct Input for SoulEdit {
        name: SchematicName = Required(FileName),
        format: Option<String> = Optional(FormatName),
    }
}

/// A file on its way into the clipboard.
struct Load {
    slot: Arc<Slot>,
    running: Running,
    stage: Stage,
}

enum Stage {
    Find {
        shelf: Shelf,
        name: SchematicName,
        format: Option<&'static Format>,
        /// All but the file.
        open: Box<dyn FnOnce(File) -> LoadOrder + Send>,
    },
    Read(Box<Loading>, Named),
    Over,
}

/// A key and how its owner calls it.
struct Named {
    key: String,
    shown: String,
}

pub const COMMAND: Command = Command::with(&["load"], "souledit.schematic.load", |given, call| {
        let input = Input::read(given)?;
        let (name, format) = sorted(input.name, input.format)?;
        let context = call.context()?;
        let limits = call.limits();
        let running = call.state.schematics.begin(call.sender)?;
        let room = call.state.room_for_clipboard(&call.session);
        let tables = (&context.states, &context.biomes);
        let order = order(call.into(), tables, room, limits.get(Limit::Entities));
        let max_volume = limits.get(Limit::Clipboard);
        let open = move |file| LoadOrder {
            format,
            ..order(Box::new(file), max_volume)
        };
        Ok(Outcome::now(Load {
            slot: Arc::clone(&call.session),
            running,
            stage: Stage::Find {
                shelf: call.shelf(),
                name,
                format,
                open: Box::new(open),
            },
        }))
    })
.within(&GROUP)
.text("schematic.load")
.takes(Input::PARAMS);

impl Load {
    fn go_on(&mut self) -> Result<Option<Vec<Message>>, Message> {
        self.running.check()?;
        match std::mem::replace(&mut self.stage, Stage::Over) {
            Stage::Find {
                shelf,
                name,
                format,
                open,
            } => {
                let (key, path) = shelf.find(&name, format)?;
                let file = File::open(path).map_err(|error| failed(&error))?;
                let loading = Loading::new(open(file)).map_err(|error| told(&error))?;
                let shown = shelf.shown(&key).to_owned();
                self.stage = Stage::Read(Box::new(loading), Named { key, shown });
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
        let one = Clipboards::one(held, Some(name.key));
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
