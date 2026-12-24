//! Where a player may edit, as protection plugins say.

use souledit_core::common::pos::{BlockPos, SectionPos};
use souledit_core::common::section::BlockSet;
use souledit_core::engine::Allowed;
use souledit_core::world::Entity;
use soulkit_server::sdk::services::{self, Action, Contract};
use soulkit_server::sdk::{self, Uuid, World};

/// The blocks a player may break and place.
#[derive(Clone, Copy, Debug)]
pub struct Protection {
    player: Uuid,
    world: World,
}

impl Protection {
    /// `None` if no plugin protects anything.
    pub fn of(player: Uuid, world: World) -> Option<Self> {
        let providers = services::providers(Contract::Protection);
        let is_free = providers.is_ok_and(|providers| providers.is_empty());
        (!is_free).then_some(Self { player, world })
    }

    fn may(&self, action: Action, pos: sdk::BlockPos) -> bool {
        services::may(Some(self.player), action, self.world, pos).unwrap_or(false)
    }
}

impl Allowed for Protection {
    fn retain(&self, at: SectionPos, set: &mut BlockSet) {
        let allowed = set.iter().filter(|&block| {
            let at = at.block(block);
            let (x, y, z) = (at.x, at.y, at.z);
            let pos = sdk::BlockPos { x, y, z };
            self.may(Action::Break, pos) && self.may(Action::Place, pos)
        });
        *set = allowed.collect();
    }

    /// Plugins also protect single entities this way, wherever they stand.
    fn may_remove(&self, entity: &Entity) -> bool {
        let BlockPos { x, y, z } = entity.block();
        let uuid = Uuid::from_u128(entity.uuid);
        self.may(Action::Damage(uuid), sdk::BlockPos { x, y, z })
    }
}
