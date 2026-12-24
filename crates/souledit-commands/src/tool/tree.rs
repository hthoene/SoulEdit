//! `/tool tree`: lets a tree grow on the clicked block.

use std::sync::Arc;

use souledit_core::common::pos::BlockBox;
use souledit_core::op::Operation;
use soulkit::arguments;
use soulkit::command::Preset;
use soulkit::message::{Message, Tone};

use super::{Tool, Use, binds, edit};
use crate::trees::{OneTree, Tree};
use crate::{Outcome, SoulEdit, Tell};

arguments! {
    struct Input for SoulEdit {
        tree: Tree = Preset(OneTree, "oak", "tool-tree-tree", "The kind of tree of /tool tree."),
    }
}

pub const TOOL: Tool = Tool::new(
    binds(
        &["tree"],
        "souledit.tool.tree",
        "tool.tree",
        Input::PARAMS,
    )
    .familiar(&["tree"]),
    |given, call| {
        let at = call.host.position();
        let at = at.ok_or_else(|| Message::new("common.players-only"))?;
        let tree = Input::read(given)?.tree;
        let shape = Arc::new(BlockBox::new(at, at));
        tree.forest(shape, 100.0, at, call.context()?, call.host.trees())?;
        Ok(())
    },
)
.right(Use::Near(|given, call, clicked| {
    let tree = Input::read(given)?.tree;
    let ground = Arc::new(BlockBox::new(clicked.at, clicked.at));
    let region = call.region_of(clicked.world.clone(), ground)?;
    let forest = tree.forest(
        Arc::clone(&region.shape),
        100.0,
        clicked.at,
        clicked.context,
        call.host.trees(),
    )?;
    let mut outcome = edit(call, region, Operation::placement(forest))?;
    if let Outcome::Edit(edit) = &mut outcome {
        edit.tell = Some(Tell::new(|summary| {
            let no_room = || Message::new("tool.tree.no-room").tone(Tone::Error);
            (summary.changed == 0).then(no_room).into_iter().collect()
        }));
    }
    Ok(outcome)
}));
