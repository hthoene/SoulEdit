//! The plugin's life: what it registers, starts and saves.

use std::sync::{Arc, OnceLock};
use std::time::Instant;

use souledit_commands::State;
use souledit_commands::settings::Engine;
use souledit_core::common::pos::ChunkPos;
use souledit_core::common::state::Fact;
use souledit_core::engine::Settings;
use soulshale_plugin::prelude::*;
use soulshale_plugin::{Concurrent, data_dir, server, warn};

use crate::common::texts::Texts;
use crate::common::{exec, tables};
use crate::input::{self, Roots};
use crate::outline::Drawn;
use crate::players;
use crate::runtime::{Config, Edits};
use crate::server::{Running, Shared};

/// The plugin while it is loaded.
#[derive(Debug)]
pub struct SoulEdit {
    pub shared: Arc<Shared>,
    /// The commands the server gave us, known from `enable` on.
    pub roots: OnceLock<Roots>,
}

fn config(engine: &Engine) -> Config {
    let ns = |ms: u32| u64::from(ms) * 1_000_000;
    Config {
        workers: match engine.workers {
            0 => exec::default_workers(),
            workers => exec::workers(workers as usize),
        },
        memory_bytes: match engine.memory_mb {
            0 => exec::DEFAULT_MEMORY,
            mb => (mb as usize).saturating_mul(1 << 20),
        },
        settings: Settings {
            budget_ns: ns(engine.budget_ms),
            min_budget_ns: ns(engine.min_budget_ms.min(engine.budget_ms)),
            target_tick_ns: ns(engine.target_tick_ms),
            ..Settings::default()
        },
    }
}

impl ConcurrentPlugin for SoulEdit {
    fn load(load: &mut Load<Self, Concurrent>) -> Result<Self> {
        let (state, problems) = State::open(data_dir()?, exec::DEFAULT_CLIPBOARDS);
        let shared = Shared {
            state: Arc::new(state),
            texts: Texts::new("souledit"),
            running: OnceLock::new(),
            drawn: Drawn::default(),
            started: Instant::now(),
        };
        shared.log_problems(&problems);
        shared.log_problems(&shared.read_texts());
        input::register(load, &shared.state.roots())?;
        players::register(load)?;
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
        Ok(SoulEdit {
            shared: Arc::new(shared),
            roots: OnceLock::new(),
        })
    }

    fn enable(&self, _ctx: &Ctx<'_>) -> Result<()> {
        let server = server::version()?;
        let tables = tables::read()?;
        let folder = data_dir()?.join("temp");
        let with_data = tables.states.with_fact(Fact::BlockEntity).clone();
        self.shared.running.get_or_init(|| Running {
            server: format!(
                "{} {} for Minecraft {}",
                server.software, server.software_version, server.game
            ),
            tables,
            edits: Edits::new(
                config(&self.shared.state.settings().engine),
                with_data,
                folder,
            ),
        });
        let mut roots = self.shared.state.roots();
        input::keep_ours(&mut roots)?;
        self.roots.get_or_init(|| roots);
        players::start(&self.shared)
    }

    fn disable(&self, _ctx: &Ctx<'_>) -> Result<()> {
        if let Some(running) = self.shared.running.get() {
            running.edits.stop();
        }
        for error in self.shared.state.sessions.save_all() {
            warn!("A session file could not be written: {error}");
        }
        Ok(())
    }
}
