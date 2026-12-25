//! Finds the content of sections and the entities in the records of a file, with the corrections
//! that came later.

use std::collections::HashMap;
use std::ops::Range;

use super::HistoryError;
use super::content::{Value, read_entities, set_values};
use super::file::{Contents, section_key};
use super::frame::{Kind, Place, Record};
use crate::common::biome::BiomeId;
use crate::common::bytes::Bytes;
use crate::common::pos::{ChunkPos, SectionPos};
use crate::common::section::{BlockSet, Section, SectionContent};
use crate::world::Entity;

/// Puts corrections in place of what a record says, with buffers for reuse.
#[derive(Debug)]
pub(super) struct Correcting {
    record: Record,
    truth: SectionContent,
}

impl Correcting {
    pub fn new() -> Self {
        Self {
            record: Record::default(),
            truth: SectionContent::keep(0),
        }
    }

    /// Corrects the old and the new content of a section. `load` reads a record.
    pub fn correct(
        &mut self,
        contents: &Contents,
        at: SectionPos,
        [old, new]: [&mut SectionContent; 2],
        mut load: impl FnMut(&mut Record, Place) -> Result<(), HistoryError>,
    ) -> Result<(), HistoryError> {
        let Self { record, truth } = self;
        let known = &contents.corrections;
        let key = section_key(&at);
        for &(_, place, kind) in &known[range_of(known, |(at, ..)| section_key(at).cmp(&key))] {
            load(record, place)?;
            contents
                .meaning
                .read_content(place, &mut Bytes(&record.raw), truth)
                .ok_or(HistoryError::Damaged)?;
            let side = if kind == Kind::TrueOld {
                &mut *old
            } else {
                &mut *new
            };
            let mut blocks = set_values(&side.blocks);
            blocks.intersect(&set_values(&truth.blocks));
            let mut biomes = side.biomes.as_ref().map_or(BlockSet::EMPTY, set_values);
            biomes.intersect(&truth.biomes.as_ref().map_or(BlockSet::EMPTY, set_values));
            put(side, truth, &blocks, &biomes);
        }
        Ok(())
    }
}

impl Contents {
    /// Whether a section was recorded but never written.
    pub fn is_unwritten(&self, at: SectionPos) -> bool {
        self.ending.as_ref().is_some_and(|ending| {
            let found = ending
                .unwritten
                .binary_search_by_key(&section_key(&at), section_key);
            found.is_ok()
        })
    }

    /// The records of the sections of a chunk, in the order they were written.
    pub fn records_of(&self, chunk: ChunkPos) -> &[(ChunkPos, Place)] {
        let known = &self.chunks;
        &known[range_of(known, |(at, _)| (at.x, at.z).cmp(&(chunk.x, chunk.z)))]
    }

    /// The entities that the edit has added and those that it has removed. `load` reads a record.
    pub fn read_entities(
        &self,
        load: impl Fn(&mut Record, Place) -> Result<(), HistoryError>,
    ) -> Result<[Vec<Entity>; 2], HistoryError> {
        self.read_entities_with_former(load).map(|(lists, _)| lists)
    }

    /// The same, and those it had added until a correction said that they are not there.
    pub fn read_entities_with_former(
        &self,
        load: impl Fn(&mut Record, Place) -> Result<(), HistoryError>,
    ) -> Result<([Vec<Entity>; 2], Vec<Entity>), HistoryError> {
        let mut lists = [Vec::<Entity>::new(), Vec::new()];
        let mut places = [HashMap::new(), HashMap::new()];
        let mut former = HashMap::new();
        let mut record = Record::default();
        for &place in &self.entities {
            load(&mut record, place)?;
            let origin = self.meaning.origin(place.start);
            let read = origin.and_then(|origin| read_entities(Bytes(&record.raw), origin));
            let read = read.ok_or(HistoryError::Damaged)?;
            for entity in &read[0] {
                if !entity.data.is_empty() {
                    former.insert(entity.uuid, entity.clone());
                }
            }
            for ((list, places), read) in lists.iter_mut().zip(&mut places).zip(read) {
                for entity in read {
                    let place = *places.entry(entity.uuid).or_insert(list.len());
                    match list.get_mut(place) {
                        Some(known) => *known = entity,
                        None => list.push(entity),
                    }
                }
            }
        }
        for list in &mut lists {
            list.retain(|entity| !entity.data.is_empty());
        }
        for entity in &lists[0] {
            former.remove(&entity.uuid);
        }
        Ok((lists, former.into_values().collect()))
    }
}

/// Where the entries lie for which `compare` answers "equal" in a sorted list.
fn range_of<T>(list: &[T], compare: impl Fn(&T) -> std::cmp::Ordering) -> Range<usize> {
    let start = list.partition_point(|entry| compare(entry).is_lt());
    start..start + list[start..].partition_point(|entry| compare(entry).is_eq())
}

/// Takes over what `from` holds at some positions.
pub(super) fn put(
    into: &mut SectionContent,
    from: &SectionContent,
    blocks: &BlockSet,
    biomes: &BlockSet,
) {
    put_values(&mut into.blocks, &from.blocks, blocks);
    into.block_entities.retain(|e| !blocks.contains(e.block));
    let entities = from.block_entities.iter();
    into.block_entities
        .extend(entities.filter(|e| blocks.contains(e.block)).cloned());
    if !biomes.is_empty()
        && let Some(from) = &from.biomes
    {
        let into = into
            .biomes
            .get_or_insert_with(|| Section::uniform(BiomeId::KEEP));
        put_values(into, from, biomes);
    }
}

fn put_values<T: Value>(into: &mut Section<T>, from: &Section<T>, set: &BlockSet) {
    match from.indices() {
        None => into.fill_set(set, from.palette()[0]),
        Some(_) if set.is_full() => into.copy_from(from),
        Some(indices) => into.fill_with(set, from.palette(), |block| {
            usize::from(indices[block.get()])
        }),
    }
}
