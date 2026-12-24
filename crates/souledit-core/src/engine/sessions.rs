//! The order of the edits of each session, over all worlds.

use std::collections::{HashMap, VecDeque};

use super::SessionId;

/// Lets one edit per session run at a time. A session is known here only while it has edits.
#[derive(Debug)]
pub struct Sessions<T> {
    /// What waits behind the running edit.
    waiting: HashMap<SessionId, VecDeque<T>>,
}

impl<T> Default for Sessions<T> {
    fn default() -> Self {
        Self {
            waiting: HashMap::new(),
        }
    }
}

impl<T> Sessions<T> {
    /// Takes an edit and gives it back if it may start now. Then [`next`](Self::next) has to
    /// follow when it is over.
    pub fn enter(&mut self, session: SessionId, edit: T) -> Option<T> {
        if let Some(waiting) = self.waiting.get_mut(&session) {
            waiting.push_back(edit);
            return None;
        }
        self.waiting.insert(session, VecDeque::new());
        Some(edit)
    }

    /// The running edit is over: answers the one that starts now.
    pub fn next(&mut self, session: SessionId) -> Option<T> {
        let next = self.waiting.get_mut(&session)?.pop_front();
        if next.is_none() {
            self.waiting.remove(&session);
        }
        next
    }

    /// Whether an edit of the session runs.
    pub fn is_running(&self, session: SessionId) -> bool {
        self.waiting.contains_key(&session)
    }

    /// How many edits wait behind the running one.
    pub fn waiting(&self, session: SessionId) -> usize {
        self.waiting.get(&session).map_or(0, VecDeque::len)
    }

    /// The edits of all sessions that wait behind a running one.
    pub fn all_waiting(&self) -> impl Iterator<Item = &T> {
        self.waiting.values().flatten()
    }

    /// Takes the waiting edits out; the running one stays.
    pub fn drop_waiting(&mut self, session: SessionId) -> impl Iterator<Item = T> {
        let waiting = self.waiting.get_mut(&session);
        waiting.map(std::mem::take).unwrap_or_default().into_iter()
    }

    /// Takes the first waiting edit out that `is_it` answers `true` for; all others keep their
    /// places.
    pub fn take_waiting(&mut self, session: SessionId, is_it: impl Fn(&T) -> bool) -> Option<T> {
        let waiting = self.waiting.get_mut(&session)?;
        waiting.remove(waiting.iter().position(is_it)?)
    }

    /// Every session with a running edit.
    pub fn all(&self) -> Vec<SessionId> {
        self.waiting.keys().copied().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_runs_one_edit_after_another_and_others_do_not_wait() {
        let (one, two) = (SessionId(1), SessionId(2));
        let mut sessions = Sessions::default();
        assert_eq!(sessions.enter(one, "set"), Some("set"));
        assert_eq!(sessions.enter(one, "undo"), None);
        assert_eq!(sessions.enter(two, "set"), Some("set"));
        assert_eq!(sessions.next(one), Some("undo"));
        assert_eq!(sessions.next(one), None);
        assert_eq!(sessions.all(), [two]);
        assert_eq!(sessions.enter(one, "redo"), Some("redo"));
    }

    #[test]
    fn one_waiting_edit_is_taken_out_and_the_others_keep_their_order() {
        let one = SessionId(1);
        let mut sessions = Sessions::default();
        for edit in 1..=4 {
            sessions.enter(one, edit);
        }
        assert_eq!(sessions.take_waiting(one, |&edit| edit == 3), Some(3));
        // The first one runs.
        assert_eq!(sessions.take_waiting(one, |&edit| edit == 1), None);
        assert_eq!(sessions.take_waiting(SessionId(2), |_| true), None);
        assert_eq!([sessions.next(one), sessions.next(one)], [Some(2), Some(4)]);
        assert_eq!(sessions.next(one), None);
    }

    #[test]
    fn dropped_edits_never_start() {
        let one = SessionId(1);
        let mut sessions = Sessions::default();
        sessions.enter(one, 1);
        sessions.enter(one, 2);
        sessions.enter(one, 3);
        assert_eq!(sessions.waiting(one), 2);
        assert_eq!(sessions.drop_waiting(one).collect::<Vec<_>>(), [2, 3]);
        assert_eq!(sessions.next(one), None);
    }
}
