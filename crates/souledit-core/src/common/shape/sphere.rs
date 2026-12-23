//! Spheres: ellipsoids whose radius is one distance.

use std::sync::Arc;

use super::selection::{Click, Select, SelectionError, middle, put};
use super::{EllipsoidSelection, Region, Sides};
use crate::common::pos::{BlockBox, BlockPos};

/// The box a sphere fills; `None` before the first click. Moving two sides makes it an ellipsoid.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SphereSelection(pub EllipsoidSelection);

impl Select for SphereSelection {
    fn first(&mut self, pos: BlockPos) -> Click {
        self.0.first(pos)
    }

    fn second(&mut self, pos: BlockPos, _max_points: usize) -> Result<Click, SelectionError> {
        let area = self.0.0.ok_or(SelectionError::MissingCenter)?;
        let center = middle(&area);
        let squares = [(pos.x, center.x), (pos.y, center.y), (pos.z, center.z)]
            .map(|(a, b)| u128::from(a.abs_diff(b)).pow(2));
        let square: u128 = squares.iter().sum();
        let whole = square.isqrt();
        let radius = whole + u128::from(whole * whole < square);
        let radius = i32::try_from(radius).map_err(|_| SelectionError::TooFar)?;
        let sides = Sides {
            low: [radius; 3],
            high: [radius; 3],
        };
        let grown = sides.apply(&BlockBox::new(center, center))?;
        Ok(put(&mut self.0.0, Some(grown)))
    }

    fn points(&self) -> Vec<BlockPos> {
        self.0.points()
    }

    fn region(&self) -> Result<Arc<dyn Region>, SelectionError> {
        self.0.region()
    }

    fn resize(&mut self, sides: &Sides) -> Result<(), SelectionError> {
        self.0.resize(sides)
    }

    fn shift(&mut self, by: [i32; 3]) -> Result<(), SelectionError> {
        self.0.shift(by)
    }
}
