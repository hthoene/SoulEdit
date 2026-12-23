//! `//trim`: shrinks a box to what is built in it.

use std::sync::Arc;

use souledit_core::common::shape::{ExtendSelection, Selection};
use souledit_core::mask::MaskPlan;
use souledit_core::op::Extent;
use soulkit::arguments;
use soulkit::command::Or;
use soulkit::message::{Message, Tone};

use super::reading::{order, survey};
use crate::blocks::BlockMask;
use crate::edit::grouped;
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        mask: MaskPlan = Or(BlockMask, "#existing"),
    }
}

pub const COMMAND: Command = Command::with(&["/trim"], "souledit.selection.trim", |given, call| {
        let mask = Input::read(given)?.mask;
        let world = call.world()?;
        let before = call.session.with(|session| session.selections.get(&world).cloned());
        let before = before.ok_or_else(|| Message::new("common.selection.none"))?;
        if !matches!(before, Selection::Cuboid(_) | Selection::Extend(_)) {
            return Err(Message::new("selection.trim.only-boxes").into());
        }
        let region = call.region()?;
        let survey = survey(call, &region, Some(mask), Extent::default())?;
        let slot = Arc::clone(&call.session);
        order(
            call,
            region,
            |put| survey.then(move |extent, _| put(extent.0)),
            move |&found| {
                let Some(area) = found else {
                    return vec![Message::new("selection.trim.no-match").tone(Tone::Error)];
                };
                let is_trimmed = slot.change(|session| {
                    if session.selections.get(&world) != Some(&before) {
                        return false;
                    }
                    *session.selections.of(&world) = match before {
                        Selection::Extend(_) => Selection::Extend(ExtendSelection(Some(area))),
                        _ => Selection::Cuboid(area.into()),
                    };
                    true
                });
                if !is_trimmed {
                    return vec![Message::new("selection.trim.changed").tone(Tone::Error)];
                }
                let volume = Message::new("selection.volume").arg(grouped(area.volume()));
                vec![Message::join([Message::new("selection.trim.done"), volume])]
            },
        )
    })
.text("selection.trim")
.takes(Input::PARAMS);
