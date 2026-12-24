//! The plugin's life: what it registers, starts and saves.

use std::convert::Infallible;
use std::sync::{Arc, OnceLock, Weak};
use std::time::{Duration, Instant};

use souledit_commands::blocks::unknown;
use souledit_commands::permissions::EXTRA;
use souledit_commands::settings::Engine;
use souledit_commands::{ClipboardRoom, Handler, RENAMED_TEXTS, State};
use souledit_core::common::pos::ChunkPos;
use souledit_core::common::state::Fact;
use souledit_core::engine::Settings;
use souledit_world::{Config, Edits, read_tables};
use soulkit_server::register::Names;
use soulkit_server::sdk::prelude::*;
use soulkit_server::sdk::{Concurrent, data_dir};
use soulkit_server::target::{by_target, default_workers, workers};
use soulkit_server::{Soon, Texts, Wait};

use crate::input::{self, Commands};
use crate::outline::Drawn;
use crate::server::{Running, Shared};
use crate::{exchange, players, reload};

/// The memory for all running edits together, in bytes, unless configured.
const DEFAULT_MEMORY: usize = by_target(256 << 20, 32 << 20);

/// The room for clipboards unless configured.
const DEFAULT_CLIPBOARDS: ClipboardRoom = ClipboardRoom {
    memory: by_target(64 << 20, 16 << 20),
    file: by_target(1 << 30, 256 << 20),
};

/// The time between a change of a session and its saving, so that many changes make one file.
const SAVE_DELAY: Duration = Duration::from_secs(5);

/// The plugin while it is loaded.
#[derive(Debug)]
pub struct SoulEdit {
    pub shared: Arc<Shared>,
    names: Arc<Names<souledit_commands::SoulEdit, Handler>>,
}

fn config(engine: &Engine) -> Config {
    let ns = |ms: u32| u64::from(ms) * 1_000_000;
    Config {
        workers: match engine.workers {
            0 => default_workers(),
            count => workers(count as usize),
        },
        memory_bytes: match engine.memory_mb {
            0 => DEFAULT_MEMORY,
            mb => (mb as usize).saturating_mul(1 << 20),
        },
        settings: Settings {
            budget_ns: ns(engine.tick_budget_ms),
            min_budget_ns: ns(engine.min_budget_ms.min(engine.tick_budget_ms)),
            target_tick_ns: ns(engine.target_tick_ms),
            ..Settings::default()
        },
    }
}

impl ConcurrentPlugin for SoulEdit {
    fn load(load: &mut Load<Self, Concurrent>) -> Result<Self> {
        let (state, problems) = State::open(data_dir()?, DEFAULT_CLIPBOARDS);
        let state = Arc::new(state);
        let wait = Wait {
            quiet: SAVE_DELAY,
            most: SAVE_DELAY,
        };
        let shared = Arc::new_cyclic(|shared: &Weak<Shared>| Shared {
            saving: {
                let shared = Weak::clone(shared);
                Soon::new("A session file", wait, move || {
                    if let Some(shared) = shared.upgrade() {
                        players::save(&shared);
                    }
                    Ok::<_, Infallible>(())
                })
            },
            state,
            texts: Texts::new("souledit"),
            running: OnceLock::new(),
            drawn: Drawn::default(),
            started: Instant::now(),
        });
        shared.texts.register_own()?;
        shared.texts.rename(RENAMED_TEXTS);
        shared.texts.log(&problems);
        shared.texts.log(&shared.read_texts());
        let names = Arc::new(Names::new(shared.state.roots()));
        names.register(load, &Arc::new(Commands(Arc::clone(&shared))))?;
        for (node, _) in EXTRA {
            load.permission(node, PermissionDefault::Op)?;
        }
        input::register(load)?;
        players::register(load)?;
        exchange::register(load, &shared)?;
        load.on::<event::WorldUnload>()
            .priority(Priority::MONITOR)
            .handle(|plugin, _, event| {
                if let Some(running) = plugin.shared.running.get() {
                    running.edits.leave_world(event.world());
                }
                Ok(())
            })?;
        load.on::<event::EntitiesLoad>()
            .priority(Priority::MONITOR)
            .handle(|plugin, _, event| {
                if let Some(running) = plugin.shared.running.get() {
                    let chunk = ChunkPos::new(event.x(), event.z());
                    running.edits.entities_came(event.world(), chunk);
                }
                Ok(())
            })?;
        load.on::<event::ResourcesReloaded>()
            .handle(|plugin, _, _| {
                reload::read_tags(&plugin.shared);
                Ok(())
            })?;
        Ok(SoulEdit { shared, names })
    }

    fn enable(&self, _ctx: &Ctx<'_>) -> Result<()> {
        let tables = read_tables()?;
        let settings = self.shared.state.settings();
        self.shared.texts.log(&unknown(&settings, &tables.states));
        let folder = data_dir()?.join("temp/edits");
        let with_data = tables.states.with_fact(Fact::BlockEntity).clone();
        self.shared.running.get_or_init(|| {
            let edits = Edits::new(config(&settings.engine), with_data, folder);
            Running::new(tables, edits)
        });
        if let Some(running) = self.shared.running.get() {
            self.shared.state.sessions.know(running.names());
        }
        self.names.keep_ours()?;
        players::start(&self.shared)
    }

    fn disable(&self, _ctx: &Ctx<'_>) -> Result<()> {
        if let Some(running) = self.shared.running.get() {
            running.edits.stop();
        }
        self.shared.saving.finish();
        while !players::save_step(&self.shared) {}
        Ok(())
    }
}
