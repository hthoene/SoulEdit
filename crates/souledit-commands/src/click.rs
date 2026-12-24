//! What clicks with an item do: brushes, tools, the two wands and the super pickaxe.

use std::sync::Arc;

use souledit_core::common::pos::BlockPos;
use souledit_core::common::state::{Direction, Fact};
use souledit_core::mask::MaskPlan;
use souledit_core::trace::Sight;
use soulkit::command;
use soulkit::message::{Message, Tone};

use crate::brush::{self, Brush, scrolling};
use crate::run::{explain, prepare};
use crate::session::{Binding, Grip, Sender, Session, Which};
use crate::tool::{self, Tool};
use crate::{Answer, Call, Failure, Hand, Host, Outcome, State, navigation, pickaxe, selection};

/// A click of a player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Click {
    /// Whether it is a left click; otherwise a right one.
    pub is_left: bool,
    /// The block within reach that was hit, and on which side.
    pub on: Option<(BlockPos, Direction)>,
}

/// What a click belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Taker {
    /// The brush or tool the item is bound to.
    Bound,
    /// The wand that selects.
    Wand(Which, BlockPos),
    /// The wand to move with.
    Navigation,
    /// The super pickaxe.
    Pickaxe(BlockPos),
}

/// Finds out what a click with an item belongs to; `None` if the game shall handle it as always.
pub fn taker(
    item: &str,
    click: Click,
    sender: Sender,
    state: &State,
    host: &dyn Host,
) -> Option<Taker> {
    let session = state.sessions.get(sender);
    if !session.is_ready() {
        return None;
    }
    let (is_bound, has_wand, has_navigation, pickaxe) = session.with(|session| {
        (
            session.bindings.contains_key(item),
            !session.selections.wand_off,
            !session.navigation_off,
            session.pickaxe,
        )
    });
    if is_bound {
        return Some(Taker::Bound);
    }
    let settings = state.settings();
    if has_wand && item == settings.wand.item {
        let (at, _) = click.on?;
        let which = if click.is_left {
            Which::First
        } else {
            Which::Second
        };
        return host
            .may(selection::WAND.permission)
            .then_some(Taker::Wand(which, at));
    }
    if has_navigation && item == settings.wand.navigation_item {
        return host
            .may(navigation::wand_permission(click.is_left))
            .then_some(Taker::Navigation);
    }
    let (at, _) = click.on.filter(|_| click.is_left && pickaxe.is_on)?;
    let is_ours = item.ends_with("_pickaxe") && host.may(pickaxe::command(pickaxe.mode).permission);
    is_ours.then_some(Taker::Pickaxe(at))
}

/// Whether an item in the main hand has a click of its own: a brush, a tool, a wand, or a block to
/// place. Then a brush in the other hand rests.
fn has_own_click(item: &str, sender: Sender, state: &State, host: &dyn Host) -> bool {
    let wands = &state.settings().wand;
    let session = state.sessions.get(sender);
    let (is_bound, has_wand, has_navigation) = session.with(|session| {
        (
            session.bindings.contains_key(item),
            !session.selections.wand_off,
            !session.navigation_off,
        )
    });
    is_bound
        || has_wand && item == wands.item && host.may(selection::WAND.permission)
        || has_navigation
            && item == wands.navigation_item
            && (host.may(navigation::wand_permission(false))
                || host.may(navigation::wand_permission(true)))
        || host.item_block(Hand::Main.slot()).is_ok()
}

/// Whether a click with the off hand belongs to the brush on the item there, whatever the main hand
/// holds. If not, the game handles it.
pub fn is_off_hand_brush(
    main: Option<&str>,
    item: &str,
    sender: Sender,
    state: &State,
    host: &dyn Host,
) -> bool {
    let session = state.sessions.get(sender);
    session.is_ready()
        && session.with(|session| {
            let binding = session.bindings.get(item);
            // The off hand only has right clicks.
            binding.is_some_and(|binding| brush::find(&binding.brush, state).is_some())
        })
        && !main.is_some_and(|main| has_own_click(main, sender, state, host))
}

/// Does what a click with an item shall do.
pub fn click(
    taker: Taker,
    item: &str,
    click: Click,
    sender: Sender,
    state: &Arc<State>,
    host: &dyn Host,
) -> Outcome {
    match taker {
        Taker::Bound => use_bound(item, click, sender, state, host),
        Taker::Wand(which, at) => prepare(&selection::WAND, "", sender, state, host)
            .and_then(|call| selection::click(&call, which, at))
            .unwrap_or_else(|failure| explain(&selection::WAND, "", failure, host)),
        Taker::Navigation => {
            // The wand has permissions of its own, so the command's is not asked for.
            let command = navigation::wand_command(click.is_left);
            let range = state.settings().wand.navigation_range;
            above_the_hotbar(
                Call::new(command, "", sender, state, host)
                    .and_then(|call| navigation::click(&call, click.is_left, range)),
            )
        }
        Taker::Pickaxe(at) => {
            let mode = state
                .sessions
                .get(sender)
                .with(|session| session.pickaxe.mode);
            let range = mode
                .range()
                .map_or(String::new(), |range| range.to_string());
            above_the_hotbar(
                prepare(pickaxe::command(mode), &range, sender, state, host)
                    .and_then(|call| pickaxe::strike(&call, mode, at)),
            )
        }
    }
}

/// What an item is bound to.
enum Bound {
    Brush(&'static Brush),
    Tool(&'static Tool),
}

fn use_bound(
    item: &str,
    click: Click,
    sender: Sender,
    state: &Arc<State>,
    host: &dyn Host,
) -> Outcome {
    let session = state.sessions.get(sender);
    let Some(whole) = session.with(|session| session.bindings.get(item).cloned()) else {
        return Outcome::nothing();
    };
    let grip = Grip {
        item: item.to_owned(),
        is_secondary: click.is_left && whole.secondary.is_some(),
    };
    let binding = whole.side(grip.is_secondary);
    if binding.brush.is_empty() {
        return Outcome::nothing();
    }
    let is_left = click.is_left && !grip.is_secondary;
    let brush = brush::find(&binding.brush, state).map(Bound::Brush);
    let Some(bound) = brush.or_else(|| tool::named(&binding.brush).map(Bound::Tool)) else {
        return hint(Message::new("brush.gone").arg(binding.brush.clone()));
    };
    let command = match bound {
        // Most brushes only have a right click.
        Bound::Brush(brush) if is_left && !brush.has_left() => return Outcome::nothing(),
        Bound::Brush(brush) => &brush.command,
        Bound::Tool(tool) => &tool.command,
    };
    if !host.may(command.permission) {
        return hint(Message::new(match bound {
            Bound::Brush(_) => "brush.not-allowed",
            Bound::Tool(_) => "tool.not-allowed",
        }));
    }
    if binding.seed.is_some() {
        // What the player has seen before comes true, and the next click is another one.
        let take = |session: &mut Session| session.brush_mut(&grip)?.seed.take();
        if let Some(seed) = session.change(take) {
            host.set_seed(seed);
        }
    }
    let act = |call: Call<'_>, binding: &Binding| match bound {
        Bound::Brush(brush) => brush::stroke(&call, (brush, is_left), binding, &grip),
        Bound::Tool(tool) => tool::apply(&call, tool, binding, item, click)
            .and_then(|outcome| call.once_fetched(outcome)),
    };
    above_the_hotbar(
        prepare(command, &binding.line, sender, state, host).and_then(|call| act(call, binding)),
    )
}

/// The hand with a brush that `is_on` answers `true` for. As with clicks, that in the off hand
/// rests while the main hand has something of its own.
pub(crate) fn hand_with(
    (main, off): (Option<&str>, Option<&str>),
    is_on: impl Fn(&Session, &str) -> bool,
    sender: Sender,
    state: &State,
    host: &dyn Host,
) -> Option<Hand> {
    let session = state.sessions.get(sender);
    let is_on = |item: &&str| session.with(|session| is_on(session, item));
    if main.is_some_and(|main| is_on(&main)) {
        return Some(Hand::Main);
    }
    off.filter(is_on)
        .filter(|off| is_off_hand_brush(main, off, sender, state, host))
        .map(|_| Hand::Off)
}

/// Turns the mouse wheel by one step for the brush in a hand, if it changes that and not the slot.
/// As with clicks, that in the off hand rests while the main hand has something of its own.
pub fn scroll(
    (main, off): (Option<&str>, Option<&str>),
    forward: bool,
    sender: Sender,
    state: &Arc<State>,
    host: &dyn Host,
) -> Option<Outcome> {
    let hand = hand_with((main, off), scrolling::is_on, sender, state, host)?;
    let turned = prepare(scrolling::COMMAND, "", sender, state, host);
    let turned = turned.and_then(|call| scrolling::turn(&call, hand, forward));
    Some(match above_the_hotbar(turned) {
        Outcome::Reply(mut lines) if lines.len() == 1 => Outcome::Hint(lines.remove(0)),
        outcome => outcome,
    })
}

fn hint(what: Message) -> Outcome {
    Outcome::Hint(what.tone(Tone::Error))
}

/// Tells what went wrong with a click where it does not fill the chat.
pub(crate) fn above_the_hotbar(answer: Answer) -> Outcome {
    match answer {
        Ok(outcome) => outcome,
        Err(Failure::Wrong(command::Failure::Typed(fault))) => hint(fault.what),
        Err(Failure::Wrong(command::Failure::Refused(what))) => hint(what),
        // A click asks for no confirmation.
        Err(_) => Outcome::nothing(),
    }
}

impl Call<'_> {
    /// The first block that is not air where the player looks.
    pub fn sight(&self, range: u32) -> Result<Sight, Message> {
        let states = &self.context()?.states;
        let blocks = states.all_but(states.with_fact(Fact::Air));
        let mask = MaskPlan::states(blocks).into_mask(states);
        let sight = self.host.sight(range, &*mask);
        let sight = sight.filter(|sight| sight.is_hit);
        sight.ok_or_else(|| Message::new("common.no-target").arg(range))
    }
}
