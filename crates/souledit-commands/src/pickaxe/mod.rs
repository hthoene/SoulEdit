//! The super pickaxe: a left click breaks blocks at once.

#[cfg(test)]
mod tests;
mod toggle;

use std::sync::Arc;

use souledit_core::common::pos::{BlockBox, BlockPos};
use souledit_core::common::shape::{Ellipsoid, Shape};
use souledit_core::common::state::{Block, Direction, StateSet};
use souledit_core::mask::MaskPlan;
use souledit_core::op::{Fill, Flood, Operation, Steps, Through};
use souledit_core::pattern::Single;
use soulkit::arguments;
use soulkit::command::Required;
use soulkit::command::kind::Whole;
use soulkit::message::Message;

use crate::blocks::states_of;
use crate::brush;
use crate::clipboard::air;
use crate::session::PickaxeMode;
use crate::{Answer, Call, Command, Group, NewEdit, Outcome, Reader, SoulEdit};

mod area;
mod recursive;
mod single;

/// `/superpickaxe …`
static GROUP: Group = Group::new(&["superpickaxe", "sp", "pickaxe"]);

/// The permission to break bedrock.
const BEDROCK: &str = "souledit.superpickaxe.bedrock";

/// The commands of this area.
pub const COMMANDS: &[&Command] = &[
    &toggle::COMMAND,
    &single::COMMAND,
    &area::COMMAND,
    &recursive::COMMAND,
];

arguments! {
    /// What the commands with a range take.
    struct Reach for SoulEdit {
        range: u32 = Required(Whole(0, 1_000)),
    }
}

/// The command that chooses a way to break. Its permission is asked at every click too.
pub fn command(mode: PickaxeMode) -> &'static Command {
    static SINGLE: Command = single::COMMAND;
    static AREA: Command = area::COMMAND;
    static RECURSIVE: Command = recursive::COMMAND;
    match mode {
        PickaxeMode::Single => &SINGLE,
        PickaxeMode::Area(_) => &AREA,
        PickaxeMode::Recursive(_) => &RECURSIVE,
    }
}

/// Chooses what breaks and switches the pickaxe on.
fn choose(call: &Call<'_>, mode: PickaxeMode, done: &'static str) -> Outcome {
    call.session.change(|session| {
        session.pickaxe.mode = mode;
        session.pickaxe.is_on = true;
    });
    let done = Message::new(done);
    Outcome::reply(match mode.range() {
        Some(range) => done.arg(range),
        None => done,
    })
}

/// The typed range if it is not too large.
fn range(given: &mut Reader<'_>, call: &Call<'_>) -> Result<u32, crate::Failure> {
    let range = Reach::read(given)?.range;
    let most = call.settings.superpickaxe.max_range;
    if range > most {
        return Err(Message::new("pickaxe.too-far").arg(most).into());
    }
    Ok(range)
}

/// Breaks what a click on a block breaks.
pub fn strike(call: &Call<'_>, mode: PickaxeMode, at: BlockPos) -> Answer {
    let (Some(state), Some(world)) = (call.host.state(at), call.host.world()) else {
        return Ok(Outcome::nothing());
    };
    call.clicks(at);
    let context = call.context()?;
    let states = &context.states;
    let is_bedrock = states_of(states, &["bedrock"]).contains(state);
    if brush::is_busy(call) || (is_bedrock && !call.host.may(BEDROCK)) {
        return Ok(Outcome::nothing());
    }
    let settings = &call.settings.superpickaxe;
    let most = settings.max_range;
    let block = BlockBox::new(at, at);
    let (shape, drops): (Arc<dyn Shape>, _) = match mode {
        PickaxeMode::Single => (Arc::new(block), settings.drops),
        PickaxeMode::Area(range) => (Arc::new(block.grown(range.min(most))), settings.drops_many),
        PickaxeMode::Recursive(range) => (
            Arc::new(Ellipsoid::new(at, [f64::from(range.min(most)); 3])),
            settings.drops_many,
        ),
    };
    let region = call.region_of(world, shape)?;
    let (shared, air) = (Arc::clone(&context.shared), Single(air(states)?));
    let kind = || -> StateSet {
        let block = states.block_of(state);
        let numbers = block.into_iter().flat_map(Block::states);
        numbers.filter_map(|number| states.state(number)).collect()
    };
    let remove = |shape, mask| {
        Operation::Block(Box::new(Fill {
            shape,
            mask,
            pattern: Box::new(air),
            shared: Arc::clone(&context.shared),
        }))
    };
    let operation = match mode {
        PickaxeMode::Single => remove(Arc::clone(&region.shape), None),
        PickaxeMode::Area(_) => {
            let same = MaskPlan::states(kind()).into_mask(states);
            remove(Arc::clone(&region.shape), Some(same))
        }
        PickaxeMode::Recursive(_) => {
            let flood = Flood {
                start: Arc::new(block),
                within: Arc::clone(&region.shape),
                through: Through::SameKind(Arc::clone(states)),
                steps: Steps::Sides(&Direction::ALL),
                limit: u64::MAX,
                holds_others: true,
                shared: Arc::clone(&shared),
            };
            flood.then(move |reached| {
                let fill = Fill {
                    shape: Arc::new(reached.blocks?),
                    mask: None,
                    pattern: Box::new(air),
                    shared,
                };
                Some(Operation::Block(Box::new(fill)))
            })
        }
    };
    Ok(Outcome::Edit(NewEdit {
        drops,
        ..call.click_edit(region, operation)?
    }))
}
