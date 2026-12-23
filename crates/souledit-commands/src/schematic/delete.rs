//! `/schem delete`: deletes a file.

use std::fs;
use std::sync::Arc;

use soulkit::arguments;
use soulkit::command::Required;
use soulkit::message::{Message, Tone};

use super::name::{FileName, SchematicName};
use super::{GROUP, Schematics, Shelf, failed};
use crate::{Command, Outcome, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        name: SchematicName = Required(FileName),
    }
}

pub const COMMAND: Command = Command::with(&["delete", "d"], "souledit.schematic.delete", |given, call| {
        let name = Input::read(given)?.name;
        let (shelf, all) = (call.shelf(), Arc::clone(&call.state.schematics));
        Ok(Outcome::Later(Box::new(move |_| {
            vec![delete(&shelf, &all, &name).unwrap_or_else(|what| what)]
        })))
    })
.within(&GROUP)
.text("schematic.delete")
.takes(Input::PARAMS);

fn delete(shelf: &Shelf, all: &Schematics, name: &SchematicName) -> Result<Message, Message> {
    let (key, path) = shelf.find(name, None)?;
    let shown = shelf.shown(&key);
    let deleted = all.owners.with(&shelf.folder, |known| {
        if !shelf.may_change(&key, known) {
            let what = Message::new("schematic.not-yours").arg(shown);
            return Err(what.tone(Tone::Error));
        }
        fs::remove_file(path).map_err(|error| failed(&error))?;
        known.remove(&key);
        Ok(())
    });
    deleted.map_err(|error| failed(&error))??;
    Ok(Message::new("schematic.delete.done").arg(shown))
}
