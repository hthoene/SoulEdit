//! `/toggleplace`: builds at the player or at the first position.

use super::placement::describe;
use crate::session::{Anchor, Placement};
use crate::{Command, Outcome, };

pub const COMMAND: Command = Command::with(&["toggleplace"], "souledit.placement", |_, call| {
        let placement = call.session.change(|session| {
            let anchor = match session.placement.anchor {
                Anchor::Player => Anchor::Pos1,
                _ => Anchor::Player,
            };
            session.placement = Placement {
                anchor,
                offset: [0; 3],
            };
            session.placement
        });
        Ok(Outcome::reply(describe(placement)))
    })
.text("general.toggleplace")
.player();

#[cfg(test)]
mod tests {
    use crate::testing::Server;

    #[test]
    fn switches_between_player_and_first_position() {
        let server = Server::new("toggleplace");
        assert!(server.type_line("/toggleplace")[0].contains("first position"));
        assert!(server.type_line("//toggleplace")[0].contains("where you stand"));
        server.type_line("/placement max");
        assert!(server.type_line("/toggleplace")[0].contains("where you stand"));
    }
}
