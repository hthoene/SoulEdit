//! A whole plugin on top of the engine, without SoulEdit: `/clearing empty <from> <to>` removes
//! all blocks of a box and keeps them in a file, `/clearing back` brings back the box emptied
//! last, however often.
//!
//! It is built for the native package and for WASM by the quick check, so that this crate never
//! needs something that only SoulEdit has.

use std::fs::File;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use souledit_core::common::pos::{BlockBox, BlockPos, ChunkPos};
use souledit_core::common::section::SectionContent;
use souledit_core::common::shared::{Failure, Shared};
use souledit_core::common::state::{Fact, StateId};
use souledit_core::engine::{End, Progress, RecordError, SessionId, Settings, Summary, Urgency};
use souledit_core::history::{EditInfo, Folder, History, KeepLimits, OldContent};
use souledit_core::op::{ColumnOperation, Fill, Operation, Reach};
use souledit_core::pattern::Single;
use souledit_core::world::OldWorld;
use souledit_world::{Config, Edits, Listener, Order, Start, Tables, Work, read_tables};
use soulkit::command::Sender;
use soulkit_server::sdk::prelude::*;
use soulkit_server::sdk::{self, Concurrent, data_dir, info};
use soulkit_server::{target, worlds};

const PERMISSION: &str = "clearing.use";

/// Backups that are kept.
const KEEP: KeepLimits = KeepLimits {
    age_ms: u64::MAX,
    bytes: 1 << 30,
    edits: 10,
};

struct Clearing(OnceLock<Running>);

/// What there is once the worlds exist.
struct Running {
    edits: Edits,
    tables: Tables,
    backups: Arc<Backups>,
}

/// The folder of the backups. It must not be opened twice, and it is opened in the background.
struct Backups {
    folder: PathBuf,
    open: OnceLock<History<Folder>>,
}

/// Puts back what a clearing has removed.
#[derive(Debug)]
struct Restore {
    old: OldContent<File>,
    failure: OnceLock<Failure>,
}

/// Writes the result to the log.
#[derive(Debug)]
struct Report(&'static str);

impl ColumnOperation for Restore {
    fn bounds(&self) -> BlockBox {
        let nowhere = BlockPos::new(0, 0, 0);
        self.old
            .bounds()
            .unwrap_or_else(|| BlockBox::new(nowhere, nowhere))
    }

    fn chunks(&self) -> Option<Vec<ChunkPos>> {
        Some(self.old.chunks().collect())
    }

    fn reach(&self) -> Reach {
        Reach::NONE
    }

    fn failure(&self) -> Option<&Failure> {
        self.failure.get()
    }

    // Several jobs at once, each with a chunk of its own.
    fn compute(&self, at: ChunkPos, _: &dyn OldWorld, new: &mut [SectionContent]) {
        if let Err(error) = self.old.lay_over(at, new) {
            let _ = self.failure.set(Failure::Backup(error.to_string()));
        }
    }
}

impl Listener for Report {
    fn progress(&mut self, progress: &Progress, _: usize) {
        info!("{}: {} of {}", self.0, progress.done, progress.chunks);
    }

    fn finished(&mut self, summary: &Summary) {
        match &summary.end {
            End::Failed(failure) => info!("{} failed: {failure}", self.0),
            end => info!("{}: {end:?}, {} blocks", self.0, summary.changed),
        }
    }
}

impl Backups {
    /// Touches files.
    fn history(&self) -> Result<&History<Folder>, RecordError> {
        if let Some(history) = self.open.get() {
            return Ok(history);
        }
        // All that use it are orders of the same session, so never two at once.
        let history = History::open(Folder::new(&self.folder))?;
        Ok(self.open.get_or_init(|| history))
    }
}

impl Running {
    fn new() -> Result<Self> {
        let tables = read_tables()?;
        let config = Config {
            workers: target::default_workers(),
            memory_bytes: 32 << 20,
            settings: Settings::default(),
        };
        let with_data = tables.states.with_fact(Fact::BlockEntity).clone();
        Ok(Self {
            edits: Edits::new(config, with_data, data_dir()?.join("temp")),
            tables,
            backups: Arc::new(Backups {
                folder: data_dir()?.join("backups"),
                open: OnceLock::new(),
            }),
        })
    }

    /// Has one edit after another prepared in the background and run.
    fn order(
        &self,
        name: &'static str,
        prepare: impl FnOnce() -> Result<Option<Start>, RecordError> + Send + 'static,
    ) {
        self.edits.submit(Order {
            session: SessionId(0),
            work: Work::Prepare(Box::new(prepare)),
            listener: Box::new(Report(name)),
        });
    }

    fn empty(&self, world: World, bounds: BlockBox) -> Result<()> {
        let name = worlds::name(world).ok_or_else(|| Error::msg("the world is gone"))?;
        let air = self.tables.states.parse("minecraft:air");
        let air = air.map_err(|e| Error::msg(e.to_string()))?;
        let (backups, names) = (Arc::clone(&self.backups), self.tables.clone().into());
        self.order("emptying", move || {
            let info = EditInfo {
                id: 0,
                player: 0,
                time_ms: 0,
                seed: 0,
                bounds,
                world: name.id,
                command: String::new(),
            };
            let recorder = backups.history()?.recorder(info, names, KEEP);
            Ok(Some(Start {
                recorder: Some(Box::new(recorder)),
                ..start(world, fill(bounds, air))
            }))
        });
        Ok(())
    }

    fn bring_back(&self) {
        let (backups, names) = (Arc::clone(&self.backups), self.tables.clone().into());
        self.order("bringing back", move || {
            let history = backups.history()?;
            let Some(last) = history.entries().pop() else {
                return Ok(None);
            };
            let old = history.old_content(last.number, &names)?;
            let world = worlds::find(&old.info().world);
            let failure = OnceLock::new();
            let operation = Operation::Column(Box::new(Restore { old, failure }));
            Ok(world.map(|world| start(world, operation)))
        });
    }
}

fn fill(bounds: BlockBox, state: StateId) -> Operation {
    Operation::Block(Box::new(Fill {
        shape: Arc::new(bounds),
        mask: None,
        pattern: Box::new(Single(state)),
        shared: Arc::new(Shared::default()),
    }))
}

/// A large edit without limits that nobody can refuse.
fn start(world: World, operation: Operation) -> Start {
    Start {
        whose: Sender::Console,
        world: world.0,
        urgency: Urgency::Bulk,
        operation,
        entities: None,
        limit: None,
        generate: true,
        allowed: None,
        forbidden: None,
        breaker: None,
        payment: None,
        recorder: None,
        updates: None,
    }
}

impl ConcurrentPlugin for Clearing {
    fn load(load: &mut Load<Self, Concurrent>) -> Result<Self> {
        load.permission(PERMISSION, PermissionDefault::Op)?;
        let to = Command::<Self, Concurrent>::argument("to", ArgType::BlockPos).executes(
            |this, _, inv| {
                let corner = |name| {
                    let at = inv.block_pos(name)?;
                    Some(BlockPos::new(at.x, at.y, at.z))
                };
                let corners = corner("from").zip(corner("to"));
                if let (Some(running), Some(world), Some((from, to))) =
                    (this.0.get(), inv.world(), corners)
                {
                    running.empty(World(world), BlockBox::new(from, to))?;
                }
                Ok(1)
            },
        );
        let back = Command::<Self, Concurrent>::literal("back").executes(|this, _, _| {
            if let Some(running) = this.0.get() {
                running.bring_back();
            }
            Ok(1)
        });
        load.command(
            Command::literal("clearing")
                .requires(PERMISSION)
                .then(
                    Command::literal("empty")
                        .then(Command::argument("from", ArgType::BlockPos).then(to)),
                )
                .then(back),
        )?;
        load.on::<event::WorldUnload>().handle(|this, _, event| {
            if let Some(running) = this.0.get() {
                running.edits.leave_world(event.world());
            }
            Ok(())
        })?;
        Ok(Self(OnceLock::new()))
    }

    fn enable(&self, _: &Ctx<'_>) -> Result<()> {
        let running = Running::new()?;
        self.0.get_or_init(|| running);
        Ok(())
    }

    fn disable(&self, _: &Ctx<'_>) -> Result<()> {
        if let Some(running) = self.0.get() {
            running.edits.stop();
        }
        Ok(())
    }
}

sdk::export_plugin!(concurrent Clearing);
