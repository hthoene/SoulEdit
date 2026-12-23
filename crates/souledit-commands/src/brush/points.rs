//! Brushes that need several clicks.

use souledit_core::common::pos::BlockPos;
use soulkit::message::Message;

use super::Stroked;
use crate::Call;
use crate::session::Points;

/// Notes the points of the brush on an item.
pub fn remember(call: &Call<'_>, item: &str, points: Points) {
    let is_new = |known: &Points| *known != points;
    let is_changed = call.session.with(|session| {
        let binding = session.bindings.get(item);
        binding.is_some_and(|binding| is_new(&binding.points))
    });
    if is_changed {
        call.session.change(|session| {
            if let Some(binding) = session.bindings.get_mut(item) {
                binding.points = points;
            }
        });
    }
}

/// A click that only sets a point.
pub const fn point(points: Vec<BlockPos>, told: Message) -> Stroked {
    Stroked {
        edit: None,
        entities: None,
        points,
        told: Some(told),
    }
}
