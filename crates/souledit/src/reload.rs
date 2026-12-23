//! Follows the tags of data packs that are reloaded while the server runs.

use std::sync::Arc;

use souledit_commands::Task;
use souledit_commands::blocks::unknown;
use soulkit::message::Message;
use soulkit_server::sdk::{Result, warn};

use crate::server::{Running, Shared};
use crate::tables::Tagging;

/// Reads the tags again in the background, in small pieces.
pub fn read_tags(shared: &Arc<Shared>) {
    // Before the start there is nothing to replace.
    if let Some(running) = shared.running.get() {
        let reading = Reading {
            shared: Arc::clone(shared),
            reload: running.reloaded(),
            tagging: None,
        };
        running.edits.work_through(Box::new(reading), drop);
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
            let problems = unknown(&self.shared.state.settings(), &tables.states);
            running.replace_tables(tables, self.reload);
            self.shared.state.sessions.know(running.names());
            self.shared.texts.log(&problems);
        }
        Ok(true)
    }
}

impl Task for Reading {
    fn step(&mut self) -> Option<Vec<Message>> {
        let shared = Arc::clone(&self.shared);
        let running = shared.running.get();
        let Some(running) = running.filter(|running| running.is_latest(self.reload)) else {
            return Some(Vec::new());
        };
        let is_done = self.go_on(running).unwrap_or_else(|error| {
            // A reload in the middle of it may have taken a tag away.
            if running.is_latest(self.reload) {
                warn!(
                    "The tags of the reloaded data packs cannot be read, the old ones stay: {error}"
                );
            }
            true
        });
        is_done.then(Vec::new)
    }
}
