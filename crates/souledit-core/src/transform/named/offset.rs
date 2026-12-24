//! `#offset`: shifts everything by the same way.

use crate::common::pos::{BlockBox, ChunkPos};
use crate::common::section::SectionContent;
use crate::parse::{MAX_DISTANCE, Named};
use crate::transform::gather::by_axes;
use crate::transform::{Changes, Transform, TransformPlan};
use crate::world::OldWorld;

pub const NAMED: Named<TransformPlan> = Named {
    names: &["#offset"],
    usage: "[dx][dy][dz][transform]",
    example: "#offset[0][5][0]",
    text: "transform.offset",
    parse: |reader| {
        let mut by = [0; 3];
        for by in &mut by {
            *by = reader.bracket(|r| r.integer(-MAX_DISTANCE..=MAX_DISTANCE))?;
        }
        Ok(TransformPlan::one(Offset(by)))
    },
};

#[derive(Debug)]
struct Offset([i32; 3]);

impl Transform for Offset {
    fn target(&self, of: &BlockBox) -> BlockBox {
        BlockBox::new(of.min().offset(self.0), of.max().offset(self.0))
    }

    fn source(&self, of: &BlockBox) -> BlockBox {
        let back = self.0.map(|by| -by);
        BlockBox::new(of.min().offset(back), of.max().offset(back))
    }

    fn farthest(&self, _: &BlockBox) -> u32 {
        let [x, y, z] = self.0.map(i32::unsigned_abs);
        x.max(y).max(z)
    }

    fn gather(
        &self,
        at: ChunkPos,
        from: &Changes,
        _: &dyn OldWorld,
        new: &mut [SectionContent],
    ) {
        let mut buffer = SectionContent::keep(0);
        for new in new {
            let source = |axis: usize, own: i32| own.saturating_sub(self.0[axis]);
            by_axes(at.section(new.y), from, source, &mut buffer, new);
        }
    }
}
