//! `#clipboard`: the clipboard repeated in all directions, from the lowest corner of the edit on.

use std::sync::Arc;

use crate::common::buffers::Buffers;
use crate::common::pos::{BlockPos, SectionPos};
use crate::common::section::{BlockSet, SectionContent};
use crate::op::Reach;
use crate::parse::{Named, ParseErrorKind, Tile};
use crate::pattern::gather::{Source, copy, for_sources, place};
use crate::pattern::{Pattern, PatternPlan};
use crate::world::OldWorld;

/// The largest shift, the width of the world.
const MAX_SHIFT: i32 = 60_000_000;

pub const NAMED: Named<PatternPlan> = Named {
    names: &["#clipboard", "#copy"],
    usage: "@[x,y,z]",
    example: "#clipboard",
    text: "pattern-mask.pattern.clipboard",
    parse: |reader| {
        let mut shift = [0; 3];
        if reader.eat("@") {
            reader.bracket(|reader| {
                for (axis, shift) in shift.iter_mut().enumerate() {
                    if axis > 0 {
                        reader.skip_spaces();
                        reader.expect(',')?;
                        reader.skip_spaces();
                    }
                    *shift = reader.integer(-MAX_SHIFT..=MAX_SHIFT)?;
                }
                Ok(())
            })?;
        }
        let context = reader.context();
        let Some(tile) = context.captured.clipboard.clone() else {
            return Err(reader.error_here(ParseErrorKind::NoClipboard));
        };
        Ok(PatternPlan::other(Repeat {
            start: context.area.min().offset(shift),
            tile,
            buffers: Buffers::default(),
        }))
    },
};

#[derive(Debug)]
struct Repeat {
    tile: Arc<dyn Tile>,
    /// Where the lowest corner of one of the repetitions lies.
    start: BlockPos,
    buffers: Buffers<SectionContent>,
}

impl Pattern for Repeat {
    fn reach(&self) -> Reach {
        Reach::NONE
    }

    fn fill(&self, at: SectionPos, _: &dyn OldWorld, set: &BlockSet, new: &mut SectionContent) {
        let corner = at.bounds().min();
        let axis = |own: i32, start: i32, size: u32| {
            Source::new(|step| {
                let distance = i64::from(own) + i64::from(step) - i64::from(start);
                let in_tile = distance.rem_euclid(i64::from(size.max(1)));
                i32::try_from(in_tile).unwrap_or(i32::MAX)
            })
        };
        let [width, height, length] = self.tile.size();
        let sources = [
            axis(corner.x, self.start.x, width),
            axis(corner.y, self.start.y, height),
            axis(corner.z, self.start.z, length),
        ];
        let make = || SectionContent::keep(0);
        self.buffers.lend(make, |buffer| {
            for_sources(&sources, set, |there, part| {
                buffer.reset(there.y);
                self.tile.read(there, buffer);
                copy(buffer, part, |block| place(&sources, block), new);
            });
        });
    }
}
