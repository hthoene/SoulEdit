//! Writes a line per tick to `ticks` in its folder: when it began (µs since 1970), its number and
//! length (ns), how long the world's thread worked in it and waited for a processor (ns), and the
//! same of the server's thread, which works before and after the worlds and waits for them.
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
//! - `/probe deny <player> <permission> [ticks]` answers `denied: <permission>`, and holds as long
//!   or for so many ticks
//! - `/probe answer <permission> allow|deny|unset [world]` answers `answers: <permission>`. It is the
//!   permission plugin of the server, with the same answers for all players
//! - `/probe create <world>` and `/probe unload <world>`: a flat world beside the others
//! - `/probe protect <x>` answers `protected: <x>`; from there on to the east nobody may change blocks

use std::fs::File;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI32, Ordering::Relaxed};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use soulshale_plugin::abi::worlds::environment;
use soulshale_plugin::prelude::*;
use soulshale_plugin::services::{
    Action, Protection, ProtectionProvider, ServicePriority, placeholder, register_placeholders,
    register_protection, resolve_placeholders,
};
use soulshale_plugin::slots::{Permission, permission_provider};
use soulshale_plugin::{Concurrent, Owner, data_dir, error, permissions_changed, raw, scheduler};

struct Probe;

/// What the permission plugin answers: a permission, the world it holds in or none for all, and
/// whether it is allowed.
static ANSWERS: Mutex<Vec<(String, Option<String>, bool)>> = Mutex::new(Vec::new());

/// Which world each player is in. [`Player::position`] does not know it yet when they join.
static WORLDS: Mutex<Vec<(Uuid, String)>> = Mutex::new(Vec::new());

/// The file of the ticks, open while the plugin is on.
static TICKS: Mutex<Option<File>> = Mutex::new(None);

/// The folder in `/proc` of the thread that ticks the world.
static WORLD_THREAD: Mutex<PathBuf> = Mutex::new(PathBuf::new());

/// What the threads had used when the tick began.
static BEGAN: Mutex<[u64; 4]> = Mutex::new([0; 4]);

/// How long the world's thread and this one have worked so far and waited for a processor (ns).
fn used() -> [u64; 4] {
    let world = WORLD_THREAD.lock().unwrap_or_else(PoisonError::into_inner);
    let threads = [Path::new("/proc").join(&*world), "/proc/thread-self".into()];
    drop(world);
    let mut used = [0; 4];
    for (thread, used) in threads.iter().zip(used.chunks_mut(2)) {
        let told = std::fs::read_to_string(thread.join("schedstat")).unwrap_or_default();
        for (used, told) in used.iter_mut().zip(told.split(' ')) {
            *used = told.parse().unwrap_or_default();
        }
    }
    used
}

fn arrives(player: Uuid, there: &Location) -> Result<()> {
    let world = World(there.world).dimension()?;
    let mut worlds = WORLDS.lock().unwrap_or_else(PoisonError::into_inner);
    worlds.retain(|(known, _)| *known != player);
    worlds.push((player, world));
    Ok(())
}

fn may(player: Uuid, node: &str) -> Permission {
    let worlds = WORLDS.lock().unwrap_or_else(PoisonError::into_inner);
    let there = worlds.iter().find(|(known, _)| *known == player);
    let there = there.map(|(_, world)| world.clone());
    drop(worlds);
    let answers = ANSWERS.lock().unwrap_or_else(PoisonError::into_inner);
    let holds = |place: &Option<String>| match (place, &there) {
        (Some(world), Some(there)) => there.ends_with(world),
        (place, _) => place.is_none(),
    };
    let found = answers
        .iter()
        .find(|(known, place, _)| known == node && holds(place));
    match found {
        Some((.., true)) => Permission::Allow,
        Some((.., false)) => Permission::Deny,
        None => Permission::Undefined,
    }
}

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
        // With plugins in Java their layer is the permission plugin.
        if !data_dir()?.with_file_name("openbukkit").exists() {
            permission_provider(may)?;
        }
        load.on::<event::PlayerJoin>().handle(|_, ctx, join| {
            let player = join.player();
            arrives(player, &ctx.player(player).entity().location()?)
        })?;
        load.on::<event::PlayerChangeWorld>()
            .handle(|_, _, change| arrives(change.player(), &change.to()))?;
        load.on::<event::TickStart>().handle(|_, _, _| {
            *BEGAN.lock().unwrap_or_else(PoisonError::into_inner) = used();
            Ok(())
        })?;
        load.on::<event::TickEnd>().handle(|_, _, ended| {
            let length = ended.duration();
            let start = SystemTime::now() - Duration::from_nanos(length);
            let start = start.duration_since(UNIX_EPOCH).unwrap_or_default();
            let mut line = format!("{} {} {length}", start.as_micros(), ended.tick());
            let before = *BEGAN.lock().unwrap_or_else(PoisonError::into_inner);
            for (now, before) in used().iter().zip(before) {
                line += &format!(" {}", now.saturating_sub(before));
            }
            line.push('\n');
            let mut file = TICKS.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(file) = &mut *file {
                // Without the line the measurement notices the missing tick.
                let _ = file.write_all(line.as_bytes());
            }
            Ok(())
        })?;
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
        let deny = Command::literal("deny").then(
            Command::argument("line", ArgType::GreedyString).executes(|_, _, given| {
                let line = given.string("line").unwrap_or_default();
                let (name, node) = line.split_once(' ').unwrap_or((line, ""));
                let (node, ticks) = node.split_once(' ').unwrap_or((node, "0"));
                let ticks = ticks.parse().unwrap_or(0);
                raw::commands::grant(Player::find(name)?.uuid(), node, false, ticks)?;
                given.reply(&Text::plain(format!("denied: {node}")))?;
                Ok(1)
            }),
        );
        let answer = Command::literal("answer").then(
            Command::argument("line", ArgType::GreedyString).executes(|_, _, given| {
                let line = given.string("line").unwrap_or_default();
                let mut words = line.split(' ');
                let node = words.next().unwrap_or_default();
                let allowed = match words.next() {
                    Some("allow") => Some(true),
                    Some("deny") => Some(false),
                    _ => None,
                };
                let world = words.next().map(str::to_owned);
                let mut answers = ANSWERS.lock().unwrap_or_else(PoisonError::into_inner);
                answers.retain(|(known, place, _)| known != node || *place != world);
                if let Some(allowed) = allowed {
                    answers.push((node.to_owned(), world, allowed));
                }
                drop(answers);
                permissions_changed(None)?;
                given.reply(&Text::plain(format!("answers: {node}")))?;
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
                .then(deny)
                .then(answer)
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
        match file {
            Ok(file) => *TICKS.lock().unwrap_or_else(PoisonError::into_inner) = Some(file),
            Err(e) => error!("no file for the ticks: {e}"),
        }
        let world = raw::worlds::find("minecraft:overworld")?;
        scheduler::every(Owner::World(world), 0, 1, |_| {
            let thread = std::fs::read_link("/proc/thread-self").unwrap_or_default();
            *WORLD_THREAD.lock().unwrap_or_else(PoisonError::into_inner) = thread;
            Ok(())
        })?;
        Ok(())
    }
}

soulshale_plugin::export_plugin!(concurrent Probe);
