//! `//wer`: selects where a protection plugin lets the player edit.

use soulkit::message::{Message, Tone};
use soulkit::selection::Selection;

use crate::exchange::select;
use crate::{Command, Outcome};

pub const COMMAND: Command = Command::with(&["/wer"], "souledit.selection.allowed", |_, call| {
        let Some(Selection::Area { world, area }) = call.host.allowed_region() else {
            let nothing = Message::new("selection.wer.nothing").tone(Tone::Error);
            return Ok(Outcome::reply(nothing));
        };
        call.session.change(|session| select(&mut session.selections, &world, area));
        Ok(Outcome::reply(Message::new("selection.wer.done")))
    })
.text("selection.wer")
.player();

#[cfg(test)]
mod tests {
    use crate::exchange::selected;
    use crate::testing::Server;

    #[test]
    fn selects_what_a_protection_plugin_names() {
        let mut server = Server::new("wer");
        let nothing = ["No region you may edit is where you stand."];
        assert_eq!(server.type_line("//wer"), nothing);
        let area = "cuboid minecraft:overworld 0,0,0 9,99,9";
        server.allowed_region = Some(area);
        assert_eq!(server.type_line("//wer"), ["The region you may edit is selected."]);
        let session = server.state.sessions.get(server.sender);
        let selected = session.with(|session| selected(&session.selections, "minecraft:overworld"));
        assert_eq!(selected.map(|selection| selection.to_string()).as_deref(), Some(area));
    }
}
