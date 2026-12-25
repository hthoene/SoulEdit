//! Brushes of other plugins: bound and set like ours, but their plugin says what a click does.
//!
//! No tick waits for it. A click becomes a [`Question`]; whoever can call plugins gets the answer in
//! the background and goes on with it on a later tick, as if the click had happened then.

use std::sync::Arc;

use souledit_core::clipboard::{Filter, HeldClipboard};
use souledit_core::common::context::{Context, Held};
use souledit_core::common::pos::BlockPos;
use souledit_core::foreign::{Entry, Fault, Kind as Added, Names, Wrong};
use souledit_core::mask::MaskPlan;
use souledit_core::op::{Fill, Given, Operation};
use souledit_core::trace::Sight;
use soulkit::arguments;
use soulkit::command::caller::{Caller, WithOwn};
use soulkit::command::kind::{SIZE, Word};
use soulkit::command::{Kind, Many, Optional, Required, args, help};
use soulkit::message::{Message, Tone};

use super::side::{BrushLine, Typed, bind_typed};
use super::{Brush, GROUP, Purpose, Stroked, Target, checked_size, finish, paint};
use crate::blocks::{BlockMask, BlockPattern, Later, before_click};
use crate::click::above_the_hotbar;
use crate::clipboard::pasting::{Parts, paste_into};
use crate::foreign::{Refused, Step, read_sections, shape_of, turned};
use crate::limits::Limit;
use crate::run::context_of;
use crate::session::{Binding, Grip, Sender};
use crate::{COMMANDS, Call, Command, Failure, Group, Hand, Host, Outcome, SoulEdit, State};

/// The permission for all of them.
const PERMISSION: &str = "souledit.brush.plugin";

arguments! {
    struct Line for SoulEdit {
        brush: Typed = Required(BrushLine { with_ours: false }),
    }
}

pub const COMMAND: Command = Command::with(&[], PERMISSION, |given, call| {
    let Line { brush } = Line::read(given)?;
    bind_typed(call, Hand::Main, brush, None)
})
.within(&GROUP)
.text("brush.plugin")
.takes(Line::PARAMS)
.player();

arguments! {
    struct Plain for SoulEdit {
        radius: Option<f64> = Optional(SIZE),
        arguments: Vec<String> = Many(Word),
    }
}

arguments! {
    struct Patterned for SoulEdit {
        pattern: String = Required(Later(BlockPattern)),
        radius: Option<f64> = Optional(SIZE),
        arguments: Vec<String> = Many(Word),
    }
}

/// What a binding with a brush of a plugin that takes no pattern does. Nobody types its command.
static PLAIN: Brush = Brush::new(
    Command::with(&[], PERMISSION, |_, _| Ok(Outcome::nothing()))
        .within(&GROUP)
        .text("brush.plugin")
        .takes(Plain::PARAMS)
        .player(),
    |given, call, target| {
        let Plain { radius, arguments } = Plain::read(given)?;
        used(call, target, (None, radius, arguments))
    },
);

/// The same for one that takes a pattern.
static PATTERNED: Brush = Brush::new(
    Command::with(&[], PERMISSION, |_, _| Ok(Outcome::nothing()))
        .within(&GROUP)
        .text("brush.plugin")
        .takes(Patterned::PARAMS)
        .player(),
    |given, call, target| {
        let Patterned {
            pattern,
            radius,
            arguments,
        } = Patterned::read(given)?;
        used(call, target, (Some(pattern), radius, arguments))
    },
);

/// What a plugin is asked when somebody clicks with its brush.
#[derive(Clone, Debug, PartialEq)]
pub struct Used {
    /// The id of the plugin.
    pub plugin: String,
    /// The name of the brush.
    pub name: String,
    /// What was typed behind the radius.
    pub arguments: Vec<String>,
    /// For random choices.
    pub seed: u64,
    /// Who clicks.
    pub player: u128,
    /// The id of the world.
    pub world: String,
    /// The block it works at.
    pub at: BlockPos,
    /// Its size.
    pub size: f64,
    /// The pattern as typed, if it takes one.
    pub pattern: Option<String>,
}

/// What a plugin wants a click to do.
#[derive(Clone, Debug)]
pub struct Drawn {
    /// The edit.
    pub step: Step,
    /// The clipboard of the plugin that it names, if it does.
    pub clipboard: Option<HeldClipboard>,
}

/// What became of a question. `None`: the click does nothing.
pub type Reply = Result<Option<Drawn>, Wrong>;

/// A click that goes on once its plugin has answered.
pub struct Question<T> {
    /// What to ask. Not on a tick, for the plugin may take its time.
    pub used: Used,
    /// What to do then, on a tick of the player's world.
    pub then: Then<T>,
}

/// Goes on with a reply.
pub type Then<T> = Box<dyn FnOnce(&dyn Host, Reply) -> T + Send>;

impl<T> std::fmt::Debug for Question<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Question").field(&self.used).finish()
    }
}

#[allow(
    clippy::needless_pass_by_value,
    reason = "what a failed call gives away"
)]
fn told(fault: Fault) -> Message {
    fault.text().into()
}

/// The name that means this brush of this plugin whatever else there is.
fn whole_name(entry: &Entry) -> String {
    format!("{}:{}", entry.plugin(), entry.name())
}

const fn brush_of(entry: &Entry) -> &'static Brush {
    if entry.takes_pattern() {
        &PATTERNED
    } else {
        &PLAIN
    }
}

/// The brush of a binding with the name of a plugin in it. If nobody knows it, a click says that the
/// plugin is gone.
pub(super) fn bound(name: &str, state: &State) -> Option<&'static Brush> {
    name.contains(':').then(|| {
        let names = state.plugins();
        let entry = names.typed(Added::Brush, name);
        entry.map_or(&PLAIN, |entry| brush_of(entry))
    })
}

fn known(caller: &dyn Caller<SoulEdit>) -> Option<&Arc<Names>> {
    let context = caller.own().context.as_ref()?;
    Some(&context.foreign.as_ref()?.names)
}

/// The brush that somebody types with this name, and its whole name. `None` if there is none.
pub(super) fn typed(
    name: &str,
    caller: &dyn Caller<SoulEdit>,
) -> Option<Result<(&'static Brush, String), Message>> {
    let entry = known(caller)?.typed(Added::Brush, name)?;
    if !caller.may(PERMISSION) {
        return None;
    }
    let there = entry.is_there().map_err(told);
    Some(there.map(|()| (brush_of(entry), whole_name(entry))))
}

/// The brushes that are there, with the names to type.
pub(super) fn all(caller: &dyn Caller<SoulEdit>) -> impl Iterator<Item = (String, &Entry)> {
    let names = known(caller).filter(|_| caller.may(PERMISSION));
    let all = names.into_iter().flat_map(|names| names.all(Added::Brush));
    all.map(|(name, entry)| {
        let is_ours = super::BRUSHES
            .iter()
            .any(|brush| brush.command.is_called(&name));
        let name = if is_ours { whole_name(entry) } else { name };
        (name, entry)
    })
}

/// Lists the commands of a group, with the brushes of other plugins behind ours.
pub fn list_group(group: &'static Group, host: &dyn Host) -> Vec<Message> {
    let mut lines = help::group(group, COMMANDS, host);
    if group.names == GROUP.names {
        lines.extend(all(host).map(|(name, entry)| {
            let pattern = if entry.takes_pattern() { " <pattern>" } else { "" };
            let form = format!("/brush {name}{pattern} [radius={}]", entry.size());
            let form = format!("{form} {}", entry.usage());
            let about = Message::new("general.patterns.of-plugin");
            let about = about.arg(Message::text(entry.help()).tone(Tone::Quiet)).arg(entry.plugin());
            Message::dotted([Message::text(form.trim_end()).tone(Tone::Accent), about])
        }));
    }
    lines
}

/// Writes the size of a brush into its line if nobody has typed one, so that `/size` and the wheel
/// have something to change.
pub(super) fn with_size(call: &Call<'_>, brush: &Brush, binding: &mut Binding) {
    if super::held::argument(call, binding, "radius").is_some() {
        return;
    }
    let names = call.state.plugins();
    if let Some(entry) = names.typed(Added::Brush, &binding.brush) {
        let size = entry.size().to_string();
        let params = brush.command.params;
        let line = args::with_value(params, &binding.line, ("radius", &size), call.host);
        if let Some(line) = line {
            line.trim_start().clone_into(&mut binding.line);
        }
    }
}

/// What a click does: first it asks, and once there is an answer, it does what that says.
fn used(
    call: &Call<'_>,
    target: &Target<'_>,
    (pattern, radius, arguments): (Option<String>, Option<f64>, Vec<String>),
) -> Result<Stroked, Failure> {
    let names = call.state.plugins();
    let gone = || Message::new("brush.gone").arg(target.name);
    let entry = names.typed(Added::Brush, target.name).ok_or_else(gone)?;
    if let Some(drawn) = call.drawn() {
        return change(call, target, entry, drawn);
    }
    entry.is_there().map_err(told)?;
    let size = checked_size(call, radius.unwrap_or(entry.size()), entry.size())?;
    if target.is_trial {
        entry.check(&arguments).map_err(told)?;
        return Ok(Stroked::default());
    }
    let Sender::Player(player) = call.sender else {
        return Err(Message::new("common.players-only").into());
    };
    let asks = Used {
        plugin: entry.plugin().to_owned(),
        name: entry.name().to_owned(),
        arguments,
        // Fields hold no larger numbers.
        seed: call.host.seed() >> 1,
        player,
        world: target.world.clone(),
        at: target.at,
        size,
        pattern,
    };
    Ok(Stroked {
        asks: Some(asks),
        ..Stroked::default()
    })
}

/// The edit that a plugin has answered, as one of the player.
fn change(
    call: &Call<'_>,
    target: &Target<'_>,
    entry: &Entry,
    Drawn { step, clipboard }: Drawn,
) -> Result<Stroked, Failure> {
    let nonsense = |what: String| Message::from(entry.fault(Wrong::Nonsense(what)).text());
    let refused = |refused: Refused| match refused {
        Refused::Wrong(field, what) => nonsense(format!("{field}: {what}")),
        Refused::Limit(what, _) => nonsense(what),
        Refused::BadArea(why) => why,
        _ => nonsense("this step cannot be done".to_owned()),
    };
    let here = |world: &str| {
        let elsewhere = || nonsense(format!("world: {world} is not that of the click"));
        (world == target.world).then_some(()).ok_or_else(elsewhere)
    };
    let context = target.context;
    let (region, operation, entities) = match step {
        Step::Set {
            world,
            area,
            pattern,
            mask,
            ..
        } => {
            here(&world)?;
            let shape = shape_of(&world, area).map_err(refused)?;
            let region = call.region_of(world, shape)?;
            let caller = texts(call, context, clipboard.as_ref());
            let mask = mask.map(|mask| read(call, &caller, &BlockMask, &mask));
            let mask = mask.transpose()?;
            let fill = Fill {
                shape: Arc::clone(&region.shape),
                mask: mask.map(|mask| mask.into_mask(&context.states)),
                pattern: read(call, &caller, &BlockPattern, &pattern)?,
                shared: Arc::clone(&context.shared),
            };
            (region, Operation::Block(Box::new(fill)), None)
        }
        Step::Paste(order) => {
            here(&order.world)?;
            let missing = || nonsense("clipboard: there is none".to_owned());
            let held = clipboard.ok_or_else(missing)?;
            let most = call.limits().get(Limit::Entities);
            let held = turned(&order, &held, most).map_err(refused)?;
            let covered = Arc::new(held.bounds_at(order.at));
            let region = call.region_of(order.world, covered)?;
            let caller = texts(call, context, Some(&held));
            let mask = order.mask.map(|mask| read(call, &caller, &BlockMask, &mask));
            let parts = Parts {
                air: order.air,
                void: false,
                mask: mask.transpose()?,
                biomes: order.biomes,
                entities: order.entities,
            };
            let (operation, entities) =
                paste_into(&region, &held, order.at, (parts, most), context);
            (region, operation, entities)
        }
        Step::Blocks { world, sections } => {
            here(&world)?;
            let (all, sections) = read_sections(sections, &context.states).map_err(refused)?;
            let region = call.region_of(world, Arc::new(all))?;
            let operation = Given::new(sections, region.shape.bounds());
            let operation = Operation::Block(Box::new(operation));
            // What the player may not place stays as it is, as with a pattern.
            let operation = if context.forbidden.is_empty() {
                operation
            } else {
                let allowed = context.states.all_but(&context.forbidden);
                let allowed = MaskPlan::states(allowed).into_mask(&context.states);
                operation.placing(allowed.into())
            };
            (region, operation, None)
        }
        Step::Build { .. } => return Err(nonsense("a brush does one step".to_owned()).into()),
    };
    Ok(Stroked {
        entities,
        ..(region, operation).into()
    })
}

/// Who reads the texts of an answer: the player, but `#clipboard` can be that of the plugin.
fn texts<'a>(
    call: &Call<'a>,
    context: &Context,
    clipboard: Option<&HeldClipboard>,
) -> WithOwn<'a, SoulEdit> {
    let mut context = context.clone();
    if let Some(held) = clipboard {
        let tile = held.tile(&context.states, Filter::default());
        context.captured.clipboard = Some(tile.into());
    }
    WithOwn {
        caller: call.host,
        own: call.host.own().within(context),
    }
}

/// Reads a text of an answer. What is wrong in it has no place in what the player has typed.
fn read<K: Kind<SoulEdit>>(
    call: &Call<'_>,
    caller: &WithOwn<'_, SoulEdit>,
    kind: &K,
    text: &str,
) -> Result<K::Value, Failure> {
    let blocks = &context_of(caller)?.captured.blocks;
    for held in Held::named_in(text) {
        blocks.look_up(held, || call.held_block(held));
    }
    Ok(kind.parse(text, caller).map_err(|fault| fault.what)?)
}

/// A click that goes on when its plugin has answered.
pub(super) fn ask(
    call: &Call<'_>,
    (brush, used): (&'static Brush, Used),
    (binding, grip): (&Binding, &Grip),
    sight: Sight,
) -> Result<Outcome, Failure> {
    // One at a time, or a slow plugin gets more and more of them.
    let Some(open) = call.session.ask_plugin() else {
        let (plugin, what) = (used.plugin, Wrong::Busy);
        return Err(told(Fault { plugin, what }).into());
    };
    let click = Click::new(call, (brush, &used), binding, sight);
    let grip = grip.clone();
    let then = move |host: &dyn Host, reply| {
        drop(open);
        let done = click.go_on(host, reply, Purpose::Click(&grip), |call, stroked| {
            call.once_fetched(finish(call, stroked)?)
        });
        above_the_hotbar(done.map(|done| done.unwrap_or_else(Outcome::nothing)))
    };
    Ok(Outcome::Ask(Question {
        used,
        then: Box::new(then),
    }))
}

/// All that is needed to go on with a click later.
pub(super) struct Click {
    brush: &'static Brush,
    binding: Binding,
    sight: Sight,
    sender: Sender,
    state: Arc<State>,
    world: String,
    /// Of the random choices.
    seed: u64,
    plugin: String,
}

impl Click {
    pub(super) fn new(
        call: &Call<'_>,
        (brush, used): (&'static Brush, &Used),
        binding: &Binding,
        sight: Sight,
    ) -> Self {
        Self {
            brush,
            binding: binding.clone(),
            sight,
            sender: call.sender,
            state: Arc::clone(call.state),
            world: used.world.clone(),
            seed: call.host.seed(),
            plugin: used.plugin.clone(),
        }
    }

    /// Does what was answered. `None` if that is nothing.
    pub(super) fn go_on<T>(
        self,
        host: &dyn Host,
        reply: Reply,
        purpose: Purpose<'_>,
        finish: impl FnOnce(&Call<'_>, Stroked) -> Result<T, Failure>,
    ) -> Result<Option<T>, Failure> {
        let (plugin, binding) = (self.plugin, self.binding);
        let drawn = reply.map_err(|what| told(Fault { plugin, what }))?;
        // Whoever is elsewhere by now has nothing of it.
        let Some(drawn) = drawn.filter(|_| host.world().as_ref() == Some(&self.world)) else {
            return Ok(None);
        };
        host.set_seed(self.seed);
        // As the player has typed it, for the history.
        let line = format!("{} {}", binding.brush, binding.line);
        let command = &self.brush.command;
        let call = Call::new(command, &line, self.sender, &self.state, host)?;
        let mut context = before_click(call.context()?);
        context.clicked = self.sight.state.or(context.clicked);
        call.clicks(self.sight.at);
        call.draws(drawn);
        let stroke = (self.brush, self.brush.stroke);
        let place = (self.sight, self.world);
        let stroked = paint(&call, stroke, (&binding, purpose), place, context)?;
        finish(&call, stroked).map(Some)
    }
}
