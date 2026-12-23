//! Input for tests and benchmarks: repeatable random numbers and block states.

use super::state::{Fact, StateInfo};

/// A small generator of random numbers (`SplitMix64`): the same seed gives the same numbers.
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    /// A generator that starts from `seed`.
    pub const fn new(seed: u64) -> Self {
        Self(seed)
    }

    /// The next number.
    pub const fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut n = self.0;
        n = (n ^ n >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        n = (n ^ n >> 27).wrapping_mul(0x94d0_49bb_1331_11eb);
        n ^ n >> 31
    }

    /// A number below `end`, 0 for an `end` of 0.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "the product's top half is below `end`"
    )]
    pub const fn below(&mut self, end: u32) -> u32 {
        (((self.next_u64() >> 32) * end as u64) >> 32) as u32
    }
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
    };
    lists.into_iter().map(info).collect()
}
