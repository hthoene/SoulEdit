//! Clicks of the shape `fuzzy`: they search for connected blocks in the world.

use std::sync::{Arc, OnceLock};

use souledit_core::common::pos::{BlockBox, BlockPos};
use souledit_core::common::shape::{Region, Selection};
use souledit_core::common::state::Direction;
use souledit_core::engine::{End, Urgency};
use souledit_core::op::{Flood, Steps, Through};
use soulkit::command::Kind;
use soulkit::message::{Message, Tone};

use super::change::shown;
use crate::blocks::BlockMask;
use crate::edit::{self, WORLD_EDGE, grouped};
use crate::global_mask::KeptOut;
use crate::limits::Limit;
use crate::session::Which;
use crate::{Answer, Call, Failure, NewEdit, Outcome, Tell};

/// Orders the search from a block. Its result replaces the selection or is added to it.
pub fn search(call: &Call<'_>, world: String, which: Which, at: BlockPos) -> Answer {
    let Some(heights) = call.host.heights(&world) else {
        return Err(Message::new("common.edit.world-gone").arg(world).into());
    };
    call.may_wait(call.sender)?;
    let context = call.context()?;
    let mask = call
        .session
        .with(|session| session.selections.fuzzy_mask.clone());
    let through = match &mask {
        Some(text) => {
            let plan = BlockMask.parse(text, call.host);
            let plan = plan.map_err(|fault| Failure::from(fault.what))?;
            Through::Matching(plan.into_mask(&context.states))
        }
        None => Through::SameKind(Arc::clone(&context.states)),
    };
    let most = call.limits().get(Limit::Volume);
    let flood = Flood {
        start: Arc::new(BlockBox::new(at, at)),
        within: Arc::new(BlockBox::new(
            BlockPos::new(-WORLD_EDGE, *heights.start(), -WORLD_EDGE),
            BlockPos::new(WORLD_EDGE - 1, *heights.end(), WORLD_EDGE - 1),
        )),
        through,
        steps: Steps::Sides(&Direction::ALL),
        limit: most,
        holds_others: false,
        shared: Arc::clone(&context.shared),
    };
    let counted = Arc::new(OnceLock::new());
    let (slot, id, count) = (
        Arc::clone(&call.session),
        world.clone(),
        Arc::clone(&counted),
    );
    let operation = flood.then(move |reached| {
        let blocks = reached.blocks?;
        // Set once: a flood ends once.
        let _ = count.set((blocks.volume(), reached.is_cut));
        slot.change(|session| {
            // The player may have chosen another shape in the meantime.
            if let Selection::Fuzzy(selection) = session.selections.of(&id) {
                match which {
                    Which::First => selection.replace(blocks),
                    Which::Second => selection.add(blocks),
                }
            }
        });
        None
    });
    let tell = Tell::new(move |summary| {
        if summary.end != End::Done {
            return edit::finished(summary, false, true);
        }
        let Some(&(blocks, is_cut)) = counted.get() else {
            let nothing = match mask {
                Some(mask) => Message::new("selection.fuzzy.no-match")
                    .arg(shown(at))
                    .arg(mask),
                None => Message::new("selection.fuzzy.nothing").arg(shown(at)),
            };
            let missing = edit::missing(summary);
            return [nothing.tone(Tone::Error)]
                .into_iter()
                .chain(missing)
                .collect();
        };
        let found = Message::new("selection.fuzzy.found")
            .arg(grouped(blocks))
            .arg(shown(at));
        let mut lines = vec![found];
        if is_cut {
            let cut = Message::new("selection.fuzzy.cut").arg(grouped(most));
            lines.push(cut.tone(Tone::Error));
        }
        lines.extend(edit::missing(summary));
        lines
    });
    Ok(Outcome::Edit(NewEdit {
        world,
        operation,
        limit: None,
        entities: None,
        generate: false,
        outside: false,
        urgency: Urgency::Bulk,
        is_quiet: false,
        drops: false,
        updates: None,
        recording: None,
        then: None,
        kept_out: KeptOut::default(),
        tell: Some(tell),
    }))
}
