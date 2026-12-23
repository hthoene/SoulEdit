//! What the commands that build at the placement position have in common.

use std::sync::Arc;

use souledit_core::common::pos::{BlockBox, BlockPos};
use souledit_core::common::shape::Shape;
use souledit_core::op::{Fill, Operation};
use souledit_core::pattern::Pattern;

use crate::edit::Region;
use crate::{Answer, Call, Failure};

/// So many blocks above and below the placement position plants look for ground.
const GROUND: i32 = 10;

/// Fills the shape that `shape` makes at the placement position, if its radii are allowed.
pub fn build(
    call: &Call<'_>,
    radii: &[f64],
    pattern: Box<dyn Pattern>,
    shape: impl FnOnce(BlockPos) -> Arc<dyn Shape>,
) -> Answer {
    for &radius in radii {
        call.check_radius(radius)?;
    }
    let world = call.world()?;
    let shape = shape(call.placement(&world)?);
    let region = call.region_of(world, shape)?;
    let fill = Fill {
        shape: Arc::clone(&region.shape),
        mask: None,
        pattern,
        shared: Arc::clone(&call.context()?.shared),
    };
    call.edit(region, Operation::Block(Box::new(fill)))
}

/// Where plants look for ground: so many blocks to each side of the placement position.
pub fn square(call: &Call<'_>, size: u32) -> Result<Region, Failure> {
    call.check_radius(size.into())?;
    let by = i32::try_from(size).unwrap_or(i32::MAX);
    let world = call.world()?;
    let at = call.placement(&world)?;
    let area = BlockBox::new(at.offset([-by, -GROUND, -by]), at.offset([by, GROUND, by]));
    call.region_of(world, Arc::new(area))
}
