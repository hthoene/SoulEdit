//! The plugin's life: what it registers, starts and saves.

use std::convert::Infallible;
use std::path::Path;
use std::sync::{Arc, OnceLock, Weak};
use std::time::{Duration, Instant};

use souledit_commands::identities;
use souledit_commands::log::CommandLog;
use souledit_commands::permissions::{BUILDER, EXTRA, builder};
use souledit_commands::settings::Engine;
use souledit_commands::{ClipboardRoom, RENAMED_TEXTS, State};
use souledit_core::common::state::Fact;
use souledit_core::engine::Settings;
use souledit_world::{Archive, Config, Edits, read_tables};
use soulkit::files::Problem;
use soulkit_server::grants::{self, Grant};
use soulkit_server::register::Names;
use soulkit_server::sdk::prelude::*;
use soulkit_server::sdk::{Concurrent, Owner, data_dir, plugins, scheduler, warn};
use soulkit_server::target::{by_target, default_workers, workers};
use soulkit_server::{PermissionSet, PermissionSets, Soon, Texts, Wait, worlds};

use crate::cui::{self, Mods};
use crate::foreign::{self, Interface};
use crate::input::{self, Commands};
use crate::outline::Drawn;
use crate::preview::Previews;
use crate::purse::Returns;
use crate::server::{Running, Shared};
use crate::{chunks, exchange, players, reload};

/// The memory for all running edits together, in bytes, unless configured.
const DEFAULT_MEMORY: usize = by_target(256 << 20, 32 << 20);

/// The room for clipboards unless configured.
const DEFAULT_CLIPBOARDS: ClipboardRoom = ClipboardRoom {
    memory: by_target(64 << 20, 16 << 20),
    file: by_target(1 << 30, 256 << 20),
};

/// What the WASM build needs for what the server generates.
const GENERATOR: Grant = Grant {
    name: "worldgen.areas",
    without: "common.without.generator",
};

/// What it needs for the backups that the server makes.
pub const BACKUPS: Grant = Grant {
    name: "backups.read",
    without: "common.without.backups",
};

/// What it needs to delete chunks and to bring them back.
pub const CHUNKS: [Grant; 2] = [
    Grant {
        name: "trim.delete",
        without: "common.without.chunks",
    },
    Grant {
        name: "trim.manage",
        without: "common.without.chunks",
    },
];

/// What it needs to hear from other plugins whose places they protect, by the plugin.
const OWNERS: [(&str, Grant); 2] = [
    (
        "soulguard",
        Grant {
            name: "plugins.call.soulguard",
            without: "common.without.soulguard",
        },
    ),
    (
        "soulplots",
        Grant {
            name: "plugins.call.soulplots",
            without: "common.without.soulplots",
        },
    ),
];

/// How many folders above that of the plugin the folder with the backups is looked for: that of the
/// server is two above `plugins/souledit`. The sandbox shows nothing outside of the plugin's own.
const FOLDERS_BELOW_SERVER: usize = by_target(2, 0);

/// Whether the folders of other plugins beside our own can be read. The sandbox shows none of them.
const REACHES_OTHERS: bool = by_target(true, false);

/// The time between a change of a session and its saving, so that many changes make one file.
const SAVE_DELAY: Duration = Duration::from_secs(5);

/// The same for the file of `log.file`.
const LOG_WAIT: Wait = Wait {
    quiet: Duration::from_secs(1),
    most: Duration::from_secs(5),
};

/// The plugin while it is loaded.
#[derive(Debug)]
pub struct SoulEdit {
    pub shared: Arc<Shared>,
}

fn config(engine: &Engine) -> Config {
    let ns = |ms: u32| u64::from(ms) * 1_000_000;
    Config {
        workers: match engine.workers {
            0 => default_workers(),
            count => workers(count as usize),
        },
        memory_bytes: match engine.memory_mb {
            0 => DEFAULT_MEMORY,
            mb => (mb as usize).saturating_mul(1 << 20),
        },
        settings: Settings {
            budget_ns: ns(engine.tick_budget_ms),
            min_budget_ns: ns(engine.min_budget_ms.min(engine.tick_budget_ms)),
            target_tick_ns: ns(engine.target_tick_ms),
            ..Settings::default()
        },
    }
}

impl SoulEdit {
    /// Finds out whether these worlds, which are loaded, are those that had their names before.
    fn look_at(&self, worlds: impl IntoIterator<Item = World>) {
        let known = &self.shared.state.worlds;
        for world in worlds {
            let name = worlds::name(world).zip(worlds::identity(world));
            let Some((name, identity)) = name else {
                continue;
            };
            let news = known.loaded(&name.id, identity, |id| worlds::find(id).is_some());
            self.shared.texts.log(news.as_slice());
        }
        self.save_worlds_soon();
    }

    /// Notes in the background which worlds have had a name.
    pub(crate) fn save_worlds_soon(&self) {
        if let Some(running) = self.shared.running.get() {
            let shared = Arc::clone(&self.shared);
            let save = move || {
                save_worlds(&shared);
                Some(())
            };
            running.edits.work_through(save, drop);
        }
    }
}

/// Notes on the disk which worlds have had a name.
fn save_worlds(shared: &Shared) {
    if let Err(error) = shared.state.worlds.save() {
        shared
            .texts
            .log(&[Problem::failed(identities::FILE, &error)]);
    }
}

impl ConcurrentPlugin for SoulEdit {
    fn load(load: &mut Load<Self, Concurrent>) -> Result<Self> {
        let folder = data_dir()?;
        let server = folder.ancestors().nth(FOLDERS_BELOW_SERVER);
        let server = server.unwrap_or(&folder).to_owned();
        let plugins = folder.parent().filter(|_| REACHES_OTHERS);
        let plugins = plugins.map(Path::to_owned);
        let (state, problems) = State::open(folder, server, DEFAULT_CLIPBOARDS);
        let state = Arc::new(state);
        let wait = Wait {
            quiet: SAVE_DELAY,
            most: SAVE_DELAY,
        };
        let shared = Arc::new_cyclic(|shared: &Weak<Shared>| Shared {
            saving: {
                let shared = Weak::clone(shared);
                Soon::new("A session file", wait, move || {
                    if let Some(shared) = shared.upgrade() {
                        players::save(&shared);
                    }
                    Ok::<_, Infallible>(())
                })
            },
            log: CommandLog::default(),
            logging: {
                let shared = Weak::clone(shared);
                Soon::new("The file of log.file", LOG_WAIT, move || {
                    let shared = shared.upgrade();
                    shared.map_or(Ok(()), |shared| shared.write_log())
                })
            },
            builders: {
                let state = Arc::clone(&state);
                let is_off = move |node: &str| state.settings().permissions.is_off(node);
                let set = PermissionSet {
                    node: BUILDER,
                    brings: builder(),
                };
                PermissionSets::except([set], is_off)
            },
            foreign: Interface::new(&state, shared, plugins),
            names: Arc::new(Names::new(state.roots())),
            state,
            texts: Arc::new(Texts::new("souledit")),
            running: OnceLock::new(),
            drawn: Drawn::default(),
            mods: Mods::default(),
            previews: Previews::default(),
            returns: Returns::default(),
            chunks: chunks::Work::default(),
            archive: Archive::default(),
            web: souledit_web::web(|line| warn!("{line}")),
            started: Instant::now(),
        });
        shared.texts.register_own()?;
        shared.texts.load(load)?;
        shared.texts.rename(RENAMED_TEXTS);
        shared.texts.log(&problems);
        shared.texts.log(&shared.read_texts());
        let commands = Arc::new(Commands(Arc::clone(&shared)));
        shared.names.register(load, &commands)?;
        for (node, _) in EXTRA {
            load.permission(node, PermissionDefault::Op)?;
        }
        input::register(load)?;
        players::register(load)?;
        shared.builders.load(load)?;
        cui::register(load)?;
        exchange::register(load, &shared)?;
        crate::renewed::listen(load)?;
        foreign::register(load, &shared.foreign)?;
        // Before any other plugin orders an edit there.
        load.on::<event::WorldLoad>()
            .priority(Priority::LOWEST)
            .handle(|plugin, _, event| {
                plugin.look_at([World(event.world())]);
                Ok(())
            })?;
        load.on::<event::WorldUnload>()
            .priority(Priority::MONITOR)
            .handle(|plugin, _, event| {
                if let Some(running) = plugin.shared.running.get() {
                    running.edits.leave_world(event.world());
                }
                Ok(())
            })?;
        load.on::<event::ResourcesReloaded>()
            .handle(|plugin, _, _| {
                reload::read_tags(&plugin.shared);
                Ok(())
            })?;
        Ok(SoulEdit { shared })
    }

    fn enable(&self, ctx: &Ctx<'_>) -> Result<()> {
        let tables = read_tables()?;
        let settings = self.shared.state.settings();
        self.shared
            .texts
            .log(&self.shared.state.unknown(&tables.states));
        let folder = data_dir()?.join("temp/edits");
        let with_data = tables.states.with_fact(Fact::BlockEntity).clone();
        self.shared.running.get_or_init(|| {
            let edits = Edits::new(config(&settings.engine), with_data, folder);
            Running::new(tables, edits)
        });
        if let Some(running) = self.shared.running.get() {
            self.shared.state.sessions.know(running.names());
        }
        self.look_at(World::all()?);
        chunks::start(&self.shared);
        self.shared.foreign.look(ctx);
        self.shared
            .foreign
            .selections
            .look(&self.shared.state.sessions);
        tell_missing(&self.shared)?;
        self.shared.builders.look_at_all();
        players::start(&self.shared)
    }

    fn disable(&self, ctx: &Ctx<'_>) -> Result<()> {
        self.shared.builders.finish();
        self.shared.chunks.stop();
        self.shared.state.stop_files();
        self.shared.previews.stop(ctx);
        // Before the edits, or each that ends would let the next one of its plugin begin.
        foreign::stop(&self.shared);
        if let Some(running) = self.shared.running.get() {
            running.edits.stop();
        }
        Returns::stop(&self.shared);
        self.shared.foreign.tell_all(ctx);
        save_worlds(&self.shared);
        self.shared.saving.finish();
        self.shared.logging.finish();
        while !players::save_step(&self.shared) {}
        Ok(())
    }
}

/// Tells the console what the WASM build cannot do without a grant, once all plugins are there.
fn tell_missing(shared: &Arc<Shared>) -> Result<()> {
    if by_target(true, false) {
        return Ok(());
    }
    let shared = Arc::clone(shared);
    scheduler::run_on(Owner::Global, 1, move |_| {
        let plugins = plugins().unwrap_or_default();
        let is_there = |id: &str| plugins.iter().any(|(plugin, _)| plugin == id);
        let owners = OWNERS.iter().filter(|(plugin, _)| is_there(plugin));
        let has_snapshots = !shared.state.settings().snapshots.folder.is_empty();
        let backups = has_snapshots.then_some(&BACKUPS);
        let needed = owners.map(|(_, grant)| grant).chain([&GENERATOR]);
        let needed = needed.chain(backups).chain(&CHUNKS);
        grants::tell_missing(&shared.texts, needed);
        Ok(())
    })?;
    Ok(())
}
