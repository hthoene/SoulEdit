//! The server as the sender of a command sees it.

use std::cell::{Cell, OnceCell};
use std::hash::{BuildHasher as _, RandomState};
use std::ops::RangeInclusive;
use std::sync::{Arc, OnceLock};
use std::time::{Instant, SystemTime};

use souledit_commands::common::caller::{Caller, Tables, View, WorldName};
use souledit_commands::common::config::Problem;
use souledit_commands::common::message::Message;
use souledit_commands::common::overrides;
use souledit_commands::history::{self, Steps};
use souledit_commands::mobs::MobKinds;
use souledit_commands::session::{History, Sender, Slot};
use souledit_commands::{About, Host, NewEdit, NewReplay, Recording, Registry, State, Tell, edit};
use souledit_core::common::pos::BlockPos;
use souledit_core::common::state::StateSet;
use souledit_core::engine::{Allowed, Progress, SessionId, Summary, Urgency};
use souledit_core::history as core;
use souledit_core::mask::Mask;
use souledit_core::op::TreePlanner;
use souledit_core::parse::Context;
use souledit_core::trace::{Ray, Sight, trace};
use soulshale_plugin::abi::worlds::{ray_hit, raytrace_flag};
use soulshale_plugin::prelude::*;
use soulshale_plugin::{WorldHandle, info, raw, registry_entries, server, warn};

use crate::common::exec;
use crate::common::texts::Texts;
use crate::outline::Drawn;
use crate::runtime::{Edits, Listener, Order, Start, Work};
use crate::world::{Buffers, LiveWorld, Mobs, Protection, Trees};

/// What all callbacks and background jobs share.
#[derive(Debug)]
pub struct Shared {
    /// Settings and sessions.
    pub state: Arc<State>,
    /// All texts.
    pub texts: Texts,
    /// Known from `enable` on; no command runs earlier.
    pub running: OnceLock<Running>,
    /// Who is shown an outline.
    pub drawn: Drawn,
    /// The beginning of our clock.
    pub started: Instant,
}

/// What needs the server to have started.
#[derive(Debug)]
pub struct Running {
    /// Name and version of the server.
    pub server: String,
    /// Its blocks, biomes and entities.
    pub tables: Tables,
    /// All edits.
    pub edits: Edits,
}

impl Shared {
    /// Writes messages to the log.
    pub fn log_problems(&self, problems: &[Problem]) {
        for problem in problems {
            warn!("{}", self.texts.plain(&problem.message()));
        }
    }

    /// Reads the texts an admin has changed. Touches files.
    pub fn read_texts(&self) -> Vec<Problem> {
        let (changed, mut problems) = overrides::load(&self.state.texts());
        match self.texts.change(&changed) {
            Ok(unknown) => problems.extend(unknown),
            Err(error) => warn!("The changed texts were not taken over: {error}"),
        }
        problems
    }
}

/// Where a [`Server`] is asked.
pub trait Place {
    /// The owner of the sender's world, if we run on it.
    fn owner(&self) -> Option<&Ctx<'_>>;
}

/// Anywhere, such as in the background.
#[derive(Clone, Copy, Debug)]
pub struct Anywhere;

impl Place for Anywhere {
    fn owner(&self) -> Option<&Ctx<'_>> {
        None
    }
}

impl Place for &Ctx<'_> {
    fn owner(&self) -> Option<&Ctx<'_>> {
        Some(self)
    }
}

/// The server for one sender.
#[derive(Clone, Debug)]
pub struct Server<P = Anywhere> {
    /// What all share.
    pub shared: Arc<Shared>,
    /// Who asks.
    pub sender: Sender,
    place: P,
    /// Of the random choices of its edit.
    seed: u64,
    context: OnceCell<Option<Context>>,
}

/// Tells the sender of an edit how it goes.
#[derive(Debug)]
struct Report {
    server: Server,
    outside: bool,
    is_recorded: bool,
    /// Only what went wrong is told, above the hotbar.
    is_quiet: bool,
    tell: Option<Tell>,
}

/// An undo or redo of one or more edits. Each step has a copy.
#[derive(Debug)]
struct Replaying {
    shared: Arc<Shared>,
    /// Who has typed it.
    sender: Sender,
    /// Whose edits.
    slot: Arc<Slot>,
    steps: Steps,
}

/// Tells how the steps of an undo or redo go.
#[derive(Debug)]
struct StepReport(Arc<Replaying>);

/// Tells that a history is deleted.
#[derive(Debug)]
struct ClearReport(Server);

impl Listener for Report {
    fn progress(&mut self, progress: &Progress, waiting: usize) {
        self.server.show_progress(progress, waiting);
    }

    fn finished(&mut self, summary: &Summary) {
        if self.is_quiet {
            if let Some(line) = edit::finished_quietly(summary) {
                self.server.hint(line);
            }
            return;
        }
        let lines = match self.tell.take() {
            Some(tell) => tell.about(summary),
            None => edit::finished(summary, self.outside, self.is_recorded),
        };
        self.server.send(lines);
    }
}

impl Listener for StepReport {
    fn progress(&mut self, progress: &Progress, waiting: usize) {
        self.0.server().show_progress(progress, waiting);
    }

    fn finished(&mut self, summary: &Summary) {
        if let Some(lines) = self.0.steps.finished(summary) {
            self.0.server().send(lines);
        }
    }
}

impl Listener for ClearReport {
    fn progress(&mut self, _: &Progress, _: usize) {}

    fn finished(&mut self, summary: &Summary) {
        self.0.send(history::cleared(&summary.end));
    }
}

impl Replaying {
    fn server(&self) -> Server {
        Server::new(Arc::clone(&self.shared), self.sender, Anywhere)
    }

    /// The edit of the next step. Touches files.
    fn prepare(&self) -> Option<Start> {
        let running = self.shared.running.get()?;
        let history = self.shared.state.sessions.history(&self.slot);
        let found = Cell::new(None);
        let is_loaded = |world: &str| {
            found.set(find_world(world));
            found.get().is_some()
        };
        let replay = self.steps.prepare(history, &running.names(), is_loaded)?;
        let world = found.get()?;
        Some(Start {
            world: world.0,
            urgency: Urgency::Bulk,
            operation: replay.operation,
            entities: replay.entities,
            limit: None,
            generate: self.shared.state.settings().generate_missing,
            // Of the one who has typed it, not of the one whose edits they are.
            allowed: self.server().allowed(world),
            recorder: Some(replay.recorder),
        })
    }
}

impl Running {
    /// The names in the history.
    fn names(&self) -> core::Tables {
        core::Tables {
            states: Arc::clone(&self.tables.states),
            biomes: Arc::clone(&self.tables.biomes),
        }
    }
}

impl<P: Place> Server<P> {
    pub fn new(shared: Arc<Shared>, sender: Sender, place: P) -> Self {
        Self {
            shared,
            sender,
            place,
            seed: random(),
            context: OnceCell::new(),
        }
    }

    /// The same for work that goes on elsewhere.
    pub fn anywhere(&self) -> Server {
        Server::new(Arc::clone(&self.shared), self.sender, Anywhere)
    }

    /// Puts an item into a free slot of the player, first of the hotbar, where it is also taken
    /// into the hand. `false` if there is none.
    pub fn give(&self, item: &str) -> Result<bool> {
        let (Some(ctx), Some(player)) = (self.place.owner(), self.player()) else {
            return Ok(false);
        };
        let player = ctx.player(player.uuid());
        let stack = ItemStack::of(item, 1)?;
        let is_free = |slot: &str| player.slot(slot).map(|stack| stack.is_empty());
        for index in 0..9 {
            let slot = format!("hotbar.{index}");
            if is_free(&slot)? {
                player.set_slot(&slot, &stack)?;
                player.set_selected_slot(index)?;
                return Ok(true);
            }
        }
        for index in 0..27 {
            let slot = format!("inventory.{index}");
            if is_free(&slot)? {
                player.set_slot(&slot, &stack)?;
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Where the sender may change something in a world; `None` for everywhere. Every edit asks.
    fn allowed(&self, world: World) -> Option<Box<dyn Allowed>> {
        let protection = Protection::of(self.player()?.uuid(), world)?;
        let settings = self.shared.state.settings();
        let is_restricted = edit::is_restricted(&settings, |node| self.may(node));
        is_restricted.then(|| Box::new(protection) as _)
    }

    /// Orders an edit. It tells its result itself.
    pub fn start(&self, edit: NewEdit) {
        let (Some(world), Some(running)) = (find_world(&edit.world), self.shared.running.get())
        else {
            return self.send(vec![Message::new("common.edit.world-gone").arg(edit.world)]);
        };
        let is_recorded = edit.recording.is_some();
        let start = Start {
            world: world.0,
            urgency: edit.urgency,
            operation: edit.operation,
            entities: edit.entities,
            limit: edit.limit,
            generate: edit.generate,
            allowed: self.allowed(world),
            recorder: None,
        };
        let work = match edit.recording {
            None => Work::Ready(start),
            Some(recording) => self.recorded(start, edit.world, recording, running.names()),
        };
        let order = Order {
            session: session(self.sender),
            work,
            listener: Box::new(Report {
                server: self.anywhere(),
                outside: edit.outside,
                is_recorded,
                is_quiet: edit.is_quiet,
                tell: edit.tell,
            }),
        };
        // Only clicks are interactive, and they come from the owner of the player's world.
        match self.place.owner() {
            Some(ctx) if edit.urgency == Urgency::Interactive => {
                running.edits.submit_here(order, ctx);
            }
            _ => running.edits.submit(order),
        }
    }

    /// The edit with a recorder. The first one of a session opens the history in the background.
    fn recorded(
        &self,
        start: Start,
        world: String,
        recording: Recording,
        names: core::Tables,
    ) -> Work {
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
        let info = core::EditInfo {
            id: u128::from(random()) << 64 | u128::from(random()),
            player: session(self.sender).0,
            time_ms: now.map_or(0, |now| u64::try_from(now.as_millis()).unwrap_or(u64::MAX)),
            seed: self.seed,
            bounds: recording.bounds,
            world,
            command: recording.command,
        };
        let with = move |history: &History| Start {
            recorder: Some(Box::new(history.recorder(info, names, recording.keep))),
            ..start
        };
        let slot = self.shared.state.sessions.get(self.sender);
        if let Some(history) = slot.history() {
            return Work::Ready(with(history));
        }
        let shared = Arc::clone(&self.shared);
        Work::Prepare(Box::new(move || {
            let history = shared.state.sessions.history(&slot)?;
            Ok(Some(with(&history)))
        }))
    }

    /// Orders an undo or redo, one step for each edit. They run among the edits of the one whose
    /// they are.
    pub fn replay(&self, replay: NewReplay) {
        let Some(running) = self.shared.running.get() else {
            return;
        };
        let all = Arc::new(Replaying {
            shared: Arc::clone(&self.shared),
            sender: self.sender,
            slot: self.shared.state.sessions.get(replay.whose),
            steps: Steps::new(replay.direction, replay.times),
        });
        for _ in 0..replay.times {
            let step = Arc::clone(&all);
            running.edits.submit(Order {
                session: session(replay.whose),
                work: Work::Prepare(Box::new(move || Ok(step.prepare()))),
                listener: Box::new(StepReport(Arc::clone(&all))),
            });
        }
    }

    /// Orders that the history of a session is deleted after its edits so far.
    pub fn clear_history(&self, whose: Sender) {
        let Some(running) = self.shared.running.get() else {
            return;
        };
        let shared = Arc::clone(&self.shared);
        let slot = shared.state.sessions.get(whose);
        running.edits.submit(Order {
            session: session(whose),
            work: Work::Prepare(Box::new(move || {
                shared.state.sessions.history(&slot)?.clear()?;
                Ok(None)
            })),
            listener: Box::new(ClearReport(self.anywhere())),
        });
    }

    fn show_progress(&self, progress: &Progress, waiting: usize) {
        self.hint(edit::progress(progress, waiting));
    }

    /// Shows a player a line above the hotbar.
    pub fn hint(&self, line: Message) {
        if let Some(player) = self.player() {
            // Fails only when the player has left.
            let _ = player.action_bar(self.shared.texts.text(line));
        }
    }

    /// Answers the sender. What command blocks and entities get goes to the log.
    pub fn send(&self, lines: Vec<Message>) {
        for line in lines {
            if let Sender::Player(uuid) = self.sender {
                let player = Player::new(Uuid::from_u128(uuid));
                // Fails only when the player has left.
                let _ = player.send(self.shared.texts.text(line));
            } else {
                info!("{}", self.shared.texts.plain(&line));
            }
        }
    }

    fn player(&self) -> Option<Player> {
        match self.sender {
            Sender::Player(uuid) => Some(Player::new(Uuid::from_u128(uuid))),
            _ => None,
        }
    }
}

impl<P: Place> Caller for Server<P> {
    fn position(&self) -> Option<BlockPos> {
        if let Sender::Block(_, [x, y, z]) = self.sender {
            return Some(BlockPos::new(x, y, z));
        }
        let at = self.player()?.position().ok()?.pos;
        Some(block(at))
    }

    fn view(&self) -> Option<View> {
        let at = self.player()?.position().ok()?;
        Some(View {
            yaw: at.yaw,
            pitch: at.pitch,
        })
    }

    fn worlds(&self) -> Vec<WorldName> {
        let worlds = World::all().unwrap_or_default();
        worlds.into_iter().filter_map(name).collect()
    }

    fn context(&self) -> Option<&Context> {
        let context = self.context.get_or_init(|| {
            let tables = &self.shared.running.get()?.tables;
            let session = self.shared.state.sessions.get(self.sender);
            let world = session.with(|session| session.world.clone());
            let world = world.or_else(|| self.world()).unwrap_or_default();
            Some(session.with(|session| session.context(tables, &world, self.seed)))
        });
        context.as_ref()
    }
}

/// A random number. The standard library draws the keys of its hashers at random.
fn random() -> u64 {
    RandomState::new().hash_one(())
}

/// The loaded world with this dimension.
fn find_world(id: &str) -> Option<World> {
    let mut worlds = World::all().ok()?.into_iter();
    worlds.find(|&world| name(world).is_some_and(|found| found.id == id))
}

/// A number for each sender. Those of players and entities are their UUIDs, which are random;
/// the console and command blocks get what no UUID in use looks like.
fn session(sender: Sender) -> SessionId {
    SessionId(match sender {
        Sender::Console => u128::MAX,
        Sender::Player(uuid) | Sender::Entity(uuid) => uuid,
        Sender::Block(world, [x, y, z]) => {
            let bits =
                |part: i32, count: u32| u128::from(part.cast_unsigned()) & ((1 << count) - 1);
            u128::from(world) << 64 | bits(x, 26) << 38 | bits(y, 12) << 26 | bits(z, 26)
        }
    })
}

/// A world by the number `input` makes of it for command blocks.
#[allow(
    clippy::cast_possible_truncation,
    reason = "the number holds two of 32 bits"
)]
fn handle(world: u64) -> WorldHandle {
    WorldHandle {
        index: (world >> 32) as u32,
        generation: world as u32,
    }
}

/// The id of a loaded world.
pub fn world_id(world: WorldHandle) -> Option<String> {
    name(World(world)).map(|world| world.id)
}

fn name(world: World) -> Option<WorldName> {
    let names = raw::strings(|name| {
        world.info(|info| {
            name(&info.dimension);
            name(&info.folder);
        })
    });
    let [id, folder] = names.ok()?.try_into().ok()?;
    Some(WorldName { id, folder })
}

/// The block a position is in.
#[allow(
    clippy::cast_possible_truncation,
    reason = "a cast to a smaller number stops at its limits"
)]
pub fn block(at: Vec3) -> BlockPos {
    BlockPos::new(
        at.x.floor() as i32,
        at.y.floor() as i32,
        at.z.floor() as i32,
    )
}

impl<P: Place> Host for Server<P> {
    fn about(&self) -> About {
        About {
            version: env!("CARGO_PKG_VERSION"),
            format: exec::FORMAT,
            server: self
                .shared
                .running
                .get()
                .map(|running| running.server.clone())
                .unwrap_or_default(),
        }
    }

    fn may(&self, node: &str) -> bool {
        // The console may do everything, and so may command blocks once they are switched on.
        self.player()
            .is_none_or(|player| player.has_permission(node).unwrap_or(false))
    }

    fn world(&self) -> Option<String> {
        let world = match self.sender {
            Sender::Block(world, _) => handle(world),
            _ => self.player()?.position().ok()?.world,
        };
        world_id(world)
    }

    fn now_ms(&self) -> u64 {
        u64::try_from(self.shared.started.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    fn tick_ms(&self) -> Option<f64> {
        server::stats().ok().map(|stats| stats.mspt)
    }

    fn ids(&self, registry: Registry) -> Vec<String> {
        registry_entries(match registry {
            Registry::Blocks => "minecraft:block",
            Registry::Items => "minecraft:item",
        })
        .unwrap_or_default()
    }

    fn target(&self, range: u32) -> Option<BlockPos> {
        let (ctx, player) = (self.place.owner()?, self.player()?);
        let at = player.position().ok()?;
        let view = View {
            yaw: at.yaw,
            pitch: at.pitch,
        };
        let [x, y, z] = view.vector().map(|n| n * f64::from(range));
        let to = Vec3 {
            x: at.eye.x + x,
            y: at.eye.y + y,
            z: at.eye.z + z,
        };
        let flags = raytrace_flag::BLOCKS | raytrace_flag::OUTLINE;
        let world = ctx.world(at.world);
        let hit = world.raytrace(at.eye, to, flags, player.uuid()).ok()?;
        (hit.kind == ray_hit::BLOCK).then(|| BlockPos::new(hit.block.x, hit.block.y, hit.block.z))
    }

    fn sight(&self, range: u32, mask: &dyn Mask) -> Option<Sight> {
        let (ctx, player) = (self.place.owner()?, self.player()?);
        let at = player.position().ok()?;
        let view = View {
            yaw: at.yaw,
            pitch: at.pitch,
        };
        let ray = Ray {
            eye: [at.eye.x, at.eye.y, at.eye.z],
            direction: view.vector(),
            range: f64::from(range),
        };
        // No mask of a view looks at block entities.
        let (without_data, mut buffers) = (StateSet::new(), Buffers::default());
        // And a chunk that is not loaded ends it.
        let arrivals = Arc::default();
        let mut world =
            LiveWorld::new(ctx, at.world, &without_data, &mut buffers, &arrivals).ok()?;
        trace(&ray, mask, &mut world).ok()?
    }

    fn held(&self) -> Option<String> {
        let (ctx, player) = (self.place.owner()?, self.player()?);
        let held = ctx.player(player.uuid()).slot("weapon.mainhand").ok()?;
        // An empty hand has no kind.
        held.kind().ok()?.name().ok()
    }

    fn is_sneaking(&self) -> bool {
        let (Some(ctx), Some(player)) = (self.place.owner(), self.player()) else {
            return false;
        };
        ctx.player(player.uuid()).sneaking().unwrap_or(false)
    }

    fn trees(&self) -> Option<Arc<dyn TreePlanner>> {
        Some(Arc::new(Trees))
    }

    fn mob_kinds(&self) -> Option<Arc<dyn MobKinds>> {
        Some(Arc::new(Mobs))
    }

    fn heights(&self, world: &str) -> Option<RangeInclusive<i32>> {
        let mut heights = None;
        let info = find_world(world)?.info(|info| {
            let height = i32::try_from(info.height).unwrap_or(0);
            heights = Some(info.min_y..=info.min_y.saturating_add(height) - 1);
        });
        info.ok().and(heights)
    }

    fn player(&self, name: &str) -> Option<Sender> {
        let player = Player::find(name).ok()?;
        Some(Sender::Player(player.uuid().to_u128()))
    }

    fn waiting(&self, whose: Sender) -> usize {
        let running = self.shared.running.get();
        running.map_or(0, |running| running.edits.waiting(session(whose)))
    }

    fn cancel(&self, whose: Sender) -> Option<usize> {
        self.shared.running.get()?.edits.cancel(session(whose))
    }

    fn reload_texts(&self) -> Vec<Problem> {
        self.shared.read_texts()
    }
}
