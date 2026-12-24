//! `/schem unload`: takes one of several clipboards out.

use std::collections::VecDeque;
use std::sync::Arc;

use souledit_core::clipboard::Clipboard;
use soulkit::arguments;
use soulkit::command::caller::Caller;
use soulkit::command::kind::PAGE;
use soulkit::command::page::page;
use soulkit::command::suggest::Offers;
use soulkit::command::{Fault, Kind, Optional, Setting};
use soulkit::message::{Click, Message, Tone};

use super::name::{FileName, SchematicName, candidates};
use super::reading::{First, Progress, Source};
use super::{GROUP, Running, Shelf, quoted};
use crate::clipboard::clear;
use crate::session::{Clipboards, Slot};
use crate::{Answer, Call, Command, Outcome, SoulEdit, Task};

/// The name of a schematic among the clipboards.
#[derive(Debug)]
struct Loaded;

impl Kind<SoulEdit> for Loaded {
    type Value = SchematicName;

    fn parse(&self, text: &str, caller: &dyn Caller<SoulEdit>) -> Result<SchematicName, Fault> {
        FileName.parse(text, caller)
    }

    fn suggest(&self, caller: &dyn Caller<SoulEdit>, offers: &mut Offers<'_>) {
        let own = caller.own();
        if let (Some(all), Some(shelf)) = (&own.clipboards, &own.shelf) {
            all.keys().for_each(|key| offers.add(shelf.shown(key)));
        }
    }

    fn explain(&self) -> Message {
        Message::new("schematic.unload.kind")
    }
}

arguments! {
    struct Input for SoulEdit {
        name: Option<SchematicName> = Optional(Loaded),
        page: Option<usize> = Setting('p', PAGE),
    }
}

pub const COMMAND: Command = Command::with(&["unload"], "souledit.clipboard.clear", |given, call| {
        let input = Input::read(given)?;
        let all = call.session.with(|session| session.clipboards().cloned());
        let all = all.ok_or_else(|| Message::new("clipboard.empty"))?;
        let shelf = call.shelf();
        let Some(name) = input.name else {
            if all.are_several() {
                return Ok(Outcome::Reply(list(&all, &shelf, input.page)?));
            }
            return clear(call);
        };
        let wanted = candidates(&shelf.key(&name)?, None);
        let mut wanted = wanted.into_iter();
        let key = wanted.find(|key| all.keys().any(|known| known == key));
        let key = key.ok_or_else(|| Message::new("schematic.unload.not-there").arg(name.text()))?;
        if !all.are_several() {
            return clear(call);
        }
        if all.key() == Some(&key) {
            return without_first(call, &all);
        }
        let all = all.without(&key);
        let done = done(&shelf, &key, &all);
        call.session
            .change(|session| session.set_clipboards(Some(all)));
        Ok(Outcome::reply(done))
    })
.within(&GROUP)
.text("schematic.unload")
.takes(Input::PARAMS);

/// All of them; a click takes one out.
fn list(all: &Clipboards, shelf: &Shelf, number: Option<usize>) -> Result<Vec<Message>, Fault> {
    let keys: Vec<_> = all.keys().collect();
    let title = Message::new("schematic.unload.title").arg(keys.len());
    let command = COMMAND.typed();
    page(title, &keys, number, &command, |key| {
        let name = shelf.shown(key);
        Message::text(name)
            .tone(Tone::Saved)
            .click(Click::Run(format!("{command} {}", quoted(name))))
            .hover(Message::new("schematic.unload.click").arg(name))
    })
}

fn done(shelf: &Shelf, key: &str, left: &Clipboards) -> Message {
    let what = Message::new("schematic.unload.done").arg(shelf.shown(key));
    what.arg(left.more().count() + 1)
}

/// Takes the first one out: the next one has to be read before that.
struct Unload {
    slot: Arc<Slot>,
    running: Running,
    shelf: Shelf,
    /// The first one, and its key.
    old: (Arc<Clipboard>, String),
    next: First,
}

fn without_first(call: &Call<'_>, all: &Clipboards) -> Answer {
    let files = all.more().map(|shelved| Arc::clone(&shelved.file));
    let source = Source::new(call, call.state.room_for_clipboard(&call.session))?;
    Ok(Outcome::now(Unload {
        slot: Arc::clone(&call.session),
        running: call.state.schematics.begin(call.sender)?,
        shelf: call.shelf(),
        old: (
            Arc::clone(&all.first().clipboard),
            all.key().unwrap_or_default().to_owned(),
        ),
        next: First::new(source, files.collect::<VecDeque<_>>()),
    }))
}

impl Unload {
    fn go_on(&mut self) -> Result<Option<Message>, Message> {
        self.running.check()?;
        let read = match self.next.step()? {
            Progress::Again => return Ok(None),
            Progress::Read(read) => Some(read),
            Progress::None => None,
        };
        let (old, key) = &self.old;
        let left = self.slot.change(|session| {
            // The player may have copied something meanwhile, which stays.
            let all = session.clipboards();
            let all = all.filter(|all| Arc::ptr_eq(&all.first().clipboard, old))?;
            let left = read.and_then(|(file, blocks, _)| all.with_first(&file, blocks));
            session.set_clipboards(left.clone());
            left
        });
        Ok(Some(match left {
            Some(left) => done(&self.shelf, key, &left),
            None => Message::new("schematic.unload.gone").arg(self.shelf.shown(key)),
        }))
    }
}

impl Task for Unload {
    fn step(&mut self) -> Option<Vec<Message>> {
        let told = self.go_on().unwrap_or_else(Some);
        told.map(|line| vec![line])
    }

    fn progress(&self) -> Option<Message> {
        self.next.progress()
    }
}
