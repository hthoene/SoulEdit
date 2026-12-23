//! `/souledit reload`: reads settings and texts again.

use std::sync::Arc;

use crate::common::config::Problem;
use crate::common::message::{Message, Tone};
use crate::{Command, Outcome, SenderKind};

pub const COMMAND: Command = Command {
    group: Some(&super::SOULEDIT),
    names: &["reload"],
    familiar: &[],
    permission: "souledit.reload",
    sender: SenderKind::Any,
    text: "general.reload",
    params: &[],
    run: |_, call| {
        let state = Arc::clone(call.state);
        let names = call.settings.familiar_names;
        Ok(Outcome::Later(Box::new(move |host| {
            let settings = state.reload();
            let texts = host.reload_texts();
            let mut lines = Vec::new();
            if !settings.is_empty() {
                lines.push(Message::new("general.reload.kept").tone(Tone::Error));
            } else if texts.is_empty() {
                lines.push(Message::new("general.reload.done"));
            } else {
                lines.push(Message::new("general.reload.texts").tone(Tone::Error));
            }
            lines.extend(settings.iter().chain(&texts).map(Problem::message));
            if state.settings().familiar_names != names {
                lines.push(Message::new("general.reload.restart"));
            }
            lines
        })))
    },
};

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
        assert_eq!(server.state.settings().keep_days, 14);
        server.write("config.toml", "session.keep-days = 3\ncommands.familiar-names = false");
        assert_eq!(server.type_line("/souledit reload").len(), 2);
        assert_eq!(server.state.settings().keep_days, 3);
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
