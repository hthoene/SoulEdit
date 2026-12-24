//! `/souledit status`: what the plugin is doing and what it costs.

use std::path::Path;

use soulkit::command::Sender;
use soulkit::message::{Message, Tone};

use crate::edit::grouped;
use crate::{Activity, Command, Outcome, RunningEdit};

/// So many edits are listed at most, those that run longest.
const LISTED: usize = 5;

pub const COMMAND: Command = Command::with(&["status"], "souledit.status", |_, call| {
        let sessions = call.state.sessions.count();
        let folder = call.state.sessions.folder().to_owned();
        Ok(Outcome::Later(Box::new(move |host| {
            let mut lines = vec![Message::new("general.status.title").heading()];
            lines.extend(edits(host.activity()));
            lines.push(
                Message::new("general.status.sessions")
                    .arg(sessions)
                    .arg(size_kb(&folder)),
            );
            if let Some(tick_ms) = host.tick_ms() {
                lines.push(Message::new("general.status.tick").arg(format!("{tick_ms:.1}")));
            }
            lines
        })))
    })
.within(&super::SOULEDIT)
.text("general.status");

/// Which edits run and what they cost; one line if there are none.
fn edits(mut now: Activity) -> Vec<Message> {
    if now.running.is_empty() && now.waiting == 0 {
        return vec![Message::new("general.status.idle")];
    }
    let count = now.running.len();
    let mut lines = vec![
        Message::new("general.status.edits")
            .arg(count)
            .arg(now.waiting),
    ];
    now.running.sort_by_key(|edit| std::cmp::Reverse(edit.seconds));
    lines.extend(now.running.iter().take(LISTED).map(line));
    if count > LISTED {
        let more = Message::new("general.status.more").arg(count - LISTED);
        lines.push(more.tone(Tone::Quiet));
    }
    let mib = |bytes: usize| bytes.div_ceil(1 << 20);
    lines.extend([
        Message::new("general.status.speed").arg(grouped(now.blocks_per_second)),
        Message::new("general.status.own-tick").arg(format!("{:.1}", now.tick_ms)),
        Message::new("general.status.memory")
            .arg(mib(now.memory))
            .arg(mib(now.memory_limit)),
    ]);
    lines
}

fn line(edit: &RunningEdit) -> Message {
    let whose = match edit.whose {
        Sender::Console => Message::new("general.status.console"),
        Sender::Block(_, [x, y, z]) => {
            Message::new("general.status.command-block").arg(format!("{x} {y} {z}"))
        }
        Sender::Player(id) | Sender::Entity(id) => {
            let name = edit.name.clone();
            Message::text(name.unwrap_or_else(|| format!("{id:032x}")))
        }
    };
    let what = if edit.is_reading {
        Message::new("general.status.reading").arg(edit.percent)
    } else {
        Message::new("general.status.writing")
            .arg(edit.percent)
            .arg(grouped(edit.changed))
            .arg(edit.seconds)
    };
    Message::new("general.status.edit")
        .arg(whose.tone(Tone::Accent))
        .arg(edit.world.clone())
        .arg(what)
}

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
    use soulkit::command::Sender;

    use crate::testing::Server;
    use crate::{Activity, RunningEdit};

    #[test]
    fn counts_sessions_and_their_files() {
        let server = Server::new("status");
        assert_eq!(
            server.type_line("/souledit status")[1..],
            ["No edit is running.", "Sessions: 1 in memory, 0 KiB on disk", "Server: 3.2 ms per tick"]
        );
        server.type_line("//limit 5");
        while !server.state.save(std::time::SystemTime::now()).unwrap() {}
        assert!(server.type_line("/souledit status")[2].contains(" 1 KiB"));
    }

    #[test]
    fn lists_the_edits_that_run_longest_and_what_all_cost() {
        let mut server = Server::new("status-edits");
        let edit = |whose, name: Option<&str>, seconds| RunningEdit {
            whose,
            name: name.map(str::to_owned),
            world: "minecraft:overworld".to_owned(),
            is_reading: seconds < 10,
            percent: 45,
            changed: 1_234_567,
            seconds,
        };
        server.activity = Activity {
            running: vec![
                edit(Sender::Console, None, 9),
                edit(Sender::Player(2), Some("other"), 12),
                edit(Sender::Block(0, [1, 64, -3]), None, 8),
            ],
            waiting: 2,
            blocks_per_second: 24_500_000,
            tick_ms: 7.94,
            memory: 100 << 20,
            memory_limit: 256 << 20,
        };
        assert_eq!(
            server.type_line("/souledit status")[1..8],
            [
                "Edits: 3 running, 2 waiting",
                "other in minecraft:overworld: 45 %, 1,234,567 blocks in 12 s",
                "Console in minecraft:overworld: 45 % read",
                "Command block at 1 64 -3 in minecraft:overworld: 45 % read",
                "Speed: 24,500,000 blocks per second",
                "SoulEdit: 7.9 ms per tick",
                "Memory of the edits: 100 of at most 256 MiB",
            ]
        );
        let running = (0..8).map(|at| edit(Sender::Player(at), None, 20)).collect();
        server.activity.running = running;
        let lines = server.type_line("/souledit status");
        assert_eq!((&*lines[7], lines.len()), ("... and 3 more", 13));
    }
}
