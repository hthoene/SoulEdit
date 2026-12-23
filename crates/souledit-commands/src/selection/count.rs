//! `//count`: counts the blocks that match a mask.

use souledit_core::mask::MaskPlan;
use souledit_core::op::Count;
use soulkit::arguments;
use soulkit::command::Required;
use soulkit::message::Message;

use super::reading::{order, percent, survey};
use crate::blocks::BlockMask;
use crate::edit::grouped;
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        mask: MaskPlan = Required(BlockMask),
    }
}

pub const COMMAND: Command = Command::with(&["/count"], "souledit.selection.count", |given, call| {
        let mask = Input::read(given)?.mask;
        let region = call.region()?;
        let survey = survey(call, &region, Some(mask), Count::default())?;
        order(
            call,
            region,
            |put| survey.then(move |matching, all| put((matching.0, all))),
            |&(matching, all)| {
                let done = Message::new("selection.count.done").arg(grouped(matching));
                vec![done.arg(grouped(all)).arg(percent(matching, all))]
            },
        )
    })
.text("selection.count")
.takes(Input::PARAMS);
