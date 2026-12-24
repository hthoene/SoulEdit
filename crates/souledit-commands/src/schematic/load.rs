//! `/schem load`: makes a file the clipboard.

use std::fs::File;
use std::sync::Arc;

use souledit_core::clipboard::HeldClipboard;
use souledit_core::format::{Format, LoadOrder, Loaded, Loading};
use soulkit::arguments;
use soulkit::command::{Optional, Required};
use soulkit::message::{Click, Message, Tone};

use super::name::{FileName, SchematicName};
use super::{FormatName, GROUP, Running, Shelf, failed, sorted, told, upgraded};
use crate::edit::grouped;
use crate::limits::Limit;
use crate::session::Slot;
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
        let (states, biomes) = (Arc::clone(&context.states), Arc::clone(&context.biomes));
        let room = call.state.room_for_clipboard(&call.session);
        let upgraders = call.state.schematics.upgraders(call, call.settings.schematics.load_older);
        let open = move |file| LoadOrder {
            file: Box::new(file),
            format,
            states,
            biomes,
            room,
            max_volume: limits.get(Limit::Clipboard),
            max_block_entities: limits.get(Limit::BlockEntities),
            max_entities: limits.get(Limit::Entities),
            upgraders,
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
        let content = loaded.clipboard.content();
        let (blocks, entities) = content.map_or((0, 0), |c| (c.blocks(), c.entity_count()));
        let held = HeldClipboard::new(Arc::new(loaded.clipboard));
        self.slot
            .change(|session| session.load_clipboard(held, name.key));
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
        let mut tell = |what: Message| lines.push(what.tone(Tone::Error));
        if loaded.unknown_count > 0 {
            let more = u32::try_from(loaded.unknown.len()).unwrap_or(u32::MAX);
            let names = loaded.unknown.join(", ");
            let more = loaded.unknown_count.saturating_sub(more);
            tell(if more == 0 {
                Message::new("schematic.load.unknown").arg(names)
            } else {
                Message::new("schematic.load.unknown-more").arg(names).arg(more)
            });
        }
        let left_out = loaded.left_out;
        if let Some([count, most]) = left_out.too_many {
            let what = Message::new("schematic.load.many-entities");
            tell(what.arg(grouped(count)).arg(grouped(most)));
        }
        if left_out.block_entities > 0 {
            let what = Message::new("schematic.load.lost-data");
            tell(what.arg(grouped(left_out.block_entities)));
        }
        if left_out.entities > 0 {
            let what = Message::new("schematic.load.lost-entities");
            tell(what.arg(grouped(left_out.entities)));
        }
        if loaded.is_newer {
            tell(Message::new("schematic.load.newer"));
        }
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
