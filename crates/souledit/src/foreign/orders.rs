//! The orders of other plugins on their way through the engine. When each of them begins,
//! `souledit_commands::foreign::Orders` decides.

use std::sync::Arc;

use souledit_api as api;
use souledit_commands::edit;
use souledit_commands::foreign::{
    ForeignEdit, Keeper, Keeping, Kind, Order, Plugin, Replaying, Touched,
};
use souledit_commands::session::{Sender, Slot};
use souledit_core::engine::{Allowed, End, Progress, RecordError, SessionId, Summary};
use souledit_core::history::Direction;
use souledit_world::{Handle, Listener, Protection, Start, Work};
use soulkit::message::{Message, Tone};
use soulkit_api::{Fault, Taken};
use soulkit_server::sdk::Uuid;
use soulkit_server::worlds;

use super::{around, words};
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
    handle: Handle,
    what: What,
}

#[derive(Debug)]
enum What {
    Edit(Box<ForeignEdit>),
    /// An undo or redo, and the session with the history.
    Replay(Arc<Replaying>, Arc<Slot>),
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
    let (id, player, keeper) = (request.id, request.player, request.keeper());
    let edit = around(shared, by, |around| around.edit(by, request))?;
    let order = Order {
        id,
        kind: Kind::Set,
        player,
        keeper,
        touched: Some(Touched::by(&edit.edit.world, &edit.edit.operation)),
    };
    enter(shared, by, order, What::Edit(Box::new(edit)))
}

/// Takes the order of an undo or redo.
pub fn replay(
    shared: &Arc<Shared>,
    by: &Plugin,
    again: &api::Again,
    direction: Direction,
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
        player: None,
        keeper: Keeper::Plugin,
        touched: None,
    };
    let replaying = Replaying::new(again.edit.to_u128(), direction);
    let slot = shared.state.sessions.join(by.sender());
    enter(shared, by, order, What::Replay(Arc::new(replaying), slot))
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
    let (id, handle) = (order.id, Handle::new());
    let job = Job {
        name: Name { by: by.clone(), id },
        handle: handle.clone(),
        what,
    };
    let at = (shared.foreign.gate.most_open_orders(), shared.now_ms());
    let submit = |session, job| submit(shared, session, job);
    let entered = shared
        .foreign
        .orders
        .enter(by, order, (job, handle), at, &submit);
    let entered = entered.map_err(|refused| words::fault(&shared.texts, &refused))?;
    Ok(words::taken(&shared.texts, by, entered))
}

/// Hands an order whose turn has come on to the engine.
fn submit(shared: &Arc<Shared>, session: SessionId, job: Job) {
    let Some(running) = shared.running.get() else {
        return;
    };
    let Job { name, handle, what } = job;
    let whose = name.by.sender();
    let mut report = Report {
        shared: Arc::clone(shared),
        name,
        whose,
        problem: Problem::None,
        told: None,
    };
    let work = match what {
        What::Edit(edit) => work(shared, *edit, &mut report),
        What::Replay(replaying, slot) => {
            report.problem = Problem::Of(Arc::clone(&replaying));
            let shared = Arc::clone(shared);
            Work::Prepare(Box::new(move || {
                let deleted = &shared.state.deleted;
                let replayed = shared.replayed(&slot, |history, names, is_loaded| {
                    replaying.prepare(history, names, deleted, is_loaded)
                });
                Ok(replayed.map(|(start, _)| start))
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

/// What the engine gets for an edit.
fn work(shared: &Arc<Shared>, foreign: ForeignEdit, report: &mut Report) -> Work {
    let ForeignEdit {
        edit,
        keeping,
        protected_for,
        told,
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
        allowed: protection.map(|protection| Box::new(protection) as Box<dyn Allowed>),
        breaker: None,
        recorder: None,
    };
    let Some(keeping) = keeping else {
        return Work::Ready(start);
    };
    if keeping.is_open() {
        return match recorded(shared, start, keeping) {
            Ok(start) => Work::Ready(start),
            Err(problem) => Work::Prepare(Box::new(move || Err(problem))),
        };
    }
    let shared = Arc::clone(shared);
    Work::Prepare(Box::new(move || {
        recorded(&shared, start, keeping).map(Some)
    }))
}

/// The edit with who records it. Touches files unless the history is open.
fn recorded(shared: &Shared, start: Start, keeping: Keeping) -> Result<Start, RecordError> {
    let Some(running) = shared.running.get() else {
        return Ok(start);
    };
    let recorder = keeping.recorder(&shared.state.sessions, running.names())?;
    Ok(Start {
        recorder: Some(recorder),
        ..start
    })
}

/// An order is over, also one that never began: lets those begin that have waited for it, and tells
/// the plugin. Never with a lock held.
pub fn finished(shared: &Arc<Shared>, name: &Name, summary: &Summary, problem: Option<Message>) {
    let Name { by, id } = name;
    let submit = |session, job| submit(shared, session, job);
    let (orders, now) = (&shared.foreign.orders, shared.now_ms());
    if let Some(ended) = orders.finished(by, *id, (summary, problem), now, &submit) {
        shared
            .foreign
            .done
            .add(words::done(&shared.texts, by, ended));
    }
}

/// Ends the orders that have not begun and lets none begin any more. Before the edits are stopped.
pub fn stop(shared: &Arc<Shared>) {
    for job in shared.foreign.orders.stop() {
        finished(shared, &job.name, &STOPPED, None);
    }
}

impl Listener for Report {
    fn progress(&mut self, progress: &Progress, _: usize) {
        let Name { by, id } = &self.name;
        self.shared.foreign.orders.progress(by, *id, progress);
    }

    fn finished(&mut self, summary: &Summary) {
        let problem = match &self.problem {
            Problem::None => None,
            Problem::WorldGone(world) => {
                Some(Message::new("common.edit.world-gone").arg(world.clone()))
            }
            Problem::Of(replaying) => replaying.problem(),
        };
        self.shared.has_changed(self.whose, summary);
        if let Some(told) = self.told.take() {
            let lines = match &problem {
                Some(problem) => vec![problem.clone().tone(Tone::Error)],
                None => edit::finished(summary, told.outside, told.is_recorded),
            };
            let to = Sender::Player(told.player);
            Server::new(Arc::clone(&self.shared), to, Anywhere).send(lines);
        }
        finished(&self.shared, &self.name, summary, problem);
        // Files that nobody uses any more.
        self.shared.saving.ask();
    }
}
