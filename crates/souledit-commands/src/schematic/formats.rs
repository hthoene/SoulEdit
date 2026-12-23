//! `/schem formats`: lists the formats.

use souledit_core::format::FORMATS;
use soulkit::message::{Message, Tone};

use super::GROUP;
use crate::{Command, Outcome};

pub const COMMAND: Command = Command::with(&["formats", "listformats", "f"], "souledit.schematic.formats", |_, _| {
        let mut lines = vec![Message::new("schematic.formats.title").tone(Tone::Accent)];
        lines.extend(FORMATS.iter().map(|format| {
            let use_for = if format.is_written() {
                Message::new("schematic.formats.both")
            } else {
                Message::new("schematic.formats.load")
            };
            let keeps = match (format.keeps_biomes, format.keeps_entities) {
                (true, true) => Message::new("schematic.formats.all"),
                (true, false) => Message::new("schematic.formats.biomes"),
                (false, true) => Message::new("schematic.formats.entities"),
                (false, false) => Message::new("schematic.formats.blocks"),
            };
            Message::new("schematic.formats.line")
                .arg(Message::text(format.names.join(", ")).tone(Tone::Accent))
                .arg(format!(".{}", format.extension))
                .arg(use_for)
                .arg(keeps)
        }));
        lines.push(Message::new("schematic.formats.no-entities").tone(Tone::Quiet));
        Ok(Outcome::Reply(lines))
    })
.within(&GROUP)
.text("schematic.formats");
