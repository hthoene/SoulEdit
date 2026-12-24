//! What other plugins ask and order: the placeholders `souledit_…` and the event
//! `souledit:select`. Nothing runs until one of them does.

use std::sync::Arc;

use souledit_commands::Task;
use souledit_commands::exchange::{deselect, select};
use souledit_commands::placeholder::{self, Asked};
use souledit_commands::session::{Sender, Slot};
use soulkit::message::Message;
use soulkit::selection::{Request, Selection};
use soulkit_server::sdk::Concurrent;
use soulkit_server::sdk::prelude::*;
use soulkit_server::sdk::services::{self, ServicePriority};
use soulkit_server::{Who, worlds};

use crate::plugin::SoulEdit;
use crate::server::{Anywhere, Server, Shared};
use crate::{outline, players};

/// Asks us to set the selection of a player. We mark it as cancelled when that is done.
const SELECT: &str = "souledit:select";

/// Answers and listens to other plugins.
pub fn register(load: &mut Load<SoulEdit, Concurrent>, shared: &Arc<Shared>) -> Result<()> {
    let ours = Arc::clone(shared);
    let answer = move |player: Option<Uuid>, name: &str| {
        let sender = Sender::Player(player.unwrap_or(Uuid::NIL).to_u128());
        let later = |job: Box<dyn FnOnce() + Send>| {
            if let Some(running) = ours.running.get() {
                running.edits.work_through(Box::new(Once(Some(job))), drop);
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
        if set(&plugin.shared, request, ctx)? {
            event.cancel();
        }
        Ok(())
    })?;
    Ok(())
}

/// A task that is done in one go.
struct Once(Option<Box<dyn FnOnce() + Send>>);

impl Task for Once {
    fn step(&mut self) -> Option<Vec<Message>> {
        if let Some(job) = self.0.take() {
            job();
        }
        Some(Vec::new())
    }
}

/// The world the commands of a player work in.
fn world(slot: &Slot, ctx: &Ctx<'_>) -> Option<String> {
    let chosen = slot.with(|session| session.world.clone());
    chosen.or_else(|| Who::new(slot.sender(), Some(ctx)).world())
}

/// Sets a selection as if the player had done it. `false` if that is not possible: they are not
/// here, the world is not loaded, or the text only names a kind.
fn set(shared: &Arc<Shared>, request: Request, ctx: &Ctx<'_>) -> Result<bool> {
    let Some(slot) = shared.state.sessions.ready(Sender::Player(request.player)) else {
        return Ok(false);
    };
    match request.selection {
        None => {
            let Some(world) = world(&slot, ctx) else {
                return Ok(false);
            };
            slot.change(|session| deselect(&mut session.selections, &world));
        }
        Some(Selection::Area { world, area }) => {
            let Some(world) = worlds::find(&world).and_then(worlds::name) else {
                return Ok(false);
            };
            slot.change(|session| select(&mut session.selections, &world.id, area));
        }
        Some(Selection::Other(_)) => return Ok(false),
    }
    outline::follow(shared, &slot)?;
    players::save_later(shared, &slot);
    Ok(true)
}
