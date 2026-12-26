//! Sessions come and go with their players. Their files are read and written in the background.

use std::io;
use std::sync::Arc;
use std::time::SystemTime;

use souledit_commands::session::{Sender, Session, Slot};
use soulkit_server::sdk::prelude::*;
use soulkit_server::sdk::{Concurrent, event, scheduler, warn};
use soulkit_server::trouble;

use crate::foreign;
use crate::plugin::SoulEdit;
use crate::purse::{self, Returns};
use crate::server::Shared;
use crate::{cui, outline, preview};

/// Follows players who come and leave.
pub fn register(load: &mut Load<SoulEdit, Concurrent>) -> Result<()> {
    load.on::<event::PlayerJoin>()
        .handle(|plugin, _, join| come(&plugin.shared, join.player()))?;
    load.on::<event::PlayerLeave>().handle(|plugin, _, leave| {
        let sender = Sender::Player(leave.player().to_u128());
        plugin.shared.state.sessions.quit(sender);
        plugin.shared.builders.leave(leave.player());
        foreign::left(&plugin.shared, leave.player());
        plugin.shared.returns.forget(leave.player());
        save(&plugin.shared);
        Ok(())
    })?;
    load.on::<event::PlayerRespawn>()
        .handle(|plugin, _, respawn| {
            purse::look_after(&plugin.shared, respawn.player());
            Ok(())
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
    shared.builders.look(player);
    let slot = shared.state.sessions.join(Sender::Player(player.to_u128()));
    let all = Arc::clone(shared);
    if slot.is_ready() {
        let owed = Arc::clone(&slot);
        in_background(shared, move |_| Returns::hand_out(&all, &owed))?;
        preview::follow(shared, &slot)?;
        return outline::follow(shared, &slot);
    }
    in_background(shared, move |shared| {
        let loaded = shared.state.load_session(&slot, SystemTime::now());
        if let Err(error) = outline::follow(&all, &slot) {
            trouble::note("showing an outline", &error);
            warn!("The outline of a selection cannot be shown: {error}");
        }
        if let Err(error) = cui::tell(&all, slot.sender()) {
            warn!("The client mod for outlines cannot be told: {error}");
        }
        if let Err(error) = preview::follow(&all, &slot) {
            trouble::note("showing a preview", &error);
            warn!("The preview of a brush cannot be shown: {error}");
        }
        if expects_edits(&slot) {
            open_history(shared, &slot);
        }
        loaded?;
        Returns::hand_out(&all, &slot)
    })
}

/// Opens the history of a player with a brush or tool in the background, so that the first click does not
/// have to wait for it.
pub fn expect_clicks(shared: &Arc<Shared>, slot: &Arc<Slot>) -> Result<()> {
    if slot.history().is_some() || !expects_edits(slot) {
        return Ok(());
    }
    let slot = Arc::clone(slot);
    in_background(shared, move |shared| {
        open_history(shared, &slot);
        Ok(())
    })
}

fn expects_edits(slot: &Slot) -> bool {
    slot.with(Session::expects_clicks)
}

fn open_history(shared: &Shared, slot: &Slot) {
    // What goes wrong here goes wrong again with the first edit, which tells the player.
    let _ = shared.state.sessions.history(slot);
}

/// Saves what has changed, in the background and piece by piece.
pub fn save(shared: &Arc<Shared>) {
    if let Some(running) = shared.running.get() {
        let saving = Arc::clone(shared);
        let step = move || save_step(&saving).then_some(());
        running.edits.work_through(step, drop);
    }
}

/// Goes on with it; `true` once all is saved.
pub fn save_step(shared: &Shared) -> bool {
    shared
        .state
        .save(SystemTime::now())
        .unwrap_or_else(|error| {
            trouble::note("saving a session file", &error);
            warn!("A session file could not be written: {error}");
            false
        })
}

/// Saves a session a little later if it has changed.
pub fn save_later(shared: &Shared, slot: &Slot) {
    if shared.state.is_unsaved(slot) {
        shared.saving.ask();
    }
}

fn in_background(
    shared: &Arc<Shared>,
    work: impl FnOnce(&Shared) -> io::Result<()> + Send + 'static,
) -> Result<()> {
    let shared = Arc::clone(shared);
    scheduler::run_async(move || {
        if let Err(error) = work(&shared) {
            trouble::note("reading or saving a session file", &error);
            warn!("A session file could not be read or written: {error}");
        }
    })?;
    Ok(())
}
