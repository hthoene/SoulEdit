//! What brushes read from files, such as images and schematics, in the background.

use std::sync::Arc;

use souledit_core::common::context::Tile;
use souledit_core::common::state::Direction;
use souledit_core::relief::{ReliefError, ReliefReading};
use soulkit::message::{Message, Tone};

use super::choosing;
use super::image::{open, wrong};
use crate::schematic::{Running, Several};
use crate::session::{Binding, Grip, Loaded, Scroll, Slot};
use crate::web::{Incoming, Origin};
use crate::{Answer, Call, Failure, Outcome, Task};

/// What a brush needs.
pub enum Wanted {
    /// An image from a file.
    Image(Origin),
    /// The heights of these blocks as an image.
    Heights(Box<dyn Tile>),
    /// A schematic, or all in a folder.
    Schematics(Origin),
}

/// What it is for.
pub enum Goal {
    /// The work of the brush. If it fails, the item is bound to this again.
    Brush(Option<Box<Binding>>),
    /// The schematics the mouse wheel goes through.
    Choices {
        /// What the wheel does if it fails.
        before: Scroll,
        /// Where the player looks.
        facing: Direction,
    },
}

/// A brush whose files are read.
pub struct Loading {
    slot: Arc<Slot>,
    grip: Grip,
    /// Tells this reading from one that began later.
    mark: Arc<()>,
    goal: Goal,
    /// What the player is told in the end.
    done: Option<Message>,
    /// What else there is to tell then.
    remarks: Vec<Message>,
    running: Running,
    stage: Stage,
}

enum Stage {
    Image(Incoming, u32),
    Relief(ReliefReading),
    Schematics(Box<Several>),
    Over,
}

impl Loading {
    /// Begins to read what the brush of `grip` needs. `done` is told in the end.
    pub fn new(
        call: &Call<'_>,
        wanted: Wanted,
        (grip, mark): (Grip, Arc<()>),
        (goal, done): (Goal, Message),
    ) -> Result<Self, Failure> {
        let running = call.state.schematics.begin(call.sender)?;
        let stage = match wanted {
            Wanted::Image(from) => Stage::Image(
                Incoming::new(call, from, call.state.images(), &running)?,
                call.settings.brush.max_image_size,
            ),
            Wanted::Heights(tile) => Stage::Relief(ReliefReading::tile(tile)),
            Wanted::Schematics(from) => {
                let from = Incoming::new(call, from, call.shelf(), &running)?;
                Stage::Schematics(Box::new(Several::new(call, from)?))
            }
        };
        Ok(Self {
            slot: Arc::clone(&call.session),
            grip,
            mark,
            goal,
            done: Some(done),
            remarks: Vec::new(),
            running,
            stage,
        })
    }

    fn go_on(&mut self) -> Result<Option<Loaded>, Message> {
        self.running.check()?;
        match std::mem::replace(&mut self.stage, Stage::Over) {
            Stage::Image(from, most) => {
                self.stage = Stage::Relief(ReliefReading::png(open(from, most)?));
            }
            Stage::Relief(mut reading) => {
                if let Some(relief) = reading.step().map_err(|error| no_relief(&error))? {
                    return Ok(Some(Loaded::Relief(Arc::new(relief))));
                }
                self.stage = Stage::Relief(reading);
            }
            Stage::Schematics(mut several) => {
                if several.step()? {
                    self.remarks = std::mem::take(&mut several.remarks);
                    let done = std::mem::take(&mut several.done);
                    return Ok(Some(Loaded::Schematics(done.into())));
                }
                self.stage = Stage::Schematics(several);
            }
            Stage::Over => {}
        }
        Ok(None)
    }

    /// Gives the brush what was read, or takes it back.
    fn finish(&mut self, result: Result<Loaded, Message>) -> Vec<Message> {
        let (grip, mark) = (&self.grip, &self.mark);
        let (loaded, mut told) = match result {
            Ok(loaded) => (Some(loaded), self.done.take()),
            Err(what) => (None, Some(what.tone(Tone::Error))),
        };
        let is_own = |waits: &Option<Loaded>| matches!(waits, Some(Loaded::Pending(own)) if Arc::ptr_eq(own, mark));
        let goal = &mut self.goal;
        self.slot.change(|session| {
            // The player may have bound something else meanwhile.
            let Some(brush) = session.brush_mut(grip) else {
                return;
            };
            match goal {
                Goal::Choices { before, facing } if is_own(&brush.choices) => {
                    if loaded.is_none() {
                        brush.scroll = before.clone();
                    }
                    brush.choices = loaded;
                    if let Some(other) = choosing::take_up(brush, *facing) {
                        told = Some(other);
                    }
                }
                Goal::Brush(before) if is_own(&brush.loaded) => {
                    if loaded.is_some() {
                        brush.loaded = loaded;
                    } else if let Some(before) = before.take() {
                        session.bindings.insert(grip.item.clone(), *before);
                    } else {
                        session.bindings.remove(&grip.item);
                    }
                }
                _ => {}
            }
        });
        told.into_iter().chain(self.remarks.drain(..)).collect()
    }
}

impl Task for Loading {
    fn waits(&self) -> bool {
        match &self.stage {
            Stage::Image(from, _) => from.is_away(),
            Stage::Schematics(several) => several.is_away(),
            _ => false,
        }
    }

    fn wait(&mut self, show: &mut dyn FnMut(Message)) {
        match &mut self.stage {
            Stage::Image(from, _) => from.wait(show),
            Stage::Schematics(several) => several.wait(show),
            _ => {}
        }
    }

    fn step(&mut self) -> Option<Vec<Message>> {
        let result = self.go_on().transpose()?;
        Some(self.finish(result))
    }

    fn progress(&self) -> Option<Message> {
        match &self.stage {
            Stage::Schematics(several) => several.progress(),
            _ => None,
        }
    }
}

/// Reads again what a brush has lost, such as after a restart of the server.
pub fn again(call: &Call<'_>, wanted: Wanted, grip: &Grip) -> Answer {
    let before = call
        .session
        .with(|session| session.bindings.get(&grip.item).cloned());
    let mark = Arc::new(());
    let own = (grip.clone(), Arc::clone(&mark));
    let done = Message::new("brush.loaded");
    let task = Loading::new(call, wanted, own, (Goal::Brush(before.map(Box::new)), done))?;
    call.session.change(|session| {
        if let Some(brush) = session.brush_mut(grip) {
            brush.loaded = Some(Loaded::Pending(mark));
        }
    });
    Ok(Outcome::now(task))
}

/// What is wrong with an image.
fn no_relief(error: &ReliefError) -> Message {
    match error {
        ReliefError::Picture(error) => wrong(error, 0),
        ReliefError::NoClipboard => Message::new("clipboard.unfinished"),
    }
}
