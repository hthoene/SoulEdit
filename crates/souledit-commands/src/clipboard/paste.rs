//! `//paste`: puts the clipboard into the world.

use souledit_core::common::pos::BlockBox;
use souledit_core::common::shape::Selection;
use souledit_core::engine::End;
use souledit_core::mask::MaskPlan;

use super::pasting::{Parts, paste};
use super::{held, not_yet};
use crate::blocks::BlockMask;
use crate::common::args::{Setting, Switch, arguments};
use crate::common::message::{Message, Tone};
use crate::selection::shown;
use crate::{Call, Command, Outcome, SenderKind, Tell, edit};

arguments! {
    #[allow(clippy::struct_excessive_bools, reason = "independent flags of a command")]
    struct Input {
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

pub const COMMAND: Command = Command {
    group: None,
    names: &["/paste"],
    familiar: &[],
    permission: "souledit.clipboard.paste",
    sender: SenderKind::Any,
    text: "clipboard.paste",
    params: Input::PARAMS,
    run: |given, call| {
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
            mask: input.mask,
        };
        let place = (at, world.clone());
        let (region, operation) = paste(call, &held, place, parts, call.context()?)?;
        let mut edit = call.new_edit(region, operation);
        let selected = input.select.then(|| select(call, &world, bounds));
        let (outside, is_recorded) = (edit.outside, edit.recording.is_some());
        edit.tell = Some(Tell::new(move |summary| {
            let is_empty = held.clipboard.content().is_err();
            let mut lines = if is_empty && summary.end == End::Done {
                vec![Message::new("clipboard.unfinished").tone(Tone::Error)]
            } else {
                edit::finished(summary, outside, is_recorded)
            };
            lines.extend(selected);
            lines.extend(not_yet(input.entities, input.biomes));
            lines
        }));
        Ok(Outcome::Edit(edit))
    },
};

/// Selects the box a paste covers.
fn select(call: &Call<'_>, world: &str, bounds: BlockBox) -> Message {
    call.session.change(|session| {
        *session.selections.of(world) = Selection::Cuboid(bounds.into());
    });
    Message::new("clipboard.paste.selected")
        .arg(shown(bounds.min()))
        .arg(shown(bounds.max()))
}
