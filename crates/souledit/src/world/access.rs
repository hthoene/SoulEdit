//! A world of the server as the engine sees it.

use std::collections::HashSet;
use std::ops::RangeInclusive;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use souledit_core::common::light::SectionLight;
use souledit_core::common::pos::{ChunkPos, SectionPos};
use souledit_core::common::section::SectionContent;
use souledit_core::common::state::StateSet;
use souledit_core::world::{Entity, WorldAccess, WorldError};
use soulkit_server::sdk::abi::chunks::chunk_state;
use soulkit_server::sdk::{Ctx, Error, ErrorCode, Uuid, World, WorldHandle, error, raw};

use super::block_entities;
use super::chunks::{self, Buffers};
use super::drops::Drops;
use super::entities;

/// From so many changed blocks on, players get the whole chunk again instead of each block.
/// Compressed, a changed block takes 2.2 bytes and a chunk of the ground some 8 to 20 KiB; the
/// server's work is the same.
const REFRESH_FROM: u32 = 6_144;

/// What the server tells about chunks between slices.
#[derive(Debug, Default)]
pub struct Arrivals(Mutex<Arrived>);

#[derive(Debug, Default)]
struct Arrived {
    /// Requests that have ended, and whether the chunk was there.
    ended: Vec<(ChunkPos, bool)>,
    /// Requested chunks whose entities have not come: the server adds them up to two ticks after
    /// the blocks.
    without_entities: HashSet<ChunkPos>,
}

/// A world during a call on its owner.
#[derive(Debug)]
pub struct LiveWorld<'a> {
    ctx: &'a Ctx<'a>,
    world: WorldHandle,
    heights: RangeInclusive<i32>,
    /// The states that have a block entity.
    with_data: &'a StateSet,
    buffers: &'a mut Buffers,
    arrivals: &'a Arc<Arrivals>,
}

impl Arrivals {
    /// The entities of a chunk have come.
    pub fn entities_came(&self, chunk: ChunkPos) {
        self.lock().without_entities.remove(&chunk);
    }

    fn end(&self, chunk: ChunkPos, is_there: bool) {
        let mut arrived = self.lock();
        arrived.ended.push((chunk, is_there));
        if !is_there {
            arrived.without_entities.remove(&chunk);
        }
    }

    fn lock(&self) -> MutexGuard<'_, Arrived> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl<'a> LiveWorld<'a> {
    /// The world, which `ctx` has to own to write to it.
    pub fn new(
        ctx: &'a Ctx<'a>,
        world: WorldHandle,
        with_data: &'a StateSet,
        buffers: &'a mut Buffers,
        arrivals: &'a Arc<Arrivals>,
    ) -> soulkit_server::sdk::Result<Self> {
        let (mut min_y, mut height) = (0, 0);
        raw::worlds::info(world, &mut |info| {
            min_y = info.min_y;
            height = i32::try_from(info.height).unwrap_or(0);
        })?;
        let heights = min_y >> 4..=(min_y.saturating_add(height) - 1) >> 4;
        Ok(Self {
            ctx,
            world,
            heights,
            with_data,
            buffers,
            arrivals,
        })
    }

    fn check(&self, chunk: ChunkPos, sections: &[SectionContent]) -> Result<(), WorldError> {
        let outside = sections.iter().find(|s| !self.heights.contains(&s.y));
        outside.map_or(Ok(()), |section| {
            Err(WorldError::OutsideWorld(SectionPos::new(
                chunk.x, section.y, chunk.z,
            )))
        })
    }

    fn has_entities(&self, chunk: ChunkPos) -> Result<(), WorldError> {
        let is_there = is_loaded(self.ctx, self.world, chunk)
            && !self.arrivals.lock().without_entities.contains(&chunk);
        is_there.then_some(()).ok_or(WorldError::NotLoaded(chunk))
    }
}

impl WorldAccess for LiveWorld<'_> {
    fn heights(&self) -> RangeInclusive<i32> {
        self.heights.clone()
    }

    fn read(&mut self, chunk: ChunkPos, into: &mut [SectionContent]) -> Result<(), WorldError> {
        self.check(chunk, into)?;
        chunks::read(self.ctx, self.world, chunk, into, self.buffers)
            .map_err(|e| failure(chunk, &e))?;
        for section in into.iter_mut() {
            section.block_entities.clear();
        }
        // Most chunks have none, and finding that out costs nothing here.
        let mut states = into.iter().flat_map(|section| section.blocks.palette());
        if states.any(|&state| self.with_data.contains(state)) {
            let data = chunks::read_block_entities(self.ctx, self.world, chunk)
                .map_err(|e| failure(chunk, &e))?;
            block_entities::split(&data, into)
                .map_err(|e| WorldError::Refused(format!("block entities: {e}")))?;
        }
        Ok(())
    }

    fn read_light(
        &mut self,
        chunk: ChunkPos,
        heights: RangeInclusive<i32>,
    ) -> Result<Vec<SectionLight>, WorldError> {
        chunks::read_light(self.ctx, self.world, chunk, (&self.heights, heights))
            .map_err(|e| failure(chunk, &e))
    }

    fn write(&mut self, chunk: ChunkPos, sections: &[SectionContent]) -> Result<u32, WorldError> {
        self.check(chunk, sections)?;
        let data = block_entities::join(chunk, sections);
        let changed = chunks::write(self.ctx, self.world, chunk, sections, &data, self.buffers)
            .map_err(|e| failure(chunk, &e))?;
        if changed >= REFRESH_FROM {
            raw::chunks::refresh(self.ctx, self.world, chunk.x, chunk.z)
                .map_err(|e| failure(chunk, &e))?;
        }
        Ok(changed)
    }

    fn break_blocks(
        &mut self,
        chunk: ChunkPos,
        sections: &[SectionContent],
        breaker: u128,
    ) -> Result<u32, WorldError> {
        self.check(chunk, sections)?;
        let place = (self.ctx, self.world);
        let breaker = Uuid::from_u128(breaker);
        let drops = Drops::of(place, chunk, sections, breaker, self.with_data)
            .map_err(|e| failure(chunk, &e))?;
        let changed = self.write(chunk, sections)?;
        // The blocks are gone, whatever becomes of their items.
        if let Err(e) = drops.fall(self.ctx, self.world) {
            error!("the server does not take all items that blocks drop: {e}");
        }
        Ok(changed)
    }

    fn is_loaded(&self, chunk: ChunkPos) -> bool {
        is_loaded(self.ctx, self.world, chunk)
    }

    fn request(&mut self, chunk: ChunkPos, generate: bool) {
        let (world, arrivals) = (self.world, Arc::clone(self.arrivals));
        arrivals.lock().without_entities.insert(chunk);
        let ended = move |ctx: &Ctx<'_>| {
            arrivals.end(chunk, is_loaded(ctx, world, chunk));
            Ok(())
        };
        if let Err(e) = World(world).request_chunk(chunk.x, chunk.z, generate, ended) {
            error!(
                "the server does not load chunk {} {}: {e}",
                chunk.x, chunk.z
            );
            self.arrivals.end(chunk, false);
        }
    }

    fn arrived(&mut self) -> Vec<(ChunkPos, bool)> {
        std::mem::take(&mut self.arrivals.lock().ended)
    }

    fn loaded_chunks(&self) -> Vec<ChunkPos> {
        #[allow(
            clippy::cast_possible_truncation,
            reason = "x is packed into the low half, z into the high one"
        )]
        let unpack = |packed: i64| ChunkPos::new(packed as i32, (packed >> 32) as i32);
        raw::values(|out| raw::chunks::loaded(self.ctx, self.world, out))
            .unwrap_or_else(|e| {
                error!("the server does not tell the loaded chunks: {e}");
                Vec::new()
            })
            .into_iter()
            .map(unpack)
            .collect()
    }

    fn entities(&mut self, chunk: ChunkPos) -> Result<Vec<Entity>, WorldError> {
        self.has_entities(chunk)?;
        let middle = i32::midpoint(*self.heights.start(), *self.heights.end()) << 4;
        entities::read(self.ctx, self.world, chunk, middle).map_err(|e| failure(chunk, &e))
    }

    fn remove_entity(&mut self, entity: &Entity) -> Result<Option<Entity>, WorldError> {
        let removed = entities::remove(self.ctx, self.world, entity.uuid);
        let removed = removed.map_err(|e| failure(entity.chunk(), &e))?;
        if removed.is_none() {
            self.has_entities(entity.chunk())?;
        }
        Ok(removed)
    }

    fn add_entity(&mut self, entity: &Entity) -> Result<bool, WorldError> {
        self.has_entities(entity.chunk())?;
        entities::add(self.ctx, self.world, entity).map_err(|e| failure(entity.chunk(), &e))
    }

    fn release(&mut self, chunk: ChunkPos) {
        // Without this it goes by itself, only later.
        if let Err(e) = raw::chunks::unload(self.ctx, self.world, chunk.x, chunk.z, true) {
            error!(
                "the server does not unload chunk {} {}: {e}",
                chunk.x, chunk.z
            );
        }
    }
}

fn is_loaded(ctx: &Ctx<'_>, world: WorldHandle, chunk: ChunkPos) -> bool {
    raw::chunks::state(ctx, world, chunk.x, chunk.z)
        .is_ok_and(|state| state != chunk_state::UNLOADED)
}

fn failure(chunk: ChunkPos, error: &Error) -> WorldError {
    match error.code() {
        ErrorCode::NotLoaded => WorldError::NotLoaded(chunk),
        ErrorCode::NotFound => WorldError::Unloaded,
        _ => WorldError::Refused(error.to_string()),
    }
}
