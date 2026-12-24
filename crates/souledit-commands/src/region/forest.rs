//! `//forest`: lets trees grow in the region.

use soulkit::arguments;
use soulkit::command::Preset;
use soulkit::command::kind::Decimal;

use crate::trees::{OneTree, Tree};
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        tree: Tree = Preset(OneTree, "oak", "forest-tree", "The kind of tree of //forest."),
        density: f64 = Preset(Decimal(0.0, 100.0), "5", "forest-density", "In how many percent of the columns //forest plants a tree."),
    }
}

pub const COMMAND: Command = Command::with(&["/forest"], "souledit.region.forest", |given, call| {
    let region = call.region()?;
    let input = Input::read(given)?;
    input.tree.plant(call, region, input.density)
})
.text("region.forest")
.takes(Input::PARAMS);
