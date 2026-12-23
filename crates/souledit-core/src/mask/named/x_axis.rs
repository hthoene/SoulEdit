//! `#xaxis`: the line along x through the clicked block or the place where the sender builds.

use std::sync::Arc;

use crate::common::pos::{BlockBox, BlockPos};
use crate::mask::MaskPlan;
use crate::parse::{Named, ParseError, Reader};

pub const NAMED: Named<MaskPlan> = Named {
    names: &["#xaxis"],
    usage: "",
    example: "#xaxis",
    text: "pattern-mask.mask.x-axis",
    parse: |reader| line(reader, [1, 0, 0]),
};

/// All blocks of the world from the origin on in this direction and its opposite.
pub(super) fn line(reader: &Reader<'_>, along: [i32; 3]) -> Result<MaskPlan, ParseError> {
    /// No block of a world lies further out.
    const END: i32 = 30_000_000;
    let BlockPos { x, y, z } = reader.origin()?;
    let end = |end: i32| {
        let [x, y, z] = [(x, along[0]), (y, along[1]), (z, along[2])]
            .map(|(own, along)| if along == 0 { own } else { end });
        BlockPos::new(x, y, z)
    };
    Ok(MaskPlan::inside(Arc::new(BlockBox::new(end(-END), end(END)))))
}
