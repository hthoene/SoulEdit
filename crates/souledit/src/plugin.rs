//! The plugin's life: what it registers and starts.

use std::sync::OnceLock;

use souledit_commands::{About, Host};
use soulshale_plugin::prelude::*;
use soulshale_plugin::{Concurrent, server};

use crate::common::exec;
use crate::input;

/// The plugin while it is loaded.
#[derive(Debug, Default)]
pub struct SoulEdit {
    /// Name and version of the server, known from `enable` on; no command runs earlier.
    server: OnceLock<String>,
}

impl ConcurrentPlugin for SoulEdit {
    fn load(load: &mut Load<Self, Concurrent>) -> Result<Self> {
        input::register(load)?;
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
