//! The server as the sender of a command sees it.

use std::cell::{Cell, OnceCell};
use std::hash::{BuildHasher as _, RandomState};
use std::io;
use std::ops::RangeInclusive;
use std::panic::{self, AssertUnwindSafe};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, RwLock};
use std::thread;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use souledit_commands::blocks::{disallowed, narrow};
use souledit_commands::global_mask::KeptOut;
use souledit_commands::history::{self, Steps};
use souledit_commands::log::CommandLog;
use souledit_commands::mobs::MobKinds;
use souledit_commands::session::{History, Sender, Session, Slot};
use souledit_commands::settings::Spot;
use souledit_commands::web::Web;
use souledit_commands::{
    Activity, ChunkFacts, Command, Hand, Handler, Host, Look, Move, NewEdit, NewReplay, Next, Own,
    PlayerNames, Recording, Registry, RunningEdit, SoulEdit, State, Task, Tell, edit,
};
use souledit_core::common::context::{BlockContent, NoBlock};
use souledit_core::common::pos::{BlockPos, ChunkPos};
use souledit_core::common::state::{Fact, StateId, StateSet};
use souledit_core::engine::{
    Allowed, Forbidden, Payment, Progress, Rehearsal, SessionId, Summary, Urgency,
};
use souledit_core::history as core;
use souledit_core::mask::Mask;
use souledit_core::op::{Terrain, TreePlanner};
use souledit_core::snapshot::{ServerBackups, Zone};
use souledit_core::trace::{Ray, Sight, trace};
use souledit_core::upgrade::Upgrade;
use souledit_world::{
    Archive, Buffers, Edits, Generator, Listener, LiveWorld, Order, Protection, Start, Tables,
    Trees, Upgrader, Work, block_data,
};
use soulkit::command::caller::{About, Caller, OnlinePlayer, View, WorldName};
use soulkit::files::Problem;
use soulkit::message::{Message, Tone};
use soulkit::report::{AboutServer, Troubles};
use soulkit::selection::Selection;
use soulkit_server::register::Names;
use soulkit_server::register::Source;
use soulkit_server::sdk::abi::worlds::{ray_hit, raytrace_flag};
use soulkit_server::sdk::prelude::*;
use soulkit_server::sdk::services::{self, Contract};
use soulkit_server::sdk::{
    Concurrent, Owner, WorldHandle, error, info, registry_entries, registry_tags, scheduler,
    server, warn,
};
use soulkit_server::target::by_target;
use soulkit_server::{PermissionSets, Reply, Soon, Texts, Who, clock, trouble, who, worlds};

use crate::chunks;
use crate::cui::{self, Mods};
use crate::exchange;
use crate::facts;
use crate::foreign::Interface;
use crate::input::{Commands, carry_out};
use crate::items;
use crate::mobs::Mobs;
use crate::outline::Drawn;
use crate::plugin::BACKUPS;
use crate::preview::Previews;
use crate::purse::{self, Paying, PriceLists, Returns};

/// What all callbacks and background jobs share.
#[derive(Debug)]
pub struct Shared {
    /// Settings and sessions.
    pub state: Arc<State>,
    /// The first words of our commands.
    pub names: Arc<Names<SoulEdit, Handler>>,
    /// Saves the sessions that have changed.
    pub saving: Soon,
    /// The commands on their way to the file of `log.file`.
    pub log: CommandLog,
    /// Brings them there.
    pub logging: Soon,
    /// All texts.
    pub texts: Arc<Texts>,
    /// Known from `enable` on; no command runs earlier.
    pub running: OnceLock<Running>,
    /// Who is shown an outline.
    pub drawn: Drawn,
    /// Whose client draws selections by itself.
    pub mods: Mods,
    /// Who is shown what the next click with a brush does.
    pub previews: Previews,
    /// Who has the permissions of builders.
    pub builders: PermissionSets,
    /// Items on their way back to players.
    pub returns: Returns,
    /// Deletes chunks.
    pub chunks: chunks::Work,
    /// The backups of the server, for the WASM build.
    pub archive: Archive,
    /// Talks to servers in the web, if this build can.
    pub web: Option<Arc<dyn Web>>,
    /// What other plugins order.
    pub foreign: Interface,
    /// The beginning of our clock.
    pub started: Instant,
}

/// What needs the server to have started.
#[derive(Debug)]
pub struct Running {
    /// The server's blocks, biomes and entities, replaced as a whole when data packs are reloaded.
    tables: RwLock<Tables>,
    /// How often that has happened.
    reloads: AtomicU64,
    /// What blocks cost.
    pub prices: PriceLists,
    /// All edits.
    pub edits: Edits,
    /// The time zone of the server.
    zone: Zone,
}

impl Shared {
    /// The payment of an edit. The first one takes a few milliseconds.
    pub fn pay(self: &Arc<Self>, pays: Option<(Paying, bool)>) -> Option<(Payment, core::Paid)> {
        let running = self.running.get()?;
        pays.map(|(pays, drops)| pays.edit(self, running, drops))
    }

    /// Milliseconds of a clock that never goes back.
    pub fn now_ms(&self) -> u64 {
        u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    /// Notes for the placeholders what an edit has changed, and for a report why it has failed.
    pub fn has_changed(&self, whose: Sender, summary: &Summary) {
        if let Some(problem) = edit::problem(summary) {
            trouble::note("an edit", &problem);
        }
        if let Some(slot) = self.state.sessions.ready(whose) {
            slot.has_changed(summary.changed);
        }
    }

    /// An undo or redo of an edit of this session, which `find` looks up, and its world. It may
    /// change everything. `pays` answers how it is paid, `forbidden` what a redo leaves out; an
    /// undo only brings back what was there. Touches files.
    pub fn replayed(
        self: &Arc<Self>,
        slot: &Slot,
        find: impl FnOnce(
            Result<History, core::HistoryError>,
            &core::Tables,
            &dyn Fn(&str) -> Option<Message>,
        ) -> Option<core::Replay>,
        pays: impl FnOnce(&core::Replay) -> Option<Paying>,
        forbidden: impl FnOnce() -> Option<Arc<Forbidden>>,
    ) -> Result<Option<(Start, World)>, core::HistoryError> {
        let Some(running) = self.running.get() else {
            return Ok(None);
        };
        let history = self.state.sessions.history(slot);
        let found = Cell::new(None);
        let missing = |key: &str| {
            let known = &self.state.worlds;
            found.set(known.id(key).as_deref().and_then(worlds::find));
            found.get().is_none().then(|| known.missing(key))
        };
        let replay = find(history, &running.names(), &missing);
        let Some((replay, world)) = replay.zip(found.get()) else {
            return Ok(None);
        };
        let forbidden = replay.is_redo().then(forbidden).flatten();
        let payment = purse::replay(self, running, pays(&replay), &replay)?;
        let start = Start {
            whose: slot.sender(),
            world: world.0,
            urgency: Urgency::Bulk,
            operation: replay.operation,
            entities: replay.entities,
            limit: None,
            generate: self.state.settings().chunks.generate_missing,
            allowed: None,
            forbidden,
            breaker: None,
            payment,
            recorder: Some(replay.recorder),
            updates: None,
        };
        Ok(Some((start, world)))
    }

    /// The blocks that somebody with these permissions may not place.
    pub fn forbidden(&self, may: impl Fn(&str) -> bool) -> Option<Arc<Forbidden>> {
        let settings = self.state.settings();
        if settings.blocks.disallowed.is_empty() {
            return None;
        }
        let states = self.running.get()?.tables().states;
        Forbidden::new(disallowed(&settings, &states, may), states)
    }

    /// How the backups of the server are reached in a world.
    fn server_backups(&self, world: World) -> ServerBackups {
        if by_target(true, false) {
            ServerBackups::InFolder
        } else if BACKUPS.is_missing() {
            ServerBackups::NotGranted
        } else {
            ServerBackups::Readable(self.archive.of(world_id(world.0)))
        }
    }

    /// Brings the commands that wait into the file of `log.file`. Touches files.
    pub fn write_log(&self) -> io::Result<()> {
        if let Some(file) = self.state.command_log() {
            return self.log.write(&file);
        }
        // It has been switched off meanwhile.
        self.log.clear();
        Ok(())
    }

    /// Does what follows a change of the settings that has not come with `/souledit reload`.
    pub fn settings_changed(self: &Arc<Self>) {
        let mut problems = self.follow_settings();
        if let Some(running) = self.running.get() {
            problems.extend(self.state.unknown(&running.tables().states));
        }
        self.texts.log(&problems);
        self.change_names();
    }

    /// Does what follows every change of the settings, however it came. Touches files.
    fn follow_settings(&self) -> Vec<Problem> {
        self.state.settings_changed();
        // They may let another plugin in or shut one out, or switch permissions off.
        self.foreign.look_soon();
        self.builders.look_at_all();
        self.read_texts()
    }

    /// Answers to the names of commands the settings want.
    fn change_names(self: &Arc<Self>) {
        let shared = Arc::clone(self);
        let change = move |ctx: &Ctx<'_>| {
            let commands = Arc::new(Commands(Arc::clone(&shared)));
            let roots = shared.state.roots();
            shared
                .names
                .change::<crate::plugin::SoulEdit, Concurrent>(ctx, roots, &commands)
        };
        if let Err(e) = scheduler::run_on(Owner::Global, 0, change) {
            trouble::note("changing the names of commands", &e);
            error!("The names of the commands cannot be changed: {e}");
        }
    }

    /// Reads the texts an admin has changed and takes the colours of the settings. Touches files.
    pub fn read_texts(&self) -> Vec<Problem> {
        let settings = self.state.settings();
        self.texts.use_palette(settings.colors.palette());
        self.texts.use_name(&settings.messages.prefix);
        self.texts
            .use_default_language(&settings.messages.default_language);
        self.texts.read(&self.state.texts())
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
    /// Where answers to the command go that this is about.
    reply: Option<Reply>,
    place: P,
    /// Of the random choices of its edit.
    seed: Cell<u64>,
    own: OnceCell<Own>,
}

/// Tells the sender of an edit how it goes.
#[derive(Debug)]
struct Report {
    server: Server,
    outside: bool,
    is_recorded: bool,
    /// Only what went wrong is told, as an answer to a click.
    is_quiet: bool,
    tell: Option<Tell>,
    kept_out: KeptOut,
    then: Option<Move>,
}

/// An undo or redo of one or more edits. Each step has a copy.
#[derive(Debug)]
struct Replaying {
    shared: Arc<Shared>,
    /// Who has typed it.
    sender: Sender,
    reply: Option<Reply>,
    /// Whose edits.
    whose: Sender,
    slot: Arc<Slot>,
    steps: Steps,
}

/// Tells how the steps of an undo or redo go.
#[derive(Debug)]
struct StepReport(Arc<Replaying>);

/// Tells nothing about what comes before a task: that speaks for itself.
#[derive(Debug)]
struct Silent;

/// Tells that a history is deleted.
#[derive(Debug)]
struct ClearReport(Server);

impl Listener for Report {
    fn progress(&mut self, progress: &Progress, waiting: usize) {
        self.server.show_progress(progress, waiting);
    }

    fn finished(&mut self, summary: &Summary) {
        self.server.shared.has_changed(self.server.sender, summary);
        let then = self.then.take();
        if let Some(there) = then.filter(|_| edit::is_complete(summary)) {
            self.server.go_later(there);
        }
        if self.is_quiet {
            let told = edit::finished_quietly(summary);
            let kept_out = || self.kept_out.told(summary);
            let tell = || self.tell.take()?.about(summary).pop();
            if let Some(line) = told.or_else(kept_out).or_else(tell) {
                self.server.tell_click(line);
            }
            self.server.tell_selection();
            return;
        }
        let mut lines = match self.tell.take() {
            Some(tell) => tell.about(summary),
            None => edit::finished(summary, self.outside, self.is_recorded),
        };
        lines.extend(self.kept_out.told(summary));
        self.server.send(lines);
        // What tells the result may have changed the selection.
        self.server.tell_selection();
        // A new clipboard, or files that nobody uses any more.
        self.server.shared.saving.ask();
    }
}

impl Listener for StepReport {
    fn progress(&mut self, progress: &Progress, waiting: usize) {
        self.0.server().show_progress(progress, waiting);
    }

    fn finished(&mut self, summary: &Summary) {
        self.0.shared.has_changed(self.0.whose, summary);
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

impl Listener for Silent {
    fn progress(&mut self, _: &Progress, _: usize) {}

    fn finished(&mut self, _: &Summary) {}
}

impl Replaying {
    fn server(&self) -> Server {
        Server {
            reply: self.reply.clone(),
            ..Server::new(Arc::clone(&self.shared), self.sender, Anywhere)
        }
    }

    /// The edit of the next step. Touches files.
    fn prepare(&self) -> Option<Start> {
        let deleted = &self.shared.state.deleted;
        let replayed = self.shared.replayed(
            &self.slot,
            |history, names, missing| self.steps.prepare(history, names, deleted, missing),
            |_| self.server().pays(),
            || self.server().forbidden(),
        );
        let (start, world) = replayed.unwrap_or_else(|error| {
            self.steps.failed(&error);
            None
        })?;
        Some(Start {
            // Of the one who has typed it, not of the one whose edits they are.
            allowed: self.server().allowed(world),
            ..start
        })
    }
}

impl Running {
    /// With what the server knows at its start.
    pub fn new(tables: Tables, edits: Edits) -> Self {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let now = i64::try_from(now.as_secs()).unwrap_or(i64::MAX);
        Self {
            tables: RwLock::new(tables),
            reloads: AtomicU64::new(0),
            prices: PriceLists::default(),
            edits,
            zone: Zone::of_clock(now, |at| clock::offset(at.saturating_mul(1000))),
        }
    }

    /// The server's blocks, biomes and entities as they are now, for once per command or click.
    /// Whoever keeps them does not see later tags.
    pub fn tables(&self) -> Tables {
        let tables = self.tables.read().unwrap_or_else(PoisonError::into_inner);
        tables.clone()
    }

    /// The data packs have been reloaded. Gives the number of this reload.
    pub fn reloaded(&self) -> u64 {
        self.reloads.fetch_add(1, Relaxed) + 1
    }

    /// Whether no other reload has followed.
    pub fn is_latest(&self, reload: u64) -> bool {
        self.reloads.load(Relaxed) == reload
    }

    /// Puts the tables read after a reload in their place, unless another one has followed. Edits go
    /// on with those they have begun with.
    pub fn replace_tables(&self, tables: Tables, reload: u64) {
        let mut now = self.tables.write().unwrap_or_else(PoisonError::into_inner);
        if self.is_latest(reload) {
            *now = tables;
        }
    }

    /// The names in the history.
    pub fn names(&self) -> core::Tables {
        core::Tables {
            upgrade: Some(self.upgrade()),
            ..self.tables().into()
        }
    }

    /// Who upgrades content of older versions of the game.
    fn upgrade(&self) -> Arc<dyn Upgrade> {
        Arc::new(Upgrader(Some(self.edits.clone())))
    }
}

impl Server {
    /// Takes the player where they shall go, as soon as their world has time for it.
    fn go_later(&self, there: Move) {
        let Some(player) = self.player() else {
            return;
        };
        let (shared, sender) = (Arc::clone(&self.shared), self.sender);
        // Fails only when the player has left.
        let _ = scheduler::owner_of_entity(player.uuid()).and_then(|owner| {
            scheduler::run_on(owner, 0, move |ctx| {
                Server::new(shared, sender, ctx).go(there)
            })
        });
    }
}

impl<P: Place> Server<P> {
    pub fn new(shared: Arc<Shared>, sender: Sender, place: P) -> Self {
        Self {
            shared,
            sender,
            reply: None,
            place,
            seed: Cell::new(random()),
            own: OnceCell::new(),
        }
    }

    /// The same for a command somebody typed: an RCON client reads all answers to it, as long as
    /// this or a copy for elsewhere is there.
    pub fn answering(shared: Arc<Shared>, source: &Source, place: P) -> Self {
        let reply = Some(source.reply(&shared.texts));
        Self {
            reply,
            ..Self::new(shared, source.sender, place)
        }
    }

    /// The same for work that goes on elsewhere.
    pub fn anywhere(&self) -> Server {
        Server {
            reply: self.reply.clone(),
            ..Server::new(Arc::clone(&self.shared), self.sender, Anywhere)
        }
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

    /// Takes the player where they shall go.
    pub fn go(&self, there: Move) -> Result<()> {
        let Move {
            world,
            to,
            flies,
            told,
        } = there;
        let (Some(ctx), Some(player)) = (self.place.owner(), self.player()) else {
            return Ok(());
        };
        let Some(world) = worlds::find(&world) else {
            self.send(vec![
                Message::new("common.edit.world-gone")
                    .arg(world)
                    .tone(Tone::Error),
            ]);
            return Ok(());
        };
        let from = player.position()?;
        let body = ctx.entity(player.uuid());
        if body.vehicle()?.is_some() {
            body.dismount()?;
        }
        let to = Location {
            world: world.0,
            pos: Vec3 {
                x: f64::from(to.x) + 0.5,
                y: f64::from(to.y),
                z: f64::from(to.z) + 0.5,
            },
            yaw: from.yaw,
            pitch: from.pitch,
        };
        player.move_to(&to)?;
        if flies {
            ctx.player(player.uuid()).set_flying(true)?;
        }
        self.send(told.into_iter().collect());
        Ok(())
    }

    /// The same as an edit takes it. Every edit asks.
    fn allowed(&self, world: World) -> Option<Box<dyn Allowed>> {
        Some(Box::new(self.protection(world)?))
    }

    /// The blocks that the sender may not place.
    pub fn forbidden(&self) -> Option<Arc<Forbidden>> {
        self.shared.forbidden(|node| self.may(node))
    }

    /// Where the sender may change something in a world; `None` for everywhere.
    pub fn protection(&self, world: World) -> Option<Protection> {
        let protection = Protection::of(self.player()?.uuid(), world)?;
        let settings = self.shared.state.settings();
        let session = self.shared.state.sessions.get(self.sender);
        let chosen = session.with(|session| session.passes_regions);
        let is_restricted = edit::is_restricted(&settings, chosen, |node| self.may(node));
        is_restricted.then_some(protection)
    }

    /// Orders an edit. It tells its result itself.
    pub fn start(&self, edit: NewEdit) {
        let (Some(world), Some(running)) = (worlds::find(&edit.world), self.shared.running.get())
        else {
            return self.send(vec![
                Message::new("common.edit.world-gone")
                    .arg(edit.world)
                    .tone(Tone::Error),
            ]);
        };
        let is_recorded = edit.recording.is_some();
        let start = Start {
            whose: self.sender,
            world: world.0,
            urgency: edit.urgency,
            operation: edit.operation,
            entities: edit.entities,
            limit: edit.limit,
            generate: edit.generate,
            allowed: self.allowed(world),
            forbidden: self.forbidden(),
            breaker: self
                .player()
                .filter(|_| edit.drops)
                .map(|player| player.uuid().to_u128()),
            payment: None,
            recorder: None,
            updates: edit.updates,
        };
        let pays = self.pays().map(|pays| (pays, edit.drops));
        let work = match edit.recording {
            None if pays.is_none() => Work::Ready(Box::new(start)),
            None => self.unrecorded(start, pays),
            Some(recording) => self.recorded(start, &edit.world, recording, running.names(), pays),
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
                kept_out: edit.kept_out,
                then: edit.then,
            }),
        };
        // Only clicks and the glass of `/up` are interactive, and they come from the owner of the
        // player's world.
        match self.place.owner() {
            Some(ctx) if edit.urgency == Urgency::Interactive => {
                running.edits.submit_here(order, ctx);
            }
            _ => running.edits.submit(order),
        }
    }

    /// Finds out what an edit would change if it were ordered now.
    pub fn rehearse(&self, edit: NewEdit, rehearsal: Rehearsal) {
        let (Some(world), Some(running)) = (worlds::find(&edit.world), self.shared.running.get())
        else {
            return;
        };
        let start = Start {
            whose: self.sender,
            world: world.0,
            urgency: edit.urgency,
            operation: edit.operation,
            entities: None,
            limit: edit.limit,
            generate: false,
            allowed: self.allowed(world),
            forbidden: self.forbidden(),
            breaker: None,
            payment: None,
            recorder: None,
            updates: None,
        };
        let work = match self.pays() {
            None => Work::Ready(Box::new(start)),
            Some(pays) => {
                let shared = Arc::clone(&self.shared);
                Work::Prepare(Box::new(move || {
                    let running = shared.running.get();
                    let payment = running.map(|r| pays.rehearsal(&shared, r, edit.drops));
                    Ok(Some(Start { payment, ..start }))
                }))
            }
        };
        running
            .edits
            .rehearse(session(self.sender), work, rehearsal);
    }

    /// The edit without a recorder. Its prices may have to be made out first, in the background.
    fn unrecorded(&self, start: Start, pays: Option<(Paying, bool)>) -> Work {
        let shared = Arc::clone(&self.shared);
        Work::Prepare(Box::new(move || {
            let payment = shared.pay(pays).map(|(payment, _)| payment);
            Ok(Some(Start { payment, ..start }))
        }))
    }

    /// The edit with a recorder. The first one of a session opens the history in the background.
    fn recorded(
        &self,
        start: Start,
        world: &str,
        recording: Recording,
        names: core::Tables,
        pays: Option<(Paying, bool)>,
    ) -> Work {
        let info = core::EditInfo {
            id: u128::from(random()) << 64 | u128::from(random()),
            player: session(self.sender).0,
            time_ms: unix_ms(),
            seed: self.seed.get(),
            bounds: recording.bounds,
            world: self.shared.state.worlds.key(world),
            command: recording.command,
        };
        let is_paid = pays.is_some();
        let shared = Arc::clone(&self.shared);
        let with = move |history: &History| {
            let (payment, paid) = shared.pay(pays).unzip();
            let recorder = history.recorder(info, names, recording.keep).paid(paid);
            Start {
                payment,
                recorder: Some(Box::new(recorder)),
                ..start
            }
        };
        let slot = self.shared.state.sessions.get(self.sender);
        if let Some(history) = slot.history().filter(|_| !is_paid) {
            return Work::Ready(Box::new(with(history)));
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
            reply: self.reply.clone(),
            whose: replay.whose,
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

    /// Works through a task in the background, now or after the sender's edits so far.
    pub fn work(&self, task: Box<dyn Task>, after_edits: bool) {
        let Some(running) = self.shared.running.get() else {
            return;
        };
        let (edits, server) = (running.edits.clone(), self.anywhere());
        let tell = move |(lines, next): (Vec<Message>, Option<Next>)| {
            server.send(lines);
            server.shared.saving.ask();
            server.tell_selection();
            let carried_out = next.map(|next| carry_out(&server, next(&server)));
            if let Some(Err(e)) = carried_out {
                trouble::note("going on after a task", &e);
                error!("A command could not go on after its task: {e}");
            }
        };
        let shown = self.anywhere();
        let begin = move || {
            // A task waits before it has begun, so whoever waits for a server keeps no edit back.
            if task.waits() {
                wait_then(task, shown, move |task, shown| {
                    work_through(&edits, task, shown, tell);
                });
            } else {
                work_through(&edits, task, shown, tell);
            }
        };
        if !after_edits {
            return begin();
        }
        running.edits.submit(Order {
            session: session(self.sender),
            work: Work::Prepare(Box::new(move || {
                begin();
                Ok(None)
            })),
            listener: Box::new(Silent),
        });
    }

    /// Tells a selection that has changed in the background.
    fn tell_selection(&self) {
        let slot = self.shared.state.sessions.get(self.sender);
        if let Err(error) = exchange::changed(&self.shared, &slot, None) {
            warn!("The client mod for outlines cannot be told: {error}");
        }
    }

    /// Shows how far something is that is no edit and has begun so many seconds ago.
    fn show_work(&self, line: &Message, seconds: u64) {
        let settings = &self.shared.state.settings().progress;
        if settings.show && seconds >= u64::from(settings.after_seconds) {
            self.hint(line);
        }
    }

    fn show_progress(&self, progress: &Progress, waiting: usize) {
        let settings = &self.shared.state.settings().progress;
        let from_ns = u64::from(settings.after_seconds) * 1_000_000_000;
        if settings.show && progress.running_ns >= from_ns {
            self.hint(&edit::progress(progress, waiting));
        }
    }

    /// Tells what a click has done, where the settings want it.
    pub fn tell_click(&self, line: Message) {
        match self.shared.state.settings().messages.clicks {
            Spot::Hotbar => self.hint(&line),
            Spot::Chat => self.send(vec![line]),
        }
    }

    /// Shows a player a line above the hotbar.
    fn hint(&self, line: &Message) {
        if let Some(player) = self.player() {
            // Fails only when the player has left.
            let text = self.shared.texts.text(line, Some(player.uuid()));
            let _ = player.action_bar(text);
        }
    }

    /// Answers the sender. What command blocks and entities get goes to the log.
    pub fn send(&self, lines: Vec<Message>) {
        match &self.reply {
            Some(reply) => reply.send(lines),
            None => self.shared.texts.send(self.sender, lines),
        }
    }

    fn who(&self) -> Who<'_> {
        Who::new(self.sender, self.place.owner())
    }

    /// Notes a command of the sender where the settings want it.
    pub fn log(&self, command: &Command, line: &str) {
        let shared = &self.shared;
        if !shared.state.settings().log.commands {
            return;
        }
        let line = format!("{}: {} {line}", self.sender_name(), command.typed());
        info!("{line}");
        if shared.state.command_log().is_some() {
            shared
                .log
                .add(clock::moment(SystemTime::now()), line.trim_end());
            shared.logging.ask();
        }
    }

    /// Who it is, for the log.
    fn sender_name(&self) -> String {
        let id = match self.sender {
            Sender::Console => return "Console".to_owned(),
            Sender::Block(_, at) => return format!("Command block at {at:?}"),
            Sender::Player(id) | Sender::Entity(id) => id,
        };
        let player = who::online().into_iter().find(|player| player.id == id);
        player.map_or_else(|| format!("{id:032x}"), |player| player.name)
    }

    fn player(&self) -> Option<Player> {
        self.who().player()
    }
}

impl<P: Place> Caller<SoulEdit> for Server<P> {
    fn sender(&self) -> Sender {
        self.sender
    }

    fn may(&self, node: &str) -> bool {
        !self.shared.state.settings().permissions.is_off(node) && self.who().may(node)
    }

    fn position(&self) -> Option<BlockPos> {
        self.who().position()
    }

    fn view(&self) -> Option<View> {
        self.who().view()
    }

    fn world(&self) -> Option<String> {
        self.who().world()
    }

    fn worlds(&self) -> Vec<WorldName> {
        worlds::all()
    }

    fn players(&self) -> Vec<OnlinePlayer> {
        who::online()
    }

    fn player(&self, name: &str) -> Option<OnlinePlayer> {
        who::find(name)
    }

    fn own(&self) -> &Own {
        self.own.get_or_init(|| {
            let session = self.shared.state.sessions.get(self.sender);
            let world = session.with(|session| session.world.clone());
            let world = world.or_else(|| self.world()).unwrap_or_default();
            let found = worlds::find(&world);
            let folder = found.and_then(chunk_folder);
            let snapshots = found.zip(folder).map(|(world, folder)| {
                let server = self.shared.server_backups(world);
                self.shared.state.snapshots(&folder, server)
            });
            let context = |running: &Running| {
                let (position, tables) = (self.position(), running.tables());
                let context =
                    |session: &Session| session.context(&tables, &world, position, self.seed.get());
                let mut context = session.with(context);
                narrow(&mut context, &self.shared.state, &world, |node| {
                    self.may(node)
                });
                context
            };
            let zone = self
                .shared
                .running
                .get()
                .map(|running| running.zone.clone());
            Own {
                settings: self.shared.state.settings(),
                context: self.shared.running.get().map(context),
                shelf: Some(self.shared.state.shelf(self.sender, |node| self.may(node))),
                images: Some(self.shared.state.images()),
                presets: session
                    .with(|session| session.preset_names(&self.shared.state.presets.get().0)),
                clipboards: session.with(|session| session.clipboards().cloned()),
                snapshots,
                zone: zone.unwrap_or_default(),
            }
        })
    }

    fn about(&self) -> About {
        who::about("souledit")
    }

    fn reload_texts(&self) -> Vec<Problem> {
        self.shared.foreign.settings_read();
        self.shared.follow_settings()
    }
}

pub fn block_pos(at: BlockPos) -> soulkit_server::sdk::BlockPos {
    soulkit_server::sdk::BlockPos {
        x: at.x,
        y: at.y,
        z: at.z,
    }
}

/// The folder with the chunks of a world, seen from that of the server.
fn chunk_folder(world: World) -> Option<String> {
    let mut folder = None;
    #[allow(
        unsafe_code,
        reason = "the SDK has safe functions for the other texts of a world, but not for this one"
    )]
    let info = world.info(|info| {
        // SAFETY: the texts of the record are valid during the call.
        folder = unsafe { info.dimension_dir.to_str() }.map(str::to_owned);
    });
    info.ok().and(folder).filter(|folder| !folder.is_empty())
}

/// The lowest and the highest block of a world, `None` if it is gone.
pub fn heights(world: World) -> Option<RangeInclusive<i32>> {
    let mut heights = None;
    let info = world.info(|info| {
        let height = i32::try_from(info.height).unwrap_or(0);
        heights = Some(info.min_y..=info.min_y.saturating_add(height) - 1);
    });
    info.ok().and(heights)
}

fn world_id(world: WorldHandle) -> String {
    worlds::name(World(world)).map_or_else(String::new, |world| world.id)
}

/// An edit as the commands tell of it, without the name of its player.
fn running_edit(whose: Sender, progress: &Progress, world: String) -> RunningEdit {
    RunningEdit {
        whose,
        name: None,
        world,
        is_reading: progress.is_reading,
        percent: progress.done * 100 / progress.chunks.max(1),
        changed: progress.changed,
        seconds: progress.running_ns / 1_000_000_000,
    }
}

/// The time in milliseconds since 1970.
pub fn unix_ms() -> u64 {
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    now.map_or(0, |now| u64::try_from(now.as_millis()).unwrap_or(u64::MAX))
}

/// A random number. The standard library draws the keys of its hashers at random.
pub fn random() -> u64 {
    RandomState::new().hash_one(())
}

/// What a task has led to: what the sender is told and what goes on.
type Finished = (Vec<Message>, Option<Next>);

/// Works through a task among the jobs in the background and shows how far it is.
fn work_through(
    edits: &Edits,
    mut task: Box<dyn Task>,
    shown: Server,
    tell: impl FnOnce(Finished) + Send + 'static,
) {
    let (start, mut last) = (Instant::now(), 0);
    let step = move || {
        let result = task.step().map(|lines| (lines, task.next()));
        let seconds = start.elapsed().as_secs();
        if result.is_none() && seconds > last {
            last = seconds;
            let line = task.progress();
            line.inspect(|line| shown.show_work(line, seconds));
        }
        result
    };
    edits.work_through(step, tell);
}

/// Lets a task wait for others on a thread of its own, which no job in the background can spare,
/// then goes on with it. A task that nobody can wait for finds out itself.
fn wait_then(
    task: Box<dyn Task>,
    shown: Server,
    then: impl FnOnce(Box<dyn Task>, Server) + Send + 'static,
) {
    // Whoever comes first takes it: the thread, or we if there is none.
    let all = Arc::new(Mutex::new(Some((task, shown, then))));
    let take = |all: &Mutex<Option<_>>| all.lock().unwrap_or_else(PoisonError::into_inner).take();
    let theirs = Arc::clone(&all);
    // It is not joined: the end of the plugin ends what it waits for.
    let thread = thread::Builder::new().name("souledit-web".to_owned());
    let spawned = thread.spawn(move || {
        let Some((mut task, shown, then)) = take(&theirs) else {
            return;
        };
        let (start, mut last) = (Instant::now(), 0);
        let mut show = |line: Message| {
            let seconds = start.elapsed().as_secs();
            if seconds > last {
                last = seconds;
                shown.show_work(&line, seconds);
            }
        };
        // Even after a panic somebody has to tell the sender, and what the task holds ends with it.
        let waited = panic::catch_unwind(AssertUnwindSafe(|| task.wait(&mut show)));
        if waited.is_err() {
            error!("A task has failed while it waited for a server on the web");
            trouble::note("waiting for a server on the web", &"panicked");
        }
        then(task, shown);
    });
    if let Err(e) = spawned {
        warn!("There is no thread to wait for a server on the web: {e}");
        trouble::note("waiting for a server on the web", &e);
        if let Some((task, shown, then)) = take(&all) {
            then(task, shown);
        }
    }
}

/// A number for each sender. Those of players and entities are their UUIDs, which are random;
/// the console and command blocks get what no UUID in use looks like.
pub fn session(sender: Sender) -> SessionId {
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

/// Whether a player is in the game.
pub fn is_online(player: u128) -> bool {
    Player::new(Uuid::from_u128(player)).info().is_ok()
}

impl<P: Place> Host for Server<P> {
    fn web(&self) -> Option<Arc<dyn Web>> {
        self.shared.web.clone()
    }

    fn has(&self, whose: Sender, node: &str) -> bool {
        let is_off = self.shared.state.settings().permissions.is_off(node);
        !is_off && Who::new(whose, None).may(node)
    }

    fn is_online(&self, player: u128) -> bool {
        is_online(player)
    }

    fn change_names(&self) {
        self.shared.change_names();
    }

    fn greet_client_mod(&self) -> bool {
        cui::greet(&self.shared, self.sender).unwrap_or_else(|error| {
            warn!("The client mod for outlines cannot be greeted: {error}");
            false
        })
    }

    fn seed(&self) -> u64 {
        self.seed.get()
    }

    fn set_seed(&self, seed: u64) {
        self.seed.set(seed);
    }

    fn now_ms(&self) -> u64 {
        self.shared.now_ms()
    }

    fn tick_ms(&self) -> Option<f64> {
        server::stats().ok().map(|stats| stats.mspt)
    }

    fn activity(&self) -> Activity {
        let Some(running) = self.shared.running.get() else {
            return Activity::default();
        };
        let (edits, worlds) = (&running.edits, running.edits.activity());
        let mut all = Vec::new();
        for at in &worlds {
            let world = world_id(at.world);
            all.extend(at.edits.iter().map(|(whose, progress)| RunningEdit {
                name: match whose {
                    Sender::Player(id) | Sender::Entity(id) => {
                        who::name(*id).or_else(|| self.shared.foreign.plugin(*id))
                    }
                    Sender::Console | Sender::Block(..) => None,
                },
                ..running_edit(*whose, progress, world.clone())
            }));
        }
        let busiest = worlds.iter().map(|at| at.rates.tick).max();
        Activity {
            waiting: edits.count().saturating_sub(all.len()),
            running: all,
            blocks_per_second: worlds.iter().map(|at| at.rates.blocks).sum(),
            tick_ms: busiest.unwrap_or_default().as_secs_f64() * 1_000.0,
            memory: edits.memory().used(),
            memory_limit: edits.memory().limit(),
        }
    }

    fn edit_of(&self, whose: Sender) -> Option<RunningEdit> {
        let (world, progress) = self.shared.running.get()?.edits.edit_of(whose)?;
        Some(running_edit(whose, &progress, world_id(world)))
    }

    fn ids(&self, registry: Registry) -> Vec<String> {
        registry_entries(match registry {
            Registry::Blocks => "minecraft:block",
            Registry::Items => "minecraft:item",
        })
        .unwrap_or_default()
    }

    fn registry(&self, name: &str, tags: bool) -> Option<Vec<String>> {
        let ids = if tags {
            registry_tags(name)
        } else {
            registry_entries(name)
        };
        ids.ok()
    }

    fn about_server(&self) -> AboutServer {
        who::about_server()
    }

    fn troubles(&self) -> Troubles {
        trouble::last()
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

    fn state(&self, at: BlockPos) -> Option<StateId> {
        let (ctx, player) = (self.place.owner()?, self.player()?);
        let world = World(player.position().ok()?.world);
        let state = ctx.world(world.0).block(block_pos(at)).ok()?;
        StateId::new(state.0)
    }

    fn look(&self, at: BlockPos, with_data: bool) -> Option<Look> {
        let (ctx, player) = (self.place.owner()?, self.player()?);
        let world = ctx.world(player.position().ok()?.world);
        let light = |at: BlockPos| {
            let light = world.light(block_pos(at)).ok()?;
            Some([light.sky, light.block])
        };
        let above = at.offset([0, 1, 0]);
        // Fails for a block without data.
        let data = with_data.then(|| world.block_entity(block_pos(at)).ok());
        Some(Look {
            light: light(at)?,
            light_above: self.state(above).and_then(|_| light(above)),
            biome: world.biome(block_pos(at)).ok()?.name().ok()?,
            data: data.flatten(),
        })
    }

    fn held(&self, hand: Hand) -> Option<String> {
        let (ctx, player) = (self.place.owner()?, self.player()?);
        let held = ctx.player(player.uuid()).slot(hand.slot()).ok()?;
        // An empty hand has no kind.
        held.kind().ok()?.name().ok()
    }

    fn item_block(&self, slot: &str) -> Result<BlockContent, NoBlock> {
        let player = self.player().ok_or(NoBlock::NoPlayer)?;
        let (ctx, running) = self
            .place
            .owner()
            .zip(self.shared.running.get())
            .ok_or(NoBlock::Empty)?;
        let item = ctx.player(player.uuid()).slot(slot);
        let block = item.and_then(|item| items::block_of(&item, &running.tables().states));
        let state = block.inspect_err(|e| {
            trouble::note("reading an item", e);
            warn!("the item in {slot} tells nothing: {e}");
        });
        let state = state.ok().flatten().ok_or(NoBlock::Empty)?;
        Ok(BlockContent { state, data: None })
    }

    fn block_in(&self, world: &str, at: BlockPos) -> Option<BlockContent> {
        let world = self.place.owner()?.world(worlds::find(world)?.0);
        let state = StateId::new(world.block(block_pos(at)).ok()?.0)?;
        let states = self.shared.running.get()?.tables().states;
        let has_data = states.with_fact(Fact::BlockEntity).contains(state);
        let data = has_data.then(|| world.block_entity(block_pos(at)).ok());
        let data = data.flatten().and_then(|text| block_data(&text));
        Some(BlockContent { state, data })
    }

    /// Asks all plugins that protect for the placeholder `edit_region`, the one that decides first
    /// before the others.
    fn allowed_region(&self) -> Option<Selection> {
        let player = Some(self.player()?.uuid());
        let mut plugins = services::providers(Contract::Protection).ok()?.into_iter();
        plugins.find_map(|protects| {
            let text = services::placeholder(&protects.plugin, "edit_region", player);
            let selection = text.ok().flatten()?.parse().ok()?;
            let Selection::Area { world, area } = selection else {
                return None;
            };
            let world = worlds::find(&world).and_then(worlds::name)?.id;
            Some(Selection::Area { world, area })
        })
    }

    fn may_fly(&self) -> bool {
        let (Some(ctx), Some(player)) = (self.place.owner(), self.player()) else {
            return false;
        };
        ctx.player(player.uuid()).may_fly().unwrap_or(false)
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

    fn terrain(&self, world: &str) -> Option<Arc<dyn Terrain>> {
        Some(Arc::new(Generator(worlds::find(world)?.0)))
    }

    fn mob_kinds(&self) -> Option<Arc<dyn MobKinds>> {
        Some(Arc::new(Mobs))
    }

    fn names(&self) -> Arc<dyn PlayerNames> {
        Arc::new(crate::names::Names)
    }

    fn upgrade(&self) -> Option<Arc<dyn Upgrade>> {
        Some(self.shared.running.get()?.upgrade())
    }

    fn heights(&self, world: &str) -> Option<RangeInclusive<i32>> {
        heights(worlds::find(world)?)
    }

    fn can_delete_chunks(&self) -> Option<bool> {
        self.shared.chunks.is_possible()
    }

    fn chunk(&self, at: ChunkPos) -> Option<ChunkFacts> {
        let (ctx, player) = (self.place.owner()?, self.player()?);
        let world = player.position().ok()?.world;
        let facts = facts::of_chunk(ctx, world, at);
        facts
            .inspect_err(|e| {
                trouble::note("reading a chunk", e);
                warn!("a chunk tells nothing: {e}");
            })
            .ok()?
    }

    fn waiting(&self, whose: Sender) -> usize {
        let running = self.shared.running.get();
        running.map_or(0, |running| running.edits.waiting(session(whose)))
    }

    fn cancel(&self, whose: Sender) -> Option<usize> {
        let dropped = self.shared.running.get()?.edits.cancel(session(whose));
        let is_deleting = self.shared.chunks.cancel(whose);
        dropped.or(is_deleting.then_some(0))
    }
}
