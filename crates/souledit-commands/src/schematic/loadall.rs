//! `/schem loadall`: makes all schematics of a folder clipboards. Only the outline of each is read,
//! and the blocks of the first one.

use std::collections::VecDeque;
use std::sync::Arc;

use souledit_core::clipboard::HeldClipboard;
use souledit_core::common::slant::Pose;
use soulkit::arguments;
use soulkit::command::{Required, Switch};
use soulkit::message::{Click, Message, Tone};

use super::load::load;
use super::name::{FileOrFolder, SchematicName};
use super::reading::{First, FirstRead, Outlining, Progress, Source};
use super::{GROUP, Running};
use crate::limits::Limit;
use crate::session::{Clipboards, FromFile, Shelved, Slot};
use crate::web::{OrWeb, Origin};
use crate::{Command, Outcome, SoulEdit, Task};

/// Clipboards at most, even without a limit: some 300 bytes each.
const MOST: u64 = 10_000;
/// Names told at most of files that are left out.
const NAMES: usize = 10;

arguments! {
    struct Input for SoulEdit {
        name: Origin = Required(OrWeb(FileOrFolder)),
        at_random: bool = Switch('r'),
    }
}

/// A folder on its way into the clipboards.
struct LoadAll {
    slot: Arc<Slot>,
    running: Running,
    outlines: Source,
    /// The same for the first one, whose blocks stay in the place of the old clipboard.
    first: Option<Source>,
    at_random: bool,
    found: VecDeque<Arc<FromFile>>,
    left_out: Vec<String>,
    stage: Stage,
}

enum Stage {
    Find(SchematicName, usize),
    /// The keys still to be looked at.
    Outlines(VecDeque<String>, Option<Outlining>),
    First(First),
    Over,
}

pub const COMMAND: Command = Command::with(&["loadall"], "souledit.schematic.load", |given, call| {
        let input = Input::read(given)?;
        let name = match input.name {
            Origin::Here(name) => name,
            from @ Origin::Web(_) => return load(call, from, None, input.at_random),
        };
        let most = call.limits().get(Limit::Clipboards).min(MOST);
        let running = call.state.schematics.begin(call.sender)?;
        let first = Source::new(call, call.state.room_for_clipboard(&call.session))?;
        Ok(Outcome::now(LoadAll {
            slot: Arc::clone(&call.session),
            running,
            outlines: Source::new(call, call.state.room_for_copies())?,
            first: Some(first),
            at_random: input.at_random,
            found: VecDeque::new(),
            left_out: Vec::new(),
            stage: Stage::Find(name, usize::try_from(most).unwrap_or(usize::MAX)),
        }))
    })
.within(&GROUP)
.text("schematic.loadall")
.takes(Input::PARAMS);

impl LoadAll {
    fn go_on(&mut self) -> Result<Option<Vec<Message>>, Message> {
        self.running.check()?;
        self.stage = match std::mem::replace(&mut self.stage, Stage::Over) {
            Stage::Find(name, most) => {
                let most = (most, "schematic.loadall.too-many");
                let files = self.outlines.shelf.files(&name, most)?;
                Stage::Outlines(files.into_iter().map(|(key, _)| key).collect(), None)
            }
            Stage::Outlines(keys, Some(mut now)) => match now.step() {
                Ok(None) => Stage::Outlines(keys, Some(now)),
                Ok(Some(file)) => {
                    self.found.push_back(Arc::new(file));
                    Stage::Outlines(keys, None)
                }
                Err(_) => {
                    self.left_out.push(now.key);
                    Stage::Outlines(keys, None)
                }
            },
            Stage::Outlines(mut keys, None) => match (keys.pop_front(), self.first.take()) {
                (Some(key), first) => {
                    self.first = first;
                    let now = Outlining::new(&self.outlines, key.clone());
                    let now = now.map_err(|_| self.left_out.push(key)).ok();
                    Stage::Outlines(keys, now)
                }
                (None, Some(first)) => Stage::First(First::new(first, self.found.clone())),
                (None, None) => Stage::Over,
            },
            Stage::First(mut first) => {
                let read = match first.step()? {
                    Progress::Again => {
                        self.stage = Stage::First(first);
                        return Ok(None);
                    }
                    Progress::Read(read) => Some(read),
                    Progress::None => None,
                };
                self.left_out.append(&mut first.lost);
                return Ok(Some(self.keep(read)));
            }
            Stage::Over => return Ok(Some(Vec::new())),
        };
        Ok(None)
    }

    /// Makes the files the clipboards and tells about it.
    fn keep(&mut self, read: Option<FirstRead>) -> Vec<Message> {
        let mut lines = Vec::new();
        if let Some((file, blocks, remarks)) = read {
            let shelved = |file: &Arc<FromFile>| Shelved {
                file: Arc::clone(file),
                pose: Pose::IDENTITY,
            };
            let first = Clipboards::one(HeldClipboard::new(blocks), Some(file.key.clone()));
            let others = self.found.iter().filter(|other| !Arc::ptr_eq(other, &file));
            let all = first.with(others.map(shelved).collect(), self.at_random);
            let count = all.more().count() + 1;
            let paste = Message::text("//paste")
                .tone(Tone::Command)
                .click(Click::Suggest("//paste".to_owned()));
            lines.push(if count == 1 {
                let name = self.outlines.shelf.shown(&file.key);
                Message::new("schematic.loadall.one").arg(name).arg(paste)
            } else {
                Message::new("schematic.loadall.done").arg(count).arg(paste)
            });
            self.slot
                .change(|session| session.set_clipboards(Some(all)));
            lines.extend(remarks);
        } else {
            lines.push(Message::new("schematic.loadall.none").tone(Tone::Error));
        }
        if !self.left_out.is_empty() {
            let names = self.left_out.iter().take(NAMES);
            let names: Vec<_> = names.map(|key| self.outlines.shelf.shown(key)).collect();
            let what = Message::new("schematic.loadall.left-out").arg(self.left_out.len());
            lines.push(what.arg(names.join(", ")).tone(Tone::Error));
        }
        lines
    }
}

impl Task for LoadAll {
    fn step(&mut self) -> Option<Vec<Message>> {
        self.go_on().unwrap_or_else(|what| Some(vec![what]))
    }

    fn progress(&self) -> Option<Message> {
        match &self.stage {
            Stage::First(first) => first.progress(),
            _ => None,
        }
    }
}
