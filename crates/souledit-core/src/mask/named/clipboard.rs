//! `#clipboard`: blocks that are as in the clipboard, which lies where it was copied.

use std::sync::Arc;

use crate::common::buffers::Buffers;
use crate::common::pos::{BlockBox, BlockPos, SectionPos};
use crate::common::section::{BlockSet, SectionContent};
use crate::common::shared::{Failure, Shared};
use crate::common::state::StateId;
use crate::mask::{Mask, MaskPlan};
use crate::op::Reach;
use crate::parse::{Named, ParseErrorKind, Tile};
use crate::world::OldWorld;

pub const NAMED: Named<MaskPlan> = Named {
    names: &["#clipboard"],
    usage: "",
    example: "#clipboard",
    text: "pattern-mask.mask.clipboard",
    parse: |reader| {
        let context = reader.context();
        let Some(tile) = context.captured.clipboard.clone() else {
            return Err(reader.error_here(ParseErrorKind::NoClipboard));
        };
        let place = tile.place();
        let last = tile.size().map(|n| i32::try_from(n).unwrap_or(1) - 1);
        Ok(MaskPlan::other(Same {
            area: BlockBox::new(place, place.offset(last)),
            tile,
            shared: Arc::clone(&context.shared),
            buffers: Buffers::default(),
        }))
    },
};

#[derive(Debug)]
struct Same {
    tile: Arc<dyn Tile>,
    area: BlockBox,
    shared: Arc<Shared>,
    buffers: Buffers<SectionContent>,
}

impl Mask for Same {
    fn reach(&self) -> Reach {
        Reach::NONE
    }

    fn retain(&self, at: SectionPos, old: &dyn OldWorld, set: &mut BlockSet) {
        set.intersect(&BlockSet::from_box(at, &self.area));
        let Some(old) = old.section(at).filter(|_| !set.is_empty()) else {
            *set = BlockSet::EMPTY;
            return;
        };
        let (corner, BlockPos { x, y, z }) = (at.bounds().min(), self.area.min());
        let from = [corner.x - x, corner.y - y, corner.z - z].map(|first| {
            let mut from = [first; 16];
            for (from, own) in from.iter_mut().zip(0..) {
                *from += own;
            }
            from
        });
        self.buffers.lend(
            || SectionContent::keep(0),
            |buffer| {
                buffer.reset(at.y);
                if let Err(error) = self.tile.fill(&from, set, buffer) {
                    self.shared.fail(Failure::Clipboard(error.to_string()));
                }
                set.subtract(&buffer.blocks.blocks_of(StateId::KEEP));
                set.subtract(&buffer.blocks.changing(&old.blocks));
            },
        );
    }
}
