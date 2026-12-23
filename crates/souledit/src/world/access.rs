//! A world of the server as the engine sees it.

use std::ops::RangeInclusive;
use std::sync::{Arc, Mutex, PoisonError};

use souledit_core::common::pos::{ChunkPos, SectionPos};
use souledit_core::common::section::SectionContent;
use souledit_core::common::state::StateSet;
use souledit_core::world::{WorldAccess, WorldError};
use soulshale_plugin::abi::chunks::chunk_state;
use soulshale_plugin::{Ctx, Error, ErrorCode, World, WorldHandle, error, raw};

use super::block_entities;
use super::chunks::{self, Buffers};

/// From so many changed blocks on, players get the whole chunk again instead of each block.
/// Compressed, a changed block takes 2.2 bytes and a chunk of the ground some 8 to 20 KiB; the
/// server's work is the same.
const REFRESH_FROM: u32 = 6_144;

/// Requests for chunks that have ended, and whether the chunk was there. The server tells them
/// between slices.
pub type Arrivals = Mutex<Vec<(ChunkPos, bool)>>;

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

impl<'a> LiveWorld<'a> {
    /// The world, which `ctx` has to own to write to it.
    pub fn new(
        ctx: &'a Ctx<'a>,
        world: WorldHandle,
        with_data: &'a StateSet,
        buffers: &'a mut Buffers,
        arrivals: &'a Arc<Arrivals>,
    ) -> soulshale_plugin::Result<Self> {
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

    fn is_loaded(&self, chunk: ChunkPos) -> bool {
        is_loaded(self.ctx, self.world, chunk)
    }

    fn request(&mut self, chunk: ChunkPos, generate: bool) {
        let (world, arrivals) = (self.world, Arc::clone(self.arrivals));
        let ended = move |ctx: &Ctx<'_>| {
            arrive(&arrivals, chunk, is_loaded(ctx, world, chunk));
            Ok(())
        };
        if let Err(e) = World(world).request_chunk(chunk.x, chunk.z, generate, ended) {
            error!(
                "the server does not load chunk {} {}: {e}",
                chunk.x, chunk.z
            );
            arrive(self.arrivals, chunk, false);
        }
    }

    fn arrived(&mut self) -> Vec<(ChunkPos, bool)> {
        std::mem::take(&mut *self.arrivals.lock().unwrap_or_else(PoisonError::into_inner))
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

fn arrive(arrivals: &Arrivals, chunk: ChunkPos, is_there: bool) {
    let mut arrivals = arrivals.lock().unwrap_or_else(PoisonError::into_inner);
    arrivals.push((chunk, is_there));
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
