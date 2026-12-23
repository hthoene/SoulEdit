//! Pulling terrain out: `/brush pull`.

use std::sync::Arc;

use super::dense::Dense;
use super::{BoxOperation, NewSections, Reach};
use crate::common::pos::{BlockBox, BlockPos};
use crate::common::shape::Shape;
use crate::common::state::{StateId, StateSet};
use crate::world::OldWorld;

/// Moves the blocks of a ball in a direction, those in the middle the farthest and those at the
/// edge not at all.
#[derive(Debug)]
pub struct Pull {
    /// The ball, or what of it lies in the world.
    pub shape: Arc<dyn Shape>,
    /// Its middle.
    pub center: BlockPos,
    /// Its radius.
    pub radius: f64,
    /// How far the middle moves along each axis, in all less than about two thirds of the radius.
    pub by: [f64; 3],
    /// Blocks with data. They stay, because they cannot be in two places.
    pub with_data: StateSet,
}

impl BoxOperation for Pull {
    fn bounds(&self) -> BlockBox {
        self.shape.bounds()
    }

    fn reach(&self) -> Reach {
        // Every block comes from inside the ball, but the ball may be cut off.
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a cast to a smaller number stops at its limits"
        )]
        let farthest = self
            .by
            .iter()
            .fold(0.0_f64, |far, by| far.max(by.abs()))
            .ceil() as u32;
        Reach::blocks(farthest)
    }

    fn compute(&self, old: &dyn OldWorld, new: &mut NewSections) {
        let bounds = self.bounds();
        let blocks = Dense::read(bounds.grown(self.reach().blocks), old);
        let square = (self.radius + 0.5).powi(2);
        let heights = bounds.section_heights();
        for chunk in bounds.chunks() {
            for section in heights.clone().map(|y| chunk.section(y)) {
                for block in self.shape.blocks_in(section).iter() {
                    let at = section.block(block);
                    let way = [
                        at.x - self.center.x,
                        at.y - self.center.y,
                        at.z - self.center.z,
                    ]
                    .map(f64::from);
                    let away = way.iter().map(|n| n * n).sum::<f64>() / square;
                    let share = (1.0 - away).max(0.0).powi(2);
                    #[allow(
                        clippy::cast_possible_truncation,
                        reason = "less than the radius of a brush"
                    )]
                    let from = at.offset(self.by.map(|by| -(by * share).round() as i32));
                    if from == at || !blocks.area.contains(from) {
                        continue;
                    }
                    let (own, state) = (blocks.at(at), blocks.at(from));
                    let stays = |state| state == StateId::KEEP || self.with_data.contains(state);
                    if !stays(own) && !stays(state) && own != state {
                        new.section(section).blocks.set(block, state);
                    }
                }
            }
        }
    }
}
