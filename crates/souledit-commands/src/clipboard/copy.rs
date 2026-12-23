//! `//copy`: puts the region into the clipboard.

use souledit_core::mask::MaskPlan;

use super::copying::{self, Order};
use crate::blocks::BlockMask;
use crate::common::args::{Setting, Switch, arguments};
use crate::{Command, SenderKind};

arguments! {
    struct Input {
        entities: bool = Switch('e'),
        biomes: bool = Switch('b'),
        mask: Option<MaskPlan> = Setting('m', BlockMask),
    }
}

pub const COMMAND: Command = Command {
    group: None,
    names: &["/copy"],
    familiar: &[],
    permission: "souledit.clipboard.copy",
    sender: SenderKind::Any,
    text: "clipboard.copy",
    params: Input::PARAMS,
    run: |given, call| {
        let region = call.region()?;
        let input = Input::read(given)?;
        let order = Order {
            mask: input.mask,
            cut: None,
            entities: input.entities,
            biomes: input.biomes,
        };
        copying::copy(call, region, order)
    },
};
