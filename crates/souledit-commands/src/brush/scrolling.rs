//! What turning the mouse wheel does to the brush in a hand.

use soulkit::message::Message;

use super::held::{argument, change, change_argument, change_with, item};
use super::target::{MODES, number};
use super::{capture, choosing, scroll, visualize};
use crate::session::{Binding, Grip, Scroll, Session};
use crate::{Answer, Call, Command, Hand, Outcome};

/// The command whose permission the wheel needs.
pub const COMMAND: &Command = &scroll::COMMAND;

/// Whether the wheel changes a brush on an item, not the slot.
pub fn is_on(session: &Session, item: &str) -> bool {
    let binding = session.bindings.get(item);
    binding.is_some_and(|whole| whole.side(whole.is_secondary_set).scroll != Scroll::None)
}

/// The place after or before the present one of so many, in a circle.
pub fn next(count: usize, now: Option<usize>, forward: bool) -> Option<usize> {
    let last = count.checked_sub(1)?;
    Some(match (now, forward) {
        (Some(place), true) if place < last => place + 1,
        (Some(place), false) if place > 0 => place - 1,
        (_, true) => 0,
        (_, false) => last,
    })
}

/// The value after or before the present one.
fn next_of<'a>(values: &'a [String], now: Option<&str>, forward: bool) -> Option<&'a String> {
    let place = values.iter().position(|value| Some(value.as_str()) == now);
    values.get(next(values.len(), place, forward)?)
}

/// Turns the wheel by one step.
pub fn turn(call: &Call<'_>, hand: Hand, forward: bool) -> Answer {
    let item = item(call, hand)?;
    let binding = call.session.with(|session| {
        let whole = session.bindings.get(&item)?;
        let is_secondary = whole.is_secondary_set && whole.secondary.is_some();
        Some((is_secondary, whole.side(is_secondary).clone()))
    });
    let (is_secondary, binding) = binding.unwrap_or_default();
    let step = if forward { 1 } else { -1 };
    match &binding.scroll {
        Scroll::None => Ok(Outcome::nothing()),
        Scroll::Size => {
            let now = argument(call, &binding, "radius");
            let now: f64 = now.and_then(|now| now.parse().ok()).unwrap_or(0.0);
            let radius = (now + f64::from(step)).max(0.0).to_string();
            let done = Message::new("brush.size.set").arg(radius.clone());
            change_argument(call, hand, ("radius", &radius), done, "brush.size.none")
        }
        Scroll::Range => {
            let most = call.settings.trace.max_range;
            let now = binding.range.unwrap_or(most).min(most);
            let range = now.saturating_add_signed(step).clamp(1, most);
            let done = Message::new("brush.range.set").arg(range);
            change(call, hand, done, |binding| {
                binding.range = Some(range);
                Ok(())
            })
        }
        Scroll::Target => change_with(call, hand, |binding| {
            let count = MODES.len();
            let by = if forward { 1 } else { count - 1 };
            let mode = (number(binding.target) + by) % count;
            let (aim, text) = MODES[mode];
            binding.target = aim;
            Ok(Message::new("brush.target.set")
                .arg(mode)
                .arg(Message::new(text)))
        }),
        Scroll::Visual => change_with(call, hand, |binding| Ok(visualize::turn(binding, forward))),
        Scroll::Clipboard { .. } => {
            let grip = Grip { item, is_secondary };
            choosing::turn(call, &binding, &grip, forward)
        }
        Scroll::Pattern(all) => {
            let now = argument(call, &binding, "pattern");
            let now = now.as_deref().map(|now| now.trim_matches('"'));
            let Some(pattern) = next_of(all, now, forward) else {
                return Ok(Outcome::nothing());
            };
            let done = Message::new("brush.material.set").arg(pattern.clone());
            let typed = if pattern.contains(' ') {
                format!("\"{pattern}\"")
            } else {
                pattern.clone()
            };
            change_argument(call, hand, ("pattern", &typed), done, "brush.material.none")
        }
        Scroll::Mask(all) => {
            let Some(mask) = next_of(all, binding.mask.as_deref(), forward).cloned() else {
                return Ok(Outcome::nothing());
            };
            let done = Message::new("brush.mask.set").arg(mask.clone());
            change(call, hand, done, |binding: &mut Binding| {
                binding.mask_captured = Some(capture(call, &mask)?);
                binding.mask = Some(mask);
                Ok(())
            })
        }
    }
}
