//! Jobs in small pieces, as in the WASM build: the same results, and brushes that wait for nobody.

use super::*;
use crate::common::shape::Ellipsoid;
use crate::expr::{Formula, Space};
use crate::op::{Deform, Generate, Hollow};
use crate::parse::Context;

/// What an edit makes of hills, how many blocks it changed and in how many pieces.
fn outcome<const SMALL: bool>(
    edit: fn(BlockBox, &Context) -> Operation,
) -> (Vec<Option<StateId>>, u64, u64) {
    let (world, context) = landscape(5);
    let bounds = area([-9, 2, -20], [40, 46, 17]);
    let mut sim = Simulation::<SMALL>::new(1, 1);
    for at in blocks(bounds.grown(4)) {
        if let Some(state) = world.state(at) {
            sim.world.set_state(at, state);
        }
    }
    sim.submit(1, Urgency::Bulk, edit(bounds, &context));
    let summary = sim.finish().remove(0).summary;
    assert_eq!(summary.end, End::Done);
    let after = blocks(bounds).map(|at| sim.world.state(at)).collect();
    (after, summary.changed, sim.executor.pieces())
}

fn filled(bounds: BlockBox, mask: &str, pattern: &str, context: &Context) -> Fill {
    Fill {
        shape: Arc::new(bounds),
        mask: Some(crate::mask::parse(mask, context).unwrap()),
        pattern: pattern::parse(pattern, context).unwrap(),
        shared: Arc::clone(&context.shared),
    }
}

fn generated(bounds: BlockBox, is_hollow: bool, context: &Context) -> Operation {
    Operation::Block(Box::new(Generate {
        shape: Arc::new(Ellipsoid::inside(&bounds)),
        formula: Formula::parse("x^2+y^2+z^2<0.7", Space::filling(&bounds), &[], context).unwrap(),
        is_hollow,
        pattern: pattern::parse("glass", context).unwrap(),
        by_number: None,
        shared: Arc::clone(&context.shared),
    }))
}

#[test]
fn small_pieces_change_the_same_blocks() {
    let edits: [fn(BlockBox, &Context) -> Operation; 7] = [
        |bounds, context| {
            let fill = filled(bounds, "=(x+y*z)%3-1", "=(x+z)%2+1", context);
            Operation::Block(Box::new(fill))
        },
        |bounds, context| {
            let fill = filled(bounds, ">stone", "glass", context);
            Operation::Block(Box::new(fill))
                .masked(crate::mask::parse("=x%2", context).unwrap().into())
        },
        |bounds, context| generated(bounds, false, context),
        |bounds, context| generated(bounds, true, context),
        |bounds, context| {
            let text = "gmegabuf(0,gmegabuf(0)+1)%5-1";
            let fill = filled(bounds, &format!("={text}"), &format!("={text}"), context);
            Operation::Block(Box::new(fill))
        },
        |bounds, context| {
            let deform = Deform {
                shape: Arc::new(bounds),
                formula: Formula::parse("y-=2;x+=z%3", Space::WORLD, &[], context).unwrap(),
                world: bounds.grown(4),
                air: id("air"),
            };
            deform.into_operation()
        },
        |bounds, context| {
            let hollow = Hollow {
                shape: Arc::new(bounds),
                open: crate::mask::parse("air", context).unwrap(),
                thickness: 2,
                pattern: pattern::parse("glass", context).unwrap(),
                shared: Arc::clone(&context.shared),
            };
            hollow.into_operation()
        },
    ];
    for (number, edit) in edits.into_iter().enumerate() {
        let (one, changed, pieces) = outcome::<false>(edit);
        let (other, changed_in_pieces, more_pieces) = outcome::<true>(edit);
        assert!(changed > 100, "{number}: {changed}");
        assert_eq!(changed, changed_in_pieces, "{number}");
        assert!(one == other, "{number}");
        assert!(more_pieces >= pieces, "{number}: {pieces}, {more_pieces}");
    }
}
