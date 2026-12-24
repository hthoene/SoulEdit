//! `//paste`: puts the clipboard into the world.

use souledit_core::clipboard::HeldClipboard;
use souledit_core::common::pos::{BlockBox, BlockPos};
use souledit_core::common::shape::Selection;
use souledit_core::engine::End;
use souledit_core::mask::MaskPlan;
use soulkit::arguments;
use soulkit::command::{Setting, Switch};
use soulkit::message::Message;

use super::pasting::{Parts, missing, paste};
use super::picking::Picked;
use crate::blocks::BlockMask;
use crate::limits::Limit;
use crate::selection::shown;
use crate::{Answer, Call, Command, Outcome, SoulEdit, Tell};

arguments! {
    #[allow(clippy::struct_excessive_bools, reason = "independent flags of a command")]
    struct Input for SoulEdit {
        no_air: bool = Switch('a'),
        entities: bool = Switch('e'),
        biomes: bool = Switch('b'),
        only_select: bool = Switch('n'),
        at_origin: bool = Switch('o'),
        select: bool = Switch('s'),
        void: bool = Switch('v'),
        mask: Option<MaskPlan> = Setting('m', BlockMask),
    }
}

/// How to paste.
#[allow(clippy::struct_excessive_bools, reason = "independent flags of a command")]
pub(super) struct Order {
    pub parts: Parts,
    /// Where the blocks were copied, not where the player stands.
    pub at_origin: bool,
    /// Whether the box is selected.
    pub select: bool,
    /// Whether nothing else is done.
    pub only_select: bool,
    /// Whether it ignores what has turned and mirrored the clipboard.
    pub as_copied: bool,
}

pub const COMMAND: Command = Command::with(&["/paste"], "souledit.clipboard.paste", |given, call| {
        let input = Input::read(given)?;
        run(call, Order {
            parts: Parts {
                air: !input.no_air,
                void: input.void,
                biomes: input.biomes,
                entities: input.entities,
                mask: input.mask,
            },
            at_origin: input.at_origin,
            select: input.select,
            only_select: input.only_select,
            as_copied: false,
        })
    })
.text("clipboard.paste")
.takes(Input::PARAMS);

/// Pastes the clipboard, or one of several.
pub(super) fn run(call: &Call<'_>, order: Order) -> Answer {
    let all = call.session.with(|session| session.clipboards().cloned());
    let all = all.ok_or_else(|| Message::new("clipboard.empty"))?;
    let context = call.context()?;
    // Each command has a seed of its own.
    let seed = (context.random(), BlockPos::new(0, 0, 0));
    let mut picked = Picked::new(call, &all, seed)?;
    if order.as_copied {
        picked.held = HeldClipboard::new(picked.held.clipboard);
    }
    let world = call.world()?;
    let at = if order.at_origin {
        picked.held.clipboard.origin()
    } else {
        call.placement(&world)?
    };
    let bounds = picked.held.bounds_at(at);
    if order.only_select {
        let mut lines = vec![select(call, &world, bounds)];
        lines.extend(picked.named());
        return Ok(Outcome::Reply(lines));
    }
    call.may_wait(call.sender)?;
    let parts = order.parts;
    let (entities, biomes) = (parts.entities, parts.biomes);
    let place = (at, world.clone());
    let (region, operation, pasted) = paste(call, &picked.held, place, parts, context)?;
    let mut edit = call.new_edit(region, picked.once_read(operation))?;
    edit.entities = pasted;
    let most = call.limits().get(Limit::Entities);
    let selected = order.select.then(|| select(call, &world, bounds));
    let (outside, is_recorded) = (edit.outside, edit.recording.is_some());
    edit.tell = Some(Tell::new(move |summary| {
        let mut lines = picked.finished(summary, outside, is_recorded);
        lines.extend(selected);
        if summary.end == End::Done {
            lines.extend(missing(&picked.held, (entities, most), biomes));
        }
        lines
    }));
    Ok(Outcome::Edit(edit))
}

/// Selects the box a paste covers.
fn select(call: &Call<'_>, world: &str, bounds: BlockBox) -> Message {
    call.session.change(|session| {
        *session.selections.of(world) = Selection::Cuboid(bounds.into());
    });
    Message::new("clipboard.paste.selected")
        .arg(shown(bounds.min()))
        .arg(shown(bounds.max()))
}
