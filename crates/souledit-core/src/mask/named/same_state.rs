//! `#iddata`: blocks of the same kind with the same state values as the clicked one.

use super::same_kind::clicked;
use crate::mask::MaskPlan;
use crate::parse::Named;

pub const NAMED: Named<MaskPlan> = Named {
    names: &["#iddata"],
    usage: "",
    example: "#iddata",
    text: "pattern-mask.mask.same-state",
    parse: |reader| {
        let (_, state) = clicked(reader)?;
        Ok(MaskPlan::states([state].into_iter().collect()))
    },
};
