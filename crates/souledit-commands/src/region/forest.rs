//! `//forest`: lets trees grow in the region.

use soulkit::arguments;
use soulkit::command::Or;
use soulkit::command::kind::Decimal;

use crate::trees::{OneTree, Tree};
use crate::{Command, SoulEdit};

arguments! {
    struct Input for SoulEdit {
        tree: Tree = Or(OneTree, "oak"),
        density: f64 = Or(Decimal(0.0, 100.0), "5"),
    }
}

pub const COMMAND: Command = Command::with(&["/forest"], "souledit.region.forest", |given, call| {
    let region = call.region()?;
    let input = Input::read(given)?;
    input.tree.plant(call, region, input.density)
})
.text("region.forest")
.takes(Input::PARAMS);
