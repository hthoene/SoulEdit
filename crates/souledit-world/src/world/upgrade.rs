//! What the content of older versions of the game is now, as the server knows it.

use souledit_core::common::state::{DataVersion, StateId};
use souledit_core::upgrade::{RecordKind, Refused, Upgrade};
use soulkit_server::sdk::{DataVersion as Version, ErrorCode, GeneratorType, upgrade_chunk};
use soulkit_server::target::by_target;

use crate::Edits;

/// Asks the server, with the workers of the edits, or without help on the thread that loads.
#[derive(Clone, Debug)]
pub struct Upgrader(pub Option<Edits>);

impl Upgrade for Upgrader {
    fn state(&self, from: DataVersion, text: &str) -> Option<StateId> {
        // What is no state at all is as unknown as a block that is gone.
        let state = Version(from.0).block_state(text).ok()??;
        StateId::new(state.0)
    }

    fn biome(&self, from: DataVersion, name: &str) -> Option<String> {
        Version(from.0).biome(name).ok()
    }

    fn record(&self, kind: RecordKind, from: DataVersion, nbt: &[u8]) -> Option<Vec<u8>> {
        let from = Version(from.0);
        let upgraded = match kind {
            RecordKind::BlockEntity => from.block_entity(nbt),
            RecordKind::Entity => from.entity(nbt),
        };
        upgraded.ok()
    }

    fn chunk(&self, _: DataVersion, dimension: &str, nbt: &[u8]) -> Result<Vec<u8>, Refused> {
        // The generator changes neither blocks nor biomes: of one that makes terrain the server would
        // only prepare the chunk for more of it below.
        let upgraded = upgrade_chunk(dimension, GeneratorType::Flat, nbt);
        upgraded.map_err(|error| match error.code() {
            ErrorCode::Limit => Refused::TooLarge,
            // Only the sandbox denies it.
            ErrorCode::Denied => Refused::Denied,
            _ => Refused::Other(error.to_string()),
        })
    }

    fn helpers(&self) -> usize {
        // One worker asks for help, and one is always free for what is urgent.
        let workers = self.0.as_ref().map_or(0, Edits::workers);
        workers.saturating_sub(2)
    }

    fn help(&self, mut job: Box<dyn FnMut() -> bool + Send>) {
        if let Some(edits) = &self.0 {
            edits.work_through(move || (!job()).then_some(()), drop);
        }
    }

    fn rest(&self) {
        // In the sandbox nobody else works meanwhile.
        if by_target(true, false) {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
}
