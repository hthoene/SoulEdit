//! Gives builders what `souledit.preset.builder` brings. The server checks the permission of each
//! command itself, so they have to be granted, as one list for each player.
//!
//! The server answers from grants before it asks the permission plugin. So only what nobody has set
//! is granted, and asking again leaves out our own grant: it would hide a later denial.

use std::collections::{BTreeSet, HashMap};
use std::convert::Infallible;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use souledit_commands::permissions::{BUILDER, builder, missing};
use soulkit_server::sdk::abi::commands::permission_flag::WITHOUT_OWN_GRANTS;
use soulkit_server::sdk::prelude::*;
use soulkit_server::sdk::raw::commands::revoke;
use soulkit_server::sdk::slots::Permission;
use soulkit_server::sdk::{Concurrent, ErrorCode, grant_many, warn};
use soulkit_server::{Soon, Wait, trouble};

use crate::plugin::SoulEdit;
use crate::server::Shared;

/// A tick, so that all changes of one are looked at once.
const TICK: Duration = Duration::from_millis(50);

/// Who has been given the permissions, and who is to be looked at.
#[derive(Debug)]
pub struct Builders {
    players: Mutex<Players>,
    /// In the background: each grant makes the server put together a tree of all commands.
    looking: Soon,
}

#[derive(Debug, Default)]
struct Players {
    waiting: BTreeSet<u128>,
    given: HashMap<u128, Given>,
}

/// What a player has been given last.
#[derive(Debug)]
struct Given {
    /// `None` while it is being made, and once it is taken back.
    grant: Option<u64>,
    /// In alphabetical order, as the server names them too.
    nodes: Vec<&'static str>,
}

impl Builders {
    pub fn new(shared: Weak<Shared>) -> Self {
        let wait = Wait {
            quiet: TICK,
            most: TICK,
        };
        let look = move || {
            let more = shared.upgrade().is_some_and(|shared| next(&shared));
            Ok::<_, Infallible>(more)
        };
        Self {
            players: Mutex::default(),
            looking: Soon::pieces("The permissions of builders", wait, look),
        }
    }

    fn players(&self) -> MutexGuard<'_, Players> {
        self.players.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Looks soon at what a player may do.
    pub fn look(&self, player: Uuid) {
        self.players().waiting.insert(player.to_u128());
        self.looking.ask();
    }

    /// The same for everybody, after the settings have changed.
    pub fn look_at_all(&self) {
        for player in Player::online().unwrap_or_default() {
            self.look(player.uuid());
        }
    }

    /// A player has left, and their grant has ended with that.
    pub fn leave(&self, player: Uuid) {
        let mut players = self.players();
        players.waiting.remove(&player.to_u128());
        players.given.remove(&player.to_u128());
    }

    /// Whether a change of these permissions can change what a player has to be given. Our own
    /// grants are changes too: looking again after them would never end.
    fn concerns(&self, player: Uuid, nodes: &[&str]) -> bool {
        // Without names any may have changed.
        if nodes.is_empty() || nodes.contains(&BUILDER) {
            return true;
        }
        let ours = |node: &&str| builder().binary_search(node).is_ok();
        let players = self.players();
        let given = players.given.get(&player.to_u128());
        nodes.iter().any(ours) && given.is_none_or(|given| given.nodes != nodes)
    }

    fn take_back(&self, player: Uuid) -> Result<()> {
        let mut players = self.players();
        let given = players.given.get_mut(&player.to_u128());
        let grant = given.and_then(|given| given.grant.take());
        drop(players);
        end(grant)
    }

    /// Gives a player exactly these permissions. They keep what they have at every moment.
    fn give(&self, player: Uuid, nodes: &[&'static str]) -> Result<()> {
        if nodes.is_empty() {
            return self.take_back(player);
        }
        let id = player.to_u128();
        let mut players = self.players();
        if let Some(given) = players.given.get(&id)
            && given.grant.is_some()
            && given.nodes == nodes
        {
            return Ok(());
        }
        // Remembered first: the event of the new grant comes before its number.
        let given = Given {
            grant: None,
            nodes: nodes.to_vec(),
        };
        let old = players.given.insert(id, given).and_then(|old| old.grant);
        drop(players);
        let granted = grant_many(player, nodes, true, 0);
        if let Ok(grant) = granted
            && let Some(given) = self.players().given.get_mut(&id)
        {
            given.grant = Some(grant);
        }
        end(old)?;
        match granted {
            // They have left.
            Err(error) if error.code() != ErrorCode::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    /// The server takes back all grants of a plugin that is switched off.
    pub fn stop(&self) {
        self.players().waiting.clear();
        self.looking.finish();
        *self.players() = Players::default();
    }
}

fn end(grant: Option<u64>) -> Result<()> {
    match grant.map(revoke) {
        // It has ended already, as when the player has left.
        Some(Err(error)) if error.code() != ErrorCode::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Follows whose permissions change.
pub fn register(load: &mut Load<SoulEdit, Concurrent>) -> Result<()> {
    // Permission plugins can have other answers in each world. What the last one allowed must not
    // hold in the new one even for a tick.
    load.on::<event::PlayerChangeWorld>()
        .handle(|plugin, _, change| {
            let builders = &plugin.shared.builders;
            let taken = builders.take_back(change.player());
            builders.look(change.player());
            taken
        })?;
    load.on::<event::PermissionsChanged>()
        .handle(|plugin, _, change| {
            let builders = &plugin.shared.builders;
            if builders.concerns(change.player(), &change.nodes()) {
                builders.look(change.player());
            }
            Ok(())
        })?;
    Ok(())
}

/// Looks at the next player; whether more are waiting.
fn next(shared: &Arc<Shared>) -> bool {
    let Some(player) = shared.builders.players().waiting.pop_first() else {
        return false;
    };
    if let Err(error) = look(shared, Uuid::from_u128(player)) {
        trouble::note("giving a builder permissions", &error);
        warn!("The permissions of {BUILDER} cannot be given to a player: {error}");
    }
    !shared.builders.players().waiting.is_empty()
}

fn look(shared: &Shared, uuid: Uuid) -> Result<()> {
    let player = Player::new(uuid);
    let nodes = missing(&shared.state.settings().permissions, |node| {
        let states = player.permission_states(&[node], WITHOUT_OWN_GRANTS)?;
        Ok(match states.first() {
            Some(Permission::Allow) => Some(true),
            Some(Permission::Deny) => Some(false),
            Some(Permission::Undefined) | None => None,
            // Whether somebody has denied it is not known.
            Some(_) => return Err(Error::new(ErrorCode::Unclear, "nobody can tell")),
        })
    });
    match nodes {
        Ok(nodes) => shared.builders.give(uuid, &nodes),
        // Without an answer nothing of ours may hide a denial.
        Err(error) => shared.builders.take_back(uuid).and(Err(error)),
    }
}
