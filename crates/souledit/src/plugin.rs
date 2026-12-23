//! The plugin's life: what it registers, starts and saves.

use std::sync::{Arc, OnceLock};
use std::time::Instant;

use souledit_commands::State;
use soulshale_plugin::prelude::*;
use soulshale_plugin::{Concurrent, data_dir, server, warn};

use crate::common::texts::Texts;
use crate::input::{self, Roots};
use crate::players;
use crate::server::Shared;

/// The plugin while it is loaded.
#[derive(Debug)]
pub struct SoulEdit {
    pub shared: Arc<Shared>,
    /// The commands the server gave us, known from `enable` on.
    pub roots: OnceLock<Roots>,
}

impl ConcurrentPlugin for SoulEdit {
    fn load(load: &mut Load<Self, Concurrent>) -> Result<Self> {
        let (state, problems) = State::open(data_dir()?);
        let shared = Shared {
            state: Arc::new(state),
            texts: Texts::new("souledit"),
            server: OnceLock::new(),
            started: Instant::now(),
        };
        shared.log_problems(&problems);
        shared.log_problems(&shared.read_texts());
        input::register(load, &shared.state.roots())?;
        players::register(load)?;
        Ok(SoulEdit {
            shared: Arc::new(shared),
            roots: OnceLock::new(),
        })
    }

    fn enable(&self, _ctx: &Ctx<'_>) -> Result<()> {
        let server = server::version()?;
        self.shared.server.get_or_init(|| {
            format!(
                "{} {} for Minecraft {}",
                server.software, server.software_version, server.game
            )
        });
        let mut roots = self.shared.state.roots();
        input::keep_ours(&mut roots)?;
        self.roots.get_or_init(|| roots);
        players::start(&self.shared)
    }

    fn disable(&self, _ctx: &Ctx<'_>) -> Result<()> {
        for error in self.shared.state.sessions.save_all() {
            warn!("A session file could not be written: {error}");
        }
        Ok(())
    }
}
