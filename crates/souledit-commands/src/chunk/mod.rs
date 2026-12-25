//! Commands for chunks.

use souledit_core::common::pos::ChunkPos;
use soulkit::area;

use crate::Command;

area! { Command: chunkinfo, delchunks, listchunks, restorechunks }

/// The name of the file a chunk is stored in, without its ending: that is `.swr`, `.vwr` before, or
/// `.mca`, as the world's format says.
fn region_file(at: ChunkPos) -> String {
    format!("r.{}.{}", at.x >> 5, at.z >> 5)
}
