//! Boxes that grow with each click.

use std::sync::Arc;

use super::selection::{Click, Select, SelectionError, put, shift_box};
use super::{Region, Sides};
use crate::common::pos::{BlockBox, BlockPos};

/// The box around all clicked points; `None` before the first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ExtendSelection(pub Option<BlockBox>);

impl Select for ExtendSelection {
    fn first(&mut self, pos: BlockPos) -> Click {
        put(&mut self.0, Some(BlockBox::new(pos, pos)))
    }

    fn second(&mut self, pos: BlockPos, _max_points: usize) -> Result<Click, SelectionError> {
        let point = BlockBox::new(pos, pos);
        let grown = self.0.map_or(point, |area| area.union(&point));
        Ok(put(&mut self.0, Some(grown)))
    }

    fn points(&self) -> Vec<BlockPos> {
        self.0
            .map_or_else(Vec::new, |area| vec![area.min(), area.max()])
    }

    fn region(&self) -> Result<Arc<dyn Region>, SelectionError> {
        Ok(Arc::new(self.0.ok_or(SelectionError::MissingFirst)?))
    }

    fn resize(&mut self, sides: &Sides) -> Result<(), SelectionError> {
        let area = self.0.ok_or(SelectionError::MissingFirst)?;
        self.0 = Some(sides.apply(&area)?);
        Ok(())
    }

    fn shift(&mut self, by: [i32; 3]) -> Result<(), SelectionError> {
        shift_box(self.0.as_mut().ok_or(SelectionError::MissingFirst)?, by)
    }

    fn is_box(&self) -> bool {
        true
    }

    fn filling(area: BlockBox, _is_box: bool) -> Option<Self> {
        Some(Self(Some(area)))
    }
}
