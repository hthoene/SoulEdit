//! The orders of other plugins: when each of them begins and what has become of it.
//!
//! A plugin gives orders faster than they can be carried out, and expects the same world as if each
//! had waited for the one before. The engine keeps the order of edits that meet in a chunk, but only
//! of those it knows. So an order is handed on when no earlier one of the same plugin could still
//! come behind it. Players and the console have nothing to do with this.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use souledit_core::common::pos::BlockBox;
use souledit_core::engine::{End, Lack, Progress, SessionId, Summary};
use souledit_core::op::Operation;
use soulkit::message::Message;

use super::{Found, Keeper, Plugin, Refused};
use crate::edit::why;

/// Edits of a plugin without a history that run side by side.
const SIDE_BY_SIDE: usize = 8;
/// Orders of a plugin that are remembered when they are over, and for how long.
const MOST_ENDED: usize = 1_024;
const REMEMBERED_MS: u64 = 60 * 60 * 1_000;
/// What the numbers of our sessions begin with. The rest is counted. No UUID in use looks like
/// this: its variant is one that is reserved. Neither do the console and command blocks.
const SESSIONS: u128 = 0x736f_756c_6564_8974_c000_0000_0000_0000;

/// What an order is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// An edit with the step `set`.
    Set,
    /// One with the step `paste`.
    Paste,
    /// One with the step `blocks`.
    Blocks,
    /// Copies a part of a world into a clipboard.
    Copy,
    /// Loads a clipboard.
    Load,
    /// Saves one.
    Save,
    /// Takes an edit back.
    Undo,
    /// Repeats one.
    Redo,
}

impl Kind {
    /// Whether it is about files and not about a world.
    const fn is_file(self) -> bool {
        matches!(self, Self::Load | Self::Save)
    }
}

/// What has to be known of an order to find its turn.
#[derive(Clone, Debug)]
pub struct Order {
    /// The id the plugin has made up for it.
    pub id: u128,
    /// What it is about.
    pub kind: Kind,
    /// For whom.
    pub player: Option<u128>,
    /// Whose history it goes into. For undo and redo that is the plugin's, or that of the player for
    /// whom an agent asks.
    pub keeper: Keeper,
    /// The chunks it reads or changes; `None` if they are not known before its turn.
    /// Loading and saving wait for nothing but each other.
    pub touched: Option<Touched>,
}

/// The chunks that an edit reads or changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Touched {
    /// The id of the world.
    world: String,
    /// The lowest and the highest chunk along x and z.
    chunks: [[i32; 2]; 2],
}

impl Touched {
    /// Those of an operation in a world.
    pub fn by(world: &str, operation: &Operation) -> Self {
        let reach = operation.reach();
        let near = operation.bounds().grown(reach.blocks);
        let all: BlockBox = reach.area.map_or(near, |area| near.union(&area));
        let chunks = [all.min(), all.max()].map(|at| {
            let chunk = at.section().chunk();
            [chunk.x, chunk.z]
        });
        let world = world.to_owned();
        Self { world, chunks }
    }

    fn meets(&self, other: &Self) -> bool {
        let [[min, max], [other_min, other_max]] = [self.chunks, other.chunks];
        let is_near = |axis: usize| min[axis] <= other_max[axis] && other_min[axis] <= max[axis];
        self.world == other.world && is_near(0) && is_near(1)
    }
}

/// What is known about an order.
#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    /// It has not begun.
    Waiting,
    /// It has.
    Running {
        /// Blocks changed so far.
        changed: u64,
        /// Chunks done.
        done: u64,
        /// Chunks it covers; 0 as long as that is not known.
        chunks: u64,
    },
    /// It is over.
    Ended(Ended),
}

/// What has become of an order, as the event tells it.
#[derive(Clone, Debug, PartialEq)]
pub struct Ended {
    /// Its id.
    pub id: u128,
    /// What it was about.
    pub kind: Kind,
    /// For whom it was.
    pub player: Option<u128>,
    /// How it ended.
    pub end: Ending,
    /// Blocks it has changed.
    pub changed: u64,
    /// Entities it has added or removed.
    pub entities: u64,
    /// Blocks it has left out because the player may not change them.
    pub left_out: u64,
    /// Items the player lacked for blocks it has left out.
    pub unpaid: u64,
    /// Chunks it has left out because they were not there.
    pub not_loaded: u64,
    /// The time from its beginning.
    pub took_ms: u64,
    /// What it has found.
    pub found: Box<Found>,
}

/// How an order ended.
#[derive(Clone, Debug, PartialEq)]
pub enum Ending {
    /// Complete, or there was nothing to do.
    Done,
    /// Somebody has cancelled it.
    Cancelled,
    /// It has changed as many blocks as it may.
    Limit,
    /// The server or `SoulEdit` has stopped.
    Stopped,
    /// Something went wrong.
    Failed(Message),
}

/// What became of the wish to enter an order.
#[derive(Clone, Debug, PartialEq)]
pub enum Entered {
    /// It is taken.
    Taken {
        /// How many orders of the plugin are before it; 0 if it was handed on at once.
        waits: usize,
    },
    /// There is one with this id already, so nothing has happened.
    Known(Status),
}

/// What is left to do to cancel an order.
#[derive(Debug)]
pub enum Cancelled<T, H> {
    /// It has not been handed on and never will be. [`Orders::finished`] has to follow.
    Waiting(T),
    /// It is among the edits of this session, or on its way there. The others of the session, which
    /// can be that of a player, must go on.
    HandedOn(SessionId, H),
    /// It is over.
    Over(Ended),
}

/// The orders of all plugins. `T` is what it takes to carry one out, `H` names it for the engine, so
/// that it can be cancelled alone.
///
/// Whoever enters or finishes an order passes a function that hands orders on to the engine. It is
/// called without a lock held. For an edit without a history it returns only when the engine has got
/// it. For each order [`finished`](Self::finished) follows exactly once, also from within.
#[derive(Debug)]
pub struct Orders<T, H>(Mutex<All<T, H>>);

#[derive(Debug)]
struct All<T, H> {
    plugins: HashMap<Arc<str>, Known<T, H>>,
    /// How many sessions there were.
    sessions: u64,
    is_stopping: bool,
}

/// The orders of a plugin.
#[derive(Debug)]
struct Known<T, H> {
    /// Those that are not over, in the order they came.
    open: Vec<Open<T, H>>,
    /// The others and when they ended, the oldest first.
    ended: VecDeque<(u64, Ended)>,
}

#[derive(Debug)]
struct Open<T, H> {
    order: Order,
    handle: H,
    stage: Stage<T>,
    progress: Option<Status>,
}

#[derive(Debug)]
enum Stage<T> {
    /// Its turn has not come.
    Waiting(T),
    /// It is on its way to the engine.
    Leaving(SessionId),
    /// The engine has got it, or the queue of the player.
    Gone(SessionId),
}

impl<T, H> Default for Orders<T, H> {
    fn default() -> Self {
        Self(Mutex::new(All {
            plugins: HashMap::new(),
            sessions: 0,
            is_stopping: false,
        }))
    }
}

impl<T, H: Clone> Orders<T, H> {
    /// Of an order that nobody will hand on: a session that never is.
    const NOWHERE: Stage<T> = Stage::Gone(SessionId(0));

    fn all(&self) -> MutexGuard<'_, All<T, H>> {
        // Nothing in here can panic half done.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What is known about an order; `None` if there is none with this id, or it ended long ago.
    pub fn status(&self, plugin: &Plugin, id: u128, now_ms: u64) -> Option<Status> {
        let mut all = self.all();
        let known = all.plugins.get_mut(plugin.id())?;
        known.forget(now_ms);
        known.status(id)
    }

    /// Takes an order, unless there is one with its id already or `most` are open. It is handed on
    /// with `submit` as soon as its turn comes, perhaps at once.
    pub fn enter(
        &self,
        plugin: &Plugin,
        order: Order,
        (work, handle): (T, H),
        (most, now_ms): (usize, u64),
        submit: &dyn Fn(SessionId, T),
    ) -> Result<Entered, Refused> {
        let id = order.id;
        {
            let mut all = self.all();
            if all.is_stopping {
                return Err(Refused::Stopping);
            }
            let known = all.plugins.entry(Arc::clone(plugin.shared_id()));
            let known = known.or_default();
            known.forget(now_ms);
            if let Some(status) = known.status(id) {
                return Ok(Entered::Known(status));
            }
            if known.open.len() >= most {
                return Err(Refused::TooMany(most));
            }
            known.open.push(Open {
                order,
                handle,
                stage: Stage::Waiting(work),
                progress: None,
            });
        }
        self.go_on(plugin, submit);
        let all = self.all();
        let open = all.plugins.get(plugin.id()).map(|known| &*known.open);
        let place = open
            .unwrap_or_default()
            .iter()
            .position(|open| open.order.id == id && matches!(open.stage, Stage::Waiting(_)));
        let waits = place.unwrap_or(0);
        Ok(Entered::Taken { waits })
    }

    /// Notes how far an edit is.
    pub fn progress(&self, plugin: &Plugin, id: u128, progress: &Progress) {
        let mut all = self.all();
        let known = all.plugins.get_mut(plugin.id());
        let open = known.and_then(|known| known.open.iter_mut().find(|open| open.order.id == id));
        if let Some(open) = open {
            open.progress = Some(Status::Running {
                changed: progress.changed,
                done: progress.done,
                chunks: progress.chunks,
            });
        }
    }

    /// An order is over, also one that never began. Answers what to tell, and hands on with `submit`
    /// what has waited for it. `problem` says why it could not begin or has brought about nothing.
    pub fn finished(
        &self,
        plugin: &Plugin,
        id: u128,
        (summary, result): (&Summary, Result<Found, Message>),
        now_ms: u64,
        submit: &dyn Fn(SessionId, T),
    ) -> Option<Ended> {
        let ended = {
            let mut all = self.all();
            let known = all.plugins.get_mut(plugin.id())?;
            let at = known.open.iter().position(|open| open.order.id == id)?;
            let Open { order, .. } = known.open.remove(at);
            let ended = Ended::new(&order, summary, result);
            known.ended.push_back((now_ms, ended.clone()));
            known.forget(now_ms);
            ended
        };
        self.go_on(plugin, submit);
        Some(ended)
    }

    /// Begins to cancel an order; `None` if there is none with this id.
    pub fn cancel(&self, plugin: &Plugin, id: u128) -> Option<Cancelled<T, H>> {
        let mut all = self.all();
        let known = all.plugins.get_mut(plugin.id())?;
        let Some(open) = known.open.iter_mut().find(|open| open.order.id == id) else {
            let mut ended = known.ended.iter();
            let (_, ended) = ended.find(|(_, ended)| ended.id == id)?;
            return Some(Cancelled::Over(ended.clone()));
        };
        if let Stage::Leaving(session) | Stage::Gone(session) = open.stage {
            return Some(Cancelled::HandedOn(session, open.handle.clone()));
        }
        match std::mem::replace(&mut open.stage, Self::NOWHERE) {
            Stage::Waiting(work) => Some(Cancelled::Waiting(work)),
            _ => None,
        }
    }

    /// The id of the plugin with this [number](Plugin::uuid), if it has given orders.
    pub fn plugin(&self, uuid: u128) -> Option<Arc<str>> {
        let all = self.all();
        let mut ids = all.plugins.keys();
        ids.find(|id| Plugin::new(id).uuid() == uuid).cloned()
    }

    /// The agents of a plugin that have given orders.
    pub fn agents_of(&self, plugin: &str) -> Vec<Plugin> {
        let all = self.all();
        let known = all.plugins.keys().map(|id| Plugin::new(id));
        known.filter(|known| known.is_agent_of(plugin)).collect()
    }

    /// Takes no more orders and hands none on. Answers those that have waited, which
    /// [`finished`](Self::finished) has to follow for.
    pub fn stop(&self) -> Vec<T> {
        let mut all = self.all();
        all.is_stopping = true;
        let open = all.plugins.values_mut().flat_map(|known| &mut known.open);
        let work = open.filter_map(|open| {
            if !matches!(open.stage, Stage::Waiting(_)) {
                return None;
            }
            match std::mem::replace(&mut open.stage, Self::NOWHERE) {
                Stage::Waiting(work) => Some(work),
                _ => None,
            }
        });
        work.collect()
    }

    /// Hands on all orders of a plugin whose turn has come.
    fn go_on(&self, plugin: &Plugin, submit: &dyn Fn(SessionId, T)) {
        let mut left = None;
        loop {
            let (id, session, work) = {
                let mut all = self.all();
                let All {
                    plugins, sessions, ..
                } = &mut *all;
                let Some(known) = plugins.get_mut(plugin.id()) else {
                    return;
                };
                if let Some(id) = left.take() {
                    known.arrived(id);
                }
                let Some(next) = known.next(sessions) else {
                    return;
                };
                next
            };
            submit(session, work);
            left = Some(id);
        }
    }
}

impl<T, H> Default for Known<T, H> {
    fn default() -> Self {
        Self {
            open: Vec::new(),
            ended: VecDeque::new(),
        }
    }
}

impl<T, H> Known<T, H> {
    fn status(&self, id: u128) -> Option<Status> {
        if let Some(open) = self.open.iter().find(|open| open.order.id == id) {
            return Some(open.status());
        }
        let (_, ended) = self.ended.iter().find(|(_, ended)| ended.id == id)?;
        Some(Status::Ended(ended.clone()))
    }

    fn forget(&mut self, now_ms: u64) {
        let is_old = |&(at, _): &(u64, Ended)| now_ms.saturating_sub(at) > REMEMBERED_MS;
        while self.ended.len() > MOST_ENDED || self.ended.front().is_some_and(is_old) {
            self.ended.pop_front();
        }
    }

    /// The engine has got an order.
    fn arrived(&mut self, id: u128) {
        let mut open = self.open.iter_mut();
        if let Some(open) = open.find(|open| open.order.id == id)
            && let Stage::Leaving(session) = open.stage
        {
            open.stage = Stage::Gone(session);
        }
    }

    /// The first order that nothing before it holds up, on its way from now on.
    fn next(&mut self, sessions: &mut u64) -> Option<(u128, SessionId, T)> {
        let unkept = self.open.iter().filter(|open| {
            open.order.keeper == Keeper::Nobody
                && !open.order.kind.is_file()
                && !matches!(open.stage, Stage::Waiting(_))
        });
        let is_full = unkept.count() >= SIDE_BY_SIDE;
        let at = (0..self.open.len()).find(|&at| {
            let (before, rest) = self.open.split_at(at);
            let Some(open) = rest.first() else {
                return false;
            };
            matches!(open.stage, Stage::Waiting(_))
                && !(is_full && open.order.keeper == Keeper::Nobody && !open.order.kind.is_file())
                && !before.iter().any(|earlier| earlier.holds_up(&open.order))
        })?;
        let open = self.open.get_mut(at)?;
        let of_player = open.order.player;
        let of_player = of_player.filter(|_| open.order.keeper == Keeper::Player);
        let session = of_player.map_or_else(
            || {
                *sessions += 1;
                SessionId(SESSIONS | u128::from(*sessions))
            },
            SessionId,
        );
        match std::mem::replace(&mut open.stage, Stage::Leaving(session)) {
            Stage::Waiting(work) => Some((open.order.id, session, work)),
            _ => None,
        }
    }
}

impl<T, H> Open<T, H> {
    fn status(&self) -> Status {
        if let Some(progress) = &self.progress {
            return progress.clone();
        }
        // Among the edits of a player only its progress says that it has begun.
        if matches!(self.stage, Stage::Waiting(_)) || self.order.keeper == Keeper::Player {
            return Status::Waiting;
        }
        Status::Running {
            changed: 0,
            done: 0,
            chunks: 0,
        }
    }

    /// Whether a later order has to wait for this one.
    fn holds_up(&self, later: &Order) -> bool {
        // Files are read and written one after the other. A clipboard that an edit names is there
        // already.
        let files = [self.order.kind, later.kind].map(Kind::is_file);
        if files.contains(&true) {
            return files == [true, true];
        }
        let has_arrived = matches!(self.stage, Stage::Gone(_));
        match (self.order.keeper, later.keeper) {
            // One history, one edit at a time.
            (Keeper::Plugin, Keeper::Plugin) => return true,
            // The queue of the player does the rest.
            (Keeper::Player, Keeper::Player) if self.order.player == later.player => {
                return !has_arrived;
            }
            // And here the engine.
            (Keeper::Nobody, _) if has_arrived => return false,
            _ => {}
        }
        match (&self.order.touched, &later.touched) {
            (Some(one), Some(other)) => one.meets(other),
            _ => true,
        }
    }
}

impl Ended {
    fn new(order: &Order, summary: &Summary, result: Result<Found, Message>) -> Self {
        let (problem, found) = match result {
            Ok(found) => (None, found),
            Err(problem) => (Some(problem), Found::default()),
        };
        let end = match (problem, &summary.end) {
            (Some(problem), _) => Ending::Failed(problem),
            (None, End::Done) => Ending::Done,
            (None, End::Cancelled) => Ending::Cancelled,
            (None, End::LimitReached) => Ending::Limit,
            (None, End::Stopped) => Ending::Stopped,
            (None, End::Failed(failure)) => Ending::Failed(why(failure)),
        };
        let count = |is_forbidden: bool| -> u64 {
            let all = summary.unpaid.iter();
            let some = all.filter(|one| (one.why == Lack::Forbidden) == is_forbidden);
            some.map(|one| one.count).sum()
        };
        Self {
            id: order.id,
            kind: order.kind,
            player: order.player,
            end,
            changed: summary.changed,
            entities: summary.entities,
            left_out: summary.left_out + count(true),
            unpaid: count(false),
            not_loaded: summary.not_loaded,
            took_ms: summary.took_ns / 1_000_000,
            found: Box::new(found),
        }
    }
}
