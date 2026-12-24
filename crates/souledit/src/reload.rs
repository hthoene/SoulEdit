//! Follows the tags of data packs that are reloaded while the server runs.

use std::sync::Arc;

use souledit_world::Tagging;
use soulkit_server::sdk::{Result, warn};
use soulkit_server::trouble;

use crate::server::{Running, Shared};

/// Reads the tags again in the background, in small pieces.
pub fn read_tags(shared: &Arc<Shared>) {
    // Before the start there is nothing to replace.
    if let Some(running) = shared.running.get() {
        let mut reading = Reading {
            shared: Arc::clone(shared),
            reload: running.reloaded(),
            tagging: None,
        };
        running.edits.work_through(move || reading.step(), drop);
    }
}

struct Reading {
    shared: Arc<Shared>,
    /// Which reload it follows. A later one reads everything anew.
    reload: u64,
    tagging: Option<Tagging>,
}

impl Reading {
    /// Goes on with it; `true` once the new tables are in use.
    fn go_on(&mut self, running: &Running) -> Result<bool> {
        let Some(tagging) = &mut self.tagging else {
            self.tagging = Some(Tagging::again(&running.tables())?);
            return Ok(false);
        };
        if tagging.go_on()? {
            return Ok(false);
        }
        if let Some(tagging) = self.tagging.take() {
            let tables = tagging.finish()?;
            let problems = self.shared.state.unknown(&tables.states);
            running.replace_tables(tables, self.reload);
            self.shared.state.sessions.know(running.names());
            self.shared.texts.log(&problems);
        }
        Ok(true)
    }
}

impl Reading {
    /// Goes on for a moment. Answers once there is nothing left to do.
    fn step(&mut self) -> Option<()> {
        let shared = Arc::clone(&self.shared);
        let running = shared.running.get();
        let Some(running) = running.filter(|running| running.is_latest(self.reload)) else {
            return Some(());
        };
        let is_done = self.go_on(running).unwrap_or_else(|error| {
            // A reload in the middle of it may have taken a tag away.
            if running.is_latest(self.reload) {
                trouble::note("reading the tags again", &error);
                warn!(
                    "The tags of the reloaded data packs cannot be read, the old ones stay: {error}"
                );
            }
            true
        });
        is_done.then_some(())
    }
}
