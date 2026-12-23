//! Edits of commands, carried out in a simulated world.

use std::sync::LazyLock;

use souledit_core::common::pos::{BlockBox, BlockPos};
use souledit_core::common::section::SectionContent;
use souledit_core::common::shape::Selection;
use souledit_core::common::state::StateTable;
use souledit_core::engine::{End, Summary};
use souledit_core::op::{Operation, SearchStep};
use souledit_core::sim::{SimClock, SimWorld, states};
use souledit_core::world::{OldWorld, WorldAccess};

use super::{Server, english};
use crate::NewEdit;
use crate::edit::finished;

/// Made once: these tests ask for many single blocks.
static STATES: LazyLock<StateTable> = LazyLock::new(states);

/// The world the player is in.
pub const WORLD: &str = "minecraft:overworld";

/// A block by its coordinates.
pub fn block(at: [i32; 3]) -> BlockPos {
    BlockPos::new(at[0], at[1], at[2])
}

/// Selects a box.
pub fn select(server: &Server, min: [i32; 3], max: [i32; 3]) {
    let session = server.state.sessions.get(server.sender);
    let area = BlockBox::new(block(min), block(max));
    session.change(|s| *s.selections.of(WORLD) = Selection::Cuboid(area.into()));
}

/// A world of air.
pub fn empty() -> SimWorld {
    let air = STATES.parse("air").unwrap();
    SimWorld::new(-4..=19, air, SimClock::default())
}

/// Sets a block.
pub fn put(world: &mut SimWorld, at: [i32; 3], state: &str) {
    world.set_state(block(at), STATES.parse(state).unwrap());
}

/// The state of a block as text.
pub fn at(world: &SimWorld, at: [i32; 3]) -> String {
    STATES
        .text(world.state(block(at)).unwrap())
        .to_string()
        .replace("minecraft:", "")
}

/// The heights of the sections of a box that lie in the world.
fn heights(area: &BlockBox) -> impl Iterator<Item = i32> + use<> {
    area.section_heights().filter(|y| (-4..=19).contains(y))
}

/// Carries an edit out and answers what is told then.
pub fn carry_out(edit: NewEdit, world: &mut SimWorld) -> Vec<String> {
    let mut operation = edit.operation;
    let mut changed = 0;
    loop {
        match operation {
            Operation::Search(mut search) => {
                let mut chunks = Vec::new();
                operation = loop {
                    match search.step(&chunks, world) {
                        SearchStep::Read(next) => chunks = next,
                        SearchStep::Go(next) => break next,
                        SearchStep::Done => return tell(edit.tell, End::Done, 0),
                    }
                };
            }
            Operation::Block(block) => {
                let old = world.clone();
                for chunk in block.bounds().chunks() {
                    for y in heights(&block.bounds()) {
                        let mut new = [SectionContent::keep(y)];
                        block.compute(chunk.section(y), &old, &mut new[0]);
                        changed += world.write(chunk, &new).unwrap();
                    }
                }
                return tell(edit.tell, End::Done, changed.into());
            }
            Operation::Column(column) => {
                let old = world.clone();
                for chunk in column.bounds().chunks() {
                    let heights = heights(&column.bounds());
                    let mut new: Vec<_> = heights.map(SectionContent::keep).collect();
                    column.compute(chunk, &old, &mut new);
                    changed += world.write(chunk, &new).unwrap();
                }
                return tell(edit.tell, End::Done, changed.into());
            }
        }
    }
}

/// What an edit tells when it has ended like this.
pub fn tell(tell: Option<crate::Tell>, end: End, changed: u64) -> Vec<String> {
    let summary = Summary {
        end,
        changed,
        entities: 0,
        left_out: 0,
        not_loaded: 0,
        took_ns: 1,
    };
    let lines = tell.map_or_else(
        || finished(&summary, false, true),
        |tell| tell.about(&summary),
    );
    lines.iter().map(english).collect()
}

/// Types a line, carries out its edit and answers what is told in the end.
pub fn run(server: &Server, world: &mut SimWorld, line: &str) -> Vec<String> {
    let told = server.type_line(line);
    let edit = server.edits.borrow_mut().pop();
    edit.map_or(told, |edit| carry_out(edit, world))
}
