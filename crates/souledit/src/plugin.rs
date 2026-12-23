//! The plugin's life: what it registers and starts.

use std::sync::{Arc, OnceLock};

use souledit_commands::{About, Host};
use souledit_core::common::state::{Fact, StateTable};
use souledit_core::engine::Settings;
use soulshale_plugin::prelude::*;
use soulshale_plugin::{Concurrent, server};

use crate::common::{exec, tables};
use crate::input;
use crate::runtime::{Config, Edits};

/// The plugin while it is loaded.
#[derive(Debug, Default)]
pub struct SoulEdit {
    /// Name and version of the server, known from `enable` on; no command runs earlier.
    server: OnceLock<String>,
    /// From `enable` on, as above.
    running: OnceLock<Running>,
}

/// What needs the server's blocks.
#[derive(Debug)]
pub struct Running {
    /// The server's blocks.
    pub states: Arc<StateTable>,
    /// All edits.
    pub edits: Edits,
}

impl SoulEdit {
    /// `None` before `enable`, when no command runs yet.
    pub fn running(&self) -> Option<&Running> {
        self.running.get()
    }
}

impl ConcurrentPlugin for SoulEdit {
    fn load(load: &mut Load<Self, Concurrent>) -> Result<Self> {
        input::register(load)?;
        load.on::<event::WorldUnload>()
            .priority(Priority::MONITOR)
            .handle(|this, _, event| {
                if let Some(running) = this.running() {
                    running.edits.leave_world(event.world());
                }
                Ok(())
            })?;
        Ok(SoulEdit::default())
    }

    fn enable(&self, _ctx: &Ctx<'_>) -> Result<()> {
        let server = server::version()?;
        self.server.get_or_init(|| {
            format!(
                "{} {} for Minecraft {}",
                server.software, server.software_version, server.game
            )
        });
        let states = tables::states()?;
        let with_data = states.with_fact(Fact::BlockEntity).clone();
        let config = Config {
            workers: exec::default_workers(),
            memory_bytes: exec::DEFAULT_MEMORY,
            settings: Settings::default(),
        };
        self.running.get_or_init(|| Running {
            states: Arc::new(states),
            edits: Edits::new(config, with_data),
        });
        Ok(())
    }

    fn disable(&self, _ctx: &Ctx<'_>) -> Result<()> {
        if let Some(running) = self.running() {
            running.edits.stop();
        }
        Ok(())
    }
}

impl Host for SoulEdit {
    fn about(&self) -> About {
        About {
            version: env!("CARGO_PKG_VERSION"),
            format: exec::FORMAT,
            server: self.server.get().cloned().unwrap_or_default(),
        }
    }
}
