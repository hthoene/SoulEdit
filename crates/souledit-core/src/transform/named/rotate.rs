//! `#rotate`: turns everything around one block by any angle, as `//rotate` turns a clipboard.

use std::sync::Arc;

use super::{between, corners};
use crate::common::pos::{BlockBox, BlockPos, ChunkPos};
use crate::common::section::{BlockSet, SectionContent};
use crate::common::slant::{Lattice, Pose, Sources};
use crate::common::state::{Axis, Fact, StateId, StateTable};
use crate::op::keep_data_once;
use crate::parse::Named;
use crate::transform::gather::carry;
use crate::transform::{Changes, Transform, TransformPlan};
use crate::world::OldWorld;

/// Beyond that nobody means an angle.
const DEGREES: std::ops::RangeInclusive<f64> = -1e6..=1e6;

pub const NAMED: Named<TransformPlan> = Named {
    names: &["#rotate"],
    usage: "[x][y][z][transform]",
    example: "#rotate[0][45][0]",
    text: "transform.rotate",
    parse: |reader| {
        let mut degrees = [0.0; 3];
        for degrees in &mut degrees {
            *degrees = reader.bracket(|r| r.number(DEGREES))?;
        }
        let [x, y, z] = degrees;
        let pose = Pose::around(Axis::Y, y)
            .then(Pose::around(Axis::X, x))
            .then(Pose::around(Axis::Z, z));
        let states = &reader.context().states;
        let air = states.with_fact(Fact::Air).iter().next();
        Ok(TransformPlan::one(Rotate {
            center: reader.origin()?,
            pose,
            lattice: pose.lattice(),
            nothing: air.unwrap_or(StateId::KEEP),
            states: Arc::clone(states),
        }))
    },
};

/// It goes from each block to its source, so that no place inside stays without one.
#[derive(Debug)]
struct Rotate {
    center: BlockPos,
    pose: Pose,
    lattice: Lattice,
    states: Arc<StateTable>,
    /// What stands for a block that cannot be there twice.
    nothing: StateId,
}

impl Rotate {
    /// A box as it lies around the centre.
    fn around(&self, of: &BlockBox) -> BlockBox {
        let BlockPos { x, y, z } = self.center;
        let [low, high] = corners(of).map(|[east, up, south]| {
            let away = |at: i32, center: i32| at.saturating_sub(center);
            [away(east, x), away(up, y), away(south, z)]
        });
        between(low, high)
    }

    /// The other way round.
    fn placed(&self, of: &BlockBox) -> BlockBox {
        let [low, high] = corners(of).map(|corner| self.center.offset(corner));
        BlockBox::new(low, high)
    }
}

/// The corners of a box.
fn all_corners(of: &BlockBox) -> impl Iterator<Item = [i32; 3]> + use<> {
    let ends = corners(of);
    (0..8_usize).map(move |corner| std::array::from_fn(|axis| ends[corner >> axis & 1][axis]))
}

impl Transform for Rotate {
    fn target(&self, of: &BlockBox) -> BlockBox {
        self.placed(&self.pose.bounds(&self.around(of)))
    }

    fn source(&self, of: &BlockBox) -> BlockBox {
        let sources = all_corners(&self.around(of)).map(|corner| self.lattice.source(corner));
        let (low, high) = sources.fold(([i32::MAX; 3], [i32::MIN; 3]), |(low, high), at| {
            (
                std::array::from_fn(|axis| low[axis].min(at[axis])),
                std::array::from_fn(|axis| high[axis].max(at[axis])),
            )
        });
        // Between the corners a block can be rounded one further.
        self.placed(&between(low, high).grown(1))
    }

    fn farthest(&self, to: &BlockBox) -> u32 {
        let away = |corner: [i32; 3]| {
            let from = self.lattice.source(corner);
            let all = (0..3).map(move |axis| corner[axis].abs_diff(from[axis]));
            all.max().unwrap_or(0)
        };
        let all = all_corners(&self.around(to)).map(away);
        all.max().unwrap_or(0).saturating_add(1)
    }

    fn gather(
        &self,
        at: ChunkPos,
        from: &Changes,
        _: &dyn OldWorld,
        new: &mut [SectionContent],
    ) {
        let mut buffer = SectionContent::keep(0);
        let mut sources = Box::<Sources>::default();
        let everywhere = between([i32::MIN; 3], [i32::MAX; 3]);
        for new in new {
            let low = self.around(&at.section(new.y).bounds()).min();
            let own = [low.x, low.y, low.z].map(|low| {
                let mut own = [0; 16];
                for (own, at) in own.iter_mut().zip(low..) {
                    *own = at;
                }
                own
            });
            let inside = (self.center, &everywhere);
            self.lattice
                .look_up(own, &BlockSet::FULL, inside, &mut sources);
            let places = &sources.places;
            for (there, part) in &sources.parts {
                let Some(packed) = from.section(*there) else {
                    continue;
                };
                packed.unpack_into(&mut buffer);
                let turned = |state| Some(self.states.posed(state, &self.pose));
                carry(&buffer, part, |block| places[block.get()], turned, new);
            }
            keep_data_once(0, new, self.nothing, |block| {
                let at = block.get();
                let own = [own[0][at & 15], own[1][at >> 8], own[2][at >> 4 & 15]];
                self.lattice.home(self.lattice.source(own)) == Some(own)
            });
        }
    }
}
