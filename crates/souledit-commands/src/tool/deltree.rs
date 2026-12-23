//! `/tool deltree`: removes trees that float in the air.

use std::sync::{Arc, OnceLock};

use souledit_core::common::pos::BlockBox;
use souledit_core::common::shape::Shape;
use souledit_core::common::state::{Fact, StateSet, StateTable};
use souledit_core::engine::Urgency;
use souledit_core::mask::MaskPlan;
use souledit_core::op::{Detached, Fill, Flood, Operation, Steps, Through};
use souledit_core::pattern::Single;
use soulkit::message::{Message, Tone};

use super::{Tool, Use, binds, edit};
use crate::blocks::states_of;
use crate::clipboard::air;
use crate::trees::tagged;
use crate::{Outcome, Tell};

/// The most blocks of a tree.
const MOST: u64 = 10_000;
/// How far they are looked for on each side.
const REACH: u32 = 64;

/// What trees and huge mushrooms are made of.
fn parts(table: &StateTable) -> StateSet {
    let mushrooms = ["red_mushroom_block", "brown_mushroom_block", "mushroom_stem"];
    let mut parts = states_of(table, &mushrooms);
    parts.unite(&tagged(table, "logs"));
    parts.unite(&tagged(table, "leaves"));
    parts
}

pub const TOOL: Tool = Tool::new(
    binds(
        &["deltree"],
        "souledit.tool.deltree",
        "tool.deltree",
        &[],
    )
    .familiar(&["deltree"]),
    |_, _| Ok(()),
)
.right(Use::Near(|_, call, clicked| {
    let states = &clicked.context.states;
    let parts = parts(states);
    if !parts.contains(clicked.state) {
        return Err(Message::new("tool.deltree.no-tree").into());
    }
    let mut holds = states.with_fact(Fact::Solid).clone();
    holds.subtract(&parts);
    let start = BlockBox::new(clicked.at, clicked.at);
    let region = call.inside(clicked.world.clone(), Arc::new(start.grown(REACH)))?;
    let shared = Arc::clone(&clicked.context.shared);
    let pattern = Single(air(states)?);
    let flood = Flood {
        start: Arc::new(start),
        within: Arc::clone(&region.shape),
        through: Through::Matching(MaskPlan::states(parts).into_mask(states)),
        steps: Steps::Around,
        limit: MOST,
        holds_others: true,
        shared: Arc::clone(&shared),
    };
    // Why the tree stays, if it does.
    let why = Arc::new(OnceLock::new());
    let found = Arc::clone(&why);
    let operation = flood.then(move |reached| {
        if reached.is_cut {
            let _ = found.set("tool.deltree.too-large");
            return None;
        }
        let blocks: Arc<dyn Shape> = Arc::new(reached.blocks?);
        let fill = Fill {
            shape: Arc::clone(&blocks),
            mask: None,
            pattern: Box::new(pattern),
            shared,
        };
        let fill = Operation::Block(Box::new(fill));
        Some(Detached::then(blocks, holds, fill, move || {
            let _ = found.set("tool.deltree.held");
        }))
    });
    let mut outcome = edit(call, region, operation);
    if let Outcome::Edit(edit) = &mut outcome {
        // The box around it is large, the tree is not.
        edit.urgency = Urgency::Interactive;
        edit.tell = Some(Tell::new(move |_| {
            let why = why.get().map(|why| Message::new(*why).tone(Tone::Error));
            why.into_iter().collect()
        }));
    }
    Ok(outcome)
}));
