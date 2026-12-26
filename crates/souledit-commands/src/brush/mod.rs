//! Brushes: edits where a player looks, with a click of an item. A new brush is one file here and
//! its name in the first list below.

mod action;
mod choosing;
mod heights;
pub mod held;
pub mod image;
mod loading;
#[cfg(test)]
mod plugin_tests;
mod points;
mod preset;
#[cfg(test)]
mod preview_tests;
#[cfg(test)]
mod rare_tests;
pub mod rehearsing;
pub mod scrolling;
#[cfg(test)]
mod setting_tests;
mod shape;
mod side;
#[cfg(test)]
mod terrain_tests;
#[cfg(test)]
mod tests;

pub use plugin::{Drawn, Question, Reply, Then, Used, list_group};
pub use preset::GLOBAL as GLOBAL_PRESETS;
pub use shape::whole;

use std::sync::Arc;

use image::ImageFrom;
use loading::{Goal, Needs, Wanted};

use souledit_core::clipboard::HeldClipboard;
use souledit_core::common::context::{Captured, Context};
use souledit_core::common::pos::{BlockBox, BlockPos};
use souledit_core::common::shape::Outline;
use souledit_core::common::state::{Axis, Direction, Fact, StateSet, Turn};
use souledit_core::engine::{Updates, Urgency};
use souledit_core::mask::{Mask, MaskPlan};
use souledit_core::op::{EntityOperation, Operation, Within};
use souledit_core::relief::Relief;
use souledit_core::trace::Sight;
use souledit_core::transform::TransformPlan;
use soulkit::command::Kind;
use soulkit::command::caller::{View, WithOwn};
use soulkit::message::Message;

use crate::blocks::{BlockMask, BlockTransform, before_click};
use crate::clipboard::first::names_clipboard;
use crate::edit::{Region, hurry};
use crate::full_copy::{LONGEST, names_builds};
use crate::limits::{Limit, UNLIMITED};
use crate::run::context_of;
use crate::session::{Aim, Binding, Clipboards, Grip, Loaded, Points};
use crate::{
    Answer, Call, Command, CommandsAt, Failure, Group, Hand, Host, NewEdit, Outcome, Param, Reader,
    SoulEdit, State, Tell,
};

/// `/brush …`
static GROUP: Group = Group::new(&["brush", "br"]);

/// A pattern may place builds of this radius with any brush, as `/brush clipboard` does.
const BUILD_RADIUS: u32 = 6;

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
    /// What it needs from files before a click can do something.
    loads: Option<Loads>,
    /// Lets it paste a schematic, for `/scroll clipboard`.
    chooses: Option<Chooses>,
    /// Whether what it does depends on more than the target: the direction the player looks in.
    follows_view: bool,
    /// What a click with it does.
    stroke: Stroke,
    /// What a left click does, for a brush that needs both.
    left: Option<Stroke>,
}

/// Reads the arguments a brush was bound with and answers what has to be read for them.
type Loads = fn(&mut Reader<'_>, &Call<'_>) -> Result<Option<Wanted>, Failure>;

/// Lets a binding paste a schematic from now on; the direction is the one the player looks in.
type Chooses = fn(&mut Binding, HeldClipboard, Direction);

/// Reads the arguments a brush was bound with and answers what a click does and where.
type Stroke = fn(&mut Reader<'_>, &Call<'_>, &Target<'_>) -> Result<Stroked, Failure>;

/// What a click does.
#[derive(Default)]
struct Stroked {
    /// The edit, if there is one.
    edit: Option<(Region, Operation)>,
    /// What it does to entities.
    entities: Option<Box<dyn EntityOperation>>,
    /// What the brush remembers from then on.
    points: Vec<BlockPos>,
    /// What the player is told at once.
    told: Option<Message>,
    /// Takes what the edit has found, if it only reads.
    reads: Option<Tell>,
    /// What the player is told when the edit is over and nothing went wrong.
    tell: Option<Tell>,
    /// Which blocks react once its edit is written, if not those around all edits do.
    updates: Option<Updates>,
    /// Commands to run in place of an edit.
    commands: Vec<CommandsAt>,
    /// What another plugin has to say first.
    asks: Option<Used>,
}

impl From<(Region, Operation)> for Stroked {
    fn from(edit: (Region, Operation)) -> Self {
        Self {
            edit: Some(edit),
            ..Self::default()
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
            loads: None,
            chooses: None,
            follows_view: false,
            stroke,
            left: None,
        }
    }

    /// The same, but it needs something from files.
    const fn with_files(mut self, loads: Loads) -> Self {
        self.loads = Some(loads);
        self
    }

    /// The same, but the mouse wheel can choose which schematic it pastes.
    const fn with_choice(mut self, chooses: Chooses) -> Self {
        self.chooses = Some(chooses);
        self
    }

    /// The same, but it matters how the player looks at the target.
    const fn with_view(mut self) -> Self {
        self.follows_view = true;
        self
    }

    /// The same, but a left click does something of its own.
    const fn with_left(mut self, left: Stroke) -> Self {
        self.left = Some(left);
        self
    }

    /// Whether a left click does something of its own.
    pub const fn has_left(&self) -> bool {
        self.left.is_some()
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
    clipboards: Option<Clipboards>,
    /// Where was clicked before, for a brush that remembers it.
    points: &'a [BlockPos],
    /// The outlines that were clicked before, likewise.
    outlines: &'a [Arc<Outline>],
    /// What it has read.
    loaded: Option<&'a Loaded>,
    /// The side that was hit.
    side: Direction,
    /// The name in the binding.
    name: &'a str,
    /// Whether it is only made out whether the brush works.
    is_trial: bool,
    /// Which brush it is; `None` when it is not used by a click.
    grip: Option<&'a Grip>,
    /// Which blocks it may change, if it was told. Holds for its edit in any case.
    mask: Option<Arc<dyn Mask>>,
    /// Whether what it pastes has to be read first.
    awaits_choice: bool,
}

impl Target<'_> {
    /// Where the player looks, as a vector of length 1.
    fn view(call: &Call<'_>) -> [f64; 3] {
        let view = call.host.view();
        view.map_or([0.0, -1.0, 0.0], View::vector)
    }

    /// A number from 0 to 1 that is another one at each click. `what` tells several of a click apart.
    fn chance(&self, what: u64) -> f64 {
        let number = self.context.random().branch(what).at(self.at) >> 32;
        #[allow(clippy::cast_precision_loss, reason = "32 bits")]
        let number = number as f64;
        number / f64::from(u32::MAX)
    }

    /// The horizontal direction the player looks in.
    fn facing(call: &Call<'_>) -> Direction {
        let [x, _, z] = Target::view(call);
        heading([x, z])
    }

    /// The image that was read, white everywhere without one.
    fn relief(&self) -> Arc<Relief> {
        match self.loaded {
            Some(Loaded::Relief(relief)) => Arc::clone(relief),
            _ => Arc::new(Relief::flat()),
        }
    }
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
    apply, biome, blendball, butcher, catenary, circle, cliff, clipboard, command, copypaste, cylinder, deform, dilate, erode, extinguish,
    feature, flatten, forest, gravity, height, heightmap, layer, line, lower, morph, paint, populateschematic, pull, raise, recursive, rock, scatter, scattercommand, set, shatter,
    smooth, snow, snowsmooth, sphere, spline, splatter, stencil, surface, surfacespline, sweep;
    mask, material, primary, range, scroll, secondary, size, smask, target, targetoffset, tracemask, transform, visualize;
    deletebrush, listbrush, loadbrush, none, plugin, savebrush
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

/// The brush of a binding: one of ours, or that of another plugin, which has `:` in its name.
pub fn find(name: &str, state: &State) -> Option<&'static Brush> {
    named(name).or_else(|| plugin::bound(name, state))
}

/// Our brush with this first name.
pub fn named(name: &str) -> Option<&'static Brush> {
    let mut brushes = BRUSHES.iter().copied();
    brushes.find(|brush| brush.command.names.first() == Some(&name))
}

fn bind(_: &mut Reader<'_>, call: &Call<'_>) -> Answer {
    let name = call.command.names.first().copied().unwrap_or_default();
    let brush = named(name).ok_or_else(|| Message::new("brush.gone").arg(name))?;
    bind_to(call, (brush, name), Hand::Main, None)
}

/// Binds a brush with the line of a command to the item in a hand: to both buttons, or to the right (`false`)
/// or left one (`true`), which leaves the brush of the other one.
fn bind_to(
    call: &Call<'_>,
    (brush, name): (&Brush, &str),
    hand: Hand,
    side: Option<bool>,
) -> Answer {
    let item = held::free(call, hand)?;
    let mut new = binding(call, name)?;
    if brush.uses_clipboard {
        new.clipboards = call.clipboards();
    }
    let wanted = wanted(call, brush, &new)?;
    let mark = Arc::new(());
    new.loaded = wanted.as_ref().map(|_| Loaded::Pending(Arc::clone(&mark)));
    try_out(call, &new)?;
    let builds = call.take_missing();
    if !builds.is_empty() {
        new.loaded = Some(Loaded::Pending(Arc::clone(&mark)));
    }
    plugin::with_size(call, brush, &mut new);
    let before = call
        .session
        .with(|session| session.bindings.get(&item).cloned());
    let (binding, text) = match side {
        None => (new, "brush.bound"),
        Some(is_secondary) => {
            let known = before.clone().filter(|before| {
                before.brush.is_empty() || find(&before.brush, call.state).is_some()
            });
            let mut both = known.unwrap_or_default();
            let other = both.side(!is_secondary);
            let is_shared = both.secondary.is_some() || is_secondary;
            if brush.has_left() || is_shared && named(&other.brush).is_some_and(Brush::has_left) {
                return Err(Message::new("brush.side.both").into());
            }
            if is_secondary {
                both.secondary = Some(Box::new(new));
            } else {
                new.secondary = both.secondary.take();
                both = new;
            }
            both.is_secondary_set = is_secondary;
            let text = if is_secondary {
                "brush.secondary.bound"
            } else {
                "brush.primary.bound"
            };
            (both, text)
        }
    };
    let done = Message::new(text).arg(name).arg(item.clone());
    if wanted.is_none() && builds.is_empty() {
        call.session
            .change(|session| session.bindings.insert(item, binding));
        return Ok(Outcome::reply(done));
    }
    let needs = Needs {
        own: wanted,
        builds,
        kept: None,
    };
    let grip = Grip {
        item: item.clone(),
        is_secondary: side == Some(true),
    };
    let task = loading::Loading::new(
        call,
        needs,
        (grip, mark),
        (Goal::Brush(before.map(Box::new)), done),
    )?;
    call.session
        .change(|session| session.bindings.insert(item, binding));
    Ok(Outcome::now(task))
}

/// What a brush has to read from files or from the clipboard, for its arguments.
fn wanted(call: &Call<'_>, brush: &Brush, binding: &Binding) -> Result<Option<Wanted>, Failure> {
    let Some(loads) = brush.loads else {
        return Ok(None);
    };
    let mut context = before_click(call.context()?);
    context.captured = call.captured(binding.captured.as_ref(), &binding.line)?;
    let caller = WithOwn {
        caller: call.host,
        own: call.host.own().within(context),
    };
    let mut given = Reader::new(brush.command.params, &binding.line, &caller)?;
    loads(&mut given, call)
}

/// What was typed, bound to the brush or tool `name`, with what it refers to.
pub fn binding(call: &Call<'_>, name: &str) -> Result<Binding, Message> {
    Ok(Binding {
        brush: name.to_owned(),
        line: call.line.to_owned(),
        captured: Some(capture(call, call.line)?),
        clipboards: names_builds(call.line).then(|| call.clipboards()).flatten(),
        ..Binding::default()
    })
}

/// What a text refers to now, to be kept with it.
pub fn capture(call: &Call<'_>, text: &str) -> Result<Captured, Message> {
    let mut captured = call.captured(None, text)?;
    // A clipboard may be large, so only what needs it keeps it.
    captured.clipboard = captured
        .clipboard
        .filter(|_| names_clipboard(text) || names_builds(text));
    Ok(captured)
}

/// Whether so many clicks wait for the edit of an earlier one that more are dropped.
pub fn is_busy(call: &Call<'_>) -> bool {
    let limit = usize::try_from(call.limits().get(Limit::Waiting)).unwrap_or(usize::MAX);
    call.host.waiting(call.sender) >= limit.min(call.settings.brush.max_waiting as usize)
}

/// Whether a pattern in a text remembers what it has done.
fn names_buffer(text: &str) -> bool {
    text.to_ascii_lowercase().contains("#buffer")
}

/// Finds out whether a brush works: does everything a click does but the edit.
fn try_out(call: &Call<'_>, binding: &Binding) -> Result<(), Failure> {
    let brush = find(&binding.brush, call.state);
    let brush = brush.ok_or_else(|| Message::new("brush.gone").arg(binding.brush.clone()))?;
    let context = before_click(call.context()?);
    let (Some(mut at), Some(world)) = (call.host.position(), call.host.world()) else {
        return Err(Message::new("common.players-only").into());
    };
    if let Some(heights) = call.host.heights(&world) {
        at.y = at.y.clamp(*heights.start(), *heights.end());
    }
    let sight = Sight {
        at,
        before: at.offset([0, 1, 0]),
        state: None,
        is_hit: true,
    };
    let purpose = Purpose::Trying;
    let stroke = (brush, brush.stroke);
    paint(call, stroke, (binding, purpose), (sight, world), context).map(|_| ())
}

/// What a click with a brush does. `is_left`: with the other button than usual.
pub fn stroke(
    call: &Call<'_>,
    (brush, is_left): (&'static Brush, bool),
    binding: &Binding,
    grip: &Grip,
) -> Result<Outcome, Failure> {
    if call.host.is_sneaking() {
        if matches!(binding.loaded, Some(Loaded::Object(..))) {
            call.session.change(|session| {
                if let Some(binding) = session.brush_mut(grip) {
                    binding.loaded = None;
                    binding.forget_choice();
                }
            });
            return Ok(Outcome::Hint(Message::new("brush.copypaste.forgotten")));
        }
        if brush.uses_points {
            points::remember(call, grip, Points::default());
            return Ok(Outcome::Hint(Message::new("brush.points.forgotten")));
        }
    }
    if is_busy(call) {
        return Ok(Outcome::nothing());
    }
    if !is_left && choosing::is_missing(binding) {
        return choosing::again(call, binding, grip);
    }
    match binding.loaded {
        Some(Loaded::Pending(_)) => return Ok(Outcome::Hint(Message::new("brush.loading"))),
        Some(_) => {}
        // After a restart.
        None => {
            if let Some(wanted) = wanted(call, brush, binding)? {
                let needs = Needs {
                    own: Some(wanted),
                    ..Needs::default()
                };
                return loading::again(call, needs, grip);
            }
        }
    }
    let world = call.host.world();
    let world = world.ok_or_else(|| Message::new("common.players-only"))?;
    let (sight, mut context) = aim(call, binding)?;
    let sight = above(call, sight, binding.target_offset);
    context.clicked = sight.state.or(context.clicked);
    let stroke = if is_left { brush.left } else { None };
    let stroke = stroke.unwrap_or(brush.stroke);
    let place = (sight, world.clone());
    call.clicks(sight.at);
    let own = (binding, Purpose::Click(grip));
    let mut stroked = paint(call, (brush, stroke), own, place, context)?;
    if let Some(used) = stroked.asks.take() {
        return plugin::ask(call, (brush, used), (binding, grip), sight);
    }
    let builds = call.take_missing();
    if !builds.is_empty() {
        // After a restart.
        let needs = Needs {
            builds,
            kept: binding.loaded.clone(),
            own: None,
        };
        return loading::again(call, needs, grip);
    }
    // What a click only looks for is remembered once it is found.
    if brush.uses_points && stroked.reads.is_none() {
        let points = Points {
            world,
            at: std::mem::take(&mut stroked.points),
            outlines: Vec::new(),
        };
        points::remember(call, grip, points);
    }
    finish(call, stroked)
}

/// What becomes of a click whose brush has said what to do.
fn finish(call: &Call<'_>, stroked: Stroked) -> Result<Outcome, Failure> {
    if !stroked.commands.is_empty() {
        return Ok(Outcome::Commands(stroked.commands));
    }
    match (stroked.edit, stroked.told) {
        (Some((region, operation)), _) => {
            if let Some(tell) = stroked.reads {
                let mut edit = NewEdit {
                    entities: stroked.entities,
                    generate: false,
                    recording: None,
                    tell: Some(tell),
                    is_quiet: true,
                    ..call.unmasked_edit(region, operation)
                };
                hurry(&mut edit);
                return Ok(Outcome::Edit(edit));
            }
            let edit = call.placed_click_edit(region, operation)?;
            let entities = stroked.entities.as_ref();
            let urgency = if entities.is_some_and(|all| all.within() != Within::Nowhere) {
                // Those of a few chunks, however high.
                Urgency::Interactive
            } else {
                edit.urgency
            };
            Ok(Outcome::Edit(NewEdit {
                entities: stroked.entities,
                tell: stroked.tell,
                updates: edit.updates.or(stroked.updates),
                urgency,
                ..edit
            }))
        }
        (None, Some(told)) => Ok(Outcome::Hint(told)),
        (None, None) => Ok(Outcome::nothing()),
    }
}

/// Why the work of a brush is made out.
#[derive(Clone, Copy)]
enum Purpose<'a> {
    /// To find out whether it works at all.
    Trying,
    /// To show it before the click.
    Rehearsal,
    /// For a click with this brush.
    Click(&'a Grip),
}

/// How far a brush looks and what stops its view.
#[derive(Debug)]
struct Viewing {
    range: u32,
    stops: Box<dyn Mask>,
    /// Whether the end of the range is no target.
    needs_hit: bool,
    /// Whether the place in front of the block is meant.
    is_side: bool,
}

impl Viewing {
    fn sight(&self, host: &dyn Host) -> Option<Sight> {
        let sight = host.sight(self.range, &*self.stops);
        let mut sight = sight.filter(|sight| sight.is_hit || !self.needs_hit)?;
        if self.is_side && sight.is_hit {
            sight.at = sight.before;
        }
        Some(sight)
    }
}

/// Where the player looks, as the brush is set, and what patterns and masks refer to there.
fn aim(call: &Call<'_>, binding: &Binding) -> Result<(Sight, Context), Failure> {
    let (viewing, context) = viewing(call, binding)?;
    let sight = viewing.sight(call.host);
    let missing = || Message::new("common.no-target").arg(viewing.range);
    Ok((sight.ok_or_else(missing)?, context))
}

/// How a brush looks, as it is set, and what patterns and masks refer to.
fn viewing(call: &Call<'_>, binding: &Binding) -> Result<(Viewing, Context), Failure> {
    let mut context = before_click(call.context()?);
    let farthest = call.settings.trace.max_range;
    let range = binding.range.map_or(farthest, |range| range.min(farthest));
    let ahead = match binding.target {
        Aim::Block | Aim::Side => None,
        Aim::Pitch => {
            // Straight down it is right here, straight up as far as it goes.
            let pitch = call.host.view().map_or(0.0, |view| view.pitch);
            let share = ((90.0 - f64::from(pitch)) / 180.0).clamp(0.0, 1.0);
            Some(whole(f64::from(range) * share).max(1))
        }
        Aim::Height => Some(height_above_ground(call)?.clamp(1, range)),
    };
    if let Some(far) = ahead {
        let viewing = Viewing {
            range: far,
            stops: MaskPlan::states(StateSet::new()).into_mask(&context.states),
            needs_hit: false,
            is_side: false,
        };
        return Ok((viewing, context));
    }
    let stops = binding.trace_mask.as_deref().unwrap_or(TRACE_MASK);
    context.captured = call.captured(binding.trace_captured.as_ref(), stops)?;
    let caller = WithOwn {
        caller: call.host,
        own: call.host.own().within(context),
    };
    let stops = Kind::parse(&BlockMask, stops, &caller)?;
    let stops = stops.into_mask(&context_of(&caller)?.states);
    let context = caller.own.context;
    let context = context.ok_or_else(|| Message::new("common.no-target").arg(range))?;
    let viewing = Viewing {
        range,
        stops,
        needs_hit: binding.range.is_none(),
        is_side: binding.target == Aim::Side,
    };
    Ok((viewing, context))
}

/// The place so many blocks above the one a view has found, or below it.
fn above(call: &Call<'_>, sight: Sight, blocks: i32) -> Sight {
    if blocks == 0 {
        return sight;
    }
    let at = sight.at.offset([0, blocks, 0]);
    Sight {
        at,
        before: sight.before.offset([0, blocks, 0]),
        state: call.host.state(at),
        ..sight
    }
}

/// How many free blocks are below the player.
fn height_above_ground(call: &Call<'_>) -> Result<u32, Message> {
    let feet = call.host.position();
    let feet = feet.ok_or_else(|| Message::new("common.players-only"))?;
    let states = &call.context()?.states;
    let is_free = |down: i32| {
        let state = call.host.state(feet.offset([0, -down, 0]));
        state.is_some_and(|state| states.with_fact(Fact::Air).contains(state))
    };
    let free = (1..=512).take_while(|&down| is_free(down)).count();
    Ok(u32::try_from(free).unwrap_or(u32::MAX))
}

/// What a brush does at a block of a world.
fn paint(
    call: &Call<'_>,
    (brush, stroke): (&Brush, Stroke),
    (binding, purpose): (&Binding, Purpose<'_>),
    (sight, world): (Sight, String),
    mut context: Context,
) -> Result<Stroked, Failure> {
    let at = sight.at;
    context.area = BlockBox::new(at, at);
    context.origin = Some(at);
    context.is_rehearsal = matches!(purpose, Purpose::Rehearsal);
    context.marks = Some(if !context.is_rehearsal {
        binding.marks.enter(&world);
        Arc::clone(&binding.marks)
    } else if binding.marks.are_in(&world) {
        Arc::clone(&binding.marks)
    } else {
        Arc::default()
    });
    context.builds = binding.builds.clone();
    call.uses(binding.clipboards.clone());
    let mut caller = WithOwn {
        caller: call.host,
        own: call.host.own().within(context),
    };
    // The same context, so that its random choices are others than those of the arguments.
    let mask = limit(call, &mut caller, (&binding.mask, &binding.mask_captured))?;
    let source = (&binding.source_mask, &binding.source_captured);
    let source = limit(call, &mut caller, source)?;
    let transform = transform_of(call, &mut caller, binding)?;
    if let Some(context) = &mut caller.own.context {
        context.captured = call.captured(binding.captured.as_ref(), &binding.line)?;
    }
    let context = context_of(&caller)?;
    let mut given = Reader::new(brush.command.params, &binding.line, &caller)?;
    let clipboards = brush.uses_clipboard.then(|| call.clipboards());
    let points = binding.points.of(&world);
    let outlines = binding.points.outlines_of(&world);
    let target = Target {
        at,
        world,
        context,
        clipboards: clipboards.flatten(),
        points,
        outlines,
        loaded: binding.loaded.as_ref(),
        side: side_of(sight),
        name: &binding.brush,
        is_trial: matches!(purpose, Purpose::Trying),
        grip: match purpose {
            Purpose::Click(grip) => Some(grip),
            Purpose::Trying | Purpose::Rehearsal => None,
        },
        mask,
        awaits_choice: choosing::is_missing(binding),
    };
    let mut stroked = stroke(&mut given, call, &target)?;
    if stroked.reads.is_none()
        && let Some((mut region, mut operation)) = stroked.edit
    {
        let longest = longest_build(call);
        (region, operation) = call.stamped(region, operation, longest)?;
        // Whether the brush works does not depend on what else the session has set.
        let global = match purpose {
            Purpose::Trying => None,
            Purpose::Rehearsal | Purpose::Click(_) => call.global_transform()?,
        };
        for plan in [transform, global].iter().flatten() {
            check_stretched(call, &region, plan)?;
            (region, operation) = call.moved(region, operation, plan)?;
        }
        if let Some(mask) = target.mask {
            operation = operation.masked(mask);
        }
        if let Some(source) = source {
            operation = operation.placing(source);
        }
        stroked.edit = Some((region, operation));
    }
    Ok(stroked)
}

/// The horizontal direction that is closest to a way along x and z.
fn heading([x, z]: [f64; 2]) -> Direction {
    match (x.abs() > z.abs(), x > 0.0, z > 0.0) {
        (true, true, _) => Direction::East,
        (true, false, _) => Direction::West,
        (false, _, true) => Direction::South,
        (false, _, false) => Direction::North,
    }
}

/// The turn around the upright axis that takes one horizontal direction to another.
fn turn_between(from: Direction, to: Direction) -> Turn {
    let turns = (0..4).map(|quarters| Turn::around(Axis::Y, quarters));
    let mut fitting = turns.filter(|turn| turn.direction(from) == to);
    fitting.next().unwrap_or(Turn::IDENTITY)
}

/// The side of the block through which a view came.
fn side_of(sight: Sight) -> Direction {
    let (at, before) = (sight.at, sight.before);
    let from = [before.x - at.x, before.y - at.y, before.z - at.z];
    let mut sides = Direction::ALL.into_iter();
    sides
        .find(|side| side.offset() == from)
        .unwrap_or(Direction::Up)
}

/// Reads a mask of a brush, if it has one, with what it referred to when it was set.
fn limit(
    call: &Call<'_>,
    caller: &mut WithOwn<'_, SoulEdit>,
    (mask, captured): (&Option<String>, &Option<Captured>),
) -> Result<Option<Arc<dyn Mask>>, Failure> {
    let Some(mask) = mask else {
        return Ok(None);
    };
    if let Some(context) = &mut caller.own.context {
        context.captured = call.captured(captured.as_ref(), mask)?;
    }
    let mask = Kind::parse(&BlockMask, mask, caller).map_err(|fault| fault.what)?;
    let mask = mask.into_mask(&context_of(caller)?.states);
    Ok(Some(mask.into()))
}

/// Reads the transform of a brush, if it has one, with what it referred to when it was set.
fn transform_of(
    call: &Call<'_>,
    caller: &mut WithOwn<'_, SoulEdit>,
    binding: &Binding,
) -> Result<Option<TransformPlan>, Failure> {
    let Some(transform) = &binding.transform else {
        return Ok(None);
    };
    if let Some(context) = &mut caller.own.context {
        context.captured = call.captured(binding.transform_captured.as_ref(), transform)?;
    }
    let plan = Kind::parse(&BlockTransform, transform, caller).map_err(|fault| fault.what)?;
    Ok(Some(plan))
}

/// Fails if a transform makes what a brush does larger than the player may have a brush. What the
/// brush itself does has been checked.
fn check_stretched(call: &Call<'_>, region: &Region, plan: &TransformPlan) -> Result<(), Message> {
    let bounds = region.shape.bounds();
    let (min, max) = (bounds.min(), bounds.max());
    let lengths = [max.x - min.x, max.y - min.y, max.z - min.z];
    for (length, by) in lengths.into_iter().zip(plan.stretch()) {
        if by > 1.0 {
            let radius = f64::from(length) / 2.0;
            checked_size(call, radius * by, radius)?;
        }
    }
    Ok(())
}

/// The most blocks along an axis of a build that a pattern places: as many as `/brush clipboard` takes.
fn longest_build(call: &Call<'_>) -> u32 {
    let most = call.limits().get(Limit::BrushRadius);
    let radius = u32::try_from(most).unwrap_or(LONGEST).max(BUILD_RADIUS);
    radius.saturating_mul(2).saturating_add(1).min(LONGEST)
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
