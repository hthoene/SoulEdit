//! `//perf`: which side effects edits of this session have.

use soulkit::arguments;
use soulkit::command::{Optional, Switch};
use soulkit::command::kind::{Choice, SWITCH};
use soulkit::message::{Click, Message, Tone};

use crate::{Command, Outcome, SoulEdit};

/// Something the server does because blocks have changed.
#[derive(Clone, Copy, Debug)]
pub enum SideEffect {
    /// The blocks around react.
    Neighbors,
}

/// Their names.
pub const SIDE_EFFECTS: Choice<SideEffect> = Choice(&[(&["neighbors"], SideEffect::Neighbors)]);

arguments! {
    struct Input for SoulEdit {
        boxed: bool = Switch('h'),
        effect: Option<SideEffect> = Optional(SIDE_EFFECTS),
        on: Option<bool> = Optional(SWITCH),
    }
}

pub const COMMAND: Command = Command::with(&["/perf"], "souledit.perf", |given, call| {
        let input = Input::read(given)?;
        let default = call.settings.side_effects.neighbors;
        if input.effect.is_some() || input.on.is_some() {
            call.session.change(|session| {
                let now = session.neighbors.unwrap_or(default);
                session.neighbors = Some(input.on.unwrap_or(!now));
            });
        }
        let mut lines = Vec::new();
        if input.boxed {
            lines.push(Message::new("general.perf.title").tone(Tone::Neutral).heading());
        }
        let on = call.session.with(|session| session.neighbors).unwrap_or(default);
        lines.push(state(on));
        if on {
            lines.push(Message::new("general.perf.not-undone").tone(Tone::Quiet));
        }
        Ok(Outcome::Reply(lines))
    })
.text("general.perf")
.takes(Input::PARAMS);

/// Shows the side effect; a click switches it.
fn state(on: bool) -> Message {
    let switch = Message::new(if on { "general.perf.on" } else { "general.perf.off" })
        .tone(Tone::Neutral)
        .click(Click::Run(format!(
            "//perf -h neighbors {}",
            if on { "off" } else { "on" }
        )))
        .hover(Message::new("general.perf.neighbors-why"));
    Message::new("general.perf.neighbors").arg(switch).tone(Tone::Label)
}

#[cfg(test)]
mod tests {
    use crate::testing::Server;

    #[test]
    fn a_session_deviates_from_the_settings_only_when_told() {
        let server = Server::new("perf");
        let not_undone = "//undo takes back your edits, not what the blocks around do then.";
        let (on, off) = (["neighbors: on", not_undone], ["neighbors: off"]);
        assert_eq!(server.type_line("//perf"), off);
        server.configure("side-effects.neighbors = true");
        assert_eq!(server.type_line("//perf"), on);
        assert_eq!(server.type_line("//perf neighbors"), off);
        assert_eq!(server.type_line("//perf on"), on);
        assert_eq!(server.type_line("//perf neighbors off"), off);
        assert_eq!(server.type_line("//perf -h").len(), 2);

        let updates = || {
            server.type_line("//sphere stone 1");
            server.edits.take().remove(0).updates.is_some()
        };
        assert!(!updates());
        server.type_line("//perf on");
        assert!(updates());
        server.configure("fast.mode = \"side-effects\"");
        server.type_line("//fast on");
        assert!(!updates());
    }
}
