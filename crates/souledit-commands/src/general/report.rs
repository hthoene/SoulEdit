//! `/souledit report`: a file for whoever helps with a problem. It holds nothing about persons: no
//! names, also not of worlds and groups, no addresses, no paths and nothing an admin has written.

use std::fmt::Write as _;
use std::sync::Arc;
use std::time::SystemTime;

use soulkit::command::Sender;
use soulkit::files::{Problem, time_name};
use soulkit::message::{Message, Tone};
use soulkit::report::{begin, differences};

use crate::settings::Settings;
use crate::{Activity, Command, Host, Outcome};

pub const COMMAND: Command = Command::with(&["report"], "souledit.report", |_, call| {
        let state = Arc::clone(call.state);
        Ok(Outcome::Later(Box::new(move |host| {
            let file = format!("reports/report-{}.toml", time_name(SystemTime::now()));
            let text = report(host, &state.settings());
            match state.write(&file, &text) {
                Ok(()) => vec![
                    Message::new("general.report").arg(Message::from(file).tone(Tone::Saved)),
                    Message::new("general.report.private").tone(Tone::Quiet),
                ],
                Err(error) => vec![Problem::failed(file, &error).message()],
            }
        })))
    })
.within(&super::SOULEDIT)
.text("general.report");

fn report(host: &dyn Host, settings: &Settings) -> String {
    let mut out = begin("souledit", &host.about(), &host.about_server());
    out.push_str("\n# What differs from the defaults.\n[settings]\n");
    differences(&mut out, &Settings::default(), settings);
    // Writing to a text cannot fail.
    let _ = writeln!(out, "\n[limits]\ngroups = {}", settings.limits.count());
    edits(&mut out, &host.activity(), host.tick_ms());
    host.troubles().write(&mut out);
    out
}

fn edits(out: &mut String, now: &Activity, tick_ms: Option<f64>) {
    let _ = writeln!(
        out,
        "\n[activity]\nrunning = {}\nwaiting = {}\nblocks-per-second = {}\ntick-ms = {:.1}\n\
         memory-bytes = {}\nmemory-limit-bytes = {}",
        now.running.len(),
        now.waiting,
        now.blocks_per_second,
        now.tick_ms,
        now.memory,
        now.memory_limit
    );
    if let Some(tick_ms) = tick_ms {
        let _ = writeln!(out, "server-tick-ms = {tick_ms:.1}");
    }
    for edit in &now.running {
        let whose = match edit.whose {
            Sender::Player(_) => "player",
            Sender::Entity(_) => "entity",
            Sender::Block(..) => "command block",
            Sender::Console => "console",
        };
        let world = match &*edit.world {
            id @ ("minecraft:overworld" | "minecraft:the_nether" | "minecraft:the_end") => id,
            _ => "another",
        };
        let _ = writeln!(
            out,
            "\n[[edits]]\nof = {whose:?}\nworld = {world:?}\nis-reading = {}\npercent = {}\n\
             changed = {}\nseconds = {}",
            edit.is_reading, edit.percent, edit.changed, edit.seconds
        );
    }
}

#[cfg(test)]
mod tests {
    use soulkit::command::Sender;

    use crate::testing::Server;
    use crate::{Activity, RunningEdit};

    #[test]
    fn it_says_what_helps_and_nothing_about_persons() {
        let mut server = Server::new("report");
        server.configure(
            "log.commands = true\nlog.file = '/home/kim/commands.log'\n\
             schematics.folder = '/home/kim/schematics'\nblocks.disallowed = ['bedrock']\n\
             web.allowed-hosts = ['files.example.com']\nweb.certificates = '/home/kim/ca.pem'\n\
             web.destinations = { kim = 'https://up.example.com/new?key=secret' }\n\
             [limits.friends_of_kim]\nmax-radius = 7",
        );
        let edit = |whose, world: &str| RunningEdit {
            whose,
            name: Some("Kim".to_owned()),
            world: world.to_owned(),
            is_reading: false,
            percent: 45,
            changed: 1_234,
            seconds: 9,
        };
        server.activity = Activity {
            running: vec![
                edit(Sender::Player(0xabc), "minecraft:overworld"),
                edit(Sender::Block(0, [71, 64, -3]), "kim:garden"),
            ],
            ..Activity::default()
        };
        let lines = server.type_line("/souledit report");
        assert!(lines[0].starts_with("The report is in reports/report-20"), "{lines:?}");
        let report = server.written("reports");
        for part in [
            "souledit = \"1.2.3\"\nbuild = \"native\"\n",
            "\"soulguard\" = \"0.3.0\"",
            "log.commands = true\nlog.file = \"changed\"",
            "schematics.folder = \"changed\"",
            "blocks.disallowed = [\"minecraft:bedrock\"]",
            "web.allowed-hosts = \"changed\"\nweb.destinations = \"changed\"",
            "web.certificates = \"changed\"",
            "[limits]\ngroups = 1",
            "of = \"player\"\nworld = \"minecraft:overworld\"\n",
            "of = \"command block\"\nworld = \"another\"\n",
            "what = \"reading a session file\"\nkind = \"PermissionDenied\"\ntimes = 1\n",
        ] {
            assert!(report.contains(part), "{part} is missing:\n{report}");
        }
        for name in ["Kim", "kim", "home", "garden", "abc", "71", "secret", "example"] {
            assert!(!report.contains(name), "{name} stands in it:\n{report}");
        }
    }
}
