//! `//getlighting`: the light where one stands and at the block one looks at.

use soulkit::message::{Message, Tone};

use super::info::light_of;
use crate::{Command, Outcome};

pub const COMMAND: Command = Command::with(&["/getlighting"], "souledit.tool.info", |_, call| {
        let range = call.settings.trace.max_range;
        let here = call.host.position().and_then(|at| call.host.look(at, false));
        let there = call.host.target(range).and_then(|at| call.host.look(at, false));
        let line = |key, light| Message::new(key).arg(light_of(light)).tone(Tone::Neutral);
        let mut lines = Vec::new();
        if let Some(here) = here {
            lines.push(line("tool.getlighting.here", here.light));
        }
        match there {
            Some(there) => {
                lines.push(line("tool.getlighting.target", there.light));
                lines.extend(there.light_above.map(|light| line("tool.info.light-above", light)));
            }
            None => lines.push(Message::new("common.no-target").arg(range).tone(Tone::Quiet)),
        }
        Ok(Outcome::Reply(lines))
    })
.text("tool.getlighting")
.player();

#[cfg(test)]
mod tests {
    use crate::testing::Server;

    #[test]
    fn tells_the_light_here_and_there() {
        let server = Server::new("getlighting");
        assert_eq!(
            server.type_line("//getlighting"),
            [
                "Light where you are: 15 from the sky, 0 from blocks",
                "Light in the block you look at: 15 from the sky, 0 from blocks",
                "Light above it: 14 from the sky, 3 from blocks",
            ]
        );
        server.configure("trace.max-range = 200");
        let server = server.again();
        assert_eq!(server.type_line("//getlighting").len(), 2);
    }
}
