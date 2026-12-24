//! `/brush clipboard`: pastes what was copied when the brush was bound.

use souledit_core::clipboard::Content;
use souledit_core::common::pos::BlockPos;
use souledit_core::common::state::{Axis, Turn};
use souledit_core::mask::MaskPlan;
use soulkit::arguments;
use soulkit::command::{Setting, Switch};
use soulkit::message::Message;

use super::{Brush, Stroked, binds, checked_size};
use crate::blocks::BlockMask;
use crate::clipboard::pasting::{Parts, paste, too_many};
use crate::clipboard::picking::Picked;
use crate::limits::{DEFAULT_BRUSH_RADIUS, Limit};
use crate::session::Clipboards;
use crate::SoulEdit;

arguments! {
    #[allow(clippy::struct_excessive_bools, reason = "independent flags of a command")]
    struct Input for SoulEdit {
        no_air: bool = Switch('a'),
        entities: bool = Switch('e'),
        biomes: bool = Switch('b'),
        from_origin: bool = Switch('o'),
        void: bool = Switch('v'),
        turned: bool = Switch('r'),
        mask: Option<MaskPlan> = Setting('m', BlockMask),
    }
}

pub const BRUSH: Brush = Brush::new(
    binds(
        &["clipboard", "copy"],
        "souledit.brush.clipboard",
        "brush.clipboard",
        Input::PARAMS,
    ),
    |given, call, target| {
        let input = Input::read(given)?;
        if target.awaits_choice {
            // It is only tried out; before a click it is read.
            return Ok(Stroked::default());
        }
        let all = target.clipboards.as_ref();
        let all = all.ok_or_else(|| Message::new("clipboard.empty"))?;
        // Each click has a seed of its own.
        let random = target.context.random();
        let mut picked = Picked::new(call, all, (random, target.at))?;
        if input.turned {
            let quarters = i32::try_from(random.at(target.at) >> 62).unwrap_or(0);
            picked.held = picked.held.turned(Turn::around(Axis::Y, quarters));
        }
        let held = &picked.held;
        let around = held.bounds_at(BlockPos::new(0, 0, 0));
        let largest = around.size().into_iter().max().unwrap_or(1);
        checked_size(call, f64::from(largest - 1) / 2.0, DEFAULT_BRUSH_RADIUS)?;
        let at = if input.from_origin {
            target.at
        } else {
            let (min, max) = (around.min(), around.max());
            // The middle on the target, the lowest layer on top of it.
            target.at.offset([
                -i32::midpoint(min.x, max.x),
                1 - min.y,
                -i32::midpoint(min.z, max.z),
            ])
        };
        let parts = Parts {
            air: !input.no_air,
            void: input.void,
            mask: input.mask,
            biomes: input.biomes,
            entities: input.entities,
        };
        let count = held.clipboard.content().map_or(0, Content::entity_count);
        let most = call.limits().get(Limit::Entities);
        if input.entities && count > most {
            return Err(too_many(count, most).into());
        }
        let at = (at, target.world.clone());
        let (region, operation, entities) = paste(call, held, at, parts, target.context)?;
        let operation = picked.once_read(operation);
        Ok(Stroked {
            entities,
            tell: picked.tell(),
            ..(region, operation).into()
        })
    },
).with_clipboard().with_choice(|binding, held, _| binding.clipboards = Some(Clipboards::one(held, None)));
