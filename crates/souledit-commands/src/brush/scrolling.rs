//! What turning the mouse wheel does to the brush in the hand.

use soulkit::message::Message;

use super::held::{argument, change, change_argument, change_with, item};
use super::target::{MODES, number};
use super::{capture, scroll};
use crate::session::{Binding, Scroll, Session};
use crate::{Answer, Call, Command, Outcome};

/// The command whose permission the wheel needs.
pub const COMMAND: &Command = &scroll::COMMAND;

/// Whether the wheel changes a brush on an item, not the slot.
pub fn is_on(session: &Session, item: &str) -> bool {
    let binding = session.bindings.get(item);
    binding.is_some_and(|whole| whole.side(whole.is_secondary_set).scroll != Scroll::None)
}

/// The value after or before the present one, in a circle.
fn next<'a>(values: &'a [String], now: Option<&str>, forward: bool) -> Option<&'a String> {
    let place = values.iter().position(|value| Some(value.as_str()) == now);
    let count = values.len().max(1);
    values.get(match (place, forward) {
        (Some(place), true) => (place + 1) % count,
        (Some(place), false) => (place + count - 1) % count,
        (None, true) => 0,
        (None, false) => count - 1,
    })
}

/// Turns the wheel by one step.
pub fn turn(call: &Call<'_>, forward: bool) -> Answer {
    let item = item(call)?;
    let binding = call.session.with(|session| {
        let whole = session.bindings.get(&item)?;
        Some(whole.side(whole.is_secondary_set).clone())
    });
    let binding = binding.unwrap_or_default();
    let step = if forward { 1 } else { -1 };
    match &binding.scroll {
        Scroll::None => Ok(Outcome::nothing()),
        Scroll::Size => {
            let now = argument(call, &binding, "radius");
            let now: f64 = now.and_then(|now| now.parse().ok()).unwrap_or(0.0);
            let radius = (now + f64::from(step)).max(0.0).to_string();
            let done = Message::new("brush.size.set").arg(radius.clone());
            change_argument(call, ("radius", &radius), done, "brush.size.none")
        }
        Scroll::Range => {
            let most = call.settings.trace.max_range;
            let now = binding.range.unwrap_or(most).min(most);
            let range = now.saturating_add_signed(step).clamp(1, most);
            let done = Message::new("brush.range.set").arg(range);
            change(call, done, |binding| {
                binding.range = Some(range);
                Ok(())
            })
        }
        Scroll::Target => change_with(call, |binding| {
            let count = MODES.len();
            let by = if forward { 1 } else { count - 1 };
            let mode = (number(binding.target) + by) % count;
            let (aim, text) = MODES[mode];
            binding.target = aim;
            Ok(Message::new("brush.target.set")
                .arg(mode)
                .arg(Message::new(text)))
        }),
        Scroll::Pattern(all) => {
            let now = argument(call, &binding, "pattern");
            let now = now.as_deref().map(|now| now.trim_matches('"'));
            let Some(pattern) = next(all, now, forward) else {
                return Ok(Outcome::nothing());
            };
            let done = Message::new("brush.material.set").arg(pattern.clone());
            let typed = if pattern.contains(' ') {
                format!("\"{pattern}\"")
            } else {
                pattern.clone()
            };
            change_argument(call, ("pattern", &typed), done, "brush.material.none")
        }
        Scroll::Mask(all) => {
            let Some(mask) = next(all, binding.mask.as_deref(), forward).cloned() else {
                return Ok(Outcome::nothing());
            };
            let done = Message::new("brush.mask.set").arg(mask.clone());
            change(call, done, |binding: &mut Binding| {
                binding.mask_captured = Some(capture(call, &mask)?);
                binding.mask = Some(mask);
                Ok(())
            })
        }
    }
}
