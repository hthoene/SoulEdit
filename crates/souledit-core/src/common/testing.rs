//! Input for tests and benchmarks: repeatable random numbers and block states.

use std::num::NonZero;
use std::sync::{Mutex, PoisonError};
use std::thread::{self, available_parallelism};

pub use soulkit::testing::Rng;

use super::state::{Fact, StateInfo};

/// Runs `check` for each of the independent `cases`, side by side on all processors, and gives the
/// results in their order. Panics if one of them does.
pub fn side_by_side<T: Send, R: Send>(
    cases: impl IntoIterator<Item = T, IntoIter: Send>,
    check: impl Fn(T) -> R + Sync,
) -> Vec<R> {
    let cases = Mutex::new(cases.into_iter().enumerate());
    let next = || cases.lock().unwrap_or_else(PoisonError::into_inner).next();
    let results = Mutex::new(Vec::new());
    thread::scope(|scope| {
        for _ in 0..available_parallelism().map_or(1, NonZero::get) {
            scope.spawn(|| {
                while let Some((at, case)) = next() {
                    let result = check(case);
                    let mut results = results.lock().unwrap_or_else(PoisonError::into_inner);
                    results.push((at, result));
                }
            });
        }
    });
    let mut results = results.into_inner().unwrap_or_else(PoisonError::into_inner);
    results.sort_unstable_by_key(|&(at, _)| at);
    results.into_iter().map(|(_, result)| result).collect()
}

/// Every combination of `properties` as the states of a block, the last property changing first.
pub fn block_states(name: &str, facts: &[Fact], properties: &[(&str, &[&str])]) -> Vec<StateInfo> {
    let mut lists = vec![String::new()];
    for (key, values) in properties {
        lists = lists
            .iter()
            .flat_map(|list| {
                let comma = if list.is_empty() { "" } else { "," };
                values
                    .iter()
                    .map(move |value| format!("{list}{comma}{key}={value}"))
            })
            .collect();
    }
    let info = |list: String| StateInfo {
        text: if list.is_empty() {
            name.to_owned()
        } else {
            format!("{name}[{list}]")
        },
        facts: facts.to_vec(),
        map_color: 0,
        light: 0,
    };
    lists.into_iter().map(info).collect()
}
