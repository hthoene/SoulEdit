//! `#clipboard`: the clipboard repeated in all directions, from the lowest corner of the edit on.

use std::sync::Arc;

use crate::common::coordinates::Coordinates;
use crate::common::pos::{BlockPos, SectionPos};
use crate::common::section::{BlockSet, SectionContent};
use crate::common::shared::{Failure, Shared};
use crate::op::Reach;
use crate::parse::{Named, ParseErrorKind, Tile};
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
        let coordinates = context.coordinates();
        // Counted from the origin, where there is one.
        let start = match coordinates.origin {
            None => context.area.min(),
            Some(_) => BlockPos::new(0, 0, 0),
        };
        Ok(PatternPlan::other(Repeat {
            start: start.offset(shift),
            coordinates,
            tile,
            shared: Arc::clone(&context.shared),
        }))
    },
};

#[derive(Debug)]
struct Repeat {
    tile: Arc<dyn Tile>,
    /// Where the lowest corner of one of the repetitions lies.
    start: BlockPos,
    coordinates: Coordinates,
    shared: Arc<Shared>,
}

impl Pattern for Repeat {
    fn reach(&self) -> Reach {
        Reach::NONE
    }

    fn fill(&self, at: SectionPos, _: &dyn OldWorld, set: &BlockSet, new: &mut SectionContent) {
        let axis = |own: [i32; 16], start: i32, size: u32| {
            own.map(|own| {
                let distance = i64::from(own) - i64::from(start);
                let in_tile = distance.rem_euclid(i64::from(size.max(1)));
                i32::try_from(in_tile).unwrap_or(i32::MAX)
            })
        };
        let [xs, ys, zs] = self.coordinates.of(at);
        let [width, height, length] = self.tile.size();
        let from = [
            axis(xs, self.start.x, width),
            axis(ys, self.start.y, height),
            axis(zs, self.start.z, length),
        ];
        if let Err(error) = self.tile.fill(&from, set, new) {
            self.shared.fail(Failure::Clipboard(error.to_string()));
        }
    }
}
