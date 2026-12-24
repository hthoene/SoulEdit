//! An older version of the game that differs in little.

use crate::common::nbt::{Limits, Tag, read_named, write_named};
use crate::common::state::{DataVersion, StateId, StateTable};
use crate::upgrade::{RecordKind, Upgrade};

const LIMITS: Limits = Limits::of_bytes(1 << 24);

/// Upgrades by renaming: `grass_path` was the name of dirt, `hot_desert` that of the desert. Data
/// gets a `From` with its old version; data with `Broken` is refused.
#[derive(Debug)]
pub struct Renaming {
    states: StateTable,
    /// How many threads help.
    pub helpers: usize,
}

impl Renaming {
    /// To the states of [`states`](super::states).
    pub fn new(helpers: usize) -> Self {
        Self {
            states: super::states(),
            helpers,
        }
    }
}

impl Upgrade for Renaming {
    fn state(&self, _: DataVersion, text: &str) -> Option<StateId> {
        let text = text.strip_prefix("minecraft:").unwrap_or(text);
        let text = if text == "grass_path" { "dirt" } else { text };
        self.states.parse(text).ok()
    }

    fn biome(&self, _: DataVersion, name: &str) -> Option<String> {
        Some(name.replace("hot_desert", "desert"))
    }

    fn record(&self, _: RecordKind, from: DataVersion, nbt: &[u8]) -> Option<Vec<u8>> {
        let (_, mut data) = read_named(nbt, LIMITS).ok()?;
        if data.get("Broken").is_some() || data.get("id").is_none() {
            return None;
        }
        data.insert("From", Tag::Int(from.0));
        let mut out = Vec::new();
        write_named("", &data, &mut out).ok()?;
        Some(out)
    }

    fn helpers(&self) -> usize {
        self.helpers
    }

    fn help(&self, mut job: Box<dyn FnMut() -> bool + Send>) {
        std::thread::spawn(move || while job() {});
    }

    fn rest(&self) {
        std::thread::yield_now();
    }
}
