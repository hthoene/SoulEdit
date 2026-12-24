//! What the server tells about a chunk.

use souledit_commands::{ChunkFacts, ChunkState};
use souledit_core::common::nbt::{Limits, Tag, read_named};
use souledit_core::common::pos::ChunkPos;
use souledit_world::{count_block_entities, count_entities};
use soulkit_server::sdk::abi::chunks::chunk_state;
use soulkit_server::sdk::{ChunkCapture, Ctx, Result, WorldHandle, raw};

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
    let block_entities = count_block_entities(ctx, world, at)?;
    let capture = ctx.world(world).capture_chunk(at.x, at.z)?;
    Ok(Some(ChunkFacts {
        state,
        block_entities,
        entities: count_entities(ctx, world, at)?,
        inhabited: Box::new(move || inhabited(capture)),
    }))
}

/// The ticks players have spent in a chunk, which only its saved form tells.
fn inhabited(chunk: ChunkCapture) -> Option<u64> {
    let ticks = long(chunk, "InhabitedTime").ok()??;
    u64::try_from(ticks).ok()
}

/// A number in the saved form of a chunk, `None` if it is not there or cannot be read. Fails if
/// the server has no such form.
pub fn long(chunk: ChunkCapture, name: &str) -> Result<Option<i64>> {
    let data = read_named(&*chunk.nbt()?, LIMITS).ok();
    Ok(data.and_then(|(_, data)| match data.get(name) {
        Some(&Tag::Long(number)) => Some(number),
        _ => None,
    }))
}
