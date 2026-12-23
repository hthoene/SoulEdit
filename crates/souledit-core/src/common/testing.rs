//! Input for tests and benchmarks: repeatable random numbers and block states.

pub use soulkit::testing::Rng;

use super::state::{Fact, StateInfo};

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
    };
    lists.into_iter().map(info).collect()
}
