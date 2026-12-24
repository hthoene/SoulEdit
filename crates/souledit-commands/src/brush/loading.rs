//! What brushes read from files, such as images and schematics, in the background.

use std::fs::File;
use std::path::PathBuf;
use std::sync::Arc;

use souledit_core::clipboard::HeldClipboard;
use souledit_core::common::context::{Context, Tile};
use souledit_core::common::state::Direction;
use souledit_core::format::{self, LoadOrder};
use souledit_core::relief::{ReliefError, ReliefReading};
use soulkit::message::{Message, Tone};

use super::choosing;
use crate::limits::Limit;
use crate::schematic::{Running, SchematicName, Shelf, failed, told, upgraded};
use crate::session::{Binding, Grip, Loaded, Scroll, Slot};
use crate::{Answer, Call, Failure, Outcome, Task};

/// What a brush needs.
pub enum Wanted {
    /// An image from a file.
    Image(SchematicName),
    /// The heights of these blocks as an image.
    Heights(Box<dyn Tile>),
    /// A schematic, or all in a folder.
    Schematics(SchematicName),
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
    running: Running,
    stage: Stage,
}

enum Stage {
    Image(Shelf, SchematicName, u32),
    Relief(ReliefReading),
    Folder(Shelf, SchematicName, usize, Files),
    Files(Files),
    Over,
}

/// Schematics that are read one after the other.
struct Files {
    paths: std::vec::IntoIter<PathBuf>,
    context: Order,
    now: Option<(String, Box<format::Loading>)>,
    done: Vec<(String, HeldClipboard)>,
    /// The blocks that all of them together may still have.
    left: u64,
}

/// Makes the order to read a file that may have so many blocks.
type Order = Box<dyn Fn(File, u64) -> LoadOrder + Send>;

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
            Wanted::Image(name) => Stage::Image(
                call.state.images(),
                name,
                call.settings.brush.max_image_size,
            ),
            Wanted::Heights(tile) => Stage::Relief(ReliefReading::tile(tile)),
            Wanted::Schematics(name) => {
                let files = Files {
                    paths: Vec::new().into_iter(),
                    context: order(call, call.context()?),
                    now: None,
                    done: Vec::new(),
                    left: call.limits().get(Limit::Clipboard),
                };
                let most = call.settings.brush.max_schematics as usize;
                Stage::Folder(call.shelf(), name, most, files)
            }
        };
        Ok(Self {
            slot: Arc::clone(&call.session),
            grip,
            mark,
            goal,
            done: Some(done),
            running,
            stage,
        })
    }

    fn go_on(&mut self) -> Result<Option<Loaded>, Message> {
        self.running.check()?;
        match std::mem::replace(&mut self.stage, Stage::Over) {
            Stage::Image(shelf, name, most) => {
                let file = File::open(shelf.image(&name)?).map_err(|error| failed(&error))?;
                let reading = ReliefReading::png(Box::new(file), most);
                self.stage = Stage::Relief(reading.map_err(|error| wrong(&error, most))?);
            }
            Stage::Relief(mut reading) => {
                if let Some(relief) = reading.step().map_err(|error| wrong(&error, 0))? {
                    return Ok(Some(Loaded::Relief(Arc::new(relief))));
                }
                self.stage = Stage::Relief(reading);
            }
            Stage::Folder(shelf, name, most, mut files) => {
                files.paths = shelf.files(&name, most)?.into_iter();
                self.stage = Stage::Files(files);
            }
            Stage::Files(mut files) => {
                if files.step()? {
                    return Ok(Some(Loaded::Schematics(files.done.into())));
                }
                self.stage = Stage::Files(files);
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
        told.into_iter().collect()
    }
}

impl Task for Loading {
    fn step(&mut self) -> Option<Vec<Message>> {
        let result = self.go_on().transpose()?;
        Some(self.finish(result))
    }

    fn progress(&self) -> Option<Message> {
        match &self.stage {
            Stage::Files(files) => files
                .now
                .as_ref()
                .and_then(|(_, loading)| upgraded(loading)),
            _ => None,
        }
    }
}

impl Files {
    /// Goes on with a file or begins with the next one; `true` once there are none left.
    fn step(&mut self) -> Result<bool, Message> {
        let about = |name: &str, error: &format::FormatError| {
            let what = Message::new("brush.populateschematic.unread");
            what.arg(name.to_owned()).arg(told(error))
        };
        if let Some((name, loading)) = &mut self.now {
            if let Some(loaded) = loading.step().map_err(|error| about(name, &error))? {
                let volume = loaded.clipboard.bounds().volume();
                self.left = self.left.saturating_sub(volume);
                let held = HeldClipboard::new(Arc::new(loaded.clipboard));
                self.done.push((std::mem::take(name), held));
                self.now = None;
            }
            return Ok(false);
        }
        let Some(path) = self.paths.next() else {
            return Ok(true);
        };
        let name = path.file_name().unwrap_or_default();
        let name = name.to_string_lossy().into_owned();
        let file = File::open(&path).map_err(|error| failed(&error))?;
        let loading = format::Loading::new((self.context)(file, self.left));
        let loading = loading.map_err(|error| about(&name, &error))?;
        self.now = Some((name, Box::new(loading)));
        Ok(false)
    }
}

fn order(call: &Call<'_>, context: &Context) -> Order {
    let (states, biomes) = (Arc::clone(&context.states), Arc::clone(&context.biomes));
    let room = call.state.room_for_copies();
    let max_block_entities = call.limits().get(Limit::BlockEntities);
    let upgraders = call
        .state
        .schematics
        .upgraders(call, call.settings.schematics.load_older);
    Box::new(move |file, max_volume| LoadOrder {
        file: Box::new(file),
        format: None,
        states: Arc::clone(&states),
        biomes: Arc::clone(&biomes),
        room: room.clone(),
        max_volume,
        max_block_entities,
        // Brushes set blocks only.
        max_entities: 0,
        upgraders: upgraders.clone(),
    })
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
fn wrong(error: &ReliefError, most: u32) -> Message {
    match error {
        ReliefError::Damaged(why) => Message::new("brush.image.damaged").arg(why.clone()),
        ReliefError::TooLarge([width, height]) => Message::new("brush.image.too-large")
            .arg(*width)
            .arg(*height)
            .arg(most),
        ReliefError::NoClipboard => Message::new("clipboard.unfinished"),
    }
}
