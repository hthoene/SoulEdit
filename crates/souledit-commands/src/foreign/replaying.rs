//! An undo or redo that a plugin has ordered: always one edit of its own history, whichever.

use std::collections::HashSet;
use std::sync::{Mutex, PoisonError};

use souledit_core::history::{Direction, EditInfo, History, HistoryError, Replay, Storage, Tables};
use soulkit::message::Message;

use crate::deletion::Records;
use crate::history::unusable;

/// An edit as the history of a plugin or an agent knows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Build {
    /// What it was, with who made it.
    pub info: EditInfo,
    /// Blocks it has changed.
    pub changed: u64,
    /// Whether it did all it should.
    pub is_complete: bool,
    /// Whether it is taken back.
    pub is_undone: bool,
}

/// The latest edits of a history, at most so many, the latest first; with `world` only those there.
/// Touches files.
pub fn builds<S: Storage>(history: &History<S>, world: Option<&str>, most: usize) -> Vec<Build> {
    let entries = history.entries().into_iter().rev();
    let usable = entries.filter(|entry| !entry.is_damaged);
    let known = usable.filter_map(|entry| {
        Some(Build {
            info: history.info(entry.number).ok()?,
            changed: entry.changed,
            is_complete: entry.is_complete,
            is_undone: entry.is_undone,
        })
    });
    let there = known.filter(|build| world.is_none_or(|world| build.info.world == world));
    there.take(most).collect()
}

/// The edit in a world whose turn it is: to take back the latest one, to repeat the one that was
/// taken back last. Touches files.
pub fn latest<S: Storage>(
    history: &History<S>,
    world: &str,
    direction: Direction,
) -> Option<EditInfo> {
    let entries = history.entries();
    let usable = entries.iter().filter(|entry| !entry.is_damaged);
    let fitting = usable.filter(|entry| entry.is_undone == (direction == Direction::Redo));
    let there = |number| {
        let info = history.info(number).ok();
        info.filter(|info| info.world == world)
    };
    let mut numbers = fitting.map(|entry| entry.number);
    match direction {
        Direction::Undo => numbers.rev().find_map(there),
        Direction::Redo => numbers.find_map(there),
    }
}

/// Whether an undo or redo of a player would come to this edit first, by its number.
pub fn is_next<S: Storage>(history: &History<S>, number: u32, direction: Direction) -> bool {
    let entries = history.entries();
    let usable = entries.iter().filter(|entry| !entry.is_damaged);
    let fitting = usable.filter(|entry| entry.is_undone == (direction == Direction::Redo));
    let mut numbers = fitting.map(|entry| entry.number);
    let next = match direction {
        Direction::Undo => numbers.next_back(),
        Direction::Redo => numbers.next(),
    };
    next == Some(number)
}

/// An edit to take back or to repeat.
#[derive(Debug)]
pub struct Replaying {
    edit: u128,
    direction: Direction,
    /// Whether it has to be the next one of its history.
    in_turn: bool,
    problem: Mutex<Option<Message>>,
}

impl Replaying {
    /// The edit with this id.
    pub const fn new(edit: u128, direction: Direction) -> Self {
        Self {
            edit,
            direction,
            in_turn: false,
            problem: Mutex::new(None),
        }
    }

    /// Only if it is still [the next one](is_next) once its turn has come, as with `//undo`.
    #[must_use]
    pub const fn in_turn(mut self) -> Self {
        self.in_turn = true;
        self
    }

    /// The undo or redo, once its turn has come; `None` if the edit is in that state already, or if
    /// there is a [`problem`](Self::problem). `missing` answers why the world with a key
    /// cannot be changed. Touches files.
    pub fn prepare<S: Storage>(
        &self,
        history: Result<History<S>, HistoryError>,
        tables: &Tables,
        deleted: &Records,
        missing: impl FnOnce(&str) -> Option<Message>,
    ) -> Option<Replay> {
        let found = history
            .map_err(|error| unusable(&error))
            .and_then(|history| self.find(&history, tables, deleted, missing));
        found.unwrap_or_else(|problem| {
            *self.problem.lock().unwrap_or_else(PoisonError::into_inner) = Some(problem);
            None
        })
    }

    fn find<S: Storage>(
        &self,
        history: &History<S>,
        tables: &Tables,
        deleted: &Records,
        missing: impl FnOnce(&str) -> Option<Message>,
    ) -> Result<Option<Replay>, Message> {
        let found = history.find(self.edit).map_err(|error| unusable(&error))?;
        let entry = found.ok_or_else(|| Message::new("history.no-such-edit"))?;
        if entry.is_undone == (self.direction == Direction::Undo) {
            return Ok(None);
        }
        if self.in_turn && !is_next(history, entry.number, self.direction) {
            return Err(Message::new("history.not-the-next"));
        }
        // From `replay_one` on the edit counts as begun, so the world has to be there before.
        let mut gone = HashSet::new();
        if let Ok(info) = history.info(entry.number) {
            if let Some(why) = missing(&info.world) {
                return Err(why);
            }
            let known = deleted.gone(&info.world, info.time_ms);
            gone = known.map_err(|error| unusable(&error.into()))?;
        }
        let replay = history.replay_one(entry.number, self.direction, tables, gone);
        replay.map_err(|error| unusable(&error))
    }

    /// Why nothing could be done.
    pub fn problem(&self) -> Option<Message> {
        let problem = self.problem.lock().unwrap_or_else(PoisonError::into_inner);
        problem.clone()
    }
}
