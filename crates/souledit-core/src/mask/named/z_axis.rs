//! `#zaxis`: the line along z through the clicked block or the place where the sender builds.

use super::x_axis::line;
use crate::mask::MaskPlan;
use crate::parse::Named;

pub const NAMED: Named<MaskPlan> = Named {
    names: &["#zaxis"],
    usage: "",
    example: "#zaxis",
    text: "pattern-mask.mask.z-axis",
    parse: |reader| line(reader, [0, 0, 1]),
};
