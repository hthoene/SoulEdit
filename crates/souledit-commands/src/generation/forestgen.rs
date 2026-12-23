//! `/forestgen`: lets trees grow around you.

use soulkit::arguments;
use soulkit::command::Or;
use soulkit::command::kind::{Decimal, Whole};

use super::building::square;
use crate::trees::{OneTree, Tree};
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        size: u32 = Or(Whole(0_u32, 1_000_000), "10"),
        tree: Tree = Or(OneTree, "oak"),
        density: f64 = Or(Decimal(0.0, 100.0), "5"),
    }
}

pub const COMMAND: Command =
    Command::with(&["forestgen"], "souledit.generation.forest", |given, call| {
        let input = Input::read(given)?;
        let region = square(call, input.size)?;
        input.tree.plant(call, region, input.density)
    })
    .text("generation.forestgen")
    .takes(Input::PARAMS);
