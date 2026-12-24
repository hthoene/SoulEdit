//! Tells which edits have changed a block.

use std::sync::Arc;

use super::content::changed_blocks;
use super::file::{Contents, section_key};
use super::frame::{Place, Record};
use super::question::{Answer, Area, Question};
use super::reading::Correcting;
use super::{HistoryError, Ledger, Tables};
use crate::common::biome::BiomeId;
use crate::common::bytes::Bytes;
use crate::common::pos::{BlockBox, BlockPos};
use crate::common::section::SectionContent;
use crate::common::storage::Storage;

/// Looks for the edits that have changed a block and are not undone, the newest first. It opens one
/// file after the other and ends with the last one that is told.
#[derive(Debug)]
pub struct Inspection<S: Storage> {
    question: Question<S>,
    tables: Tables,
    at: BlockPos,
    /// How many to pass over.
    skip: usize,
    most: usize,
    page: Page,
}

/// What an [`Inspection`] has found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Page {
    /// The edits, the newest first.
    pub touches: Vec<Touch>,
    /// Whether there are more.
    pub has_more: bool,
    /// Edits that may have changed the block, but cannot be read.
    pub unreadable: usize,
}

/// A change of a block by an edit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Touch {
    /// When the edit was ordered, in milliseconds since 1970.
    pub time_ms: u64,
    /// The name of the session whose edit it is.
    pub session: String,
    /// The command as typed.
    pub command: String,
    /// The block before, or the biome if only that has changed.
    pub before: String,
    /// The same after it.
    pub after: String,
}

impl<S: Storage> Inspection<S> {
    /// About a block of the world with this id. The first `skip` edits are left out, and at most
    /// `most` are told.
    pub fn new(
        ledger: Arc<Ledger<S>>,
        tables: Tables,
        (world, at): (String, BlockPos),
        (skip, most): (usize, usize),
    ) -> Self {
        let area = Area {
            world,
            bounds: BlockBox::new(at, at),
            since_ms: 0,
        };
        Self {
            question: Question::new(ledger, area),
            tables,
            at,
            skip,
            most,
            page: Page::default(),
        }
    }

    /// Goes on for some milliseconds at most; answers once all is known. Touches files.
    pub fn step(&mut self) -> Result<Option<Page>, HistoryError> {
        let found = match self.question.step()? {
            Answer::Later => return Ok(None),
            Answer::End => return Ok(Some(std::mem::take(&mut self.page))),
            Answer::Edit(found) => found,
        };
        let opened = found.open(&self.question.area, &self.tables);
        let changed = opened.and_then(|opened| match opened {
            Some((mut file, contents)) => self
                .change(&contents, |record, place| {
                    record.load(&mut file, place)?;
                    record.unpack()
                })
                .map(|change| Some((change?, contents.info))),
            None => Ok(None),
        });
        match changed {
            Ok(None) => {}
            Err(_) => self.page.unreadable += 1,
            Ok(Some(_)) if self.skip > 0 => self.skip -= 1,
            Ok(Some(_)) if self.page.touches.len() == self.most => {
                self.page.has_more = true;
                return Ok(Some(std::mem::take(&mut self.page)));
            }
            Ok(Some(([before, after], info))) => self.page.touches.push(Touch {
                time_ms: info.time_ms,
                session: found.session.name.clone(),
                command: info.command,
                before,
                after,
            }),
        }
        Ok(None)
    }

    /// What the block was before and after an edit; `None` if this has not changed it.
    fn change(
        &self,
        contents: &Contents,
        mut load: impl FnMut(&mut Record, Place) -> Result<(), HistoryError>,
    ) -> Result<Option<[String; 2]>, HistoryError> {
        let (section, block) = (self.at.section(), self.at.index());
        if contents.is_unwritten(section) {
            return Ok(None);
        }
        let mut record = Record::default();
        let [mut old, mut new] = [SectionContent::keep(0), SectionContent::keep(0)];
        for &(_, place) in &contents.chunks {
            load(&mut record, place)?;
            let mut bytes = Bytes(&record.raw);
            while !bytes.is_empty() {
                contents
                    .meaning
                    .read_change(place, &mut bytes, &mut old, &mut new)
                    .ok_or(HistoryError::Damaged)?;
                if section_key(&section.chunk().section(new.y)) != section_key(&section) {
                    continue;
                }
                let sides = [&mut old, &mut new];
                Correcting::new().correct(contents, section, sides, &mut load)?;
                let sides = [&old, &new];
                if changed_blocks(&new).contains(block) {
                    let states = &self.tables.states;
                    let shown = |side: &SectionContent| states.text(side.blocks.get(block));
                    return Ok(Some(sides.map(|side| shown(side).to_string())));
                }
                let biome = |side: &SectionContent| side.biomes.as_ref().map(|b| b.get(block));
                let biomes = sides.map(|side| biome(side).unwrap_or(BiomeId::KEEP));
                if biomes[1] == BiomeId::KEEP {
                    return Ok(None);
                }
                let shown = |biome| {
                    self.tables
                        .biomes
                        .name(biome)
                        .unwrap_or_default()
                        .to_owned()
                };
                return Ok(Some(biomes.map(shown)));
            }
        }
        Ok(None)
    }
}
