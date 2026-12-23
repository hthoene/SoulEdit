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
pub struct Settings {
    /// `commands.familiar-names`: whether names known from elsewhere are registered.
    pub familiar_names: bool,
    /// `senders.command-blocks`: whether senders other than players and the console are served.
    pub command_blocks: bool,
    /// `session.keep-days`: days until the session of a player who does not come back is deleted.
    pub keep_days: u32,
    /// `side-effects.neighbors`: whether the blocks around an edit react to it.
    pub neighbors: bool,
    /// `fast.mode`: what `//fast` does.
    pub fast_mode: FastMode,
    /// `limits`: what players may do.
    pub limits: LimitGroups,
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
            fast_mode: FastMode::NoHistory,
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
        let modes = [
            ("no-history", FastMode::NoHistory),
            ("side-effects", FastMode::SideEffects),
        ];
        reader.choice("fast.mode", &mut self.fast_mode, &modes);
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
        // Version, five settings and fourteen limits.
        assert_eq!(problems.len(), 20);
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
