//! How much there is in a chunk.

use souledit_core::common::pos::ChunkPos;
use soulkit_server::sdk::{Ctx, Error, Result, World, WorldHandle};

use super::{Buffers, block_entities, chunks, entities};

/// How many block entities a loaded chunk has.
pub fn count_block_entities(ctx: &Ctx<'_>, world: WorldHandle, chunk: ChunkPos) -> Result<usize> {
    let mut buffers = Buffers::default();
    let data = chunks::read_block_entities(ctx, world, chunk, &mut buffers)?;
    block_entities::count(data).map_err(|e| Error::msg(e.to_string()))
}

/// How many entities stand in a loaded chunk, players among them.
pub fn count_entities(ctx: &Ctx<'_>, world: WorldHandle, chunk: ChunkPos) -> Result<usize> {
    let mut middle = 0;
    World(world).info(|info| {
        middle = info.min_y + i32::try_from(info.height / 2).unwrap_or(0);
    })?;
    Ok(entities::list(ctx, world, chunk, middle)?.len())
}
