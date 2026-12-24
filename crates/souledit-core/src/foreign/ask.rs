//! What another plugin is asked, and what it answers.

use std::fmt::Debug;

use super::Kind;
use crate::common::pos::{SECTION_BLOCKS, SectionPos};
use crate::common::section::{BlockSet, Section};
use crate::common::state::{StateId, StateTable};

/// The number in [`Filled::blocks`] that leaves a block as it is.
pub const KEEP: u16 = u16::MAX;

/// Calls one other plugin. Except for [`check`](Self::check), which comes while a text is read, it
/// is called in the background, by several workers at once.
pub trait Ask: Debug + Send + Sync {
    /// Whether the plugin can read these arguments. [`NoAnswer::Said`] is shown to the player as
    /// what is wrong with them. Asked once for the same arguments, not for each click of a brush. It
    /// must not wait: with [`NoAnswer::Busy`] the arguments are taken as they are.
    fn check(&self, kind: Kind, name: &str, arguments: &[String]) -> Result<(), NoAnswer>;

    /// The new blocks of a section.
    fn fill(&self, request: &Request<'_>) -> Result<Filled, NoAnswer>;

    /// Which blocks of a section match: 512 bytes in the form of [`Request::wanted`]. What it says
    /// about other blocks than those does not count.
    fn matching(&self, request: &Request<'_>) -> Result<Vec<u8>, NoAnswer>;

    /// The plugin is busy, and the work cannot be put off, as in a search. Waits a moment and
    /// answers `true` to ask once more, or `false` to end the edit: after about 5 seconds, or at
    /// once where nobody may wait. `times` is how often it has waited for this answer.
    fn wait(&self, _times: u32) -> bool {
        false
    }
}

/// Why there is no answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoAnswer {
    /// The plugin answers an error, with this text.
    Said(String),
    /// It cannot be called now, but perhaps in a moment.
    Busy,
    /// It is no longer there.
    Gone,
}

/// The question about one section. The answer may depend on nothing else.
#[derive(Clone, Debug)]
pub struct Request<'a> {
    /// The name without `#`.
    pub name: &'a str,
    /// What stood in the brackets, one text for each.
    pub arguments: &'a [String],
    /// The same number for all questions of an edit, and another one for each edit.
    pub edit: u64,
    /// For random choices: another one for each place in a text, the same for all sections.
    pub seed: u64,
    /// The id of the world, `minecraft:overworld`.
    pub world: &'a str,
    /// Which section it is.
    pub section: SectionPos,
    pub(super) old: &'a Section,
    pub(super) wanted: &'a BlockSet,
}

impl Request<'_> {
    /// The numbers of the block states that stand there. Some may occur in no block.
    pub fn palette(&self) -> Vec<u32> {
        let states = self.old.palette().iter();
        states.map(|state| state.get().into()).collect()
    }

    /// The place of each block's state in the palette: 8,192 bytes, two for each block, the lower
    /// one first, in the order y, z, x. Empty if the palette has one entry.
    pub fn blocks(&self) -> Vec<u8> {
        let mut bytes = Vec::new();
        if let Some(indices) = self.old.indices() {
            bytes.reserve_exact(2 * SECTION_BLOCKS);
            bytes.extend(indices.iter().flat_map(|index| index.to_le_bytes()));
        }
        bytes
    }

    /// Which blocks are meant: 512 bytes, one bit for each block in the same order, the lowest bit
    /// of a byte first.
    pub fn wanted(&self) -> Vec<u8> {
        let words = self.wanted.words().iter();
        words.flat_map(|word| word.to_le_bytes()).collect()
    }
}

/// The new blocks of a section, in the form of [`Request::palette`] and [`Request::blocks`]. What
/// it holds for blocks that are not wanted does not count, but has to be in the right form.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filled {
    /// The numbers of the new block states.
    pub palette: Vec<u32>,
    /// The place of each block's state in the palette; [`KEEP`] leaves the block as it is. May be
    /// empty if the palette has at most one entry: then all blocks get that one, or none changes.
    pub blocks: Vec<u8>,
}

impl Filled {
    /// The blocks of a section.
    pub fn of(section: &mut Section) -> Self {
        section.compact();
        let mut palette = Vec::new();
        let states = section.palette().iter();
        let places = states.map(|&state| {
            if state == StateId::KEEP {
                return KEEP;
            }
            palette.push(state.get().into());
            // There are no more entries than blocks.
            u16::try_from(palette.len() - 1).unwrap_or(KEEP)
        });
        let places: Vec<u16> = places.collect();
        let mut blocks = Vec::new();
        if let Some(indices) = section.indices() {
            blocks.reserve_exact(2 * SECTION_BLOCKS);
            let place = |&index: &u16| places.get(usize::from(index)).copied().unwrap_or(KEEP);
            blocks.extend(indices.iter().map(place).flat_map(u16::to_le_bytes));
        }
        Self { palette, blocks }
    }

    /// The answer as a section, or what is wrong with it.
    pub fn section(&self, states: &StateTable) -> Result<Section, String> {
        let known = |&number: &u32| {
            let state = u16::try_from(number).ok().and_then(|n| states.state(n));
            state.ok_or_else(|| format!("there is no block state {number}"))
        };
        if self.palette.len() > SECTION_BLOCKS {
            return Err(format!("a palette of {} entries", self.palette.len()));
        }
        let palette: Result<Vec<_>, _> = self.palette.iter().map(known).collect();
        let mut palette = palette?;
        if self.blocks.is_empty() && palette.len() <= 1 {
            let only = palette.first().copied();
            return Ok(Section::uniform(only.unwrap_or(StateId::KEEP)));
        }
        if self.blocks.len() != 2 * SECTION_BLOCKS {
            let wrong = self.blocks.len();
            return Err(format!("{wrong} bytes of blocks instead of 8192"));
        }
        let gap = u16::try_from(palette.len()).unwrap_or(KEEP);
        let mut indices = [0; SECTION_BLOCKS];
        let mut has_gaps = false;
        for (index, bytes) in indices.iter_mut().zip(self.blocks.as_chunks().0) {
            let given = u16::from_le_bytes(*bytes);
            if given == KEEP {
                has_gaps = true;
                *index = gap;
            } else if given < gap {
                *index = given;
            } else {
                return Err(format!("no entry {given} in a palette of {gap}"));
            }
        }
        if has_gaps {
            palette.push(StateId::KEEP);
        }
        let mut section = Section::uniform(StateId::KEEP);
        let loaded = section.load(&palette, &indices);
        loaded.map_err(|error| error.to_string())?;
        Ok(section)
    }
}
