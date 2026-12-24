//! `/brush biome`: sets the biome around the target.

use std::sync::Arc;

use souledit_core::common::biome::BiomeId;
use souledit_core::common::pos::BlockPos;
use souledit_core::common::shape::{Cylinder, Shape};
use souledit_core::op::{Fill, Operation};
use souledit_core::pattern::named::SetBiome;

use soulkit::arguments;
use soulkit::command::{Preset, Required, Switch};
use soulkit::command::kind::SIZE;

use super::shape::{BrushShape, RADIUS, SHAPE, whole};
use super::{Brush, binds, checked_size};
use crate::blocks::OneBiome;
use souledit_core::common::pos::BlockBox;

use crate::SoulEdit;
use crate::sizes::within_brush;

arguments! {
    struct Input for SoulEdit {
        shape: BrushShape = Required(SHAPE),
        radius: f64 = Preset(within_brush(SIZE, 5.0), "5", "brush-biome-radius", "The radius of /brush biome."),
        biome: BiomeId = Required(OneBiome),
        columns: bool = Switch('c'),
    }
}

pub const BRUSH: Brush = Brush::new(
    binds(
        &["biome"],
        "souledit.brush.biome",
        "brush.biome",
        Input::PARAMS,
    ),
    |given, call, target| {
        let input = Input::read(given)?;
        let mut region = input.shape.region(call, target, input.radius)?;
        if input.columns
            && let Some(heights) = call.host.heights(&target.world)
        {
            let radius = checked_size(call, input.radius, RADIUS)?;
            let at_height = |at: BlockPos, y: i32| BlockPos { y, ..at };
            let (low, high) = (*heights.start(), *heights.end());
            let columns: Arc<dyn Shape> = match input.shape {
                BrushShape::Cuboid => {
                    let square = BlockBox::new(target.at, target.at).grown(whole(radius));
                    let low = at_height(square.min(), low);
                    Arc::new(BlockBox::new(low, at_height(square.max(), high)))
                }
                BrushShape::Sphere | BrushShape::Cylinder => {
                    Arc::new(Cylinder::new(at_height(target.at, low), [radius; 2], high))
                }
            };
            region = call.region_of(target.world.clone(), columns)?;
        }
        let fill = Fill {
            shape: Arc::clone(&region.shape),
            mask: None,
            pattern: Box::new(SetBiome(input.biome)),
            shared: Arc::clone(&target.context.shared),
        };
        Ok((region, Operation::Block(Box::new(fill))).into())
    },
);
