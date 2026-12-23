//! `#yaxis`: the line along y through the clicked block or the place where the sender builds.

use super::x_axis::line;
use crate::mask::MaskPlan;
use crate::parse::Named;

pub const NAMED: Named<MaskPlan> = Named {
    names: &["#yaxis"],
    usage: "",
    example: "#yaxis",
    text: "pattern-mask.mask.y-axis",
    parse: |reader| line(reader, [0, 1, 0]),
};
