//! The settings of `config.toml`.

use std::path::Path;
use std::{fs, io};

use crate::common::config::{Problem, Reader};
use crate::common::message::Message;
use crate::limits::LimitGroups;

/// The name of the file.
const FILE: &str = "config.toml";
/// The file as it is written when there is none.
const DEFAULT_FILE: &str = include_str!("../../../package/config.toml");
/// The newest `config-version` we know.
const VERSION: u32 = 1;

/// All settings. A new one is a field, its default, a line in `read` and an entry in
/// `package/config.toml`.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent switches of an admin"
)]
pub struct Settings {
    /// `commands.familiar-names`: whether names known from elsewhere are registered.
    pub familiar_names: bool,
    /// `senders.command-blocks`: whether senders other than players and the console are served.
    pub command_blocks: bool,
    /// `session.keep-days`: days until the session of a player who does not come back is deleted.
    pub keep_days: u32,
    /// `side-effects.neighbors`: whether the blocks around an edit react to it.
    pub neighbors: bool,
    /// `chunks.generate-missing`: whether edits generate chunks that never were.
    pub generate_missing: bool,
    /// `fast.mode`: what `//fast` does.
    pub fast_mode: FastMode,
    /// `protection.region-restrictions`: whether edits leave out what a protection plugin does not
    /// allow the player.
    pub region_restrictions: bool,
    /// `engine`: the time and memory of edits.
    pub engine: Engine,
    /// `clipboard.memory-mb`: the most memory of all clipboards together; 0 for the default of the
    /// build. Changes take effect after a restart.
    pub clipboard_mb: u32,
    /// `wand` and `selection`: how areas are selected.
    pub selection: Selecting,
    /// `trace.max-range`: how far away a block may be that a player looks at.
    pub trace_range: u32,
    /// `brush.allow-blocks`: whether brushes can be bound to blocks.
    pub brush_blocks: bool,
    /// `limits`: what players may do.
    pub limits: LimitGroups,
}

/// The time and memory of edits. Changes take effect after a restart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Engine {
    /// `tick-budget-ms`: the most time per tick and world.
    pub budget_ms: u32,
    /// `target-tick-ms`: the time a whole tick may take before edits get less.
    pub target_tick_ms: u32,
    /// `min-budget-ms`: the least time per tick.
    pub min_budget_ms: u32,
    /// `memory-mb`: the most memory of all edits together; 0 for the default of the build.
    pub memory_mb: u32,
    /// `workers`: threads that compute; 0 for the default of the machine.
    pub workers: u32,
}

impl Default for Engine {
    fn default() -> Self {
        Self {
            budget_ms: 8,
            target_tick_ms: 40,
            min_budget_ms: 1,
            memory_mb: 0,
            workers: 0,
        }
    }
}

impl Engine {
    fn read(&mut self, reader: &mut Reader<'_>) {
        reader.whole("engine.tick-budget-ms", &mut self.budget_ms, 1..=40);
        reader.whole("engine.target-tick-ms", &mut self.target_tick_ms, 10..=1000);
        reader.whole("engine.min-budget-ms", &mut self.min_budget_ms, 1..=40);
        reader.whole("engine.memory-mb", &mut self.memory_mb, 0..=65_536);
        reader.whole("engine.workers", &mut self.workers, 0..=64);
    }
}

/// How areas are selected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selecting {
    /// `wand.item`: the item that selects.
    pub wand: String,
    /// `wand.navigation-item`: the item that moves its player.
    pub navigation_wand: String,
    /// `selection.chunk-full-height`: whether `//chunk` selects the whole height of the world.
    pub chunk_full_height: bool,
    /// `selection.draw-default`: whether the outline is shown until a player switches it off.
    pub draw_default: bool,
}

impl Default for Selecting {
    fn default() -> Self {
        Self {
            wand: "minecraft:wooden_axe".to_owned(),
            navigation_wand: "minecraft:compass".to_owned(),
            chunk_full_height: false,
            draw_default: false,
        }
    }
}

impl Selecting {
    fn read(&mut self, reader: &mut Reader<'_>) {
        reader.id("wand.item", &mut self.wand);
        reader.id("wand.navigation-item", &mut self.navigation_wand);
        reader.switch("selection.chunk-full-height", &mut self.chunk_full_height);
        reader.switch("selection.draw-default", &mut self.draw_default);
    }
}

/// What `//fast` does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FastMode {
    /// Edits write no history.
    NoHistory,
    /// Edits have no side effects.
    SideEffects,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            familiar_names: true,
            command_blocks: false,
            keep_days: 14,
            neighbors: false,
            generate_missing: true,
            fast_mode: FastMode::NoHistory,
            region_restrictions: true,
            engine: Engine::default(),
            clipboard_mb: 0,
            selection: Selecting::default(),
            trace_range: 300,
            brush_blocks: true,
            limits: LimitGroups::default(),
        }
    }
}

impl Settings {
    /// Reads the settings from the text of a file. Wrong values keep their defaults.
    pub fn parse(text: &str) -> (Self, Vec<Problem>) {
        let mut reader = Reader::new(FILE, text);
        let mut settings = Self::default();
        settings.read(&mut reader);
        (settings, reader.finish())
    }

    fn read(&mut self, reader: &mut Reader<'_>) {
        let mut version = VERSION;
        reader.whole("config-version", &mut version, 1..=VERSION);
        reader.switch("commands.familiar-names", &mut self.familiar_names);
        reader.switch("senders.command-blocks", &mut self.command_blocks);
        reader.whole("session.keep-days", &mut self.keep_days, 1..=36_500);
        reader.switch("side-effects.neighbors", &mut self.neighbors);
        reader.switch("chunks.generate-missing", &mut self.generate_missing);
        let modes = [
            ("no-history", FastMode::NoHistory),
            ("side-effects", FastMode::SideEffects),
        ];
        reader.choice("fast.mode", &mut self.fast_mode, &modes);
        reader.switch(
            "protection.region-restrictions",
            &mut self.region_restrictions,
        );
        self.engine.read(reader);
        reader.whole("clipboard.memory-mb", &mut self.clipboard_mb, 0..=65_536);
        self.selection.read(reader);
        reader.whole("trace.max-range", &mut self.trace_range, 1..=1000);
        reader.switch("brush.allow-blocks", &mut self.brush_blocks);
        self.limits.read(reader);
    }

    /// Reads the file in a folder; writes it first when there is none. Without a readable file
    /// the defaults hold.
    pub fn load(folder: &Path) -> (Self, Vec<Problem>) {
        let path = folder.join(FILE);
        let failed = |error: &io::Error| {
            let what = Message::new("common.config.unreadable").arg(error.to_string());
            vec![Problem {
                file: FILE.to_owned(),
                line: None,
                key: String::new(),
                what,
            }]
        };
        match fs::read_to_string(&path) {
            Ok(text) => Self::parse(&text),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                let written =
                    fs::create_dir_all(folder).and_then(|()| fs::write(&path, DEFAULT_FILE));
                let problems = written.err().map_or_else(Vec::new, |error| failed(&error));
                (Self::default(), problems)
            }
            Err(error) => (Self::default(), failed(&error)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_file_says_what_holds_without_it() {
        assert_eq!(Settings::parse(DEFAULT_FILE), (Settings::default(), vec![]));
    }

    #[test]
    fn the_default_file_names_every_setting_and_explains_it() {
        // An unknown version of each value: whatever is read is a problem then.
        let broken = DEFAULT_FILE
            .lines()
            .map(|line| match line.split_once(" = ") {
                Some((key, _)) if !line.starts_with('#') => format!("{key} = []"),
                _ => line.to_owned(),
            })
            .collect::<Vec<_>>()
            .join("\n");
        let (settings, problems) = Settings::parse(&broken);
        assert_eq!(settings, Settings::default());
        // Version, nineteen settings and fourteen limits.
        assert_eq!(problems.len(), 34);
        let unknown = Message::new("common.config.unknown-key");
        assert!(problems.iter().all(|problem| problem.what != unknown));

        let mut explained = false;
        for line in DEFAULT_FILE.lines() {
            if line.is_empty() || line.starts_with('[') {
                explained = false;
            } else if line.starts_with('#') {
                explained = true;
            } else {
                assert!(explained, "{line}");
            }
        }
    }

    #[test]
    fn a_wrong_value_keeps_its_default_and_names_its_line() {
        let (settings, problems) =
            Settings::parse("[session]\nkeep-days = 0\n[side-effects]\nneighbors = true");
        assert_eq!((settings.keep_days, settings.neighbors), (14, true));
        assert_eq!(problems.len(), 1);
        assert_eq!(problems[0].line, Some(2));
        assert_eq!(problems[0].key, "session.keep-days");
    }

    #[test]
    fn a_missing_file_is_written() {
        let folder = crate::common::testing::folder("settings");
        assert_eq!(Settings::load(&folder), (Settings::default(), vec![]));
        fs::write(folder.join(FILE), "session.keep-days = 3").unwrap();
        assert_eq!(Settings::load(&folder).0.keep_days, 3);
    }
}
