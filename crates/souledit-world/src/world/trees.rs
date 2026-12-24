//! How trees grow, as the server's data packs say.

use souledit_core::common::pos::BlockPos;
use souledit_core::common::state::StateId;
use souledit_core::op::{TreePlanner, TreeSite};
use soulkit_server::sdk::abi::worlds::{FeatureBlock, FeatureSpec, feature_flag};
use soulkit_server::sdk::abi::{BlockPos as Pos, Str};
use soulkit_server::sdk::{ErrorCode, raw, record_size};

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
        let spec = FeatureSpec {
            size: record_size::<FeatureSpec>(),
            feature: Str::new(site.kind),
            origin: pos(site.at),
            flags: feature_flag::SEEDED | feature_flag::CAPTURE,
            seed: site.seed.cast_signed(),
        };
        let mut blocks = Vec::new();
        let mut add = |block: &FeatureBlock| {
            if let Some(state) = StateId::new(block.state) {
                blocks.push((BlockPos::new(block.pos.x, block.pos.y, block.pos.z), state));
            }
        };
        #[allow(
            unsafe_code,
            reason = "the safe `Feature::plan` asks without `CAPTURE`, which the server refuses"
        )]
        let planned =
            // SAFETY: the text in the record is borrowed for the call.
            unsafe { raw::worlds::plan_feature(&spec, pos(site.min), site.states, &mut add) };
        match planned {
            Ok(()) => Some(blocks),
            Err(error) if error.code() == ErrorCode::NotFound => None,
            // One that fails does not grow; the others do.
            Err(_) => Some(Vec::new()),
        }
    }
}
