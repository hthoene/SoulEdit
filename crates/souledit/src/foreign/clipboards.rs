//! The clipboards of other plugins: what is over at once, and what the server adds.

use std::convert::Infallible;
use std::path::PathBuf;
use std::sync::{Arc, Weak};
use std::time::Duration;

use souledit_api::clipboard::{About, Handed, Make, Part, Put, Read, TakenOver};
use souledit_commands::foreign::{Plugin, home_of};
use souledit_core::clipboard::HeldClipboard;
use souledit_core::common::pos::BlockPos;
use soulkit_api::Fault;
use soulkit_server::{Soon, Wait};

use super::{Interface, around, words};
use crate::server::Shared;

/// The most bytes of sections in an answer. The server lets 1 MiB through.
const AT_ONCE: usize = 900_000;
/// How often it is looked for clipboards that nobody uses.
const MINUTE: Duration = Duration::from_mins(1);

/// Lets go of clipboards that nobody has used for as long as the settings say.
pub fn sweeping(shared: Weak<Shared>) -> Soon {
    let wait = Wait {
        quiet: MINUTE,
        most: MINUTE,
    };
    Soon::new("The clipboards of other plugins", wait, move || {
        if let Some(shared) = shared.upgrade() {
            let minutes = u64::from(shared.state.settings().api.clipboard_minutes);
            let interface = &shared.foreign;
            // Asked again as long as there are some, for the setting can change.
            let keep_ms = match minutes {
                0 => u64::MAX,
                minutes => minutes * 60_000,
            };
            if interface.clipboards.sweep(shared.now_ms(), keep_ms) {
                interface.sweeping.ask();
            }
        }
        Ok::<_, Infallible>(())
    })
}

impl Interface {
    /// The folder of a plugin, if it can be reached. It need not be there. Agents have none.
    pub fn home(&self, plugin: &Plugin) -> Option<PathBuf> {
        let plugins = self.plugins.as_ref().filter(|_| !plugin.is_agent());
        home_of(plugins?, plugin)
    }

    /// Keeps a clipboard that an order has brought.
    pub fn keep(&self, shared: &Shared, by: &Plugin, name: String, held: HeldClipboard) {
        self.clipboards.keep(by, name, held, shared.now_ms());
        self.sweeping.ask();
    }
}

pub fn make(shared: &Arc<Shared>, by: &Plugin, make: Make) -> Result<About, Fault> {
    let size = words::size(make.size)?;
    let origin = make.origin.map_or(BlockPos::new(0, 0, 0), words::block);
    let made = around(shared, by, |around| {
        around.make(by, make.name, (size, origin))
    })?;
    shared.foreign.sweeping.ask();
    Ok(words::about(made))
}

pub fn put(shared: &Arc<Shared>, by: &Plugin, put: Put) -> Result<(), Fault> {
    let sections = words::sections(put.sections);
    around(shared, by, |around| around.put(by, &put.name, sections))
}

pub fn read(shared: &Arc<Shared>, by: &Plugin, read: &Read) -> Result<Part, Fault> {
    let from = (read.after, AT_ONCE);
    let part = around(shared, by, |around| around.read(by, &read.name, from))?;
    words::part(part)
}

pub fn give(shared: &Arc<Shared>, by: &Plugin, to: &Handed) -> Result<(), Fault> {
    let player = to.player.to_u128();
    around(shared, by, |around| around.give(by, &to.name, player))?;
    // As after a command that changes the session.
    shared.saving.ask();
    Ok(())
}

pub fn take(shared: &Arc<Shared>, by: &Plugin, from: Handed) -> Result<TakenOver, Fault> {
    let player = from.player.to_u128();
    let taken = around(shared, by, |around| around.take(by, from.name, player))?;
    shared.foreign.sweeping.ask();
    let count = u64::try_from(taken.1).unwrap_or(u64::MAX);
    Ok(TakenOver::new(words::about(taken.0), count))
}
