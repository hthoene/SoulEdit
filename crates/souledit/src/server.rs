//! The server as the sender of a command sees it.

use std::cell::OnceCell;
use std::hash::{BuildHasher as _, RandomState};
use std::ops::RangeInclusive;
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use souledit_commands::common::caller::{Caller, Tables, View, WorldName};
use souledit_commands::common::config::Problem;
use souledit_commands::common::message::Message;
use souledit_commands::common::overrides;
use souledit_commands::session::Sender;
use souledit_commands::{About, Host, NewEdit, Registry, State, edit};
use souledit_core::common::pos::BlockPos;
use souledit_core::engine::{Progress, SessionId, Summary, Urgency};
use souledit_core::parse::Context;
use soulshale_plugin::prelude::*;
use soulshale_plugin::{WorldHandle, info, raw, registry_entries, server, warn};

use crate::common::exec;
use crate::common::texts::Texts;
use crate::runtime::{Edits, Listener, Order, Start, Work};

/// What all callbacks and background jobs share.
#[derive(Debug)]
pub struct Shared {
    /// Settings and sessions.
    pub state: Arc<State>,
    /// All texts.
    pub texts: Texts,
    /// Known from `enable` on; no command runs earlier.
    pub running: OnceLock<Running>,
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

/// The server for one sender.
#[derive(Clone, Debug)]
pub struct Server {
    /// What all share.
    pub shared: Arc<Shared>,
    /// Who asks.
    pub sender: Sender,
    context: OnceCell<Option<Context>>,
}

/// Tells the sender of an edit how it goes.
#[derive(Debug)]
struct Report {
    server: Server,
    outside: bool,
}

impl Listener for Report {
    fn progress(&mut self, progress: &Progress, waiting: usize) {
        if let Some(player) = self.server.player() {
            let texts = &self.server.shared.texts;
            // Fails only when the player has left.
            let _ = player.action_bar(texts.text(edit::progress(progress, waiting)));
        }
    }

    fn finished(&mut self, summary: &Summary) {
        self.server.send(edit::finished(summary, self.outside));
    }
}

impl Server {
    pub const fn new(shared: Arc<Shared>, sender: Sender) -> Self {
        Self {
            shared,
            sender,
            context: OnceCell::new(),
        }
    }

    /// Orders an edit. It tells its result itself.
    pub fn start(&self, edit: NewEdit) {
        let (Some(World(world)), Some(running)) =
            (find_world(&edit.world), self.shared.running.get())
        else {
            return self.send(vec![Message::new("common.edit.world-gone").arg(edit.world)]);
        };
        running.edits.submit(Order {
            session: session(self.sender),
            work: Work::Ready(Start {
                world,
                urgency: Urgency::Bulk,
                operation: edit.operation,
                limit: edit.limit,
                recorder: None,
            }),
            listener: Box::new(Report {
                server: Self::new(Arc::clone(&self.shared), self.sender),
                outside: edit.outside,
            }),
        });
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

impl Caller for Server {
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
        let names = worlds.iter().filter_map(|world| {
            let names = raw::strings(|name| {
                world.info(|info| {
                    name(&info.dimension);
                    name(&info.folder);
                })
            });
            let [id, folder] = names.ok()?.try_into().ok()?;
            Some(WorldName { id, folder })
        });
        names.collect()
    }

    fn context(&self) -> Option<&Context> {
        let context = self.context.get_or_init(|| {
            let tables = &self.shared.running.get()?.tables;
            let session = self.shared.state.sessions.get(self.sender);
            let world = session.with(|session| session.world.clone());
            let world = world.or_else(|| self.world()).unwrap_or_default();
            // The standard library draws the keys of its hashers at random.
            let seed = RandomState::new().hash_one(());
            Some(session.with(|session| session.context(tables, &world, seed)))
        });
        context.as_ref()
    }
}

/// The id of a world's dimension; `None` when the world is gone.
fn dimension(world: WorldHandle) -> Option<String> {
    let id = raw::strings(|name| World(world).info(|info| name(&info.dimension)));
    id.ok()?.pop()
}

/// The loaded world with this dimension.
fn find_world(id: &str) -> Option<World> {
    let mut worlds = World::all().ok()?.into_iter();
    worlds.find(|&World(world)| dimension(world).is_some_and(|found| found == id))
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

impl Host for Server {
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

    fn world(&self) -> Option<String> {
        if let Sender::Block(world, _) = self.sender {
            return dimension(WorldHandle {
                index: u32::try_from(world >> 32).ok()?,
                generation: u32::try_from(world & u64::from(u32::MAX)).ok()?,
            });
        }
        dimension(self.player()?.info().ok()?.world)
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

    fn waiting(&self) -> usize {
        let running = self.shared.running.get();
        running.map_or(0, |running| running.edits.waiting(session(self.sender)))
    }

    fn cancel(&self, whose: Sender) -> Option<usize> {
        self.shared.running.get()?.edits.cancel(session(whose))
    }

    fn reload_texts(&self) -> Vec<Problem> {
        self.shared.read_texts()
    }
}
