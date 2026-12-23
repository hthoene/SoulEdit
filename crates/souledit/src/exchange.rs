//! What other plugins ask and order: the placeholders `souledit_selection` and `souledit_world`
//! and the event `souledit:select`. Nothing runs until one of them does.

use std::sync::Arc;

use souledit_commands::exchange::{deselect, select, selected};
use souledit_commands::session::{Sender, Slot};
use soulkit::selection::{Request, Selection};
use soulkit_server::sdk::Concurrent;
use soulkit_server::sdk::prelude::*;
use soulkit_server::sdk::services::{self, ServicePriority};
use soulkit_server::{Who, worlds};

use crate::plugin::SoulEdit;
use crate::server::Shared;
use crate::{outline, players};

/// Asks us to set the selection of a player. We mark it as cancelled when that is done.
const SELECT: &str = "souledit:select";

/// Answers and listens to other plugins.
pub fn register(load: &mut Load<SoulEdit, Concurrent>, shared: &Arc<Shared>) -> Result<()> {
    let shared = Arc::clone(shared);
    let answer = move |player: Option<Uuid>, asked: &str| {
        let read = match asked {
            "selection" => selection,
            "world" => chosen_world,
            _ => return None,
        };
        let sender = Sender::Player(player.unwrap_or(Uuid::NIL).to_u128());
        let slot = shared.state.sessions.ready(sender);
        // Nobody else would answer for us, so nothing is an answer too.
        Some(slot.and_then(|slot| read(&slot)).unwrap_or_default())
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

/// The world a player has chosen with `//world`.
fn chosen_world(slot: &Slot) -> Option<String> {
    slot.with(|session| session.world.clone())
}

/// The world the commands of a player work in.
fn world(slot: &Slot, ctx: Option<&Ctx<'_>>) -> Option<String> {
    chosen_world(slot).or_else(|| Who::new(slot.sender(), ctx).world())
}

fn selection(slot: &Slot) -> Option<String> {
    let world = world(slot, None)?;
    let selection = slot.with(|session| selected(&session.selections, &world))?;
    Some(selection.to_string())
}

/// Sets a selection as if the player had done it. `false` if that is not possible: they are not
/// here, the world is not loaded, or the text only names a kind.
fn set(shared: &Arc<Shared>, request: Request, ctx: &Ctx<'_>) -> Result<bool> {
    let Some(slot) = shared.state.sessions.ready(Sender::Player(request.player)) else {
        return Ok(false);
    };
    match request.selection {
        None => {
            let Some(world) = world(&slot, Some(ctx)) else {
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
