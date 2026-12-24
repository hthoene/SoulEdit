//! What the server tells about a chunk.

use souledit_commands::{ChunkFacts, ChunkState};
use souledit_core::common::nbt::{Limits, Tag, read_named};
use souledit_core::common::pos::ChunkPos;
use soulkit_server::sdk::abi::chunks::chunk_state;
use soulkit_server::sdk::{ChunkCapture, Ctx, Error, Result, WorldHandle, raw};

use super::{block_entities, chunks, entities};

/// More than a full chunk takes. The data comes from the server itself.
const LIMITS: Limits = Limits::of_bytes(1 << 30);

/// The facts about a chunk, `None` if it is not loaded.
pub fn of_chunk(ctx: &Ctx<'_>, world: WorldHandle, at: ChunkPos) -> Result<Option<ChunkFacts>> {
    let state = match raw::chunks::state(ctx, world, at.x, at.z)? {
        chunk_state::UNLOADED => return Ok(None),
        chunk_state::ENTITY_TICKING => ChunkState::AllTicks,
        chunk_state::BLOCK_TICKING => ChunkState::BlocksTick,
        _ => ChunkState::Loaded,
    };
    let mut middle = 0;
    raw::worlds::info(world, &mut |info| {
        middle = info.min_y + i32::try_from(info.height / 2).unwrap_or(0);
    })?;
    let data = chunks::read_block_entities(ctx, world, at)?;
    let capture = ctx.world(world).capture_chunk(at.x, at.z)?;
    Ok(Some(ChunkFacts {
        state,
        block_entities: block_entities::count(&data).map_err(|e| Error::msg(e.to_string()))?,
        entities: entities::list(ctx, world, at, middle)?.len(),
        inhabited: Box::new(move || inhabited(capture)),
    }))
}

/// The ticks players have spent in a chunk, which only its saved form tells.
fn inhabited(chunk: ChunkCapture) -> Option<u64> {
    let (_, data) = read_named(&*chunk.nbt().ok()?, LIMITS).ok()?;
    match data.get("InhabitedTime") {
        Some(&Tag::Long(ticks)) => u64::try_from(ticks).ok(),
        _ => None,
    }
}
