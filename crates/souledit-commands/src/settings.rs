//! The settings of `config.toml`. A new one is an entry here; the file, its comments, its checks
//! and the defaults come from that.

use soulkit::config::{Choice, Id, List, Rule, Switch, Text, Value, Whole};
use soulkit::message::Message;
use soulkit::settings;

use crate::colors::Colors;
use crate::limits::LimitGroups;
use crate::ores::OreTable;

/// The name of the file.
pub const FILE: &str = "config.toml";

/// Megabytes that can be set for a part of the memory.
const MB: Whole<u32> = Whole(0, 65_536);

/// What `//fast` does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FastMode {
    /// Edits write no history.
    NoHistory,
    /// Edits have no side effects.
    SideEffects,
}

const FAST_MODES: Choice<FastMode> = Choice(&[
    ("no-history", FastMode::NoHistory),
    ("side-effects", FastMode::SideEffects),
]);

/// What keeps a player in the air.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hold {
    /// Glass below the feet.
    Glass,
    /// Flight.
    Flight,
}

const HOLDS: Choice<Hold> = Choice(&[("glass", Hold::Glass), ("flight", Hold::Flight)]);

settings! {
    /// SoulEdit's settings. `/souledit reload` reads them again. A wrong value is reported with its
    /// line; nothing changes until the file is right.
    pub struct Settings {
        commands: Commands,
        senders: Senders,
        colors: Colors,
        session: Session,
        side_effects: SideEffects,
        chunks: Chunks,
        fast: Fast,
        protection: Protection,
        engine: Engine,
        clipboard: Clipboard,
        schematics: Schematics,
        wand: Wand,
        selection: Selecting,
        trace: Trace,
        brush: Brushes,
        butcher: Butcher,
        tools: Tools,
        superpickaxe: SuperPickaxe,
        navigation: Navigation,
        naturalize: Naturalizing,
        ores: OreTable,
        limits: LimitGroups,
    }
}

settings! {
    pub struct Commands {
        /// Whether SoulEdit also answers to names builders know from elsewhere: /worldedit, /we, /fawe and
        /// the tools without /tool, such as /tree. A name another plugin has already taken stays with it.
        /// Takes effect after a restart.
        familiar_names: bool = true => Switch,
    }
}

settings! {
    pub struct Senders {
        /// Whether command blocks, functions and /execute may run SoulEdit's commands. They do so without
        /// any check of permissions.
        command_blocks: bool = false => Switch,
    }
}

settings! {
    pub struct Session {
        /// Days until the selection, clipboard, history and settings of a player who does not come back
        /// are deleted.
        keep_days: u32 = 14 => Whole(1, 36_500),
    }
}

settings! {
    pub struct SideEffects {
        /// Whether the blocks around an edit react to it: sand falls, water flows, fences connect. Makes
        /// edits much slower. Players switch it for themselves with //perf.
        neighbors: bool = false => Switch,
    }
}

settings! {
    pub struct Chunks {
        /// Whether edits generate chunks that nobody has ever been to. With false they leave them out and
        /// tell their number. Commands that only read never generate any.
        generate_missing: bool = true => Switch,
    }
}

settings! {
    pub struct Fast {
        /// What //fast on does: "no-history" writes edits without a history, so that they cannot be undone;
        /// "side-effects" keeps the history and leaves out all side effects of //perf.
        mode: FastMode = FastMode::NoHistory => FAST_MODES,
    }
}

settings! {
    pub struct Protection {
        /// Whether every edit, also //undo and //redo, leaves out blocks in protected areas that the player
        /// may not edit. The permission souledit.bypass.regions has the same effect as false for a single
        /// player.
        region_restrictions: bool = true => Switch,
    }
}

settings! {
    pub struct Engine {
        /// Milliseconds per tick and world that edits may take on the world's thread. The server needs about
        /// as much again on other threads, to compute light and to send the blocks.
        /// All settings of this section take effect after a restart.
        tick_budget_ms: u32 = 8 => Whole(1, 40),
        /// When a tick takes longer than this many milliseconds, edits get less time until it is shorter.
        target_tick_ms: u32 = 40 => Whole(10, 1000),
        /// Milliseconds per tick that edits always get, so that they end on an overloaded server too.
        min_budget_ms: u32 = 1 => Whole(1, 40),
        /// Megabytes of blocks that all running edits hold together at most, however large they are. 0 means
        /// 256, in the WASM build 32.
        memory_mb: u32 = 0 => MB,
        /// Threads that compute edits. 0 means half of the processor's cores, at most 8. The WASM build
        /// always has one.
        workers: u32 = 0 => Whole(0, 64),
    }
}

settings! {
    pub struct Clipboard {
        /// Megabytes that the clipboards of all players and the blocks of running //move and //stack take
        /// together at most. Players who have left keep theirs until half of it is used or the server
        /// restarts. 0 means 64, in the WASM build 16. Takes effect after a restart.
        memory_mb: u32 = 0 => MB,
    }
}

settings! {
    pub struct Schematics {
        /// The folder of the schematics, from the folder of this file.
        folder: String = "schematics".to_owned() => Text,
        /// Whether every player has a folder of their own in it, named by their UUID. Those with
        /// souledit.schematic.others also reach the folders of others, with the UUID before the name.
        per_player: bool = false => Switch,
        /// Whether links in the folder are followed, wherever they lead.
        allow_symlinks: bool = false => Switch,
    }
}

settings! {
    pub struct Wand {
        /// The item that selects: left click sets the first point, right click the second.
        item: String = "minecraft:wooden_axe".to_owned() => Id,
        /// The item //wand -n gives, to move with.
        navigation_item: String = "minecraft:compass".to_owned() => Id,
        /// How many blocks away a block may be to which a left click with that wand goes.
        navigation_range: u32 = 100 => Whole(1, 1000),
    }
}

settings! {
    pub struct Selecting {
        /// Whether //chunk selects the whole height of the world instead of 256 blocks.
        chunk_full_height: bool = false => Switch,
        /// Whether players see the outline of their selection without typing //drawsel.
        draw_default: bool = false => Switch,
    }
}

settings! {
    pub struct Trace {
        /// How many blocks away a block may be that a player looks at, for commands such as //hpos1.
        max_range: u32 = 300 => Whole(1, 1000),
    }
}

settings! {
    pub struct Brushes {
        /// Whether brushes can be bound to blocks. Such a block cannot be placed while it is a brush.
        allow_blocks: bool = true => Switch,
    }
}

settings! {
    pub struct Butcher {
        /// The radius of /butcher when none is typed. -1 means all loaded chunks of the world.
        default_radius: i32 = -1 => Whole(-1, 30_000_000),
    }
}

settings! {
    pub struct Tools {
        /// The blocks that /tool cycler works on, such as ["oak_stairs", "lever"]. With an empty list it
        /// works on all. The permission souledit.tool.cycler.any has the same effect for a single player.
        cycler_blocks: Vec<String> = Vec::new() => List(Id, 10_000),
    }
}

settings! {
    pub struct SuperPickaxe {
        /// How far /superpickaxe area and recursive may reach.
        max_range: u32 = 5 => Whole(0, 16),
        /// Whether a block that the super pickaxe breaks drops as an item.
        drops: bool = true => Switch,
        /// The same for /superpickaxe area and recursive, which break many blocks at once.
        drops_many: bool = true => Switch,
    }
}

settings! {
    pub struct Navigation {
        /// How thick a wall may be that /thru goes through, and how far away it may begin.
        max_wall: u32 = 6 => Whole(1, 64),
        /// What keeps players up after /ceil and /up: "glass" puts a block of glass below their feet,
        /// "flight" lets them fly, if they may; for others it is glass too.
        hold: Hold = Hold::Glass => HOLDS,
    }
}

settings! {
    pub struct Naturalizing {
        /// What //naturalize takes for ground and turns into grass, dirt and stone: blocks, and with # in
        /// front the tags of the game.
        ground: Vec<String> = ["#minecraft:dirt", "#minecraft:grass_blocks", "#minecraft:base_stone_overworld"]
            .map(str::to_owned).into() => List(BlockOrTag, 100),
    }
}

/// The id of a block or, with `#` in front, of a tag; `minecraft:` may be missing.
#[derive(Clone, Copy, Debug)]
struct BlockOrTag;

impl Rule for BlockOrTag {
    type Value = String;

    fn read(&self, value: &Value<'_>) -> Result<String, Message> {
        let text = value.as_str().unwrap_or_default();
        let id = text.strip_prefix('#').unwrap_or(text);
        let (space, name) = id.split_once(':').unwrap_or(("minecraft", id));
        let is_valid = |text: &str, more: &[u8]| {
            let is_known =
                |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || more.contains(&b);
            !text.is_empty() && text.bytes().all(is_known)
        };
        if !is_valid(space, b"_-.") || !is_valid(name, b"_-./") {
            return Err(Message::new("common.config.not-block"));
        }
        let mark = if id == text { "" } else { "#" };
        Ok(format!("{mark}{space}:{name}"))
    }

    fn write(&self, value: &String) -> String {
        format!("\"{value}\"")
    }
}

#[cfg(test)]
mod tests {
    use soulkit::config::Section as _;
    use soulkit::testing::check_settings;

    use super::*;

    #[test]
    fn every_setting_is_explained_and_the_file_holds_the_defaults() {
        check_settings::<Settings>();
        let entries = |part: &soulkit::config::Part| part.entries.len();
        let parts = Settings::default().parts("");
        // Forty-three settings, sixteen ores and fourteen limits.
        assert_eq!(parts.iter().map(entries).sum::<usize>(), 73);
    }

    #[test]
    fn a_wrong_value_keeps_its_default_and_names_its_line() {
        let text = "[session]\nkeep-days = 0\n[side-effects]\nneighbors = true";
        let (settings, problems) = Settings::parse(FILE, text);
        assert_eq!(
            (settings.session.keep_days, settings.side_effects.neighbors),
            (14, true)
        );
        assert_eq!(problems.len(), 1);
        assert_eq!(problems[0].line, Some(2));
        assert_eq!(problems[0].key, "session.keep-days");
    }
}
