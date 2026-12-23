//! An undo or redo of several edits: each is an edit of its own, all together have one answer.

use std::sync::{Mutex, MutexGuard, PoisonError};

use souledit_core::engine::{End, Failure, Summary};
use souledit_core::history::{Direction, History, HistoryError, LeftOut, Replay, Storage, Tables};
use souledit_core::mask::Mask;

use crate::common::message::{Message, Tone};
use crate::edit::{grouped, not_loaded, result, seconds};

/// The steps of a `//undo` or `//redo`. For each of them [`prepare`](Self::prepare) is called at
/// most once and [`finished`](Self::finished) exactly once, in any order.
#[derive(Debug)]
pub struct Steps {
    direction: Direction,
    state: Mutex<State>,
}

/// The world of an edit is not there.
#[derive(Clone, Copy, Debug)]
pub struct NotLoaded;

#[derive(Debug)]
struct State {
    /// Steps that are not over.
    open: u32,
    /// Whether the edit of a step was started and is not over.
    is_running: bool,
    /// Edits taken back or repeated.
    done: u32,
    /// All steps together. Its end is the first one that was none as planned.
    sum: Summary,
    left_out: Vec<LeftOut>,
    /// Why a step could not start.
    problem: Option<Message>,
    /// There were fewer edits than asked for.
    is_exhausted: bool,
}

impl Steps {
    /// So many edits to take back or to repeat.
    pub const fn new(direction: Direction, times: u32) -> Self {
        Self {
            direction,
            state: Mutex::new(State {
                open: times,
                is_running: false,
                done: 0,
                sum: Summary {
                    end: End::Done,
                    changed: 0,
                    not_loaded: 0,
                    took_ns: 0,
                },
                left_out: Vec::new(),
                problem: None,
                is_exhausted: false,
            }),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The edit of the next step; `None` if there is nothing more to do, or a step before has
    /// failed. `allowed` says what may be changed in a world. Touches files.
    pub fn prepare<S: Storage>(
        &self,
        history: Result<History<S>, HistoryError>,
        tables: &Tables,
        allowed: impl FnOnce(&str) -> Result<Option<Box<dyn Mask>>, NotLoaded>,
    ) -> Option<Replay<S>> {
        {
            let state = self.state();
            if state.is_exhausted || state.problem.is_some() || state.sum.end != End::Done {
                return None;
            }
        }
        let next = history
            .map_err(|error| unusable(&error))
            .and_then(|history| self.next(&history, tables, allowed));
        let mut state = self.state();
        match next {
            Ok(Some(replay)) => {
                state.left_out.push(replay.left_out.clone());
                state.is_running = true;
                return Some(replay);
            }
            Ok(None) => state.is_exhausted = true,
            Err(problem) => state.problem = Some(problem),
        }
        None
    }

    fn next<S: Storage>(
        &self,
        history: &History<S>,
        tables: &Tables,
        allowed: impl FnOnce(&str) -> Result<Option<Box<dyn Mask>>, NotLoaded>,
    ) -> Result<Option<Replay<S>>, Message> {
        let Some(entry) = history.next(self.direction) else {
            return Ok(None);
        };
        // From `replay` on the edit counts as begun, so the world has to be there before.
        let allowed = match history.info(entry.number) {
            Ok(info) => allowed(&info.world)
                .map_err(|NotLoaded| Message::new("history.world-gone").arg(info.world))?,
            // `replay` finds out what is wrong and notes it.
            Err(_) => None,
        };
        history
            .replay(self.direction, tables, allowed)
            .map_err(|error| unusable(&error))
    }

    /// A step is over, also one that had nothing to do. Answers what to tell after the last one.
    pub fn finished(&self, summary: &Summary) -> Option<Vec<Message>> {
        let mut state = self.state();
        state.open = state.open.saturating_sub(1);
        state.sum.changed += summary.changed;
        state.sum.not_loaded += summary.not_loaded;
        state.sum.took_ns += summary.took_ns;
        if summary.end != End::Done {
            if state.sum.end == End::Done {
                state.sum.end = summary.end.clone();
            }
        } else if std::mem::take(&mut state.is_running) {
            state.done += 1;
        }
        (state.open == 0).then(|| self.tell(&state))
    }

    fn tell(&self, state: &State) -> Vec<Message> {
        let (done, cancelled, fewer, nothing) = match self.direction {
            Direction::Undo => (
                "history.undo.done",
                "history.undo.cancelled",
                "history.undo.fewer",
                "history.undo.nothing",
            ),
            Direction::Redo => (
                "history.redo.done",
                "history.redo.cancelled",
                "history.redo.fewer",
                "history.redo.nothing",
            ),
        };
        let sum = &state.sum;
        let changed = grouped(sum.changed);
        let mut lines = Vec::new();
        if state.done > 0 {
            let done = Message::new(done).arg(state.done).arg(changed.clone());
            lines.push(done.arg(seconds(sum.took_ns)));
        }
        match &sum.end {
            End::Done => {}
            End::Cancelled if sum.took_ns == 0 => {}
            End::Cancelled => lines.push(Message::new(cancelled).arg(changed)),
            _ => lines.extend(result(sum)),
        }
        if let Some(problem) = &state.problem {
            lines.push(problem.clone().tone(Tone::Error));
        } else if state.is_exhausted && sum.end == End::Done {
            let missing = if state.done > 0 { fewer } else { nothing };
            lines.push(Message::new(missing));
        }
        lines.extend(not_loaded(sum.not_loaded));
        let left_out: u64 = state.left_out.iter().map(LeftOut::count).sum();
        if left_out > 0 {
            let what = Message::new("history.left-out").arg(grouped(left_out));
            lines.push(what.tone(Tone::Error));
        }
        lines
    }
}

fn unusable(error: &HistoryError) -> Message {
    match error {
        HistoryError::Io(error) => Message::new("history.unusable").arg(error.to_string()),
        HistoryError::Damaged => Message::new("history.damaged"),
        HistoryError::OtherFormat => Message::new("history.other-format"),
        HistoryError::UnknownName(name) => Message::new("history.unknown-name").arg(name.as_str()),
    }
}

/// What is told when a history was to be deleted.
pub fn cleared(end: &End) -> Vec<Message> {
    match end {
        End::Done => vec![Message::new("history.clearhistory.done")],
        End::Failed(Failure::Record(error)) => {
            let what = Message::new("history.unusable").arg(error.to_string());
            vec![what.tone(Tone::Error)]
        }
        // `//cancel` and the end of the server say so themselves.
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use souledit_core::engine::RecordError;

    use crate::testing::english;

    use super::*;

    fn texts(lines: &[Message]) -> Vec<String> {
        lines.iter().map(english).collect()
    }

    /// What is told when the steps end like this. All that are done had an edit.
    fn told(ends: &[(End, u64)]) -> Vec<String> {
        let steps = Steps::new(Direction::Undo, u32::try_from(ends.len()).unwrap());
        let mut answers = Vec::new();
        for (end, took_ns) in ends {
            steps.state().is_running |= *end == End::Done;
            answers.push(steps.finished(&Summary {
                end: end.clone(),
                changed: 0,
                not_loaded: 0,
                took_ns: *took_ns,
            }));
        }
        let last = answers.pop().unwrap().unwrap();
        assert!(answers.iter().all(Option::is_none));
        texts(&last)
    }

    #[test]
    fn whatever_ends_the_steps_is_told_once() {
        // `//cancel` drops the waiting steps before the running one ends.
        let cancelled = told(&[(End::Done, 5), (End::Cancelled, 0), (End::Cancelled, 5)]);
        assert!(cancelled[0].starts_with("Edits undone: 1."));
        assert!(cancelled[1].starts_with("Cancelled."));
        assert_eq!(told(&[(End::Cancelled, 0)]), [""; 0]);
        assert_eq!(told(&[(End::Stopped, 5)]).len(), 1);
        let failed = End::Failed(Failure::Record(RecordError::DiskFull));
        assert!(told(&[(failed.clone(), 5)])[0].contains("disk"));

        assert_eq!(texts(&cleared(&End::Done)), ["The history is deleted."]);
        assert!(texts(&cleared(&failed))[0].contains("disk"));
        assert_eq!(cleared(&End::Cancelled), []);
    }
}
