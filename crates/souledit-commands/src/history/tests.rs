//! The commands up to what they ask for, and what is told in the end.

use std::rc::Rc;
use std::sync::Arc;

use souledit_core::common::pos::BlockPos;
use souledit_core::common::state::StateId;
use souledit_core::engine::{
    Edit, End, Engine, Executor, Failure, Memory, Piece, Recorder, SessionId, Settings, Summary,
    Urgency,
};
use souledit_core::history::{Direction, EditInfo, KeepLimits, Tables};
use souledit_core::op::Operation;
use souledit_core::sim::{SimClock, SimExecutor, SimWorld};
use souledit_core::world::OldWorld as _;

use super::{NotLoaded, Steps};
use crate::common::message::Message;
use crate::limits::UNRESTRICTED;
use crate::session::{History, Sender};
use crate::testing::{Server, english, tables};
use crate::{NewReplay, Recording};

const OVERWORLD: &str = "minecraft:overworld";
/// Of a step that had nothing to do.
const NOTHING: Summary = Summary {
    end: End::Done,
    changed: 0,
    not_loaded: 0,
    took_ns: 0,
};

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

/// A server whose edits run in a small world.
struct Running {
    server: Server,
    engine: Engine<Shared>,
    executor: Rc<SimExecutor>,
    world: SimWorld,
    tables: Tables,
    history: History,
}

impl Running {
    fn new(name: &str) -> Self {
        let server = Server::new(name);
        let slot = server.state.sessions.get(server.sender);
        slot.change(|session| {
            let selection = session.selections.of(OVERWORLD);
            selection.first(BlockPos::new(0, 0, 0));
            selection.second(BlockPos::new(9, 9, 9), 20).unwrap();
        });
        let clock = SimClock::default();
        let executor = Rc::new(SimExecutor::new(4, clock.clone(), 1));
        let memory = Arc::new(Memory::new(64 << 20));
        let shared = Shared(Rc::clone(&executor));
        let tables = tables();
        let tables = Tables {
            states: tables.states,
            biomes: tables.biomes,
        };
        let stone = tables.states.parse("stone").unwrap();
        Self {
            engine: Engine::new(shared, memory, Settings::default()),
            executor,
            world: SimWorld::new(-4..=19, stone, clock),
            history: server.state.sessions.history(&slot).unwrap(),
            tables,
            server,
        }
    }

    fn finish(&mut self, operation: Operation, recorder: Box<dyn Recorder>) -> Summary {
        self.engine.submit(Edit {
            session: SessionId(1),
            urgency: Urgency::Bulk,
            operation,
            limit: None,
            generate: true,
            recorder: Some(recorder),
        });
        for _ in 0..1_000 {
            self.engine.slice(&mut self.world, 30_000_000);
            self.executor.run_all();
            if let Some(finished) = self.engine.take_finished().pop() {
                return finished.summary;
            }
        }
        panic!("the edit does not come to an end");
    }

    /// Types a command that changes the whole selection and runs its edit.
    fn edit(&mut self, line: &str) {
        let summary = self.run(line);
        assert_eq!((summary.end, summary.changed), (End::Done, 1000), "{line}");
    }

    /// Types a command that edits and runs its edit.
    fn run(&mut self, line: &str) -> Summary {
        assert_eq!(self.server.type_line(line), [""; 0]);
        let edit = self.server.edits.borrow_mut().pop().unwrap();
        let Recording {
            command,
            bounds,
            keep,
        } = edit.recording.unwrap();
        assert_eq!(command, line);
        let info = EditInfo {
            id: 1,
            player: 1,
            time_ms: 0,
            seed: 0,
            bounds,
            world: edit.world,
            command,
        };
        let recorder = self.history.recorder(info, self.tables.clone(), keep);
        self.finish(edit.operation, Box::new(recorder))
    }

    /// Types an undo or redo, runs its steps and answers what is told.
    fn replay(&mut self, line: &str) -> Vec<String> {
        self.server.type_line(line);
        let replay = self.server.replays.borrow_mut().pop().unwrap();
        let steps = Steps::new(replay.direction, replay.times);
        let mut told = None;
        for _ in 0..replay.times {
            assert_eq!(told, None);
            let history = Ok(self.history.clone());
            let summary = match steps.prepare(history, &self.tables, |_| Ok(None)) {
                Some(replay) => self.finish(replay.operation, replay.recorder),
                None => NOTHING,
            };
            told = steps.finished(&summary);
        }
        texts(&told.unwrap())
    }

    fn block(&self) -> StateId {
        let at = BlockPos::new(5, 5, 5);
        let section = self.world.section(at.section()).unwrap();
        section.blocks.get(at.index())
    }
}

fn texts(lines: &[Message]) -> Vec<String> {
    lines.iter().map(english).collect()
}

#[test]
fn several_edits_are_undone_and_redone_with_one_answer() {
    let mut running = Running::new("steps");
    let stone = running.block();
    assert_eq!(running.replay("/undo"), ["There is nothing to undo."]);
    running.edit("//set dirt");
    let dirt = running.block();
    running.edit("//set sand");
    running.edit("//replace sand air");
    let air = running.block();

    let told = running.replay("//undo 2");
    assert!(told[0].starts_with("Edits undone: 2. 2,000 blocks changed in "));
    assert_eq!((told.len(), running.block()), (1, dirt));
    let told = running.replay("//redo 9");
    assert!(told[0].starts_with("Edits redone: 2. 2,000 blocks"));
    assert_eq!(told[1..], ["There are no more edits to redo."]);
    assert_eq!(running.block(), air);
    let told = running.replay("//undo 5");
    assert!(told[0].starts_with("Edits undone: 3. 3,000 blocks"));
    assert_eq!((told.len(), running.block()), (2, stone));
}

#[test]
fn an_edit_that_a_formula_ended_is_undone() {
    let mut running = Running::new("failed-formula");
    let stone = running.block();
    let slot = running.server.state.sessions.get(running.server.sender);
    slot.change(|session| {
        let selection = session.selections.of(OVERWORLD);
        selection.first(BlockPos::new(0, 5, 5));
        selection.second(BlockPos::new(3999, 5, 5), 20).unwrap();
    });
    let summary = running.run("//set =x<3000?3:queryRel(200*x,0,0,0,0)");
    assert!(matches!(summary.end, End::Failed(Failure::Formula(_))));
    assert!(summary.changed > 0 && running.block() != stone);
    let told = running.replay("//undo");
    let blocks = crate::edit::grouped(summary.changed);
    assert!(told[0].contains(&format!("{blocks} blocks")), "{told:?}");
    assert_eq!(running.block(), stone);
}

#[test]
fn an_edit_of_a_missing_world_stays_as_it_is_and_stops_the_steps() {
    let mut running = Running::new("missing-world");
    running.edit("//set dirt");
    running.edit("//set sand");
    running.replay("//undo");
    for direction in [Direction::Undo, Direction::Redo] {
        let before = running.history.entries();
        let steps = Steps::new(direction, 2);
        for told in [None, Some(1)] {
            let history = Ok(running.history.clone());
            let next = steps.prepare(history, &running.tables, |world| {
                assert_eq!(world, OVERWORLD);
                Err(NotLoaded)
            });
            assert!(next.is_none());
            let lines = steps.finished(&NOTHING);
            assert_eq!(lines.as_ref().map(Vec::len), told);
            for line in lines.unwrap_or_default() {
                assert!(english(&line).contains(OVERWORLD));
            }
        }
        assert_eq!(running.history.entries(), before);
    }
}

#[test]
fn a_damaged_history_is_explained() {
    let mut running = Running::new("damaged-history");
    running.edit("//set dirt");
    let folder = running.server.state.sessions.folder().to_owned();
    let file = folder.join("00000000-0000-0000-0000-000000000001/history/000001.seh");
    let mut bytes = std::fs::read(&file).unwrap();
    let middle = bytes.len() / 2;
    bytes[middle] ^= 1;
    std::fs::write(&file, bytes).unwrap();
    assert!(running.replay("//undo")[0].contains("damaged"));
    assert_eq!(running.replay("//undo"), ["There is nothing to undo."]);
}

#[test]
fn commands_ask_for_the_history_of_the_right_one() {
    let mut server = Server::new("history-commands");
    let me = server.sender;
    let asked = |server: &Server, line: &str| {
        assert_eq!(server.type_line(line), [""; 0], "{line}");
        server.replays.borrow_mut().pop().unwrap()
    };
    let expected = |whose, direction, times| NewReplay {
        whose,
        direction,
        times,
        respects_regions: false,
    };
    let (undo, redo) = (Direction::Undo, Direction::Redo);
    let other = Sender::Player(2);
    assert_eq!(asked(&server, "/undo"), expected(me, undo, 1));
    assert_eq!(asked(&server, "//undo 5"), expected(me, undo, 5));
    assert_eq!(asked(&server, "/redo other"), expected(other, redo, 1));
    assert_eq!(asked(&server, "/undo 3 other"), expected(other, undo, 3));
    server.type_line("//clearhistory");
    assert_eq!(server.cleared.take(), Some(me));
    server.type_line("//clearhistory other");
    assert_eq!(server.cleared.take(), Some(other));

    server.denied.push("souledit.bypass.regions");
    assert!(asked(&server, "/undo").respects_regions);
    server.configure("history.respect-regions = false");
    assert!(!asked(&server, "/undo").respects_regions);

    server.denied.push("souledit.history.undo.others");
    assert_eq!(server.type_line("/undo other").len(), 1);
    assert_eq!(server.type_line("/undo 0").len(), 3);
    server.denied.push(UNRESTRICTED);
    server.waiting = 10;
    assert!(server.type_line("/undo")[0].contains("//cancel"));
}

#[test]
fn fast_edits_leave_no_history_and_command_blocks_a_limited_one() {
    let mut server = Server::new("recording");
    let keep = |server: &Server| {
        server.state.sessions.get(server.sender).change(|session| {
            let selection = session.selections.of(OVERWORLD);
            selection.first(BlockPos::new(0, 0, 0));
            selection.second(BlockPos::new(9, 9, 9), 20).unwrap();
            session.world = Some(OVERWORLD.to_owned());
        });
        server.type_line("//set stone");
        let edit = server.edits.borrow_mut().pop().unwrap();
        edit.recording.map(|recording| recording.keep)
    };
    let default = KeepLimits {
        age_ms: 7 * 86_400_000,
        bytes: 1 << 30,
    };
    let unlimited = KeepLimits {
        age_ms: u64::MAX,
        bytes: u64::MAX,
    };
    assert_eq!(keep(&server), Some(unlimited));
    server.type_line("//fast on");
    assert_eq!(keep(&server), None);
    server.configure("fast.mode = \"side-effects\"\nsenders.command-blocks = true");
    assert_eq!(keep(&server), Some(unlimited));
    server.sender = Sender::Block(0, [1, 2, 3]);
    assert_eq!(keep(&server), Some(default));
}
