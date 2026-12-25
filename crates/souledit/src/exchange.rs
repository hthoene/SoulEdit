//! What other plugins ask and order: the placeholders `souledit_…` and the event
//! `souledit:select`. Nothing runs until one of them does.

use std::sync::Arc;

use souledit_commands::exchange::{deselect, select};
use souledit_commands::placeholder::{self, Asked};
use souledit_commands::session::{Selections, Sender, Slot};
use soulkit::selection::{Request, Selection};
use soulkit_server::sdk::Concurrent;
use soulkit_server::sdk::prelude::*;
use soulkit_server::sdk::services::{self, ServicePriority};
use soulkit_server::{Who, worlds};

use crate::plugin::SoulEdit;
use crate::server::{Anywhere, Server, Shared};
use crate::{cui, outline, players};

/// Asks us to set the selection of a player. We mark it as cancelled when that is done.
const SELECT: &str = "souledit:select";

/// Answers and listens to other plugins.
pub fn register(load: &mut Load<SoulEdit, Concurrent>, shared: &Arc<Shared>) -> Result<()> {
    let ours = Arc::clone(shared);
    let answer = move |player: Option<Uuid>, name: &str| {
        let sender = Sender::Player(player.unwrap_or(Uuid::NIL).to_u128());
        let later = |job: Box<dyn FnOnce() + Send>| {
            if let Some(running) = ours.running.get() {
                let mut job = Some(job);
                running
                    .edits
                    .work_through(move || job.take().map(|job| job()), drop);
            }
        };
        let slot = ours.state.sessions.ready(sender);
        let asked = Asked {
            host: &Server::new(Arc::clone(&ours), sender, Anywhere),
            state: &ours.state,
            slot: slot.as_ref(),
            later: &later,
        };
        placeholder::read(name, &asked)
    };
    services::register_placeholders("souledit", ServicePriority::Normal, answer)?;
    load.on_custom(SELECT)?.handle(|plugin, ctx, event| {
        let request = std::str::from_utf8(event.data()).ok();
        let Some(request) = request.and_then(|text| text.parse().ok()) else {
            return Ok(());
        };
        if set(&plugin.shared, request, event.source(), ctx)? {
            event.cancel();
        }
        Ok(())
    })?;
    Ok(())
}

/// The world the commands of a player work in.
pub fn world(slot: &Slot, ctx: &Ctx<'_>) -> Option<String> {
    let chosen = slot.with(|session| session.world.clone());
    chosen.or_else(|| Who::new(slot.sender(), Some(ctx)).world())
}

/// Sets a selection as if the player had done it. `false` if that is not possible: they are not
/// here, the world is not loaded, or the text only names a kind. `by` is the plugin that wants it.
fn set(shared: &Arc<Shared>, request: Request, by: &str, ctx: &Ctx<'_>) -> Result<bool> {
    let Some(slot) = shared.state.sessions.ready(Sender::Player(request.player)) else {
        return Ok(false);
    };
    match request.selection {
        None => {
            let Some(world) = world(&slot, ctx) else {
                return Ok(false);
            };
            change(shared, &slot, by, |all| deselect(all, &world))?;
        }
        Some(Selection::Area { world, area }) => {
            let Some(world) = worlds::find(&world).and_then(worlds::name) else {
                return Ok(false);
            };
            change(shared, &slot, by, |all| select(all, &world.id, area))?;
        }
        Some(Selection::Other(_)) => return Ok(false),
    }
    Ok(true)
}

/// Changes the selections of a player for the plugin `by`, as if they had done it.
pub fn change(
    shared: &Arc<Shared>,
    slot: &Arc<Slot>,
    by: &str,
    change: impl FnOnce(&mut Selections),
) -> Result<()> {
    slot.change(|session| change(&mut session.selections));
    outline::follow(shared, slot)?;
    changed(shared, slot, Some(by))?;
    players::save_later(shared, slot);
    Ok(())
}

/// Tells the player's mod and other plugins what is selected now. To be called after each change; if
/// nothing has changed, nothing is told.
pub fn changed(shared: &Arc<Shared>, slot: &Slot, by: Option<&str>) -> Result<()> {
    shared.foreign.selections.tell(slot, by);
    cui::tell(shared, slot.sender())
}
