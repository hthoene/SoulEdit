//! `//replace`: puts a pattern on the blocks of the region that match a mask.

use std::sync::Arc;

use souledit_core::mask::MaskPlan;
use souledit_core::op::{Fill, Operation};
use souledit_core::pattern::Pattern;

use crate::common::args::{Ignored, Or, Required, arguments};
use crate::blocks::{BlockMask, BlockPattern};
use crate::{Command, SenderKind};

arguments! {
    struct Input {
        mask: MaskPlan = Or(BlockMask, "#existing"),
        pattern: Box<dyn Pattern> = Required(BlockPattern),
        _force: () = Ignored('f'),
    }
}

pub const COMMAND: Command = Command {
    group: None,
    names: &["/replace", "/re", "/rep"],
    familiar: &[],
    permission: "souledit.region.replace",
    sender: SenderKind::Any,
    text: "region.replace",
    params: Input::PARAMS,
    run: |given, call| {
        let region = call.region()?;
        let input = Input::read(given)?;
        let context = call.context()?;
        let fill = Fill {
            shape: region.shape.clone(),
            mask: Some(input.mask.into_mask(&context.states)),
            pattern: input.pattern,
            shared: Arc::clone(&context.shared),
        };
        call.edit(region, Operation::Block(Box::new(fill)))
    },
};
