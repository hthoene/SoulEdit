//! How trees grow, as the server's data packs say.

use souledit_core::common::pos::BlockPos;
use souledit_core::common::state::StateId;
use souledit_core::op::{TreePlanner, TreeSite};
use soulkit_server::sdk::abi::BlockPos as Pos;
use soulkit_server::sdk::{ErrorCode, Feature};

/// Plans trees with the server's own generator, without touching a world.
#[derive(Clone, Copy, Debug)]
pub struct Trees;

impl TreePlanner for Trees {
    fn plan(&self, site: &TreeSite<'_>) -> Option<Vec<(BlockPos, StateId)>> {
        let pos = |at: BlockPos| Pos {
            x: at.x,
            y: at.y,
            z: at.z,
        };
        let tree = Feature::new(site.kind).seed(site.seed.cast_signed());
        match tree.plan(pos(site.at), pos(site.min), site.states) {
            Ok(blocks) => {
                let numbered = blocks.into_iter().filter_map(|(at, state)| {
                    Some((BlockPos::new(at.x, at.y, at.z), StateId::new(state.0)?))
                });
                Some(numbered.collect())
            }
            Err(error) if error.code() == ErrorCode::NotFound => None,
            // One that fails does not grow; the others do.
            Err(_) => Some(Vec::new()),
        }
    }
}
