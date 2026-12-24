//! What `//move`, `//stack` and `//revolve` have in common.

use std::sync::Arc;

use souledit_core::clipboard::{Clipboard, Copies, Copy, HeldClipboard};
use souledit_core::common::pos::{BlockBox, BlockPos};
use souledit_core::common::slant::Pose;
use souledit_core::common::state::{Fact, StateSet};
use souledit_core::mask::MaskPlan;
use souledit_core::pattern::Pattern;
use soulkit::command::kind::Whole;
use soulkit::message::{Message, Tone};

use crate::clipboard::{air, refused};
use crate::edit::{self, Region, grouped};
use crate::limits::Limit;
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
        poses: Vec<Pose>,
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
    /// Whether entities go along.
    pub entities: bool,
    /// Whether biomes go along.
    pub biomes: bool,
}

/// Puts copies of a region into the world, as it was before.
pub fn put(call: &Call<'_>, region: Region, order: Order) -> Answer {
    let limits = call.limits();
    let from = region.shape.bounds();
    let blocks = match &order.way {
        Way::Steps { .. } => Clipboard::new(from, from.min()),
        Way::Around { axis, .. } => Clipboard::new(from, *axis),
    };
    let blocks = Arc::new(blocks);
    // The box around all copies, the blocks of their own boxes, and how far the last one is away.
    let (around, volume, whole) = match &order.way {
        Way::Steps { step, count } => {
            let (first, last) = (way(*step, 1)?, way(*step, *count)?);
            let around = moved(&from, first)?.union(&moved(&from, last)?);
            let volume = from.volume().saturating_mul((*count).into());
            (around, volume, last)
        }
        Way::Around { axis, poses } => {
            let held = HeldClipboard::new(Arc::clone(&blocks));
            let copies = poses.iter().map(|&pose| held.turned(pose).bounds_at(*axis));
            let volume = copies.clone().map(|copy| copy.volume());
            let volume = volume.fold(0, u64::saturating_add);
            let around = copies.reduce(|all, copy| all.union(&copy));
            (around.unwrap_or(from), volume, [0; 3])
        }
    };
    call.check_volume(volume)?;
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
    let is_move = order.left.is_some();
    let source = Arc::clone(&blocks);
    // Two edits never give the same ids.
    let seed = context.random().at(from.min());
    let tables = (states, Arc::clone(&context.shared), seed);
    let what = (skipped, order.biomes);
    let copies = match &order.way {
        Way::Steps { step, count } => {
            let steps = (way(*step, 1)?, *count);
            Copies::new(source, steps, bounds, what, tables)
        }
        Way::Around { poses, .. } => Copies::turned(source, poses, bounds, what, tables),
    };
    let copy = Copy {
        clipboard: Arc::clone(&blocks),
        shape: Arc::clone(&region.shape),
        mask: order.mask.map(|mask| mask.into_mask(states)),
        air,
        cut: order.left,
        copies: Some(copies),
        biomes: order.biomes,
        entities: order.entities.then(|| limits.get(Limit::Entities)),
        room: call.state.room_for_copies(),
        max_block_entities: u64::MAX,
        shared: Arc::clone(&context.shared),
    };
    let changed = Region {
        world: region.world,
        shape: Arc::new(if is_move { from.union(&bounds) } else { bounds }),
        outside: region.outside || target.outside,
    };
    let (operation, entities) = copy.into_operation();
    let mut edit = call.new_edit(changed, operation)?;
    if order.select {
        let shifted = call
            .session
            .change(|session| session.selections.of(&edit.world).shift(whole));
        shifted.map_err(explain_selection)?;
    }
    edit.entities = entities;
    let (outside, is_recorded) = (edit.outside, edit.recording.is_some());
    edit.tell = Some(Tell::new(move |summary| {
        let why = blocks.content().err();
        if let Some(why) = why.and_then(|missing| refused(missing, &limits)) {
            return vec![Message::new("region.refused").arg(why).tone(Tone::Error)];
        }
        let mut lines = edit::finished(summary, outside, is_recorded);
        // A move takes each one away and adds it again.
        let count = summary.entities / if is_move { 2 } else { 1 };
        if count > 0 {
            let text = if is_move {
                "region.moved-entities"
            } else {
                "region.copied-entities"
            };
            lines.push(Message::new(text).arg(grouped(count)));
        }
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
