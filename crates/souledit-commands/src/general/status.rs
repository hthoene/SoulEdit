//! `/souledit status`: what the plugin is doing and what it costs.

use std::path::Path;

use crate::common::message::{Message, Tone};
use crate::{Command, Outcome, SenderKind};

pub const COMMAND: Command = Command {
    group: Some(&super::SOULEDIT),
    names: &["status"],
    familiar: &[],
    permission: "souledit.status",
    sender: SenderKind::Any,
    text: "general.status",
    params: &[],
    run: |_, call| {
        let sessions = call.state.sessions.count();
        let folder = call.state.sessions.folder().to_owned();
        Ok(Outcome::Later(Box::new(move |host| {
            let mut lines = vec![
                Message::new("general.status.title").tone(Tone::Accent),
                Message::new("general.status.sessions")
                    .arg(sessions)
                    .arg(size_kb(&folder)),
            ];
            if let Some(tick_ms) = host.tick_ms() {
                lines.push(Message::new("general.status.tick").arg(format!("{tick_ms:.1}")));
            }
            lines
        })))
    },
};

/// The size of all files below a folder in KiB, rounded up. What cannot be read does not count.
fn size_kb(folder: &Path) -> u64 {
    fn size(folder: &Path) -> u64 {
        let Ok(entries) = std::fs::read_dir(folder) else {
            return 0;
        };
        let sizes = entries.flatten().map(|entry| match entry.metadata() {
            Ok(data) if data.is_dir() => size(&entry.path()),
            data => data.map_or(0, |data| data.len()),
        });
        sizes.sum()
    }
    size(folder).div_ceil(1024)
}

#[cfg(test)]
mod tests {
    use crate::testing::Server;

    #[test]
    fn counts_sessions_and_their_files() {
        let server = Server::new("status");
        assert_eq!(
            server.type_line("/souledit status")[1..],
            ["Sessions: 1 in memory, 0 KiB on disk", "Server: 3.2 ms per tick"]
        );
        server.type_line("//limit 5");
        assert!(server.state.sessions.save_all().is_empty());
        assert!(server.type_line("/souledit status")[1].contains(" 1 KiB"));
    }
}
