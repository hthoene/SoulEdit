//! `/brush copypaste`: a left click copies an object, a right click pastes it.

use std::sync::Arc;

use souledit_core::clipboard::{Content, Grab, HeldClipboard};
use souledit_core::common::pos::BlockBox;
use souledit_core::common::state::{Axis, Block, Fact, StateSet, Turn};
use souledit_core::op::Operation;
use soulkit::arguments;
use soulkit::command::kind::Whole;
use soulkit::command::{Or, Switch};
use soulkit::message::{Message, Tone};

use super::{Brush, Stroked, Target, binds, checked_size, turn_between};
use crate::clipboard::pasting::{Parts, paste};
use crate::clipboard::refused;
use crate::edit::{finished, grouped};
use crate::limits::{DEFAULT_BRUSH_RADIUS, Limit};
use crate::session::Loaded;
use crate::{Call, Failure, Reader, SoulEdit, Tell};

arguments! {
    struct Input for SoulEdit {
        depth: u16 = Or(Whole(0_u16, 1_000), "5"),
        at_random: bool = Switch('r'),
        by_view: bool = Switch('a'),
    }
}

/// Copies the object of which a block was clicked.
fn copy(
    given: &mut Reader<'_>,
    call: &Call<'_>,
    target: &Target<'_>,
) -> Result<Stroked, Failure> {
    let depth = Input::read(given)?.depth;
    let (Some(grip), Some(clicked)) = (target.grip.cloned(), target.context.clicked) else {
        return Ok(Stroked::default());
    };
    let states = &target.context.states;
    let cube = BlockBox::new(target.at, target.at).grown(call.settings.brush.copy_reach);
    let region = call.region_of(target.world.clone(), Arc::new(cube))?;
    let numbers = states.block_of(clicked).into_iter();
    let numbers = numbers.flat_map(Block::states);
    let kind: StateSet = numbers.filter_map(|number| states.state(number)).collect();
    let limits = call.limits();
    let (grab, found) = Grab::new(
        (target.at, region.shape.bounds()),
        (kind, states.with_fact(Fact::Air).clone()),
        depth,
        (call.state.room_for_copies(), limits.get(Limit::BlockEntities)),
    );
    let (session, facing) = (Arc::clone(&call.session), Target::facing(call));
    let tell = Tell::new(move |summary| {
        let copied = match found.get() {
            Some(Ok(clipboard)) => clipboard,
            Some(Err(missing)) => {
                let why = refused(*missing, &limits);
                let what = |why| Message::new("clipboard.refused").arg(why).tone(Tone::Error);
                return why.map(what).into_iter().collect();
            }
            None => return finished(summary, false, true),
        };
        let blocks = copied.content().map_or(0, Content::blocks);
        let object = Loaded::Object(HeldClipboard::new(Arc::clone(copied)), facing);
        session.change(|session| {
            let brush = session.brush_mut(&grip);
            if let Some(brush) = brush.filter(|brush| brush.brush == "copypaste") {
                brush.loaded = Some(object);
                brush.forget_choice();
            }
        });
        vec![Message::new("brush.copypaste.copied").arg(grouped(blocks))]
    });
    Ok(Stroked {
        reads: Some(tell),
        ..(region, Operation::Search(Box::new(grab))).into()
    })
}

pub const BRUSH: Brush = Brush::new(
    binds(&["copypaste"], "souledit.brush.copypaste", "brush.copypaste", Input::PARAMS),
    |given, call, target| {
        let input = Input::read(given)?;
        let Some(Loaded::Object(held, facing)) = target.loaded else {
            return Ok(Stroked {
                told: Some(Message::new("brush.copypaste.empty")),
                ..Stroked::default()
            });
        };
        let mut held = held.clone();
        if input.by_view {
            held = held.turned(turn_between(*facing, Target::facing(call)));
        }
        if input.at_random {
            let quarters = target.context.random().at(target.at) >> 62;
            let quarters = i32::try_from(quarters).unwrap_or(0);
            held = held.turned(Turn::around(Axis::Y, quarters));
        }
        // The clicked block of the object comes to stand on the target.
        let at = target.at.offset([0, 1, 0]);
        let largest = held.bounds_at(at).size().into_iter().max().unwrap_or(1);
        checked_size(call, f64::from(largest - 1) / 2.0, DEFAULT_BRUSH_RADIUS)?;
        let parts = Parts {
            air: false,
            void: true,
            mask: None,
            biomes: false,
            entities: false,
        };
        let at = (at, target.world.clone());
        let (region, operation, _) = paste(call, &held, at, parts, target.context)?;
        Ok((region, operation).into())
    },
)
.with_left(copy)
.with_view()
.with_choice(|binding, held, facing| binding.loaded = Some(Loaded::Object(held, facing)));
