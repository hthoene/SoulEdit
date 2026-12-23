//! `//cut`: puts the region into the clipboard and something else in its place.

use souledit_core::mask::MaskPlan;
use souledit_core::pattern::Pattern;

use super::copying::{self, Order};
use crate::blocks::{BlockMask, BlockPattern};
use crate::common::args::{Or, Setting, Switch, arguments};
use crate::{Command, SenderKind};

arguments! {
    struct Input {
        pattern: Box<dyn Pattern> = Or(BlockPattern, "air"),
        entities: bool = Switch('e'),
        biomes: bool = Switch('b'),
        mask: Option<MaskPlan> = Setting('m', BlockMask),
    }
}

pub const COMMAND: Command = Command {
    group: None,
    names: &["/cut"],
    familiar: &[],
    permission: "souledit.clipboard.cut",
    sender: SenderKind::Any,
    text: "clipboard.cut",
    params: Input::PARAMS,
    run: |given, call| {
        let region = call.region()?;
        let input = Input::read(given)?;
        let order = Order {
            mask: input.mask,
            cut: Some(input.pattern),
            entities: input.entities,
            biomes: input.biomes,
        };
        copying::copy(call, region, order)
    },
};
