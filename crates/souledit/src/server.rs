//! The server as the sender of a command sees it.

use std::sync::{Arc, OnceLock};
use std::time::Instant;

use souledit_commands::common::caller::{Caller, View, WorldName};
use souledit_commands::common::config::Problem;
use souledit_commands::common::message::Message;
use souledit_commands::common::overrides;
use souledit_commands::session::Sender;
use souledit_commands::{About, Host, Registry, State};
use souledit_core::common::pos::BlockPos;
use soulshale_plugin::prelude::*;
use soulshale_plugin::{info, raw, registry_entries, server, warn};

use crate::common::exec;
use crate::common::texts::Texts;

/// What all callbacks and background jobs share.
#[derive(Debug)]
pub struct Shared {
    /// Settings and sessions.
    pub state: Arc<State>,
    /// All texts.
    pub texts: Texts,
    /// Name and version of the server, known from `enable` on; no command runs earlier.
    pub server: OnceLock<String>,
    /// The beginning of our clock.
    pub started: Instant,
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
}

impl Server {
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
        worlds.into_iter().filter_map(name).collect()
    }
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

impl Host for Server {
    fn about(&self) -> About {
        About {
            version: env!("CARGO_PKG_VERSION"),
            format: exec::FORMAT,
            server: self.shared.server.get().cloned().unwrap_or_default(),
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
        name(World(world)).map(|world| world.id)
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

    fn reload_texts(&self) -> Vec<Problem> {
        self.shared.read_texts()
    }
}
