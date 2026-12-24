//! Tells the client mod WorldEdit CUI what a player has selected, over its plugin channel. A client
//! without the mod is sent nothing, and nothing runs for it.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use souledit_commands::outline::{greeting, told};
use souledit_commands::session::Sender;
use soulkit_server::sdk::prelude::*;
use soulkit_server::sdk::{Concurrent, scheduler};
use soulkit_server::worlds;

use crate::plugin::SoulEdit;
use crate::server::Shared;

/// The channel of the mod.
const CHANNEL: &str = "worldedit:cui";
/// On this one a client names the channels its mods listen to, separated by zeros.
const REGISTER: &str = "minecraft:register";

/// A client that greets more often is not answered: each answer is the whole selection.
const GREETING_PAUSE: Duration = Duration::from_secs(1);

/// The players whose client has the mod.
#[derive(Debug, Default)]
pub struct Mods(Mutex<HashMap<u128, Arc<Mutex<Client>>>>);

/// One client with the mod.
#[derive(Debug)]
struct Client {
    /// The version of the protocol it has greeted with.
    version: u32,
    greeted: Instant,
    shown: Option<Shown>,
}

/// What a client was told last: the world and the version of the selections.
type Shown = ((u32, u32), u64);

impl Mods {
    fn all(&self) -> MutexGuard<'_, HashMap<u128, Arc<Mutex<Client>>>> {
        lock(&self.0)
    }

    /// Whether a player's client has the mod.
    fn has(&self, player: u128) -> bool {
        self.all().contains_key(&player)
    }

    /// Notes a greeting. `false` if the last one was only just answered.
    fn greet(&self, player: u128, version: u32) -> bool {
        let now = Instant::now();
        let mut all = self.all();
        let Some(client) = all.get(&player) else {
            let client = Client {
                version,
                greeted: now,
                shown: None,
            };
            all.insert(player, Arc::new(Mutex::new(client)));
            return true;
        };
        let client = Arc::clone(client);
        drop(all);
        let mut client = lock(&client);
        if client.version == version && now.duration_since(client.greeted) < GREETING_PAUSE {
            return false;
        }
        *client = Client {
            version,
            greeted: now,
            shown: None,
        };
        true
    }
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Listens to the mod.
pub fn register(load: &mut Load<SoulEdit, Concurrent>) -> Result<()> {
    load.channel(CHANNEL)?;
    load.channel(REGISTER)?;
    load.on::<event::PlayerPluginMessage>()
        .handle(|plugin, _, message| {
            let (shared, player) = (&plugin.shared, message.player());
            match message.channel() {
                CHANNEL => {
                    let version = greeting(message.data());
                    if version.is_some_and(|version| shared.mods.greet(player.to_u128(), version)) {
                        tell(shared, Sender::Player(player.to_u128()))?;
                    }
                }
                REGISTER if is_on(shared) && names_ours(message.data()) => announce(player)?,
                _ => {}
            }
            Ok(())
        })?;
    load.on::<event::PlayerChangeWorld>()
        .handle(|plugin, _, event| {
            tell(&plugin.shared, Sender::Player(event.player().to_u128()))
        })?;
    load.on::<event::PlayerLeave>().handle(|plugin, _, leave| {
        plugin.shared.mods.all().remove(&leave.player().to_u128());
        Ok(())
    })?;
    Ok(())
}

fn is_on(shared: &Shared) -> bool {
    shared.state.settings().outline.client_mod
}

fn names_ours(channels: &[u8]) -> bool {
    let mut names = channels.split(|&byte| byte == 0);
    names.any(|name| name == CHANNEL.as_bytes())
}

/// Lets a client know that we listen. Some mods say nothing before that.
fn announce(player: Uuid) -> Result<()> {
    Player::new(player).announce_channels(&[CHANNEL])
}

/// Sends a player's mod the selection anew, or asks for the mod if it has never greeted. Whether it
/// has.
pub fn greet(shared: &Arc<Shared>, whose: Sender) -> Result<bool> {
    let Sender::Player(player) = whose else {
        return Ok(false);
    };
    let client = shared.mods.all().get(&player).cloned();
    let Some(client) = client else {
        announce(Uuid::from_u128(player))?;
        return Ok(false);
    };
    lock(&client).shown = None;
    tell(shared, whose)?;
    Ok(true)
}

/// Tells a player's mod, if there is one, what is selected now. To be called after each change; if
/// nothing has changed, nothing is sent.
pub fn tell(shared: &Arc<Shared>, whose: Sender) -> Result<()> {
    let Sender::Player(player) = whose else {
        return Ok(());
    };
    if !shared.mods.has(player) || !is_on(shared) {
        return Ok(());
    }
    let shared = Arc::clone(shared);
    // The blocks of some shapes take a while to count.
    scheduler::run_async(move || {
        // Fails only when the player has left.
        let _ = tell_now(&shared, player);
    })?;
    Ok(())
}

fn tell_now(shared: &Shared, id: u128) -> Result<()> {
    let client = shared.mods.all().get(&id).cloned();
    // One that is not ready is told as soon as its file is read.
    let slot = shared.state.sessions.ready(Sender::Player(id));
    let (Some(client), Some(slot)) = (client, slot) else {
        return Ok(());
    };
    // Held until all is sent, so that two changes do not get mixed up. The later one sees the newest
    // selection.
    let mut client = lock(&client);
    let player = Player::new(Uuid::from_u128(id));
    let world = player.position()?.world;
    let shown = |version| Some(((world.index, world.generation), version));
    if client.shown == shown(slot.with(|session| session.selections.version())) {
        return Ok(());
    }
    let Some(name) = worlds::name(World(world)) else {
        return Ok(());
    };
    let (selection, version) = slot.with(|session| {
        let selections = &session.selections;
        (selections.get(&name.id).cloned(), selections.version())
    });
    for line in told(selection.as_ref(), client.version) {
        player.plugin_message(CHANNEL, line.as_bytes())?;
    }
    client.shown = shown(version);
    Ok(())
}
