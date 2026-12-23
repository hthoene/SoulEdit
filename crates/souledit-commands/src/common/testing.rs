//! Helpers for tests: a sender, a folder and random values.

use std::path::PathBuf;
use std::sync::Arc;

use souledit_core::common::pos::BlockPos;
use souledit_core::common::testing::Rng;

use souledit_core::common::biome::BiomeTable;
use souledit_core::parse::Context;
use souledit_core::sim::states;

use super::caller::{Caller, Tables, View, WorldName};

/// A sender with or without a body, on a server with two worlds.
#[derive(Debug)]
pub struct Somebody {
    /// Where it stands and looks.
    pub body: Option<(BlockPos, View)>,
}

impl Caller for Somebody {
    fn position(&self) -> Option<BlockPos> {
        self.body.map(|(position, _)| position)
    }

    fn view(&self) -> Option<View> {
        self.body.map(|(_, view)| view)
    }

    fn worlds(&self) -> Vec<WorldName> {
        [
            ("minecraft:overworld", "world"),
            ("minecraft:the_nether", "world_nether"),
        ]
        .map(|(id, folder)| WorldName {
            id: id.to_owned(),
            folder: folder.to_owned(),
        })
        .to_vec()
    }

    fn context(&self) -> Option<&Context> {
        None
    }
}

/// A few blocks and biomes.
pub fn tables() -> Tables {
    Tables {
        states: Arc::new(states()),
        biomes: Arc::new(BiomeTable::new(["minecraft:plains", "minecraft:desert"])),
        entity_types: Arc::new([]),
    }
}

/// One of some values.
pub fn pick<T: Copy>(random: &mut Rng, values: &[T]) -> T {
    let end = u32::try_from(values.len()).unwrap();
    values[random.below(end) as usize]
}

/// A new empty folder for a test.
pub fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("commands-test-{}-{name}", std::process::id()));
    if folder.exists() {
        std::fs::remove_dir_all(&folder).unwrap();
    }
    std::fs::create_dir_all(&folder).unwrap();
    folder
}
