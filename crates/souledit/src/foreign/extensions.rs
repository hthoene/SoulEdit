//! Patterns and masks that other plugins add: who is there, and asking them.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant};

use souledit_api::extension::{self, Adds, Asked, EXTENSION, Given};
use souledit_api::section::{Places, Section};
use souledit_api::{self as api, TextKind};
use souledit_commands::State;
use souledit_core::foreign::{
    Ask, Filled, Kind, MAX_OFFERS, NoAnswer, Offer, Offers, Pace, Refused, Request,
};
use soulkit_api::{Api, Fault, Function, Value};
use soulkit_server::api::{Extensions, Gate, News};
use soulkit_server::by_target;
use soulkit_server::sdk::{ErrorCode, warn};

use crate::server::Shared;

/// Whether a worker may wait for another plugin. In the WASM build the plugin itself stands still
/// meanwhile, and with it the tick.
const WAITS: bool = by_target(true, false);
/// So long a worker waits before it asks a busy plugin again, and so often.
const PAUSE: Duration = Duration::from_millis(5);
const PAUSES: u32 = 1000;

/// The plugins that have added something.
#[derive(Debug)]
pub struct Added {
    extensions: Extensions<Adds>,
    /// Whom running and later edits ask.
    there: Mutex<BTreeMap<Arc<str>, Arc<Asker>>>,
}

/// Asks one plugin, as long as it is the one that was found.
#[derive(Debug)]
struct Asker {
    plugin: Arc<str>,
    api: &'static Api,
    /// It was switched off or loaded anew.
    is_gone: AtomicBool,
    /// `SoulEdit` itself is being switched off.
    is_stopping: AtomicBool,
    pace: Pace,
}

impl Added {
    /// `shared` is what will hold it.
    pub fn new(gate: &Gate, shared: &Weak<Shared>) -> Self {
        let shared = Weak::clone(shared);
        let extensions = Extensions::new("souledit", EXTENSION, gate, move |_, news| {
            if let Some(shared) = shared.upgrade() {
                shared.foreign.added.hears(&shared.state, news);
            }
        });
        Self {
            extensions,
            there: Mutex::default(),
        }
    }

    /// To hear which plugins come and go, and to ask those that are there.
    pub const fn extensions(&self) -> &Extensions<Adds> {
        &self.extensions
    }

    /// Asks nobody any more, so that no worker waits for another plugin while the edits stop.
    pub fn stop(&self) {
        for asker in self.there().values() {
            asker.is_stopping.store(true, Relaxed);
        }
    }

    fn there(&self) -> std::sync::MutexGuard<'_, BTreeMap<Arc<str>, Arc<Asker>>> {
        self.there.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn hears(&self, state: &State, news: News<Adds>) {
        match news {
            News::Came { plugin, api, adds } => {
                let asker = Arc::new(Asker {
                    plugin: Arc::clone(&plugin),
                    api,
                    is_gone: AtomicBool::new(false),
                    is_stopping: AtomicBool::new(false),
                    pace: Pace::default(),
                });
                self.leaves(&plugin);
                self.there().insert(Arc::clone(&plugin), Arc::clone(&asker));
                let ask: Arc<dyn Ask> = asker;
                let refused = state.change_others(|names| names.add(&plugin, &ask, offers(adds)));
                for no in refused {
                    log(&plugin, no);
                }
            }
            News::Gone { plugin } => {
                self.leaves(&plugin);
                state.change_others(|names| names.remove(&plugin));
            }
        }
    }

    /// Edits that ask the plugin end.
    fn leaves(&self, plugin: &str) {
        let left = self.there().remove(plugin);
        if let Some(asker) = left {
            asker.is_gone.store(true, Relaxed);
        }
    }
}

fn offers(adds: Adds) -> Offers {
    let all = |all: Option<Vec<extension::Named>>| {
        let all = all.into_iter().flatten().map(|named| Offer {
            name: named.name,
            usage: named.usage,
            help: named.help,
        });
        all.collect()
    };
    Offers {
        patterns: all(adds.patterns),
        masks: all(adds.masks),
    }
}

fn log(plugin: &str, refused: Refused) {
    match refused {
        Refused::Name(Kind::Pattern, name) => {
            warn!("The pattern \"{name}\" of {plugin} is left out: it is no name, or there twice.");
        }
        Refused::Name(Kind::Mask, name) => {
            warn!("The mask \"{name}\" of {plugin} is left out: it is no name, or there twice.");
        }
        Refused::TooMany(count) => {
            warn!("{plugin} adds {count} patterns and masks more than the {MAX_OFFERS} it may.");
        }
    }
}

impl Asker {
    fn is_there(&self) -> Result<(), NoAnswer> {
        if self.is_gone.load(Relaxed) {
            return Err(NoAnswer::Gone);
        }
        if self.is_stopping.load(Relaxed) {
            return Err(NoAnswer::Busy);
        }
        Ok(())
    }

    /// Asks about a section, on a worker.
    fn ask<A: Value>(
        &self,
        function: &Function<Asked, A>,
        request: &Request<'_>,
    ) -> Result<A, NoAnswer> {
        self.is_there()?;
        let wrong = |what: &str| NoAnswer::Said(what.to_owned());
        let section = Section::from_raw(request.palette(), request.blocks());
        let wanted = request.wanted().try_into();
        let asked = Asked {
            name: request.name.to_owned(),
            arguments: request.arguments.to_vec(),
            // Fields hold no larger numbers.
            edit: request.edit >> 1,
            seed: request.seed >> 1,
            world: request.world.to_owned(),
            at: soulkit_server::sdk::BlockPos {
                x: request.section.x,
                y: request.section.y,
                z: request.section.z,
            },
            section: section.map_err(|_| wrong("the section cannot be sent"))?,
            wanted: Places(wanted.map_err(|_| wrong("the places cannot be sent"))?),
        };
        let start = Instant::now();
        let answer = if WAITS {
            self.api.call_from_thread(function, asked)
        } else {
            self.api.try_call_from_thread(function, asked)
        };
        let answer = answer.map_err(no_answer)?;
        let took = u64::try_from(start.elapsed().as_nanos()).unwrap_or(u64::MAX);
        if let Some(average) = self.pace.took(took) {
            let (plugin, ms) = (&self.plugin, average / 1_000_000);
            warn!("{plugin} takes {ms} ms for each section of an edit, which makes edits slow.");
        }
        Ok(answer)
    }
}

fn no_answer(fault: Fault) -> NoAnswer {
    match fault {
        Fault::Missing(_) => NoAnswer::Gone,
        Fault::Refused(refused) => NoAnswer::Said(refused.text),
        Fault::Failed(error) if error.code() == ErrorCode::Busy => NoAnswer::Busy,
        fault => NoAnswer::Said(fault.to_string()),
    }
}

impl Ask for Asker {
    fn check(&self, kind: Kind, name: &str, arguments: &[String]) -> Result<(), NoAnswer> {
        self.is_there()?;
        let given = Given {
            kind: match kind {
                Kind::Pattern => TextKind::Pattern,
                Kind::Mask => TextKind::Mask,
            },
            name: name.to_owned(),
            arguments: arguments.to_vec(),
        };
        // On a tick, in the middle of a command.
        let checked = self.api.try_call_from_thread(&extension::CHECK, given);
        checked.map_err(no_answer)
    }

    fn fill(&self, request: &Request<'_>) -> Result<Filled, NoAnswer> {
        let api::extension::Filled { section } = self.ask(&extension::FILL, request)?;
        let (palette, blocks) = section.into_raw();
        Ok(Filled { palette, blocks })
    }

    fn matching(&self, request: &Request<'_>) -> Result<Vec<u8>, NoAnswer> {
        let matching = self.ask(&extension::MATCH, request)?;
        Ok(matching.places.0.to_vec())
    }

    fn wait(&self, times: u32) -> bool {
        let may = WAITS && times < PAUSES && self.is_there().is_ok();
        if may {
            std::thread::sleep(PAUSE);
        }
        may
    }
}
