//! What a server knows by name.

use std::sync::Arc;

use crate::common::biome::BiomeTable;
use crate::common::state::StateTable;

/// The ids of what can be placed as a whole. Both are empty where the server does not tell them.
#[derive(Clone, Debug, Default)]
pub struct Placeable {
    /// Features: trees, geodes, ores.
    pub features: Vec<Box<str>>,
    /// Structures: villages, temples.
    pub structures: Vec<Box<str>>,
}

/// The names of this run of the server. Copies share them.
#[derive(Clone, Debug)]
pub struct Tables {
    /// The block states.
    pub states: Arc<StateTable>,
    /// The biomes.
    pub biomes: Arc<BiomeTable>,
    /// The ids of all kinds of entities.
    pub entity_types: Arc<[Box<str>]>,
    /// What its generator can place.
    pub placeable: Arc<Placeable>,
}
