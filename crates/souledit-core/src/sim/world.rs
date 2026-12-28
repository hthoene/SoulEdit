//! A world in memory.

use std::collections::{HashMap, HashSet, VecDeque};
use std::ops::RangeInclusive;
use std::sync::Arc;

use super::SimClock;
use crate::common::biome::BiomeId;
use crate::common::light::{SectionLight, set_level};
use crate::common::pos::{BlockIndex, BlockPos, ChunkPos, SectionPos};
use crate::common::section::{BlockEntity, BlockSet, Section, SectionContent};
use crate::common::state::{StateId, StateTable};
use crate::world::{Entity, OldWorld, UpdateKind, WorldAccess, WorldError};

/// A world in memory whose sections are uniform until something is written. It serves as the live
/// world, and a clone of it as the world before an edit.
#[derive(Clone, Debug)]
pub struct SimWorld {
    /// What reading a section costs on the clock.
    pub read_ns: u64,
    /// What a changed block costs on the clock.
    pub write_ns: u64,
    heights: RangeInclusive<i32>,
    clock: SimClock,
    /// Stands for every section that was never written.
    untouched: SectionContent,
    sections: HashMap<SectionPos, SectionContent>,
    /// Sections that are missing are dark.
    light: HashMap<SectionPos, SectionLight>,
    /// Requests that end from one slice to the next.
    pub loads_per_slice: usize,
    unloaded: HashSet<ChunkPos>,
    never_generated: HashSet<ChunkPos>,
    broken: HashSet<ChunkPos>,
    /// Tells which blocks keep their data when they change, as on a server; without it none does.
    pub states: Option<Arc<StateTable>>,
    /// Chunks whose blocks the server does not let change.
    pub refused: HashSet<ChunkPos>,
    entities: Vec<Entity>,
    /// What was broken and by whom, in this order.
    pub broken_by: Vec<(BlockPos, StateId, u128)>,
    /// The calls that ran updates, with their blocks. Nothing reacts to them.
    pub updated: Vec<(UpdateKind, Vec<BlockPos>)>,
    /// The chunks whose light was computed anew, in this order.
    pub relit: Vec<ChunkPos>,
    /// So many of them it takes from one slice to the next.
    pub relights_per_slice: usize,
    relights_left: usize,
    /// What updating a block costs on the clock.
    pub update_ns: u64,
    requests: VecDeque<(ChunkPos, bool)>,
    /// Loaded by a request and not released.
    kept: HashSet<ChunkPos>,
    most_kept: usize,
}

impl SimWorld {
    /// A world of `filling` between two heights in sections, both included. All chunks are loaded
    /// and calls cost no time.
    pub fn new(heights: RangeInclusive<i32>, filling: StateId, clock: SimClock) -> Self {
        let mut untouched = SectionContent::keep(0);
        untouched.blocks.fill(filling);
        untouched.biomes = BiomeId::new(0).map(Section::uniform);
        Self {
            read_ns: 0,
            write_ns: 0,
            heights,
            clock,
            untouched,
            sections: HashMap::new(),
            light: HashMap::new(),
            loads_per_slice: 8,
            unloaded: HashSet::new(),
            never_generated: HashSet::new(),
            broken: HashSet::new(),
            states: None,
            refused: HashSet::new(),
            entities: Vec::new(),
            broken_by: Vec::new(),
            updated: Vec::new(),
            relit: Vec::new(),
            relights_per_slice: 8,
            relights_left: 0,
            update_ns: 0,
            requests: VecDeque::new(),
            kept: HashSet::new(),
            most_kept: 0,
        }
    }

    /// Loads or unloads a chunk. Its content stays.
    pub fn set_loaded(&mut self, chunk: ChunkPos, loaded: bool) {
        if loaded {
            self.unloaded.remove(&chunk);
        } else {
            self.unloaded.insert(chunk);
        }
    }

    /// Unloads a chunk that only a request that generates brings back.
    pub fn set_never_generated(&mut self, chunk: ChunkPos) {
        self.unloaded.insert(chunk);
        self.never_generated.insert(chunk);
    }

    /// Unloads a chunk that no request brings back.
    pub fn set_broken(&mut self, chunk: ChunkPos) {
        self.unloaded.insert(chunk);
        self.broken.insert(chunk);
    }

    /// How many chunks that were loaded by requests are not released, and the most there were.
    pub fn kept(&self) -> (usize, usize) {
        (self.kept.len(), self.most_kept)
    }

    /// Changes a block as a player would, at no cost: its block entity is gone.
    pub fn set_state(&mut self, at: BlockPos, state: StateId) {
        let content = self.content_mut(at.section());
        content.blocks.set(at.index(), state);
        content.block_entities.retain(|e| e.block != at.index());
    }

    /// Changes the biome of a block, at no cost.
    pub fn set_biome(&mut self, at: BlockPos, biome: BiomeId) {
        let content = self.content_mut(at.section());
        content.biomes_mut().set(at.index(), biome);
    }

    /// Changes the light of a block, from the sky and from blocks, at no cost. Nothing else does.
    pub fn set_light(&mut self, at: BlockPos, sky: u8, block: u8) {
        let light = self.light.entry(at.section());
        let light = light.or_insert(SectionLight::DARK);
        set_level(&mut light.sky, at.index(), sky);
        set_level(&mut light.block, at.index(), block);
    }

    /// Gives a block a block entity, at no cost.
    pub fn set_block_entity(&mut self, at: BlockPos, data: BlockEntity) {
        let entities = &mut self.content_mut(at.section()).block_entities;
        entities.retain(|e| e.block != data.block);
        entities.push(data);
    }

    /// The entities, in the order in which they came.
    pub const fn all_entities(&mut self) -> &mut Vec<Entity> {
        &mut self.entities
    }

    fn content(&self, at: SectionPos) -> &SectionContent {
        self.sections.get(&at).unwrap_or(&self.untouched)
    }

    fn content_mut(&mut self, at: SectionPos) -> &mut SectionContent {
        self.sections.entry(at).or_insert_with(|| SectionContent {
            y: at.y,
            ..self.untouched.clone()
        })
    }

    fn check(&self, chunk: ChunkPos, sections: &[SectionContent]) -> Result<(), WorldError> {
        if self.unloaded.contains(&chunk) {
            return Err(WorldError::NotLoaded(chunk));
        }
        match sections.iter().find(|s| !self.heights.contains(&s.y)) {
            Some(outside) => Err(WorldError::OutsideWorld(chunk.section(outside.y))),
            None => Ok(()),
        }
    }
}

impl WorldAccess for SimWorld {
    fn heights(&self) -> RangeInclusive<i32> {
        self.heights.clone()
    }

    fn read(&mut self, chunk: ChunkPos, into: &mut [SectionContent]) -> Result<(), WorldError> {
        self.check(chunk, into)?;
        for section in into {
            let content = self.content(chunk.section(section.y));
            section.blocks.copy_from(&content.blocks);
            section.block_entities.clone_from(&content.block_entities);
            if let (Some(into), Some(from)) = (&mut section.biomes, &content.biomes) {
                into.copy_from(from);
            }
            self.clock.advance_ns(self.read_ns);
        }
        Ok(())
    }

    fn read_light(
        &mut self,
        chunk: ChunkPos,
        heights: RangeInclusive<i32>,
    ) -> Result<Vec<SectionLight>, WorldError> {
        self.check(chunk, &[])?;
        let light = heights.map(|y| self.light.get(&chunk.section(y)));
        Ok(light
            .map(|light| light.cloned().unwrap_or(SectionLight::DARK))
            .collect())
    }

    fn write(&mut self, chunk: ChunkPos, sections: &[SectionContent]) -> Result<u32, WorldError> {
        self.check(chunk, sections)?;
        if self.refused.contains(&chunk) {
            return Err(WorldError::Refused("not here".to_owned()));
        }
        let mut changed = 0;
        for new in sections {
            let states = self.states.clone();
            let content = self.content_mut(chunk.section(new.y));
            let mut kept = Vec::new();
            if let Some(states) = states {
                kept.clone_from(&content.block_entities);
                kept.retain(|entity| {
                    let [is, will] = [&content.blocks, &new.blocks].map(|s| s.get(entity.block));
                    let is_given = new.block_entities.iter().any(|e| e.block == entity.block);
                    is != will && states.keeps_data(is, will) && !is_given
                });
            }
            changed += content.lay_over(new);
            content.block_entities.append(&mut kept);
        }
        self.clock.advance_ns(self.write_ns * u64::from(changed));
        Ok(changed)
    }

    fn break_blocks(
        &mut self,
        chunk: ChunkPos,
        sections: &[SectionContent],
        breaker: u128,
    ) -> Result<u32, WorldError> {
        self.check(chunk, sections)?;
        for new in sections {
            let at = chunk.section(new.y);
            let old = &self.content(at).blocks;
            let replaced = |&block: &BlockIndex| {
                let state = new.blocks.get(block);
                state != StateId::KEEP && state != old.get(block)
            };
            let broken = BlockIndex::all().filter(replaced);
            let broken: Vec<_> = broken
                .map(|block| (at.block(block), old.get(block), breaker))
                .collect();
            self.broken_by.extend(broken);
        }
        self.write(chunk, sections)
    }

    fn update(
        &mut self,
        chunk: ChunkPos,
        blocks: &[(i32, BlockSet)],
        kind: UpdateKind,
    ) -> Result<(), WorldError> {
        self.check(chunk, &[])?;
        let positions = blocks.iter().flat_map(|(y, set)| {
            let at = chunk.section(*y);
            set.iter().map(move |block| at.block(block))
        });
        let positions: Vec<_> = positions.collect();
        for [x, z] in [[-1, 0], [1, 0], [0, -1], [0, 1]] {
            let touched = |at: &BlockPos| at.offset([x, 0, z]).section().chunk();
            let beside = ChunkPos::new(chunk.x + x, chunk.z + z);
            if positions.iter().any(|at| touched(at) == beside) {
                self.check(beside, &[])?;
            }
        }
        self.clock
            .advance_ns(self.update_ns * positions.len() as u64);
        self.updated.push((kind, positions));
        Ok(())
    }

    fn relight(&mut self, chunk: ChunkPos) -> Result<bool, WorldError> {
        self.check(chunk, &[])?;
        let Some(left) = self.relights_left.checked_sub(1) else {
            return Ok(false);
        };
        self.relights_left = left;
        self.relit.push(chunk);
        Ok(true)
    }

    fn is_loaded(&self, chunk: ChunkPos) -> bool {
        !self.unloaded.contains(&chunk)
    }

    /// Only those in which something was written.
    fn loaded_chunks(&self) -> Vec<ChunkPos> {
        let entities = self.entities.iter().map(Entity::chunk);
        let known: HashSet<_> = self
            .sections
            .keys()
            .map(|at| at.chunk())
            .chain(entities)
            .filter(|&chunk| self.is_loaded(chunk))
            .collect();
        known.into_iter().collect()
    }

    fn entities(&mut self, chunk: ChunkPos) -> Result<Vec<Entity>, WorldError> {
        self.check(chunk, &[])?;
        let here = self.entities.iter().filter(|e| e.chunk() == chunk);
        Ok(here.cloned().collect())
    }

    fn remove_entities(&mut self, entities: &[Entity]) -> Vec<Result<Option<Entity>, WorldError>> {
        let remove = |entity: &Entity| {
            let place = self.entities.iter().position(|e| e.uuid == entity.uuid);
            match place.filter(|&place| self.is_loaded(self.entities[place].chunk())) {
                Some(place) => Ok(Some(self.entities.remove(place))),
                None => self.check(entity.chunk(), &[]).map(|()| None),
            }
        };
        entities.iter().map(remove).collect()
    }

    fn add_entities(&mut self, entities: &[Entity]) -> Vec<Result<bool, WorldError>> {
        let add = |entity: &Entity| {
            self.check(entity.chunk(), &[])?;
            let is_new = self.entities.iter().all(|e| e.uuid != entity.uuid);
            if is_new {
                self.entities.push(entity.clone());
            }
            Ok(is_new)
        };
        entities.iter().map(add).collect()
    }

    fn request(&mut self, chunk: ChunkPos, generate: bool) {
        self.requests.push_back((chunk, generate));
    }

    fn arrived(&mut self) -> Vec<(ChunkPos, bool)> {
        self.relights_left = self.relights_per_slice;
        let count = self.loads_per_slice.min(self.requests.len());
        let ended: Vec<_> = self.requests.drain(..count).collect();
        let load = |(chunk, generate)| {
            if generate {
                self.never_generated.remove(&chunk);
            }
            if !self.never_generated.contains(&chunk) && !self.broken.contains(&chunk) {
                self.unloaded.remove(&chunk);
                self.kept.insert(chunk);
                self.most_kept = self.most_kept.max(self.kept.len());
            }
            (chunk, !self.unloaded.contains(&chunk))
        };
        ended.into_iter().map(load).collect()
    }

    fn release(&mut self, chunk: ChunkPos) {
        self.requests.retain(|&(requested, _)| requested != chunk);
        self.kept.remove(&chunk);
        self.unloaded.insert(chunk);
    }
}

impl OldWorld for SimWorld {
    fn section(&self, at: SectionPos) -> Option<&SectionContent> {
        self.heights.contains(&at.y).then(|| self.content(at))
    }

    fn light(&self, at: SectionPos) -> Option<&SectionLight> {
        self.light.get(&at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::nbt::{Compound, EncodedCompound};
    use crate::common::pos::BlockIndex;
    use crate::sim::states;

    #[test]
    fn writing_changes_only_what_is_not_keep() {
        let table = states();
        let [stone, dirt] = ["stone", "dirt"].map(|name| table.parse(name).unwrap());
        let clock = SimClock::default();
        let mut world = SimWorld::new(0..=1, stone, clock.clone());
        world.write_ns = 50;
        let chunk = ChunkPos::new(2, -1);
        let (kept, changed) = (
            chunk.section(1).block(BlockIndex::at(1, 2, 3)),
            BlockIndex::at(4, 5, 6),
        );
        let entity = |block| BlockEntity {
            block,
            data: EncodedCompound::new(&Compound::new()).unwrap(),
        };
        world.set_block_entity(kept, entity(kept.index()));
        world.set_block_entity(chunk.section(1).block(changed), entity(changed));

        let mut new = SectionContent::keep(1);
        new.blocks.set(changed, dirt);
        assert_eq!(world.write(chunk, &[new]), Ok(1));
        assert_eq!(clock.now_ns(), 50);

        let mut read = [SectionContent::keep(1)];
        world.read(chunk, &mut read).unwrap();
        assert_eq!(
            (
                read[0].blocks.get(changed),
                read[0].blocks.get(kept.index())
            ),
            (dirt, stone)
        );
        assert_eq!(read[0].block_entities, [entity(kept.index())]);
    }

    #[test]
    fn missing_chunks_and_heights_are_errors_and_change_nothing() {
        let mut world = SimWorld::new(0..=1, StateId::new(0).unwrap(), SimClock::default());
        let chunk = ChunkPos::new(0, 0);
        let mut new = [SectionContent::keep(0), SectionContent::keep(2)];
        new[0].blocks.fill(StateId::new(1).unwrap());
        let outside = Err(WorldError::OutsideWorld(chunk.section(2)));
        assert_eq!(world.write(chunk, &new), outside);
        assert_eq!(world.state(BlockPos::new(0, 0, 0)), StateId::new(0));
        assert_eq!(world.state(BlockPos::new(0, 32, 0)), None);
        world.set_loaded(chunk, false);
        assert_eq!(
            world.read(chunk, &mut new[..1]),
            Err(WorldError::NotLoaded(chunk))
        );
    }
}
