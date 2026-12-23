//! Selections of the convex hull of points; the body itself is [`Hull`].

use std::sync::Arc;

use super::selection::{Click, Select, SelectionError, moved, put};
use super::{Hull, Region, Sides};
use crate::common::pos::BlockPos;

/// The points of a hull in the order of the clicks, which is also the order of a line through
/// them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConvexSelection {
    /// The points; one may occur again later on the way.
    pub points: Vec<BlockPos>,
}

impl Select for ConvexSelection {
    fn first(&mut self, pos: BlockPos) -> Click {
        put(&mut self.points, vec![pos])
    }

    fn second(&mut self, pos: BlockPos, max_points: usize) -> Result<Click, SelectionError> {
        if self.points.last() == Some(&pos) {
            return Ok(Click::Unchanged);
        }
        if !self.points.is_empty() && self.points.len() >= max_points {
            return Err(SelectionError::TooManyPoints { limit: max_points });
        }
        self.points.push(pos);
        Ok(Click::Changed)
    }

    fn points(&self) -> Vec<BlockPos> {
        self.points.clone()
    }

    fn region(&self) -> Result<Arc<dyn Region>, SelectionError> {
        let hull = Hull::new(&self.points).ok_or(SelectionError::MissingFirst)?;
        Ok(Arc::new(hull))
    }

    fn resize(&mut self, _sides: &Sides) -> Result<(), SelectionError> {
        Err(SelectionError::FixedSize)
    }

    fn shift(&mut self, by: [i32; 3]) -> Result<(), SelectionError> {
        if self.points.is_empty() {
            return Err(SelectionError::MissingFirst);
        }
        let points: Result<_, _> = self.points.iter().map(|&pos| moved(pos, by)).collect();
        self.points = points?;
        Ok(())
    }
}
