//! `/brush forest`: lets trees grow around the target.

use std::sync::Arc;

use souledit_core::op::{Forest, Operation, TREE_AREA, TreePlanner, TreeSite};
use soulkit::arguments;
use soulkit::command::{Or, Required};
use soulkit::command::kind::{Decimal, SIZE};
use soulkit::message::Message;

use super::shape::{BrushShape, SHAPE};
use super::{Brush, Target, binds};
use crate::trees::{OneTree, Tree, loose, unknown};
use crate::SoulEdit;

arguments! {
    struct Input for SoulEdit {
        shape: BrushShape = Required(SHAPE),
        radius: f64 = Or(SIZE, "5"),
        density: f64 = Or(Decimal(0.0, 100.0), "20"),
        tree: Tree = Required(OneTree),
    }
}

/// Fails if the server knows no tree with the id a player has typed.
fn check(tree: &Tree, planner: &dyn TreePlanner, target: &Target<'_>) -> Result<(), Message> {
    if !tree.is_foreign {
        return Ok(());
    }
    let nothing = vec![0; TREE_AREA * TREE_AREA * 16];
    // The tree stands in the chunk in the middle.
    let min = target.at.section().bounds().min().offset([-16, 0, -16]);
    for kind in &tree.features {
        let site = TreeSite {
            kind,
            at: target.at,
            seed: 0,
            min,
            states: &nothing,
        };
        planner.plan(&site).ok_or_else(|| unknown(kind))?;
    }
    Ok(())
}

pub const BRUSH: Brush = Brush::new(
    binds(
        &["forest"],
        "souledit.brush.forest",
        "brush.forest",
        Input::PARAMS,
    ),
    |given, call, target| {
        let input = Input::read(given)?;
        let tree = input.tree;
        let region = input.shape.region(call, target, input.radius)?;
        let planner = call.host.trees();
        let planner = planner.ok_or_else(|| Message::new("common.starting"))?;
        check(&tree, &*planner, target)?;
        let states = &target.context.states;
        let forest = Forest {
            shape: Arc::clone(&region.shape),
            density: input.density,
            ground: tree.ground(states),
            blocked: tree.blocked(states),
            kinds: tree.features,
            loose: loose(states),
            planner,
            random: target.context.random(),
        };
        Ok((region, Operation::placement(forest)).into())
    },
);
