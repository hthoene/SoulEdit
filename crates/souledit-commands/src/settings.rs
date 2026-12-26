//! The settings of `config.toml`. A new one is an entry here; the file, its comments, its checks
//! and the defaults come from that.

use std::collections::BTreeMap;

use souledit_core::snapshot::Zone;
use soulkit::command::preset::Presets;
use soulkit::config::{Choice, Decimal, Id, List, Rule, Shape, Switch, Table, Text, Value, Whole};
use soulkit::message::Message;
use soulkit::{api_settings, message_settings, settings};

use crate::SoulEdit;
use crate::colors::{Colors, FORMER};
use crate::limits::LimitGroups;
use crate::ores::OreTable;
use crate::web::{Address, AddressRule, AllowedHost, HostRule};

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
        permissions: Permissions,
        log: Log,
        messages: Messages,
        confirm: Confirm,
        progress: Progress,
        blocks: Blocks,
        patterns: Patterns,
        senders: Senders,
        colors: Colors,
        session: Session,
        side_effects: SideEffects,
        chunks: Chunks,
        fast: Fast,
        protection: Protection,
        inventory: Inventory,
        engine: Engine,
        api: Api,
        clipboard: Clipboard,
        schematics: Schematics,
        web: Web,
        snapshots: Snapshots,
        wand: Wand,
        selection: Selecting,
        outline: Outline,
        trace: Trace,
        brush: Brushes,
        butcher: Butcher,
        tools: Tools,
        superpickaxe: SuperPickaxe,
        navigation: Navigation,
        naturalize: Naturalizing,
        plants: Plants,
        caves: Digging,
        defaults: Presets<SoulEdit>,
        ores: OreTable,
        limits: LimitGroups,
    }
    renewed 2 {
        "colors" => FORMER,
    }
}

api_settings! {
    /// What other plugins may do with this one.
    pub struct Api {
        /// The most blocks that an edit of another plugin may change; then it stops. -1 means no limit.
        /// If the edit is for a player, the limits of that player hold instead.
        max_changed_blocks: i64 = -1 => Whole(-1, i64::MAX); title "Largest edit of a plugin" none(-1) unit "blocks" mark(careful),
        /// The same for a build of an AI agent, which other plugins such as SoulMCP let in.
        max_changed_blocks_of_agents: i64 = 5_000_000 => Whole(-1, i64::MAX); title "Largest build of an agent" none(-1) unit "blocks" mark(careful),
        /// After how many minutes without use a clipboard of another plugin goes. 0 keeps it until that
        /// plugin is switched off.
        clipboard_minutes: u32 = 10 => Whole(0, 10_080); title "Keep unused clipboards" unit "minutes" mark(normal),
    }
}

settings! {
    pub struct Commands {
        /// Whether the tools also answer without /tool, such as /tree. A name another plugin has already
        /// taken stays with it.
        familiar_names: bool = true => Switch; title "Tools answer without /tool" mark(normal),
    }
}

settings! {
    pub struct Permissions {
        /// Permissions nobody has, not even operators, the console and command blocks. Whoever types a
        /// command that needs one is told that there is none, and the help leaves it out. With .* at the end
        /// also all below: ["souledit.selection.draw", "souledit.brush.*"].
        off: Vec<String> = Vec::new() => List(Node, 1_000); title "Permissions nobody has" mark(power),
    }
}

impl Permissions {
    /// Whether nobody has a permission.
    pub fn is_off(&self, node: &str) -> bool {
        self.off.iter().any(|off| match off.strip_suffix('*') {
            Some(above) => node.starts_with(above),
            None => node == off,
        })
    }
}

/// Where a player reads something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    /// Above the hotbar, until the next line.
    Hotbar,
    /// In the chat.
    Chat,
}

const SPOTS: Choice<Spot> = Choice(&[("hotbar", Spot::Hotbar), ("chat", Spot::Chat)]);

message_settings! {
    pub struct Messages for "SoulEdit" {
        /// Where players read what a click with a tool or brush has done: "hotbar" is the line above the
        /// hotbar, "chat" the chat.
        clicks: Spot = Spot::Hotbar => SPOTS; title "Where clicks are answered" mark(normal),
    }
}

settings! {
    pub struct Log {
        /// Whether the server's log names every command of SoulEdit with who typed it.
        commands: bool = false => Switch; title "Name every command in the log" mark(private),
        /// A file that gets the same lines, each with its time, such as "commands.log". It counts from the
        /// folder of this file and only grows. Empty means the server's log alone.
        file: String = String::new() => Text; title "File for the same lines" mark(power),
    }
}

settings! {
    pub struct Confirm {
        /// Seconds within which //confirm has to follow a command that asks for it.
        seconds: u32 = 30 => Whole(1, 3_600); unit "seconds" title "Time to confirm" mark(normal),
        /// Edits that cover more blocks than this ask for it. 0 means that none does.
        blocks: u64 = 0 => Whole(0, 1_000_000_000_000); none(0) unit "blocks" title "Ask above this many blocks" mark(normal),
        /// Whether /delchunks asks for it.
        delete_chunks: bool = true => Switch; title "Ask before deleting chunks" mark(careful),
        /// Whether /schem delete * asks for it.
        delete_schematics: bool = true => Switch; title "Ask before deleting all schematics" mark(careful),
    }
}

settings! {
    pub struct Progress {
        /// Whether players see above the hotbar how far a long edit is.
        show: bool = true => Switch; title "Show progress" mark(normal),
        /// Seconds an edit has to run before they do.
        after_seconds: u32 = 2 => Whole(0, 3_600); unit "seconds" title "Show it after" mark(normal),
    }
}

settings! {
    pub struct Blocks {
        /// Blocks that nobody without the permission souledit.anyblock may place, such as ["bedrock",
        /// "#minecraft:beds"]: a pattern with them is refused, and pasting, stacking and all other
        /// edits leave them out. Only //undo brings back what was there. With # in front they are
        /// tags of the game.
        disallowed: Vec<String> = Vec::new() => List(BlockOrTag, 10_000); title "Blocks nobody may place" mark(careful),
    }
}

settings! {
    pub struct Patterns {
        /// Whether the patches of #simplex, #perlin, #voronoi and #rmf lie at the same places in every
        /// edit, so that neighbouring edits fit together. With false each edit has patches of its own.
        fixed_noise: bool = true => Switch; title "The same patches in every edit" mark(normal),
    }
}

settings! {
    pub struct Senders {
        /// Whether command blocks, functions and /execute may run SoulEdit's commands. They do so without
        /// any check of permissions.
        command_blocks: bool = false => Switch; title "Command blocks may run commands" mark(power),
    }
}

settings! {
    pub struct Session {
        /// Days until the selection, clipboard, history and settings of a player who does not come back
        /// are deleted.
        keep_days: u32 = 14 => Whole(1, 36_500); unit "days" title "Keep sessions" mark(careful),
    }
}

settings! {
    pub struct SideEffects {
        /// Whether the blocks around an edit react to it: sand falls, water flows, fences connect.
        /// Makes edits much slower, and //undo does not take back what the blocks do then. Players switch
        /// it for themselves with //perf.
        neighbors: bool = false => Switch; title "Blocks around react" mark(careful),
    }
}

settings! {
    pub struct Chunks {
        /// Whether edits generate chunks that nobody has ever been to. With false they leave them out and
        /// tell their number. Commands that only read never generate any.
        generate_missing: bool = true => Switch; title "Generate missing chunks" mark(normal),
        /// How many chunks along each side //regen generates together. More are faster per chunk and take more
        /// memory: about 24 MB for 16. The squares lie on a fixed grid, so another number can change single
        /// blocks of the result.
        regen_side: u32 = 16 => Whole(1, 32); unit "chunks" title "Chunks //regen generates together" mark(normal),
        /// Days for which /restorechunks can bring back what /delchunks has deleted. Until then it takes as
        /// much disk as before, in the folder "trim" of the server. 0 means that it cannot be brought back.
        restore_days: u32 = 14 => Whole(0, 36_500); unit "days" title "Deleted chunks can be restored" mark(careful),
        /// Megabytes of disk for that. The oldest deletions go first; the last one stays whatever its size.
        restore_mb: u32 = 4_096 => Whole(0, 100_000_000); unit "MB" title "Disk for deleted chunks" mark(careful),
        /// /delchunks stops when fewer megabytes than this are free on the disk.
        min_free_mb: u32 = 1_024 => Whole(0, 100_000_000); unit "MB" title "Disk that stays free" mark(careful),
        /// Chunks around the spawn of the world that /delchunks leaves alone, in each direction. In the End it
        /// is the exit portal, which does not come back. -1 means that it leaves none alone.
        keep_spawn: i32 = 2 => Whole(-1, 64); none(-1) unit "chunks" title "Keep chunks around the spawn" mark(careful),
        /// The same around beds, respawn anchors and the places where players have died or left the game.
        keep_homes: i32 = -1 => Whole(-1, 64); none(-1) unit "chunks" title "Keep chunks around homes" mark(careful),
    }
}

settings! {
    pub struct Fast {
        /// What //fast on does: "no-history" writes edits without a history, so that they cannot be undone;
        /// "side-effects" keeps the history and leaves out all side effects of //perf.
        mode: FastMode = FastMode::NoHistory => FAST_MODES; title "What //fast does" mark(careful),
    }
}

settings! {
    pub struct Protection {
        /// Whether every edit, also //undo and //redo, leaves out blocks in protected areas that the player
        /// may not edit. The permission souledit.bypass.regions has the same effect as false for a single
        /// player.
        region_restrictions: bool = true => Switch; title "Edits respect protected areas" mark(power),
    }
}

settings! {
    pub struct Inventory {
        /// Whether players pay for the blocks their edits place with items of their inventory. What they do
        /// not have is left out and listed. //undo gives back the items of blocks that still stand there.
        /// Operators do not pay unless the permission souledit.inventory.unrestricted is taken from them;
        /// the console and command blocks never do. Contents of chests and entities are not pasted by those
        /// who pay.
        enable: bool = false => Switch; title "Players pay for blocks" mark(careful),
        /// Whether players in creative mode do not pay.
        free_in_creative: bool = false => Switch; title "Creative mode pays nothing" mark(careful),
        /// Whether players who pay get the items of the blocks their edits remove, as far as they fit into the
        /// inventory. //undo then takes them again, and leaves out what is missing.
        give_back: bool = false => Switch; title "Give back removed blocks" mark(careful),
        /// Blocks that cost nothing. With # in front they are tags of the game.
        free: Vec<String> = ["minecraft:water", "minecraft:lava", "minecraft:fire"]
            .map(str::to_owned).into() => List(BlockOrTag, 10_000); title "Free blocks" mark(careful),
        /// Blocks that nobody who pays can place, in the same way.
        never: Vec<String> = Vec::new() => List(BlockOrTag, 10_000); title "Blocks that cannot be paid for" mark(careful),
    }
}

settings! {
    pub struct Engine {
        /// Milliseconds per tick and world that edits may take on the world's thread. The server needs about
        /// as much again on other threads, to compute light and to send the blocks.
        tick_budget_ms: u32 = 8 => Whole(1, 40); restart unit "ms" title "Time per tick" mark(careful),
        /// Ticks shall not take longer than this many milliseconds: the closer they are, the less time edits
        /// get.
        target_tick_ms: u32 = 40 => Whole(10, 1000); restart unit "ms" title "Longest tick" mark(careful),
        /// Milliseconds per tick that edits always get, so that they end on an overloaded server too.
        min_budget_ms: u32 = 1 => Whole(1, 40); restart unit "ms" title "Least time per tick" mark(careful),
        /// Megabytes of blocks that all running edits hold together at most, however large they are. 0 means
        /// 256, in the WASM build 32. There it has to fit, together with the clipboards, into the memory of the
        /// plugin, 128 MiB unless plugins/wasm/permissions.toml allows more.
        memory_mb: u32 = 0 => MB; restart unit "MB" title "Memory for edits" mark(careful),
        /// Threads that compute edits. 0 means half of the processor's cores, at most 8. The WASM build
        /// always has one.
        workers: u32 = 0 => Whole(0, 64); restart unit "threads" title "Threads" mark(careful),
    }
}

settings! {
    pub struct Clipboard {
        /// Megabytes of memory that the clipboards of all players and the blocks of running //move and
        /// //stack take together at most. What does not fit goes to disk. 0 means 64, in the WASM build 16.
        memory_mb: u32 = 0 => MB; restart unit "MB" title "Memory for clipboards" mark(careful),
        /// Megabytes of disk that a clipboard takes at most. Every player's clipboard is kept there for the
        /// next visit. 0 means 1024, in the WASM build 256.
        max_file_mb: u32 = 0 => MB; unit "MB" title "Largest clipboard on disk" mark(careful),
    }
}

settings! {
    pub struct Schematics {
        /// The folder of the schematics, from the folder of this file.
        folder: String = "schematics".to_owned() => Text; title "Folder of the schematics" mark(power),
        /// Whether every player has a folder of their own in it, named by their UUID. Those with
        /// souledit.schematic.others also reach the folders of others, with the UUID before the name.
        per_player: bool = false => Switch; title "A folder for each player" mark(careful),
        /// Whether links in the folder are followed, wherever they lead.
        allow_symlinks: bool = false => Switch; title "Follow links" mark(power),
        /// Whether files of older versions of the game are loaded, also .schematic files from before
        /// Minecraft 1.13. Their blocks, chests, signs, entities and biomes are upgraded. Many full chests
        /// take a while.
        load_older: bool = true => Switch; title "Load files of older versions" mark(normal),
        /// How many of the threads that compute edits upgrade a file at the same time. Edits go first. 0
        /// means as many as there are. The WASM build always has one.
        upgrade_workers: u32 = 0 => Whole(0, 64); unit "threads" title "Threads for upgrades" mark(normal),
        /// Megabytes of memory that the server may need at the same time to upgrade files. 200 are enough for
        /// the largest chest, sign or entity that it takes, one with 2 MB of data. With less, the largest ones
        /// lose their data. The blocks of a .schematic file come all the same, only slower.
        upgrade_memory_mb: u32 = 200 => Whole(1, 65_536); unit "MB" title "Memory for upgrades" mark(careful),
    }
}

settings! {
    pub struct Web {
        /// The servers from which players with the permission souledit.web may load schematics and images,
        /// as in /schem load https://example.com/house.schem. Each name means only itself, "*.example.com"
        /// all names below it, and "example.com:8443" a port other than 443. With an empty list nobody
        /// loads anything. Name only servers you trust with what lies on them. Servers in your own network
        /// are never asked. The WASM build has no access to the web at all.
        allowed_hosts: Vec<AllowedHost> = Vec::new() => List(HostRule, 1_000); title "Servers to load from" mark(power),
        /// Where /schem share and /download send a clipboard, by the name players choose it with:
        /// { site = "https://example.com/upload/secret" }. The first one in the order of the names counts
        /// when none is named. A program of yours has to answer there; docs/for-operators.md says how. Only
        /// the operator sees the address, so it can hold a secret. With none nobody can share.
        destinations: BTreeMap<String, Address> = BTreeMap::new() => Table(AddressRule, 100); title "Where builds are shared" secret mark(power),
        /// The most megabytes of a file that is loaded or shared.
        max_file_mb: u32 = 50 => Whole(1, 1_000); unit "MB" title "Largest file" mark(careful),
        /// The most megabytes of a loaded schematic once it is unpacked.
        max_unpacked_mb: u32 = 1_024 => Whole(1, 8_192); unit "MB" title "Largest file once unpacked" mark(careful),
        /// Seconds that a file may take on its way.
        timeout_seconds: u32 = 60 => Whole(1, 600); unit "seconds" title "Longest transfer" mark(normal),
        /// How many files may be on their way or, once they have come, be read at once, for all players
        /// together. Everybody has one at a time.
        max_transfers: u32 = 4 => Whole(1, 64); title "Transfers at once" mark(careful),
        /// A PEM file with certificates of authorities to trust besides those of the system, from the
        /// folder of this file. "" means only those of the system.
        certificates: String = String::new() => Text; title "More certificates" mark(power),
    }
}

settings! {
    pub struct Snapshots {
        /// The folder with the backups of the worlds, out of which /restore brings back a selection. It is
        /// only read. From the folder of the server, where the default is the one Soulshale puts its own
        /// backups in; for the WASM build from the folder of this file, and it gets those of the server
        /// with /wasm grant souledit backups.read. Copies of folders, .zip, .tar, .tar.gz and
        /// .tar.zst files work too, if the time is in their name. "" switches /restore and /snapshot off.
        folder: String = "backups".to_owned() => Text; title "Folder of the backups" mark(power),
        /// The time zone of the times in the names of the backups, and of dates typed by players who have not
        /// chosen one with /souledit tz: a name such as "Europe/Berlin" or a distance such as "+02:00". ""
        /// is that of the server. The times in the names of Soulshale's own backups are always in UTC.
        time_zone: String = String::new() => ZoneName; title "Time zone of the backups" mark(normal),
        /// Whether backups of older versions of the game can be used, from Minecraft 1.13 on. Their blocks,
        /// chests, signs, entities and biomes are upgraded, with the threads and the memory of [schematics].
        load_older: bool = true => Switch; title "Use backups of older versions" mark(normal),
        /// Megabytes of disk that a /restore may take until it is over. Backups that are packed have to be
        /// unpacked first, but only the parts of them that are needed.
        max_unpacked_mb: u32 = 4_096 => Whole(1, 100_000_000); unit "MB" title "Disk for unpacking" mark(careful),
    }
}

settings! {
    pub struct Wand {
        /// The item that selects: left click sets the first point, right click the second.
        item: String = "minecraft:wooden_axe".to_owned() => Id; title "Item that selects" mark(normal),
        /// The item //wand -n gives, to move with.
        navigation_item: String = "minecraft:compass".to_owned() => Id; title "Item to move with" mark(normal),
        /// How many blocks away a block may be to which a left click with that wand goes.
        navigation_range: u32 = 100 => Whole(1, 1000); unit "blocks" title "Range of that item" mark(normal),
    }
}

settings! {
    pub struct Selecting {
        /// Whether //chunk selects the whole height of the world instead of 256 blocks.
        chunk_full_height: bool = false => Switch; title "//chunk selects the whole height" mark(normal),
        /// Whether players see the outline of their selection without typing //drawsel.
        draw_default: bool = false => Switch; title "Always show the outline" mark(normal),
    }
}

settings! {
    pub struct Outline {
        /// The block the lines of //drawsel are made of. Changes of this section show with the next change
        /// of the selection.
        line_block: String = "minecraft:red_concrete".to_owned() => Id; title "Block of the lines" mark(normal),
        /// The block around the first point.
        first_block: String = "minecraft:lime_stained_glass".to_owned() => Id; title "Block at the first point" mark(normal),
        /// The block around all other points.
        point_block: String = "minecraft:light_blue_stained_glass".to_owned() => Id; title "Block at the other points" mark(normal),
        /// How thick the lines are, in blocks.
        line_width: f64 = 0.06 => Decimal(0.01, 1.0); title "Thickness of the lines" unit "blocks" mark(normal),
        /// Whether players with the client mod WorldEdit CUI see their selection through it, without typing
        /// //drawsel. Nothing is sent to players without it.
        client_mod: bool = true => Switch; title "Show it in WorldEdit CUI" mark(normal),
    }
}

settings! {
    pub struct Trace {
        /// How many blocks away a block may be that a player looks at, for commands such as //hpos1.
        max_range: u32 = 300 => Whole(1, 1000); unit "blocks" title "Longest look" mark(normal),
    }
}

/// The blocks that make up the ground of the three worlds.
const NATURAL: [&str; 38] = [
    "#minecraft:dirt",
    "#minecraft:grass_blocks",
    "#minecraft:base_stone_overworld",
    "#minecraft:base_stone_nether",
    "#minecraft:sand",
    "#minecraft:terracotta",
    "#minecraft:ice",
    "#minecraft:coal_ores",
    "#minecraft:copper_ores",
    "#minecraft:iron_ores",
    "#minecraft:gold_ores",
    "#minecraft:redstone_ores",
    "#minecraft:lapis_ores",
    "#minecraft:diamond_ores",
    "#minecraft:emerald_ores",
    "minecraft:grass_block",
    "minecraft:podzol",
    "minecraft:mycelium",
    "minecraft:mud",
    "minecraft:moss_block",
    "minecraft:pale_moss_block",
    "minecraft:gravel",
    "minecraft:clay",
    "minecraft:sandstone",
    "minecraft:red_sandstone",
    "minecraft:snow_block",
    "minecraft:powder_snow",
    "minecraft:calcite",
    "minecraft:dripstone_block",
    "minecraft:sulfur",
    "minecraft:cinnabar",
    "minecraft:magma_block",
    "minecraft:obsidian",
    "minecraft:soul_sand",
    "minecraft:soul_soil",
    "minecraft:crimson_nylium",
    "minecraft:warped_nylium",
    "minecraft:end_stone",
];

settings! {
    pub struct Brushes {
        /// Whether brushes can be bound to blocks. Such a block cannot be placed while it is a brush.
        allow_blocks: bool = true => Switch; title "Brushes on blocks" mark(normal),
        /// How many clicks with brushes and tools wait for the edit of an earlier one. Further ones do
        /// nothing. max-waiting of the limits holds too.
        max_waiting: u32 = 10 => Whole(1, 1_000); title "Waiting clicks" mark(normal),
        /// The folder of the images for //image and for brushes such as heightmap, from the folder of this
        /// file. The images are PNG files.
        image_folder: String = "heightmaps".to_owned() => Text; title "Folder of the images" mark(power),
        /// The most pixels such an image may have along each side.
        max_image_size: u32 = 4_096 => Whole(16, 16_384); title "Largest image" unit "pixels" mark(normal),
        /// The most schematics that a brush reads from a folder.
        max_schematics: u32 = 100 => Whole(1, 1_000); title "Schematics of a folder" mark(normal),
        /// How many blocks from the clicked one the copypaste brush looks for parts of an object. The memory
        /// it needs meanwhile grows with the cube of this.
        copy_reach: u32 = 32 => Whole(1, 48); title "Reach of the copypaste brush" unit "blocks" mark(normal),
        /// How many blocks from the clicked one an outline may reach that /brush spline -o joins.
        outline_reach: u32 = 128 => Whole(1, 1_000); title "Reach of a joined outline" unit "blocks" mark(normal),
        /// The most commands that one click with the command brushes runs.
        max_commands: u32 = 100 => Whole(1, 1_000); title "Commands of a click" mark(careful),
        /// The most brushes that a player can save with /savebrush.
        max_saved: u32 = 50 => Whole(0, 1_000); title "Saved brushes of a player" mark(normal),
        /// The most brushes that can be saved for everybody with /savebrush -g.
        max_shared: u32 = 200 => Whole(0, 1_000); title "Saved brushes for everybody" mark(normal),
        /// How many ticks pass between two looks at where a player with /visualize aims.
        preview_ticks: u32 = 4 => Whole(1, 100); unit "ticks" title "Preview every" mark(normal),
        /// The block that shows them what the next click changes.
        preview_block: String = "minecraft:glass".to_owned() => Id; title "Block of the preview" mark(normal),
        /// The most blocks they are shown at once. Of a click that changes more they see the box around it,
        /// in the lines of [outline].
        preview_blocks: u32 = 4_096 => Whole(1, 32_768); unit "blocks" title "Blocks of the preview" mark(normal),
        /// What /brush smooth -n takes for natural ground: blocks, and with # in front the tags of the
        /// game. It leaves out everything else, such as buildings.
        natural_blocks: Vec<String> = NATURAL.map(str::to_owned).into() => List(BlockOrTag, 1_000); title "Natural ground" mark(normal),
    }
}

settings! {
    pub struct Butcher {
        /// The radius of /butcher when none is typed. -1 means all loaded chunks of the world.
        default_radius: i32 = -1 => Whole(-1, 30_000_000); title "Usual radius" unit "blocks" mark(normal),
        /// How far /butcher and /brush butcher reach at most, for everybody. -1 means no limit but
        /// max-radius and max-brush-radius of the player.
        max_radius: i32 = -1 => Whole(-1, 30_000_000); title "Largest radius" none(-1) unit "blocks" mark(careful),
    }
}

settings! {
    pub struct Tools {
        /// The blocks that /tool cycler works on, such as ["oak_stairs", "lever"]. With an empty list it
        /// works on all. The permission souledit.tool.cycler.any has the same effect for a single player.
        cycler_blocks: Vec<String> = Vec::new() => List(Id, 10_000); title "Blocks for the cycler" mark(careful),
        /// How many blocks a tree may have that /tool deltree removes. A larger one stays.
        deltree_max_blocks: u32 = 10_000 => Whole(1, 100_000); unit "blocks" title "Largest tree" mark(normal),
        /// How far from the clicked block, in each direction, it looks for the tree.
        deltree_range: u32 = 64 => Whole(1, 128); unit "blocks" title "Reach for a tree" mark(normal),
        /// How many characters of a block's data /tool info shows.
        info_max_length: u32 = 1_000 => Whole(0, 10_000); unit "characters" title "Length of block data" mark(normal),
        /// How many edits /tool inspect lists on a page.
        inspect_lines: u32 = 10 => Whole(1, 50); title "Edits on a page" mark(normal),
        /// The radius of the //frb that a click on such a line fills in.
        inspect_radius: u32 = 10 => Whole(1, 100_000); unit "blocks" title "Radius of a rollback" mark(normal),
    }
}

settings! {
    pub struct SuperPickaxe {
        /// How far /superpickaxe area and recursive may reach.
        max_range: u32 = 5 => Whole(0, 16); title "Largest range" unit "blocks" mark(normal),
        /// Whether a block that the super pickaxe breaks drops as an item.
        drops: bool = true => Switch; title "Drop broken blocks" mark(normal),
        /// The same for /superpickaxe area and recursive, which break many blocks at once.
        drops_many: bool = true => Switch; title "Drop them for many blocks too" mark(normal),
    }
}

settings! {
    pub struct Navigation {
        /// How thick a wall may be that /thru goes through, and how far away it may begin.
        max_wall: u32 = 6 => Whole(1, 64); unit "blocks" title "Thickest wall" mark(normal),
        /// How many blocks lower than before the ground behind the wall may be.
        max_drop: u32 = 2 => Whole(0, 64); unit "blocks" title "Deepest step" mark(normal),
        /// What keeps players up after /ceil and /up: "glass" puts a block of glass below their feet,
        /// "flight" lets them fly, if they may; for others it is glass too.
        hold: Hold = Hold::Glass => HOLDS; title "What keeps players up" mark(normal),
    }
}

settings! {
    pub struct Naturalizing {
        /// What //naturalize takes for ground and turns into grass, dirt and stone: blocks, and with # in
        /// front the tags of the game.
        ground: Vec<String> = ["#minecraft:dirt", "#minecraft:grass_blocks", "#minecraft:base_stone_overworld"]
            .map(str::to_owned).into() => List(BlockOrTag, 100); title "What counts as ground" mark(normal),
        /// The block on top.
        top: String = "minecraft:grass_block".to_owned() => Id; title "Top block" mark(normal),
        /// The block below it.
        soil: String = "minecraft:dirt".to_owned() => Id; title "Block below it" mark(normal),
        /// How many layers of that there are.
        soil_depth: u32 = 3 => Whole(0, 64); title "Layers below the top" unit "blocks" mark(normal),
        /// The block of all deeper layers.
        stone: String = "minecraft:stone".to_owned() => Id; title "Block of the deeper layers" mark(normal),
    }
}

settings! {
    pub struct Plants {
        /// How many blocks above and below you /forestgen and /pumpkins look for ground.
        height: u32 = 10 => Whole(1, 256); unit "blocks" title "Height to look for ground" mark(normal),
        /// In how many percent of the columns with grass /pumpkins starts a patch.
        pumpkin_density: f64 = 2.0 => Decimal(0.0, 100.0); unit "%" title "Pumpkin patches" mark(normal),
        /// Flowers that //flora does not plant.
        left_out: Vec<String> = vec!["minecraft:wither_rose".to_owned()] => List(Id, 1_000); title "Flowers left out" mark(normal),
    }
}

settings! {
    pub struct Digging {
        /// What //caves leaves where it is, besides water, lava and the blocks next to them: blocks, and
        /// with # in front the tags of the game.
        keep: Vec<String> = vec!["minecraft:bedrock".to_owned()] => List(BlockOrTag, 1_000); title "Blocks left in place" mark(normal),
    }
}

/// The name of a time zone, or nothing.
#[derive(Clone, Copy, Debug)]
struct ZoneName;

impl Rule for ZoneName {
    type Value = String;

    fn read(&self, value: &Value<'_>) -> Result<String, Message> {
        let text = value.as_str();
        let known = text.filter(|text| text.is_empty() || Zone::known(text).is_some());
        let unknown = || Message::new("common.config.not-time-zone");
        known.map(str::to_owned).ok_or_else(unknown)
    }

    fn write(&self, value: &String) -> String {
        Text.write(value)
    }

    fn shape(&self) -> Shape {
        Shape::TEXT
    }
}

/// A permission of the plugin, or all below one with `.*` at the end.
#[derive(Clone, Copy, Debug)]
struct Node;

impl Rule for Node {
    type Value = String;

    fn read(&self, value: &Value<'_>) -> Result<String, Message> {
        let text = value.as_str().unwrap_or_default();
        let node = text.strip_suffix(".*").unwrap_or(text);
        let is_valid = |part: &str| {
            let is_known =
                |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_-".contains(&b);
            !part.is_empty() && part.bytes().all(is_known)
        };
        let is_ours = text.starts_with("souledit.") && node.split('.').all(is_valid);
        is_ours
            .then(|| text.to_owned())
            .ok_or_else(|| Message::new("common.config.not-permission"))
    }

    fn write(&self, value: &String) -> String {
        format!("\"{value}\"")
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

    fn shape(&self) -> Shape {
        Shape::text(1, None)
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
        // 119 settings, 68 defaults of commands, sixteen ores and seventeen limits.
        assert_eq!(parts.iter().map(entries).sum::<usize>(), 220);
    }

    #[test]
    fn every_setting_says_what_it_gives_power_over() {
        let parts = Settings::default().parts("").into_iter();
        let unmarked = parts.flat_map(|part| {
            let entries = part.entries.into_iter();
            let entries = entries.filter(|entry| entry.marks.mark.is_none());
            entries.map(move |entry| format!("{}.{}", part.path, entry.name))
        });
        let unmarked: Vec<_> = unmarked.collect();
        // Whoever shows settings takes these for ones that give power.
        assert!(unmarked.is_empty(), "{unmarked:?}");
    }

    #[test]
    fn a_file_of_the_first_version_gets_the_present_colors_and_keeps_what_was_set() {
        let folder = soulkit::testing::folder("former-colors");
        let path = folder.join(FILE);
        let former = "config-version = 1\n\n[colors]\nresult = \"light_purple\"\nvalue = \"aqua\"\n\
                      place = \"green\"\nlabel = \"yellow\"\n";
        std::fs::write(&path, former).unwrap();
        let (settings, problems) = soulkit::config::load::<Settings>(&path, FILE);
        let colors = Colors {
            value: soulkit::palette::Style::of(soulkit::palette::Color::Aqua),
            ..Colors::default()
        };
        assert_eq!(settings.colors, colors);
        assert!(problems.iter().all(soulkit::config::Problem::is_notice));
        let told: Vec<_> = problems.iter().map(|one| format!("{one:?}")).collect();
        assert!(
            told.iter().any(|one| one.contains("colors.place")),
            "{told:?}"
        );
        assert!(
            !told.iter().any(|one| one.contains("colors.label")),
            "{told:?}"
        );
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

    #[test]
    fn defaults_of_commands_are_checked_as_if_typed() {
        let right =
            "[defaults]\nforest-tree = 'mod:elm'\nschem-save-format = 'schem'\nflora-density = 2.5";
        assert_eq!(Settings::parse(FILE, right).1, []);
        let wrong = "[defaults]\nforest-tree = 'an oak'\nschem-save-format = 'png'\nflora-density = 101\n\
                     green-radius = -1\npumpkins-size = 2.5";
        let (settings, problems) = Settings::parse(FILE, wrong);
        assert_eq!(settings, Settings::default());
        let lines: Vec<_> = problems.iter().map(|problem| problem.line).collect();
        assert_eq!(lines, [2, 3, 4, 5, 6].map(Some));
    }
}
