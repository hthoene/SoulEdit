//! Who gives the orders.

use std::sync::Arc;

use crate::session::Sender;

/// What stands between the id of a plugin and the name of an agent. No id of a plugin has it.
const OF: char = '/';

/// Another plugin, or an agent it acts for, who has orders, clipboards and a history of its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plugin {
    id: Arc<str>,
    uuid: u128,
}

impl Plugin {
    /// The plugin with this id, as the server names it.
    pub fn new(id: &str) -> Self {
        Self {
            id: id.into(),
            uuid: uuid_of(id),
        }
    }

    /// The agent with this name, for whom the plugin with this id calls.
    pub fn agent(plugin: &str, name: &str) -> Self {
        Self::new(&format!("{plugin}{OF}{name}"))
    }

    /// Whether it is an agent.
    pub fn is_agent(&self) -> bool {
        self.id.contains(OF)
    }

    /// Whether it is an agent of the plugin with this id.
    pub fn is_agent_of(&self, plugin: &str) -> bool {
        let rest = self.id.strip_prefix(plugin);
        rest.is_some_and(|rest| rest.starts_with(OF))
    }

    /// Its id.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Its id, to be kept.
    pub(super) const fn shared_id(&self) -> &Arc<str> {
        &self.id
    }

    /// The number its history lies under. No player has it: theirs are of version 4, without a
    /// check of accounts of version 3, and those of other editions of the game of version 0. This
    /// is version 8, which is free for everybody's own use.
    pub const fn uuid(&self) -> u128 {
        self.uuid
    }

    /// Whose session holds its history. It has nothing else in there and need not be loaded.
    pub const fn sender(&self) -> Sender {
        Sender::Player(self.uuid)
    }
}

/// The same for each start of the server and each version of `SoulEdit`: files are found by it.
/// The hash is FNV-1a with 128 bits.
fn uuid_of(id: &str) -> u128 {
    const START: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
    const PRIME: u128 = 0x0000_0000_0100_0000_0000_0000_0000_013b;
    let hash = id.bytes().fold(START, |hash, byte| {
        (hash ^ u128::from(byte)).wrapping_mul(PRIME)
    });
    let version = hash & !(0xf << 76) | 8 << 76;
    version & !(0b11 << 62) | 0b10 << 62
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use crate::session::uuid;

    use super::*;

    #[test]
    fn plugins_have_numbers_that_stay_and_that_no_player_has() {
        // Files on disk are named like this.
        assert_eq!(
            uuid(uuid_of("my-arena")),
            "030a70c1-bc65-8b11-80af-9497de7d2d35"
        );
        let ids = (0..5_000).map(|n| format!("plugin-{n}"));
        let numbers: HashSet<_> = ids.map(|id| uuid_of(&id)).collect();
        assert_eq!(numbers.len(), 5_000);
        let agent = Plugin::agent("arena", "Bob");
        assert!(agent.is_agent() && agent.is_agent_of("arena") && !agent.is_agent_of("are"));
        assert!(!Plugin::new("arena").is_agent() && agent != Plugin::agent("arena", "Eve"));
        for number in numbers {
            let text = uuid(number);
            assert_eq!(&text[14..15], "8", "{text}");
            assert!("89ab".contains(&text[19..20]), "{text}");
        }
    }
}
