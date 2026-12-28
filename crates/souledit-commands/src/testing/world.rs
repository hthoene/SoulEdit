//! Edits of commands, carried out in a simulated world.

use std::rc::Rc;
use std::sync::LazyLock;

use souledit_core::common::nbt::{Compound, EncodedCompound, Tag};
use souledit_core::common::pos::{BlockBox, BlockPos};
use souledit_core::common::section::SectionContent;
use souledit_core::common::shape::Selection;
use souledit_core::common::state::StateTable;
use souledit_core::engine::{End, Executor, Piece, Summary, Urgency};
use souledit_core::op::{EntityOperation, Operation, SearchStep, Within};
use souledit_core::sim::{SimClock, SimExecutor, SimWorld, states};
use souledit_core::world::{Entity, OldWorld, WorldAccess};

use super::{Server, english};
use crate::NewEdit;
use crate::edit::finished;

/// Made once: these tests ask for many single blocks.
static STATES: LazyLock<StateTable> = LazyLock::new(states);

/// The world the player is in.
pub const WORLD: &str = "minecraft:overworld";

/// A world that is not loaded.
pub const GONE: &str = "test:gone";

/// The workers of an engine, which a test shares with it.
pub struct Workers(pub Rc<SimExecutor>);

impl Executor for Workers {
    const PIECE: Piece = SimExecutor::<false>::PIECE;
    fn workers(&self) -> usize {
        self.0.workers()
    }
    fn run(&self, urgency: Urgency, job: impl FnOnce() + Send + 'static) {
        self.0.run(urgency, job);
    }
    fn now_ns(&self) -> u64 {
        self.0.now_ns()
    }
}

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

/// An entity without anything special.
pub fn entity(uuid: u128, kind: &str, pos: [f64; 3]) -> Entity {
    let id = Tag::String(format!("minecraft:{kind}"));
    let data = Compound::from_iter([(Box::from("id"), id)]);
    Entity {
        uuid,
        pos,
        data: EncodedCompound::new(&data).unwrap(),
    }
}

/// The ids of all entities.
pub fn ids(world: &mut SimWorld) -> Vec<u128> {
    world.all_entities().iter().map(|e| e.uuid).collect()
}

/// The heights of the sections of a box that lie in the world.
fn heights(area: &BlockBox) -> impl Iterator<Item = i32> + use<> {
    area.section_heights().filter(|y| (-4..=19).contains(y))
}

/// Carries an edit out and answers what is told then.
pub fn carry_out(edit: NewEdit, world: &mut SimWorld) -> Vec<String> {
    let (operation, mut entities) = (edit.operation, edit.entities);
    let mut touched = 0;
    if let Some(entities) = &mut entities {
        if let Within::Blocks(area) | Within::Loaded(area) = entities.within() {
            let all = world.all_entities().iter();
            let found = all.filter(|entity| area.contains(entity.block())).cloned();
            entities.found(found.collect());
        }
        if !entities.waits_for_search() {
            touched += remove(entities.as_mut(), world);
        }
    }
    let Some(operation) = search(operation, world) else {
        return tell(edit.tell, End::Done, 0);
    };
    if let Some(entities) = &mut entities
        && entities.waits_for_search()
    {
        touched += remove(entities.as_mut(), world);
    }
    let changed = write(&operation, world);
    if let Some(entities) = &mut entities {
        let added = world.add_entities(&entities.added().unwrap());
        touched += added.into_iter().filter(|added| *added == Ok(true)).count() as u64;
    }
    let summary = Summary {
        entities: touched,
        ..summary(End::Done, changed)
    };
    let mut lines = told(edit.tell, &summary);
    lines.extend(edit.kept_out.told(&summary).as_ref().map(english));
    lines
}

/// Takes away what an operation wants to be gone.
fn remove(operation: &mut dyn EntityOperation, world: &mut SimWorld) -> u64 {
    let removed = operation.removed().unwrap();
    let answers = world.remove_entities(&removed).into_iter();
    let went: Vec<_> = answers.filter_map(Result::unwrap).collect();
    let count = went.len() as u64;
    if count > 0 {
        operation.went(went);
    }
    count
}

/// Searches until it is known what changes; `None` for nothing.
fn search(mut operation: Operation, world: &SimWorld) -> Option<Operation> {
    while let Operation::Search(mut search) = operation {
        let mut chunks = Vec::new();
        operation = loop {
            match search.whole_step(&chunks, world) {
                SearchStep::Read(next) => chunks = next,
                SearchStep::Go(next) => break next,
                SearchStep::Done | SearchStep::Again => return None,
            }
        };
    }
    Some(operation)
}

/// Changes the blocks and answers how many.
fn write(operation: &Operation, world: &mut SimWorld) -> u64 {
    let old = world.clone();
    let mut changed = 0;
    match operation {
        Operation::Search(_) => {}
        Operation::Block(block) => {
            for chunk in block.bounds().chunks() {
                for y in heights(&block.bounds()) {
                    let mut new = [SectionContent::keep(y)];
                    block.compute(chunk.section(y), &old, &mut new[0]);
                    changed += world.write(chunk, &new).unwrap();
                }
            }
        }
        Operation::Column(column) => {
            for chunk in column.bounds().chunks() {
                let heights = heights(&column.bounds());
                let mut new: Vec<_> = heights.map(SectionContent::keep).collect();
                column.compute(chunk, &old, &mut new);
                changed += world.write(chunk, &new).unwrap();
            }
        }
    }
    changed.into()
}

/// An edit that has ended like this.
pub fn summary(end: End, changed: u64) -> Summary {
    Summary {
        end,
        changed,
        entities: 0,
        left_out: 0,
        not_loaded: 0,
        updated: 0,
        unpaid: Vec::new(),
        took_ns: 1,
    }
}

/// What an edit tells when it has ended like this.
pub fn tell(tell: Option<crate::Tell>, end: End, changed: u64) -> Vec<String> {
    told(tell, &summary(end, changed))
}

fn told(tell: Option<crate::Tell>, summary: &Summary) -> Vec<String> {
    let lines = tell.map_or_else(
        || finished(summary, false, true),
        |tell| tell.about(summary),
    );
    lines.iter().map(english).collect()
}

/// Types a line, carries out its edit and answers what is told in the end.
pub fn run(server: &Server, world: &mut SimWorld, line: &str) -> Vec<String> {
    let told = server.type_line(line);
    let edit = server.edits.borrow_mut().pop();
    edit.map_or(told, |edit| carry_out(edit, world))
}
