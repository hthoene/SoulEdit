//! An undo or redo that a plugin has ordered: always one edit of its own history, whichever.

use std::collections::HashSet;
use std::sync::{Mutex, PoisonError};

use souledit_core::history::{Direction, History, HistoryError, Replay, Storage, Tables};
use soulkit::message::Message;

use crate::deletion::Records;
use crate::history::unusable;

/// An edit to take back or to repeat.
#[derive(Debug)]
pub struct Replaying {
    edit: u128,
    direction: Direction,
    problem: Mutex<Option<Message>>,
}

impl Replaying {
    /// The edit with this id.
    pub const fn new(edit: u128, direction: Direction) -> Self {
        Self {
            edit,
            direction,
            problem: Mutex::new(None),
        }
    }

    /// The undo or redo, once its turn has come; `None` if the edit is in that state already, or if
    /// there is a [`problem`](Self::problem). `is_loaded` tells whether a world is there. Touches
    /// files.
    pub fn prepare<S: Storage>(
        &self,
        history: Result<History<S>, HistoryError>,
        tables: &Tables,
        deleted: &Records,
        is_loaded: impl FnOnce(&str) -> bool,
    ) -> Option<Replay> {
        let found = history
            .map_err(|error| unusable(&error))
            .and_then(|history| self.find(&history, tables, deleted, is_loaded));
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
        is_loaded: impl FnOnce(&str) -> bool,
    ) -> Result<Option<Replay>, Message> {
        let found = history.find(self.edit).map_err(|error| unusable(&error))?;
        let entry = found.ok_or_else(|| Message::new("history.no-such-edit"))?;
        if entry.is_undone == (self.direction == Direction::Undo) {
            return Ok(None);
        }
        // From `replay_one` on the edit counts as begun, so the world has to be there before.
        let mut gone = HashSet::new();
        if let Ok(info) = history.info(entry.number) {
            if !is_loaded(&info.world) {
                return Err(Message::new("history.world-gone").arg(info.world));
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
