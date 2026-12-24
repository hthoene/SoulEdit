//! What the brushes have in common that give the terrain other heights.

use std::sync::Arc;

use souledit_core::common::pos::BlockBox;
use souledit_core::op::{Operation, Smooth, natural_ground, snowy_ground};
use souledit_core::relief::Print;
use soulkit::message::Message;

use super::shape::RADIUS;
use super::{Stroked, Target, checked_size, whole};
use crate::{Call, Failure};

/// How a brush gives the ground other heights.
#[derive(Clone, Copy, Debug)]
pub struct Shaping {
    /// How far it reaches to each side.
    pub radius: f64,
    /// How far the ground may move, or lie above or below the target.
    pub height: f64,
    /// Whether layers of snow show the fraction of a height.
    pub layers: bool,
    /// Whether the ground is smoothed as well.
    pub smooth: bool,
}

/// Gives the ground around the target other heights: `goal` gets x, z and the height of the highest
/// block there, and answers the new one or `None` to leave the column alone.
pub fn shape(
    call: &Call<'_>,
    target: &Target<'_>,
    shaping: Shaping,
    goal: impl Fn(i32, i32, f64) -> Option<f64> + Send + Sync + 'static,
) -> Result<Stroked, Failure> {
    let radius = checked_size(call, shaping.radius, RADIUS)?;
    let height = checked_size(call, shaping.height, RADIUS)?;
    let (by, up) = (whole(radius), whole((radius + height).ceil()));
    let up = i32::try_from(up).unwrap_or(i32::MAX);
    let area = BlockBox::new(
        target.at.offset([0, up.saturating_neg(), 0]),
        target.at.offset([0, up, 0]),
    );
    let (min, max) = (area.min(), area.max());
    let side = i32::try_from(by).unwrap_or(i32::MAX);
    let area = BlockBox::new(min.offset([-side, 0, -side]), max.offset([side, 0, side]));
    let region = call.region_of(target.world.clone(), Arc::new(area))?;
    let area = region.shape.bounds();
    let table = &target.context.states;
    let ground = if shaping.layers {
        snowy_ground(table)
    } else {
        natural_ground(table)
    };
    let shared = Arc::clone(&target.context.shared);
    let passes = u32::from(shaping.smooth);
    let mut smooth = Smooth::new(area, passes, ground.into_mask(table), (table, shared));
    if shaping.layers {
        let snowy = smooth.with_snow(0, table);
        smooth = snowy.ok_or_else(|| Message::new("common.starting"))?;
    }
    let lowest = f64::from(area.min().y);
    let smooth = smooth.towards(move |x, z, height| {
        // A column without ground has the height of the bottom.
        let height = Some(f64::from(height)).filter(|&height| height > lowest)?;
        #[allow(clippy::cast_possible_truncation, reason = "heights are below 2^20")]
        goal(x, z, height).map(|height| height as f32)
    });
    Ok((region, Operation::Column(Box::new(smooth))).into())
}

/// The image of a brush as it lies around the target; `at_random` turns it further by chance.
pub fn print(target: &Target<'_>, radius: f64, degrees: f64, at_random: bool) -> Print {
    let further = if at_random {
        target.chance(1) * 360.0
    } else {
        0.0
    };
    Print::new(target.relief(), (target.at, radius), degrees + further)
}

/// How far a column lies from the target, 1 being the radius and half a block more.
pub fn distance(
    target: &Target<'_>,
    radius: f64,
) -> impl Fn(i32, i32) -> f64 + Send + Sync + use<> {
    let at = target.at;
    move |x, z| {
        let [x, z] = [x - at.x, z - at.z].map(f64::from);
        x.hypot(z) / (radius + 0.5)
    }
}
