//! `/schem delete`: deletes a file, or all that the player has saved.

use std::fs;
use std::path::Path;
use std::sync::Arc;

use soulkit::arguments;
use soulkit::command::caller::Caller;
use soulkit::command::suggest::Offers;
use soulkit::command::{Fault, Kind, Required};
use soulkit::message::{Message, Tone};

use super::name::{FileName, SchematicName};
use super::owners::{self, Known};
use super::{GROUP, Schematics, Shelf, failed};
use crate::{Answer, Call, Command, Outcome, SoulEdit};

/// Stands for all files of the player. No name can be like that.
const ALL: &str = "*";

/// The name of a schematic, or [`ALL`] for `None`.
#[derive(Debug)]
struct FileOrAll;

impl Kind<SoulEdit> for FileOrAll {
    type Value = Option<SchematicName>;

    fn parse(&self, text: &str, caller: &dyn Caller<SoulEdit>) -> Result<Self::Value, Fault> {
        if text == ALL {
            return Ok(None);
        }
        FileName.parse(text, caller).map(Some)
    }

    fn suggest(&self, caller: &dyn Caller<SoulEdit>, offers: &mut Offers<'_>) {
        FileName.suggest(caller, offers);
        offers.add(ALL);
    }

    fn explain(&self) -> Message {
        Message::new("schematic.delete.kind")
    }
}

arguments! {
    struct Input for SoulEdit {
        name: Option<SchematicName> = Required(FileOrAll),
    }
}

pub const COMMAND: Command = Command::with(&["delete", "d"], "souledit.schematic.delete", |given, call| {
        let Some(name) = Input::read(given)?.name else {
            return delete_all(call);
        };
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
        remove(known, &key, &path)
    });
    deleted.map_err(|error| failed(&error))??;
    Ok(Message::new("schematic.delete.done").arg(shown))
}

fn remove(known: &mut Known, key: &str, path: &Path) -> Result<(), Message> {
    fs::remove_file(path).map_err(|error| failed(&error))?;
    known.remove(key);
    Ok(())
}

/// Deletes what the player has saved, wherever it lies now, after they have confirmed the number.
fn delete_all(call: &Call<'_>) -> Answer {
    let shelf = call.shelf();
    let owner = shelf.owner.clone();
    let owner = owner.ok_or_else(|| Message::new("common.players-only"))?;
    let all = Arc::clone(&call.state.schematics);
    let asks = call.settings.confirm.delete_schematics;
    let asking = call.asking().filter(|_| asks);
    Ok(Outcome::Later(Box::new(move |host| {
        let work = |known: &mut Known| {
            let keys = owners::of(known, &owner).filter_map(|key| {
                let path = shelf.path(key).ok()?;
                path.is_file().then(|| (key.clone(), path))
            });
            let keys: Vec<_> = keys.collect();
            if keys.is_empty() {
                return vec![Message::new("schematic.delete.nothing").tone(Tone::Error)];
            }
            if let Some(asking) = asking {
                let why = Message::new("schematic.delete.confirm").arg(keys.len());
                return asking.ask(why, host.now_ms());
            }
            let removed = keys.iter().map(|(key, path)| remove(known, key, path));
            let (done, wrong): (Vec<_>, Vec<_>) = removed.partition(Result::is_ok);
            let mut lines = vec![Message::new("schematic.delete.all").arg(done.len())];
            // The others most likely fail for the same reason.
            lines.extend(wrong.into_iter().find_map(Result::err));
            lines
        };
        let told = all.owners.with(&shelf.folder, work);
        told.unwrap_or_else(|error| vec![failed(&error)])
    })))
}
