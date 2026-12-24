//! The `<shape>` of a brush.

use std::sync::Arc;

use souledit_core::common::pos::{BlockBox, BlockPos};
use souledit_core::common::shape::{Cylinder, Ellipsoid, Shape};
use soulkit::command::kind::Choice;

use super::{Target, checked_size};
use crate::edit::Region;
use crate::{Call, Failure};

/// The radius of most brushes when none is typed.
pub const RADIUS: f64 = 5.0;

/// The names of the shapes.
pub const SHAPE: Choice<BrushShape> = Choice(&[
    (&["sphere"], BrushShape::Sphere),
    (&["cylinder", "cyl"], BrushShape::Cylinder),
    (&["cuboid", "cube"], BrushShape::Cuboid),
]);

/// A shape around the target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrushShape {
    /// A ball.
    Sphere,
    /// An upright cylinder as high as it is wide.
    Cylinder,
    /// A cube.
    Cuboid,
}

impl BrushShape {
    fn around(self, at: BlockPos, radius: f64) -> Arc<dyn Shape> {
        let by = whole(radius);
        let cube = BlockBox::new(at, at).grown(by);
        match self {
            Self::Sphere => Arc::new(Ellipsoid::new(at, [radius; 3])),
            Self::Cylinder => {
                let lowest = BlockPos {
                    y: cube.min().y,
                    ..at
                };
                Arc::new(Cylinder::new(lowest, [radius; 2], cube.max().y))
            }
            Self::Cuboid => Arc::new(cube),
        }
    }

    /// The part of the shape around the target that lies in the world, if the player may have a
    /// brush of that size.
    pub fn region(
        self,
        call: &Call<'_>,
        target: &Target<'_>,
        radius: f64,
    ) -> Result<Region, Failure> {
        self.region_of(call, target, (radius, RADIUS))
    }

    /// The same for a brush whose own radius is `own`, which is always allowed.
    pub fn region_of(
        self,
        call: &Call<'_>,
        target: &Target<'_>,
        (radius, own): (f64, f64),
    ) -> Result<Region, Failure> {
        let radius = checked_size(call, radius, own)?;
        call.region_of(target.world.clone(), self.around(target.at, radius))
    }
}

/// The blocks a radius reaches along an axis.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a cast to a smaller number stops at its limits"
)]
pub fn whole(radius: f64) -> u32 {
    radius as u32
}
