//! Patterns, masks and brushes that other plugins add: who is there, and asking them.

use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

use souledit_api as api;
use souledit_api::extension::{self, Adds, Asked, EXTENSION, Given, Painted, What};
use souledit_api::section::{Places, Section};
use souledit_commands::foreign::{Plugin, Step};
use souledit_commands::{Drawn, Reply, State, Used};
use souledit_core::common::pos::BlockPos;
use souledit_core::foreign::{
    Ask, Filled, Kind, MAX_OFFERS, NoAnswer, Offer, Offers, Pace, Refused, Request, Wrong,
};
use soulkit_api::{Api, Fault, Function, Value};
use soulkit_server::api::{Extensions, Gate, News};
use soulkit_server::by_target;
use soulkit_server::sdk::{Ctx, ErrorCode, Owner, Uuid, scheduler, warn};

use super::words;
use crate::server::Shared;

/// Whether a worker may wait for another plugin. In the WASM build the plugin itself stands still
/// meanwhile, and with it the tick.
const WAITS: bool = by_target(true, false);
/// So long a worker waits before it asks a busy plugin again, and so often.
const PAUSE: Duration = Duration::from_millis(5);
const PAUSES: u32 = 1000;
/// Clicks with the brushes of one plugin that are asked for side by side.
const SIDE_BY_SIDE: usize = 2;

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
    clicks: Mutex<Clicks>,
}

/// Gets what a plugin says about a click.
type Hears = Box<dyn FnOnce(Result<Painted, Wrong>) + Send>;

/// The clicks with the brushes of a plugin that it has not been asked for.
#[derive(Default)]
struct Clicks {
    waiting: VecDeque<(Used, Hears)>,
    /// Tasks that ask for them.
    tasks: usize,
}

impl std::fmt::Debug for Clicks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let waiting: Vec<_> = self.waiting.iter().map(|(used, _)| used).collect();
        f.debug_tuple("Clicks").field(&waiting).finish()
    }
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
            asker.clicks().waiting.clear();
        }
    }

    /// Asks a plugin what a click with its brush does. `hears` gets it in the background, or never
    /// if `SoulEdit` stops. Does not wait.
    pub fn use_brush(shared: &Arc<Shared>, used: Used, hears: impl FnOnce(Reply) + Send + 'static) {
        let asker = shared.foreign.added.there().get(&*used.plugin).cloned();
        let Some(asker) = asker else {
            return hears(Err(Wrong::Gone));
        };
        let shared = Arc::downgrade(shared);
        let plugin = Plugin::new(&used.plugin);
        let hears = move |reply: Result<Painted, Wrong>| {
            if let Some(shared) = shared.upgrade() {
                hears(reply.and_then(|painted| drawn(&shared, &plugin, painted)));
            }
        };
        asker.use_brush(used, Box::new(hears));
    }

    fn there(&self) -> MutexGuard<'_, BTreeMap<Arc<str>, Arc<Asker>>> {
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
                    clicks: Mutex::default(),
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
            ..Offer::default()
        });
        all.collect()
    };
    let brushes = adds.brushes.into_iter().flatten().map(|brush| Offer {
        name: brush.name,
        usage: brush.usage,
        help: brush.help,
        takes_pattern: brush.pattern,
        size: (brush.size)
            .filter(|size| size.is_finite() && *size >= 0.0)
            .unwrap_or(5.0),
    });
    Offers {
        patterns: all(adds.patterns),
        masks: all(adds.masks),
        brushes: brushes.collect(),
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
        Refused::Name(Kind::Brush, name) => {
            warn!("The brush \"{name}\" of {plugin} is left out: it is no name, or there twice.");
        }
        Refused::TooMany(count) => {
            warn!(
                "{plugin} adds {count} patterns, masks and brushes more than the {MAX_OFFERS} it may."
            );
        }
    }
}

/// What a click does as the commands know it, with the clipboard it names.
fn drawn(shared: &Shared, plugin: &Plugin, painted: Painted) -> Reply {
    let Some(edit) = painted.edit else {
        return Ok(None);
    };
    let step = words::painted(edit).map_err(Wrong::Nonsense)?;
    let named = match &step {
        Step::Set { clipboard, .. } => clipboard.as_deref(),
        Step::Paste(order) => Some(&*order.clipboard),
        Step::Blocks { .. } | Step::Build { .. } => None,
    };
    let held = named.map(|name| {
        let held = shared
            .foreign
            .clipboards
            .held(plugin, name, shared.now_ms());
        held.map_err(|_| Wrong::Nonsense(format!("there is no clipboard {name}")))
    });
    let clipboard = held.transpose()?;
    Ok(Some(Drawn { step, clipboard }))
}

impl Asker {
    fn clicks(&self) -> MutexGuard<'_, Clicks> {
        self.clicks.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn use_brush(self: &Arc<Self>, used: Used, hears: Hears) {
        if !WAITS {
            // Either the call fails at once, or its answer comes.
            let hears = Arc::new(Mutex::new(Some(hears)));
            let (asker, own) = (Arc::clone(self), Arc::clone(&hears));
            let hear = move |hears: &Mutex<Option<Hears>>, painted| {
                let hears = hears.lock().unwrap_or_else(PoisonError::into_inner).take();
                if let Some(hears) = hears {
                    hears(asker.reply(painted));
                }
            };
            let later = hear.clone();
            let reply = move |_: &Ctx<'_>, painted| {
                later(&own, painted);
                Ok(())
            };
            let owner = Owner::Background;
            let called = (self.api).call_later(owner, &extension::USE, question(used), reply);
            if let Err(fault) = called {
                hear(&hears, Err(fault));
            }
            return;
        }
        {
            let mut clicks = self.clicks();
            clicks.waiting.push_back((used, hears));
            if clicks.tasks == SIDE_BY_SIDE {
                return;
            }
            clicks.tasks += 1;
        }
        let asker = Arc::clone(self);
        if scheduler::run_async(move || asker.ask_all()).is_err() {
            // SoulEdit stops.
            let mut clicks = self.clicks();
            clicks.tasks -= 1;
            clicks.waiting.clear();
        }
    }

    /// Asks for all clicks that wait. The plugin may take its time, but only its own clicks wait
    /// for it.
    fn ask_all(&self) {
        loop {
            let next = {
                let mut clicks = self.clicks();
                let next = clicks.waiting.pop_front();
                if next.is_none() {
                    clicks.tasks -= 1;
                }
                next
            };
            let Some((used, hears)) = next else {
                return;
            };
            let there = self.is_there().map_err(wrong);
            hears(there.and_then(|()| {
                let answer = self.api.call_from_thread(&extension::USE, question(used));
                self.reply(answer)
            }));
        }
    }

    /// What counts of an answer: nothing if the plugin was loaded anew meanwhile.
    fn reply(&self, answer: Result<Painted, Fault>) -> Result<Painted, Wrong> {
        let answer = answer.map_err(no_answer);
        self.is_there().and(answer).map_err(wrong)
    }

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

fn question(used: Used) -> extension::Used {
    let BlockPos { x, y, z } = used.at;
    extension::Used {
        name: used.name,
        arguments: used.arguments,
        seed: used.seed,
        player: Uuid::from_u128(used.player),
        world: used.world,
        at: soulkit_server::sdk::BlockPos { x, y, z },
        size: used.size,
        pattern: used.pattern,
    }
}

fn wrong(why: NoAnswer) -> Wrong {
    match why {
        NoAnswer::Said(text) => Wrong::Said(text),
        NoAnswer::Busy => Wrong::Busy,
        NoAnswer::Gone => Wrong::Gone,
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
                Kind::Pattern => What::Pattern,
                Kind::Mask => What::Mask,
                Kind::Brush => What::Brush,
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
