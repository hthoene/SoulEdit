//! What lives as long as the plugin: settings and sessions.

use std::io;
use std::path::PathBuf;
use std::sync::{Arc, PoisonError, RwLock};
use std::time::{Duration, SystemTime};

use crate::common::config::Problem;
use crate::common::spec::{Familiar, Root, roots};
use crate::session::{Sender, Sessions, Slot};
use crate::settings::Settings;
use crate::{Handler, commands};

/// Settings and sessions.
#[derive(Debug)]
pub struct State {
    folder: PathBuf,
    settings: RwLock<Arc<Settings>>,
    /// The sessions of all senders.
    pub sessions: Sessions,
}

impl State {
    /// Reads the settings from the plugin's folder. Wrong values keep their defaults. Touches
    /// files.
    pub fn open(folder: PathBuf) -> (Self, Vec<Problem>) {
        let (settings, problems) = Settings::load(&folder);
        let state = Self {
            settings: RwLock::new(Arc::new(settings)),
            sessions: Sessions::new(folder.join("sessions")),
            folder,
        };
        (state, problems)
    }

    /// The settings as they are now. Whoever keeps them does not see later changes.
    pub fn settings(&self) -> Arc<Settings> {
        Arc::clone(&self.settings.read().unwrap_or_else(PoisonError::into_inner))
    }

    /// Reads the settings again. If anything is wrong, the old ones stay. Touches files.
    pub fn reload(&self) -> Vec<Problem> {
        let (settings, problems) = Settings::load(&self.folder);
        if problems.is_empty() {
            *self
                .settings
                .write()
                .unwrap_or_else(PoisonError::into_inner) = Arc::new(settings);
        }
        problems
    }

    /// The folder with the texts an admin has changed.
    pub fn texts(&self) -> PathBuf {
        self.folder.join("lang")
    }

    /// The first words to register, without the slash the player types.
    pub fn roots(&self) -> std::collections::BTreeMap<String, Root<Handler>> {
        let familiar = if self.settings().familiar_names {
            Familiar::With
        } else {
            Familiar::Without
        };
        roots(commands(), familiar)
    }

    fn keep(&self) -> Duration {
        Duration::from_hours(24 * u64::from(self.settings().keep_days))
    }

    /// Reads the file of a session. Touches files.
    pub fn load_session(&self, slot: &Slot, now: SystemTime) -> io::Result<()> {
        self.sessions.load(slot, now, self.keep())
    }

    /// Makes the session of the console usable and deletes those nobody uses any more. Touches
    /// files.
    pub fn start(&self, now: SystemTime) -> io::Result<()> {
        self.load_session(&self.sessions.join(Sender::Console), now)?;
        self.sessions.sweep(now, self.keep())
    }
}
