//! Taking back a brush and a huge edit that met, in both orders.

use super::*;

/// The orders in which a section can have got its content.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Order {
    HugeFirst,
    BrushFirst,
    /// The huge edit was cancelled before it came there.
    BrushOnly,
}

/// The content of the world as the slow and obvious way keeps it, and both edits.
struct Model {
    world: Cells,
    /// The huge edit, then the brush.
    edits: [Known; 2],
}

impl Model {
    fn swap(&mut self, edit: usize, to: usize) {
        swap(&mut self.world.blocks, &mut self.edits[edit].blocks, to);
        swap(&mut self.world.biomes, &mut self.edits[edit].biomes, to);
    }
}

fn scatter(sim: &Sim, bounds: BlockBox, seed: u64) -> Scatter {
    let to = ["air", "sand", "dirt", "oak_log[axis=x]"].map(|name| sim.id(name));
    Scatter {
        bounds,
        seed,
        to: to.to_vec(),
        chest: sim.id("chest"),
    }
}

/// The world after an operation as a whole.
fn after(world: &SimWorld, operation: &Scatter) -> SimWorld {
    let mut next = world.clone();
    for at in all_sections() {
        let mut new = SectionContent::keep(at.y);
        operation.compute(at, world, &mut new);
        crate::world::WorldAccess::write(&mut next, at.chunk(), &[new]).unwrap();
    }
    next
}

fn known(old: &Cells, new: &Cells) -> Known {
    Known {
        blocks: differences(&old.blocks, &new.blocks),
        biomes: differences(&old.biomes, &new.biomes),
    }
}

/// Finds out in which order each section was changed and what each edit has replaced there.
fn model(sim: &Sim, start: &SimWorld, [huge, brush]: [&Scatter; 2]) -> (Model, Vec<Order>) {
    let (huge_only, brush_only) = (after(start, huge), after(start, brush));
    let [start_cells, huge_cells, brush_cells] = [start, &huge_only, &brush_only].map(cells);
    let brush_last = cells(&after(&huge_only, brush));
    let huge_last = cells(&after(&brush_only, huge));
    let now = cells(&sim.world);
    let mut edits = [(); 2].map(|()| (start_cells.clone(), start_cells.clone()));
    let mut orders = Vec::new();
    for at in all_sections() {
        let places: Vec<_> = BlockIndex::all().map(|b| number(at.block(b))).collect();
        let is = |cells: &Cells| {
            let mut places = places.iter();
            places.all(|&n| cells.blocks[n] == now.blocks[n] && cells.biomes[n] == now.biomes[n])
        };
        // What each edit found and left.
        let (order, sides) = if is(&brush_last) {
            let sides = [&start_cells, &huge_cells, &huge_cells, &brush_last];
            (Order::HugeFirst, sides)
        } else if is(&huge_last) {
            let sides = [&brush_cells, &huge_last, &start_cells, &brush_cells];
            (Order::BrushFirst, sides)
        } else {
            assert!(is(&brush_cells), "{at:?} is a mixture");
            let sides = [&start_cells, &start_cells, &start_cells, &brush_cells];
            (Order::BrushOnly, sides)
        };
        orders.push(order);
        let [huge, brush] = &mut edits;
        let all = [&mut huge.0, &mut huge.1, &mut brush.0, &mut brush.1];
        for (into, from) in all.into_iter().zip(sides) {
            for &place in &places {
                into.blocks[place] = from.blocks[place].clone();
                into.biomes[place] = from.biomes[place];
            }
        }
    }
    let edits = edits.map(|(old, new)| known(&old, &new));
    (Model { world: now, edits }, orders)
}

#[test]
fn a_brush_and_a_huge_edit_that_met_are_taken_back_in_any_order() {
    let seen = side_by_side(0..14, |start| {
        let mut seen = Vec::new();
        for (cancel, brush_undone_first) in
            [(false, true), (false, false), (true, true), (true, false)]
        {
            let case = format!("start {start}, cancel {cancel}, {brush_undone_first}");
            let mut sim = Sim::new(start);
            // A section takes about a tick, so the huge edit is at work for some.
            sim.world.write_ns = 3_000;
            sim.edit(area([0, 0, 0], [31, 31, 31]), 9);
            let before = sim.world.clone();
            let huge = scatter(&sim, area([0, 0, 0], [31, 31, 31]), 2);
            let brush = scatter(&sim, area([9, 9, 9], [25, 25, 25]), 3);

            let (operation, recorder) = sim.scatter(huge.bounds, huge.seed);
            sim.submit(operation, recorder);
            for _ in 0..start {
                sim.engine.slice(&mut sim.world, 30_000_000);
                sim.executor.run_all();
            }
            let own = History::open(SimDisk::default()).unwrap();
            let mut brushes = std::mem::replace(&mut sim.history, own);
            let (operation, recorder) = sim.scatter(brush.bounds, brush.seed);
            std::mem::swap(&mut sim.history, &mut brushes);
            sim.engine.submit(Edit {
                session: SessionId(2),
                urgency: Urgency::Interactive,
                operation,
                entities: None,
                limit: None,
                generate: true,
                allowed: None,
                forbidden: None,
                breaker: None,
                payment: None,
                recorder: Some(recorder),
                updates: None,
            });
            sim.engine.read_interactive(&mut sim.world);
            if cancel {
                sim.executor.run_all();
                sim.engine.settle();
                sim.engine.cancel(SessionId(1));
            }
            while !sim.engine.is_idle() {
                sim.engine.slice(&mut sim.world, 30_000_000);
                sim.executor.run_all();
            }
            sim.engine.take_finished();

            let (mut model, orders) = model(&sim, &before, [&huge, &brush]);
            seen.extend(orders);
            let huge_is_known = sim.history.entries().len() == 2;
            let mut steps = vec![(1, Undo), (0, Undo), (0, Redo), (1, Redo)];
            if !brush_undone_first {
                steps = vec![(0, Undo), (1, Undo), (1, Redo), (0, Redo)];
            }
            for (edit, direction) in steps {
                if edit == 0 && !huge_is_known {
                    continue;
                }
                if edit == 1 {
                    std::mem::swap(&mut sim.history, &mut brushes);
                }
                assert!(sim.done(direction), "{case}");
                if edit == 1 {
                    std::mem::swap(&mut sim.history, &mut brushes);
                }
                model.swap(edit, usize::from(direction == Redo));
                let case = format!("{case}, {direction:?} of {edit}");
                assert_world(&sim, &model.world, &case);
            }
        }
        seen
    })
    .concat();
    for order in [Order::HugeFirst, Order::BrushFirst, Order::BrushOnly] {
        let count = seen.iter().filter(|&&other| other == order).count();
        assert!(count > 5, "{order:?}: {count}");
    }
}
