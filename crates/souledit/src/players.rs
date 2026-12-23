//! Sessions come and go with their players. Their files are read and written in the background.

use std::io;
use std::sync::Arc;
use std::time::SystemTime;

use souledit_commands::session::{Sender, Slot};
use soulshale_plugin::prelude::*;
use soulshale_plugin::{Concurrent, Owner, event, scheduler, warn};

use crate::outline;
use crate::plugin::SoulEdit;
use crate::server::Shared;

/// Ticks between a change of a session and its saving, so that many changes make one file.
const SAVE_DELAY_TICKS: u64 = 100;

/// Follows players who come and leave.
pub fn register(load: &mut Load<SoulEdit, Concurrent>) -> Result<()> {
    load.on::<event::PlayerJoin>()
        .handle(|plugin, _, join| come(&plugin.shared, join.player()))?;
    load.on::<event::PlayerLeave>().handle(|plugin, _, leave| {
        let sender = Sender::Player(leave.player().to_u128());
        plugin.shared.state.sessions.quit(sender);
        in_background(&plugin.shared, move |shared| {
            shared.state.sessions.leave(sender, SystemTime::now())
        })
    })?;
    Ok(())
}

/// Starts the sessions of the console and of the players who are there already.
pub fn start(shared: &Arc<Shared>) -> Result<()> {
    in_background(shared, |shared| shared.state.start(SystemTime::now()))?;
    for player in Player::online()? {
        come(shared, player.uuid())?;
    }
    Ok(())
}

fn come(shared: &Arc<Shared>, player: Uuid) -> Result<()> {
    let slot = shared.state.sessions.join(Sender::Player(player.to_u128()));
    if slot.is_ready() {
        return outline::follow(shared, &slot);
    }
    let all = Arc::clone(shared);
    in_background(shared, move |shared| {
        let loaded = shared.state.load_session(&slot, SystemTime::now());
        if let Err(error) = outline::follow(&all, &slot) {
            warn!("The outline of a selection cannot be shown: {error}");
        }
        if has_brushes(&slot) {
            open_history(shared, &slot);
        }
        loaded
    })
}

/// Opens the history of a player with a brush in the background, so that the first click does not
/// have to wait for it.
pub fn expect_clicks(shared: &Arc<Shared>, slot: &Arc<Slot>) -> Result<()> {
    if slot.history().is_some() || !has_brushes(slot) {
        return Ok(());
    }
    let slot = Arc::clone(slot);
    in_background(shared, move |shared| {
        open_history(shared, &slot);
        Ok(())
    })
}

fn has_brushes(slot: &Slot) -> bool {
    slot.with(|session| !session.bindings.is_empty())
}

fn open_history(shared: &Shared, slot: &Slot) {
    // What goes wrong here goes wrong again with the first edit, which tells the player.
    let _ = shared.state.sessions.history(slot);
}

/// Saves a session a little later if it has changed and nobody else does so already.
pub fn save_later(shared: &Arc<Shared>, slot: Arc<Slot>) -> Result<()> {
    if !slot.plan_saving() {
        return Ok(());
    }
    let shared = Arc::clone(shared);
    scheduler::run_on(Owner::Global, SAVE_DELAY_TICKS, move |_| {
        in_background(&shared, move |shared| shared.state.sessions.save(&slot))
    })?;
    Ok(())
}

fn in_background(
    shared: &Arc<Shared>,
    work: impl FnOnce(&Shared) -> io::Result<()> + Send + 'static,
) -> Result<()> {
    let shared = Arc::clone(shared);
    scheduler::run_async(move || {
        if let Err(error) = work(&shared) {
            warn!("A session file could not be read or written: {error}");
        }
    })?;
    Ok(())
}
