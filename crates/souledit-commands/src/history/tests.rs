//! The commands up to what they ask for, and what is told in the end.

use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;

use souledit_core::common::nbt::{self, EncodedCompound, Limits, Tag};
use souledit_core::common::pos::BlockPos;
use souledit_core::common::state::{Direction as Side, StateId};
use souledit_core::engine::{
    Edit, End, Engine, Failure, Memory, Recorder, SessionId, Settings, Summary, Urgency,
};
use souledit_core::history::{Direction, EditInfo, KeepLimits, Tables};
use souledit_core::op::{EntityOperation, Operation};
use souledit_core::sim::{SimClock, SimExecutor, SimWorld};
use souledit_core::world::{Entity, OldWorld as _};
use soulkit::message::Message;

use super::{Steps, now_ms};
use crate::limits::UNRESTRICTED;
use crate::session::{History, Sender};
use crate::testing::world::{Workers, at, block, ids, select};
use crate::testing::{Server, english, tables};
use crate::{Click, NewReplay, Recording};

const LIMITS: Limits = Limits {
    depth: 16,
    bytes: 1 << 16,
};
const OVERWORLD: &str = "minecraft:overworld";
/// Of a step that had nothing to do.
const NOTHING: Summary = Summary {
    end: End::Done,
    changed: 0,
    entities: 0,
    left_out: 0,
    not_loaded: 0,
    updated: 0,
    unpaid: Vec::new(),
    took_ns: 0,
};

/// A server whose edits run in a small world.
struct Running {
    server: Server,
    engine: Engine<Workers>,
    executor: Rc<SimExecutor>,
    world: SimWorld,
    tables: Tables,
    history: History,
    /// When its edits are ordered, and how many there were.
    time_ms: u64,
    edits: u128,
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
        let shared = Workers(Rc::clone(&executor));
        let tables = tables();
        let tables = Tables {
            states: tables.states,
            biomes: tables.biomes,
            upgrade: None,
        };
        let stone = tables.states.parse("stone").unwrap();
        Self {
            engine: Engine::new(shared, memory, Settings::default()),
            executor,
            world: SimWorld::new(-4..=19, stone, clock),
            history: server.state.sessions.history(&slot).unwrap(),
            tables,
            server,
            time_ms: 0,
            edits: 0,
        }
    }

    /// Lets another player type what follows, with the blocks from `min` to `max` selected.
    fn turn_to(&mut self, player: u128, min: [i32; 3], max: [i32; 3]) {
        self.server.sender = Sender::Player(player);
        let sessions = &self.server.state.sessions;
        let slot = sessions.join(self.server.sender);
        let now = std::time::SystemTime::now();
        self.server.state.load_session(&slot, now).unwrap();
        self.history = sessions.history(&slot).unwrap();
        select(&self.server, min, max);
    }

    fn finish(
        &mut self,
        (operation, entities): (Operation, Option<Box<dyn EntityOperation>>),
        recorder: Box<dyn Recorder>,
    ) -> Summary {
        self.engine.submit(Edit {
            session: SessionId(1),
            urgency: Urgency::Bulk,
            operation,
            entities,
            limit: None,
            generate: true,
            allowed: None,
            forbidden: None,
            breaker: None,
            payment: None,
            recorder: Some(recorder),
            updates: None,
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
        self.run_told(line).0
    }

    /// The same with what the command tells in the end.
    fn run_told(&mut self, line: &str) -> (Summary, Vec<String>) {
        assert_eq!(self.server.type_line(line), [""; 0]);
        let edit = self.server.edits.borrow_mut().pop().unwrap();
        let Recording {
            command,
            bounds,
            keep,
        } = edit.recording.unwrap();
        assert_eq!(command, line);
        self.edits += 1;
        let info = EditInfo {
            id: self.edits,
            player: 1,
            time_ms: self.time_ms,
            seed: 0,
            bounds,
            world: edit.world,
            command,
        };
        let recorder = self.history.recorder(info, self.tables.clone(), keep);
        let summary = self.finish((edit.operation, edit.entities), Box::new(recorder));
        let told = edit.tell.map(|tell| texts(&tell.about(&summary)));
        (summary, told.unwrap_or_default())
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
            let summary =
                match steps.prepare(history, &self.tables, &self.server.state.deleted, |_| None) {
                    Some(replay) => {
                        self.finish((replay.operation, replay.entities), replay.recorder)
                    }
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

/// A minecart with a chest in it that holds so many diamonds.
fn minecart(uuid: u128, pos: [f64; 3], count: i32) -> Entity {
    let text = format!(
        r#"{{id:"minecraft:chest_minecart",Items:[{{Slot:0b,id:"minecraft:diamond",count:{count}}}]}}"#
    );
    let Ok(Tag::Compound(data)) = nbt::parse(&text, LIMITS) else {
        panic!("{text}");
    };
    Entity {
        uuid,
        pos,
        data: EncodedCompound::new(&data).unwrap(),
    }
}

/// The diamonds in the minecarts of a world, those of each one.
fn diamonds(world: &mut SimWorld) -> Vec<i32> {
    let count = |entity: &Entity| {
        let data = entity.data.decode(LIMITS).unwrap();
        let Some(Tag::List(items)) = data.get("Items") else {
            return 0;
        };
        let count = |item: &Tag| match item {
            Tag::Compound(item) => match item.get("count") {
                Some(Tag::Int(count)) => *count,
                _ => 0,
            },
            _ => 0,
        };
        items.iter().map(count).sum()
    };
    let mut all: Vec<_> = world.all_entities().iter().map(count).collect();
    all.sort_unstable();
    all
}

#[test]
fn what_minecarts_hold_is_neither_lost_nor_doubled() {
    let mut running = Running::new("items");
    running.world.all_entities().extend([
        minecart(1, [2.5, 3.0, 4.5], 7),
        minecart(2, [6.5, 3.0, 4.5], 11),
        minecart(3, [30.5, 3.0, 4.5], 13),
    ]);
    let expect = |running: &mut Running, line: &str, expected: &[i32]| {
        match line {
            "/undo" | "/redo" => drop(running.replay(line)),
            _ => assert_eq!(running.run(line).end, End::Done, "{line}"),
        }
        assert_eq!(diamonds(&mut running.world), expected, "{line}");
        let unique: HashSet<_> = ids(&mut running.world).into_iter().collect();
        assert_eq!(unique.len(), expected.len(), "{line}");
    };
    expect(&mut running, "//move 5 east -e", &[7, 11, 13]);
    let mut places: Vec<_> = running.world.all_entities().iter().map(|e| e.pos).collect();
    places.sort_by(|a, b| a[0].total_cmp(&b[0]));
    assert_eq!(places[..2], [[7.5, 3.0, 4.5], [11.5, 3.0, 4.5]]);
    for line in ["/undo", "/redo", "/undo"] {
        expect(&mut running, line, &[7, 11, 13]);
    }
    expect(&mut running, "//cut -e", &[13]);
    expect(&mut running, "/undo", &[7, 11, 13]);
    expect(&mut running, "/redo", &[13]);
    expect(&mut running, "/undo", &[7, 11, 13]);
    // Copies hold as much as what they are copies of.
    expect(&mut running, "//stack 1 up -e", &[7, 7, 11, 11, 13]);
    expect(&mut running, "/undo", &[7, 11, 13]);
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
fn caves_are_undone() {
    let mut running = Running::new("undone-caves");
    // These blocks have no bedrock.
    running.server.configure("caves.keep = []");
    let whole = running.world.clone();
    select(&running.server, [-20, 0, -20], [59, 60, 59]);
    let summary = running.run("//caves 4 100 1");
    assert_eq!(summary.end, End::Done);
    assert!(summary.changed > 1_000, "{summary:?}");
    let told = running.replay("//undo");
    let blocks = english(&crate::edit::grouped(summary.changed));
    assert!(told[0].contains(&format!("{blocks} blocks")), "{told:?}");
    for (x, z) in (-20..60).flat_map(|x| (-20..60).map(move |z| (x, z))) {
        for at in (0..=60).map(|y| BlockPos::new(x, y, z)) {
            assert_eq!(running.world.state(at), whole.state(at));
        }
    }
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
    let blocks = english(&crate::edit::grouped(summary.changed));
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
            let next = steps.prepare(
                history,
                &running.tables,
                &running.server.state.deleted,
                |world| {
                    assert_eq!(world, OVERWORLD);
                    Some(Message::new("history.world-gone").arg(world))
                },
            );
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
fn an_undo_leaves_out_chunks_that_were_deleted_after_the_edit() {
    let mut running = Running::new("deleted-chunks");
    running.edit("//set dirt");
    let dirt = running.block();
    let deleted = &running.server.state.deleted;
    let chunk = BlockPos::new(5, 5, 5).section().chunk();
    deleted.begin("run", OVERWORLD, 1, &[chunk]).unwrap();
    let told = running.replay("//undo");
    assert_eq!(running.block(), dirt);
    assert!(told[0].starts_with("Edits undone: 1. 0 blocks"), "{told:?}");
    assert!(told[1].starts_with("1 chunks"), "{told:?}");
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

    server.denied.push("souledit.history.undo.others");
    assert_eq!(server.type_line("/undo other").len(), 1);
    assert_eq!(server.type_line("/undo 0").len(), 3);
    server.denied.push(UNRESTRICTED);
    server.waiting = 10;
    assert!(server.type_line("/undo")[0].contains("//cancel"));
}

#[test]
fn fast_edits_leave_no_history_and_all_others_a_limited_one() {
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
        edits: u64::MAX,
    };
    // Also with `souledit.limit.unrestricted`.
    assert_eq!(keep(&server), Some(default));
    server.type_line("//fast on");
    assert_eq!(keep(&server), None);
    server.configure("fast.mode = \"side-effects\"\nsenders.command-blocks = true");
    assert_eq!(keep(&server), Some(default));
    server.sender = Sender::Block(0, [1, 2, 3]);
    assert_eq!(keep(&server), Some(default));
}

/// The builder fills a cube with dirt, and the other player puts sand into the upper half of it.
fn two_builders(name: &str) -> Running {
    let mut running = Running::new(name);
    running.time_ms = now_ms() - 3_600_000;
    running.edit("//set dirt");
    running.time_ms += 1_800_000;
    running.turn_to(2, [0, 5, 0], [9, 9, 9]);
    assert_eq!(running.run("//set sand").changed, 500);
    running.time_ms = now_ms();
    running
}

#[test]
fn a_rollback_takes_back_one_player_and_can_be_undone() {
    let mut running = two_builders("rollback");
    running.turn_to(3, [0, 0, 0], [0, 0, 0]);
    let halves = |running: &Running| [[5, 1, 5], [5, 7, 5]].map(|b| at(&running.world, b));
    // The edit is older than that.
    let (_, told) = running.run_told("//frb builder 200 50m");
    assert_eq!(told, ["There are no such edits here."]);
    // The word in front may stand there, and case does not matter.
    let (summary, told) = running.run_told("//frb history Builder 200 2h");
    assert_eq!(summary.changed, 500);
    assert!(told[0].starts_with("500 blocks changed in "), "{told:?}");
    assert_eq!(
        told[1..],
        [
            "Edits taken back here: 1.",
            "500 blocks stay because they were changed again since."
        ]
    );
    assert_eq!(halves(&running), ["stone", "sand"]);
    running.replay("//undo");
    assert_eq!(halves(&running), ["dirt", "sand"]);

    // Neither the masks nor the most blocks of whoever types it count, as for an undo.
    running.server.type_line("//gmask glass");
    running.server.type_line("//limit 5");
    let (summary, told) = running.run_told("//frb * 200 1d");
    assert_eq!((summary.end, summary.changed), (End::Done, 1000));
    assert_eq!(told[1..], ["Edits taken back here: 2."]);
    assert_eq!(halves(&running), ["stone", "stone"]);
    // By the UUID, with the list lost.
    running.replay("//undo");
    let list = running.server.state.sessions.folder().join("edits.log");
    std::fs::remove_file(list).unwrap();
    let id = "00000000-0000-0000-0000-000000000002";
    assert_eq!(running.run(&format!("//frb {id} 200 1d")).changed, 500);
    assert_eq!(halves(&running), ["dirt", "dirt"]);
}

#[test]
fn a_rollback_says_what_is_wrong_with_its_line() {
    let mut server = Server::new("rollback-faults");
    for (line, expected) in [
        (
            "//frb nobody 5 1d",
            "The server does not know a player called nobody.",
        ),
        ("//frb other", "radius"),
        ("//frb other 5", "time"),
        ("//frb other 5 x", "Not a length of time"),
        ("//frb", "player"),
    ] {
        let told = server.type_line(line);
        assert!(told[0].contains(expected), "{line}: {told:?}");
    }
    assert_eq!(
        server.type_line("//frb #import"),
        ["The list of all edits is read anew."]
    );
    server.denied.push("souledit.limit.unrestricted");
    server.configure("limits.default.max-radius = 9");
    assert!(server.type_line("//frb * 10 1d")[0].contains('9'));
    server.denied.push("souledit.history.rollback");
    assert_eq!(server.type_line("//frb * 5 1d"), ["Unknown command."]);
    assert!(server.edits.borrow().is_empty());
}

#[test]
fn a_click_tells_who_has_changed_a_block() {
    const STICK: &str = "minecraft:stick";
    let mut running = two_builders("inspect");
    running.server.held = Some(STICK);
    running.server.configure("tools.inspect-lines = 1");
    let wrong = running.server.type_line("/tool inspect -p 2");
    assert_eq!(wrong, ["Click a block with this tool first."]);
    assert!(running.server.type_line("//inspect")[0].contains(STICK));
    let hit = |running: &Running, is_left, at, side| {
        let on = Some((block(at), side));
        running
            .server
            .click_as(STICK, Click { is_left, on })
            .unwrap()
    };
    let told = hit(&running, false, [5, 7, 5], Side::Up);
    assert_eq!(
        told,
        [
            "Edits at 5, 7, 5",
            "30 min ago · other · dirt → sand · //set sand",
            "There are more: /tool inspect -p 2"
        ]
    );
    let told = running.server.type_line("/tool inspect -p 2");
    let builder = "1 h ago · builder · stone → dirt · //set dirt";
    assert_eq!(told[1..], [builder]);
    let told = running.server.type_line("/tool inspect -p 3");
    assert_eq!(told, ["There are no more edits at 5, 7, 5."]);
    // The free place at the side, which an edit has emptied perhaps.
    let told = hit(&running, true, [-1, 2, 5], Side::East);
    assert_eq!(told, ["Edits at 0, 2, 5", builder]);
    let told = hit(&running, true, [0, 2, 5], Side::West);
    assert_eq!(told, ["No edit in the histories has changed -1, 2, 5."]);
}
