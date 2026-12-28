//! A world of the server as the engine sees it.

use std::collections::HashMap;
use std::ops::RangeInclusive;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use souledit_core::common::light::SectionLight;
use souledit_core::common::pos::{ChunkPos, SectionPos};
use souledit_core::common::section::{BlockSet, SectionContent};
use souledit_core::common::state::StateSet;
use souledit_core::world::{Entity, UpdateKind, WorldAccess, WorldError};
use soulkit_server::sdk::abi::chunks::chunk_state;
use soulkit_server::sdk::{ChunkHold, Ctx, Error, ErrorCode, Uuid, World, WorldHandle, error, raw};
use soulkit_server::trouble;

use super::block_entities;
use super::chunks::{self, Buffers};
use super::drops::Drops;
use super::entities;

/// From so many changed blocks on, players get the whole chunk again instead of each block.
/// Compressed, a changed block takes 2.2 bytes and a chunk of the ground some 8 to 20 KiB; the
/// server's work is the same.
const REFRESH_FROM: u32 = 6_144;

/// Chunks that edits have asked for.
#[derive(Debug, Default)]
pub struct Arrivals {
    /// Requests that have ended between slices, and whether the chunk was there.
    ended: Arc<Mutex<Vec<(ChunkPos, bool)>>>,
    /// Each keeps its chunk loaded, without letting it tick, from the end of the request on.
    holds: Mutex<HashMap<ChunkPos, ChunkHold>>,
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
    fn holds(&self) -> MutexGuard<'_, HashMap<ChunkPos, ChunkHold>> {
        lock(&self.holds)
    }
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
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
        World(world).info(|info| {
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

    /// The whole height of a chunk, for its entities. The server allows boxes of 2048 blocks.
    fn middle(&self) -> i32 {
        i32::midpoint(*self.heights.start(), *self.heights.end()) << 4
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
            let data = chunks::read_block_entities(self.ctx, self.world, chunk, self.buffers)
                .map_err(|e| failure(chunk, &e))?;
            block_entities::split(data, into)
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
            // The blocks are written, whatever becomes of this; players get each of them then.
            if let Err(e) = raw::chunks::refresh(self.ctx, self.world, chunk.x, chunk.z) {
                trouble::note("sending a chunk", &e);
                error!(
                    "the server does not send chunk {} {} again: {e}",
                    chunk.x, chunk.z
                );
            }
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
            trouble::note("dropping items", &e);
            error!("the server does not take all items that blocks drop: {e}");
        }
        Ok(changed)
    }

    fn update(
        &mut self,
        chunk: ChunkPos,
        blocks: &[(i32, BlockSet)],
        kind: UpdateKind,
    ) -> Result<(), WorldError> {
        chunks::update(self.ctx, self.world, chunk, blocks, kind).map_err(|e| failure(chunk, &e))
    }

    fn relight(&mut self, chunk: ChunkPos) -> Result<bool, WorldError> {
        let world = self.ctx.world(self.world);
        match world.relight_chunks(&[(chunk.x, chunk.z)]) {
            Ok(()) => Ok(true),
            Err(e) if e.code() == ErrorCode::Limit => Ok(false),
            Err(e) => Err(failure(chunk, &e)),
        }
    }

    fn is_loaded(&self, chunk: ChunkPos) -> bool {
        is_loaded(self.ctx, self.world, chunk)
    }

    fn request(&mut self, chunk: ChunkPos, generate: bool) {
        let world = self.world;
        let tell = || {
            let ended = Arc::clone(&self.arrivals.ended);
            move |ctx: &Ctx<'_>| {
                let is_there = is_loaded(ctx, world, chunk);
                lock(&ended).push((chunk, is_there));
                Ok(())
            }
        };
        let asked = match World(world).hold_chunk(chunk.x, chunk.z, generate, tell()) {
            Ok(hold) => {
                self.arrivals.holds().insert(chunk, hold);
                Ok(())
            }
            // Edits in other worlds have all holds. Without one the chunk stays for a few ticks.
            Err(e) if e.code() == ErrorCode::Limit => {
                World(world).request_chunk(chunk.x, chunk.z, generate, tell())
            }
            Err(e) => Err(e),
        };
        if let Err(e) = asked {
            trouble::note("loading a chunk", &e);
            error!(
                "the server does not load chunk {} {}: {e}",
                chunk.x, chunk.z
            );
            lock(&self.arrivals.ended).push((chunk, false));
        }
    }

    fn arrived(&mut self) -> Vec<(ChunkPos, bool)> {
        let ended = std::mem::take(&mut *lock(&self.arrivals.ended));
        let mut holds = self.arrivals.holds();
        for (chunk, _) in ended.iter().filter(|(_, is_there)| !is_there) {
            holds.remove(chunk);
        }
        drop(holds);
        ended
    }

    fn loaded_chunks(&self) -> Vec<ChunkPos> {
        #[allow(
            clippy::cast_possible_truncation,
            reason = "x is packed into the low half, z into the high one"
        )]
        let unpack = |packed: i64| ChunkPos::new(packed as i32, (packed >> 32) as i32);
        raw::values(|out| raw::chunks::loaded(self.ctx, self.world, out))
            .unwrap_or_else(|e| {
                trouble::note("listing loaded chunks", &e);
                error!("the server does not tell the loaded chunks: {e}");
                Vec::new()
            })
            .into_iter()
            .map(unpack)
            .collect()
    }

    fn entities(&mut self, chunk: ChunkPos) -> Result<Vec<Entity>, WorldError> {
        entities::read(self.ctx, self.world, chunk, self.middle()).map_err(|e| failure(chunk, &e))
    }

    fn remove_entities(&mut self, entities: &[Entity]) -> Vec<Result<Option<Entity>, WorldError>> {
        let mut answers = Vec::with_capacity(entities.len());
        for some in entities.chunk_by(|a, b| a.chunk() == b.chunk()) {
            let chunk = some[0].chunk();
            let removed = entities::remove(self.ctx, self.world, chunk, some, self.middle());
            let removed = removed
                .into_iter()
                .map(|r| r.map_err(|e| failure(chunk, &e)));
            answers.extend(removed);
        }
        answers
    }

    fn add_entities(&mut self, entities: &[Entity]) -> Vec<Result<bool, WorldError>> {
        let answers = entities::add(self.ctx, self.world, entities).into_iter();
        let answer = |(entity, answer): (&Entity, soulkit_server::sdk::Result<_>)| {
            answer.map_err(|e| failure(entity.chunk(), &e))
        };
        entities.iter().zip(answers).map(answer).collect()
    }

    fn release(&mut self, chunk: ChunkPos) {
        let hold = self.arrivals.holds().remove(&chunk);
        let unloaded = match hold {
            Some(hold) => hold.unload(),
            // Without this it goes by itself, only later.
            None => raw::chunks::unload(self.ctx, self.world, chunk.x, chunk.z, true).map(drop),
        };
        if let Err(e) = unloaded {
            trouble::note("unloading a chunk", &e);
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
