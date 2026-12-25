//! Writes a line per tick to `ticks` in its folder: the time (µs since 1970), the number of the
//! tick, the length of the tick before (ns), and what the world's thread has used so far of a
//! processor and has waited for one (ns).
//!
//! It is also the other plugin that asks SoulEdit for selections and sets them, with a command for
//! operators:
//!
//! - `/probe read <player>` answers `read: <souledit_selection>|<souledit_world>`
//! - `/probe ask <player> <text>` answers `asked: <text>` with its placeholders `%…%` replaced
//! - `/probe select <player> [text]` answers `selected: true` if SoulEdit has done it. What is not
//!   a player's name goes into the request as it is.
//! - `/probe grant <player> <permission>` answers `granted: <permission>`; it ends when the player
//!   leaves
//! - `/probe create <world>` and `/probe unload <world>`: a flat world beside the others
//! - `/probe protect <x>` answers `protected: <x>`; from there on to the east nobody may change blocks

use std::fs::File;
use std::io::Write as _;
use std::sync::Mutex;
use std::sync::atomic::{AtomicI32, Ordering::Relaxed};
use std::time::{SystemTime, UNIX_EPOCH};

use soulshale_plugin::abi::worlds::environment;
use soulshale_plugin::prelude::*;
use soulshale_plugin::services::{
    Action, Protection, ProtectionProvider, ServicePriority, placeholder, register_placeholders,
    register_protection, resolve_placeholders,
};
use soulshale_plugin::{Concurrent, Owner, data_dir, error, raw, scheduler, server};

struct Probe;

/// Protects all blocks from [`FROM`] on.
struct East;

static FROM: AtomicI32 = AtomicI32::new(i32::MAX);

impl ProtectionProvider for East {
    fn check(&self, _: Option<Uuid>, _: Action, _: World, at: BlockPos) -> Protection {
        if at.x >= FROM.load(Relaxed) {
            Protection::Deny
        } else {
            Protection::Abstain
        }
    }
}

impl ConcurrentPlugin for Probe {
    fn load(load: &mut Load<Self, Concurrent>) -> Result<Self> {
        let select = load.event_kind("souledit:select")?;
        // A value that looks like a placeholder and like an argument.
        register_placeholders("probe", ServicePriority::Normal, |player, name| {
            let player = player.and_then(|player| Player::new(player).name().ok());
            let player = player.unwrap_or_else(|| "nobody".to_owned());
            (name == "rank").then(|| format!("[{player} {{probe_rank}} %s]"))
        })?;
        let ask = Command::literal("ask").then(
            Command::argument("line", ArgType::GreedyString).executes(|_, _, given| {
                let line = given.string("line").unwrap_or_default();
                let (name, text) = line.split_once(' ').unwrap_or((line, ""));
                let text = resolve_placeholders(Some(Player::find(name)?.uuid()), text)?;
                given.reply(&Text::plain(format!("asked: {text}")))?;
                Ok(1)
            }),
        );
        let read = Command::literal("read").then(
            Command::argument("line", ArgType::GreedyString).executes(|_, _, given| {
                let player = Player::find(given.string("line").unwrap_or_default())?;
                let ask = |what| placeholder("souledit", what, Some(player.uuid()));
                let answer = |found: Option<String>| found.unwrap_or("nobody answers".to_owned());
                let (selection, world) = (answer(ask("selection")?), answer(ask("world")?));
                given.reply(&Text::plain(format!("read: {selection}|{world}")))?;
                Ok(1)
            }),
        );
        let set = Command::literal("select").then(
            Command::argument("line", ArgType::GreedyString).executes(move |_, ctx, given| {
                let line = given.string("line").unwrap_or_default();
                let (name, text) = line.split_once(' ').unwrap_or((line, ""));
                let request = match Player::find(name) {
                    Ok(player) => format!("{:032x} {text}", player.uuid().to_u128()),
                    Err(_) => line.to_owned(),
                };
                let done = ctx.fire(select, request.as_bytes())?;
                given.reply(&Text::plain(format!("selected: {done}")))?;
                Ok(1)
            }),
        );
        let grant = Command::literal("grant").then(
            Command::argument("line", ArgType::GreedyString).executes(|_, _, given| {
                let line = given.string("line").unwrap_or_default();
                let (name, node) = line.split_once(' ').unwrap_or((line, ""));
                raw::commands::grant(Player::find(name)?.uuid(), node, true, 0)?;
                given.reply(&Text::plain(format!("granted: {node}")))?;
                Ok(1)
            }),
        );
        let protect = Command::literal("protect").then(
            Command::argument("line", ArgType::GreedyString).executes(|_, _, given| {
                let from: i32 = given
                    .string("line")
                    .and_then(|x| x.parse().ok())
                    .unwrap_or(0);
                // Nobody asks us before.
                if FROM.swap(from, Relaxed) == i32::MAX {
                    register_protection(ServicePriority::Normal, East)?;
                }
                given.reply(&Text::plain(format!("protected: {from}")))?;
                Ok(1)
            }),
        );
        let create = Command::literal("create").then(
            Command::argument("line", ArgType::GreedyString).executes(|_, _, given| {
                let name = given.string("line").unwrap_or_default();
                World::create(name, environment::NORMAL, "flat", Some(1))?;
                given.reply(&Text::plain(format!("created: {name}")))?;
                Ok(1)
            }),
        );
        let unload = Command::literal("unload").then(
            Command::argument("line", ArgType::GreedyString).executes(|_, _, given| {
                let name = given.string("line").unwrap_or_default();
                World(raw::worlds::find(name)?).unload(true)?;
                given.reply(&Text::plain(format!("unloaded: {name}")))?;
                Ok(1)
            }),
        );
        load.command(
            Command::literal("probe")
                .requires_level(2)
                .then(read)
                .then(ask)
                .then(set)
                .then(grant)
                .then(protect)
                .then(create)
                .then(unload),
        )?;
        Ok(Self)
    }

    fn enable(&self, _: &Ctx<'_>) -> Result<()> {
        let folder = data_dir()?;
        let file =
            std::fs::create_dir_all(&folder).and_then(|()| File::create(folder.join("ticks")));
        let file = match file {
            Ok(file) => Mutex::new(file),
            Err(e) => {
                error!("no file for the ticks: {e}");
                return Ok(());
            }
        };
        let world = raw::worlds::find("minecraft:overworld")?;
        scheduler::every(Owner::World(world), 0, 1, move |_| {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default();
            let tick = server::stats()?.tick;
            let (mut place, mut before) = (0, 0);
            raw::server::tick_times(&mut |&ns| {
                if place == (tick + 99) % 100 {
                    before = ns;
                }
                place += 1;
            })?;
            let used = std::fs::read_to_string("/proc/thread-self/schedstat").unwrap_or_default();
            if let Ok(mut file) = file.lock() {
                // Without the line the measurement notices the missing tick.
                let _ = write!(file, "{} {tick} {before} {used}", now.as_micros());
            }
            Ok(())
        })?;
        Ok(())
    }
}

soulshale_plugin::export_plugin!(concurrent Probe);
