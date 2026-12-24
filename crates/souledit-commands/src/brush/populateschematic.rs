//! `/brush populateschematic`: puts schematics on random places of the surface.

use std::sync::Arc;

use souledit_core::clipboard::{Filter, Strew};
use souledit_core::common::pos::{BlockBox, BlockPos};
use souledit_core::common::state::{Axis, Fact, Turn};
use souledit_core::mask::MaskPlan;
use souledit_core::op::Operation;
use soulkit::arguments;
use soulkit::command::kind::{SIZE, Whole};
use soulkit::command::{Preset, Required, Switch};
use soulkit::message::Message;

use super::loading::Wanted;
use super::shape::BrushShape;
use super::{Brush, Stroked, binds, checked_size};
use crate::SoulEdit;
use crate::blocks::BlockMask;
use crate::limits::DEFAULT_BRUSH_RADIUS;
use crate::schematic::FileOrFolder;
use crate::session::Loaded;
use crate::sizes::within_brush;
use crate::web::{OrWeb, Origin};

/// The radius when none is typed.
const RADIUS: f64 = 30.0;

arguments! {
    struct Input for SoulEdit {
        mask: MaskPlan = Required(BlockMask),
        schematic: Origin = Required(OrWeb(FileOrFolder)),
        radius: f64 = Preset(within_brush(SIZE, 30.0), "30", "brush-populateschematic-radius", "The radius of /brush populateschematic."),
        points: usize = Preset(Whole(1_usize, 10_000), "5", "brush-populateschematic-points", "At how many places /brush populateschematic pastes."),
        at_random: bool = Switch('r'),
    }
}

pub const BRUSH: Brush = Brush::new(
    binds(
        &["populateschematic", "populateschem", "popschem"],
        "souledit.brush.populateschematic",
        "brush.populateschematic",
        Input::PARAMS,
    ),
    |given, call, target| {
        let input = Input::read(given)?;
        let shape = BrushShape::Sphere;
        let region = shape.region_of(call, target, (input.radius, RADIUS))?;
        let Some(Loaded::Schematics(all)) = target.loaded else {
            // It is only tried out.
            return Ok(Stroked::default());
        };
        let states = &target.context.states;
        let turns = if input.at_random { 0..4 } else { 0..1 };
        let turned = all.iter().flat_map(|(_, held)| {
            let turns = turns.clone();
            turns.map(|quarters| held.turned(Turn::around(Axis::Y, quarters)))
        });
        let mut around = BlockBox::new(target.at, target.at);
        let mut tiles = Vec::new();
        for held in turned {
            let own = held.bounds_at(BlockPos::new(0, 0, 0));
            let largest = own.size().into_iter().max().unwrap_or(1);
            checked_size(call, f64::from(largest - 1) / 2.0, DEFAULT_BRUSH_RADIUS)?;
            let [width, height, depth] = own.size().map(|n| i32::try_from(n).unwrap_or(i32::MAX));
            // As far as it reaches from the block it stands on.
            let (min, max) = (region.shape.bounds().min(), region.shape.bounds().max());
            let part = BlockBox::new(
                min.offset([-width / 2, 0, -depth / 2]),
                max.offset([width / 2, height, depth / 2]),
            );
            around = around.union(&part);
            let filter = Filter {
                skipped: states.with_fact(Fact::Air).clone(),
                ..Filter::default()
            };
            tiles.push(held.tile(states, filter));
        }
        let surface = souledit_core::mask::parse_plan("#surface", target.context);
        let surface = surface.map_err(|error| Message::from(error.kind.text()))?;
        let whole = call.region_of(target.world.clone(), Arc::new(around))?;
        let strew = Strew {
            shape: region.shape,
            mask: MaskPlan::all(vec![surface, input.mask], states).into_mask(states),
            points: input.points,
            tiles,
            bounds: whole.shape.bounds(),
            random: target.context.random(),
            shared: Arc::clone(&target.context.shared),
        };
        Ok((whole, Operation::whole(strew)).into())
    },
)
.with_files(|given, _| Ok(Some(Wanted::Schematics(Input::read(given)?.schematic))));
