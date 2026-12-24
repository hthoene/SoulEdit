//! `#pattern`: puts a pattern in the place of whatever is placed.

use std::sync::Arc;

use crate::common::biome::BiomeId;
use crate::common::pos::{BlockBox, ChunkPos};
use crate::common::section::SectionContent;
use crate::common::shared::{Failure, Shared};
use crate::common::state::StateId;
use crate::op::Reach;
use crate::parse::{MAX_DISTANCE, Named, ParseErrorKind};
use crate::pattern::{Pattern, elsewhere};
use crate::transform::{Changes, Transform, TransformPlan};
use crate::world::OldWorld;

pub const NAMED: Named<TransformPlan> = Named {
    names: &["#pattern"],
    usage: "[pattern][transform]",
    example: "#pattern[70%stone,30%dirt]",
    text: "transform.pattern",
    parse: |reader| {
        let start = reader.at();
        let context = reader.context();
        let pattern = reader.bracket(elsewhere)?.into_pattern(context);
        if pattern.reach().blocks > MAX_DISTANCE.unsigned_abs() {
            return Err(reader.error_since(start, ParseErrorKind::TooFar));
        }
        Ok(TransformPlan::one(Repainted {
            pattern,
            shared: Arc::clone(&context.shared),
        }))
    },
};

#[derive(Debug)]
struct Repainted {
    pattern: Box<dyn Pattern>,
    /// Tells whether a formula in the pattern has failed.
    shared: Arc<Shared>,
}

impl Transform for Repainted {
    fn target(&self, of: &BlockBox) -> BlockBox {
        *of
    }

    fn source(&self, of: &BlockBox) -> BlockBox {
        *of
    }

    fn farthest(&self, _: &BlockBox) -> u32 {
        0
    }

    fn reach(&self) -> Reach {
        self.pattern.reach()
    }

    fn failure(&self) -> Option<&Failure> {
        self.shared.failure()
    }

    fn gather(
        &self,
        at: ChunkPos,
        from: &Changes,
        old: &dyn OldWorld,
        new: &mut [SectionContent],
    ) {
        let mut buffer = SectionContent::keep(0);
        for new in new {
            let at = at.section(new.y);
            let Some(packed) = from.section(at) else {
                continue;
            };
            packed.unpack_into(&mut buffer);
            if let Some(biomes) = &buffer.biomes
                && biomes.as_uniform() != Some(BiomeId::KEEP)
            {
                new.biomes_mut().copy_from(biomes);
            }
            let set = buffer.blocks.blocks_where(|state| state != StateId::KEEP);
            if !set.is_empty() {
                self.pattern.fill(at, old, &set, new);
            }
        }
    }
}
