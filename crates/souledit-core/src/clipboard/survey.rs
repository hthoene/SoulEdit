//! Looking at all blocks of a clipboard: `//distr -c`.

use std::sync::Arc;
use std::{fmt, io};

use super::held::Copied;
use super::{Clipboard, Content, Missing};
use crate::common::pos::{BlockBox, BlockPos, ChunkPos, SectionPos};
use crate::common::section::{BlockSet, Section};
use crate::common::shared::{Failure, Shared};
use crate::common::state::StateId;
use crate::mask::Mask;
use crate::op::{Look, Operation, Reach, SECTIONS_AT_ONCE, SearchOperation, SearchStep, Walk};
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
    /// Those it looks at now.
    now: Vec<ChunkPos>,
    walk: Walk,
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
            now: Vec::new(),
            walk: Walk::default(),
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
    /// Looks at the next section. Answers what follows if there are more. A part on disk that cannot
    /// be read is a failure of the whole edit.
    fn go_on(&mut self) -> Result<Option<SearchStep>, Missing> {
        let survey = &mut self.survey;
        let content = survey.clipboard.content()?;
        let Some(look) = &mut survey.look else {
            return Ok(None);
        };
        let heights = survey.clipboard.bounds().section_heights();
        if let Some(at) = self.walk.next(&self.now, &heights) {
            match matching(content, at, survey.mask.as_deref(), &mut self.buffer) {
                Ok(set) if set.is_empty() => {}
                Ok(set) => look.take(at, &set, &self.buffer),
                Err(error) => {
                    let failure = Failure::Clipboard(error.to_string());
                    survey.shared.fail(failure);
                    return Ok(None);
                }
            }
            return Ok(Some(SearchStep::Again));
        }
        self.now = self.chunks.by_ref().take(self.chunks_at_once).collect();
        // Another step, for which nothing has to be read.
        Ok((!self.now.is_empty()).then(|| SearchStep::Read(Vec::new())))
    }
}

/// The blocks of a section that count; they are in the buffer then.
fn matching(
    content: &Content,
    at: SectionPos,
    mask: Option<&dyn Mask>,
    buffer: &mut Section,
) -> io::Result<BlockSet> {
    let Some(packed) = content.section(at)? else {
        return Ok(BlockSet::EMPTY);
    };
    packed.blocks.unpack(buffer);
    let mut set = buffer.blocks_where(|state| state != StateId::KEEP);
    if let Some(mask) = mask {
        let around = Copied::around(content, at, mask);
        mask.retain(at, &around, &mut set);
        if let Some(error) = around.failure.into_inner() {
            return Err(error);
        }
    }
    Ok(set)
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
            Ok(Some(next)) => return next,
            Ok(None) => self.survey.look.take().map(Ok),
            Err(missing) => Some(Err(missing)),
        };
        // What was seen before a failure does not count.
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
