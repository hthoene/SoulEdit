//! Looking at all blocks of a clipboard: `//distr -c`.

use std::fmt;
use std::sync::Arc;

use super::held::Copied;
use super::{Clipboard, Missing};
use crate::common::pos::{BlockBox, BlockPos, ChunkPos};
use crate::common::section::Section;
use crate::common::shared::{Failure, Shared};
use crate::common::state::StateId;
use crate::mask::Mask;
use crate::op::{Look, Operation, Reach, SECTIONS_AT_ONCE, SearchOperation, SearchStep};
use crate::world::OldWorld;

/// Shows a [`Look`] all blocks of a clipboard as they were copied. [`then`](Self::then) makes an
/// operation of it. It reads nothing of the world, but as an edit it comes after the copy that
/// fills the clipboard.
#[derive(Debug)]
pub struct ClipboardSurvey<L> {
    /// Where to look.
    pub clipboard: Arc<Clipboard>,
    /// Which blocks count, asked where they were copied; all without one.
    pub mask: Option<Box<dyn Mask>>,
    /// Who looks.
    pub look: L,
    /// That of the context the mask was read with.
    pub shared: Arc<Shared>,
}

/// A survey on its way.
struct Surveying<L> {
    survey: ClipboardSurvey<Option<L>>,
    chunks: Box<dyn Iterator<Item = ChunkPos> + Send + Sync>,
    chunks_at_once: usize,
    buffer: Section,
    then: Option<Then<L>>,
}

type Then<L> = Box<dyn FnOnce(Result<L, Missing>) + Send + Sync>;

impl<L: Look> ClipboardSurvey<L> {
    /// The operation. `then` gets the look in the background, or why the clipboard has no blocks.
    pub fn then(self, then: impl FnOnce(Result<L, Missing>) + Send + Sync + 'static) -> Operation {
        let bounds = self.clipboard.bounds();
        let heights = bounds.section_heights().count().max(1);
        Operation::Search(Box::new(Surveying {
            chunks: Box::new(bounds.chunks()),
            chunks_at_once: (SECTIONS_AT_ONCE / heights).max(1),
            buffer: Section::uniform(StateId::KEEP),
            then: Some(Box::new(then)),
            survey: ClipboardSurvey {
                clipboard: self.clipboard,
                mask: self.mask,
                look: Some(self.look),
                shared: self.shared,
            },
        }))
    }
}

impl<L: Look> Surveying<L> {
    /// Looks at the next sections. Answers whether there are more.
    fn go_on(&mut self) -> Result<bool, Missing> {
        let survey = &mut self.survey;
        let content = survey.clipboard.content()?;
        let Some(look) = &mut survey.look else {
            return Ok(false);
        };
        let heights = survey.clipboard.bounds().section_heights();
        let mut is_over = true;
        for chunk in self.chunks.by_ref().take(self.chunks_at_once) {
            is_over = false;
            for at in heights.clone().map(|y| chunk.section(y)) {
                let Some(packed) = content.section(at) else {
                    continue;
                };
                packed.blocks.unpack(&mut self.buffer);
                let mut set = self.buffer.blocks_where(|state| state != StateId::KEEP);
                if let Some(mask) = &survey.mask {
                    mask.retain(at, &Copied::around(content, at, &**mask), &mut set);
                }
                if !set.is_empty() {
                    look.take(at, &set, &self.buffer);
                }
            }
        }
        Ok(!is_over)
    }
}

impl<L: Look> SearchOperation for Surveying<L> {
    fn bounds(&self) -> BlockBox {
        let origin = BlockPos::new(0, 0, 0);
        BlockBox::new(origin, origin)
    }

    fn reach(&self) -> Reach {
        Reach::NONE
    }

    fn holds_others(&self) -> bool {
        false
    }

    fn failure(&self) -> Option<&Failure> {
        self.survey.shared.failure()
    }

    fn step(&mut self, _: &[ChunkPos], _: &dyn OldWorld) -> SearchStep {
        let result = match self.go_on() {
            // Another step, for which nothing has to be read.
            Ok(true) => return SearchStep::Read(Vec::new()),
            Ok(false) => self.survey.look.take().map(Ok),
            Err(missing) => Some(Err(missing)),
        };
        // What was seen after a formula has failed does not count.
        if let (Some(result), Some(then), None) = (result, self.then.take(), self.failure()) {
            then(result);
        }
        SearchStep::Done
    }
}

impl<L: fmt::Debug> fmt::Debug for Surveying<L> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Surveying").field(&self.survey).finish()
    }
}
