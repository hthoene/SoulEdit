//! What `//paste` and the clipboard brush have in common.

use std::sync::Arc;

use souledit_core::clipboard::{Filter, HeldClipboard, Paste};
use souledit_core::common::context::Context;
use souledit_core::common::pos::BlockPos;
use souledit_core::common::state::{Fact, StateSet};
use souledit_core::mask::MaskPlan;
use souledit_core::op::Operation;

use crate::edit::Region;
use crate::{Call, Failure};

/// Which blocks of the clipboard are pasted.
#[derive(Debug)]
pub struct Parts {
    /// Whether air is.
    pub air: bool,
    /// Whether structure voids are.
    pub void: bool,
    /// Only those that match.
    pub mask: Option<MaskPlan>,
}

/// The operation that puts a clipboard into a world, its origin at a block, and where.
pub fn paste(
    call: &Call<'_>,
    held: &HeldClipboard,
    (at, world): (BlockPos, String),
    parts: Parts,
    context: &Context,
) -> Result<(Region, Operation), Failure> {
    let states = &context.states;
    let mut skipped = StateSet::new();
    if !parts.air {
        skipped.unite(states.with_fact(Fact::Air));
    }
    if !parts.void
        && let Some(void) = states.find("structure_void")
    {
        skipped.insert(states.block(void).default_state());
    }
    let filter = Filter {
        skipped,
        mask: parts.mask.map(|mask| mask.into_mask(states)),
    };
    let bounds = held.bounds_at(at);
    let region = call.region_of(world, Arc::new(bounds))?;
    let paste = Paste {
        tile: held.tile(states, filter),
        corner: bounds.min(),
        bounds: region.shape.bounds(),
        shared: Arc::clone(&context.shared),
    };
    Ok((region, Operation::Block(Box::new(paste))))
}
