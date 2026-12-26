//! `/souledit reload`: reads settings, texts and the table of block colours again.

use std::sync::Arc;

use soulkit::config::reloaded;
use soulkit::files::Problem;

use crate::{Command, Outcome};

pub const COMMAND: Command = Command::with(&["reload"], "souledit.reload", |_, call| {
        let state = Arc::clone(call.state);
        let names = call.settings.commands.familiar_names;
        let states = call.context().ok().map(|context| Arc::clone(&context.states));
        Ok(Outcome::Later(Box::new(move |host| {
            let mut lines = reloaded(&state.reload(), &host.reload_texts());
            let mut others = state.read_colors();
            others.extend(state.presets.reload());
            if let Some(states) = states {
                others.extend(state.unknown(&states));
            }
            lines.extend(others.iter().map(Problem::message));
            if state.settings().commands.familiar_names != names {
                host.change_names();
            }
            lines
        })))
    })
.within(&super::SOULEDIT)
.text("general.reload");

#[cfg(test)]
mod tests {
    use souledit_core::common::state::Color;

    use crate::testing::{Server, tables};

    #[test]
    fn a_faulty_file_changes_nothing_and_names_its_lines() {
        let server = Server::new("reload");
        assert_eq!(server.type_line("/souledit reload"), ["Settings and texts are up to date."]);
        server.write("config.toml", "[session]\nkeep-days = 3\nkeep-day = 3\n[fast]\nmode = 1");
        assert_eq!(
            server.type_line("/souledit reload"),
            [
                "The settings have errors, so the old ones stay in force:",
                "config.toml:3: session.keep-day: There is no such setting.",
                "config.toml:5: fast.mode: Choose one of: \"no-history\", \"side-effects\".",
            ]
        );
        assert_eq!(server.state.settings().session.keep_days, 14);
        server.write("config.toml", "session.keep-days = 3\ncommands.familiar-names = false");
        assert!(!server.has_new_names.get());
        assert_eq!(server.type_line("/souledit reload").len(), 1);
        assert!(server.has_new_names.get());
        assert_eq!(server.state.settings().session.keep_days, 3);
    }

    #[test]
    fn what_needs_a_restart_is_named_and_waits() {
        let server = Server::new("reload-restart");
        server.write("config.toml", "clipboard.memory-mb = 5\nengine.workers = 3\nwand.item = 'stick'");
        let lines = server.type_line("/souledit reload");
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(lines[1].contains("engine.workers, clipboard.memory-mb"), "{lines:?}");
        let settings = server.state.settings();
        assert_eq!((settings.engine.workers, settings.clipboard.memory_mb), (0, 0));
        assert_eq!(settings.wand.item, "minecraft:stick");
    }

    #[test]
    fn blocks_the_server_does_not_have_are_named() {
        let server = Server::new("reload-blocks");
        server.write("config.toml", "blocks.disallowed = ['stone', 'stoone', '#stoone']");
        let lines = server.type_line("/souledit reload");
        assert_eq!(lines.len(), 3);
        assert!(lines[1].contains("blocks.disallowed") && lines[1].contains("minecraft:stoone"));
    }

    #[test]
    fn the_table_of_colours_is_read_again() {
        let server = Server::new("reload-colours");
        let stone = |server: &Server| {
            let table = tables().states;
            let color = server.state.colors().of(&table, table.parse("stone").unwrap());
            color == Some(Color::rgb(0x10_2030))
        };
        let version = tables().states.data_version().0;
        let write = |version, rows: &str| {
            let head = format!("souledit-block-colors 1\nversion {version} 1.2.3\nblocks 2\n");
            server.write("block-colors.txt", head + rows);
            server.type_line("/souledit reload")
        };
        assert_eq!(write(version, "102030 0 stone\n102030 9 dirt").len(), 1);
        assert!(stone(&server));
        let lines = write(version, "102030 0 stone\n0 0 dirt\n102030 9 mod:none");
        assert_eq!(lines.len(), 4, "{lines:?}");
        assert!(lines[1].starts_with("block-colors.txt:5: "));
        assert!(lines[2].contains("2 blocks") && lines[3].contains("mod:none"));
        let lines = write(version + 1, "102030 0 stone\n102030 9 mod:none");
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(lines[1].contains("1.2.3") && stone(&server));

        server.write("block-colors.txt", [0xff; 99]);
        assert_eq!(server.type_line("/souledit reload").len(), 2);
        assert!(!stone(&server));
    }

    #[test]
    fn faulty_texts_are_named() {
        let server = Server::new("reload-texts");
        std::fs::create_dir_all(server.state.texts()).unwrap();
        server.write("lang/de.json", "{\n\"a\": 1}");
        let lines = server.type_line("/souledit reload");
        assert_eq!(lines.len(), 2);
        assert!(lines[1].starts_with("lang/de.json:2: "), "{}", lines[1]);
    }
}
