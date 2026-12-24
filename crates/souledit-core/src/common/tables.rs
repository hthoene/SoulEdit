//! What a server knows by name.

use std::sync::Arc;

use crate::common::biome::BiomeTable;
use crate::common::state::StateTable;

/// The names of this run of the server. Copies share them.
#[derive(Clone, Debug)]
pub struct Tables {
    /// The block states.
    pub states: Arc<StateTable>,
    /// The biomes.
    pub biomes: Arc<BiomeTable>,
    /// The ids of all kinds of entities.
    pub entity_types: Arc<[Box<str>]>,
}
