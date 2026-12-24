//! Reads the blocks of a schematic, or of all in a folder, one after the other. For what sets blocks
//! only: entities stay in the files.

use std::fs::File;
use std::path::PathBuf;
use std::sync::Arc;

use souledit_core::clipboard::HeldClipboard;
use souledit_core::format;
use soulkit::message::Message;

use super::{Order, SchematicName, Shelf, failed, order, told, upgraded};
use crate::Call;
use crate::limits::Limit;

/// Schematics on their way.
pub(crate) struct Several {
    /// Where they are looked for, until they are found. At most so many.
    name: Option<(Shelf, SchematicName, usize)>,
    paths: std::vec::IntoIter<PathBuf>,
    order: Order,
    now: Option<(String, Box<format::Loading>)>,
    /// Those that are read, with the names of their files.
    pub done: Vec<(String, HeldClipboard)>,
    /// The blocks that all of them together may still have.
    left: u64,
}

impl Several {
    /// The schematics that a name means, with the limits of a sender.
    pub fn new(call: &Call<'_>, name: SchematicName) -> Result<Self, Message> {
        let most = call.settings.brush.max_schematics as usize;
        let context = call.context()?;
        Ok(Self {
            name: Some((call.shelf(), name, most)),
            paths: Vec::new().into_iter(),
            order: order(
                call.into(),
                (&context.states, &context.biomes),
                call.state.room_for_copies(),
                0,
            ),
            now: None,
            done: Vec::new(),
            left: call.limits().get(Limit::Clipboard),
        })
    }

    /// Finds the files, goes on with one or begins with the next one; `true` once there are none left.
    /// Touches files.
    pub fn step(&mut self) -> Result<bool, Message> {
        if let Some((shelf, name, most)) = self.name.take() {
            let found = shelf.files(&name, (most, "brush.populateschematic.too-many"))?;
            let paths: Vec<_> = found.into_iter().map(|(_, path)| path).collect();
            self.paths = paths.into_iter();
            return Ok(false);
        }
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
        let loading = format::Loading::new((self.order)(Box::new(file), self.left));
        let loading = loading.map_err(|error| about(&name, &error))?;
        self.now = Some((name, Box::new(loading)));
        Ok(false)
    }

    /// How far the upgrade of an old file is.
    pub fn progress(&self) -> Option<Message> {
        self.now.as_ref().and_then(|(_, loading)| upgraded(loading))
    }
}
