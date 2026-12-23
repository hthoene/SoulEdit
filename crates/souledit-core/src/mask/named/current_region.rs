//! `#dregion`: the selection at the time of the edit. Without one it matches nothing.

use super::region::Inside;
use crate::mask::MaskPlan;
use crate::parse::Named;

pub const NAMED: Named<MaskPlan> = Named {
    names: &["#dregion", "#dsel", "#dselection"],
    usage: "",
    example: "#dregion",
    text: "pattern-mask.mask.current-region",
    parse: |reader| {
        let shape = reader.context().selection.clone();
        Ok(shape.map_or(MaskPlan::nothing(), |s| MaskPlan::other(Inside(s))))
    },
};
