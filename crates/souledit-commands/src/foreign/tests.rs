//! Orders of plugins through the engine, in a small world.

mod clipboards;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::SystemTime;

use souledit_core::common::pos::{BlockBox, BlockPos, ChunkPos};
use souledit_core::common::state::StateId;
use souledit_core::engine::{
    Edit, EditId, End, Engine, Memory, Recorder, SessionId, Sessions as Queue, Settings, Summary,
    Urgency,
};
use souledit_core::history::Direction;
use souledit_core::op::{EntityOperation, Operation};
use souledit_core::pattern::Drawing;
use souledit_core::sim::{SimClock, SimExecutor, SimWorld};
use souledit_core::world::OldWorld as _;
use soulkit::selection::Area;
use soulkit::testing::Rng;

use super::*;
use crate::limits::{UNLIMITED, UNRESTRICTED};
use crate::session::{Sender, Sessions};
use crate::testing::world::{GONE, WORLD, Workers, block};
use crate::testing::{Server, english, names, tables};
use crate::{ClipboardRoom, State};

/// The player of the test server.
const ANNA: u128 = 1;
const BYPASS: &str = "souledit.bypass.regions";
const MOST: usize = 64;

/// What an order needs when its turn comes.
enum Work {
    Edit(Box<ForeignEdit>),
    Replay(Arc<Replaying>),
}

struct Turn {
    id: u128,
    work: Work,
}

/// What the engine gets.
type Start = (
    Operation,
    Option<Box<dyn EntityOperation>>,
    Option<u64>,
    Option<Box<dyn Recorder>>,
);

struct Running {
    server: Server,
    plugin: Plugin,
    /// The engine knows them by their ids here.
    orders: Orders<Turn, u128>,
    clipboards: Clipboards,
    bound: Bound,
    /// Handed on and not yet with the engine.
    inbox: RefCell<Vec<(SessionId, Turn)>>,
    queue: Queue<Turn>,
    engine: Engine<Workers>,
    executor: Rc<SimExecutor>,
    world: SimWorld,
    begun: HashMap<EditId, (SessionId, u128)>,
    problems: HashMap<u128, Arc<Replaying>>,
    copying: HashMap<u128, Copying>,
    ended: Vec<Ended>,
    now_ms: Cell<u64>,
    /// The most edits that the engine had at the same time.
    most: usize,
}

fn set(id: u128, area: [[i32; 3]; 2], pattern: &str) -> EditRequest {
    EditRequest {
        id,
        step: Step::Set {
            world: WORLD.to_owned(),
            area: Area::Cuboid(area.map(block)),
            pattern: pattern.to_owned(),
            mask: None,
            clipboard: None,
        },
        player: None,
        protect: None,
        pay: None,
        limit: None,
        keeper: None,
        tell: None,
    }
}

/// Replaces only what a mask matches.
fn mask_with(request: &mut EditRequest, only: Option<&str>) {
    if let Step::Set { mask, .. } = &mut request.step {
        *mask = only.map(str::to_owned);
    }
}

/// The field with a mistake of the calling plugin.
fn wrong_field(refused: &Refused) -> Option<&'static str> {
    match refused {
        Refused::NeedsPlayer(field) | Refused::Wrong(field, _) => Some(field),
        Refused::BadArea(_) => Some("area"),
        _ => None,
    }
}

const SMALL: [[i32; 3]; 2] = [[0, 0, 0], [9, 9, 9]];

fn small(id: u128) -> EditRequest {
    set(id, SMALL, "dirt")
}

impl Running {
    fn new(name: &str) -> Self {
        Self::with_seed(name, 1)
    }

    fn with_seed(name: &str, seed: u64) -> Self {
        let clock = SimClock::default();
        let executor = Rc::new(SimExecutor::new(4, clock.clone(), seed));
        let stone = tables().states.parse("stone").unwrap();
        let workers = Workers(Rc::clone(&executor));
        let memory = Arc::new(Memory::new(64 << 20));
        Self {
            server: Server::new(name),
            plugin: Plugin::new("my-arena"),
            orders: Orders::default(),
            clipboards: Clipboards::default(),
            bound: Bound::default(),
            inbox: RefCell::default(),
            queue: Queue::default(),
            engine: Engine::new(workers, memory, Settings::default()),
            executor,
            world: SimWorld::new(-4..=19, stone, clock),
            begun: HashMap::new(),
            problems: HashMap::new(),
            copying: HashMap::new(),
            ended: Vec::new(),
            now_ms: Cell::new(0),
            most: 0,
        }
    }

    fn make(&self, request: EditRequest) -> Result<ForeignEdit, Refused> {
        self.around(|around| around.edit(&self.plugin, request))
    }

    fn around<T>(&self, ask: impl FnOnce(&Around<'_>) -> T) -> T {
        let around = Around {
            host: &self.server,
            state: &self.server.state,
            tables: &tables(),
            max_changed: 5_000,
            clipboards: &self.clipboards,
            now_ms: self.now_ms.get(),
            time_ms: 1_000,
            seed: 1,
            bound: self.bound,
        };
        ask(&around)
    }

    fn enter(&self, order: Order, work: Work) -> Result<Entered, Refused> {
        let (id, turn) = (order.id, Turn { id: order.id, work });
        let submit = |session, turn| self.inbox.borrow_mut().push((session, turn));
        let at = (MOST, self.now_ms.get());
        self.orders
            .enter(&self.plugin, order, (turn, id), at, &submit)
    }

    fn start(&self, request: EditRequest) -> Result<Entered, Refused> {
        let (id, player) = (request.id, request.player);
        let given = request.keeper;
        let made = self.make(request)?;
        let default = player.map_or(Keeper::Plugin, |_| Keeper::Player);
        let order = Order {
            id,
            kind: Kind::Set,
            player,
            keeper: given.unwrap_or(default),
            touched: Some(Touched::by(&made.edit.world, &made.edit.operation)),
        };
        self.enter(order, Work::Edit(Box::new(made)))
    }

    fn replay(&mut self, id: u128, edit: u128, direction: Direction) -> Entered {
        let replaying = Arc::new(Replaying::new(edit, direction));
        self.problems.insert(id, Arc::clone(&replaying));
        let kind = match direction {
            Direction::Undo => Kind::Undo,
            Direction::Redo => Kind::Redo,
        };
        let order = Order {
            id,
            kind,
            player: None,
            keeper: Keeper::Plugin,
            touched: None,
        };
        self.enter(order, Work::Replay(replaying)).unwrap()
    }

    /// What the engine gets of an order whose turn has come.
    fn begin(&self, work: Work) -> Option<Start> {
        let sessions = &self.server.state.sessions;
        match work {
            Work::Edit(edit) => {
                let ForeignEdit { edit, keeping, .. } = *edit;
                let recorder =
                    keeping.map(|keeping| keeping.recorder(sessions, names(), None).unwrap());
                Some((edit.operation, edit.entities, edit.limit, recorder))
            }
            Work::Replay(replaying) => {
                let slot = sessions.join(self.plugin.sender());
                let history = sessions.history(&slot);
                let replay =
                    replaying.prepare(history, &names(), &self.server.state.deleted, |world| {
                        (world != WORLD).then(|| soulkit::message::Message::text(world))
                    })?;
                Some((
                    replay.operation,
                    replay.entities,
                    None,
                    Some(replay.recorder),
                ))
            }
        }
    }

    fn give(&mut self, session: SessionId, Turn { id, work }: Turn) {
        let Some((operation, entities, limit, recorder)) = self.begin(work) else {
            return self.over(session, id, &nothing(End::Done));
        };
        let edit = self.engine.submit(Edit {
            session,
            urgency: Urgency::Bulk,
            operation,
            entities,
            limit,
            generate: true,
            allowed: None,
            forbidden: None,
            breaker: None,
            payment: None,
            recorder,
            updates: None,
        });
        self.begun.insert(edit, (session, id));
        self.most = self.most.max(self.begun.len());
    }

    fn over(&mut self, session: SessionId, id: u128, summary: &Summary) {
        let mut problem = self.problems.remove(&id).and_then(|one| one.problem());
        if let Some(copying) = self.copying.remove(&id) {
            match copying.end() {
                Ok((_, name, held)) => self.clipboards.keep(&self.plugin, name, held, 0),
                Err(why) => problem = why,
            }
        }
        let submit = |session, turn| self.inbox.borrow_mut().push((session, turn));
        let result = problem.map_or_else(|| Ok(Found::default()), Err);
        let (now, what) = (self.now_ms.get(), (summary, result));
        let ended = self.orders.finished(&self.plugin, id, what, now, &submit);
        self.ended.push(ended.unwrap());
        if let Some(next) = self.queue.next(session) {
            self.give(session, next);
        }
    }

    /// Cancels one order as the server does.
    fn cancel(&mut self, id: u128) {
        match self.orders.cancel(&self.plugin, id).unwrap() {
            Cancelled::Waiting(_) => self.over(SessionId(0), id, &nothing(End::Cancelled)),
            Cancelled::HandedOn(session, id) => {
                let waiting = self.queue.take_waiting(session, |turn| turn.id == id);
                if waiting.is_some() {
                    return self.over(SessionId(0), id, &nothing(End::Cancelled));
                }
                let mut begun = self.begun.iter();
                let (&edit, _) = begun.find(|(_, (_, of))| *of == id).unwrap();
                self.engine.cancel_one(edit);
            }
            Cancelled::Over(_) => {}
        }
    }

    /// Takes back the last edit of the player, as `//undo` does.
    fn undo_of_player(&mut self) {
        let sessions = &self.server.state.sessions;
        let history = sessions.history(&sessions.get(Sender::Player(ANNA)));
        let replay = history.unwrap().replay(Direction::Undo, &names());
        let replay = replay.unwrap().unwrap();
        self.engine.submit(Edit {
            session: SessionId(ANNA),
            urgency: Urgency::Bulk,
            operation: replay.operation,
            entities: replay.entities,
            limit: None,
            generate: true,
            allowed: None,
            forbidden: None,
            breaker: None,
            payment: None,
            recorder: Some(replay.recorder),
            updates: None,
        });
        while !self.engine.is_idle() {
            self.engine.slice(&mut self.world, 30_000_000);
            self.executor.run_all();
        }
        let finished = self.engine.take_finished();
        assert_eq!(finished[0].summary.end, End::Done);
    }

    /// A slice of the engine and a few jobs.
    fn tick(&mut self) {
        loop {
            let inbox = self.inbox.take();
            if inbox.is_empty() {
                break;
            }
            for (session, turn) in inbox {
                if let Some(turn) = self.queue.enter(session, turn) {
                    self.give(session, turn);
                }
            }
        }
        self.engine.slice(&mut self.world, 30_000_000);
        for _ in 0..3 {
            self.executor.run_one();
        }
        for finished in self.engine.take_finished() {
            let (session, id) = self.begun.remove(&finished.id).unwrap();
            self.over(session, id, &finished.summary);
        }
    }

    /// Goes on until nothing is left to do, and answers what has ended.
    fn finish(&mut self) -> Vec<Ended> {
        for _ in 0..100_000 {
            self.tick();
            if self.begun.is_empty() && self.inbox.borrow().is_empty() {
                return std::mem::take(&mut self.ended);
            }
        }
        panic!("the orders do not come to an end");
    }

    /// Carries out one order.
    fn run(&mut self, request: EditRequest) -> Ended {
        self.start(request).unwrap();
        self.finish().pop().unwrap()
    }

    fn undo(&mut self, id: u128, edit: u128) -> Ended {
        self.replay(id, edit, Direction::Undo);
        self.finish().pop().unwrap()
    }

    fn status(&self, id: u128) -> Option<Status> {
        self.orders.status(&self.plugin, id, self.now_ms.get())
    }

    /// The states of all blocks in a box.
    fn blocks(&self, [min, max]: [[i32; 3]; 2]) -> Vec<StateId> {
        let area = BlockBox::new(block(min), block(max));
        let (min, max) = (area.min(), area.max());
        let all = (min.y..=max.y).flat_map(|y| {
            (min.z..=max.z).flat_map(move |z| (min.x..=max.x).map(move |x| BlockPos::new(x, y, z)))
        });
        all.map(|at| self.world.state(at).unwrap()).collect()
    }

    fn is_all(&self, area: [[i32; 3]; 2], name: &str) -> bool {
        let state = tables().states.parse(name).unwrap();
        self.blocks(area).iter().all(|&one| one == state)
    }

    /// The server starts anew with the same files.
    fn restart(&mut self) {
        let folder = self.server.state.sessions.folder().parent().unwrap();
        let room = ClipboardRoom {
            memory: 64 << 20,
            file: 1 << 30,
        };
        let state = State::open(folder.to_owned(), folder.to_owned(), room).0;
        state.sessions.know(names());
        self.server.state = Arc::new(state);
        self.orders = Orders::default();
    }
}

const fn nothing(end: End) -> Summary {
    Summary {
        end,
        changed: 0,
        entities: 0,
        left_out: 0,
        not_loaded: 0,
        updated: 0,
        unpaid: Vec::new(),
        took_ns: 0,
    }
}

/// How the edits of a session are kept, the oldest first.
fn kept(sessions: &Sessions, sender: Sender) -> Vec<String> {
    let history = sessions.history(&sessions.get(sender)).unwrap();
    let entries = history.entries().into_iter();
    let info = entries.map(|entry| history.info(entry.number).unwrap());
    info.map(|info| format!("{} {}", info.id, info.command))
        .collect()
}

#[test]
fn without_a_player_the_edit_is_the_plugin_s() {
    let sim = Running::new("foreign-alone");
    let made = sim.make(small(7)).unwrap();
    assert_eq!((made.protected_for, made.told), (None, None));
    assert_eq!(made.payer, None);
    assert_eq!(made.edit.limit, Some(5_000));
    assert_eq!(made.edit.urgency, Urgency::Bulk);
    let info = made.keeping.unwrap().info().clone();
    assert_eq!((info.id, info.player), (7, sim.plugin.uuid()));
    assert_eq!(info.command, "my-arena: set dirt");

    let none = EditRequest {
        keeper: Some(Keeper::Nobody),
        limit: Some(20),
        protect: Some(false),
        tell: Some(false),
        ..small(7)
    };
    let made = sim.make(none).unwrap();
    assert!(made.keeping.is_none());
    assert_eq!(made.edit.limit, Some(20));

    let refused = |request| wrong_field(&sim.make(request).unwrap_err());
    let protect = Some(true);
    assert_eq!(
        refused(EditRequest {
            protect,
            ..small(7)
        }),
        Some("protect")
    );
    let pay = Some(true);
    assert_eq!(refused(EditRequest { pay, ..small(7) }), Some("pay"));
    let tell = Some(true);
    assert_eq!(refused(EditRequest { tell, ..small(7) }), Some("tell"));
    let keeper = Some(Keeper::Player);
    assert_eq!(refused(EditRequest { keeper, ..small(7) }), Some("history"));
}

#[test]
fn with_a_player_it_is_the_player_s_unless_a_field_says_otherwise() {
    let mut sim = Running::new("foreign-player");
    sim.server.denied = vec![UNRESTRICTED, BYPASS];
    sim.server.configure("limits.default.max-changes = 700");
    let anna = |id| EditRequest {
        player: Some(ANNA),
        ..small(id)
    };
    let made = sim.make(anna(7)).unwrap();
    assert_eq!((made.protected_for, made.told), (Some(ANNA), None));
    assert_eq!(made.payer, Some(ANNA));
    assert_eq!(made.edit.limit, Some(700));
    assert_eq!(made.keeping.unwrap().info().player, ANNA);

    let other = EditRequest {
        protect: Some(false),
        pay: Some(false),
        keeper: Some(Keeper::Plugin),
        tell: Some(true),
        ..anna(7)
    };
    let made = sim.make(other).unwrap();
    assert_eq!((made.protected_for, made.told), (None, Some(ANNA)));
    assert_eq!(made.payer, None);
    assert_eq!(made.keeping.unwrap().info().player, sim.plugin.uuid());
    let keeper = Some(Keeper::Nobody);
    let made = sim.make(EditRequest { keeper, ..anna(7) }).unwrap();
    assert!(made.keeping.is_none());

    // Whoever may edit everywhere is not asked about.
    sim.server.denied = vec![UNRESTRICTED];
    assert_eq!(sim.make(anna(7)).unwrap().protected_for, None);
    let player = Some(99);
    let offline = sim.make(EditRequest { player, ..small(7) });
    assert_eq!(offline.unwrap_err(), Refused::Offline);
}

#[test]
fn a_limit_can_be_lowered_and_never_lifted() {
    let mut sim = Running::new("foreign-limit");
    let limit = |sim: &Running, player, limit| {
        let request = EditRequest {
            player,
            limit,
            ..small(7)
        };
        sim.make(request).unwrap().edit.limit
    };
    assert_eq!(limit(&sim, None, Some(5_001)), Some(5_000));
    assert_eq!(limit(&sim, Some(ANNA), None), None);
    assert_eq!(limit(&sim, Some(ANNA), Some(9_000)), Some(9_000));
    let slot = sim.server.state.sessions.get(sim.server.sender);
    slot.change(|session| session.change_limit = Some(300));
    assert_eq!(limit(&sim, Some(ANNA), Some(9_000)), Some(300));
    sim.server.denied = vec![UNRESTRICTED];
    sim.server.configure("limits.default.max-changes = 200");
    assert_eq!(limit(&sim, Some(ANNA), Some(UNLIMITED)), Some(200));
    assert_eq!(limit(&sim, Some(ANNA), Some(10)), Some(10));

    let limit = Some(10);
    let ended = sim.run(EditRequest { limit, ..small(8) });
    assert_eq!((ended.end, ended.changed), (Ending::Limit, 10));
}

#[test]
fn what_cannot_be_carried_out_is_refused_with_a_reason() {
    let sim = Running::new("foreign-refused");
    let step = |world: &str, area, pattern: &str, mask: Option<&str>| {
        let step = Step::Set {
            world: world.to_owned(),
            area,
            pattern: pattern.to_owned(),
            mask: mask.map(str::to_owned),
            clipboard: None,
        };
        let refused = sim.make(EditRequest { step, ..small(7) }).err();
        refused.unwrap()
    };
    let area = Area::Cuboid(SMALL.map(block));
    let gone = step(GONE, area.clone(), "dirt", None);
    assert_eq!(gone, Refused::NotLoaded(GONE.to_owned()));
    for (pattern, mask, field, place) in [
        ("dirt,nonsense", None, "pattern", 5..13),
        ("dirt", Some("stone,?"), "mask", 6..7),
        // Characters, not bytes.
        ("ä", None, "pattern", 0..1),
    ] {
        let refused = step(WORLD, area.clone(), pattern, mask);
        assert!(matches!(refused, Refused::Unreadable { kind, at, .. }
            if kind.field() == field && at == place));
    }
    // A plugin has no hands, not even with a player.
    let Refused::Unreadable { what, .. } = step(WORLD, area, "hand", None) else {
        panic!("a plugin holds nothing");
    };
    assert_ne!(english(&what), "");
    for area in [
        Area::Cuboid([block([0, 400, 0]), block([5, 500, 5])]),
        Area::Cuboid([block([0, 0, 0]), block([30_000_000, 0, 0])]),
        Area::Polygon {
            heights: [0, 5],
            corners: vec![[0, 0]],
        },
    ] {
        let refused = step(WORLD, area, "dirt", None);
        assert_eq!(wrong_field(&refused), Some("area"));
    }
    let around = Around {
        host: &sim.server,
        state: &sim.server.state,
        tables: &tables(),
        max_changed: UNLIMITED,
        clipboards: &sim.clipboards,
        now_ms: 0,
        time_ms: 0,
        seed: 1,
        bound: Bound::default(),
    };
    assert_eq!(around.check(TextKind::Pattern, "50%dirt,stone"), Ok(()));
    assert_eq!(around.check(TextKind::Mask, ">dirt"), Ok(()));
    assert!(around.check(TextKind::Mask, "50%").is_err());
}

#[test]
fn a_mask_replaces_and_the_player_finds_the_edit_in_the_history() {
    let mut sim = Running::new("foreign-replace");
    sim.run(set(1, [[0, 0, 0], [4, 9, 9]], "dirt"));
    let mut request = small(2);
    mask_with(&mut request, Some("dirt"));
    request.player = Some(ANNA);
    assert_eq!(sim.run(request).changed, 0);
    let mut request = set(3, SMALL, "sand");
    mask_with(&mut request, Some("dirt"));
    request.player = Some(ANNA);
    assert_eq!(sim.run(request).changed, 500);
    assert!(sim.is_all([[5, 0, 0], [9, 9, 9]], "stone"));
    let sessions = &sim.server.state.sessions;
    let of_plugin = kept(sessions, sim.plugin.sender());
    assert_eq!(of_plugin, ["1 my-arena: set dirt"]);
    let of_player = kept(sessions, Sender::Player(ANNA));
    assert_eq!(of_player, ["3 my-arena: replace dirt sand"]);
}

#[test]
fn a_player_who_leaves_while_the_edit_runs_finds_it_when_back() {
    let mut sim = Running::new("foreign-leaves");
    let anna = Sender::Player(ANNA);
    let request = |id| EditRequest {
        player: Some(ANNA),
        ..small(id)
    };
    // The second one has not even begun.
    sim.start(request(1)).unwrap();
    let sand = set(2, SMALL, "sand");
    let player = Some(ANNA);
    sim.start(EditRequest { player, ..sand }).unwrap();
    sim.tick();
    let state = Arc::clone(&sim.server.state);
    state.sessions.quit(anna);
    while !state.save(SystemTime::now()).unwrap() {}
    assert!(state.sessions.ready(anna).is_none());
    assert_eq!(sim.start(request(3)), Err(Refused::Offline));

    let ends = sim.finish().into_iter().map(|ended| (ended.id, ended.end));
    let ends: Vec<_> = ends.collect();
    assert_eq!(ends, [(1, Ending::Done), (2, Ending::Done)]);
    assert!(sim.is_all(SMALL, "sand"));
    let slot = state.sessions.join(anna);
    state.load_session(&slot, SystemTime::now()).unwrap();
    assert_eq!(kept(&state.sessions, anna).len(), 2);
    sim.start(request(3)).unwrap();
    assert_eq!(sim.finish()[0].changed, 1_000);
}

#[test]
fn a_player_whose_session_is_still_being_read_is_not_called_absent() {
    let mut sim = Running::new("foreign-loading");
    let request = |player| EditRequest {
        player: Some(player),
        ..small(1)
    };
    let slot = sim.server.state.sessions.join(Sender::Player(2));
    // The one has come, and nobody has told us yet of the other.
    sim.server.arriving = vec![2, 3];
    for player in [2, 3] {
        assert_eq!(sim.start(request(player)), Err(Refused::Loading));
    }
    assert_eq!(sim.start(request(4)), Err(Refused::Offline));

    let state = Arc::clone(&sim.server.state);
    state.load_session(&slot, SystemTime::now()).unwrap();
    // The refused order has left nothing behind: the same id is taken now.
    sim.start(request(2)).unwrap();
    assert_eq!(sim.finish()[0].changed, 1_000);
}

#[test]
fn a_plugin_takes_back_any_edit_of_its_own_also_after_a_restart() {
    let mut sim = Running::new("foreign-undo");
    let far = [[40, 0, 0], [49, 9, 9]];
    sim.run(small(1));
    sim.run(set(2, far, "sand"));
    sim.restart();
    assert_eq!(sim.status(1), None);

    // Not the last one.
    let ended = sim.undo(10, 1);
    let what = (ended.kind, ended.end, ended.changed);
    assert_eq!(what, (Kind::Undo, Ending::Done, 1_000));
    assert!(sim.is_all(SMALL, "stone") && sim.is_all(far, "sand"));
    // Twice does no harm.
    let ended = sim.undo(11, 1);
    assert_eq!((ended.end, ended.changed), (Ending::Done, 0));
    sim.replay(12, 1, Direction::Redo);
    assert_eq!(sim.finish()[0].changed, 1_000);
    assert!(sim.is_all(SMALL, "dirt"));
    assert_eq!(sim.undo(13, 1).changed, 1_000);
}

#[test]
fn an_undo_leaves_out_chunks_that_were_deleted_after_the_edit() {
    let mut sim = Running::new("foreign-deleted");
    let [here, beside] = [[[8, 0, 0], [15, 0, 0]], [[16, 0, 0], [23, 0, 0]]];
    sim.run(set(1, [here[0], beside[1]], "sand"));
    let deleted = &sim.server.state.deleted;
    deleted
        .begin("one", WORLD, u64::MAX, &[ChunkPos::new(1, 0)])
        .unwrap();
    assert_eq!(sim.undo(2, 1).changed, 8);
    assert!(sim.is_all(here, "stone") && sim.is_all(beside, "sand"));
}

#[test]
fn edits_of_others_are_unknown_to_a_plugin() {
    let mut sim = Running::new("foreign-others");
    let player = Some(ANNA);
    sim.run(EditRequest { player, ..small(1) });
    let own = std::mem::replace(&mut sim.plugin, Plugin::new("other"));
    sim.run(set(2, [[20, 0, 0], [25, 5, 5]], "dirt"));
    sim.plugin = own;
    for (id, edit) in [(10, 1), (11, 2), (12, 3)] {
        let ended = sim.undo(id, edit);
        let Ending::Failed(why) = ended.end else {
            panic!("{ended:?}");
        };
        assert!(english(&why).contains("no edit with this id"));
    }
    assert!(sim.is_all(SMALL, "dirt"));
}

#[test]
fn the_same_id_twice_is_one_order() {
    let mut sim = Running::new("foreign-twice");
    assert_eq!(sim.start(small(1)), Ok(Entered::Taken { waits: 0 }));
    let again = sim.start(set(1, SMALL, "sand"));
    let begun = Status::Running {
        changed: 0,
        done: 0,
        chunks: 0,
    };
    assert_eq!(again, Ok(Entered::Known(begun)));
    // One after the other in the same history.
    assert_eq!(sim.start(small(2)), Ok(Entered::Taken { waits: 1 }));
    assert_eq!(sim.start(small(2)), Ok(Entered::Known(Status::Waiting)));
    let ended = sim.finish();
    assert_eq!(ended.len(), 2);
    let again = sim.start(set(1, SMALL, "sand"));
    assert_eq!(again, Ok(Entered::Known(Status::Ended(ended[0].clone()))));
    assert!(sim.finish().is_empty() && sim.is_all(SMALL, "dirt"));

    sim.now_ms.set(60 * 60 * 1_000 + 1);
    assert_eq!(sim.status(1), None);
}

#[test]
fn a_plugin_has_so_many_open_orders_and_no_more() {
    let sim = Running::new("foreign-many");
    for id in 0..MOST as u128 {
        sim.start(small(id)).unwrap();
    }
    assert_eq!(sim.start(small(64)), Err(Refused::TooMany(MOST)));
    // One it has given already is still known.
    assert!(matches!(sim.start(small(63)), Ok(Entered::Known(_))));
}

/// Edits that meet, so that their order shows, with and without a history.
fn overlapping(seed: u64, count: u128, keepers: &[Keeper]) -> Vec<EditRequest> {
    let mut random = Rng::new(seed);
    let mut below = |n: u32| i32::try_from(random.below(n)).unwrap();
    let requests = (1..=count).map(|id| {
        let min = [below(60), below(20), below(60)];
        let max = [0, 1, 2].map(|axis| min[axis] + 5 + below(30));
        let (pattern, mask) = [
            ("dirt", None),
            ("sand", None),
            ("dirt,sand", None),
            ("oak_log", Some("dirt")),
            ("dirt", Some(">sand")),
            ("air", Some("oak_log")),
        ][usize::try_from(below(6)).unwrap()];
        let mut request = set(id, [min, max], pattern);
        mask_with(&mut request, mask);
        request.keeper = Some(keepers[usize::try_from(below(99)).unwrap() % keepers.len()]);
        if request.keeper == Some(Keeper::Player) {
            request.player = Some(ANNA);
        }
        request
    });
    requests.collect()
}

#[test]
fn edits_side_by_side_give_the_same_world_as_one_after_the_other() {
    const ALL: [[i32; 3]; 2] = [[0, 0, 0], [95, 55, 95]];
    let nobody: &[Keeper] = &[Keeper::Nobody];
    let mixed = &[
        Keeper::Nobody,
        Keeper::Plugin,
        Keeper::Nobody,
        Keeper::Player,
    ];
    for (seed, count, keepers) in [
        (1, 8, nobody),
        (2, 8, nobody),
        (3, 30, nobody),
        (4, 30, mixed),
    ] {
        let mut one_by_one = Running::with_seed("foreign-one-by-one", seed);
        for request in overlapping(seed, count, keepers) {
            one_by_one.run(request);
        }
        let mut together = Running::with_seed("foreign-together", seed);
        for request in overlapping(seed, count, keepers) {
            together.start(request).unwrap();
        }
        assert_eq!(together.finish().len(), usize::try_from(count).unwrap());
        assert!(
            together.most > 1 && together.most <= 10,
            "{}",
            together.most
        );
        let is_same = together.blocks(ALL) == one_by_one.blocks(ALL);
        assert!(is_same, "seed {seed}");
    }
}

#[test]
fn eight_without_a_history_run_at_once_wherever_they_are() {
    let mut sim = Running::new("foreign-eight");
    for id in 0..20 {
        let x = i32::try_from(id).unwrap() * 32;
        let request = EditRequest {
            keeper: Some(Keeper::Nobody),
            ..set(id, [[x, 0, 0], [x + 9, 9, 9]], "dirt")
        };
        let waits = if id < 8 {
            0
        } else {
            usize::try_from(id).unwrap()
        };
        assert_eq!(sim.start(request), Ok(Entered::Taken { waits }));
    }
    assert_eq!(sim.finish().len(), 20);
    assert_eq!(sim.most, 8);
}

#[test]
fn one_edit_of_a_player_is_cancelled_and_all_that_was_written_can_be_undone() {
    const LARGE: [[i32; 3]; 2] = [[0, 0, 0], [99, 40, 99]];
    let mut sim = Running::new("foreign-cancel-one");
    for (id, area) in [
        (1, LARGE),
        (2, [[200, 0, 0], [209, 9, 9]]),
        (3, [[220, 0, 0], [229, 9, 9]]),
        (4, [[240, 0, 0], [249, 9, 9]]),
    ] {
        let player = Some(ANNA);
        let request = set(id, area, "dirt");
        sim.start(EditRequest { player, ..request }).unwrap();
    }
    while sim.engine.changed() == 0 {
        sim.tick();
    }
    sim.cancel(3);
    sim.cancel(1);
    let mut ended = sim.finish();
    ended.sort_by_key(|ended| ended.id);
    let ends: Vec<_> = ended.iter().map(|ended| ended.end.clone()).collect();
    let (done, cancelled) = (Ending::Done, Ending::Cancelled);
    assert_eq!(ends, [cancelled.clone(), done.clone(), cancelled, done]);
    assert!((1..100 * 41 * 100).contains(&ended[0].changed));
    let changed = [1, 2, 3].map(|at| ended[at].changed);
    assert_eq!(changed, [1_000, 0, 1_000]);
    assert!(!sim.is_all(LARGE, "stone") && !sim.is_all(LARGE, "dirt"));

    // The one that never began left nothing.
    let kept = kept(&sim.server.state.sessions, Sender::Player(ANNA));
    assert_eq!(kept.len(), 3);
    for _ in kept {
        sim.undo_of_player();
    }
    assert!(sim.is_all([[0, 0, 0], [249, 40, 99]], "stone"));
}

#[test]
fn a_waiting_order_is_cancelled_and_a_stop_ends_all_others() {
    let mut sim = Running::new("foreign-cancel");
    for id in 1..=4 {
        sim.start(small(id)).unwrap();
    }
    sim.tick();
    sim.cancel(1);
    sim.cancel(2);
    let player = Some(ANNA);
    sim.start(EditRequest {
        player,
        ..set(5, [[90, 0, 90], [91, 1, 91]], "dirt")
    })
    .unwrap();
    assert!(sim.orders.cancel(&sim.plugin, 6).is_none());

    let stopped = sim.orders.stop();
    assert_eq!(
        stopped.iter().map(|turn| turn.id).collect::<Vec<_>>(),
        [3, 4]
    );
    for turn in stopped {
        sim.over(SessionId(0), turn.id, &nothing(End::Stopped));
    }
    assert_eq!(sim.start(small(7)), Err(Refused::Stopping));
    let mut ends: Vec<_> = sim.finish().into_iter().map(|e| (e.id, e.end)).collect();
    ends.sort_by_key(|&(id, _)| id);
    assert_eq!(ends.len(), 5);
    assert_eq!(ends[0].1, Ending::Cancelled);
    assert_eq!(ends[1].1, Ending::Cancelled);
    assert_eq!(ends[3].1, Ending::Stopped);
    let over = sim.orders.cancel(&sim.plugin, 2);
    assert!(matches!(over, Some(Cancelled::Over(_))));
}

/// A build of an agent.
fn build(id: u128, parts: Vec<BuildPart>) -> EditRequest {
    let step = Step::Build {
        world: WORLD.to_owned(),
        name: "a hut".to_owned(),
        parts,
    };
    EditRequest { step, ..small(id) }
}

fn fill([min, max]: [[i32; 3]; 2], pattern: &str, mask: Option<&str>) -> BuildPart {
    let area = BlockBox::new(block(min), block(max));
    BuildPart {
        making: Making::Fill(Arc::new(area), Some(pattern.to_owned())),
        mask: mask.map(str::to_owned),
        biome: None,
    }
}

#[test]
fn a_build_of_several_parts_is_one_edit_and_one_undo() {
    let mut sim = Running::new("foreign-build");
    sim.plugin = Plugin::agent("soulmcp", "helper");
    let rows = ["DD", "D "].map(str::to_owned).to_vec();
    let drawing = Drawing::new(block([20, 5, 0]), &[rows], &['D'], 2).unwrap();
    let parts = vec![
        fill(SMALL, "glass", None),
        fill([[1, 1, 1], [8, 8, 8]], "air", None),
        fill([[0, 0, 0], [9, 0, 9]], "dirt", Some("glass")),
        BuildPart {
            making: Making::Draw(Arc::new(drawing), vec!["dirt".to_owned()]),
            mask: None,
            biome: None,
        },
    ];
    let ended = sim.run(build(7, parts));
    assert_eq!((ended.end, ended.changed), (Ending::Done, 1_000 + 6));
    assert!(sim.is_all([[1, 1, 1], [8, 8, 8]], "air"));
    assert!(sim.is_all([[0, 0, 0], [9, 0, 9]], "dirt"));
    assert!(sim.is_all([[0, 9, 0], [9, 9, 9]], "glass"));
    assert!(sim.is_all([[20, 6, 1], [20, 6, 1]], "dirt"));
    assert!(sim.is_all([[21, 5, 1], [21, 6, 1]], "stone"));

    let sessions = &sim.server.state.sessions;
    let history = sessions
        .history(&sessions.join(sim.plugin.sender()))
        .unwrap();
    let known = builds(&history, Some(WORLD), 5);
    assert_eq!(known.len(), 1);
    assert_eq!((known[0].info.id, known[0].is_undone), (7, false));
    assert_eq!(known[0].info.command, "soulmcp/helper: a hut");
    assert_eq!(builds(&history, Some("minecraft:other"), 5), []);
    let next = |direction| latest(&history, WORLD, direction).map(|info| info.id);
    assert_eq!(
        (next(Direction::Undo), next(Direction::Redo)),
        (Some(7), None)
    );
    assert_eq!(sim.undo(8, 7).end, Ending::Done);
    assert!(sim.is_all([[0, 0, 0], [21, 9, 9]], "stone"));
    assert_eq!(
        (next(Direction::Undo), next(Direction::Redo)),
        (None, Some(7))
    );
}

#[test]
fn a_mistake_in_a_part_names_it_and_nothing_is_ordered() {
    let sim = Running::new("foreign-build-wrong");
    let refused = |parts| sim.make(build(7, parts)).unwrap_err();
    let wrong = refused(vec![
        fill(SMALL, "dirt", None),
        fill(SMALL, "no_block", None),
    ]);
    let Refused::InPart(1, why) = wrong else {
        panic!("{wrong:?}");
    };
    assert!(matches!(
        *why,
        Refused::Unreadable {
            kind: TextKind::Pattern,
            ..
        }
    ));
    let huge = [[0, 0, 0], [20_000, 9, 20_000]];
    assert!(matches!(
        refused(vec![fill(huge, "dirt", None)]),
        Refused::Limit(..)
    ));
    assert_eq!(wrong_field(&refused(Vec::new())), Some("steps"));
}

#[test]
fn an_area_is_counted_without_a_change() {
    let mut sim = Running::new("foreign-count");
    sim.run(small(7));
    let area = BlockBox::new(block([0, 0, 0]), block([9, 9, 19]));
    let count = |mask| sim.around(|around| around.count(WORLD.to_owned(), area, mask));
    let (all, counted) = count(None).unwrap();
    let (_, unknown) = count(Some("dirt")).unwrap();
    let order = Order {
        id: 8,
        kind: Kind::Copy,
        player: None,
        keeper: Keeper::Nobody,
        touched: None,
    };
    sim.enter(order, Work::Edit(Box::new(all))).unwrap();
    sim.finish();
    let names: Vec<_> = counted
        .get()
        .unwrap()
        .iter()
        .map(|(name, n)| (&**name, *n))
        .collect();
    assert_eq!(names.iter().map(|(_, n)| n).sum::<u64>(), 2_000);
    assert_eq!(names.len(), 2, "{names:?}");
    assert!(unknown.get().is_none());
}

#[test]
fn a_build_stays_in_the_area_of_its_agent() {
    let mut sim = Running::new("foreign-area");
    sim.plugin = Plugin::agent("soulmcp", "helper");
    let area = |x: i32| BlockBox::new(block([x, 0, 0]), block([x + 31, 31, 31]));
    sim.bound.area = Some(area(0));
    let parts = || vec![fill([[-40, 0, 0], [40, 0, 0]], "dirt", None)];
    let made = sim.make(build(7, parts())).unwrap();
    // The guard of the engine cuts what lies in the same section.
    let bounds = BlockBox::new(block([0, 0, 0]), block([31, 0, 0]));
    assert_eq!(made.edit.operation.bounds(), bounds);
    assert_eq!(made.keeping.unwrap().info().bounds, bounds);
    sim.run(build(8, parts()));
    assert!(sim.is_all([[-40, 0, 0], [-1, 0, 0]], "stone"));
    assert!(sim.is_all([[32, 0, 0], [40, 0, 0]], "stone"));
    sim.bound.area = Some(area(1_000));
    assert!(matches!(
        sim.make(build(9, parts())),
        Err(Refused::Failed(_))
    ));
}

#[test]
fn whoever_builds_for_a_player_is_bound_as_they_are() {
    let mut sim = Running::new("foreign-behalf");
    sim.plugin = Plugin::agent("soulmcp", "helper");
    sim.bound.player = Some(ANNA);
    let order = |id, pattern: &str| EditRequest {
        player: Some(ANNA),
        ..build(id, vec![fill(SMALL, pattern, None)])
    };
    assert!(sim.make(order(1, "chest{a:1}")).is_ok());
    sim.server.denied.push("souledit.nbt");
    assert!(matches!(
        sim.make(order(1, "chest{a:1}")),
        Err(Refused::InPart(0, _))
    ));
    // The limit of agents holds for a player without limits as well.
    assert_eq!(sim.make(order(1, "dirt")).unwrap().edit.limit, Some(5_000));
    let own = |limit| {
        let slot = sim.server.state.sessions.get(Sender::Player(ANNA));
        slot.change(|session| session.change_limit = limit);
        sim.make(order(1, "dirt")).unwrap().edit.limit
    };
    assert_eq!(own(Some(70)), Some(70));
    assert_eq!(own(None), Some(5_000));

    sim.server.type_line("//gmask !stone");
    assert_eq!(sim.run(order(2, "dirt")).changed, 0);
    sim.server.type_line("//gmask");
    assert_eq!(sim.run(order(3, "dirt")).changed, 1_000);
    let sessions = &sim.server.state.sessions;
    let kept = kept(sessions, Sender::Player(ANNA));
    assert_eq!(kept.last().unwrap(), "3 soulmcp/helper: a hut");

    sim.bound.player = Some(77);
    assert_eq!(sim.make(order(4, "dirt")).unwrap_err(), Refused::Offline);
}

#[test]
fn an_undo_for_a_player_is_only_for_the_next_edit() {
    let mut sim = Running::new("foreign-in-turn");
    for id in [1, 2] {
        let mut request = small(id);
        request.player = Some(ANNA);
        request.step = set(id, SMALL, if id == 1 { "dirt" } else { "sand" }).step;
        sim.run(request);
    }
    let sessions = &sim.server.state.sessions;
    let history = || sessions.history(&sessions.get(Sender::Player(ANNA)));
    let ask = |edit, direction| {
        let replaying = Replaying::new(edit, direction).in_turn();
        let deleted = &sim.server.state.deleted;
        let found = replaying.prepare(history(), &names(), deleted, |_| None);
        (found.is_some(), replaying.problem().is_some())
    };
    assert_eq!(ask(1, Direction::Undo), (false, true));
    assert_eq!(ask(2, Direction::Undo), (true, false));
}

#[test]
fn a_shape_gets_a_biome_and_undo_brings_the_old_one_back() {
    let mut sim = Running::new("foreign-biome");
    let part = |biome: &str, pattern: Option<&str>| BuildPart {
        making: Making::Fill(
            Arc::new(BlockBox::new(block([0, 0, 0]), block([15, 15, 15]))),
            pattern.map(str::to_owned),
        ),
        mask: Some("stone".to_owned()),
        biome: Some(biome.to_owned()),
    };
    let desert = tables().biomes.find("desert").unwrap();
    let biome = |sim: &Running| {
        let section = sim.world.section(block([0, 0, 0]).section()).unwrap();
        section
            .biomes
            .as_ref()
            .unwrap()
            .get(block([3, 3, 3]).index())
    };
    let before = biome(&sim);
    assert_ne!(before, desert);
    let ended = sim.run(build(1, vec![part("desert", Some("dirt"))]));
    assert_eq!((ended.end, ended.changed), (Ending::Done, 4_096));
    assert_eq!(biome(&sim), desert);
    assert!(sim.is_all([[0, 0, 0], [15, 15, 15]], "dirt"));
    sim.undo(2, 1);
    assert_eq!(biome(&sim), before);
    let refused = sim
        .make(build(3, vec![part("no_biome", None)]))
        .unwrap_err();
    assert!(matches!(refused, Refused::InPart(0, why) if wrong_field(&why) == Some("biome")));
}
