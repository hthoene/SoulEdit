//! `/brush feature`: places a feature of the game around the target.

use std::sync::Arc;

use souledit_core::common::state::Fact;
use souledit_core::op::Places;
use soulkit::arguments;
use soulkit::command::kind::{Decimal, SIZE};
use soulkit::command::{Preset, Required};

use super::shape::{BrushShape, SHAPE};
use super::{Brush, Stroked, binds};
use crate::sizes::within_brush;
use crate::terrain::{AROUND_FEATURE, OneThing, planning, settling, terrain};
use crate::{SoulEdit, Tell};

arguments! {
    struct Input for SoulEdit {
        shape: BrushShape = Required(SHAPE),
        radius: f64 = Preset(within_brush(SIZE, 5.0), "5", "brush-feature-radius", "The radius of /brush feature."),
        density: f64 = Preset(Decimal(0.0, 100.0), "5", "brush-feature-density", "In how many percent of the columns /brush feature places one."),
        feature: String = Required(OneThing::Feature),
    }
}

pub const BRUSH: Brush = Brush::new(
    binds(
        &["feature"],
        "souledit.brush.feature",
        "brush.feature",
        Input::PARAMS,
    ),
    |given, call, target| {
        let input = Input::read(given)?;
        let region = input.shape.region(call, target, input.radius)?;
        let planner = terrain(call, &region.world)?.feature(&input.feature);
        let places = Places::Ground {
            shape: Arc::clone(&region.shape),
            density: input.density,
            ground: target.context.states.with_fact(Fact::Solid).clone(),
        };
        let planning = planning(call, &region.world, (planner, AROUND_FEATURE), places)?;
        let (operation, entities, outcome) = planning.into_operation();
        let updates = settling(&outcome);
        let trouble = OneThing::Feature.trouble(call, input.feature, outcome);
        Ok(Stroked {
            edit: Some((region, operation)),
            entities: Some(entities),
            updates: Some(updates),
            tell: Some(Tell::new(|summary| trouble(summary).into_iter().collect())),
            ..Stroked::default()
        })
    },
);
