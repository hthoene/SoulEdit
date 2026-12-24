//! `/schem move`: puts the file the clipboard comes from into another folder.

use std::fs;
use std::io::ErrorKind;
use std::sync::Arc;

use soulkit::arguments;
use soulkit::command::Required;
use soulkit::message::{Message, Tone};

use super::{FolderName, GROUP, SchematicName, Schematics, Shelf, failed};
use crate::session::Slot;
use crate::{Command, Outcome, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        folder: Option<SchematicName> = Required(FolderName),
    }
}

pub const COMMAND: Command = Command::with(&["move"], "souledit.schematic.move", |given, call| {
        let folder = Input::read(given)?.folder;
        let key = call.session.with(|session| session.schematic().map(str::to_owned));
        call.takes_first();
        let key = key.ok_or_else(|| Message::new("schematic.move.no-file"))?;
        let shelf = call.shelf();
        let folder = match folder {
            Some(folder) => shelf.key(&folder)? + "/",
            None => shelf.top().to_owned(),
        };
        let file = key.rsplit('/').next().unwrap_or(&key);
        let to = format!("{folder}{file}");
        let (all, slot) = (Arc::clone(&call.state.schematics), Arc::clone(&call.session));
        Ok(Outcome::Later(Box::new(move |_| {
            let moved = put(&shelf, &all, &slot, (&key, &to));
            vec![moved.unwrap_or_else(|what| what.tone(Tone::Error))]
        })))
    })
.within(&GROUP)
.text("schematic.move")
.takes(Input::PARAMS);

fn put(
    shelf: &Shelf,
    all: &Schematics,
    slot: &Slot,
    (from, to): (&str, &str),
) -> Result<Message, Message> {
    let (old, new) = (shelf.path(from)?, shelf.path(to)?);
    let moved = all.owners.with(&shelf.folder, |known| {
        match fs::metadata(&old) {
            Err(error) if error.kind() == ErrorKind::NotFound => {
                return Err(Message::new("schematic.not-found").arg(shelf.shown(from)));
            }
            Err(error) => return Err(failed(&error)),
            Ok(_) => {}
        }
        if !shelf.may_change(from, known) {
            return Err(Message::new("schematic.not-yours").arg(shelf.shown(from)));
        }
        if fs::symlink_metadata(&new).is_ok() {
            return Err(Message::new("schematic.move.exists").arg(shelf.shown(to)));
        }
        let made = new.parent().map_or(Ok(()), fs::create_dir_all);
        made.and_then(|()| fs::rename(&old, &new))
            .map_err(|error| failed(&error))?;
        if let Some(owner) = known.remove(from) {
            known.insert(to.to_owned(), owner);
        }
        Ok(())
    });
    moved.map_err(|error| failed(&error))??;
    slot.change(|session| session.move_schematic(from, to.to_owned()));
    Ok(Message::new("schematic.move.done").arg(shelf.shown(to)))
}
