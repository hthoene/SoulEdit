//! Reads the blocks of a schematic, or of all in a folder, one after the other. For what sets blocks
//! only: entities stay in the files.

use std::fs::File;
use std::path::PathBuf;
use std::sync::Arc;

use souledit_core::clipboard::HeldClipboard;
use souledit_core::format;
use soulkit::message::Message;

use super::{Opened, Order, failed, lost_commands, order, told, upgraded};
use crate::Call;
use crate::limits::Limit;
use crate::web::Incoming;

/// A schematic to read.
enum One {
    /// It lies here.
    Here(PathBuf),
    /// It has come from the web and is called so.
    Web(String, Opened),
}

/// Schematics on their way.
pub(crate) struct Several {
    /// Where they come from, until they are found. At most so many.
    from: Option<(Incoming, usize)>,
    coming: std::vec::IntoIter<One>,
    order: Order,
    now: Option<(String, Box<format::Loading>)>,
    /// Those that are read, with the names of their files.
    pub done: Vec<(String, HeldClipboard)>,
    /// That commands stayed out of a file from the web.
    pub remarks: Vec<Message>,
    /// The blocks that all of them together may still have.
    left: u64,
}

impl Several {
    /// The schematics that come from somewhere, with the limits of a sender.
    pub fn new(call: &Call<'_>, from: Incoming) -> Result<Self, Message> {
        let most = call.settings.brush.max_schematics as usize;
        let context = call.context()?;
        Ok(Self {
            from: Some((from, most)),
            coming: Vec::new().into_iter(),
            order: order(
                call.into(),
                (&context.states, &context.biomes),
                call.state.room_for_copies(),
                0,
            ),
            now: None,
            done: Vec::new(),
            remarks: Vec::new(),
            left: call.limits().get(Limit::Clipboard),
        })
    }

    /// Whether [`wait`](Self::wait) has something to do.
    pub fn is_away(&self) -> bool {
        matches!(&self.from, Some((from, _)) if from.is_away())
    }

    /// Fetches the file if it is not here; `false` if it does not come. Waits for others.
    pub fn wait(&mut self, show: &mut dyn FnMut(Message)) -> bool {
        self.from.as_mut().is_none_or(|(from, _)| from.wait(show))
    }

    /// Finds the files, goes on with one or begins with the next one; `true` once there are none left.
    /// Touches files.
    pub fn step(&mut self) -> Result<bool, Message> {
        if let Some((from, most)) = self.from.take() {
            let found: Vec<_> = match from {
                Incoming::Here(shelf, name) => {
                    let most = (most, "brush.populateschematic.too-many");
                    let found = shelf.files(&name, most)?.into_iter();
                    found.map(|(_, path)| One::Here(path)).collect()
                }
                Incoming::Web(mut download) => {
                    let name = download.name().to_owned();
                    vec![One::Web(name, download.take()?)]
                }
            };
            self.coming = found.into_iter();
            return Ok(false);
        }
        let about = |name: &str, error: &format::FormatError| {
            let what = Message::new("brush.populateschematic.unread");
            what.arg(name.to_owned()).arg(told(error))
        };
        if let Some((name, loading)) = &mut self.now {
            if let Some(loaded) = loading.step().map_err(|error| about(name, &error))? {
                self.remarks.extend(lost_commands(&loaded));
                let volume = loaded.clipboard.bounds().volume();
                self.left = self.left.saturating_sub(volume);
                let held = HeldClipboard::new(Arc::new(loaded.clipboard));
                self.done.push((std::mem::take(name), held));
                self.now = None;
            }
            return Ok(false);
        }
        let (name, file) = match self.coming.next() {
            None => return Ok(true),
            Some(One::Here(path)) => {
                let name = path.file_name().unwrap_or_default();
                let file = File::open(&path).map_err(|error| failed(&error))?;
                (name.to_string_lossy().into_owned(), file.into())
            }
            Some(One::Web(name, file)) => (name, file),
        };
        let loading = format::Loading::new((self.order)(file, self.left));
        let loading = loading.map_err(|error| about(&name, &error))?;
        self.now = Some((name, Box::new(loading)));
        Ok(false)
    }

    /// How far the upgrade of an old file is.
    pub fn progress(&self) -> Option<Message> {
        self.now.as_ref().and_then(|(_, loading)| upgraded(loading))
    }
}
