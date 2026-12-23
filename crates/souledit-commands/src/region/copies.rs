//! What `//move`, `//stack` and `//revolve` have in common.

use std::sync::Arc;

use souledit_core::clipboard::{Clipboard, Copies, Copy, HeldClipboard, Missing};
use souledit_core::common::pos::{BlockBox, BlockPos};
use souledit_core::common::state::{Fact, StateSet, Turn};
use souledit_core::mask::MaskPlan;
use souledit_core::pattern::Pattern;
use soulkit::command::kind::Whole;
use soulkit::message::{Message, Tone};

use crate::clipboard::{air, not_yet};
use crate::edit::{self, Region};
use crate::session::explain_selection;
use crate::{Answer, Call, Failure, Outcome, Tell};

/// How often something is repeated; more never fits into the world.
pub const COUNT: Whole<u32> = Whole(1, 60_000_000);

/// Where the copies are.
#[derive(Debug)]
pub enum Way {
    /// One after another.
    Steps {
        /// The way from one copy to the next, the first one counting from the region.
        step: [i64; 3],
        /// The number of copies.
        count: u32,
    },
    /// Around a block.
    Around {
        /// The block.
        axis: BlockPos,
        /// How each copy is turned.
        turns: Vec<Turn>,
    },
}

/// What to put where.
#[derive(Debug)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent flags of a command"
)]
pub struct Order {
    /// Where the copies are.
    pub way: Way,
    /// What takes the place of the region, for a move.
    pub left: Option<Box<dyn Pattern>>,
    /// Blocks that do not match stay and count as air in the copies.
    pub mask: Option<MaskPlan>,
    /// Whether air replaces blocks.
    pub air: bool,
    /// Whether the selection goes along to the last copy, if they are one after another.
    pub select: bool,
    /// Whether `-e` was typed.
    pub entities: bool,
    /// Whether `-b` was typed.
    pub biomes: bool,
}

/// Puts copies of a region into the world, as it was before.
pub fn put(call: &Call<'_>, region: Region, order: Order) -> Answer {
    let from = region.shape.bounds();
    let count = match &order.way {
        Way::Steps { count, .. } => u64::from(*count),
        Way::Around { turns, .. } => turns.len() as u64,
    };
    let blocks = match &order.way {
        Way::Steps { .. } => Clipboard::new(from, from.min()),
        Way::Around { axis, .. } => Clipboard::new(from, *axis),
    };
    let blocks = Arc::new(blocks);
    // The box around all copies, and how far the last one is away.
    let (around, whole) = match &order.way {
        Way::Steps { step, count } => {
            let (first, last) = (way(*step, 1)?, way(*step, *count)?);
            (moved(&from, first)?.union(&moved(&from, last)?), last)
        }
        Way::Around { axis, turns } => {
            let held = HeldClipboard::new(Arc::clone(&blocks));
            let copies = turns.iter().map(|&turn| held.turned(turn).bounds_at(*axis));
            let around = copies.reduce(|all, copy| all.union(&copy));
            (around.unwrap_or(from), [0; 3])
        }
    };
    call.check_volume(from.volume().saturating_mul(count))?;
    let target = call.inside(region.world.clone(), Arc::new(around))?;
    let bounds = target.shape.bounds();
    let context = call.context()?;
    let states = &context.states;
    let air = air(states)?;
    let skipped = if order.air {
        StateSet::new()
    } else {
        states.with_fact(Fact::Air).clone()
    };

    call.may_wait(call.sender)?;
    if order.select {
        let shifted = call
            .session
            .change(|session| session.selections.of(&region.world).shift(whole));
        shifted.map_err(explain_selection)?;
    }
    call.state.make_room_for_clipboard();
    let is_move = order.left.is_some();
    let source = Arc::clone(&blocks);
    let tables = (states, Arc::clone(&context.shared));
    let copies = match &order.way {
        Way::Steps { step, count } => {
            let steps = (way(*step, 1)?, *count);
            Copies::new(source, steps, bounds, skipped, tables)
        }
        Way::Around { turns, .. } => Copies::turned(source, turns, bounds, skipped, tables),
    };
    let copy = Copy {
        clipboard: Arc::clone(&blocks),
        shape: Arc::clone(&region.shape),
        mask: order.mask.map(|mask| mask.into_mask(states)),
        air,
        cut: order.left,
        copies: Some(copies),
        memory: Arc::clone(&call.state.clipboards),
        spare: 0,
        max_block_entities: u64::MAX,
        shared: Arc::clone(&context.shared),
    };
    let changed = Region {
        world: region.world,
        shape: Arc::new(if is_move { from.union(&bounds) } else { bounds }),
        outside: region.outside || target.outside,
    };
    let mut edit = call.new_edit(changed, copy.into_operation());
    let (outside, is_recorded) = (edit.outside, edit.recording.is_some());
    edit.tell = Some(Tell::new(move |summary| {
        let mut lines = if matches!(blocks.content(), Err(Missing::MemoryFull)) {
            vec![Message::new("region.memory-full").tone(Tone::Error)]
        } else {
            edit::finished(summary, outside, is_recorded)
        };
        lines.extend(not_yet(order.entities, order.biomes));
        lines
    }));
    Ok(Outcome::Edit(edit))
}

/// The way to a copy.
fn way(step: [i64; 3], number: u32) -> Result<[i32; 3], Failure> {
    let mut way = [0; 3];
    for (way, step) in way.iter_mut().zip(step) {
        let long = step.saturating_mul(number.into());
        *way = i32::try_from(long).map_err(|_| too_far())?;
    }
    Ok(way)
}

fn moved(area: &BlockBox, by: [i32; 3]) -> Result<BlockBox, Failure> {
    let moved = |at: BlockPos| {
        let x = at.x.checked_add(by[0])?;
        let y = at.y.checked_add(by[1])?;
        Some(BlockPos::new(x, y, at.z.checked_add(by[2])?))
    };
    let corners = moved(area.min()).zip(moved(area.max()));
    let (min, max) = corners.ok_or_else(too_far)?;
    Ok(BlockBox::new(min, max))
}

fn too_far() -> Failure {
    Message::new("common.edit.too-far").into()
}
