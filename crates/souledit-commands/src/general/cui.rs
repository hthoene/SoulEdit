//! `/souledit cui`: greets the client mod that draws selections once more.

use soulkit::message::{Message, Tone};

use crate::{Command, Outcome};

pub const COMMAND: Command = Command::with(&["cui"], "souledit.cui", |_, call| {
        if !call.settings.outline.client_mod {
            return Err(Message::new("general.cui.off").into());
        }
        Ok(Outcome::reply(if call.host.greet_client_mod() {
            Message::new("general.cui.shown")
        } else {
            Message::new("general.cui.missing").tone(Tone::Quiet)
        }))
    })
.within(&super::SOULEDIT)
.text("general.cui")
.player();

#[cfg(test)]
mod tests {
    use crate::testing::Server;

    #[test]
    fn tells_whether_the_mod_is_there() {
        let mut server = Server::new("cui");
        let missing = "Your client has not said that it has the mod WorldEdit CUI. It was asked again.";
        assert_eq!(server.type_line("/souledit cui"), [missing]);
        server.has_client_mod = true;
        let shown = "The mod WorldEdit CUI shows your selection.";
        assert_eq!(server.type_line("/se cui"), [shown]);
        server.configure("outline.client-mod = false");
        let off = "This server sends nothing to the mod WorldEdit CUI. //drawsel shows your selection without it.";
        assert_eq!(server.type_line("/se cui"), [off]);
    }
}
