//! Tools: what a click with an item does to the block it hits. A new tool is one file here and
//! its name in the first list below.

#[cfg(test)]
mod tests;

use std::sync::Arc;

use souledit_core::common::context::Context;
use souledit_core::common::pos::{BlockBox, BlockPos};
use souledit_core::common::state::{Direction, StateId};
use souledit_core::op::Operation;
use soulkit::command::caller::WithOwn;
use soulkit::message::Message;

use crate::blocks::before_click;
use crate::brush::{self, held};
use crate::click::Click;
use crate::edit::Region;
use crate::limits::Limit;
use crate::run::context_of;
use crate::session::Binding;
use crate::{Answer, Call, Command, Failure, Group, Hand, Outcome, Param, Reader};

/// `/tool …`
static GROUP: Group = Group::new(&["tool"]);

/// A kind of tool.
pub struct Tool {
    /// The command that binds it.
    pub command: Command,
    /// Reads the arguments, to find out whether they are right when it is bound.
    check: Check,
    right: Use,
    left: Use,
}

type Check = fn(&mut Reader<'_>, &Call<'_>) -> Result<(), Failure>;

/// Reads the arguments a tool was bound with and answers what a click does.
type Run = fn(&mut Reader<'_>, &Call<'_>, &Clicked<'_>) -> Answer;

/// What one of the two buttons does.
enum Use {
    Nothing,
    /// Something with a block within reach.
    Near(Run),
    /// Something with the block the player looks at, however far away.
    Far(Run),
    /// Something that finds its place itself.
    Own(fn(&Call<'_>) -> Answer),
}

/// What was clicked.
struct Clicked<'a> {
    /// The block.
    at: BlockPos,
    /// The side of it.
    side: Direction,
    state: StateId,
    /// The id of the world.
    world: String,
    /// What patterns and masks refer to at this click.
    context: &'a Context,
    binding: &'a Binding,
    /// The id of the item.
    item: &'a str,
}

impl Tool {
    /// A tool that does nothing yet.
    const fn new(command: Command, check: Check) -> Self {
        Self {
            command,
            check,
            right: Use::Nothing,
            left: Use::Nothing,
        }
    }

    /// The same with a right click.
    const fn right(mut self, right: Use) -> Self {
        self.right = right;
        self
    }

    /// The same with a left click.
    const fn left(mut self, left: Use) -> Self {
        self.left = left;
        self
    }
}

/// Declares the modules of this area and lists its commands: tools and the rest.
macro_rules! tools {
    ($($tool:ident),*; $($other:ident),*) => {
        $(mod $tool;)*
        $(mod $other;)*

        /// The commands of this area.
        pub const COMMANDS: &[&Command] = &[
            $(&$tool::TOOL.command,)*
            $(&$other::COMMAND,)*
        ];

        /// All tools.
        const TOOLS: &[&Tool] = &[$(&$tool::TOOL),*];
    };
}

tools! {
    cycler, deltree, farwand, floodfill, info, inspect, lrbuild, navwand, repl, selwand, stacker, tree;
    getlighting, nbtinfo, none
}

/// The command that binds a tool.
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

/// The tool with this first name.
pub fn named(name: &str) -> Option<&'static Tool> {
    let mut tools = TOOLS.iter().copied();
    tools.find(|tool| tool.command.names.first() == Some(&name))
}

fn bind(_: &mut Reader<'_>, call: &Call<'_>) -> Answer {
    let name = call.command.names.first().copied().unwrap_or_default();
    let tool = named(name).ok_or_else(|| Message::new("brush.gone").arg(name))?;
    let caller = WithOwn {
        caller: call.host,
        own: call.host.own().within(before_click(call.context()?)),
    };
    let mut given = Reader::new(call.command.params, call.line, &caller)?;
    (tool.check)(&mut given, call)?;
    let binding = brush::binding(call, name)?;
    let item = held::item(call, Hand::Main)?;
    let done = Message::new("tool.bound").arg(name).arg(item.clone());
    let wands = &call.settings.wand;
    let is_own = match name {
        "selwand" => item == wands.item,
        "navwand" => item == wands.navigation_item,
        _ => false,
    };
    if is_own {
        call.session.change(|session| {
            if name == "selwand" {
                session.selections.wand_off = false;
            } else {
                session.navigation_off = false;
            }
            session.bindings.remove(&item);
        });
        return Ok(Outcome::reply(done));
    }
    let item = held::free(call, Hand::Main)?;
    call.session
        .change(|session| session.bindings.insert(item, binding));
    Ok(Outcome::reply(done))
}

/// What a click with a tool on `item` does.
pub fn apply(call: &Call<'_>, tool: &Tool, binding: &Binding, item: &str, click: Click) -> Answer {
    let button = if click.is_left {
        &tool.left
    } else {
        &tool.right
    };
    let (run, at, side) = match button {
        Use::Nothing => return Ok(Outcome::nothing()),
        Use::Own(run) => return run(call),
        Use::Near(run) => match click.on {
            Some((at, side)) => (run, at, side),
            None => return Ok(Outcome::nothing()),
        },
        Use::Far(run) => {
            let sight = call.sight(call.settings.trace.max_range)?;
            let towards = |side: &Direction| sight.at.offset(side.offset()) == sight.before;
            let side = Direction::ALL.into_iter().find(towards);
            // Only a player inside of the block looks at none of its sides.
            (run, sight.at, side.unwrap_or(Direction::Up))
        }
    };
    let (Some(state), Some(world)) = (call.host.state(at), call.host.world()) else {
        return Ok(Outcome::nothing());
    };
    call.clicks(at);
    let mut context = call.context()?.clone();
    context.captured = call.captured(binding.captured.as_ref(), &binding.line)?;
    context.clicked = Some(state);
    context.area = BlockBox::new(at, at);
    context.origin = Some(at);
    binding.marks.enter(&world);
    context.marks = Some(Arc::clone(&binding.marks));
    context.builds = binding.builds.clone();
    call.uses(binding.clipboards.clone());
    let caller = WithOwn {
        caller: call.host,
        own: call.host.own().within(context),
    };
    let mut given = Reader::new(tool.command.params, &binding.line, &caller)?;
    let clicked = Clicked {
        at,
        side,
        state,
        world,
        context: context_of(&caller)?,
        binding,
        item,
    };
    run(&mut given, call, &clicked)
}

/// Orders the edit of a click, unless too many wait already.
fn edit(call: &Call<'_>, region: Region, operation: Operation) -> Answer {
    if brush::is_busy(call) {
        return Ok(Outcome::nothing());
    }
    Ok(Outcome::Edit(call.click_edit(region, operation)?))
}

/// Changes what a tool remembers.
fn remember(call: &Call<'_>, clicked: &Clicked<'_>, change: impl FnOnce(&mut Binding)) {
    call.session.change(|session| {
        // The player may have bound something else meanwhile.
        let bound = session.bindings.get_mut(clicked.item);
        if let Some(binding) = bound.filter(|bound| bound.brush == clicked.binding.brush) {
            change(binding);
        }
    });
}

/// Fails if a tool may not reach so far.
fn check_range(call: &Call<'_>, range: f64) -> Result<(), Failure> {
    let most = call.limits().get(Limit::Radius);
    #[allow(clippy::cast_precision_loss, reason = "no range is as large as 2^52")]
    if range > most as f64 {
        return Err(Message::new("tool.too-far").arg(most).into());
    }
    Ok(())
}
