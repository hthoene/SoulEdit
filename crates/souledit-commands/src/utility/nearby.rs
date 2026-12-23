//! Edits around the place where the sender builds.

use std::ops::RangeInclusive;
use std::sync::Arc;

use souledit_core::common::context::Context;
use souledit_core::common::pos::{BlockBox, BlockPos};
use souledit_core::common::shape::{Cylinder, Shape};
use souledit_core::common::state::StateTable;
use souledit_core::mask::MaskPlan;
use souledit_core::op::{Fill, Operation, Weather};
use souledit_core::pattern::{Pattern, Single};
use soulkit::command::kind::Whole;
use soulkit::message::Message;

pub use crate::brush::whole;
use crate::clipboard::air;
use crate::edit::Region;
use crate::{Answer, Call, Failure};

/// A number of blocks in a row, at least one.
pub const LENGTH: Whole<u32> = Whole(1, 100_000);

/// The place, with what every command there needs.
pub struct Place<'a> {
    pub call: &'a Call<'a>,
    pub context: &'a Context,
    pub world: String,
    pub at: BlockPos,
}

impl<'a> Place<'a> {
    pub fn of(call: &'a Call<'a>) -> Result<Self, Failure> {
        let world = call.world()?;
        Ok(Self {
            call,
            context: call.context()?,
            at: call.placement(&world)?,
            world,
        })
    }

    /// The lowest and the highest block of the world.
    pub fn heights(&self) -> Result<RangeInclusive<i32>, Message> {
        let heights = self.call.host.heights(&self.world);
        heights.ok_or_else(|| Message::new("common.edit.world-gone").arg(&*self.world))
    }

    /// The box with `edge - 1` blocks to each side, between two heights.
    pub fn column(&self, edge: u32, low: i32, high: i32) -> Result<Region, Failure> {
        let by = edge.saturating_sub(1);
        self.call.check_radius(by.into())?;
        let square = BlockBox::new(self.at, self.at).grown(by);
        let area = BlockBox::new(
            BlockPos {
                y: low,
                ..square.min()
            },
            BlockPos {
                y: high,
                ..square.max()
            },
        );
        self.call.region_of(self.world.clone(), Arc::new(area))
    }

    /// The cube with `radius - 1` blocks to each side.
    pub fn cube(&self, radius: u32) -> Result<Region, Failure> {
        self.call.check_radius(radius.into())?;
        let cube = BlockBox::new(self.at, self.at).grown(radius.saturating_sub(1));
        self.call.region_of(self.world.clone(), Arc::new(cube))
    }

    /// Puts a pattern on the blocks of a region, with a mask only on those that match.
    pub fn fill(
        &self,
        region: Region,
        mask: Option<MaskPlan>,
        pattern: Box<dyn Pattern>,
    ) -> Answer {
        let fill = Fill {
            shape: Arc::clone(&region.shape),
            mask: mask.map(|mask| mask.into_mask(&self.context.states)),
            pattern,
            shared: Arc::clone(&self.context.shared),
        };
        self.call.edit(region, Operation::Block(Box::new(fill)))
    }

    /// Removes the blocks of a region, with a mask only those that match.
    pub fn clear(&self, region: Region, mask: Option<MaskPlan>) -> Answer {
        let air = air(&self.context.states)?;
        self.fill(region, mask, Box::new(Single(air)))
    }

    /// Changes the surface in an upright cylinder, which reaches `height` blocks up and down,
    /// without a number as many as its radius.
    pub fn weather(
        &self,
        radius: f64,
        height: Option<u32>,
        change: impl FnOnce(Arc<dyn Shape>, &Arc<StateTable>) -> Option<Weather>,
    ) -> Answer {
        self.call.check_radius(radius)?;
        let height = height.unwrap_or(whole(radius));
        let lowest = BlockPos {
            y: self.at.y.saturating_sub_unsigned(height),
            ..self.at
        };
        let highest = self.at.y.saturating_add_unsigned(height);
        let cylinder = Arc::new(Cylinder::new(lowest, [radius; 2], highest));
        let region = self.call.region_of(self.world.clone(), cylinder)?;
        let weather = change(Arc::clone(&region.shape), &self.context.states);
        let weather = weather.ok_or_else(|| Message::new("common.starting"))?;
        self.call.edit(region, Operation::Column(Box::new(weather)))
    }
}
