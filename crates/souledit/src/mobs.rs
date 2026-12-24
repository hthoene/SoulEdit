//! What the entities of this server are.

use souledit_commands::mobs::{MobKind, MobKinds};
use soulkit_server::sdk::abi::data::mob_category;
use soulkit_server::sdk::{Key, raw};

/// Asks the server's registry.
#[derive(Clone, Copy, Debug)]
pub struct Mobs;

impl MobKinds for Mobs {
    fn of(&self, id: &str) -> MobKind {
        let info = Key::of(id).and_then(|kind| raw::data::entity_type(kind.raw()));
        match info.map(|info| info.category) {
            Ok(mob_category::MONSTER) => MobKind::Monster,
            Ok(mob_category::CREATURE) => MobKind::Animal,
            Ok(mob_category::AMBIENT) => MobKind::Ambient,
            Ok(
                mob_category::AXOLOTLS
                | mob_category::UNDERGROUND_WATER_CREATURE
                | mob_category::WATER_CREATURE
                | mob_category::WATER_AMBIENT,
            ) => MobKind::Water,
            // Also one that no longer exists.
            _ => MobKind::Other,
        }
    }
}
