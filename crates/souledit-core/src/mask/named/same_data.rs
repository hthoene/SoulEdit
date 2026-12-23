//! `#data`: blocks of any kind with the same state values as the clicked one.

use super::same_kind::clicked;
use crate::common::state::Property;
use crate::mask::MaskPlan;
use crate::parse::Named;

pub const NAMED: Named<MaskPlan> = Named {
    names: &["#data"],
    usage: "",
    example: "#data",
    text: "pattern-mask.mask.same-data",
    parse: |reader| {
        let (block, state) = clicked(reader)?;
        let value = |p: &Property| Some((p.name().to_owned(), block.value(state, p)?.to_owned()));
        let values: Vec<_> = block.properties().iter().filter_map(value).collect();
        let table = &reader.context().states;
        let same = table.blocks().iter().filter_map(|other| {
            if other.properties().len() != values.len() {
                return None;
            }
            values
                .iter()
                .try_fold(other.default_state(), |state, (name, value)| {
                    other.with(state, other.property(name)?, value)
                })
        });
        Ok(MaskPlan::states(same.collect()))
    },
};
