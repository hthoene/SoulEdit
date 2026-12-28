//! What other plugins can do with `SoulEdit`: the functions that `souledit-api` describes. Nothing
//! runs until one of them is called.

mod agents;
mod clipboards;
mod extensions;
mod orders;
mod pages;
mod selections;
mod words;

use std::path::PathBuf;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, Weak};

use souledit_api::{self as api, clipboard};
use souledit_commands::State;
use souledit_commands::foreign::{
    self, Around, Bound, Cancelled, Clipboards, Found, Plugin, Refused, TextKind,
};
use souledit_commands::limits::UNLIMITED;
use souledit_commands::session::Slot;
use souledit_core::history::Direction;
use soulkit_api::Fault;
use soulkit_server::Soon;
use soulkit_server::api::{Gate, Tell, offer};
use soulkit_server::panel::Pages;
use soulkit_server::sdk::Concurrent;
use soulkit_server::sdk::prelude::*;

use crate::players;
use crate::plugin::SoulEdit;
use crate::server::{Anywhere, Server, Shared, is_online, random, unix_ms};
use orders::{Hold, Job, finished};

pub use agents::left;
pub use extensions::Added;
pub use orders::stop;
use selections::Selections;

/// What we keep for other plugins.
#[derive(Debug)]
pub struct Interface {
    gate: Gate,
    orders: souledit_commands::foreign::Orders<Job, Hold>,
    clipboards: Clipboards,
    /// Lets go of clipboards that nobody uses, once a minute as long as there are any.
    sweeping: Soon,
    /// The folder with those of all plugins, if they can be reached.
    plugins: Option<PathBuf>,
    /// The patterns, masks and brushes they add.
    added: Added,
    /// What agents have ordered.
    agents: agents::Works,
    /// Tells the ends of the orders.
    done: Tell<api::Done>,
    /// Tells what players select.
    pub selections: Selections,
    /// The settings, for a panel.
    pages: Pages,
}

impl Interface {
    /// `shared` is what will hold it. The folders of other plugins lie in `plugins`.
    pub fn new(state: &Arc<State>, shared: &Weak<Shared>, plugins: Option<PathBuf>) -> Self {
        let pages = pages::pages(state, shared);
        let state = Arc::clone(state);
        let gate = Gate::new(move || state.settings(), |settings| &settings.api);
        Self {
            clipboards: Clipboards::default(),
            sweeping: clipboards::sweeping(Weak::clone(shared)),
            plugins,
            added: Added::new(&gate, shared),
            gate,
            orders: souledit_commands::foreign::Orders::default(),
            agents: agents::Works::default(),
            done: Tell::new(api::DONE),
            selections: Selections::default(),
            pages,
        }
    }

    /// Says that settings and texts were read again.
    pub fn settings_read(&self) {
        pages::read_again(&self.pages);
    }

    /// The id of the plugin whose edits are those of the player with this UUID, as nobody is.
    pub fn plugin(&self, uuid: u128) -> Option<String> {
        self.orders.plugin(uuid).map(|id| id.to_string())
    }

    /// Asks the plugins that are there what they add. In `enable`.
    pub fn look(&self, ctx: &Ctx<'_>) {
        self.added.extensions().look(ctx);
    }

    /// The same as soon as there is time, after the settings have changed.
    pub fn look_soon(&self) {
        self.added.extensions().look_soon();
    }

    /// Tells the ends that have not been told. In `disable`, after the edits.
    pub fn tell_all(&self, ctx: &Ctx<'_>) {
        self.done.finish(ctx);
        self.selections.finish(ctx);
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
            orders::replay(&plugin.shared, (&by, None), &again, direction, None)
        })
        .function(&api::REDO, |plugin, _, call, again| {
            let (by, direction) = (Plugin::new(call.caller()), Direction::Redo);
            orders::replay(&plugin.shared, (&by, None), &again, direction, None)
        })
        .function(&api::GET, |plugin, _, call, which| {
            progress(&plugin.shared, &Plugin::new(call.caller()), which.id)
        })
        .function(&api::CANCEL, |plugin, _, call, which| {
            cancel(&plugin.shared, &Plugin::new(call.caller()), which.id)
        })
        .function(&clipboard::LOAD, |plugin, _, call, load| {
            orders::load(&plugin.shared, &Plugin::new(call.caller()), load)
        })
        .function(&clipboard::SAVE, |plugin, _, call, save| {
            orders::save(&plugin.shared, &Plugin::new(call.caller()), save)
        })
        .function(&clipboard::COPY, |plugin, _, call, copy| {
            orders::copy(&plugin.shared, &Plugin::new(call.caller()), copy)
        })
        .function(&clipboard::MAKE, |plugin, _, call, make| {
            clipboards::make(&plugin.shared, &Plugin::new(call.caller()), make)
        })
        .function(&clipboard::PUT, |plugin, _, call, put| {
            clipboards::put(&plugin.shared, &Plugin::new(call.caller()), put)
        })
        .function(&clipboard::READ, |plugin, _, call, read| {
            clipboards::read(&plugin.shared, &Plugin::new(call.caller()), &read)
        })
        .function(&clipboard::GIVE, |plugin, _, call, to| {
            clipboards::give(&plugin.shared, &Plugin::new(call.caller()), &to)
        })
        .function(&clipboard::TAKE, |plugin, _, call, from| {
            clipboards::take(&plugin.shared, &Plugin::new(call.caller()), from)
        })
        .function(&clipboard::LIST, |plugin, _, call, ()| {
            let by = Plugin::new(call.caller());
            let all = plugin.shared.foreign.clipboards.list(&by).into_iter();
            Ok(clipboard::All::new(all.map(words::about).collect()))
        })
        .function(&clipboard::DROP, |plugin, _, call, named| {
            let by = Plugin::new(call.caller());
            plugin.shared.foreign.clipboards.drop_one(&by, &named.name);
            Ok(())
        })
        .function(&api::SELECTION_GET, |plugin, ctx, _, asked| {
            selections::get(&plugin.shared, ctx, asked)
        })
        .function(&api::SELECTION_SET, |plugin, ctx, call, wanted| {
            selections::set(&plugin.shared, ctx, call.caller(), wanted)
        })
        .register()?;
    agents::register(load, &interface.gate)?;
    interface.pages.offer(load, &interface.gate)?;
    interface.added.extensions().listen(load)?;
    interface.selections.follow(load)?;
    load.on::<event::PluginDisable>()
        .handle(|plugin, _, gone| {
            // Its orders go on, and its history opens again with the next one.
            let by = Plugin::new(gone.plugin());
            plugin.shared.foreign.clipboards.forget(&by);
            plugin.shared.state.sessions.quit(by.sender());
            for agent in plugin.shared.foreign.orders.agents_of(gone.plugin()) {
                plugin.shared.foreign.clipboards.forget(&agent);
                plugin.shared.state.sessions.quit(agent.sender());
            }
            players::save(&plugin.shared);
            Ok(())
        })?;
    Ok(())
}

/// The session of a player who is in the game.
fn present(shared: &Shared, player: u128) -> Result<Arc<Slot>, Fault> {
    let slot = foreign::present(&shared.state.sessions, player, is_online);
    slot.map_err(|refused| words::fault(&shared.texts, &refused))
}

/// Reads something in what a plugin asks for, with what that goes by.
fn around<T>(
    shared: &Arc<Shared>,
    by: &Plugin,
    read: impl FnOnce(&Around<'_>) -> Result<T, Refused>,
) -> Result<T, Fault> {
    bound_around(shared, by, Bound::default(), read)
}

/// The same for an agent that is bound to a player or an area.
fn bound_around<T>(
    shared: &Arc<Shared>,
    by: &Plugin,
    bound: Bound,
    read: impl FnOnce(&Around<'_>) -> Result<T, Refused>,
) -> Result<T, Fault> {
    let running = shared.running.get().ok_or_else(words::not_ready)?;
    let settings = shared.state.settings();
    let most = if by.is_agent() {
        settings.api.max_changed_blocks_of_agents
    } else {
        settings.api.max_changed_blocks
    };
    let around = Around {
        host: &Server::new(Arc::clone(shared), by.sender(), Anywhere),
        state: &shared.state,
        tables: &running.tables(),
        max_changed: u64::try_from(most).unwrap_or(UNLIMITED),
        clipboards: &shared.foreign.clipboards,
        now_ms: shared.now_ms(),
        time_ms: unix_ms(),
        seed: random(),
        bound,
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
        Some(Cancelled::Waiting(job)) => {
            finished(shared, &job.name, &orders::CANCELLED, Ok(Found::default()));
        }
        Some(Cancelled::HandedOn(_, Hold::File(is_cancelled))) => {
            is_cancelled.store(true, Relaxed);
        }
        Some(Cancelled::HandedOn(session, Hold::Edit(handle))) => {
            if let Some(running) = shared.running.get() {
                running.edits.cancel_one(session, &handle);
            }
        }
        Some(Cancelled::Over(_)) | None => {}
    }
    progress(shared, by, id)
}
