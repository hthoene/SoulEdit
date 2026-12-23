//! Which mobs players can name together.

use std::fmt::Debug;
use std::sync::Arc;

use souledit_core::common::nbt::{Compound, Tag};
use souledit_core::op::EntityFilter;

/// What a type of entity counts as in the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MobKind {
    /// Hostile.
    Monster,
    /// An animal on land.
    Animal,
    /// A bat or the like.
    Ambient,
    /// Something that lives in water.
    Water,
    /// All else, mobs or not.
    Other,
}

/// Knows the types of entities. Asked in the background.
pub trait MobKinds: Debug + Send + Sync {
    /// What the type with this id is.
    fn of(&self, id: &str) -> MobKind;
}

/// Hostile mobs, and which others besides.
#[derive(Clone, Debug)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is a flag players type, in any combination"
)]
pub struct Mobs {
    /// Who knows what they are.
    pub kinds: Arc<dyn MobKinds>,
    /// Tamed ones.
    pub pets: bool,
    /// Villagers and wandering traders.
    pub traders: bool,
    /// Golems.
    pub golems: bool,
    /// Animals.
    pub animals: bool,
    /// Bats.
    pub ambient: bool,
    /// What lives in water.
    pub water: bool,
    /// Those with a name too.
    pub named: bool,
    /// Armour stands.
    pub armor_stands: bool,
}

impl Mobs {
    /// The same with all that are friendly on land, also those with a name, if `friendly`.
    #[must_use]
    pub fn with_friendly(mut self, friendly: bool) -> Self {
        for flag in [
            &mut self.pets,
            &mut self.traders,
            &mut self.golems,
            &mut self.animals,
            &mut self.ambient,
            &mut self.named,
        ] {
            *flag |= friendly;
        }
        self
    }
}

impl EntityFilter for Mobs {
    fn takes(&self, data: &Compound) -> bool {
        let Some(Tag::String(id)) = data.get("id") else {
            return false;
        };
        if data.get("CustomName").is_some() && !self.named {
            return false;
        }
        match &**id {
            "minecraft:villager" | "minecraft:wandering_trader" => return self.traders,
            "minecraft:iron_golem" | "minecraft:snow_golem" | "minecraft:copper_golem" => {
                return self.golems;
            }
            "minecraft:armor_stand" => return self.armor_stands,
            _ => {}
        }
        let kind = self.kinds.of(id);
        let is_tame = match data.get("Tame") {
            Some(Tag::Byte(tame)) => *tame != 0,
            // Monsters have owners of another kind.
            _ => kind != MobKind::Monster && data.get("Owner").is_some(),
        };
        match kind {
            MobKind::Other => false,
            _ if is_tame => self.pets,
            MobKind::Monster => true,
            MobKind::Animal => self.animals,
            MobKind::Ambient => self.ambient,
            MobKind::Water => self.water,
        }
    }
}
