//! `//paste`: puts the clipboard into the world.

use souledit_core::common::pos::BlockBox;
use souledit_core::common::shape::Selection;
use souledit_core::engine::End;
use souledit_core::mask::MaskPlan;
use soulkit::arguments;
use soulkit::command::{Setting, Switch};
use soulkit::message::Message;

use super::pasting::{Parts, finished, missing, paste};
use super::held;
use crate::blocks::BlockMask;
use crate::limits::Limit;
use crate::selection::shown;
use crate::{Call, Command, Outcome, SoulEdit, Tell};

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

pub const COMMAND: Command = Command::with(&["/paste"], "souledit.clipboard.paste", |given, call| {
        let input = Input::read(given)?;
        let held = held(call)?;
        let world = call.world()?;
        let at = if input.at_origin {
            held.clipboard.origin()
        } else {
            call.placement(&world)?
        };
        let bounds = held.bounds_at(at);
        if input.only_select {
            return Ok(Outcome::reply(select(call, &world, bounds)));
        }
        call.may_wait(call.sender)?;
        let parts = Parts {
            air: !input.no_air,
            void: input.void,
            biomes: input.biomes,
            entities: input.entities,
            mask: input.mask,
        };
        let place = (at, world.clone());
        let (region, operation, entities) = paste(call, &held, place, parts, call.context()?)?;
        let mut edit = call.new_edit(region, operation)?;
        edit.entities = entities;
        let most = call.limits().get(Limit::Entities);
        let selected = input.select.then(|| select(call, &world, bounds));
        let (outside, is_recorded) = (edit.outside, edit.recording.is_some());
        edit.tell = Some(Tell::new(move |summary| {
            let mut lines = finished(&held, summary, outside, is_recorded);
            lines.extend(selected);
            if summary.end == End::Done {
                lines.extend(missing(&held, (input.entities, most), input.biomes));
            }
            lines
        }));
        Ok(Outcome::Edit(edit))
    })
.text("clipboard.paste")
.takes(Input::PARAMS);

/// Selects the box a paste covers.
fn select(call: &Call<'_>, world: &str, bounds: BlockBox) -> Message {
    call.session.change(|session| {
        *session.selections.of(world) = Selection::Cuboid(bounds.into());
    });
    Message::new("clipboard.paste.selected")
        .arg(shown(bounds.min()))
        .arg(shown(bounds.max()))
}
