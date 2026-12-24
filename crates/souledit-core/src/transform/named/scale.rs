//! `#scale`: makes everything larger or smaller, seen from one block.

use super::{between, clamped, corners};
use crate::common::pos::{BlockBox, ChunkPos};
use crate::common::section::SectionContent;
use crate::common::state::{Fact, StateId};
use crate::op::keep_data_once;
use crate::parse::Named;
use crate::transform::gather::by_axes;
use crate::transform::{Changes, Transform, TransformPlan};
use crate::world::OldWorld;

/// The range of a factor.
const FACTORS: std::ops::RangeInclusive<f64> = 0.1..=16.0;

pub const NAMED: Named<TransformPlan> = Named {
    names: &["#scale"],
    usage: "[x][y][z][transform]",
    example: "#scale[2][2][2]",
    text: "transform.scale",
    parse: |reader| {
        let mut factors = [1.0; 3];
        for factor in &mut factors {
            *factor = reader.bracket(|r| r.number(FACTORS))?;
        }
        let center = reader.origin()?;
        let air = reader.context().states.with_fact(Fact::Air);
        Ok(TransformPlan::one(Scale {
            center: [center.x, center.y, center.z],
            factors,
            nothing: air.iter().next().unwrap_or(StateId::KEEP),
        }))
    },
};

/// The middle of the block at the centre stays where it is.
#[derive(Debug)]
struct Scale {
    center: [i32; 3],
    factors: [f64; 3],
    /// What stands for a block that cannot be there twice.
    nothing: StateId,
}

impl Scale {
    /// Where the block at a coordinate comes from: the block that its middle lies in.
    fn from(&self, axis: usize, own: i32) -> i32 {
        let center = f64::from(self.center[axis]);
        clamped(((f64::from(own) - center) / self.factors[axis] + 0.5).floor() + center)
    }

    /// The coordinate nearest to where a block really comes to lie.
    fn home(&self, axis: usize, from: i32) -> i32 {
        let center = f64::from(self.center[axis]);
        clamped(((f64::from(from) - center) * self.factors[axis] + 0.5).floor() + center)
    }

    /// Whether a block is the one of all with its source that keeps the data.
    fn is_home(&self, axis: usize, own: i32) -> bool {
        self.factors[axis] <= 1.0 || self.home(axis, self.from(axis, own)) == own
    }
}

impl Transform for Scale {
    fn target(&self, of: &BlockBox) -> BlockBox {
        let [min, max] = corners(of);
        let edge = |axis: usize, edge: f64| {
            let center = f64::from(self.center[axis]);
            clamped((edge - center) * self.factors[axis] + center)
        };
        // From edge to edge, then without what comes from beside the box.
        let mut low = std::array::from_fn(|axis| edge(axis, f64::from(min[axis]) - 0.5) - 1);
        let mut high = std::array::from_fn(|axis| edge(axis, f64::from(max[axis]) + 0.5) + 1);
        for axis in 0..3 {
            while low[axis] < high[axis] && self.from(axis, low[axis]) < min[axis] {
                low[axis] += 1;
            }
            while low[axis] < high[axis] && self.from(axis, high[axis]) > max[axis] {
                high[axis] -= 1;
            }
        }
        between(low, high)
    }

    fn source(&self, of: &BlockBox) -> BlockBox {
        let [low, high] = corners(of).map(|at| std::array::from_fn(|i| self.from(i, at[i])));
        between(low, high)
    }

    fn farthest(&self, to: &BlockBox) -> u32 {
        let away = |at: [i32; 3]| {
            let all = (0..3).map(move |axis| at[axis].abs_diff(self.from(axis, at[axis])));
            all.max().unwrap_or(0)
        };
        let [low, high] = corners(to);
        away(low).max(away(high))
    }

    fn stretch(&self) -> [f64; 3] {
        self.factors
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
            let at = at.section(new.y);
            let source = |axis: usize, own: i32| self.from(axis, own);
            by_axes(at, from, source, &mut buffer, new);
            keep_data_once(0, new, self.nothing, |block| {
                let own = at.block(block);
                let own = [own.x, own.y, own.z];
                (0..3).all(|axis| self.is_home(axis, own[axis]))
            });
        }
    }
}
