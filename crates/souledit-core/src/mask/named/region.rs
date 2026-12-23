//! `#region`: the selection as it was when the mask was set. Also the mask of any shape.

use std::sync::Arc;

use crate::common::pos::SectionPos;
use crate::common::section::BlockSet;
use crate::common::shape::Shape;
use crate::mask::{Mask, MaskPlan};
use crate::op::Reach;
use crate::parse::{Named, ParseErrorKind};
use crate::world::OldWorld;

pub const NAMED: Named<MaskPlan> = Named {
    names: &["#region", "#sel", "#selection"],
    usage: "",
    example: "#region",
    text: "pattern-mask.mask.region",
    parse: |reader| match &reader.context().captured.selection {
        Some(shape) => Ok(MaskPlan::inside(shape.clone())),
        None => Err(reader.error_here(ParseErrorKind::NoSelection)),
    },
};

/// Blocks inside a shape.
#[derive(Debug)]
pub(in crate::mask) struct Inside(pub Arc<dyn Shape>);

impl Mask for Inside {
    fn reach(&self) -> Reach {
        Reach::NONE
    }

    fn retain(&self, at: SectionPos, _: &dyn OldWorld, set: &mut BlockSet) {
        set.intersect(&self.0.blocks_in(at));
    }
}
