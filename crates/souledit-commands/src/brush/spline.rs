//! `/brush spline`: a smooth curve through all clicked points, or a hull through clicked outlines.

use std::ops::ControlFlow;
use std::sync::Arc;

use souledit_core::common::pos::BlockBox;
use souledit_core::common::shape::{Joined, Outline, Path, Shape, Shell};
use souledit_core::common::state::{Block, StateSet};
use souledit_core::op::{Fill, NoOutline, Operation, Trace};
use souledit_core::pattern::Pattern;
use soulkit::arguments;
use soulkit::command::{Or, Required, Switch};
use soulkit::command::kind::SIZE;
use soulkit::message::{Message, Tone};

use super::points::collect;
use super::{Brush, Stroked, Target, binds, checked_size};
use crate::blocks::BlockPattern;
use crate::edit::{finished, grouped};
use crate::limits::Limit;
use crate::paths::draw;
use crate::{Call, Failure, SoulEdit, Tell};

arguments! {
    struct Input for SoulEdit {
        pattern: Box<dyn Pattern> = Required(BlockPattern),
        radius: f64 = Or(SIZE, "0"),
        hollow: bool = Switch('h'),
        outlines: bool = Switch('o'),
    }
}

pub const BRUSH: Brush = Brush::new(
    binds(
        &["spline"],
        "souledit.brush.spline",
        "brush.spline",
        Input::PARAMS,
    ),
    |given, call, target| {
        let input = Input::read(given)?;
        let radius = checked_size(call, input.radius, 0.0)?;
        if input.outlines {
            let is_last = target.outlines.last();
            if is_last.is_some_and(|last| last.blocks().contains(&target.at)) {
                return join(call, target, radius, input);
            }
            return look(call, target);
        }
        let points = match collect(call, target)? {
            ControlFlow::Break(stroked) => return Ok(stroked),
            ControlFlow::Continue(points) => points,
        };
        let path = (&points[..], radius, Path::curved as _);
        let place = (target.world.clone(), &target.context.shared);
        Ok(draw(call, place, path, input.hollow, input.pattern)?.into())
    },
)
.with_points();

/// Looks for the outline a clicked block is part of: the blocks of its kind connected to it.
fn look(call: &Call<'_>, target: &Target<'_>) -> Result<Stroked, Failure> {
    let (Some(grip), Some(clicked)) = (target.grip.cloned(), target.context.clicked) else {
        return Ok(Stroked::default());
    };
    let most = call.limits().get(Limit::Points);
    if target.outlines.len() as u64 >= most {
        return Err(Message::new("brush.spline.outlines-many").arg(most).into());
    }
    let states = &target.context.states;
    let numbers = states.block_of(clicked).into_iter();
    let numbers = numbers.flat_map(Block::states);
    let kind: StateSet = numbers.filter_map(|number| states.state(number)).collect();
    let reach = call.settings.brush.outline_reach;
    let area = BlockBox::new(target.at, target.at).grown(reach);
    let region = call.inside(target.world.clone(), Arc::new(area))?;
    let (trace, found) = Trace::new(target.at, region.shape.bounds(), kind);
    let (session, world) = (Arc::clone(&call.session), target.world.clone());
    let tell = Tell::new(move |summary| {
        let refused = |what: Message| vec![what.tone(Tone::Error)];
        let outline = match found.get() {
            Some(Ok(outline)) => Arc::new(outline.clone()),
            Some(Err(NoOutline::Branches(at))) => {
                let what = Message::new("brush.spline.branches");
                return refused(what.arg(at.x).arg(at.y).arg(at.z));
            }
            Some(Err(NoOutline::TooLarge)) => {
                return refused(Message::new("brush.spline.outline-large").arg(reach));
            }
            None => return finished(summary, false, true),
        };
        let blocks = outline.blocks().len() as u64;
        let count = session.change(|session| {
            let brush = session.brush_mut(&grip);
            let points = &mut brush.filter(|brush| brush.brush == "spline")?.points;
            if points.world != world {
                points.world = world;
                points.outlines.clear();
            }
            // Two quick clicks on the same one count once.
            let is_known = |last: &Arc<Outline>| last.blocks().contains(&outline.blocks()[0]);
            if !points.outlines.last().is_some_and(is_known) {
                points.outlines.push(outline);
            }
            Some(points.outlines.len())
        });
        let told = |count| {
            let what = Message::new("brush.spline.outline").arg(count);
            what.arg(grouped(blocks))
        };
        count.map(told).into_iter().collect()
    });
    Ok(Stroked {
        reads: Some(tell),
        ..(region, Operation::Search(Box::new(trace))).into()
    })
}

/// Joins all outlines.
fn join(
    call: &Call<'_>,
    target: &Target<'_>,
    radius: f64,
    input: Input,
) -> Result<Stroked, Failure> {
    let outlines = target.outlines.iter().map(|outline| Outline::clone(outline));
    let joined = Joined::new(outlines.collect(), radius);
    let joined = joined.ok_or_else(|| Message::new("brush.spline.outlines-few"))?;
    call.check_volume(joined.volume())?;
    let mut shape: Arc<dyn Shape> = Arc::new(joined);
    if input.hollow {
        shape = Arc::new(Shell::closed(shape));
    }
    let region = call.inside(target.world.clone(), shape)?;
    let fill = Fill {
        shape: Arc::clone(&region.shape),
        mask: None,
        pattern: input.pattern,
        shared: Arc::clone(&target.context.shared),
    };
    Ok((region, Operation::Block(Box::new(fill))).into())
}

#[cfg(test)]
mod tests {
    use souledit_core::sim::SimWorld;
    use souledit_core::trace::Sight;
    use souledit_core::world::OldWorld as _;

    use super::super::terrain_tests::{STICK, count, server};
    use crate::testing::Server;
    use crate::testing::world::{at, block, carry_out, empty, put};

    /// Clicks on a block, whatever that does.
    fn click(server: &mut Server, world: &mut SimWorld, target: [i32; 3]) -> String {
        server.sight = Some(Sight {
            at: block(target),
            before: block(target).offset([0, 1, 0]),
            state: Some(world.state(block(target)).unwrap()),
            is_hit: true,
        });
        let told = server.click(STICK);
        let edit = server.edits.borrow_mut().pop();
        let told = edit.map_or(told, |edit| carry_out(edit, world));
        told.join(" ")
    }

    /// The edge of a square, which has corners where blocks touch over an edge as well.
    fn square(world: &mut SimWorld, y: i32, by: i32) {
        for n in -by..=by {
            for [x, z] in [[n, -by], [n, by], [-by, n], [by, n]] {
                put(world, [x, y, z], "stone");
            }
        }
    }

    #[test]
    fn outlines_are_joined() {
        let mut server = server("brush-spline-outlines");
        let mut world = empty();
        square(&mut world, 64, 3);
        square(&mut world, 70, 3);
        let bound = server.type_line("/brush spline sand -o");
        assert!(bound[0].contains("is now the brush"), "{bound:?}");
        assert!(click(&mut server, &mut world, [3, 64, 1]).contains("Outline 1 with 24"));
        assert!(click(&mut server, &mut world, [0, 64, 3]).contains("at least two"));
        assert!(click(&mut server, &mut world, [-3, 70, -3]).contains("Outline 2 with 24"));
        // Another block of the same outline will do.
        click(&mut server, &mut world, [2, 70, 3]);
        assert_eq!((count(&world, "sand"), count(&world, "stone")), (24 * 7, 0));
        assert_eq!(at(&world, [0, 67, 0]), "air");
        // The next click starts anew.
        let mut world = empty();
        square(&mut world, 64, 3);
        square(&mut world, 70, 3);
        assert!(click(&mut server, &mut world, [3, 64, 1]).contains("Outline 1"));
        server.sneaking = true;
        assert!(click(&mut server, &mut world, [3, 64, 1]).contains("forgotten"));
        server.sneaking = false;
        assert!(click(&mut server, &mut world, [3, 70, 1]).contains("Outline 1"));
    }

    #[test]
    fn only_simple_outlines_are_taken() {
        let mut server = server("brush-spline-branches");
        let mut world = empty();
        for n in -4..=4 {
            put(&mut world, [n, 64, 0], "stone");
            put(&mut world, [n, 70, n], "stone");
            put(&mut world, [20, 64 + n, 0], "stone");
        }
        put(&mut world, [2, 65, 0], "stone");
        put(&mut world, [2, 66, 0], "stone");
        server.type_line("/brush spline sand -o");
        let told = click(&mut server, &mut world, [-4, 64, 0]);
        assert!(told.contains("branches at 2 64 0"), "{told}");
        // It does not count, and a line may be clicked in its middle.
        assert!(click(&mut server, &mut world, [1, 70, 1]).contains("Outline 1 with 9"));
        server.configure("brush.outline-reach = 5");
        assert!(click(&mut server, &mut world, [20, 60, 0]).contains("farther than 5"));
        assert!(click(&mut server, &mut world, [20, 64, 0]).contains("Outline 2 with 9"));
    }
}
