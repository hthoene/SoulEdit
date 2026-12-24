//! The names of players who need not be in the game.

use souledit_commands::PlayerNames;
use soulkit_server::sdk::OfflinePlayer;
use soulkit_server::who;

/// Asks the server for those it has seen, and nobody else.
#[derive(Clone, Copy, Debug)]
pub struct Names;

impl PlayerNames for Names {
    fn name(&self, id: u128) -> Option<String> {
        who::name(id)
    }

    fn id(&self, name: &str) -> Option<u128> {
        let (player, _) = OfflinePlayer::find(name).ok()?;
        Some(player.uuid.to_u128())
    }
}
