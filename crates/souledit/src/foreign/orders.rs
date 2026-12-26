//! The orders of other plugins on their way through the engine. When each of them begins,
//! `souledit_commands::foreign::Orders` decides.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use souledit_api::{self as api, clipboard};
use souledit_commands::edit;
use souledit_commands::foreign::{
    Copying, FileWork, Filed, ForeignEdit, Found, Keeper, Keeping, Kind, Order, Plugin, Refused,
    Replaying, SaveRequest, Step, Touched,
};
use souledit_commands::session::{Sender, Slot};
use souledit_core::engine::{Allowed, End, Forbidden, Progress, RecordError, SessionId, Summary};
use souledit_core::history::Direction;
use souledit_world::{Handle, Listener, Protection, Start, Work};
use soulkit::message::{Message, Tone};
use soulkit_api::{Fault, Taken};
use soulkit_server::sdk::{Player, Uuid};
use soulkit_server::worlds;

use super::{around, words};
use crate::purse::Paying;
use crate::server::{Anywhere, Server, Shared};

/// The end of an order that never began.
pub const CANCELLED: Summary = never(End::Cancelled);
const STOPPED: Summary = never(End::Stopped);

const fn never(end: End) -> Summary {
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

/// Which order it is.
#[derive(Clone, Debug)]
pub struct Name {
    by: Plugin,
    id: u128,
}

/// What it takes to carry an order out.
#[derive(Debug)]
pub struct Job {
    pub name: Name,
    hold: Hold,
    what: What,
}

#[derive(Debug)]
enum What {
    Edit(Box<ForeignEdit>, Guard),
    /// An undo or redo, and the session with the history.
    Replay(Arc<Replaying>, Arc<Slot>, Guard),
    /// A copy and what it fills.
    Copy(Box<ForeignEdit>, Copying),
    /// Loading or saving.
    File(Box<FileWork>),
}

/// Where an order without a player keeps out; nowhere without one.
pub type Guard = Option<Box<dyn Allowed>>;

/// What ends an order that has begun.
#[derive(Clone, Debug)]
pub enum Hold {
    /// The engine knows it by this.
    Edit(Handle),
    /// Once it is `true`.
    File(Arc<AtomicBool>),
}

/// Work on a file, which ends its order in any case: also if nobody goes on with it, because the
/// server stops.
struct Filing {
    shared: Arc<Shared>,
    name: Name,
    /// `None` once it is over.
    work: Option<Box<FileWork>>,
    started: Instant,
}

/// Hears of an order.
#[derive(Debug)]
struct Report {
    shared: Arc<Shared>,
    name: Name,
    /// Whose edit it is.
    whose: Sender,
    /// Why nothing could be done.
    problem: Problem,
    /// What a copy fills.
    copying: Option<Copying>,
    /// The player who reads how it went.
    told: Option<Told>,
}

#[derive(Debug)]
enum Problem {
    None,
    /// The world has been unloaded since the order was given.
    WorldGone(String),
    /// What the history says.
    Of(Arc<Replaying>),
}

#[derive(Debug)]
struct Told {
    player: u128,
    /// Whether a part of the area was outside the world.
    outside: bool,
    is_recorded: bool,
}

/// Takes the order of an edit.
pub fn edit(shared: &Arc<Shared>, by: &Plugin, edit: api::Edit) -> Result<Taken<api::Done>, Fault> {
    // First of all: a repeated call gets its answer even if the edit were refused now.
    if let Some(known) = known(shared, by, edit.id) {
        return Ok(known);
    }
    let request = words::request(edit)?;
    let kind = match request.step {
        Step::Set { .. } | Step::Build { .. } => Kind::Set,
        Step::Paste(_) => Kind::Paste,
        Step::Blocks { .. } => Kind::Blocks,
    };
    let (id, player, keeper) = (request.id, request.player, request.keeper());
    let edit = around(shared, by, |around| around.edit(by, request))?;
    guarded(shared, by, (id, kind, player, keeper), edit, None)
}

/// Takes the order of an edit that is ready.
pub fn guarded(
    shared: &Arc<Shared>,
    by: &Plugin,
    (id, kind, player, keeper): (u128, Kind, Option<u128>, Keeper),
    edit: ForeignEdit,
    guard: Guard,
) -> Result<Taken<api::Done>, Fault> {
    let order = Order {
        id,
        kind,
        player,
        keeper,
        touched: Some(Touched::by(&edit.edit.world, &edit.edit.operation)),
    };
    enter(shared, by, order, What::Edit(Box::new(edit), guard))
}

/// Takes the order of an undo or redo. With a player it is one of the plugin's edits in their history,
/// and only if it is the next one there.
pub fn replay(
    shared: &Arc<Shared>,
    (by, player): (&Plugin, Option<u128>),
    again: &api::Again,
    direction: Direction,
    guard: Guard,
) -> Result<Taken<api::Done>, Fault> {
    if let Some(known) = known(shared, by, again.id) {
        return Ok(known);
    }
    let order = Order {
        id: again.id.to_u128(),
        kind: match direction {
            Direction::Undo => Kind::Undo,
            Direction::Redo => Kind::Redo,
        },
        player,
        keeper: player.map_or(Keeper::Plugin, |_| Keeper::Player),
        touched: None,
    };
    let replaying = Replaying::new(again.edit.to_u128(), direction);
    let sessions = &shared.state.sessions;
    let (replaying, slot) = match player {
        None => (replaying, sessions.join(by.sender())),
        Some(player) => {
            let slot = sessions.present(player);
            let gone = || words::fault(&shared.texts, &Refused::Offline);
            (replaying.in_turn(), slot.ok_or_else(gone)?)
        }
    };
    enter(
        shared,
        by,
        order,
        What::Replay(Arc::new(replaying), slot, guard),
    )
}

/// Takes the order of a copy.
pub fn copy(
    shared: &Arc<Shared>,
    by: &Plugin,
    copy: clipboard::Copy,
) -> Result<Taken<api::Done>, Fault> {
    let id = copy.id;
    if let Some(known) = known(shared, by, id) {
        return Ok(known);
    }
    let request = words::copy(copy)?;
    let (edit, copying) = around(shared, by, |around| around.copy(by, request))?;
    let order = Order {
        id: id.to_u128(),
        kind: Kind::Copy,
        player: None,
        keeper: Keeper::Nobody,
        touched: Some(Touched::by(&edit.edit.world, &edit.edit.operation)),
    };
    enter(shared, by, order, What::Copy(Box::new(edit), copying))
}

/// Takes the order to load a clipboard.
pub fn load(
    shared: &Arc<Shared>,
    by: &Plugin,
    load: clipboard::Load,
) -> Result<Taken<api::Done>, Fault> {
    if let Some(known) = known(shared, by, load.id) {
        return Ok(known);
    }
    let source = words::source(load.file, load.bytes)?;
    let home = shared.foreign.home(by);
    let work = around(shared, by, |around| {
        around.load(by, load.name, source, home.as_deref())
    })?;
    file(shared, by, (load.id, Kind::Load), work)
}

/// Takes the order to save one.
pub fn save(
    shared: &Arc<Shared>,
    by: &Plugin,
    save: clipboard::Save,
) -> Result<Taken<api::Done>, Fault> {
    if let Some(known) = known(shared, by, save.id) {
        return Ok(known);
    }
    let request = SaveRequest {
        name: save.name,
        file: save.file,
        format: save.format,
        overwrite: save.overwrite,
    };
    let home = shared.foreign.home(by);
    let work = around(shared, by, |around| {
        around.save(by, request, home.as_deref())
    })?;
    file(shared, by, (save.id, Kind::Save), work)
}

fn file(
    shared: &Arc<Shared>,
    by: &Plugin,
    (id, kind): (Uuid, Kind),
    work: FileWork,
) -> Result<Taken<api::Done>, Fault> {
    let order = Order {
        id: id.to_u128(),
        kind,
        player: None,
        keeper: Keeper::Nobody,
        touched: None,
    };
    enter(shared, by, order, What::File(Box::new(work)))
}

/// What a call answers whose order is known already.
fn known(shared: &Shared, by: &Plugin, id: Uuid) -> Option<Taken<api::Done>> {
    let orders = &shared.foreign.orders;
    let status = orders.status(by, id.to_u128(), shared.now_ms())?;
    let end = words::progress(&shared.texts, by, status).end;
    Some(Taken { end })
}

fn enter(
    shared: &Arc<Shared>,
    by: &Plugin,
    order: Order,
    what: What,
) -> Result<Taken<api::Done>, Fault> {
    if shared.running.get().is_none() {
        return Err(words::not_ready().into());
    }
    let id = order.id;
    let hold = match &what {
        What::File(work) => Hold::File(work.cancelling()),
        _ => Hold::Edit(Handle::new()),
    };
    let job = Job {
        name: Name { by: by.clone(), id },
        hold: hold.clone(),
        what,
    };
    let at = (shared.foreign.gate.most_open_orders(), shared.now_ms());
    let submit = |session, job| submit(shared, session, job);
    let entered = shared
        .foreign
        .orders
        .enter(by, order, (job, hold), at, &submit);
    let entered = entered.map_err(|refused| words::fault(&shared.texts, &refused))?;
    Ok(words::taken(&shared.texts, by, entered))
}

/// Hands an order whose turn has come on to the engine.
fn submit(shared: &Arc<Shared>, session: SessionId, job: Job) {
    let Some(running) = shared.running.get() else {
        return;
    };
    let Job { name, hold, what } = job;
    let (what, handle) = match (what, hold) {
        (What::File(work), _) => {
            let mut filing = Filing {
                shared: Arc::clone(shared),
                name,
                work: Some(work),
                started: Instant::now(),
            };
            return running.edits.work_through(move || filing.step(), drop);
        }
        (what, Hold::Edit(handle)) => (what, handle),
        // Only files have it.
        (what, Hold::File(_)) => (what, Handle::new()),
    };
    let whose = name.by.sender();
    let mut report = Report {
        shared: Arc::clone(shared),
        name,
        whose,
        problem: Problem::None,
        copying: None,
        told: None,
    };
    let work = match what {
        What::Edit(edit, guard) => work(shared, *edit, guard, &mut report),
        What::Copy(edit, copying) => {
            report.copying = Some(copying);
            work(shared, *edit, None, &mut report)
        }
        // It has gone its own way.
        What::File(_) => return,
        What::Replay(replaying, slot, guard) => {
            report.problem = Problem::Of(Arc::clone(&replaying));
            let shared = Arc::clone(shared);
            let is_agent = report.name.by.is_agent();
            Work::Prepare(Box::new(move || {
                let deleted = &shared.state.deleted;
                let replayed = shared.replayed(
                    &slot,
                    |history, names, missing| replaying.prepare(history, names, deleted, missing),
                    // As if they repeated it themselves, or it would give their items for nothing.
                    |replay| replay.payer().and_then(|payer| pays(&shared, payer)),
                    || match slot.sender() {
                        _ if is_agent => shared.forbidden(|_| false),
                        // Plugins have a history of their own under an id like that of a player.
                        Sender::Player(id) if is_online(id) => forbidden(&shared, id),
                        _ => None,
                    },
                )?;
                Ok(replayed.map(|(start, _)| Start {
                    allowed: guard,
                    ..start
                }))
            }))
        }
    };
    let order = souledit_world::Order {
        session,
        work,
        listener: Box::new(report),
    };
    running.edits.submit_as(order, &handle);
}

/// How a player pays for edits, if they have to.
fn pays(shared: &Arc<Shared>, player: u128) -> Option<Paying> {
    Server::new(Arc::clone(shared), Sender::Player(player), Anywhere).pays()
}

/// The blocks a player may not place.
fn forbidden(shared: &Arc<Shared>, player: u128) -> Option<Arc<Forbidden>> {
    Server::new(Arc::clone(shared), Sender::Player(player), Anywhere).forbidden()
}

fn is_online(id: u128) -> bool {
    Player::new(Uuid::from_u128(id)).info().is_ok()
}

/// What the engine gets for an edit.
fn work(shared: &Arc<Shared>, foreign: ForeignEdit, guard: Guard, report: &mut Report) -> Work {
    let ForeignEdit {
        edit,
        keeping,
        player,
        protected_for,
        payer,
        told,
        ..
    } = foreign;
    report.told = told.map(|player| Told {
        player,
        outside: edit.outside,
        is_recorded: keeping.is_some(),
    });
    if let Some(keeping) = &keeping {
        report.whose = Sender::Player(keeping.info().player);
    }
    let Some(world) = worlds::find(&edit.world) else {
        report.problem = Problem::WorldGone(edit.world);
        return Work::Prepare(Box::new(|| Ok(None)));
    };
    let protection =
        protected_for.and_then(|player| Protection::of(Uuid::from_u128(player), world));
    let start = Start {
        whose: report.whose,
        world: world.0,
        urgency: edit.urgency,
        operation: edit.operation,
        entities: edit.entities,
        limit: edit.limit,
        generate: edit.generate,
        allowed: protection.map_or(guard, |protection| Some(Box::new(protection))),
        forbidden: match player {
            // Also for a player who may place them: that is a right of operators.
            _ if report.name.by.is_agent() => shared.forbidden(|_| false),
            Some(player) => forbidden(shared, player),
            None => None,
        },
        breaker: None,
        payment: None,
        recorder: None,
        updates: None,
    };
    let pays = payer.and_then(|payer| pays(shared, payer));
    let pays = pays.map(|pays| (pays, false));
    let Some(keeping) = keeping else {
        // At once, or a later edit on the same chunks could overtake it.
        let payment = shared.pay(pays).map(|(payment, _)| payment);
        return Work::Ready(Box::new(Start { payment, ..start }));
    };
    if pays.is_none() && keeping.is_open() {
        return match recorded(shared, start, keeping, None) {
            Ok(start) => Work::Ready(Box::new(start)),
            Err(problem) => Work::Prepare(Box::new(move || Err(problem))),
        };
    }
    let shared = Arc::clone(shared);
    Work::Prepare(Box::new(move || {
        recorded(&shared, start, keeping, pays).map(Some)
    }))
}

/// The edit with who records it and who pays for it. Touches files unless the history is open.
fn recorded(
    shared: &Arc<Shared>,
    start: Start,
    keeping: Keeping,
    pays: Option<(Paying, bool)>,
) -> Result<Start, RecordError> {
    let Some(running) = shared.running.get() else {
        return Ok(start);
    };
    let (payment, paid) = shared.pay(pays).unzip();
    let recorder = keeping.recorder(&shared.state.sessions, running.names(), paid)?;
    Ok(Start {
        payment,
        recorder: Some(recorder),
        ..start
    })
}

/// An order is over, also one that never began: lets those begin that have waited for it, and tells
/// the plugin. Never with a lock held.
pub fn finished(
    shared: &Arc<Shared>,
    name: &Name,
    summary: &Summary,
    result: Result<Found, Message>,
) {
    let Name { by, id } = name;
    let submit = |session, job| submit(shared, session, job);
    let (orders, now) = (&shared.foreign.orders, shared.now_ms());
    let ended = orders.finished(by, *id, (summary, result), now, &submit);
    // Whoever has asked for an agent follows the order.
    if let Some(ended) = ended.filter(|_| !by.is_agent()) {
        shared
            .foreign
            .done
            .add(words::done(&shared.texts, by, ended));
    }
}

/// Ends the orders that have not begun, lets none begin any more and asks no other plugin. Before the
/// edits are stopped.
pub fn stop(shared: &Arc<Shared>) {
    shared.foreign.added.stop();
    for job in shared.foreign.orders.stop() {
        finished(shared, &job.name, &STOPPED, Ok(Found::default()));
    }
}

impl Filing {
    /// Goes on for a millisecond or two; answers at the end.
    fn step(&mut self) -> Option<()> {
        let filed = self.work.as_mut()?.step()?;
        // It must let go of everything before the next one begins.
        self.work = None;
        let took = u64::try_from(self.started.elapsed().as_nanos()).unwrap_or(u64::MAX);
        let mut summary = Summary {
            took_ns: took,
            ..never(End::Done)
        };
        let result = match filed {
            Filed::Done(found, clipboard) => {
                if let Some((name, held)) = clipboard {
                    self.shared
                        .foreign
                        .keep(&self.shared, &self.name.by, name, held);
                }
                Ok(found)
            }
            Filed::Cancelled => {
                summary.end = End::Cancelled;
                Ok(Found::default())
            }
            Filed::Failed(why) => Err(why),
        };
        finished(&self.shared, &self.name, &summary, result);
        Some(())
    }
}

impl Drop for Filing {
    fn drop(&mut self) {
        if self.work.take().is_some() {
            finished(&self.shared, &self.name, &STOPPED, Ok(Found::default()));
        }
    }
}

impl Listener for Report {
    fn progress(&mut self, progress: &Progress, _: usize) {
        let Name { by, id } = &self.name;
        self.shared.foreign.orders.progress(by, *id, progress);
    }

    fn finished(&mut self, summary: &Summary) {
        let mut problem = match &self.problem {
            Problem::None => None,
            Problem::WorldGone(world) => {
                Some(Message::new("common.edit.world-gone").arg(world.clone()))
            }
            Problem::Of(replaying) => replaying.problem(),
        };
        let mut found = Found::default();
        if let Some(copying) = self.copying.take() {
            match copying.end() {
                Ok((copied, name, held)) => {
                    let by = &self.name.by;
                    self.shared.foreign.keep(&self.shared, by, name, held);
                    found = copied;
                }
                Err(why) => problem = problem.or(why),
            }
        }
        self.shared.has_changed(self.whose, summary);
        if let Some(told) = self.told.take() {
            let lines = match &problem {
                Some(problem) => vec![problem.clone().tone(Tone::Error)],
                None => edit::finished(summary, told.outside, told.is_recorded),
            };
            let to = Sender::Player(told.player);
            Server::new(Arc::clone(&self.shared), to, Anywhere).send(lines);
        }
        let result = problem.map_or(Ok(found), Err);
        finished(&self.shared, &self.name, summary, result);
        // Files that nobody uses any more.
        self.shared.saving.ask();
    }
}
