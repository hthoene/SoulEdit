//! Where a player may edit, as protection plugins say.

use souledit_core::common::pos::SectionPos;
use souledit_core::common::section::BlockSet;
use souledit_core::mask::Mask;
use souledit_core::op::Reach;
use souledit_core::world::OldWorld;
use soulshale_plugin::services::{self, Action, Contract};
use soulshale_plugin::{BlockPos, Uuid, World};

/// The blocks a player may break and place.
#[derive(Clone, Copy, Debug)]
pub struct Allowed {
    player: Uuid,
    world: World,
}

impl Allowed {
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

impl Mask for Allowed {
    fn reach(&self) -> Reach {
        Reach::NONE
    }

    fn retain(&self, at: SectionPos, _: &dyn OldWorld, set: &mut BlockSet) {
        let allowed = set.iter().filter(|&block| {
            let at = at.block(block);
            let (x, y, z) = (at.x, at.y, at.z);
            let pos = BlockPos { x, y, z };
            self.may(Action::Break, pos) && self.may(Action::Place, pos)
        });
        *set = allowed.collect();
    }
}
