//! An edit in the steady state allocates nothing per section. Alone in its program, because the
//! allocator counts for all threads.

use std::rc::Rc;
use std::sync::Arc;

use souledit_core::common::pos::{BlockBox, BlockPos};
use souledit_core::common::state::StateId;
use souledit_core::engine::{Edit, Engine, Executor, Memory, Piece, SessionId, Settings, Urgency};
use souledit_core::op::{Fill, Operation};
use souledit_core::pattern::Single;
use souledit_core::sim::{SimClock, SimExecutor, SimWorld};

#[global_allocator]
static ALLOC: alloc_counter::Counting = alloc_counter::Counting;

struct Shared(Rc<SimExecutor>);

impl Executor for Shared {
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

/// Fills rows of ten chunks with one state after another and counts the allocations of the last
/// time.
#[allow(clippy::unwrap_used, reason = "a failure fails the test")]
fn allocations(rows: i32) -> usize {
    let clock = SimClock::default();
    let executor = Rc::new(SimExecutor::new(1, clock.clone(), 1));
    let state = |id| StateId::new(id).unwrap();
    let mut world = SimWorld::new(0..=15, state(0), clock);
    let mut engine = Engine::new(
        Shared(Rc::clone(&executor)),
        Arc::new(Memory::new(256 << 20)),
        Settings::default(),
    );
    let bounds = BlockBox::new(
        BlockPos::new(1, 0, 0),
        BlockPos::new(159, 255, rows * 16 - 1),
    );
    let mut fill = |to| {
        engine.submit(Edit {
            session: SessionId(1),
            urgency: Urgency::Bulk,
            operation: Operation::Block(Box::new(Fill {
                shape: Arc::new(bounds),
                mask: None,
                pattern: Box::new(Single(state(to))),
                shared: Arc::default(),
            })),
            limit: None,
            entities: None,
            generate: true,
            allowed: None,
            forbidden: None,
            breaker: None,
            payment: None,
            recorder: None,
            updates: None,
        });
        while !engine.is_idle() {
            engine.slice(&mut world, 0);
            executor.run_one();
        }
        assert_eq!(engine.take_finished().len(), 1);
    };
    fill(1);
    fill(2);
    alloc_counter::measure(|| fill(3)).1.allocations
}

#[test]
fn a_chunk_takes_a_few_allocations_and_its_sections_none() {
    let (few, many) = (allocations(20), allocations(40));
    // 200 chunks more, each with 16 old and 16 new sections.
    let per_chunk = (many - few) / 200;
    assert!(per_chunk < 16, "{per_chunk}");
}
