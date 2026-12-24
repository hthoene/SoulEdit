//! `/forestgen`: lets trees grow around you.

use soulkit::arguments;
use soulkit::command::Preset;
use soulkit::command::kind::{Decimal, Whole};

use super::building::square;
use crate::trees::{OneTree, Tree};
use crate::{Command, SoulEdit};
use crate::sizes::within_radius;

arguments! {
    struct Input for SoulEdit {
        size: u32 = Preset(within_radius(Whole(0_u32, 1_000_000)), "10", "forestgen-size", "How far around you /forestgen plants, in blocks."),
        tree: Tree = Preset(OneTree, "oak", "forestgen-tree", "The kind of tree of /forestgen."),
        density: f64 = Preset(Decimal(0.0, 100.0), "5", "forestgen-density", "In how many percent of the columns /forestgen plants a tree."),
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
