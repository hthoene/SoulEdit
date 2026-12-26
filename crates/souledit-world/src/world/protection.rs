//! Where a player may edit, as protection plugins say.

use souledit_core::common::pos::{BlockBox, BlockPos, SectionPos};
use souledit_core::common::section::BlockSet;
use souledit_core::engine::Allowed;
use souledit_core::world::Entity;
use soulkit_server::sdk::services::{
    self, Action, AreaAction, AreaAnswer, Contract, DeniedBlocks, Subject, may_area, may_subject,
};
use soulkit_server::sdk::{self, Key, Uuid, World};

/// The blocks a player may break and place, or somebody who is no player.
#[derive(Clone, Copy, Debug)]
pub struct Protection {
    player: Option<Uuid>,
    world: World,
}

impl Protection {
    /// `None` if no plugin protects anything.
    pub fn of(player: Uuid, world: World) -> Option<Self> {
        let providers = services::providers(Contract::Protection);
        let is_free = providers.is_ok_and(|providers| providers.is_empty());
        let player = Some(player);
        (!is_free).then_some(Self { player, world })
    }

    /// Where something may be changed that no player does.
    pub const fn of_nobody(world: World) -> Self {
        Self {
            player: None,
            world,
        }
    }

    /// Whether every block of a box may be edited.
    pub fn allows(&self, within: &BlockBox) -> bool {
        let [min, max] = [within.min(), within.max()].map(on_server);
        self.may_edit(sdk::BlockBox { min, max }, None) == AreaAnswer::Allow
    }

    /// Whether a box may be edited; `denied` gets the blocks that may not.
    fn may_edit(&self, within: sdk::BlockBox, denied: Option<&mut DeniedBlocks>) -> AreaAnswer {
        may_area(self.player, AreaAction::Edit, self.world, within, denied)
            .unwrap_or(AreaAnswer::Deny)
    }
}

impl Allowed for Protection {
    /// Also single blocks are asked for as a box: only there plugins say what holds for editing
    /// tools and not for hands.
    fn retain(&self, at: SectionPos, set: &mut BlockSet) {
        let Some(within) = set.extent(at) else {
            return;
        };
        let [min, max] = [within.min(), within.max()].map(on_server);
        let within = sdk::BlockBox { min, max };
        let mut denied = DeniedBlocks::new();
        let mut answer = self.may_edit(within, None);
        if answer == AreaAnswer::Mixed {
            answer = self.may_edit(within, Some(&mut denied));
        }
        match answer {
            AreaAnswer::Allow => {}
            AreaAnswer::Deny => *set = BlockSet::EMPTY,
            AreaAnswer::Mixed => {
                let is_allowed = |&block: &_| !denied.contains(on_server(at.block(block)));
                *set = set.iter().filter(is_allowed).collect();
            }
        }
    }

    /// Plugins also protect single entities this way, wherever they stand.
    fn may_remove(&self, entity: &Entity) -> bool {
        let hurt = Action::Damage(Uuid::from_u128(entity.uuid));
        // Without its type it counts as an animal.
        let kind = entity.kind().and_then(|kind| Key::of(&kind).ok());
        let what = Subject::new().entity_type(kind.unwrap_or(Key::NONE));
        let at = on_server(entity.block());
        may_subject(self.player, hurt, what, self.world, at).unwrap_or(false)
    }
}

const fn on_server(BlockPos { x, y, z }: BlockPos) -> sdk::BlockPos {
    sdk::BlockPos { x, y, z }
}
