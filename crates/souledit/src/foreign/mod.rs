//! What other plugins can do with `SoulEdit`: the functions that `souledit-api` describes. Nothing
//! runs until one of them is called.

mod orders;
mod words;

use std::sync::Arc;

use souledit_api as api;
use souledit_commands::State;
use souledit_commands::foreign::{Around, Cancelled, Plugin, Refused, TextKind};
use souledit_commands::limits::UNLIMITED;
use souledit_core::history::Direction;
use souledit_world::Handle;
use soulkit_api::Fault;
use soulkit_server::api::{Gate, Tell, offer};
use soulkit_server::sdk::Concurrent;
use soulkit_server::sdk::prelude::*;

use crate::players;
use crate::plugin::SoulEdit;
use crate::server::{Anywhere, Server, Shared, random, unix_ms};
use orders::{Job, finished};

pub use orders::stop;

/// What we keep for other plugins.
#[derive(Debug)]
pub struct Interface {
    gate: Gate,
    orders: souledit_commands::foreign::Orders<Job, Handle>,
    /// Tells the ends of the orders.
    done: Tell<api::Done>,
}

impl Interface {
    pub fn new(state: &Arc<State>) -> Self {
        let state = Arc::clone(state);
        Self {
            gate: Gate::new(move || state.settings(), |settings| &settings.api),
            orders: souledit_commands::foreign::Orders::default(),
            done: Tell::new(api::DONE),
        }
    }

    /// The id of the plugin whose edits are those of the player with this UUID, as nobody is.
    pub fn plugin(&self, uuid: u128) -> Option<String> {
        self.orders.plugin(uuid).map(|id| id.to_string())
    }

    /// Tells the ends that have not been told. In `disable`, after the edits.
    pub fn tell_all(&self, ctx: &Ctx<'_>) {
        self.done.finish(ctx);
    }
}

/// Offers the functions and follows plugins that go away.
pub fn register(load: &mut Load<SoulEdit, Concurrent>, interface: &Interface) -> Result<()> {
    offer(load, "souledit", api::VERSION, &interface.gate)
        .function(&api::CHECK, |plugin, _, call, text| {
            check(&plugin.shared, &Plugin::new(call.caller()), &text)
        })
        .function(&api::START, |plugin, _, call, edit| {
            orders::edit(&plugin.shared, &Plugin::new(call.caller()), edit)
        })
        .function(&api::UNDO, |plugin, _, call, again| {
            let (by, direction) = (Plugin::new(call.caller()), Direction::Undo);
            orders::replay(&plugin.shared, &by, &again, direction)
        })
        .function(&api::REDO, |plugin, _, call, again| {
            let (by, direction) = (Plugin::new(call.caller()), Direction::Redo);
            orders::replay(&plugin.shared, &by, &again, direction)
        })
        .function(&api::GET, |plugin, _, call, which| {
            progress(&plugin.shared, &Plugin::new(call.caller()), which.id)
        })
        .function(&api::CANCEL, |plugin, _, call, which| {
            cancel(&plugin.shared, &Plugin::new(call.caller()), which.id)
        })
        .register()?;
    load.on::<event::PluginDisable>()
        .handle(|plugin, _, gone| {
            // Its orders go on, and its history opens again with the next one.
            let sender = Plugin::new(gone.plugin()).sender();
            plugin.shared.state.sessions.quit(sender);
            players::save(&plugin.shared);
            Ok(())
        })?;
    Ok(())
}

/// Reads something in what a plugin asks for, with what that goes by.
fn around<T>(
    shared: &Arc<Shared>,
    by: &Plugin,
    read: impl FnOnce(&Around<'_>) -> Result<T, Refused>,
) -> Result<T, Fault> {
    let running = shared.running.get().ok_or_else(words::not_ready)?;
    let most = shared.state.settings().api.max_changed_blocks;
    let around = Around {
        host: &Server::new(Arc::clone(shared), by.sender(), Anywhere),
        state: &shared.state,
        tables: &running.tables(),
        max_changed: u64::try_from(most).unwrap_or(UNLIMITED),
        time_ms: unix_ms(),
        seed: random(),
    };
    read(&around).map_err(|refused| words::fault(&shared.texts, &refused))
}

fn check(shared: &Arc<Shared>, by: &Plugin, text: &api::Text) -> Result<(), Fault> {
    let kind = match text.kind {
        api::TextKind::Mask => TextKind::Mask,
        _ => TextKind::Pattern,
    };
    around(shared, by, |around| around.check(kind, &text.text))
}

fn progress(shared: &Shared, by: &Plugin, id: Uuid) -> Result<api::Progress, Fault> {
    let orders = &shared.foreign.orders;
    let status = orders.status(by, id.to_u128(), shared.now_ms());
    let status = status.ok_or_else(|| soulkit_api::Refused::not_found("order"))?;
    Ok(words::progress(&shared.texts, by, status))
}

fn cancel(shared: &Arc<Shared>, by: &Plugin, id: Uuid) -> Result<api::Progress, Fault> {
    match shared.foreign.orders.cancel(by, id.to_u128()) {
        Some(Cancelled::Waiting(job)) => finished(shared, &job.name, &orders::CANCELLED, None),
        Some(Cancelled::HandedOn(session, handle)) => {
            if let Some(running) = shared.running.get() {
                running.edits.cancel_one(session, &handle);
            }
        }
        Some(Cancelled::Over(_)) | None => {}
    }
    progress(shared, by, id)
}
