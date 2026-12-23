//! `/brush butcher`: removes the mobs around the target.

use std::sync::Arc;

use souledit_core::common::pos::BlockPos;
use souledit_core::common::shape::Cylinder;
use souledit_core::op::{Operation, Removal};
use soulkit::arguments;
use soulkit::command::{Ignored, Or, Switch};
use soulkit::command::kind::SIZE;
use soulkit::message::Message;

use super::shape::RADIUS;
use super::{Brush, Stroked, binds, checked_size};
use crate::mobs::Mobs;
use crate::SoulEdit;

arguments! {
    struct Input for SoulEdit {
        radius: f64 = Or(SIZE, "5"),
        pets: bool = Switch('p'),
        traders: bool = Switch('n'),
        golems: bool = Switch('g'),
        animals: bool = Switch('a'),
        ambient: bool = Switch('b'),
        water: bool = Switch('w'),
        named: bool = Switch('t'),
        friendly: bool = Switch('f'),
        armor_stands: bool = Switch('r'),
        _lightning: () = Ignored('l'),
    }
}

pub const BRUSH: Brush = Brush::new(
    binds(
        &["butcher", "kill"],
        "souledit.brush.butcher",
        "brush.butcher",
        Input::PARAMS,
    ),
    |given, call, target| {
        let input = Input::read(given)?;
        let radius = checked_size(call, input.radius, RADIUS)?;
        let starting = || Message::new("common.starting");
        let heights = call.host.heights(&target.world).ok_or_else(starting)?;
        let lowest = BlockPos {
            y: *heights.start(),
            ..target.at
        };
        let column = Cylinder::new(lowest, [radius; 2], *heights.end());
        let region = call.inside(target.world.clone(), Arc::new(column))?;
        let mobs = Mobs {
            kinds: call.host.mob_kinds().ok_or_else(starting)?,
            pets: input.pets || input.friendly,
            traders: input.traders || input.friendly,
            golems: input.golems || input.friendly,
            animals: input.animals || input.friendly,
            ambient: input.ambient || input.friendly,
            water: input.water,
            named: input.named || input.friendly,
            armor_stands: input.armor_stands,
        };
        let removal = Removal::new(Arc::clone(&region.shape), Arc::new(mobs));
        Ok(Stroked {
            entities: Some(Box::new(removal)),
            ..(region, Operation::nothing()).into()
        })
    },
);
