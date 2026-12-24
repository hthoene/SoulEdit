//! Pasting a clipboard whose content is still to be read, such as that of a file.

use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

use super::Clipboard;
use crate::common::pos::{BlockBox, ChunkPos};
use crate::common::shared::Failure;
use crate::op::{Operation, Reach, SearchOperation, SearchStep};
use crate::world::OldWorld;

/// Goes on with the reading for a millisecond or two; `true` once it is over. By then it has filled
/// the clipboard, unless something went wrong.
pub type Fill = Box<dyn FnMut() -> bool + Send>;

/// An operation that begins once a clipboard has its content.
struct Late {
    clipboard: Arc<Clipboard>,
    /// Never waited for: only one step runs at a time.
    fill: Mutex<Fill>,
    then: Option<Operation>,
    bounds: BlockBox,
}

/// The operation `then`, which needs the content of a clipboard. If the clipboard has none by the
/// time the edit begins, `fill` reads it first; if there is none after that, nothing changes.
pub fn once_filled(clipboard: Arc<Clipboard>, fill: Fill, then: Operation) -> Operation {
    Operation::Search(Box::new(Late {
        clipboard,
        fill: Mutex::new(fill),
        bounds: then.bounds(),
        then: Some(then),
    }))
}

impl SearchOperation for Late {
    fn bounds(&self) -> BlockBox {
        self.bounds
    }

    fn chunks(&self) -> Option<Vec<ChunkPos>> {
        self.then.as_ref()?.chunks()
    }

    fn reach(&self) -> Reach {
        self.then.as_ref().map_or(Reach::NONE, Operation::reach)
    }

    fn failure(&self) -> Option<&Failure> {
        self.then.as_ref()?.failure()
    }

    fn step(&mut self, _: &[ChunkPos], _: &dyn OldWorld) -> SearchStep {
        if self.clipboard.content().is_err() {
            let fill = self.fill.get_mut().unwrap_or_else(PoisonError::into_inner);
            if !fill() {
                return SearchStep::Again;
            }
            if self.clipboard.content().is_err() {
                return SearchStep::Done;
            }
        }
        self.then.take().map_or(SearchStep::Done, SearchStep::Go)
    }
}

impl fmt::Debug for Late {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Late")
            .field("clipboard", &self.clipboard)
            .field("then", &self.then)
            .finish_non_exhaustive()
    }
}
