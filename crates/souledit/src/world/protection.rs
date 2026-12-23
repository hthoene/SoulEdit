//! Where a player may edit, as protection plugins say.

use souledit_core::common::pos::SectionPos;
use souledit_core::common::section::BlockSet;
use souledit_core::engine::Allowed;
use soulkit_server::sdk::services::{self, Action, Contract};
use soulkit_server::sdk::{BlockPos, Uuid, World};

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

    fn may(&self, action: Action, pos: BlockPos) -> bool {
        services::may(Some(self.player), action, self.world, pos).unwrap_or(false)
    }
}

impl Allowed for Protection {
    fn retain(&self, at: SectionPos, set: &mut BlockSet) {
        let allowed = set.iter().filter(|&block| {
            let at = at.block(block);
            let (x, y, z) = (at.x, at.y, at.z);
            let pos = BlockPos { x, y, z };
            self.may(Action::Break, pos) && self.may(Action::Place, pos)
        });
        *set = allowed.collect();
    }
}
