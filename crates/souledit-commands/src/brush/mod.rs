//! Brushes: edits where a player looks, with a click of an item. A new brush is one file here and
//! its name in the first list below.

pub mod held;
mod points;
mod shape;
#[cfg(test)]
mod terrain_tests;
#[cfg(test)]
mod tests;

pub use shape::whole;

use std::sync::Arc;

use souledit_core::clipboard::HeldClipboard;
use souledit_core::common::context::{Captured, Context};
use souledit_core::common::pos::{BlockBox, BlockPos};
use souledit_core::engine::Urgency;
use souledit_core::op::{EntityOperation, Operation, Within};
use soulkit::command::Kind;
use soulkit::command::caller::WithOwn;
use soulkit::message::Message;

use crate::blocks::{BlockMask, before_click};
use crate::edit::Region;
use crate::limits::{Limit, UNLIMITED};
use crate::run::context_of;
use crate::session::{Binding, Points};
use crate::{Answer, Call, Command, Failure, Group, NewEdit, Outcome, Param, Reader};

/// `/brush …`
static GROUP: Group = Group::new(&["brush", "br"]);

/// What a view stops at.
const TRACE_MASK: &str = "#existing";

/// A kind of brush.
pub struct Brush {
    /// The command that binds it.
    pub command: Command,
    /// Whether it pastes the clipboard. What is in it when the brush is bound counts.
    uses_clipboard: bool,
    /// Whether it remembers where was clicked, until a click while sneaking.
    uses_points: bool,
    /// What a click with it does.
    stroke: Stroke,
}

/// Reads the arguments a brush was bound with and answers what a click does and where.
type Stroke = fn(&mut Reader<'_>, &Call<'_>, &Target<'_>) -> Result<Stroked, Failure>;

/// What a click does.
struct Stroked {
    /// The edit, if there is one.
    edit: Option<(Region, Operation)>,
    /// What it does to entities.
    entities: Option<Box<dyn EntityOperation>>,
    /// What the brush remembers from then on.
    points: Vec<BlockPos>,
    /// What the player is told at once.
    told: Option<Message>,
}

impl From<(Region, Operation)> for Stroked {
    fn from(edit: (Region, Operation)) -> Self {
        Self {
            edit: Some(edit),
            entities: None,
            points: Vec::new(),
            told: None,
        }
    }
}

impl Brush {
    /// A brush that a command of the group binds.
    const fn new(command: Command, stroke: Stroke) -> Self {
        Self {
            command,
            uses_clipboard: false,
            uses_points: false,
            stroke,
        }
    }

    /// The same, but it pastes the clipboard.
    const fn with_clipboard(mut self) -> Self {
        self.uses_clipboard = true;
        self
    }

    /// The same, but it remembers where was clicked.
    const fn with_points(mut self) -> Self {
        self.uses_points = true;
        self
    }
}

/// What was clicked.
struct Target<'a> {
    /// The block.
    at: BlockPos,
    /// The id of the world.
    world: String,
    /// What patterns and masks refer to at this click.
    context: &'a Context,
    /// What a brush that pastes has to paste.
    clipboard: Option<HeldClipboard>,
    /// Where was clicked before, for a brush that remembers it.
    points: &'a [BlockPos],
}

/// Declares the modules of this area and lists its commands: brushes, settings of the held brush,
/// which are also commands without `/brush`, and the rest.
macro_rules! brushes {
    ($($brush:ident),*; $($setting:ident),*; $($other:ident),*) => {
        $(mod $brush;)*
        $(mod $setting;)*
        $(mod $other;)*

        /// The commands of this area.
        pub const COMMANDS: &[&Command] = &[
            $(&$brush::BRUSH.command,)*
            $(&$setting::COMMAND, &$setting::COMMAND.within(&GROUP),)*
            $(&$other::COMMAND,)*
        ];

        /// All brushes.
        const BRUSHES: &[&Brush] = &[$(&$brush::BRUSH),*];
    };
}

brushes! {
    biome, blendball, butcher, clipboard, cylinder, dilate, erode, extinguish, forest, gravity, line, lower,
    morph, raise, scatter, set, smooth, sphere, spline, splatter, surface;
    mask, material, range, size, tracemask;
    none
}

/// The command that binds a brush.
const fn binds(
    names: &'static [&'static str],
    permission: &'static str,
    text: &'static str,
    params: &'static [Param],
) -> Command {
    Command::with(names, permission, bind)
        .within(&GROUP)
        .text(text)
        .takes(params)
        .player()
}

/// The brush with this first name.
pub fn named(name: &str) -> Option<&'static Brush> {
    let mut brushes = BRUSHES.iter().copied();
    brushes.find(|brush| brush.command.names.first() == Some(&name))
}

fn bind(_: &mut Reader<'_>, call: &Call<'_>) -> Answer {
    let brush = call.command.names.first().copied().unwrap_or_default();
    let item = held::free(call)?;
    let pastes = named(brush).is_some_and(|brush| brush.uses_clipboard);
    let clipboard = || call.session.with(|session| session.clipboard().cloned());
    let binding = Binding {
        clipboard: pastes.then(clipboard).flatten(),
        ..binding(call, brush)?
    };
    try_out(call, &binding)?;
    let done = Message::new("brush.bound").arg(brush).arg(item.clone());
    call.session
        .change(|session| session.bindings.insert(item, binding));
    Ok(Outcome::reply(done))
}

/// What was typed, bound to the brush or tool `name`, with what it refers to.
pub fn binding(call: &Call<'_>, name: &str) -> Result<Binding, Message> {
    Ok(Binding {
        brush: name.to_owned(),
        line: call.line.to_owned(),
        captured: Some(capture(call, call.line)?),
        ..Binding::default()
    })
}

/// What a text refers to now, to be kept with it.
fn capture(call: &Call<'_>, text: &str) -> Result<Captured, Message> {
    let mut captured = call.captured(None, text)?;
    // A clipboard may be large, so only what needs it keeps it.
    captured.clipboard = captured.clipboard.filter(|_| names_clipboard(text));
    Ok(captured)
}

/// Whether so many clicks wait for the edit of an earlier one that more are dropped.
pub fn is_busy(call: &Call<'_>) -> bool {
    let limit = usize::try_from(call.limits().get(Limit::Waiting)).unwrap_or(usize::MAX);
    call.host.waiting(call.sender) >= limit.min(call.settings.brush.max_waiting as usize)
}

/// Whether a pattern or mask in a text can refer to the clipboard.
fn names_clipboard(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    text.contains("#clipboard") || text.contains("#copy")
}

/// Whether a pattern in a text remembers what it has done.
fn names_buffer(text: &str) -> bool {
    text.to_ascii_lowercase().contains("#buffer")
}

/// Finds out whether a brush works: does everything a click does but the edit.
fn try_out(call: &Call<'_>, binding: &Binding) -> Result<(), Failure> {
    let brush = named(&binding.brush);
    let brush = brush.ok_or_else(|| Message::new("brush.gone").arg(binding.brush.clone()))?;
    let context = before_click(call.context()?);
    let (Some(mut at), Some(world)) = (call.host.position(), call.host.world()) else {
        return Err(Message::new("common.players-only").into());
    };
    if let Some(heights) = call.host.heights(&world) {
        at.y = at.y.clamp(*heights.start(), *heights.end());
    }
    paint(call, brush, binding, (at, world), context).map(|_| ())
}

/// What a click with the brush on `item` does.
pub fn stroke(
    call: &Call<'_>,
    brush: &Brush,
    binding: &Binding,
    item: &str,
) -> Result<Outcome, Failure> {
    if brush.uses_points && call.host.is_sneaking() {
        points::remember(call, item, Points::default());
        return Ok(Outcome::Hint(Message::new("brush.points.forgotten")));
    }
    if is_busy(call) {
        return Ok(Outcome::nothing());
    }
    let world = call.host.world();
    let world = world.ok_or_else(|| Message::new("common.players-only"))?;
    let stops = binding.trace_mask.as_deref().unwrap_or(TRACE_MASK);
    let mut context = before_click(call.context()?);
    context.captured = call.captured(binding.trace_captured.as_ref(), stops)?;
    let farthest = call.settings.trace.max_range;
    let range = binding.range.map_or(farthest, |range| range.min(farthest));
    let caller = WithOwn {
        caller: call.host,
        own: context.into(),
    };
    let stops = Kind::parse(&BlockMask, stops, &caller)?;
    let sight = call
        .host
        .sight(range, &*stops.into_mask(&context_of(&caller)?.states))
        .filter(|sight| sight.is_hit || binding.range.is_some())
        .ok_or_else(|| Message::new("common.no-target").arg(range))?;
    let Some(mut context) = caller.own.context else {
        return Ok(Outcome::nothing());
    };
    context.clicked = sight.state.or(context.clicked);
    let stroked = paint(call, brush, binding, (sight.at, world.clone()), context)?;
    if brush.uses_points {
        let at = stroked.points;
        points::remember(call, item, Points { world, at });
    }
    match (stroked.edit, stroked.told) {
        (Some((region, operation)), _) => {
            let edit = call.click_edit(region, operation);
            let entities = stroked.entities.as_ref();
            let urgency = if entities.is_some_and(|all| all.within() != Within::Nowhere) {
                // Those of a few chunks, however high.
                Urgency::Interactive
            } else {
                edit.urgency
            };
            Ok(Outcome::Edit(NewEdit {
                entities: stroked.entities,
                urgency,
                ..edit
            }))
        }
        (None, Some(told)) => Ok(Outcome::Hint(told)),
        (None, None) => Ok(Outcome::nothing()),
    }
}

/// What a brush does at a block of a world.
fn paint(
    call: &Call<'_>,
    brush: &Brush,
    binding: &Binding,
    (at, world): (BlockPos, String),
    mut context: Context,
) -> Result<Stroked, Failure> {
    context.area = BlockBox::new(at, at);
    context.origin = Some(at);
    binding.marks.enter(&world);
    context.marks = Some(Arc::clone(&binding.marks));
    context.captured = call.captured(binding.captured.as_ref(), &binding.line)?;
    let mut caller = WithOwn {
        caller: call.host,
        own: context.into(),
    };
    let context = context_of(&caller)?;
    let mut given = Reader::new(brush.command.params, &binding.line, &caller)?;
    let clipboard = brush.uses_clipboard.then(|| {
        let bound = binding.clipboard.clone();
        bound.or_else(|| call.session.with(|session| session.clipboard().cloned()))
    });
    let points = binding.points.of(&world);
    let target = Target {
        at,
        world,
        context,
        clipboard: clipboard.flatten(),
        points,
    };
    let mut stroked = (brush.stroke)(&mut given, call, &target)?;
    if let Some(mask) = &binding.mask {
        // The same context, so that its random choices are others than those of the arguments.
        if let Some(context) = &mut caller.own.context {
            context.captured = call.captured(binding.mask_captured.as_ref(), mask)?;
        }
        let mask = Kind::parse(&BlockMask, mask, &caller).map_err(|fault| fault.what)?;
        let mask = mask.into_mask(&context_of(&caller)?.states);
        let limited = |(region, operation): (Region, Operation)| (region, operation.masked(mask));
        stroked.edit = stroked.edit.map(limited);
    }
    Ok(stroked)
}

/// The radius if the player may have a brush of that size. That of the brush itself is always
/// allowed.
fn checked_size(call: &Call<'_>, size: f64, own: f64) -> Result<f64, Message> {
    let most = call.limits().get(Limit::BrushRadius);
    #[allow(clippy::cast_precision_loss, reason = "no brush is as large as 2^52")]
    let limit = (most as f64).max(own);
    if most != UNLIMITED && size > limit {
        return Err(Message::new("brush.too-large").arg(limit.to_string()));
    }
    Ok(size)
}
