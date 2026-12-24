//! What `//paste` and the clipboard brush have in common.

use std::sync::Arc;

use souledit_core::clipboard::{Content, Filter, HeldClipboard, Paste, PastedEntities};
use souledit_core::common::context::Context;
use souledit_core::common::pos::BlockPos;
use souledit_core::common::state::{Fact, StateSet};
use souledit_core::engine::{End, Summary};
use souledit_core::mask::MaskPlan;
use souledit_core::op::{EntityOperation, Operation};
use soulkit::message::{Message, Tone};

use crate::edit::{self, Region, grouped};
use crate::limits::Limit;
use crate::{Call, Failure};

/// What of the clipboard is pasted.
#[derive(Debug)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent flags of a command"
)]
pub struct Parts {
    /// Whether air is.
    pub air: bool,
    /// Whether structure voids are.
    pub void: bool,
    /// Only those that match.
    pub mask: Option<MaskPlan>,
    /// Whether biomes come along, those of the blocks that are left out too.
    pub biomes: bool,
    /// Whether entities come along.
    pub entities: bool,
}

/// Where something is pasted, and what does it to blocks and to entities.
pub type Pasted = (Region, Operation, Option<Box<dyn EntityOperation>>);

/// What is told about an edit that takes its blocks from a clipboard.
pub fn finished(
    held: &HeldClipboard,
    summary: &Summary,
    outside: bool,
    is_recorded: bool,
) -> Vec<Message> {
    if held.clipboard.content().is_err() && summary.end == End::Done {
        return vec![Message::new("clipboard.unfinished").tone(Tone::Error)];
    }
    let mut lines = edit::finished(summary, outside, is_recorded);
    if summary.entities > 0 {
        lines.push(Message::new("clipboard.pasted-entities").arg(grouped(summary.entities)));
    }
    lines
}

/// What was meant to be pasted, but is not in the clipboard or is too much. Entities come with their
/// limit.
pub fn missing(
    held: &HeldClipboard,
    (entities, most): (bool, u64),
    biomes: bool,
) -> impl Iterator<Item = Message> {
    let content = held.clipboard.content().ok();
    let count = content.filter(|_| entities).map(Content::entity_count);
    let entities = match count {
        Some(0) => Some(Message::new("clipboard.no-entities")),
        Some(count) if count > most => Some(too_many(count, most)),
        _ => None,
    };
    let has_none = content.is_some_and(|content| biomes && !content.has_biomes());
    let biomes = has_none.then(|| Message::new("clipboard.no-biomes"));
    let lines = entities.into_iter().chain(biomes);
    lines.map(|line| line.tone(Tone::Error))
}

/// The clipboard has more entities than an edit may create.
pub fn too_many(count: u64, most: u64) -> Message {
    let what = Message::new("clipboard.many-entities");
    what.arg(grouped(count)).arg(grouped(most))
}

/// What puts a clipboard into a world, its origin at a block, and where.
pub fn paste(
    call: &Call<'_>,
    held: &HeldClipboard,
    (at, world): (BlockPos, String),
    parts: Parts,
    context: &Context,
) -> Result<Pasted, Failure> {
    let region = call.region_of(world, Arc::new(held.bounds_at(at)))?;
    let most = call.limits().get(Limit::Entities);
    let (operation, entities) = paste_into(&region, held, at, (parts, most), context);
    Ok((region, operation, entities))
}

/// What puts a clipboard into a part of a world, its origin at a block, with at most so many
/// entities.
pub fn paste_into(
    region: &Region,
    held: &HeldClipboard,
    at: BlockPos,
    (parts, most): (Parts, u64),
    context: &Context,
) -> (Operation, Option<Box<dyn EntityOperation>>) {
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
        biomes: parts.biomes,
    };
    let paste = Paste {
        tile: held.tile(states, filter),
        corner: held.bounds_at(at).min(),
        bounds: region.shape.bounds(),
        biomes: parts.biomes,
        shared: Arc::clone(&context.shared),
    };
    let entities = parts.entities.then(|| PastedEntities {
        held: held.clone(),
        at,
        bounds: region.shape.bounds(),
        most,
        seed: context.random().at(at),
    });
    let entities = entities.map(|entities| Box::new(entities) as _);
    (Operation::Block(Box::new(paste)), entities)
}
