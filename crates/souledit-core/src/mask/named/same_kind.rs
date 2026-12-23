//! `#id`: blocks of the same kind as the clicked one.

use crate::common::state::{Block, StateId};
use crate::mask::MaskPlan;
use crate::parse::{Named, ParseError, ParseErrorKind, Reader};

pub const NAMED: Named<MaskPlan> = Named {
    names: &["#id"],
    usage: "",
    example: "#id",
    text: "pattern-mask.mask.same-kind",
    parse: |reader| {
        let (block, _) = clicked(reader)?;
        let table = &reader.context().states;
        let states = block.states().filter_map(|n| table.state(n));
        Ok(MaskPlan::states(states.collect()))
    },
};

/// The clicked block and its state.
pub(super) fn clicked<'a>(reader: &Reader<'a>) -> Result<(&'a Block, StateId), ParseError> {
    let context = reader.context();
    let clicked = context.clicked.and_then(|state| {
        let block = context.states.block_of(state)?;
        Some((block, state))
    });
    clicked.ok_or_else(|| reader.error_here(ParseErrorKind::NoClickedBlock))
}
