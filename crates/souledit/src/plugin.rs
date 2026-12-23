//! The plugin's life: what it registers and starts.

use soulshale_plugin::prelude::*;
use soulshale_plugin::{Concurrent, info};

use crate::common::exec;

/// The plugin while it is loaded.
#[derive(Debug)]
pub struct SoulEdit;

impl ConcurrentPlugin for SoulEdit {
    fn load(_load: &mut Load<Self, Concurrent>) -> Result<Self> {
        info!("running as {}", exec::FORMAT);
        Ok(SoulEdit)
    }
}
