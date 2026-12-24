//! `/souledit reload`: reads settings and texts again.

use std::sync::Arc;

use soulkit::config::reloaded;
use soulkit::files::Problem;

use crate::{Command, Outcome, blocks};

pub const COMMAND: Command = Command::with(&["reload"], "souledit.reload", |_, call| {
        let state = Arc::clone(call.state);
        let names = call.settings.commands.familiar_names;
        let states = call.context().ok().map(|context| Arc::clone(&context.states));
        Ok(Outcome::Later(Box::new(move |host| {
            let mut lines = reloaded(&state.reload(), &host.reload_texts());
            if let Some(states) = states {
                let unknown = blocks::unknown(&state.settings(), &states);
                lines.extend(unknown.iter().map(Problem::message));
            }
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
    use crate::testing::Server;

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
    fn blocks_the_server_does_not_have_are_named() {
        let server = Server::new("reload-blocks");
        server.write("config.toml", "blocks.disallowed = ['stone', 'stoone', '#stoone']");
        let lines = server.type_line("/souledit reload");
        assert_eq!(lines.len(), 3);
        assert!(lines[1].contains("blocks.disallowed") && lines[1].contains("minecraft:stoone"));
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
